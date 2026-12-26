//! Automatic learning in the running app: what the owner corrects after a dictation is remembered,
//! and one short line says so. The rules themselves live in `qingyu_core`.

use std::time::{Duration, Instant};

use qingyu_core::{
    edit_pairs, ui_text, ui_text_fmt, CommonWords, EditPair, EditResult, LearnedCorrection, LearnedState, LexiconDoubt,
};
use qingyu_platform::{wake_window_paint, EditObserver, FocusSnapshot};

use crate::icons::Icon;
use crate::state::{AppMsg, AppState, AppTab, HUDMode};

/// Shared with the Mac app.
static COMMON_WORDS: &[u8] = include_bytes!("../../../../Sources/QingYuApp/Resources/common-words.txt");
const NOTICE_TIME: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq)]
pub enum LearningNews {
    Learned(Vec<LearnedCorrection>),
    /// The owner changed our correction back.
    Forgotten(LearnedCorrection),
}

/// What automatic learning has to say, in one line.
#[derive(Clone, Debug)]
pub struct LearningNotice {
    pub news: LearningNews,
    pub shown_at: Instant,
}

impl LearningNotice {
    pub fn new(news: LearningNews) -> Self {
        Self { news, shown_at: Instant::now() }
    }

    pub fn icon(&self) -> Icon {
        match self.news {
            LearningNews::Learned(_) => Icon::CheckCircle,
            LearningNews::Forgotten(_) => Icon::Undo,
        }
    }

    pub fn title(&self) -> String {
        match &self.news {
            LearningNews::Learned(_) => ui_text("已记住"),
            LearningNews::Forgotten(_) => ui_text("以后不改成"),
        }
    }

    pub fn detail(&self) -> String {
        match &self.news {
            LearningNews::Learned(items) => {
                let mut terms: Vec<&str> = Vec::new();
                for item in items {
                    if !terms.contains(&item.to.as_str()) {
                        terms.push(&item.to);
                    }
                }
                terms.join(&ui_text("、"))
            }
            LearningNews::Forgotten(item) => item.to.clone(),
        }
    }

    pub fn action_title(&self) -> String {
        ui_text(if matches!(self.news, LearningNews::Learned(_)) { "撤销" } else { "看一下" })
    }
}

impl AppState {
    pub(crate) fn start_edit_observer(&mut self) {
        CommonWords::install(COMMON_WORDS);
        if let (Some(words), Ok(mut store)) = (CommonWords::shared(), self.store.lock()) {
            store.recover_repeated_spellings(words);
            self.entries.clone_from(&store.entries);
            self.learned.clone_from(&store.learned);
        }
        let send = self.background_sender();
        let epoch = self.learning_epoch;
        self.edit_observer = EditObserver::start(move |results| send(AppMsg::Corrected(epoch, results)));
    }

    pub(crate) fn discard_edit_tracking(&mut self) {
        // Drop the old channel and invalidate both queued edits and late model replies.
        self.learning_epoch = self.learning_epoch.wrapping_add(1);
        self.forget_edits();
        self.edit_observer = None;
        for task in self.judgments.drain(..) { task.abort(); }
    }

    /// Sends a message from another thread, and wakes the interface even while its window is hidden.
    fn background_sender(&self) -> impl Fn(AppMsg) + Send + 'static {
        let (tx, ctx) = (self.tx.clone(), std::sync::Arc::clone(&self.repaint_ctx));
        let hwnd = std::sync::Arc::clone(&self.main_hwnd_shared);
        move |msg| {
            let _ = tx.send(msg);
            if let Some(ctx) = ctx.lock().ok().and_then(|g| g.clone()) {
                ctx.request_repaint();
            }
            wake_window_paint(hwnd.load(std::sync::atomic::Ordering::SeqCst));
        }
    }

    fn watches_edits(&self, target: &FocusSnapshot) -> bool {
        self.settings.learn_from_edits && !target.is_password && !self.settings.is_private_app(&target.target.bundle_id)
    }

    pub(crate) fn watch_edits(&self, text: &str, raw: &str, target: &FocusSnapshot) {
        if let Some(observer) = self.edit_observer.as_ref().filter(|_| self.watches_edits(target)) {
            observer.pasted(text, raw, target.hwnd);
        }
    }

    /// A new recording begins: whatever was corrected so far is final.
    pub(crate) fn settle_edits(&self) {
        if let Some(observer) = &self.edit_observer {
            observer.settle();
        }
    }

    pub(crate) fn forget_edits(&self) {
        if let Some(observer) = &self.edit_observer {
            observer.forget();
        }
    }

    pub(crate) fn learn_from(&mut self, results: Vec<EditResult>) {
        let Some(words) = CommonWords::shared().filter(|_| self.settings.learn_from_edits) else { return };
        let asks = self.pipeline.model_reads_dictations();
        for result in results {
            let pairs = {
                let Ok(store) = self.store.lock() else { return };
                edit_pairs(&result.typed, &result.kept, &result.raw, &store.entries, words, asks)
            };
            if !asks || pairs.iter().all(|p| p.reverts || p.replacing.is_some()) {
                self.learn_pairs(&pairs, result.hasty, false);
                continue;
            }
            let (pipeline, send) = (self.pipeline.clone(), self.background_sender());
            let epoch = self.learning_epoch;
            self.judgments.retain(|t| !t.is_finished());
            self.judgments.push(self.runtime.spawn(async move {
                send(AppMsg::Judged(epoch, pipeline.judge(pairs).await, result.hasty));
            }));
        }
    }

    /// `with_model`: the polish model has seen these pairs, and will see the sentences they matter in.
    pub(crate) fn learn_pairs(&mut self, pairs: &[EditPair], hasty: bool, with_model: bool) {
        if !self.settings.learn_from_edits {
            return;
        }
        let news = self.store.lock().map(|mut s| s.learn(pairs, hasty, with_model)).unwrap_or_default();
        if news.is_empty() {
            return;
        }
        self.sync_from_store();
        let learned: Vec<_> = news.iter().filter(|i| i.state == LearnedState::Learned).cloned().collect();
        self.waiting_notice = Some(match (learned.is_empty(), news.into_iter().next()) {
            (true, Some(undone)) => LearningNews::Forgotten(undone),
            _ => LearningNews::Learned(learned),
        });
        self.refresh_doubts();
    }

    pub(crate) fn tick_learning(&mut self, now: Instant) {
        if let HUDMode::Notice(notice) = &mut self.hud_mode {
            if self.is_dragging_hud {
                notice.shown_at = now;
            } else if now.duration_since(notice.shown_at) >= NOTICE_TIME {
                self.close_notice();
            }
        }
        // A notice never replaces a dictation in progress. It waits until the panel is free.
        if self.hud_mode.is_hidden() && !self.recorder.is_recording() {
            if let Some(news) = self.waiting_notice.take().filter(|_| self.settings.show_floating_hud) {
                self.hud_mode = HUDMode::Notice(LearningNotice::new(news));
                self.is_floating_panel_visible = true;
            }
        }
        let open = self.showing_lexicon();
        if open && !self.lexicon_was_open {
            self.refresh_doubts();
        }
        self.lexicon_was_open = open;
    }

    /// Returns what the notice said, or `None` when there is none on screen.
    pub(crate) fn close_notice(&mut self) -> Option<LearningNews> {
        let HUDMode::Notice(notice) = &self.hud_mode else { return None };
        let news = notice.news.clone();
        self.hud_mode = HUDMode::Hidden;
        self.is_floating_panel_visible = false;
        Some(news)
    }

    pub(crate) fn act_on_notice(&mut self) {
        let Some(news) = self.close_notice() else { return };
        if let LearningNews::Learned(items) = news {
            let ids: Vec<_> = items.iter().map(|i| i.id).collect();
            if let Ok(mut store) = self.store.lock() {
                store.undo_learned(&ids);
            }
            self.sync_from_store();
            self.refresh_doubts();
        } else {
            self.open_main_tab = Some(AppTab::Lexicon);
        }
    }

    pub fn undo_learned(&mut self, item: &LearnedCorrection) {
        self.push_undo_entries(ui_text_fmt("撤销「{0} → {1}」", &[&item.from, &item.to]));
        if let Ok(mut store) = self.store.lock() {
            store.undo_learned(&[item.id]);
        }
        self.sync_from_store();
        self.show_banner(ui_text_fmt("以后不再把「{0}」改成「{1}」", &[&item.from, &item.to]), true);
        self.refresh_doubts();
    }

    pub fn resolve_doubt(&mut self, doubt: &LexiconDoubt, accept: bool) {
        self.push_undo_entries(ui_text("处理拿不准的词"));
        if let Ok(mut store) = self.store.lock() {
            store.resolve_doubt(doubt, accept);
        }
        self.sync_from_store();
        self.doubts.retain(|d| d != doubt);
    }

    /// Looks through the lexicon and the history for words only the owner can decide about.
    pub(crate) fn refresh_doubts(&mut self) {
        let Some(words) = CommonWords::shared().filter(|_| self.system_hooks_enabled) else { return };
        self.doubts_request += 1;
        let request = self.doubts_request;
        let (entries, history, learned) = (self.entries.clone(), self.history.clone(), self.learned.clone());
        let (send, fixes) = (self.background_sender(), self.settings.fix_sound_alikes);
        self.runtime.spawn_blocking(move || {
            send(AppMsg::DoubtsFound { request, doubts: LexiconDoubt::find(&entries, &history, &learned, words, fixes) });
        });
    }

    pub(crate) fn doubts_found(&mut self, request: u64, doubts: Vec<LexiconDoubt>) {
        if request != self.doubts_request {
            return;
        }
        self.doubts = doubts;
    }

    fn showing_lexicon(&self) -> bool {
        self.main_window_visible && self.selected_tab == AppTab::Lexicon
    }
}

/// Sample data for preview pictures and interface tests.
impl AppState {
    pub(crate) fn seed_learning_preview(&mut self) {
        CommonWords::install(COMMON_WORDS);
        if let Ok(mut store) = self.store.lock() {
            if !store.learned.is_empty() {
                return;
            }
            let mut odd = qingyu_core::LexiconEntry::new("WorkBuddy");
            odd.category = qingyu_core::LexiconCategory::Custom;
            odd.aliases = vec!["Telegram".into()];
            odd.history_aliases = odd.aliases.clone();
            store.entries.insert(0, odd);
            store.learn(&[
                EditPair::new("terroberg", "TaroBird", true), EditPair::new("gutuup", "GitHub", true),
                EditPair::new("云栖录", "云栖木", true), EditPair::new("boat", "Bot", false),
            ], false, false);
        }
        self.sync_from_store();
        if let Some(words) = CommonWords::shared() {
            self.doubts = LexiconDoubt::find(&self.entries, &[], &self.learned, words, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::PreviewConfig;
    use qingyu_core::{AppPalette, EngineLocation, InterfaceLanguage};

    fn app() -> AppState {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut state = AppState::new(Some(dir), Some(PreviewConfig {
            dark: false,
            language: InterfaceLanguage::ZhHans,
            palette: AppPalette::MonoWarmGray,
            pearl: qingyu_core::PearlColour::Dawn,
            page_height: None,
        }), false);
        CommonWords::install(COMMON_WORDS);
        state.hud_mode = HUDMode::Hidden;
        state.is_floating_panel_visible = false;
        state
    }

    fn corrected(state: &mut AppState, typed: &str, kept: &str) {
        let result = EditResult { typed: typed.into(), raw: typed.into(), kept: kept.into(), hasty: false };
        let _ = state.tx.send(AppMsg::Corrected(state.learning_epoch, vec![result]));
        state.tick(&egui::Context::default());
    }

    fn knows(state: &AppState, from: &str, to: &str) -> bool {
        state.entries.iter().any(|e| e.term == to && e.aliases.iter().any(|a| a == from))
    }

    fn news(state: &AppState) -> Option<&LearningNews> {
        match &state.hud_mode {
            HUDMode::Notice(notice) => Some(&notice.news),
            _ => None,
        }
    }

    #[test]
    fn changing_privacy_drops_queued_and_in_flight_corrections() {
        let mut state = app();
        let epoch = state.learning_epoch;
        let edit = EditResult { typed: "打开 terroberg 看看".into(), raw: "打开 terroberg 看看".into(),
            kept: "打开 TaroBird 看看".into(), hasty: false };
        state.tx.send(AppMsg::Corrected(epoch, vec![edit])).unwrap();
        state.settings.private_app_bundle_ids.push("new.private".into());
        state.persist_settings();
        state.tx.send(AppMsg::Judged(epoch, vec![EditPair::new("terroberg", "TaroBird", true)], false)).unwrap();
        state.tick(&egui::Context::default());
        assert!(!knows(&state, "terroberg", "TaroBird"));
        corrected(&mut state, "打开 terroberg 看看", "打开 TaroBird 看看");
        assert!(knows(&state, "terroberg", "TaroBird"));
    }

    #[test]
    fn a_correction_is_learned_announced_and_can_be_undone() {
        let mut state = app();
        corrected(&mut state, "打开 terroberg 看看", "打开 TaroBird 看看");
        assert!(knows(&state, "terroberg", "TaroBird") && state.is_floating_panel_visible);
        assert!(matches!(news(&state), Some(LearningNews::Learned(items)) if items.len() == 1));
        state.act_on_notice();
        assert!(!knows(&state, "terroberg", "TaroBird"));
        assert!(state.hud_mode.is_hidden() && !state.is_floating_panel_visible);
        corrected(&mut state, "打开 terroberg 看看", "打开 TaroBird 看看");
        assert!(!knows(&state, "terroberg", "TaroBird") && news(&state).is_none(), "undone once means never again");
    }

    /// With polishing on, the model that reads the dictations says which corrections are names.
    #[test]
    fn the_polish_model_decides_what_is_worth_remembering() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (tx, seen) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            // Do not let incoming().zip(...) block waiting for a fourth connection.
            for verdict in ["[\"时砚\"]", "[null]", "sorry"] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let (mut body, mut chunk) = (String::new(), [0u8; 8192]);
                while !body.contains("]}") && !body.ends_with("}") {
                    let n = stream.read(&mut chunk).unwrap();
                    assert!(n > 0, "incomplete loopback request");
                    body.push_str(&String::from_utf8_lossy(&chunk[..n]));
                }
                let reply = serde_json::json!({"choices": [{"finish_reason": "stop", "message": {"content": verdict}}]}).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                tx.send(body).unwrap();
            }
        });
        let mut state = app();
        state.settings.select_rewrite_preset("custom");
        let mut config = state.settings.rewrite_config(Some("custom"));
        config.endpoint = format!("http://{address}/v1/chat/completions");
        config.model = "test".into();
        state.settings.set_rewrite_config(config, Some("custom"));
        state.settings.ai_polish_enabled = true;
        state.persist_settings();
        let correct = |state: &mut AppState, typed: &str, kept: &str| {
            corrected(state, typed, kept);
            let body = seen.recv_timeout(Duration::from_secs(10)).expect("the model is asked");
            assert!(!body.contains("上午"), "only the corrected words are sent: {body}");
            for _ in 0..200 {
                std::thread::sleep(Duration::from_millis(10));
                let before = state.learned.len();
                state.tick(&egui::Context::default());
                if state.store.lock().unwrap().learned.len() > before {
                    break;
                }
            }
        };
        correct(&mut state, "实验负责上午的会", "时砚负责上午的会");
        let entry = state.entries.iter().find(|e| e.term == "时砚").expect("learned");
        assert!(entry.aliases.is_empty() && entry.heard_as == ["实验"]);
        correct(&mut state, "上午一起打球吧", "上午一起大球吧");
        assert!(!state.entries.iter().any(|e| e.term.contains("大球")));
        let log = state.store.lock().unwrap().learned.clone();
        assert!(log.iter().any(|i| i.to.contains("大球") && i.declined && i.state == LearnedState::Waiting), "{log:?}");
        correct(&mut state, "上午看 gutuup 吧", "上午看 GitHub 吧");
        server.join().unwrap();
        assert!(knows(&state, "gutuup", "GitHub"), "the rules decide when the model does not");
    }

    #[test]
    fn a_notice_waits_for_the_dictation_and_goes_away_by_itself() {
        let mut state = app();
        let busy = HUDMode::Transcribing { engine_label: "test".into(), location: EngineLocation::Local, is_polishing: false };
        state.hud_mode = busy;
        corrected(&mut state, "打开 terroberg 看看", "打开 TaroBird 看看");
        assert!(knows(&state, "terroberg", "TaroBird") && matches!(state.hud_mode, HUDMode::Transcribing { .. }));
        state.hud_mode = HUDMode::Hidden;
        state.tick(&egui::Context::default());
        assert!(news(&state).is_some());
        if let HUDMode::Notice(notice) = &mut state.hud_mode {
            notice.shown_at = Instant::now().checked_sub(NOTICE_TIME).unwrap();
        }
        state.is_dragging_hud = true;
        state.tick(&egui::Context::default());
        assert!(news(&state).is_some(), "it stays while it is being moved");
        state.is_dragging_hud = false;
        state.preserved_audio_path = Some("kept.wav".into());
        state.cancel_transcription();
        assert!(state.hud_mode.is_hidden() && state.preserved_audio_path.is_some(), "closing it touches nothing else");
        state.hud_mode = HUDMode::Notice(LearningNotice::new(LearningNews::Learned(Vec::new())));
        if let HUDMode::Notice(notice) = &mut state.hud_mode {
            notice.shown_at = Instant::now().checked_sub(NOTICE_TIME).unwrap();
        }
        state.tick(&egui::Context::default());
        assert!(state.hud_mode.is_hidden() && !state.is_floating_panel_visible);
    }

    #[test]
    fn changing_our_correction_back_takes_the_rule_away() {
        let mut state = app();
        corrected(&mut state, "打开 terroberg 看看", "打开 TaroBird 看看");
        state.hud_mode = HUDMode::Hidden;
        let result = EditResult {
            typed: "打开 TaroBird 看看".into(), raw: "打开 terroberg 看看".into(),
            kept: "打开 terroberg 看看".into(), hasty: false,
        };
        state.learn_from(vec![result]);
        state.tick(&egui::Context::default());
        assert!(!knows(&state, "terroberg", "TaroBird"));
        assert!(matches!(news(&state), Some(LearningNews::Forgotten(item)) if item.to == "TaroBird"));
        state.act_on_notice();
        assert_eq!(state.open_main_tab, Some(AppTab::Lexicon));
    }

    #[test]
    fn nothing_is_learned_or_shown_against_the_settings() {
        let mut state = app();
        state.settings.show_floating_hud = false;
        state.persist_settings();
        corrected(&mut state, "打开 terroberg 看看", "打开 TaroBird 看看");
        assert!(knows(&state, "terroberg", "TaroBird") && state.hud_mode.is_hidden() && state.waiting_notice.is_none());
        state.settings.learn_from_edits = false;
        state.persist_settings();
        corrected(&mut state, "看 gutuup 吧", "看 GitHub 吧");
        assert!(!knows(&state, "gutuup", "GitHub"));

        let mut target = FocusSnapshot {
            target: qingyu_core::FocusTarget::new(1, "notepad.exe", "Notepad"),
            is_password: false, element_runtime_id: None, caret: None, hwnd: 1, is_elevated: false,
        };
        assert!(!state.watches_edits(&target));
        state.settings.learn_from_edits = true;
        assert!(state.watches_edits(&target));
        target.is_password = true;
        assert!(!state.watches_edits(&target));
        target.is_password = false;
        target.target.bundle_id = "keepass.exe".into();
        assert!(!state.watches_edits(&target));
    }

    #[test]
    fn optional_suggestions_do_not_interrupt_dictation() {
        let mut state = app();
        let doubts: Vec<_> = ["a", "b", "c"]
            .map(|from| LexiconDoubt { from: from.into(), to: "Bot".into(), odd_rule: false, count: 1 })
            .into();
        state.doubts_found(9, doubts.clone());
        assert!(state.doubts.is_empty(), "an outdated answer is ignored");
        state.selected_tab = AppTab::Lexicon;
        state.doubts_found(0, doubts.clone());
        assert!(state.doubts.len() == 3 && state.waiting_notice.is_none());
        state.selected_tab = AppTab::Sandbox;
        state.doubts_found(0, doubts[..2].to_vec());
        assert!(state.waiting_notice.is_none());
        state.doubts_found(0, doubts.clone());
        assert_eq!(state.doubts, doubts);
        assert!(state.waiting_notice.is_none());
    }
}
