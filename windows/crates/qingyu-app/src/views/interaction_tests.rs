//! Clicks through the settings pages headlessly: text is located in the painted output, then
//! pointer events are sent to it. Uses preview state, so no files, keys or network are touched.

use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, ViewportCommand, ViewportId};
use qingyu_core::{
    AppPalette, AppSettings, ASREngineMode, CredentialStorageMode, InterfaceLanguage, PunctuationStyle,
    RewriteIntensity, SceneMode, SecretSlot,
};

use crate::state::{AppState, AppTab, EnginesPage, LauncherState, PreviewConfig};
use crate::theme::Theme;

const SCREEN: egui::Vec2 = vec2(1180.0, 1500.0);

struct Page {
    ctx: egui::Context,
    theme: Theme,
    state: AppState,
    time: f64,
    texts: Vec<(String, Rect)>,
    /// What the page asked of its window since the last `take_commands`.
    commands: Vec<ViewportCommand>,
    /// Shows the quick panel instead of the main window.
    panel: bool,
    screen: egui::Vec2,
}

impl Page {
    fn open(tab: AppTab) -> Self {
        Self::open_in(tab, AppPalette::MonoWarmGray)
    }

    fn open_in(tab: AppTab, palette: AppPalette) -> Self {
        let dir = std::env::temp_dir().join(format!("qingyu-ui-test-{}", uuid::Uuid::new_v4().simple()));
        let cfg = PreviewConfig {
            dark: false,
            language: InterfaceLanguage::ZhHans,
            palette,
            pearl: qingyu_core::PearlColour::Dawn,
            page_height: None,
        };
        let mut state = AppState::new(Some(dir), Some(cfg), false);
        state.selected_tab = tab;
        state.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        state.persist_settings();
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(egui::FontFamily::Name(crate::theme::FONT_BOLD.into()), prop);
        ctx.set_fonts(fonts);
        let theme = Theme::new(palette, qingyu_core::PearlColour::Dawn, false);
        let mut page = Self { ctx, theme, state, time: 0.0, texts: Vec::new(), commands: Vec::new(), panel: false, screen: SCREEN };
        page.frame(Vec::new());
        page.frame(Vec::new());
        page
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.frame_with_modifiers(events, Modifiers::NONE);
    }

    fn frame_with_modifiers(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.time += 0.2;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.screen)),
            time: Some(self.time),
            modifiers,
            events,
            ..Default::default()
        };
        let (theme, state, panel) = (&self.theme, &mut self.state, self.panel);
        let output = self.ctx.run(input, |ctx| if panel { show_panel(ctx, theme, state) } else { super::main_window::render_main_window(ctx, theme, state) });
        self.commands.extend(output.viewport_output[&ViewportId::ROOT].commands.iter().cloned());
        self.texts.clear();
        for clipped in output.shapes {
            collect_text(&clipped.shape, &mut self.texts);
        }
        // egui paints this warning over the window in debug builds.
        assert!(!self.texts.iter().any(|(t, _)| t.contains("use of widget ID")), "two widgets share an ID");
    }

    /// Text right of the sidebar, in reading order.
    fn find(&self, text: &str) -> Vec<Rect> {
        let mut found: Vec<Rect> = self
            .texts
            .iter()
            .filter(|(t, r)| t == text && r.left() > self.theme.sidebar_width())
            .map(|(_, r)| *r)
            .collect();
        found.sort_by(|a, b| a.top().total_cmp(&b.top()).then(a.left().total_cmp(&b.left())));
        found
    }

    fn shows(&self, text: &str) -> bool {
        !self.find(text).is_empty()
    }

    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![Event::PointerGone]);
        self.frame(Vec::new());
    }

    /// Window commands sent since the last call, without the ones egui sends on its own.
    fn take_commands(&mut self) -> Vec<ViewportCommand> {
        use ViewportCommand::{Close, Maximized, Minimized, StartDrag};
        let mut commands = std::mem::take(&mut self.commands);
        commands.retain(|c| matches!(c, Close | Maximized(_) | Minimized(_) | StartDrag));
        commands
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![button(from, true)]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![button(to, false)]);
        self.frame(vec![Event::PointerGone]);
    }

    #[track_caller]
    fn rect(&self, text: &str) -> Rect {
        *self.find(text).first().unwrap_or_else(|| {
            let shown: Vec<_> = self.texts.iter().map(|(t, _)| t.as_str()).collect();
            panic!("“{text}” is not on the page. Shown: {shown:?}")
        })
    }

    #[track_caller]
    fn click(&mut self, text: &str) {
        let pos = self.rect(text).center();
        self.click_at(pos);
    }

    /// Opens the menu behind a key and picks a line of it.
    #[track_caller]
    fn pick(&mut self, key: &str, item: &str) {
        self.click(key);
        let pos = self.find(item).last().unwrap_or_else(|| panic!("{item} is not behind {key}")).center();
        self.click_at(pos);
    }

    /// Entry in the list of services, left of the details.
    #[track_caller]
    fn click_rail(&mut self, text: &str) {
        let edge = self.theme.sidebar_width() + 24.0 + 120.0;
        let rect = self.find(text).into_iter().find(|r| r.left() < edge).expect(text);
        self.click_at(rect.center());
    }

    /// The switch at the right end of the row with this title.
    #[track_caller]
    fn flip(&mut self, title: &str) {
        let left = self.theme.sidebar_width() + 24.0 + 60.0;
        let row = self.find(title).into_iter().find(|r| r.left() < left).expect(title);
        self.click_at(pos2(SCREEN.x - 24.0 - 16.0 - 20.0, row.bottom() + 1.0));
    }

    fn stored(&self) -> AppSettings {
        self.state.store.lock().unwrap().settings.clone()
    }
}

/// The quick panel, where the page would be. Its choices are applied as in the app.
fn show_panel(ctx: &egui::Context, theme: &Theme, state: &mut AppState) {
    use crate::quick_panel::{render_quick_panel, QuickPanelAction};
    let mut actions = Vec::new();
    egui::CentralPanel::default().show(ctx, |ui| ui.horizontal_top(|ui| {
        ui.add_space(theme.sidebar_width() + 40.0);
        actions = render_quick_panel(ui, theme, state, true, true, "test_panel");
    }));
    for action in actions {
        match action {
            QuickPanelAction::SetTranslation(language) => assert!(!state.choose_everyday_translation(language)),
            QuickPanelAction::SetTone(tone) => assert!(!state.choose_everyday_tone(tone)),
            other => panic!("{other:?}"),
        }
    }
}

fn collect_text(shape: &Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_text(s, out)),
        Shape::Text(text) => {
            out.push((text.galley.job.text.clone(), text.galley.rect.translate(text.pos.to_vec2())));
        }
        _ => {}
    }
}

#[test]
fn focus_card_resolves_once_and_new_session_resets_to_copy() {
    use crate::hud::{render_focus_mismatch_card, HudAction};
    use crate::state::{FocusMismatchPrompt, FocusMismatchResolution::*};
    use egui::Key;
    use qingyu_core::FocusTarget;
    use qingyu_platform::FocusSnapshot;

    let page = Page::open(AppTab::Engines);
    let session = page.state.build_showcase_session("测试", SceneMode::General, "Notes", 1);
    let snapshot = |pid, app| FocusSnapshot {
        target: FocusTarget::new(pid, "test.exe", app),
        is_password: false, element_runtime_id: None, caret: None, hwnd: 1, is_elevated: false,
    };
    let mut prompt = FocusMismatchPrompt {
        text: session.edited_text.clone(), raw_text: session.raw_text.clone(),
        style: session.primary_style, session, expected: snapshot(10, "Notes"), actual: snapshot(20, "Browser"),
    };
    let press = |prompt: &FocusMismatchPrompt, key| {
        let mut actions = vec![];
        let events = [true, false].into_iter().map(|pressed| Event::Key {
            key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE,
        }).collect();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            focused: true, events, ..Default::default()
        };
        let _ = page.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_focus_mismatch_card(ui, &page.theme, prompt, true, &mut actions)
            });
        });
        actions.into_iter().filter_map(|action| match action {
            HudAction::ResolveFocusMismatch(choice) => Some(choice),
            _ => None,
        }).collect::<Vec<_>>()
    };
    assert!(press(&prompt, Key::ArrowDown).is_empty());
    assert_eq!(press(&prompt, Key::Enter), [InsertIntoActual]);
    prompt.session.id = uuid::Uuid::new_v4();
    assert_eq!(press(&prompt, Key::Enter), [CopyOnly]);
    assert!(press(&prompt, Key::ArrowUp).is_empty());
    assert_eq!(press(&prompt, Key::Enter), [ReturnToExpected]);
}

#[test]
fn cancel_key_editor_is_independent_and_can_restore_escape() {
    use qingyu_core::CustomHotkey;
    let mut page = Page::open(AppTab::Shortcuts);
    let original = page.stored().hotkey_title();
    let key = CustomHotkey { key: 75, modifiers: 5, hold: false };
    page.pick("Esc", "更改按键…");
    assert!(page.state.capturing_cancel_key);
    page.state.hotkey_draft = Some(CustomHotkey { key: 32, modifiers: 2, hold: false });
    page.frame(vec![]);
    assert!(page.shows("与听写快捷键重复"));
    assert!(!page.shows("保存"));
    page.state.hotkey_draft = Some(key);
    page.frame(vec![]);
    page.click("保存");
    assert_eq!(page.stored().active_cancel_hotkey(), key);
    assert!(page.shows("Ctrl+Shift+K"));
    page.pick("Ctrl+Shift+K", "更改按键…");
    page.click("取消");
    assert_eq!(page.stored().active_cancel_hotkey(), key);
    page.pick("Ctrl+Shift+K", "恢复 Esc");
    assert!(page.shows("Esc"));
    assert_eq!(page.stored().active_cancel_hotkey(), CustomHotkey::ESCAPE);
    assert_eq!(page.stored().hotkey_title(), original);
}

#[test]
fn feature_shortcuts_are_recorded_added_changed_and_removed() {
    use qingyu_core::{CustomHotkey, DictationAction::{Style, Translate, TranslateInStyle}, RewriteToneStyle::{Strict, Warm}, TranslationLanguage::*};
    let mut page = Page::open(AppTab::Shortcuts);
    let trigger = page.stored().hotkey_title();
    // The match on the same line as the given choice.
    let on_row = |page: &Page, choice: &str, text: &str| {
        let line = page.rect(choice).center().y;
        page.find(text).into_iter().find(|r| (r.center().y - line).abs() < 12.0).unwrap_or_else(|| panic!("{text} next to {choice}")).center()
    };
    let key = |key| CustomHotkey { key, modifiers: 2, hold: false };
    assert!(page.shows("English") && page.shows("温暖亲和"), "one of each is always listed");

    // The first translation.
    let record = on_row(&page, "English", "录制快捷键");
    page.click_at(record);
    assert!(page.state.capturing_action == Some(Translate(English)) && !page.state.capturing_cancel_key);
    page.state.hotkey_draft = Some(key(32));
    page.frame(vec![]);
    assert!(page.shows("与听写快捷键重复") && !page.shows("保存"));
    page.state.hotkey_draft = Some(key(49));
    page.frame(vec![]);
    page.click("保存");
    assert_eq!(page.stored().active_dictation_shortcuts(), [(Translate(English), key(49))]);
    assert_eq!(page.stored().hotkey_title(), trigger, "the dictation key stays");
    assert!(page.shows("还没有配置 AI 润色，这些键暂时用不了"));

    // One more. It cannot take a key that is in use, and is only listed once it has its own.
    page.click("添加翻译或风格");
    page.click("风格：严谨专业");
    page.state.hotkey_draft = Some(key(49));
    page.frame(vec![]);
    assert!(page.shows("与「翻译成 English」的按键重复") && !page.shows("保存"));
    page.click("取消");
    assert!(!page.shows("严谨专业") && page.stored().added_shortcuts().is_empty());
    page.click("添加翻译或风格");
    page.click("风格：严谨专业");
    page.state.hotkey_draft = Some(key(50));
    page.frame(vec![]);
    page.click("保存");
    assert_eq!(page.stored().hotkey_for(Style(Strict)), Some(key(50)));

    // Another language for the same key, then held to talk.
    page.click("English");
    page.click("日本語");
    let title = |k: CustomHotkey| k.title();
    page.pick(&title(key(49)), "按住说话");
    assert_eq!(page.stored().hotkey_for(Translate(Japanese)), Some(CustomHotkey { hold: true, ..key(49) }));

    let link = page.rect("去设置"); // Its box starts where the line does.
    page.click_at(pos2(link.right() - 6.0, link.center().y));
    assert_eq!(page.state.selected_tab, AppTab::Engines);
    page.state.selected_tab = AppTab::Shortcuts;
    page.frame(vec![]);
    page.pick(&title(key(49)), "清除");
    page.pick(&title(key(50)), "删除");
    assert_eq!(page.stored().dictation_shortcuts.iter().map(|s| (s.action, s.hotkey)).collect::<Vec<_>>(),
               [(Translate(Japanese), None), (Style(Warm), None), (TranslateInStyle(English, Warm), None)]);
}

#[test]
fn quick_panel_sets_the_language_and_the_tone_separately() {
    use qingyu_core::{DictationAction::{Translate, TranslateInStyle}, RewriteToneStyle::Warm, TranslationLanguage::{self, *}};
    let mut page = Page::open(AppTab::Home);
    page.state.settings.select_rewrite_preset("custom");
    let mut config = page.state.settings.rewrite_config(Some("custom"));
    (config.endpoint, config.model) = ("http://127.0.0.1:9/v1/chat/completions".into(), "test".into());
    page.state.settings.set_rewrite_config(config, Some("custom"));
    page.state.settings.ai_polish_enabled = false;
    page.state.settings.rewrite_tone_style = qingyu_core::RewriteToneStyle::None;
    page.state.persist_settings();
    page.panel = true;
    page.frame(vec![]);
    // The app's window is only as large as the panel, and both lists have to fit in it.
    let bottom = page.rect("打开主窗口").bottom() + 28.0;
    page.screen = vec2(page.theme.sidebar_width() + 56.0 + page.theme.quick_panel_width(), bottom);
    page.frame(vec![]);
    let listed = |page: &mut Page, current: &str, names: Vec<String>| {
        page.click(current);
        page.frame(vec![]);
        for name in names {
            assert!(page.find(&name).iter().any(|r| r.top() > 0.0 && r.bottom() < bottom), "{name} is cut off");
        }
        page.click_at(page.rect("打开主窗口").center() - vec2(0.0, 24.0)); // Closes it.
    };
    listed(&mut page, "不翻译", TranslationLanguage::ALL.iter().map(|l| l.title().to_owned()).collect());
    listed(&mut page, "不选风格", qingyu_core::RewriteToneStyle::ALL[1..].iter().map(|t| t.title()).collect());
    page.click("不翻译");
    page.click("English");
    assert_eq!(page.stored().everyday_action(), Some(Translate(English)));
    assert!(page.shows("不选风格"), "the tone stays as it was");
    page.click("不选风格");
    page.click("温暖亲和");
    assert_eq!(page.stored().everyday_action(), Some(TranslateInStyle(English, Warm)));
    page.click("English");
    page.click("日本語");
    assert_eq!(page.stored().everyday_action(), Some(TranslateInStyle(Japanese, Warm)));
    page.click("日本語");
    page.click("不翻译");
    assert_eq!((page.stored().everyday_action(), page.stored().everyday_tone()), (None, Warm));
}

#[test]
fn one_shortcut_can_translate_in_a_style() {
    use qingyu_core::{CustomHotkey, DictationAction::TranslateInStyle, RewriteToneStyle::{Strict, Warm}, TranslationLanguage::*};
    let mut page = Page::open(AppTab::Shortcuts);
    let key = |key| CustomHotkey { key, modifiers: 2, hold: false };
    // In the row at this height.
    let click = |page: &mut Page, line: f32, text: &str| {
        let found = page.find(text).into_iter().find(|r| (r.center().y - line).abs() < 12.0);
        let pos = found.unwrap_or_else(|| panic!("{text} at {line}")).center();
        page.click_at(pos);
    };
    let row = page.rect("翻译＋风格").center().y;
    click(&mut page, row, "录制快捷键");
    page.state.hotkey_draft = Some(key(49));
    page.frame(vec![]);
    page.click("保存");
    assert_eq!(page.stored().active_dictation_shortcuts(), [(TranslateInStyle(English, Warm), key(49))]);

    // The language and the style each have their own list. Without a polish service a note now stands above them.
    let row = page.rect("翻译＋风格").center().y;
    click(&mut page, row, "English");
    page.click("日本語");
    assert_eq!(page.stored().hotkey_for(TranslateInStyle(Japanese, Warm)), Some(key(49)));
    click(&mut page, row, "温暖亲和");
    page.click("严谨专业");
    assert_eq!(page.stored().active_dictation_shortcuts(), [(TranslateInStyle(Japanese, Strict), key(49))]);

    // Another one, whose language is chosen before its key.
    page.click("添加翻译或风格");
    let item = page.find("翻译＋风格").into_iter().last().unwrap().center();
    page.click_at(item);
    assert_eq!(page.state.capturing_action, Some(TranslateInStyle(English, Warm)));
    let added = page.rect("按下快捷键，Esc 取消").center().y;
    click(&mut page, added, "English");
    page.click("한국어");
    assert_eq!(page.state.capturing_action, Some(TranslateInStyle(Korean, Warm)));
    page.state.hotkey_draft = Some(key(50));
    page.frame(vec![]);
    page.click("保存");
    assert_eq!(page.stored().added_shortcuts().iter().map(|s| (s.action, s.hotkey)).collect::<Vec<_>>(),
               [(TranslateInStyle(Korean, Warm), Some(key(50)))]);
    assert_eq!(page.stored().hotkey_for(TranslateInStyle(Japanese, Strict)), Some(key(49)));
}

#[test]
fn every_key_can_be_set_on_the_first_page() {
    use qingyu_core::{CustomHotkey, DictationAction::{Style, Translate, TranslateInStyle}, RewriteToneStyle::{Strict, Warm}, TranslationLanguage::*};
    let mut page = Page::open(AppTab::Home);
    let key = |key| CustomHotkey { key, modifiers: 2, hold: false };
    let record = |page: &mut Page, name: &str| {
        let line = page.rect(name).center().y;
        let near = |r: &Rect| (r.center().y - line).abs();
        let pos = page.find("录制快捷键").into_iter().min_by(|a, b| near(a).total_cmp(&near(b))).expect(name).center();
        page.click_at(pos);
    };
    let lines = ["说话", "风格", "翻译", "翻译＋风格"].map(|name| page.rect(name).top());
    assert!(lines.is_sorted(), "talking first, and what leaves the language alone before what does not: {lines:?}");
    assert!(page.shows("说什么写什么，口水词去掉"));

    record(&mut page, "翻译");
    assert_eq!(page.state.capturing_action, Some(Translate(English)));
    page.state.hotkey_draft = Some(key(32));
    page.frame(vec![]);
    assert!(page.shows("与听写快捷键重复") && !page.shows("保存"));
    page.state.hotkey_draft = Some(key(49));
    page.frame(vec![]);
    page.click("保存");
    record(&mut page, "风格");
    page.click("取消");
    assert!(!page.state.capturing_hotkey);
    record(&mut page, "翻译＋风格");
    page.state.hotkey_draft = Some(key(50));
    page.frame(vec![]);
    page.click("按住说话");
    page.click("保存");
    assert_eq!(page.stored().active_dictation_shortcuts(),
               [(Translate(English), key(49)), (TranslateInStyle(English, Warm), CustomHotkey { hold: true, ..key(50) })]);
    assert!(page.shows("还没有配置 AI 润色，这些键暂时用不了"));

    // The first of the two lists with this tone belongs to the key for a tone.
    page.click("温暖亲和");
    page.click("严谨专业");
    assert!(page.stored().dictation_shortcuts.iter().any(|s| s.action == Style(Strict)));
    page.pick(&key(49).title(), "清除");
    assert_eq!(page.stored().hotkey_for(Translate(English)), None);

    // The key to talk with has the same menu as on its own page.
    let first = page.stored().hotkey_title();
    page.pick(&first, "录制快捷键…");
    assert!(page.state.capturing_hotkey && page.state.capturing_action.is_none());
    page.state.hotkey_draft = Some(key(75));
    page.frame(vec![]);
    page.click("保存");
    assert_eq!(page.stored().active_hotkey(), Some(key(75)));

    page.state.settings.dictation_translation = Some(Japanese);
    page.frame(vec![]);
    assert!(page.shows("翻译成 日本語"), "says so when talking translates as well");
}

#[test]
fn custom_shortcut_can_be_saved_cancelled_and_reselected() {
    use qingyu_core::{CustomHotkey, HotkeyTriggerMode};
    let mut page = Page::open(AppTab::Shortcuts);
    let mut k = CustomHotkey { key: 75, modifiers: 5, hold: false };
    let first = page.stored().hotkey_title();
    page.pick(&first, "录制快捷键…");
    assert!(page.state.capturing_hotkey);
    page.state.hotkey_draft = Some(k);
    page.frame(vec![]);
    page.click("按住说话");
    page.click("保存");
    k.hold = true;
    assert_eq!(page.stored().active_hotkey(), Some(k));
    assert_eq!(page.stored().hotkey_mode, HotkeyTriggerMode::PushToTalk);
    page.pick("Ctrl+Shift+K", "右 Ctrl × 2");
    assert_eq!(page.stored().active_hotkey(), None);
    page.pick("右 Ctrl × 2", "录制快捷键…");
    page.click("取消");
    page.pick("右 Ctrl × 2", "Ctrl+Shift+K");
    assert_eq!(page.stored().active_hotkey(), Some(k));
    assert_eq!(page.stored().hotkey_title(), "Ctrl+Shift+K");
    page.pick("Ctrl+Shift+K", "按键切换");
    assert_eq!(page.stored().active_hotkey(), Some(CustomHotkey { hold: false, ..k }));
}

#[test]
fn right_ctrl_and_terminal_paste_are_independent_settings() {
    use qingyu_core::{HotkeyPreset, HotkeyTriggerMode, TerminalPaste};
    let mut page = Page::open(AppTab::Shortcuts);
    assert_eq!(page.stored().terminal_paste, TerminalPaste::CtrlV);
    let first = page.stored().hotkey_title();
    page.pick(&first, "右 Ctrl × 2");
    assert_eq!(page.stored().hotkey_preset, HotkeyPreset::RightControlDoubleTap);
    assert_eq!(page.stored().hotkey_mode, HotkeyTriggerMode::Toggle);
    for shortcut in [TerminalPaste::ShiftInsert, TerminalPaste::CtrlShiftV, TerminalPaste::CtrlV] {
        page.click(shortcut.label());
        assert_eq!(page.stored().terminal_paste, shortcut);
        assert_eq!(page.stored().hotkey_preset, HotkeyPreset::RightControlDoubleTap);
    }
}

#[test]
fn terminal_process_list_is_user_editable() {
    let mut page = Page::open(AppTab::Shortcuts);
    assert!(page.stored().terminal_process_names.iter().any(|p| p == "emacs.exe"));
    page.screen.y = 2400.0;
    // Two chips keep the row of buttons below them on screen.
    page.state.settings.terminal_process_names = vec!["emacs.exe".into(), "cmd.exe".into()];
    page.frame(vec![]);
    assert!(!page.shows("添加进程名（如 emacs.exe）"));
    page.click("适用应用");
    assert!(page.shows("添加进程名（如 emacs.exe）"));

    // Hand-edited duplicates must not clash on widget IDs; `frame` fails on egui's warning.
    page.state.settings.terminal_process_names.push("emacs.exe".into());
    page.frame(vec![]);
    page.state.settings.terminal_process_names.pop();
    page.frame(vec![]);

    page.state.new_terminal_app_draft = "emacs-29.4".into();
    page.frame(vec![]);
    page.click("添加");
    assert!(page.stored().terminal_process_names.iter().any(|p| p.eq_ignore_ascii_case("emacs-29.4.exe")));
    let count = page.stored().terminal_process_names.len();

    // The same entry in another case is not added again.
    page.state.new_terminal_app_draft = "EMACS-29.4.EXE".into();
    page.frame(vec![]);
    page.click("添加");
    assert_eq!(page.stored().terminal_process_names.len(), count);

    // The × on a chip drops only that entry.
    let close = page.rect("emacs-29.4.exe").right_center() + vec2(12.0, 0.0);
    page.click_at(close);
    assert!(!page.stored().terminal_process_names.iter().any(|p| p.eq_ignore_ascii_case("emacs-29.4.exe")));

    page.state.new_terminal_app_draft = "MyTerm".into();
    page.frame(vec![]);
    page.click("添加");
    assert!(page.stored().terminal_process_names.iter().any(|p| p.eq_ignore_ascii_case("myterm.exe")));

    page.click("恢复默认");
    let reset = page.stored().terminal_process_names;
    assert!(!reset.iter().any(|p| p.eq_ignore_ascii_case("myterm.exe")));
    assert!(reset.iter().any(|p| p == "emacs.exe"));
}

#[test]
fn local_switch_persists_and_never_enables_uploads() {
    use qingyu_core::LocalQwenASRClient;
    let mut page = Page::open(AppTab::Engines);
    assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::SHARED_ADDRESS);
    assert!(page.rect("SenseVoice").right() < page.rect("Paraformer").left());
    assert!(page.rect("Paraformer").right() < page.rect("X-ASR").left());
    assert!(page.shows("省内存") && page.shows("建议开润色") && !page.shows("推荐 · 省内存"));
    assert!(page.rect("X-ASR").right() < page.rect("TinyASR").left());
    assert!(page.rect("TinyASR").right() < page.rect("Qwen3-ASR").left());
    page.click("Paraformer");
    assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::PARAFORMER_ADDRESS);
    assert_eq!(page.state.current_asr_title(), "Paraformer");
    // No punctuation from this model, so the polish hint stays up even before the service runs.
    let polish_tip = "出字快、省内存，以中文为主。不加标点，强烈建议开启 AI 润色。";
    for ready in [false, true] {
        page.state.engine_health = qingyu_core::EngineHealth::new(ready, qingyu_core::EngineLocation::Local,
            "Paraformer", "127.0.0.1:18415", None,
            Some(if ready { qingyu_core::LocalServiceState::Shared } else { qingyu_core::LocalServiceState::Offline }));
        page.state.engine_health.is_paraformer = ready;
        page.frame(vec![]);
        page.frame(vec![]);
        assert!(page.shows(polish_tip));
        assert_eq!(page.shows("设置本机 Paraformer"), !ready);
    }
    page.click(polish_tip);
    assert_eq!(page.state.engines_ui.page, EnginesPage::Polish);
    assert!(!page.stored().ai_polish_enabled);
    page.click("语音识别");
    page.click("TinyASR");
    assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::TINY_ASR_ADDRESS);
    assert_eq!(page.state.current_asr_title(), "TinyASR");
    page.state.engine_health = qingyu_core::EngineHealth::new(false, qingyu_core::EngineLocation::Local,
        "TinyASR", "127.0.0.1:18416", None, Some(qingyu_core::LocalServiceState::Offline));
    page.frame(vec![]);
    page.frame(vec![]);
    assert!(page.shows("模型最小，自带标点。准确率稍低，建议开启 AI 润色，帮助纠错。") && page.shows("设置本机 TinyASR"));
    page.click("X-ASR");
    assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::XASR_ADDRESS);
    assert_eq!(page.state.current_asr_title(), "X-ASR");
    assert!(page.shows("中英混说 · 边说边识别，暂不支持日语。"));
    assert!(!page.stored().xasr_inline_preview);
    page.click("在输入框实时预览");
    assert!(page.stored().xasr_inline_preview);
    assert!(!page.stored().allow_external_audio_upload);
    page.click("SenseVoice");
    assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::SENSE_VOICE_ADDRESS);
    assert_eq!(page.state.current_asr_title(), "SenseVoice");
    assert!(!page.shows("在输入框实时预览"));
    assert!(!page.state.can_preview_xasr());
    assert!(page.stored().xasr_inline_preview);
    assert!(page.shows("SenseVoice"));
    let tip = "SenseVoice 出字快，建议开启 AI 润色，帮助纠错和断句。";
    page.click(tip);
    assert_eq!(page.state.engines_ui.page, EnginesPage::Polish);
    assert!(!page.stored().ai_polish_enabled);
    assert_eq!(page.stored().rewrite_trigger_mode, qingyu_core::RewriteTriggerMode::Always);
    page.click("语音识别");
    page.state.settings.ai_polish_enabled = true;
    page.frame(vec![]);
    assert!(!page.shows(tip));
    page.state.settings.ai_polish_enabled = false;
    page.frame(vec![]);
    assert!(!page.shows("本机千问 Qwen3-ASR 0.6B"));
    assert_eq!(page.stored().asr_mode, ASREngineMode::LocalQwenHTTP);
    assert!(!page.stored().allow_external_audio_upload);
    page.click("Qwen3-ASR");
    assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::SHARED_ADDRESS);
    assert!(!page.state.uses_sense_voice());
}

#[test]
fn sense_voice_setup_links_follow_service_state_even_with_qwen_installed() {
    use qingyu_core::{EngineHealth, EngineLocation, LocalServiceState, LocalQwenASRClient};
    let mut page = Page::open(AppTab::Engines);
    page.click("SenseVoice");
    page.state.local_install.model = Some("qwen".into());
    page.state.local_install.python = Some("python".into());
    for state in [LocalServiceState::Offline, LocalServiceState::Conflict, LocalServiceState::Failed, LocalServiceState::Shared] {
        let ready = state == LocalServiceState::Shared;
        page.state.engine_health = EngineHealth::new(ready, EngineLocation::Local,
            "SenseVoice", "127.0.0.1:18413", None, Some(state));
        page.state.engine_health.is_sense_voice = ready;
        page.frame(Vec::new());
        page.frame(Vec::new());
        assert_eq!(page.find("重新检测").len(), 1);
        assert_eq!(page.shows("SenseVoice 出字快，建议开启 AI 润色，帮助纠错和断句。"), ready);
        if ready {
            assert!(!page.shows("复制安装提示词"));
            assert!(!page.shows("127.0.0.1:18413"));
            page.click("服务与安装");
            assert!(page.shows("127.0.0.1:18413"));
            assert!(page.shows("恢复默认地址"));
        } else {
            assert!(page.shows("服务地址"));
        }
        assert!(page.shows("复制安装提示词"));
        assert_eq!(page.shows("模型下载页"), !ready);
        if ready {
            page.click("服务与安装");
            assert!(!page.shows("127.0.0.1:18413"));
            assert_eq!(page.stored().local_qwen_url, LocalQwenASRClient::SENSE_VOICE_ADDRESS);
        }
        assert!(!page.shows("选择模型文件夹") && !page.shows("开启常驻"));
    }
    page.state.local_prompt_copied_at = Some(std::time::Instant::now());
    page.click("Qwen3-ASR");
    assert!(page.state.local_prompt_copied_at.is_none());
}

#[test]
fn browsing_a_speech_service_does_not_switch_to_it() {
    let mut page = Page::open(AppTab::Engines);
    let mode = ASREngineMode::AliyunQwen;
    let mut cfg = page.state.settings.cloud_config(mode);
    cfg.credential_mode = CredentialStorageMode::SessionOnly;
    page.state.settings.set_cloud_config(mode, cfg);

    page.click_rail("阿里千问");
    assert_eq!(page.state.viewed_asr(), mode);
    assert_eq!(page.state.settings.asr_mode, ASREngineMode::LocalQwenHTTP);

    // Not set up yet: the button is there but must not switch.
    page.click("切换到阿里千问");
    assert_eq!(page.state.settings.asr_mode, ASREngineMode::LocalQwenHTTP);

    let recipient = page.state.upload_recipient(mode);
    page.click(&format!("允许向「{recipient}」上传音频"));
    assert!(page.state.settings.is_upload_consented(mode));
    assert!(page.state.save_secret("test-key", mode, SecretSlot::Primary));
    page.frame(Vec::new());
    assert_eq!(page.state.settings.asr_mode, ASREngineMode::LocalQwenHTTP);

    page.click("切换到阿里千问");
    assert_eq!(page.state.settings.asr_mode, mode);
    assert_eq!(page.state.engines_ui.viewed_asr, None);
    assert_eq!(page.stored().asr_mode, mode);

    page.click_rail("本机识别");
    assert_eq!(page.state.settings.asr_mode, mode);
    page.click("切换到本机识别");
    assert_eq!(page.state.settings.asr_mode, ASREngineMode::LocalQwenHTTP);
}

#[test]
fn counseling_picker_updates_examples_and_keeps_the_choice() {
    use qingyu_core::RewriteToneStyle;
    let mut page = Page::open(AppTab::Engines);
    page.state.engines_ui.page = EnginesPage::Polish;
    page.state.engines_ui.model_picker_open = false;
    page.state.settings.ai_polish_enabled = true;
    page.frame(Vec::new());
    page.frame(Vec::new());
    page.click("默认（无风格）");
    page.click("心理咨询");
    assert_eq!(page.stored().rewrite_tone_style, RewriteToneStyle::Counseling);
    for (tier, text) in [
        (RewriteIntensity::Light, "你说你挺委屈的，就是想让我听你把话说完。"),
        (RewriteIntensity::Concise, "你很委屈，只想让我听你说完。"),
        (RewriteIntensity::Natural, "听起来，你心里挺委屈的，只是希望我能听你把话说完。"),
    ] {
        page.click(&tier.title());
        let sample = page.rect(text);
        assert!(sample.right() <= SCREEN.x && sample.bottom() < page.rect("更多设置").top());
        assert_eq!(page.stored().rewrite_tone_style, RewriteToneStyle::Counseling);
    }
    page.click("心理咨询");
    page.click("温暖亲和");
    assert_eq!(page.stored().rewrite_tone_style, RewriteToneStyle::Warm);
    assert!(!page.shows("嗯，你说你挺委屈的，就是想让我听你把话说完。"));
}

#[test]
fn polish_page_separates_switching_from_browsing() {
    let mut page = Page::open(AppTab::Engines);
    for id in ["googleGemini", "deepseek"] {
        let mut cfg = page.state.settings.rewrite_config(Some(id));
        cfg.credential_mode = CredentialStorageMode::SessionOnly;
        cfg.reuse_asr_key = false;
        page.state.settings.set_rewrite_config(cfg, Some(id));
        assert!(page.state.save_llm_secret("test-key", id));
    }
    page.state.select_rewrite_preset("googleGemini");

    page.click("AI 润色");
    assert_eq!(page.state.engines_ui.page, EnginesPage::Polish);
    assert!(page.shows("DeepSeek"), "the models are listed right away, also while AI polish is off");

    page.click("收起");
    assert!(!page.state.engines_ui.model_picker_open);
    assert!(!page.shows("DeepSeek"));
    page.click("更换");
    assert!(page.state.engines_ui.model_picker_open, "the list can be reopened while AI polish is off");

    page.flip("AI 润色");
    assert!(page.state.settings.ai_polish_enabled);
    assert!(page.state.engines_ui.model_picker_open);

    page.click_rail("DeepSeek");
    assert_eq!(page.state.viewed_rewrite_preset_id(), "deepseek");
    assert_eq!(page.state.settings.rewrite_preset_id, "googleGemini");
    page.click("切换到DeepSeek");
    assert_eq!(page.state.settings.rewrite_preset_id, "deepseek");
    assert_eq!(page.stored().rewrite_preset_id, "deepseek");

    for tier in [RewriteIntensity::Concise, RewriteIntensity::Light, RewriteIntensity::Natural] {
        page.click(&tier.title());
        assert_eq!(page.state.settings.rewrite_intensity, tier);
    }
    page.click("展开");
    assert!(page.shows("补充要求"));
    assert!(!page.shows("防跑偏拦截"));

    page.flip("AI 润色");
    assert!(!page.state.settings.ai_polish_enabled);
    assert_eq!(page.stored().rewrite_preset_id, "deepseek", "turning it off keeps the setup");
}

#[test]
fn turning_on_polish_without_a_key_opens_the_model_setup() {
    let mut page = Page::open(AppTab::Engines);
    page.state.select_rewrite_preset("deepseek");
    page.click("AI 润色");
    page.state.engines_ui.model_picker_open = false;
    page.flip("AI 润色");
    assert!(!page.state.settings.ai_polish_enabled);
    assert!(page.state.engines_ui.model_picker_open);
}

#[test]
fn modes_page_saves_every_control() {
    let mut page = Page::open(AppTab::Modes);
    for (title, scene) in [
        ("笔记", SceneMode::Notes),
        ("邮件", SceneMode::Email),
        ("代码", SceneMode::Coding),
        ("聊天", SceneMode::Chat),
        ("通用", SceneMode::General),
        ("自动", SceneMode::Auto),
    ] {
        page.click(title);
        assert_eq!(page.state.settings.default_scene, scene, "{title}");
        assert_eq!(page.stored().default_scene, scene, "{title}");
    }

    let chat_only = "只在聊天时用这种标点";
    for style in [PunctuationStyle::Spaced, PunctuationStyle::Minimal, PunctuationStyle::Standard] {
        page.click(&style.title());
        assert_eq!(page.state.settings.punctuation_style, style);
        assert_eq!(page.shows(chat_only), style != PunctuationStyle::Standard);
    }

    let switches: [(&str, fn(&AppSettings) -> bool); 4] = [
        ("中英文之间加空格", |s| s.auto_space_cjk),
        ("统一成中文标点", |s| s.normalize_punctuation),
        ("去掉口水词", |s| s.remove_fillers),
        ("自动分点", |s| s.auto_bulleted_list),
    ];
    for (title, read) in switches {
        let before = read(&page.state.settings);
        page.flip(title);
        assert_eq!(read(&page.state.settings), !before, "{title}");
        assert_eq!(read(&page.stored()), !before, "{title}");
    }

    for (title, detects, applies) in [("自动改", true, true), ("只提示", true, false), ("关", false, false)] {
        page.click(title);
        assert_eq!(page.state.settings.apply_self_correction, detects, "{title}");
        assert_eq!(page.state.settings.auto_apply_high_risk_edits, applies, "{title}");
    }
}

#[test]
fn clearing_history_asks_first() {
    let mut page = Page::open(AppTab::History);
    let count = page.state.history.len();
    assert!(count > 0);
    // Left of the window buttons.
    let bin = pos2(SCREEN.x - 3.0 * 46.0 - 10.0 - 16.0, page.rect("历史记录").center().y);
    page.click_at(bin);
    assert_eq!(page.state.history.len(), count);
    page.click("取消");
    assert!(!page.shows("确认清空") && page.shows("搜索内容或应用"));
    page.click_at(bin);
    assert_eq!(page.state.history.len(), count);
    page.click("确认清空");
    assert!(page.state.history.is_empty());
}

#[test]
fn a_history_line_opens_to_show_how_it_came_about() {
    let mut page = Page::open(AppTab::History);
    page.state.history[1].raw_text = "嗯，原来是这样说的。".into();
    page.state.store.lock().unwrap().history = page.state.history.clone();
    page.frame(Vec::new());
    let (first, second) = (page.state.history[0].clone(), page.state.history[1].clone());
    assert!(page.shows("今天") && !page.shows("原文：嗯，原来是这样说的。"));
    page.click(second.display_text());
    assert_eq!(page.state.history_open, Some(second.id));
    assert!(page.shows("原文：嗯，原来是这样说的。"));
    page.click(second.display_text());
    assert_eq!(page.state.history_open, None);

    let line = page.rect(first.display_text()).center().y;
    page.click_at(pos2(SCREEN.x - 24.0 - 16.0 - 136.0 - 14.0 - 14.0, line));
    assert!(!page.state.history.iter().any(|h| h.id == first.id), "only the line it was clicked on goes away");
    assert!(page.state.history.iter().any(|h| h.id == second.id));
}

#[test]
fn quick_engine_panel_lands_on_the_speech_page() {
    let mut page = Page::open(AppTab::Home);
    page.state.engines_ui.page = EnginesPage::Polish;
    page.state.engines_ui.viewed_asr = Some(ASREngineMode::Groq);
    page.state.engines_ui.model_picker_open = false;
    assert!(page.state.select_quick_engine(ASREngineMode::AliyunQwen));
    assert_eq!(page.state.engines_ui.page, EnginesPage::Speech);
    assert_eq!(page.state.engines_ui.viewed_asr, None);

    page.state.open_rewrite_settings();
    assert_eq!(page.state.engines_ui.page, EnginesPage::Polish);
    assert!(page.state.engines_ui.model_picker_open);
}

/// From the right edge of the window: page margin, row padding, switch, gap, frame of the buttons.
fn row_button_x(from_right: f32) -> f32 {
    SCREEN.x - 24.0 - 16.0 - 32.0 - 8.0 - 2.0 - 14.0 - from_right * 30.0
}

const ROW_SWITCH_X: f32 = SCREEN.x - 24.0 - 16.0 - 16.0;

#[test]
fn dictionary_row_controls_work() {
    let mut page = Page::open(AppTab::Lexicon);
    let entry = page.state.entries.iter().find(|e| e.term == "API").expect("API").clone();
    let current = |page: &Page| page.state.entries.iter().find(|e| e.id == entry.id).cloned();
    page.screen.y = 1400.0;
    page.frame(Vec::new());

    // Folded, a kind only shows a few of its words, all in one piece.
    assert!(!page.shows("API"));
    page.click("技术开发");
    // Selects the row. Its buttons do not exist before, so the click cannot hit one.
    let y = page.rect("API").center().y;
    page.click("API");
    assert_eq!(page.state.selected_lexicon_id, Some(entry.id));

    page.click_at(pos2(ROW_SWITCH_X, y));
    assert_eq!(current(&page).unwrap().enabled, !entry.enabled);
    page.click_at(pos2(ROW_SWITCH_X, y));
    assert_eq!(current(&page).unwrap().enabled, entry.enabled);

    page.click_at(pos2(row_button_x(1.0), y));
    assert_eq!(page.state.lexicon_editor.take().and_then(|m| m.editing_id), Some(entry.id));
    page.frame(Vec::new());

    page.click_at(pos2(row_button_x(0.0), y));
    assert!(current(&page).is_none());
    page.state.undo_lexicon_action();
    page.frame(Vec::new());
    assert!(current(&page).is_some());

    let y = page.rect("API").center().y;
    page.click("API");
    page.click_at(pos2(row_button_x(2.0), y));
    assert_eq!(current(&page).unwrap().pinned, !entry.pinned);

    page.click("技术开发");
    assert!(!page.shows("API"));
    // A search looks into what is folded.
    page.state.lexicon_search = "api".into();
    page.frame(Vec::new());
    page.frame(Vec::new());
    assert!(page.shows("API") && page.shows("技术开发") && !page.shows("联想与短语"));
}

#[test]
fn the_arrow_keys_walk_through_what_is_unfolded() {
    use crate::state::LexiconFold;
    use qingyu_core::LexiconCategory;
    let mut page = Page::open(AppTab::Lexicon);
    let key = |key| vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }];
    page.frame(key(egui::Key::ArrowDown));
    assert_eq!(page.state.selected_lexicon_id, None, "everything is folded");

    page.state.lexicon_open.insert(LexiconFold::Words(LexiconCategory::Product));
    page.frame(Vec::new());
    let mut seen = Vec::new();
    for _ in 0..12 {
        page.frame(key(egui::Key::ArrowDown));
        let id = page.state.selected_lexicon_id.unwrap();
        if !seen.contains(&id) {
            seen.push(id);
        }
    }
    let products: Vec<_> = page.state.entries.iter().filter(|e| e.category == LexiconCategory::Product).map(|e| e.id).collect();
    assert_eq!(seen.len(), products.len());
    assert!(seen.iter().all(|id| products.contains(id)));
    page.frame(key(egui::Key::Enter));
    assert_eq!(page.state.lexicon_editor.as_ref().and_then(|m| m.editing_id), seen.last().copied());
}

#[test]
fn ctrl_f_works_when_ctrl_is_up_again_by_the_end_of_the_frame() {
    let mut page = Page::open(AppTab::Lexicon);
    let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
    let key = |pressed| Event::Key { key: egui::Key::F, physical_key: None, pressed, repeat: false, modifiers: ctrl };
    page.frame(vec![key(true), key(false)]);
    page.frame(vec![Event::Text("api".into())]);
    assert_eq!(page.state.lexicon_search, "api");
}

#[test]
fn predictions_are_managed_under_the_words() {
    let mut page = Page::open(AppTab::Lexicon);
    page.screen.y = 2400.0;
    page.frame(Vec::new());
    assert!(!page.shows("实时联想预览"));
    page.click("联想与短语");
    assert!(page.shows("实时联想预览"));

    let count = page.state.associations.len();
    page.click("添加联想规则");
    page.state.assoc_new_trigger = "周报".into();
    page.state.assoc_new_suggestion = "我周五下班前同步。".into();
    page.frame(Vec::new());
    page.click("添加");
    assert_eq!(page.state.associations.len(), count + 1);
    assert!(!page.state.assoc_adding && page.shows("我周五下班前同步。"));
    let rule = page.state.associations.iter().find(|r| r.trigger == "周报").unwrap().clone();
    let current = |page: &Page| page.state.associations.iter().find(|r| r.id == rule.id).cloned();

    // Found by a search as well. To change one, its form opens where all of them are.
    page.state.lexicon_search = "周报".into();
    page.frame(Vec::new());
    page.frame(Vec::new());
    let y = page.rect("我周五下班前同步。").center().y;
    page.click_at(pos2(ROW_SWITCH_X, y));
    assert!(!current(&page).unwrap().enabled);
    page.frame(vec![Event::PointerMoved(pos2(500.0, y))]);
    // The row shows its buttons while the pointer is on it.
    page.click_at(pos2(row_button_x(1.0), y));
    assert!(page.state.lexicon_search.is_empty() && page.state.assoc_adding);
    assert_eq!((page.state.assoc_editing_id, page.state.assoc_new_trigger.as_str()), (Some(rule.id), "周报"));
    page.state.assoc_new_suggestion = "周五见。".into();
    page.frame(Vec::new());
    page.click("保存");
    let kept = current(&page).unwrap();
    assert_eq!((kept.suggestion.as_str(), kept.enabled, kept.category), ("周五见。", false, rule.category.clone()));

    let y = page.rect("周五见。").center().y;
    page.click_at(pos2(row_button_x(0.0), y));
    assert!(current(&page).is_none());
}

#[test]
fn sidebar_footer_controls_work() {
    let mut page = Page::open(AppTab::Modes);
    let row = |page: &Page, title: &str| {
        let found = page.texts.iter().rev().find(|(t, _)| t == title);
        found.unwrap_or_else(|| panic!("{title} is not in the sidebar")).1
    };
    let switch_x = page.theme.sidebar_width() - 12.0 - 10.0 - 20.0;

    let y = row(&page, "桌面浮标").center().y;
    page.click_at(pos2(switch_x, y));
    assert_eq!(page.state.launcher, LauncherState::Compact);
    page.click_at(pos2(switch_x, y));
    assert_eq!(page.state.launcher, LauncherState::Closed);

    let title = row(&page, "AI 润色").center();
    page.click_at(title);
    assert_eq!(page.state.selected_tab, AppTab::Engines);
    assert_eq!(page.state.engines_ui.page, EnginesPage::Polish);
}

#[test]
fn window_buttons_and_title_bar_control_the_window() {
    use ViewportCommand::{Close, Maximized, Minimized, StartDrag};
    for tab in AppTab::ALL {
        let mut page = Page::open(tab);
        page.take_commands();
        let button = |i: f32| pos2(SCREEN.x - 46.0 * i + 23.0, 24.0);
        page.click_at(button(3.0));
        page.click_at(button(2.0));
        page.click_at(button(1.0));
        assert_eq!(page.take_commands(), [Minimized(true), Maximized(true), Close], "{tab:?}");

        // The empty part of the title row, the title itself, and the app name in the sidebar.
        let title = pos2(page.theme.sidebar_width() + 40.0, 24.0);
        for from in [pos2(page.theme.sidebar_width() + 260.0, 10.0), title, pos2(100.0, 24.0)] {
            page.drag(from, from + vec2(30.0, 20.0));
            assert_eq!(page.take_commands(), [StartDrag], "{tab:?} from {from:?}");
        }
        // Further down, dragging is for the page.
        page.drag(pos2(page.theme.sidebar_width() + 8.0, 400.0), pos2(page.theme.sidebar_width() + 60.0, 420.0));
        assert_eq!(page.take_commands(), [], "{tab:?}");
    }
}

#[test]
fn double_click_on_the_title_bar_maximizes() {
    let mut page = Page::open(AppTab::Modes);
    page.take_commands();
    let pos = pos2(page.theme.sidebar_width() + 400.0, 24.0);
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    page.time -= 0.15; // Both clicks in two frames, well within the double-click time.
    page.frame(vec![Event::PointerMoved(pos), button(true), button(false)]);
    page.time -= 0.15;
    page.frame(vec![button(true), button(false)]);
    assert_eq!(page.take_commands(), [ViewportCommand::Maximized(true)]);
}

#[test]
fn title_row_buttons_do_not_move_the_window() {
    let mut page = Page::open(AppTab::Engines);
    page.take_commands();
    page.click("快速上手向导");
    assert!(page.state.show_onboarding);
    assert_eq!(page.take_commands(), []);
    // The window can still be moved and closed while a dialog is open.
    page.drag(pos2(400.0, 20.0), pos2(440.0, 40.0));
    assert_eq!(page.take_commands(), [ViewportCommand::StartDrag]);
    page.click_at(pos2(SCREEN.x - 23.0, 24.0));
    assert_eq!(page.take_commands(), [ViewportCommand::Close]);
}

#[test]
fn reopening_a_known_name_repairs_shadowing_fragments_and_can_be_undone() {
    use qingyu_core::{LexiconCategory, LexiconEntry};
    let mut page = Page::open(AppTab::History);
    let mut record = page.state.history[0].clone();
    record.id = uuid::Uuid::new_v4();
    record.final_text = "发给时任者。".into();
    record.raw_text = record.final_text.clone();
    record.revised_text = Some("发给方任哲。".into());
    let legacy: Vec<_> = [("发给时任", "发给方任"), ("任者", "任哲"), ("时任者", "方任哲")]
        .into_iter().map(|(old, new)| {
            let mut entry = LexiconEntry::new(new);
            entry.category = LexiconCategory::Custom;
            entry.aliases = vec![old.into()];
            entry.history_aliases = entry.aliases.clone();
            entry
        }).collect();
    page.state.store.lock().unwrap().replace_entries(legacy.clone());
    page.state.store.lock().unwrap().append_history(record);
    page.state.sync_from_store();
    page.frame(Vec::new());
    let line = page.rect("发给方任哲。").center().y;
    page.click_at(pos2(SCREEN.x - 24.0 - 16.0 - 136.0 - 14.0 - 28.0 * 2.0 + 14.0, line));
    page.frame(Vec::new());
    page.click("记入词库");
    assert_eq!(page.state.entries, &legacy[2..]);
    page.click("撤销学习");
    assert_eq!(page.state.entries, legacy);
    assert_eq!(page.state.history[0].display_text(), "发给方任哲。");
}

#[test]
fn editing_history_teaches_a_phrase_and_undo_preserves_revision() {
    let mut page = Page::open(AppTab::History);
    let mut record = page.state.history[0].clone();
    record.final_text = "用 HY 做时机测试。".into();
    record.raw_text = record.final_text.clone();
    page.state.store.lock().unwrap().append_history(record);
    page.state.sync_from_store();
    page.frame(Vec::new());
    // Only there while the pointer is on the row: copy, revise, delete.
    let line = page.rect("用 HY 做时机测试。").center().y;
    let tool = |i: f32| pos2(SCREEN.x - 24.0 - 16.0 - 136.0 - 14.0 - 28.0 * (3.0 - i) + 14.0, line);
    page.click_at(tool(1.0));
    page.state.history_draft.as_mut().unwrap().1 = "用 AGY 做实机测试。".into();
    page.frame(Vec::new());
    page.frame(Vec::new());
    assert!(page.shows("记住以下纠正"));
    page.click("保存修订");
    assert_eq!(page.state.history[0].display_text(), "用 AGY 做实机测试。");
    assert!(page.state.entries.iter().any(|e| e.history_aliases.iter().any(|a| a=="时机测试")));
    page.click("撤销学习");
    assert!(!page.state.entries.iter().any(|e| e.history_aliases.iter().any(|a| a=="时机测试")));
    assert_eq!(page.state.history[0].display_text(), "用 AGY 做实机测试。");
}

#[test]
fn offline_local_setup_distinguishes_start_from_login_and_shared_service() {
    use qingyu_core::{EngineHealth, EngineLocation, LocalQwenASRClient, LocalServiceState};

    let mut page = Page::open(AppTab::Engines);
    page.state.engines_ui.page = EnginesPage::Speech;
    page.state.settings.local_qwen_url = LocalQwenASRClient::SHARED_ADDRESS.into();
    page.state.local_install.python = Some("python.exe".into());
    page.state.local_install.model = Some("model".into());
    page.state.local_service_status = Default::default();
    page.state.engine_health = EngineHealth::new(
        false, EngineLocation::Local, "offline", "", None, Some(LocalServiceState::Offline),
    );
    page.frame(Vec::new());
    page.frame(Vec::new());
    assert!(page.rect("启动").right() < page.rect("开启常驻").left());
    page.state.local_service_status.autostart_enabled = true;
    page.frame(Vec::new());
    assert!(page.shows("启动") && !page.shows("开启常驻"));
    page.state.engine_health = EngineHealth::new(
        true, EngineLocation::Local, "ready", "18412", None, Some(LocalServiceState::Resident),
    );
    page.frame(Vec::new());
    assert!(!page.shows("启动"), "a resident started at logon may not have a PID file yet");
    page.state.settings.local_qwen_url = LocalQwenASRClient::SENSE_VOICE_ADDRESS.into();
    page.state.engine_health = EngineHealth::new(
        false, EngineLocation::Local, "offline", "", None, Some(LocalServiceState::Offline),
    );
    page.frame(Vec::new());
    assert!(!page.shows("启动") && !page.shows("开启常驻"));
}

#[test]
fn new_lexicon_entry_focuses_term_input_while_edit_does_not() {
    let mut page = Page::open(AppTab::Lexicon);
    page.click("新建词条");
    page.frame(vec![Event::Text("测试词".into())]);
    assert_eq!(page.state.lexicon_editor.as_ref().unwrap().term, "测试词");
    page.click("取消");
    assert!(page.state.lexicon_editor.is_none());

    // Second open via Ctrl+N (form height already cached) still focuses the term input.
    page.frame_with_modifiers(
        vec![Event::Key {
            key: egui::Key::N,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
        }],
        Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    );
    page.frame(vec![]);
    page.frame(vec![Event::Text("再测".into())]);
    assert_eq!(page.state.lexicon_editor.as_ref().unwrap().term, "再测");
    page.click("取消");
    assert!(page.state.lexicon_editor.is_none());

    // Editing an existing entry does not steal focus into the term input.
    let entry = page.state.entries.iter().find(|e| e.term == "清语").unwrap().clone();
    page.state.lexicon_editor = Some(crate::state::LexiconEditorModal::from_entry(&entry));
    page.frame(vec![]);
    page.frame(vec![Event::Text("不该进来".into())]);
    assert_eq!(page.state.lexicon_editor.as_ref().unwrap().term, "清语");
}

#[test]
fn dictionary_editor_accepts_typing_after_dismissing_the_backdrop() {
    let mut page = Page::open(AppTab::Lexicon);
    let entry = page.state.entries.iter().find(|e| e.term == "清语").unwrap().clone();
    page.state.lexicon_search = entry.term.clone();
    page.frame(Vec::new());
    page.frame(Vec::new());
    let y = page.find("清语").last().unwrap().center().y;
    let pencil = pos2(row_button_x(1.0), y);
    page.click_at(pencil);
    assert!(page.shows("编辑词条"));
    page.click_at(pos2(30.0, 400.0));
    assert!(page.state.lexicon_editor.is_none());
    page.click_at(pencil);
    assert!(page.shows("编辑词条"));
    let label = page.rect("标准词条");
    let field = pos2(label.left() + 60.0, label.bottom() + 20.0);
    let card = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("lexicon_editor_modal"));
    assert_eq!(page.ctx.layer_id_at(field), Some(card), "the backdrop must stay behind the editor");
    page.click_at(field);
    page.frame(vec![Event::Text("测试".into())]);
    assert_eq!(page.state.lexicon_editor.as_ref().unwrap().term, "清语测试");
    page.click("保存");
    assert!(page.state.lexicon_editor.is_none());
    assert!(page.state.entries.iter().any(|e| e.id == entry.id && e.term == "清语测试"));
}

#[test]
fn learned_words_and_doubts_are_settled_with_one_click() {
    let mut page = Page::open(AppTab::Lexicon);
    page.state.seed_learning_preview();
    page.frame(Vec::new());
    let aliases = |page: &Page, term: &str| {
        page.state.entries.iter().find(|e| e.term == term).map(|e| e.aliases.clone()).unwrap_or_default()
    };
    assert!(aliases(&page, "TaroBird").contains(&"terroberg".to_owned()));
    // The first one is on the chip. The same term is further down in the list.
    let close = page.rect("TaroBird").right_center() + vec2(2.0 + 14.0, 0.0);
    page.click_at(close);
    assert!(!page.shows("terroberg") && !aliases(&page, "TaroBird").contains(&"terroberg".to_owned()));
    assert!(page.shows("以后不再把「terroberg」改成「TaroBird」"));

    assert!(!page.shows("这条规则像是学错了") && !page.shows("是不是听错了？"));
    page.click("其他纠错建议（可选）");
    page.click("删掉");
    assert!(aliases(&page, "WorkBuddy").is_empty() && !page.shows("这条规则像是学错了"));
    page.click("是，以后都改");
    assert!(aliases(&page, "Bot").contains(&"boat".to_owned()) && !page.shows("是不是听错了？"));
    assert!(page.state.doubts.is_empty());
    page.state.undo_lexicon_action();
    assert!(!aliases(&page, "Bot").contains(&"boat".to_owned()));

    assert!(page.stored().use_window_context);
    let switches: [(&str, fn(&AppSettings) -> bool); 7] = [
        ("我改过的词自动记住", |s| s.learn_from_edits),
        ("参考当前窗口", |s| s.use_window_context),
        ("读音很像的词直接改对", |s| s.fix_sound_alikes),
        ("模糊音匹配", |s| s.enable_fuzzy_pinyin),
        ("中文联想与续写", |s| s.enable_associations),
        ("同音纠错建议", |s| s.enable_homophone_hints),
        ("选过的同音建议记进词库", |s| s.learn_chosen_homophones),
    ];
    for (title, on) in switches {
        let before = page.stored();
        page.click_at(pos2(SCREEN.x - 24.0 - 16.0 - 20.0, page.rect(title).center().y));
        let after = page.stored();
        assert_eq!(on(&after), !on(&before), "{title}");
        if title == "读音很像的词直接改对" {
            assert!(!page.shows("参考当前窗口"));
        }
        for (other, on) in switches.iter().filter(|(other, _)| *other != title) {
            assert_eq!(on(&after), on(&before), "{title} changed {other}");
        }
    }
}

#[test]
fn a_pearl_can_be_chosen() {
    use qingyu_core::{PearlColour, RecordingLook};
    let mut page = Page::open_in(AppTab::Theme, AppPalette::Pearl);
    page.click("海");
    assert_eq!((page.stored().palette, page.stored().pearl), (AppPalette::Pearl, PearlColour::Sea));
    page.click("长条小球");
    assert_eq!(page.stored().recording_look, RecordingLook::Bar);
    page.click("大球");
    assert_eq!(page.stored().recording_look, RecordingLook::Ball);
    page.click("墨晶");
    assert_eq!(page.stored().pearl, PearlColour::Smoke);
    assert!(!page.shows(&AppPalette::WhiteBlue.title()), "there is only the pearl");
}

#[test]
fn a_finished_dictation_says_nothing_unless_asked_to() {
    use crate::state::{CommittedToast, HUDMode};
    let mut page = Page::open(AppTab::Shortcuts);
    page.state.is_floating_panel_visible = true;
    let toast = |page: &mut Page, on_home: bool, late: Option<&str>| {
        page.state.hud_mode = HUDMode::Committed(CommittedToast {
            text: "好的。".into(),
            raw_text: "好的。".into(),
            inserted_into_sandbox: on_home,
            outcome_title: String::new(),
            outcome_note: String::new(),
            is_clipboard_fallback: false,
            can_undo: false,
            polish_pending: false,
            late_polished_text: late.map(Into::into),
            late_polish_label: None,
            history_record_id: None,
            show_more: false,
            committed_at: std::time::Instant::now(),
        });
        (page.state.is_quietly_done(), page.state.shows_live_hud())
    };
    assert_eq!(toast(&mut page, false, None), (true, false));
    assert_eq!(toast(&mut page, true, None), (true, false));
    assert_eq!(toast(&mut page, false, Some("好的，收到。")), (false, true), "a better version is something to choose");
    page.state.settings.show_paste_notice = true;
    assert_eq!(toast(&mut page, false, None), (false, true));
}

#[test]
fn the_ball_on_the_first_page_is_the_button() {
    use crate::state::HUDMode;
    let mut page = Page::open_in(AppTab::Home, AppPalette::Pearl);
    // Without a service for the translation it stops before the microphone is opened.
    page.state.settings.dictation_translation = Some(qingyu_core::TranslationLanguage::English);
    page.state.hud_mode = HUDMode::Hidden;
    page.frame(vec![]);
    let caption = page.rect("点一下说话");
    page.click_at(caption.center() - vec2(0.0, 90.0));
    let HUDMode::Error(problem) = &page.state.hud_mode else { panic!("{:?}", page.state.hud_mode) };
    assert_eq!(problem.title, "现在不能翻译");
    assert!(!page.state.recorder.is_recording());

    // Between the ball and the keys nothing happens.
    page.state.hud_mode = HUDMode::Hidden;
    page.click_at(caption.center() + vec2(174.0, -90.0));
    assert!(matches!(page.state.hud_mode, HUDMode::Hidden));

    for (polishing, words) in [(false, "正在识别"), (true, "正在润色")] {
        page.state.hud_mode = HUDMode::Transcribing { engine_label: String::new(), location: qingyu_core::EngineLocation::Local, is_polishing: polishing };
        page.frame(vec![]);
        assert!(page.shows(words));
    }
}
