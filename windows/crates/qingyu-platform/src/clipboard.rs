//! Notices what the owner copies, and leaves alone what is not meant for others to see.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use qingyu_core::SharedClip;

/// What the clipboard says about its contents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardMark {
    #[default]
    None,
    /// The program that copied it does not want it to be kept or passed on.
    Secret,
    /// 清语 put it there: dictated text, or text from another device.
    Ours,
    /// Dictation is pasting right now. It puts the old contents back in a moment.
    Borrowed,
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardContents {
    /// Different after every change.
    pub sequence: u32,
    pub mark: ClipboardMark,
    pub text: Option<String>,
    /// The programs it can come from.
    pub apps: Vec<String>,
}

/// The clipboard of the system, or one for tests.
pub trait Clipboard: Send + Sync {
    fn sequence(&self) -> u32;
    /// `None` while another program has it open.
    fn read(&self) -> Option<ClipboardContents>;
    /// Replaces what `sequence` stands for. False when that is not there any more, or not free.
    fn write(&self, text: &str, sequence: u32) -> bool;
}

const INTERVAL: Duration = Duration::from_millis(500);
/// Longer than any paste takes. After that the old contents do not come back any more.
const BORROWED: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Seen {
    sequence: Option<u32>,
    mark: ClipboardMark,
    text: Option<String>,
    copied_at: DateTime<Utc>,
    /// Text from another device that has to wait until the clipboard is free. True: the owner clicked on it.
    waiting: Option<(SharedClip, bool, Instant)>,
}

#[derive(Default)]
struct Run {
    on: bool,
    /// Counts the starts, so that a thread knows when it is not the current one.
    number: u64,
}

struct Inner {
    clipboard: Arc<dyn Clipboard>,
    skips: Box<dyn Fn(&str) -> bool + Send + Sync>,
    on_copy: Box<dyn Fn(String) + Send + Sync>,
    /// Locked while another program hands over its text, which can take a moment.
    seen: Mutex<Seen>,
    run: Mutex<Run>,
    stopped: Condvar,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Inner {
    fn watch(&self, number: u64) {
        // What is in the clipboard now was not copied for the other devices.
        *lock(&self.seen) = Seen { sequence: Some(self.clipboard.sequence()), ..Seen::default() };
        loop {
            let going = |run: &mut Run| run.on && run.number == number;
            let waited = self.stopped.wait_timeout_while(lock(&self.run), INTERVAL, going);
            if !going(&mut waited.unwrap_or_else(|poisoned| poisoned.into_inner()).0) {
                return;
            }
            self.turn();
        }
    }

    /// What was copied since the last time.
    fn look(&self, seen: &mut Seen) -> Option<String> {
        if seen.sequence == Some(self.clipboard.sequence()) {
            return None;
        }
        let now = self.clipboard.read()?;
        (seen.sequence, seen.mark) = (Some(now.sequence), now.mark);
        if matches!(now.mark, ClipboardMark::Ours | ClipboardMark::Borrowed) {
            return None;
        }
        // Also a picture or a password: text that was copied elsewhere before does not replace it.
        seen.copied_at = Utc::now();
        if now.mark == ClipboardMark::Secret || now.apps.iter().any(|app| (self.skips)(app)) {
            return None;
        }
        let text = now.text?.replace("\r\n", "\n");
        if text.trim().is_empty() || text.len() > SharedClip::LONGEST || seen.text.as_ref() == Some(&text) {
            return None;
        }
        seen.text = Some(text.clone());
        Some(text)
    }

    fn place(&self, seen: &mut Seen) {
        let Some((clip, clicked, since)) = &seen.waiting else { return };
        if !clicked && (clip.at <= seen.copied_at || seen.text.as_ref() == Some(&clip.text)) {
            seen.waiting = None;
            return;
        }
        if seen.mark == ClipboardMark::Borrowed && since.elapsed() < BORROWED {
            return;
        }
        if seen.sequence.is_some_and(|sequence| self.clipboard.write(&clip.text, sequence)) {
            seen.text = Some(clip.text.clone());
            seen.waiting = None;
        }
    }

    fn turn(&self) {
        let mut seen = lock(&self.seen);
        let copied = self.look(&mut seen);
        self.place(&mut seen);
        drop(seen);
        if let Some(text) = copied {
            (self.on_copy)(text);
        }
    }
}

#[derive(Clone)]
pub struct ClipboardWatch(Arc<Inner>);

impl ClipboardWatch {
    /// `skips`: whether nothing is taken from this app.
    pub fn new(
        clipboard: Arc<dyn Clipboard>,
        skips: impl Fn(&str) -> bool + Send + Sync + 'static,
        on_copy: impl Fn(String) + Send + Sync + 'static,
    ) -> Self {
        let (skips, on_copy) = (Box::new(skips), Box::new(on_copy));
        Self(Arc::new(Inner { clipboard, skips, on_copy, seen: Mutex::default(), run: Mutex::default(), stopped: Condvar::new() }))
    }

    pub fn start(&self) {
        let mut run = lock(&self.0.run);
        if run.on {
            return;
        }
        (run.on, run.number) = (true, run.number + 1);
        let (inner, number) = (self.0.clone(), run.number);
        let _ = std::thread::Builder::new().name("qingyu-clipboard".into()).spawn(move || inner.watch(number));
    }

    pub fn stop(&self) {
        lock(&self.0.run).on = false;
        self.0.stopped.notify_all();
    }

    /// Text from another device, ready to paste here. `clicked`: the owner asked for it.
    pub fn put(&self, clip: SharedClip, clicked: bool) {
        lock(&self.0.seen).waiting = Some((clip, clicked, Instant::now()));
        self.0.turn();
    }
}

/// Stands in for the clipboard in tests and on other systems.
#[derive(Default)]
pub struct MemoryClipboard(Mutex<ClipboardContents>);

impl MemoryClipboard {
    /// What a program does when the owner copies something in it.
    pub fn copy(&self, text: &str, mark: ClipboardMark, app: &str) {
        let mut now = self.0.lock().unwrap();
        *now = ClipboardContents { sequence: now.sequence + 1, mark, text: Some(text.into()), apps: vec![app.into()] };
    }

    pub fn text(&self) -> Option<String> {
        self.0.lock().unwrap().text.clone()
    }
}

impl Clipboard for MemoryClipboard {
    fn sequence(&self) -> u32 {
        self.0.lock().unwrap().sequence
    }

    fn read(&self) -> Option<ClipboardContents> {
        Some(self.0.lock().unwrap().clone())
    }

    fn write(&self, text: &str, sequence: u32) -> bool {
        if self.sequence() != sequence {
            return false;
        }
        self.copy(text, ClipboardMark::Ours, "");
        true
    }
}

/// `None` on systems whose clipboard 清语 for Windows leaves alone.
pub fn system_clipboard() -> Option<Arc<dyn Clipboard>> {
    #[cfg(windows)]
    return Some(Arc::new(crate::injector::WindowsClipboard));
    #[cfg(not(windows))]
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        clipboard: Arc<MemoryClipboard>,
        copied: Arc<Mutex<Vec<String>>>,
        watch: ClipboardWatch,
    }

    impl Bench {
        fn new() -> Self {
            let (clipboard, copied) = (Arc::new(MemoryClipboard::default()), Arc::new(Mutex::new(Vec::new())));
            let on_copy = { let copied = copied.clone(); move |text| copied.lock().unwrap().push(text) };
            let watch = ClipboardWatch::new(clipboard.clone(), |app| app == "bank.exe", on_copy);
            Self { clipboard, copied, watch }
        }

        fn look(&self) {
            self.watch.0.turn();
        }

        fn copy(&self, text: &str, mark: ClipboardMark, app: &str) {
            self.clipboard.copy(text, mark, app);
            self.look();
        }

        fn copied(&self) -> Vec<String> {
            self.copied.lock().unwrap().clone()
        }
    }

    fn clip(text: &str, seconds: i64) -> SharedClip {
        SharedClip { id: text.into(), text: text.into(), at: Utc::now() + chrono::Duration::seconds(seconds), from: "iPhone".into() }
    }

    #[test]
    fn only_what_the_owner_copied_is_shared() {
        let bench = Bench::new();
        bench.copy("第一句\r\n下一行", ClipboardMark::None, "word.exe");
        bench.copy("第一句\n下一行", ClipboardMark::None, "word.exe");
        assert_eq!(bench.copied(), ["第一句\n下一行"], "the same text again is nothing new");
        bench.copy("password", ClipboardMark::Secret, "word.exe");
        bench.copy("  \r\n", ClipboardMark::None, "word.exe");
        bench.copy("from a private app", ClipboardMark::None, "bank.exe");
        bench.copy(&"长".repeat(20_001), ClipboardMark::None, "word.exe");
        // Dictation borrows the clipboard to paste and gives it back.
        bench.copy("dictated", ClipboardMark::Borrowed, "word.exe");
        bench.copy("dictated and left there", ClipboardMark::Ours, "word.exe");
        assert_eq!(bench.copied().len(), 1);
        bench.copy(&"长".repeat(20_000), ClipboardMark::None, "word.exe");
        assert_eq!(bench.copied().len(), 2);
    }

    #[test]
    fn text_from_another_device_does_not_go_back() {
        let bench = Bench::new();
        bench.copy("old", ClipboardMark::None, "word.exe");
        bench.watch.put(clip("from the phone", 5), false);
        assert_eq!(bench.clipboard.text().as_deref(), Some("from the phone"));
        bench.look();
        assert_eq!(bench.copied(), ["old"]);
        bench.copy("newer here", ClipboardMark::None, "word.exe");
        bench.watch.put(clip("older there", -60), false);
        assert_eq!(bench.clipboard.text().as_deref(), Some("newer here"), "what was copied last wins");
        bench.copy("password", ClipboardMark::Secret, "word.exe");
        bench.watch.put(clip("older there", -60), false);
        assert_eq!(bench.clipboard.text().as_deref(), Some("password"));
        bench.watch.put(clip("older there", -60), true);
        assert_eq!(bench.clipboard.text().as_deref(), Some("older there"), "the owner clicked on it");
        bench.look();
        assert_eq!(bench.copied(), ["old", "newer here"]);
        // Copied here in the moment in which the other text arrives.
        bench.clipboard.copy("just now", ClipboardMark::None, "word.exe");
        bench.watch.put(clip("a second ago", -1), false);
        assert_eq!(bench.clipboard.text().as_deref(), Some("just now"));
        assert_eq!(bench.copied().last().unwrap(), "just now");
    }

    #[test]
    fn dictation_in_progress_is_not_disturbed() {
        let bench = Bench::new();
        bench.copy("old", ClipboardMark::None, "word.exe");
        bench.copy("dictated", ClipboardMark::Borrowed, "word.exe");
        bench.watch.put(clip("from the phone", 5), false);
        assert_eq!(bench.clipboard.text().as_deref(), Some("dictated"));
        // The old text is back, and the new one takes its place.
        bench.copy("old", ClipboardMark::Ours, "word.exe");
        assert_eq!(bench.clipboard.text().as_deref(), Some("from the phone"));
        assert_eq!(bench.copied(), ["old"]);
    }

    #[test]
    fn it_only_watches_between_start_and_stop() {
        let bench = Bench::new();
        let wait = || std::thread::sleep(INTERVAL * 3);
        bench.clipboard.copy("before", ClipboardMark::None, "word.exe");
        bench.watch.start();
        wait();
        bench.watch.start();
        assert!(bench.copied().is_empty());
        bench.clipboard.copy("during", ClipboardMark::None, "word.exe");
        wait();
        assert_eq!(bench.copied(), ["during"]);
        bench.watch.stop();
        bench.clipboard.copy("after", ClipboardMark::None, "word.exe");
        wait();
        assert_eq!(bench.copied(), ["during"]);
    }
}
