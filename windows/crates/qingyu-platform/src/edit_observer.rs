//! After a paste, follows the text we typed for a short while to see which words the owner replaces.
//! Reads one field of one window, keeps nothing on disk and stops by itself.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use qingyu_core::{EditResult, EditTracker};

pub(crate) const MAX_FIELD_UNITS: usize = 200_000;

enum Command {
    Pasted { text: String, raw: String, hwnd: usize },
    Settle,
    Forget,
}

/// Runs on its own thread, because an app may take long to answer and must never delay the interface.
pub struct EditObserver {
    commands: Sender<Command>,
}

impl EditObserver {
    /// `on_change` is called on the observer's thread with what was typed and what became of it.
    pub fn start(on_change: impl Fn(Vec<EditResult>) + Send + 'static) -> Option<Self> {
        let (commands, inbox) = mpsc::channel();
        std::thread::Builder::new()
            .name("qingyu-edits".into())
            .spawn(move || {
                let Some(reader) = system_reader() else { return };
                let mut follower = Follower::new(reader);
                let clock = Instant::now();
                let now = || clock.elapsed().as_secs_f64() + 1.0;
                let mut wait = None;
                loop {
                    let command = match wait {
                        Some(pause) => inbox.recv_timeout(pause),
                        None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    let mut results = Vec::new();
                    match command {
                        Ok(Command::Pasted { text, raw, hwnd }) => follower.pasted(text, raw, hwnd, now(), &mut results),
                        // The last look may be a while ago.
                        Ok(Command::Settle) => {
                            follower.step(now(), &mut results);
                            follower.settle(now(), &mut results);
                        }
                        Ok(Command::Forget) => follower.forget(),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                    wait = follower.step(now(), &mut results);
                    if !results.is_empty() {
                        on_change(results);
                    }
                }
            })
            .ok()?;
        Some(Self { commands })
    }

    pub fn pasted(&self, text: &str, raw: &str, hwnd: usize) {
        let _ = self.commands.send(Command::Pasted { text: text.into(), raw: raw.into(), hwnd });
    }

    /// A new recording begins: whatever was corrected so far is final.
    pub fn settle(&self) {
        let _ = self.commands.send(Command::Settle);
    }

    /// The owner took the dictation back, or we are about to replace it ourselves.
    pub fn forget(&self) {
        let _ = self.commands.send(Command::Forget);
    }
}

#[derive(PartialEq)]
pub(crate) enum Reading {
    /// `moved`: this is another field than before.
    Text { units: Vec<u16>, caret: Option<usize>, moved: bool },
    /// Focus is on something that is not a readable text field, or the app did not answer in time.
    Nothing,
    Gone,
}

pub(crate) trait FieldReader {
    /// Reads the focused field of the window when `focused` is set, otherwise the field that was kept.
    fn read(&mut self, hwnd: usize, focused: bool) -> Reading;
    /// The field that was read last contains our text. Stay with it.
    fn keep(&mut self);
    fn release(&mut self);
}

struct Pending {
    text: String,
    raw: String,
    since: f64,
}

struct Session {
    hwnd: usize,
    tracker: EditTracker,
    pending: Vec<Pending>,
    deadline: f64,
    limit: f64,
    misses: u32,
}

struct Follower<R> {
    reader: R,
    session: Option<Session>,
    last_cost: Duration,
}

impl<R: FieldReader> Follower<R> {
    fn new(reader: R) -> Self {
        Self { reader, session: None, last_cost: Duration::ZERO }
    }

    fn pasted(&mut self, text: String, raw: String, hwnd: usize, now: f64, out: &mut Vec<EditResult>) {
        if self.session.as_ref().is_some_and(|s| s.hwnd != hwnd) {
            self.stop(now, out);
        }
        let session = self.session.get_or_insert_with(|| Session {
            hwnd,
            tracker: EditTracker::default(),
            pending: Vec::new(),
            deadline: now,
            limit: now + 180.0,
            misses: 0,
        });
        // Every dictation gets its own time, also the tenth one in the same document.
        (session.deadline, session.limit) = (now + 60.0, now + 180.0);
        session.pending.push(Pending { text, raw, since: now });
    }

    fn settle(&mut self, now: f64, out: &mut Vec<EditResult>) {
        if let Some(session) = &mut self.session {
            out.extend(session.tracker.settle(now));
        }
    }

    fn forget(&mut self) {
        self.session = None;
        self.reader.release();
    }

    fn stop(&mut self, now: f64, out: &mut Vec<EditResult>) {
        self.settle(now, out);
        self.forget();
    }

    /// Looks at the field once. Returns the pause before the next look, or `None` when there is nothing to follow.
    fn step(&mut self, now: f64, out: &mut Vec<EditResult>) -> Option<Duration> {
        let session = self.session.as_mut()?;
        if now >= session.deadline.min(session.limit) {
            self.stop(now, out);
            return None;
        }
        let started = Instant::now();
        let reading = self.reader.read(session.hwnd, !session.pending.is_empty());
        // One slow answer is a hiccup. Two in a row are an app that needs time.
        let cost = std::mem::replace(&mut self.last_cost, started.elapsed()).min(started.elapsed());
        match reading {
            Reading::Text { units, caret, moved } => {
                session.misses = 0;
                if moved {
                    // The first field can no longer be compared.
                    out.extend(session.tracker.settle(now));
                    session.tracker = EditTracker::default();
                }
                let before = session.tracker.changed_at();
                out.extend(session.tracker.update(units, now));
                if session.tracker.changed_at() != before && !session.tracker.is_empty() {
                    // Still correcting. Give it a little longer than the usual minute.
                    session.deadline = session.deadline.max(now + 10.0);
                }
                let Session { tracker, pending, .. } = session;
                let reader = &mut self.reader;
                pending.retain(|item| {
                    if tracker.adopt(&item.text, &item.raw, caret) {
                        reader.keep();
                        return false;
                    }
                    now - item.since <= 5.0
                });
            }
            Reading::Nothing | Reading::Gone => {
                session.misses += 1;
                session.pending.retain(|item| now - item.since <= 5.0);
                if session.misses > 30 || reading == Reading::Gone && session.pending.is_empty() {
                    self.stop(now, out);
                    return None;
                }
            }
        }
        if session.pending.is_empty() && session.tracker.is_empty() {
            self.stop(now, out);
            return None;
        }
        let busy = !session.pending.is_empty() || now - session.tracker.changed_at() < 4.0;
        // An app that answers slowly is asked less often.
        Some(Duration::from_millis(if busy { 100 } else { 300 }).max(cost * 5))
    }
}

#[cfg(windows)]
use crate::injector::field_reader as system_reader;

#[cfg(not(windows))]
fn system_reader() -> Option<impl FieldReader> {
    struct Nowhere;
    impl FieldReader for Nowhere {
        fn read(&mut self, _: usize, _: bool) -> Reading {
            Reading::Gone
        }
        fn keep(&mut self) {}
        fn release(&mut self) {}
    }
    None::<Nowhere>
}

#[cfg(test)]
mod tests {
    use super::*;
    use qingyu_core::field_units;

    /// A field that shows whatever the test put there last.
    #[derive(Default)]
    struct Fake {
        text: String,
        other_field: bool,
        unreadable: bool,
        kept: bool,
    }

    impl FieldReader for Fake {
        fn read(&mut self, _: usize, focused: bool) -> Reading {
            if self.unreadable {
                return Reading::Nothing;
            }
            if !focused && !self.kept {
                return Reading::Gone;
            }
            let units = field_units(&self.text.encode_utf16().collect::<Vec<_>>());
            Reading::Text { units, caret: None, moved: std::mem::take(&mut self.other_field) }
        }
        fn keep(&mut self) {
            self.kept = true;
        }
        fn release(&mut self) {
            self.kept = false;
        }
    }

    struct Desk {
        follower: Follower<Fake>,
        now: f64,
    }

    impl Desk {
        fn new() -> Self {
            Self { follower: Follower::new(Fake::default()), now: 1.0 }
        }

        fn paste(&mut self, text: &str, hwnd: usize) -> Vec<String> {
            let mut out = Vec::new();
            self.follower.pasted(text.into(), String::new(), hwnd, self.now, &mut out);
            out.into_iter().map(|r| r.kept).collect()
        }

        /// The field shows `text` for a second.
        fn show(&mut self, text: &str) -> Vec<String> {
            self.follower.reader.text = text.into();
            self.wait(1.0)
        }

        fn wait(&mut self, seconds: f64) -> Vec<String> {
            let mut out = Vec::new();
            let end = self.now + seconds;
            while let Some(pause) = self.follower.step(self.now, &mut out) {
                self.now += pause.as_secs_f64();
                if self.now >= end {
                    break;
                }
            }
            self.now = self.now.max(end);
            out.into_iter().map(|r| r.kept).collect()
        }

        fn following(&self) -> bool {
            self.follower.session.is_some()
        }
    }

    #[test]
    fn a_correction_is_reported_when_the_text_is_sent() {
        let mut desk = Desk::new();
        desk.paste("看 terroberg", 1);
        assert!(desk.show("看 terroberg").is_empty());
        assert!(desk.show("看 TaroBird").is_empty());
        assert_eq!(desk.show(""), ["看 TaroBird"]);
        assert!(!desk.following() && !desk.follower.reader.kept);
    }

    #[test]
    fn a_correction_is_reported_after_a_minute_or_at_the_next_recording() {
        let mut desk = Desk::new();
        desk.paste("看 terroberg", 1);
        desk.show("看 terroberg");
        desk.show("看 TaroBird");
        let mut out = Vec::new();
        desk.follower.settle(desk.now, &mut out);
        assert_eq!(out[0].kept, "看 TaroBird");
        desk.show("看 TaroVoice");
        assert_eq!(desk.wait(70.0), ["看 TaroVoice"]);
        assert!(!desk.following());
    }

    #[test]
    fn typing_on_extends_the_minute_but_not_forever() {
        let mut desk = Desk::new();
        desk.paste("看 terroberg", 1);
        desk.show("看 terroberg");
        for i in 0..100 {
            desk.show(&format!("看 terroberg{i}"));
        }
        assert!(desk.following());
        for i in 0..100 {
            desk.show(&format!("看 terroberg{i}"));
        }
        assert!(!desk.following());
    }

    #[test]
    fn the_last_of_many_dictations_is_followed_as_long_as_the_first() {
        let mut desk = Desk::new();
        let mut text = String::new();
        for i in 0..8 {
            let next = format!("第{i}段。");
            text += &next;
            desk.paste(&next, 1);
            assert!(desk.show(&text).is_empty());
            desk.wait(24.0);
        }
        desk.paste("看 terroberg", 1);
        assert!(desk.show(&format!("{text}看 terroberg")).is_empty());
        desk.wait(20.0);
        desk.show(&format!("{text}看 TaroBird"));
        assert_eq!(desk.show(""), ["看 TaroBird"]);
    }

    #[test]
    fn another_window_or_field_ends_the_first_one() {
        let mut desk = Desk::new();
        desk.paste("看 terroberg", 1);
        desk.show("看 terroberg");
        desk.show("看 TaroBird");
        assert_eq!(desk.paste("二 opas", 2), ["看 TaroBird"]);
        assert!(desk.show("二 opas").is_empty());
        desk.show("二 Opus");
        desk.paste("三", 2);
        desk.follower.reader.other_field = true;
        assert_eq!(desk.show("别的 三"), ["二 Opus"]);
        assert!(desk.show("别的 三").is_empty());
    }

    #[test]
    fn nothing_is_followed_after_undo_or_when_the_text_never_appears() {
        let mut desk = Desk::new();
        desk.paste("看 terroberg", 1);
        desk.show("看 terroberg");
        desk.show("看 TaroBird");
        desk.follower.forget();
        assert!(desk.show("看 TaroBird").is_empty() && !desk.following());

        desk.paste("没有出现", 1);
        assert!(desk.show("别的内容").is_empty() && desk.following());
        desk.wait(6.0);
        assert!(!desk.following());

        desk.paste("读不到", 1);
        desk.follower.reader.unreadable = true;
        desk.wait(20.0);
        assert!(!desk.following());
    }
}
