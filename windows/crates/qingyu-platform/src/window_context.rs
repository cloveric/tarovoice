//! One utility thread, at most one queued read. Key-up never waits on UI Automation.
use crate::FocusSnapshot;
use qingyu_core::{LexiconStore, SpellingContext};
use std::sync::{Arc, Mutex};
#[cfg(any(windows, test))]
use std::sync::{mpsc, Weak};

type Slot = Mutex<SpellingContext>;
#[cfg(any(windows, test))]
type Read = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub struct WindowContextCapture {
    #[cfg(any(windows, test))]
    worker: Option<mpsc::SyncSender<Read>>,
    slot: Option<Arc<Slot>>,
}

impl WindowContextCapture {
    pub fn start(&mut self, focus: FocusSnapshot, store: Arc<Mutex<LexiconStore>>) {
        self.cancel();
        if focus.is_password || focus.is_elevated || focus.hwnd == 0 || focus.target.bundle_id.is_empty() {
            return;
        }
        #[cfg(not(windows))]
        let _ = store;
        #[cfg(windows)]
        self.run(move |slot| {
            let active = || slot.strong_count() > 0;
            if !active() { return; }
            // No store access while talking to another application.
            let terms: Vec<_> = {
                let Ok(s) = store.try_lock() else { return };
                if !s.settings.use_window_context || !s.settings.fix_sound_alikes
                    || s.settings.is_private_app(&focus.target.bundle_id) { return; }
                s.entries.iter().filter(|e| e.enabled && (5..=32).contains(&e.term.len())).map(|e| e.term.clone()).collect()
            };
            if terms.is_empty() { return; }
            crate::injector::read_window_context(&focus, &active, |preceding, title, visible| {
                if !active() { return; }
                let context = SpellingContext::from_terms(terms.iter().map(String::as_str), preceding, title, visible);
                if let Some(slot) = slot.upgrade() {
                    if let Ok(mut out) = slot.lock() { *out = context; }
                }
            });
        });
    }

    #[cfg(any(windows, test))]
    fn run(&mut self, read: impl FnOnce(Weak<Slot>) + Send + 'static) {
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel::<Read>(1);
            if std::thread::Builder::new().name("window-context".into()).spawn(move || {
                while let Ok(next) = rx.recv() { next(); }
            }).is_err() { return; }
            self.worker = Some(tx);
        }
        let slot = Arc::new(Mutex::new(SpellingContext::default()));
        let weak = Arc::downgrade(&slot);
        self.slot = Some(slot);
        if let Some(tx) = &self.worker {
            match tx.try_send(Box::new(move || read(weak))) {
                Ok(()) => {}
                Err(mpsc::TrySendError::Full(_)) => self.cancel(),
                Err(mpsc::TrySendError::Disconnected(_)) => { self.worker = None; self.cancel(); }
            }
        }
    }

    pub fn take(&mut self) -> SpellingContext {
        self.slot.take().and_then(|slot| slot.try_lock().ok().map(|mut value| std::mem::take(&mut *value))).unwrap_or_default()
    }

    pub fn cancel(&mut self) { self.slot = None; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stalled_provider_and_late_result_cannot_hold_or_cross_recordings() {
        let mut capture = WindowContextCapture::default();
        let (ready, started) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        capture.run(move |old| {
            ready.send(()).unwrap();
            let _ = gate.recv_timeout(Duration::from_secs(5));
            assert!(old.upgrade().is_none());
            done.send(()).unwrap();
        });
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(capture.take().is_empty());
        let (posted, result) = mpsc::channel();
        capture.run(move |slot| {
            *slot.upgrade().unwrap().lock().unwrap() = SpellingContext::from_terms(["林辰宇"].into_iter(), "林辰宇", "", "");
            posted.send(()).unwrap();
        });
        resume.send(()).unwrap();
        ended.recv_timeout(Duration::from_secs(5)).unwrap();
        result.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!capture.take().is_empty());
        assert!(capture.take().is_empty());
        capture.run(|_| {});
        capture.cancel();
        assert!(capture.take().is_empty());
    }
}
