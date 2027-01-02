use egui::{pos2, vec2, Align, Align2, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Ui, Vec2};
use qingyu_core::{
    default_terminal_processes, normalize_terminal_process_entry, ui_text, ui_text_fmt, AppSettings, CustomHotkey,
    DictationAction, HotkeyPreset, TerminalPaste,
};

use crate::hud::action_icon;
use crate::icons::{draw_icon, paint_icon, Icon};
use crate::state::AppState;
use crate::theme::{Theme, TypeScale};
use crate::widgets::{
    centered_row, choice_menu, elided_line, fold_body, fold_row, icon_button, key_menu, line_row, lit_key_menu, menu_width, page_title_bar, part_title,
    primary_button, removable_chip, row_divider, secondary_button, secondary_button_width, section_card, segmented_control,
    segmented_width, segments_row, set_button_row_height, styled_button, styled_text_edit, switch_row, text_width, ButtonStyle, MenuItem, MENU_H,
    PAGE_MARGIN, ROW_INSET,
};

/// How to use the dictation key.
fn hotkey_hint(settings: &AppSettings) -> String {
    match (settings.active_hotkey(), settings.hotkey_preset) {
        (Some(key), _) if key.hold => ui_text("按住说话，松开结束"),
        (None, preset @ (HotkeyPreset::RightOptionHold | HotkeyPreset::RightControlDoubleTap)) => preset.note(),
        _ => ui_text("按一下开始，再按一下结束"),
    }
}

pub fn shortcut_editor(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let recording = state.capturing_hotkey && !state.capturing_cancel_key && state.capturing_action.is_none();
    let draft = if recording { state.hotkey_draft } else { state.settings.custom_hotkey };
    let active = !recording && state.settings.active_hotkey().is_some();
    set_button_row_height(ui, theme, TypeScale::Action, theme.control_height());
    ui.horizontal_wrapped(|ui| {
        if state.capturing_hotkey && !recording { ui.disable(); }
        ui.spacing_mut().item_spacing.x = 10.0;
        if let Some(mut k) = draft.filter(|k| k.is_valid()) {
            let color = if active { theme.accent } else { theme.ink };
            let label = RichText::new(k.title()).font(theme.font_bold(TypeScale::Body)).color(color);
            if ui.add(egui::Label::new(label).sense(egui::Sense::click())).clicked() && !recording {
                state.select_custom_hotkey(k);
            }
            let modes = [(true, ui_text("按住说话")), (false, ui_text("按键切换"))];
            let width = crate::widgets::segmented_width(ui, theme, &modes, 86.0);
            if segmented_control(ui, theme, &mut k.hold, &modes, width, theme.control_height()) {
                if recording { state.hotkey_draft = Some(k); } else { state.select_custom_hotkey(k); }
            }
        } else {
            draw_icon(ui, Icon::Keyboard, 17.0, theme.ink_secondary);
            let prompt = if !recording { "自定义快捷键" } else if draft.is_some() {
                "未识别这个按键，请换一个"
            } else {
                "按下快捷键，Esc 取消"
            };
            ui.label(RichText::new(ui_text(prompt)).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
        }
        if recording {
            if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
                state.end_hotkey_capture();
            }
            if let Some(k) = state.hotkey_draft.filter(|k| k.is_valid()) {
                if primary_button(ui, theme, &ui_text("保存"), None).clicked() {
                    state.select_custom_hotkey(k);
                }
            }
        } else if secondary_button(ui, theme, &ui_text("录制快捷键"), None).clicked() {
            state.begin_hotkey_capture();
        }
    });
    if let Some(warning) = draft.filter(|k| recording && k.is_valid()).and_then(typing_key_warning) {
        ui.label(RichText::new(warning).font(theme.font(TypeScale::Note)).color(theme.warning));
    }
}

/// How a key works: held down while speaking, or pressed at the start and at the end.
fn hold_items(hold: bool) -> [MenuItem; 2] {
    [Some((ui_text("按住说话"), hold)), Some((ui_text("按键切换"), !hold))]
}

fn hold_modes() -> [(bool, String); 2] {
    [(true, ui_text("按住说话")), (false, ui_text("按键切换"))]
}

/// Under the line it is about.
fn warning_line(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add_space(-4.0);
    Frame::new().inner_margin(Margin { left: ROW_INSET as i8, right: 16, top: 0, bottom: 11 }).show(ui, |ui| {
        ui.add(egui::Label::new(RichText::new(text).font(theme.font(TypeScale::Note)).color(theme.warning)).wrap());
    });
}

fn dictation_key_row(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    if state.capturing_hotkey && !state.capturing_cancel_key && state.capturing_action.is_none() {
        Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            shortcut_editor(ui, theme, state);
        });
        return;
    }
    ui.add_enabled_ui(!state.capturing_hotkey, |ui| {
        let size = vec2(menu_width(ui, theme, [state.settings.hotkey_title().as_str()], 0.0), MENU_H);
        line_row(ui, theme, Icon::Mic, &ui_text("说话键"), &hotkey_hint(&state.settings), size, |ui| dictation_key_menu(ui, theme, state, false));
    });
    if state.hotkey_registration_failed {
        warning_line(ui, theme, &ui_text("快捷键注册失败，请检查按键冲突或切换组合后重试"));
    }
}

/// Everything that can be done with the dictation key. On the first page it is lit.
fn dictation_key_menu(ui: &mut Ui, theme: &Theme, state: &mut AppState, lit: bool) {
    let settings = &state.settings;
    let (custom, active, title) = (settings.custom_hotkey, settings.active_hotkey(), settings.hotkey_title());
    let mut items: Vec<MenuItem> =
        HotkeyPreset::ALL.iter().map(|p| Some((p.title(), active.is_none() && settings.hotkey_preset == *p))).collect();
    items.push(None);
    if let Some(key) = custom {
        items.push(Some((key.title(), active.is_some())));
    }
    items.push(Some((ui_text("录制快捷键…"), false)));
    if let Some(key) = active {
        items.push(None);
        items.extend(hold_items(key.hold));
    }
    let record = HotkeyPreset::ALL.len() + 1 + usize::from(custom.is_some());
    let menu = if lit { lit_key_menu } else { key_menu };
    match menu(ui, theme, "dictation", &title, &ui_text("说话键"), &items) {
        Some(i) if i < HotkeyPreset::ALL.len() => state.select_hotkey_preset(HotkeyPreset::ALL[i]),
        Some(i) if i == record => state.begin_hotkey_capture(),
        Some(i) if i < record => if let Some(key) = custom { state.select_custom_hotkey(key) },
        Some(i) => if let Some(key) = active { state.select_custom_hotkey(CustomHotkey { hold: i == record + 2, ..key }) },
        None => {}
    }
}

/// Extra dictation keys. Each one gives its text one treatment: a translation, a style, or a translation in a style.
/// One of each is always listed. More can be added below them.
fn action_shortcuts(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    if !state.capturing_hotkey && state.settings.dictation_shortcuts.iter().any(|s| s.hotkey.is_some())
        && !state.is_rewrite_configured_cached(None, None) {
        Frame::new().inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 4 }).show(ui, |ui| needs_polish(ui, theme, state));
    }
    for shortcut in state.settings.main_shortcuts() {
        action_row(ui, theme, state, shortcut.action, RowPlace::Main);
        row_divider(ui, theme);
    }
    let listed = |action| state.settings.dictation_shortcuts.iter().any(|s| s.action == action);
    let choices: Vec<_> = state.settings.next_styled_translation().map(|a| (a, ui_text("翻译＋风格"), false)).into_iter()
        .chain(DictationAction::all().filter(|a| one_kind(*a) && !listed(*a)).map(|a| (a, a.title(), false))).collect();
    let adding = state.capturing_action.filter(|a| !listed(*a));
    for action in state.settings.added_shortcuts().into_iter().map(|s| s.action).chain(adding) {
        action_row(ui, theme, state, action, RowPlace::Added);
        row_divider(ui, theme);
    }
    let add = ui_text("添加翻译或风格");
    let width = menu_width(ui, theme, [add.as_str()], 0.0);
    let mut added = None;
    ui.add_enabled_ui(!state.capturing_hotkey && !choices.is_empty(), |ui| {
        line_row(ui, theme, Icon::Plus, &ui_text("更多快捷键"), "", vec2(width, MENU_H), |ui| {
            added = choice_menu(ui, theme, "add_shortcut", &add, width, &choices);
        });
    });
    if let Some(action) = added {
        state.begin_action_capture(action);
    }
}

/// Translations and styles come from the polish service, so without one these keys do nothing yet.
fn needs_polish(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        draw_icon(ui, Icon::AlertTriangle, 14.0, theme.warning);
        ui.label(RichText::new(ui_text("还没有配置 AI 润色，这些键暂时用不了")).font(theme.font(TypeScale::Note)).color(theme.warning));
        if ui.link(RichText::new(ui_text("去设置")).font(theme.font_bold(TypeScale::Note)).color(theme.accent)).clicked() {
            state.open_rewrite_settings();
        }
    });
}

/// The keys, on the first page: the one to talk with, and what the others do with the words on the way.
pub fn home_keys(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(6.0);
    home_line(ui, theme, state, None);
    let main = state.settings.main_shortcuts();
    for shortcut in &main {
        row_divider(ui, theme);
        home_line(ui, theme, state, Some(shortcut.action));
    }
    if main.iter().any(|s| s.hotkey.is_some()) && !state.capturing_hotkey && !state.is_rewrite_configured_cached(None, None) {
        row_divider(ui, theme);
        Frame::new().inner_margin(Margin::symmetric(18, 11)).show(ui, |ui| needs_polish(ui, theme, state));
    }
    ui.add_space(6.0);
}

/// What a key does, below that what can be chosen about it, and the key. Without an action, the key to talk with.
fn home_line(ui: &mut Ui, theme: &Theme, state: &mut AppState, action: Option<DictationAction>) {
    let recording = state.capturing_hotkey && !state.capturing_cancel_key && state.capturing_action == action;
    let key = if recording { state.hotkey_draft } else { action.and_then(|a| state.settings.hotkey_for(a)) };
    let problem = action.zip(key).and_then(|(a, k)| state.settings.shortcut_problem(k, a));
    let (icon, name, ink) = match action {
        Some(action) => (action_icon(action), ui_text(kind_of(action)), theme.ink_tertiary),
        None => (Icon::Mic, ui_text("说话"), theme.accent),
    };
    ui.push_id(("home", &name), |ui| {
        if state.capturing_hotkey && !recording { ui.disable(); }
        let place = |ui: &mut Ui, below: Vec2, key: Vec2| home_places(ui, theme, (icon, ink), &name, below, key);
        let warning = if recording {
            let key = key.filter(|k| k.is_valid());
            let can_save = key.is_some() && problem.is_none();
            let button = |text: &str| secondary_button_width(ui, theme, &ui_text(text));
            let width = button("取消") + if can_save { 10.0 + button("保存") } else { 0.0 };
            let height = theme.control_height();
            let (mut below, mut keys) = place(ui, vec2(f32::INFINITY, height), vec2(width, height));
            recorded_key(&mut below, theme, state, key);
            set_button_row_height(&mut keys, theme, TypeScale::Action, height);
            if let Some(key) = key.filter(|_| can_save) {
                if primary_button(&mut keys, theme, &ui_text("保存"), None).clicked() {
                    match action {
                        Some(action) => state.select_action_key(action, key),
                        None => state.select_custom_hotkey(key),
                    }
                }
            }
            if secondary_button(&mut keys, theme, &ui_text("取消"), None).clicked() { state.end_hotkey_capture(); }
            let unknown = state.hotkey_draft.is_some() && key.is_none();
            problem.or_else(|| unknown.then(|| ui_text("未识别这个按键，请换一个"))).or_else(|| key.and_then(typing_key_warning))
        } else if let Some(action) = action {
            let row = KeyRow { action, place: RowPlace::Main, recording, key: key.filter(|k| k.is_valid()), can_save: true };
            let lists = row.lists(ui, theme);
            let width = lists.iter().map(|l| l.width).sum::<f32>() + 6.0 * (lists.len() - 1) as f32;
            let (mut below, mut keys) = place(ui, vec2(width, MENU_H), vec2(row.key_width(ui, theme) - 10.0, MENU_H));
            below.spacing_mut().item_spacing.x = 6.0;
            let changed = row.choices(&mut below, theme, state, &lists);
            row.keys(&mut keys, theme, state);
            if let Some(next) = changed { state.change_shortcut(action, next); }
            problem
        } else {
            let settings = &state.settings;
            let everyday = DictationAction::new(settings.dictation_translation, Some(settings.everyday_tone()));
            let note = everyday.map_or_else(|| ui_text("说什么写什么，口水词去掉"), DictationAction::title);
            let font = theme.font(TypeScale::Action);
            let size = vec2(text_width(ui, &note, font.clone()).ceil(), 18.0);
            let key = vec2(menu_width(ui, theme, [settings.hotkey_title().as_str()], 0.0), MENU_H);
            let (mut below, mut keys) = place(ui, size, key);
            let room = below.available_width();
            elided_line(&mut below, &note, font, theme.ink_secondary, room);
            dictation_key_menu(&mut keys, theme, state, true);
            state.hotkey_registration_failed.then(|| ui_text("快捷键注册失败，请检查按键冲突或切换组合后重试"))
        };
        if let Some(warning) = warning {
            Frame::new().inner_margin(Margin { left: 58, right: 18, top: 0, bottom: 11 }).show(ui, |ui| {
                ui.add_space(-6.0);
                ui.add(egui::Label::new(RichText::new(warning).font(theme.font(TypeScale::Note)).color(theme.warning)).wrap());
            });
        }
    });
}

/// The places for what is below the name and for the key. The key stands beside both lines, or beside the name where
/// there is no room for that.
fn home_places(ui: &mut Ui, theme: &Theme, (icon, ink): (Icon, egui::Color32), name: &str, below: Vec2, key: Vec2) -> (Ui, Ui) {
    const LEFT: f32 = 58.0;
    const PAD: f32 = 11.0;
    const NAME_H: f32 = 20.0;
    let width = ui.available_width();
    let room = width - LEFT - 18.0;
    let beside = below.x + 8.0 + key.x <= room;
    let name_h = if beside { NAME_H } else { key.y };
    let (rect, _) = ui.allocate_exact_size(vec2(width, PAD + name_h + 5.0 + below.y + PAD), Sense::hover());
    let name_y = rect.top() + PAD + name_h * 0.5;
    paint_icon(ui.painter(), Rect::from_center_size(pos2(rect.left() + 31.0, rect.center().y), vec2(18.0, 18.0)), icon, ink);
    ui.painter().text(pos2(rect.left() + LEFT, name_y), Align2::LEFT_CENTER, name, theme.font_bold(TypeScale::Body), theme.ink);
    let below = Rect::from_min_size(pos2(rect.left() + LEFT, rect.bottom() - PAD - below.y), vec2(below.x.min(room), below.y));
    let key = Rect::from_center_size(pos2(rect.right() - 18.0 - key.x * 0.5, if beside { rect.center().y } else { name_y }), key);
    let mut child = |id: &str, rect: Rect, layout: Layout| ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect).layout(layout));
    (child("below", below, Layout::left_to_right(Align::Center)), child("key", key, Layout::right_to_left(Align::Center)))
}

/// The key that was pressed, and how it is to work.
fn recorded_key(ui: &mut Ui, theme: &Theme, state: &mut AppState, key: Option<CustomHotkey>) {
    ui.spacing_mut().item_spacing.x = 10.0;
    let Some(mut key) = key else {
        ui.label(RichText::new(KeyRow::waiting()).font(theme.font(TypeScale::Action)).color(theme.accent));
        return;
    };
    ui.label(RichText::new(key.title()).font(theme.font_bold(TypeScale::Action)).color(theme.accent));
    let modes = hold_modes();
    let width = segmented_width(ui, theme, &modes, 70.0);
    if segmented_control(ui, theme, &mut key.hold, &modes, width, theme.control_height()) { state.hotkey_draft = Some(key); }
}

fn typing_key_warning(key: CustomHotkey) -> Option<String> {
    (key.modifiers == 0 && !key.is_modifier() && !(112..=135).contains(&key.key)).then(|| ui_text("单独用这个键会影响正常打字，建议加修饰键。"))
}

/// A translation or a style, not both.
fn one_kind(action: DictationAction) -> bool { action.language().is_none() || action.tone().is_none() }

fn kind_of(action: DictationAction) -> &'static str {
    match (action.language().is_some(), action.tone().is_some()) {
        (true, true) => "翻译＋风格",
        (true, false) => "翻译",
        _ => "风格",
    }
}

#[derive(Clone, Copy, PartialEq)]
enum RowPlace { Main, Added }

/// What the key does on the left, the key on the right. The key goes below where one line is too short for both.
fn action_row(ui: &mut Ui, theme: &Theme, state: &mut AppState, action: DictationAction, place: RowPlace) {
    const ROW: f32 = 36.0;
    let recording = state.capturing_action == Some(action);
    let key = if recording { state.hotkey_draft } else { state.settings.hotkey_for(action) };
    let problem = key.and_then(|k| state.settings.shortcut_problem(k, action));
    ui.push_id(("shortcut", action.title()), |ui| Frame::new().inner_margin(Margin::symmetric(16, 6)).show(ui, |ui| {
        if state.capturing_hotkey && !recording { ui.disable(); }
        let width = ui.available_width();
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 5.0;
        let row = KeyRow { action, place, recording, key: key.filter(|k| k.is_valid()), can_save: problem.is_none() };
        let needed = row.key_width(ui, theme);
        let mut fits = true;
        let mut changed = None;
        centered_row(ui, width, ROW, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            changed = row.purpose(ui, theme, state);
            fits = ui.available_width() >= needed;
            if fits { row.keys(ui, theme, state); }
        });
        if !fits { centered_row(ui, width, ROW, |ui| row.keys(ui, theme, state)); }
        if let Some(next) = changed {
            // One that is being added has nothing to change yet, so its choice only moves the recording.
            if recording { state.capturing_action = Some(next); } else { state.change_shortcut(action, next); }
        }
        let note = |ui: &mut Ui, text: String| ui.label(RichText::new(text).font(theme.font(TypeScale::Note)).color(theme.warning));
        if let Some(problem) = problem {
            note(ui, problem);
        } else if let Some(warning) = row.key.filter(|_| recording).and_then(typing_key_warning) {
            note(ui, warning);
        }
    }));
}

#[derive(Clone, Copy)]
struct KeyRow {
    action: DictationAction,
    place: RowPlace,
    recording: bool,
    key: Option<CustomHotkey>,
    can_save: bool,
}

/// Names to choose from, and as wide as the longest of them.
struct ChoiceList {
    id: &'static str,
    name: fn(DictationAction) -> String,
    /// Whether the action of the row, given first, can become the other.
    offers: fn(DictationAction, DictationAction) -> bool,
    width: f32,
}

impl KeyRow {
    /// What to do with the words, and what to choose about it. Returns the new choice.
    fn purpose(&self, ui: &mut Ui, theme: &Theme, state: &AppState) -> Option<DictationAction> {
        let (icon, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
        paint_icon(ui.painter(), icon.shrink(2.0), action_icon(self.action), theme.ink_tertiary);
        let font = theme.font_bold(TypeScale::Body);
        // The same width in every row, so that the choices line up.
        let kinds = ["翻译", "风格", "翻译＋风格"];
        let kind_w = kinds.iter().map(|k| text_width(ui, &ui_text(k), font.clone())).fold(0.0, f32::max).ceil();
        let (rect, _) = ui.allocate_exact_size(vec2(kind_w, 20.0), Sense::hover());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, ui_text(kind_of(self.action)), font, theme.ink);
        let lists = self.lists(ui, theme);
        self.choices(ui, theme, state, &lists)
    }

    /// The language and the tone, whichever the key has.
    fn lists(&self, ui: &Ui, theme: &Theme) -> Vec<ChoiceList> {
        let action = self.action;
        let list = |id, min, name: fn(DictationAction) -> String, offers: fn(DictationAction, DictationAction) -> bool| {
            let names: Vec<_> = DictationAction::all().filter(|a| offers(action, *a) || one_kind(action) && one_kind(*a)).map(name).collect();
            ChoiceList { id, name, offers, width: menu_width(ui, theme, names.iter().map(String::as_str), min) }
        };
        if one_kind(action) {
            return vec![list("choice", 60.0, DictationAction::choice, |own, a| a.is_same_kind(own))];
        }
        vec![
            list("language", 40.0, |a| a.language().map(|l| l.title().to_owned()).unwrap_or_default(),
                 |own, a| a.language().is_some() && a.tone() == own.tone()),
            list("tone", 40.0, |a| a.tone().map(|t| t.title()).unwrap_or_default(),
                 |own, a| a.language() == own.language() && a.tone().is_some()),
        ]
    }

    fn choices(&self, ui: &mut Ui, theme: &Theme, state: &AppState, lists: &[ChoiceList]) -> Option<DictationAction> {
        let (action, shortcuts) = (self.action, &state.settings.dictation_shortcuts);
        let adding = self.recording && !shortcuts.iter().any(|s| s.action == action);
        let mut picked = None;
        for list in lists {
            // Leaves out what other rows already do.
            let choices: Vec<_> = DictationAction::all()
                .filter(|a| *a == action || (list.offers)(action, *a) && !shortcuts.iter().any(|s| s.action == *a))
                .map(|a| (a, (list.name)(a), a == action)).collect();
            ui.add_enabled_ui(!self.recording || adding, |ui| {
                picked = choice_menu(ui, theme, list.id, &(list.name)(action), list.width, &choices).or(picked);
            });
        }
        picked
    }

    fn waiting() -> String { ui_text("按下快捷键，Esc 取消") }

    fn key_width(&self, ui: &Ui, theme: &Theme) -> f32 {
        let button = |text: &str| secondary_button_width(ui, theme, &ui_text(text));
        (match self.key {
            Some(key) if self.recording => {
                text_width(ui, &key.title(), theme.font_bold(TypeScale::Action)) + 10.0 + segmented_width(ui, theme, &hold_modes(), 70.0)
                    + 10.0 + button("取消") + 10.0 + if self.can_save { button("保存") } else { 0.0 }
            }
            None if self.recording => text_width(ui, &Self::waiting(), theme.font(TypeScale::Action)) + 10.0 + button("取消"),
            Some(key) => menu_width(ui, theme, [key.title().as_str()], 0.0),
            None => button("录制快捷键") + if self.place == RowPlace::Added { 42.0 } else { 0.0 },
        }) + 10.0
    }

    /// From the right end of the line.
    fn keys(&self, ui: &mut Ui, theme: &Theme, state: &mut AppState) {
        let action = self.action;
        set_button_row_height(ui, theme, TypeScale::Action, theme.control_height());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let clear = egui::Color32::TRANSPARENT;
            if self.recording {
                if let Some(key) = self.key.filter(|_| self.can_save) {
                    if primary_button(ui, theme, &ui_text("保存"), None).clicked() { state.select_action_key(action, key); }
                }
                if secondary_button(ui, theme, &ui_text("取消"), None).clicked() { state.end_hotkey_capture(); }
                if let Some(mut key) = self.key {
                    let modes = hold_modes();
                    let width = segmented_width(ui, theme, &modes, 70.0);
                    if segmented_control(ui, theme, &mut key.hold, &modes, width, theme.control_height()) { state.hotkey_draft = Some(key); }
                    ui.label(RichText::new(key.title()).font(theme.font_bold(TypeScale::Action)).color(theme.accent));
                } else {
                    ui.label(RichText::new(Self::waiting()).font(theme.font(TypeScale::Action)).color(theme.accent));
                }
                return;
            }
            let remove = ui_text(if self.place == RowPlace::Added { "删除" } else { "清除" });
            let Some(key) = self.key else {
                if self.place == RowPlace::Added && icon_button(ui, theme, Icon::Trash, 32.0, 14.0, theme.ink_secondary, clear, false, &remove).clicked() {
                    state.remove_shortcut(action);
                }
                if secondary_button(ui, theme, &ui_text("录制快捷键"), None).clicked() { state.begin_action_capture(action); }
                return;
            };
            let mut items = hold_items(key.hold).to_vec();
            items.extend([None, Some((ui_text("更改按键…"), false)), Some((remove, false))]);
            match key_menu(ui, theme, "key", &key.title(), &ui_text_fmt("{0}的按键", &[&ui_text(kind_of(action))]), &items) {
                Some(i @ (0 | 1)) => state.select_action_key(action, CustomHotkey { hold: i == 0, ..key }),
                Some(3) => state.begin_action_capture(action),
                Some(_) => state.remove_shortcut(action),
                None => {}
            }
        });
    }
}

fn cancel_key_row(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let name = ui_text("取消键");
    if !state.capturing_cancel_key {
        let title = state.settings.active_cancel_hotkey().title();
        let mut items = vec![Some((ui_text("更改按键…"), false))];
        if state.settings.cancel_hotkey.is_some() { items.push(Some((ui_text("恢复 Esc"), false))); }
        let size = vec2(menu_width(ui, theme, [title.as_str()], 0.0), MENU_H);
        let mut picked = None;
        ui.add_enabled_ui(!state.capturing_hotkey, |ui| {
            line_row(ui, theme, Icon::XCircle, &name, &ui_text("录音、识别或润色时按它停下"), size, |ui| {
                picked = key_menu(ui, theme, "cancel", &title, &name, &items);
            });
        });
        match picked {
            Some(0) => state.begin_cancel_capture(),
            Some(_) => state.select_cancel_key(None),
            None => {}
        }
        return;
    }
    let draft = state.hotkey_draft;
    let key = draft.filter(|k| k.is_valid());
    let conflict = key.is_some_and(|k| state.settings.conflicts_with_trigger(k));
    let title = key.map_or_else(KeyRow::waiting, |k| k.title());
    let buttons = secondary_button_width(ui, theme, &ui_text("取消")) + secondary_button_width(ui, theme, &ui_text("保存")) + 30.0;
    let size = vec2(text_width(ui, &title, theme.font_bold(TypeScale::Action)) + buttons, theme.control_height());
    line_row(ui, theme, Icon::XCircle, &name, "", size, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if let Some(key) = key.filter(|_| !conflict) {
            if primary_button(ui, theme, &ui_text("保存"), None).clicked() { state.select_cancel_key(Some(key)); }
        }
        if secondary_button(ui, theme, &ui_text("取消"), None).clicked() { state.end_hotkey_capture(); }
        ui.label(RichText::new(&title).font(theme.font_bold(TypeScale::Action)).color(theme.accent));
    });
    if conflict {
        warning_line(ui, theme, &ui_text("与听写快捷键重复"));
    } else if draft.is_some() && key.is_none() {
        warning_line(ui, theme, &ui_text("未识别这个按键，请换一个"));
    }
}

pub fn title_bar(ui: &mut Ui, theme: &Theme, _state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("快捷键与翻译"), |_| {});
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ScrollArea::vertical().id_salt("shortcuts_scroll").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { top: 8, ..PAGE_MARGIN }).show(ui, |ui| {
            let w = ui.available_width().max(560.0);
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 14.0;

            part_title(ui, theme, None, &ui_text("听写"), "", |_| {});
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                dictation_key_row(ui, theme, state);
                row_divider(ui, theme);
                cancel_key_row(ui, theme, state);
            });

            ui.add_space(6.0);
            part_title(ui, theme, None, &ui_text("翻译与风格"), &ui_text("用这些键说话，说完就是译文或那种风格"), |_| {});
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                action_shortcuts(ui, theme, state);
            });

            ui.add_space(6.0);
            part_title(ui, theme, None, &ui_text("上屏"), "", |_| {});
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                insertion_rows(ui, theme, state);
            });
        });
    });
}

fn insertion_rows(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let settings = &mut state.settings;
    let mut changed = switch_row(ui, theme, "show_hud", Icon::Panel, &ui_text("显示录音和识别浮窗"), &ui_text("要确认或出错时总会显示"), &mut settings.show_floating_hud);
    row_divider(ui, theme);
    let shows_hud = settings.show_floating_hud;
    ui.add_enabled_ui(shows_hud, |ui| {
        changed |= switch_row(ui, theme, "paste_notice", Icon::Message, &ui_text("上屏后提示一下"), &ui_text("可以在提示里撤销或复制"), &mut settings.show_paste_notice);
    });
    row_divider(ui, theme);
    changed |= switch_row(ui, theme, "restore_clipboard", Icon::Clipboard, &ui_text("粘贴后恢复剪贴板"), "", &mut settings.restore_clipboard);
    row_divider(ui, theme);
    changed |= switch_row(ui, theme, "guard_focus", Icon::Swap, &ui_text("换了应用先问我"), &ui_text("手动上屏时。自动上屏总会检查"), &mut settings.guard_focus_change);
    row_divider(ui, theme);
    let keys = [TerminalPaste::CtrlV, TerminalPaste::CtrlShiftV, TerminalPaste::ShiftInsert].map(|key| (key, key.label().to_owned()));
    if let Some(next) = segments_row(ui, theme, Icon::Terminal, &ui_text("终端粘贴键"), &ui_text("终端和远程桌面用它，其他应用仍用 Ctrl+V"), settings.terminal_paste, &keys, 70.0) {
        settings.terminal_paste = next;
        changed = true;
    }
    if changed {
        state.persist_settings();
    }
    row_divider(ui, theme);
    terminal_apps(ui, theme, state);
}

/// Executables that receive the terminal paste shortcut, following the private-app list pattern.
fn terminal_apps(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let open = state.terminal_apps_open;
    let count = state.settings.terminal_process_names.len();
    if fold_row(ui, theme, Icon::Terminal, &ui_text("适用应用"), Some(count), &ui_text("点进程名右侧的 × 移除"), open) {
        state.terminal_apps_open = !open;
    }
    if !open {
        return;
    }
    fold_body(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        let mut removed = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 7.0);
            for (i, app) in state.settings.terminal_process_names.iter().enumerate() {
                if removable_chip(ui, theme, Icon::Terminal, app, false) {
                    removed = Some(i);
                }
            }
        });
        if let Some(i) = removed {
            state.settings.terminal_process_names.remove(i);
            state.persist_settings();
        }
        ui.horizontal(|ui| {
            let field = styled_text_edit(ui, theme, &mut state.new_terminal_app_draft, &ui_text("添加进程名（如 emacs.exe）"), false, 260.0, None);
            let can_add = !state.new_terminal_app_draft.trim().is_empty();
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && can_add;
            if styled_button(ui, theme, &ui_text("添加"), None, None, ButtonStyle::secondary(theme), can_add).clicked() || entered {
                if let Some(next) = normalize_terminal_process_entry(&state.new_terminal_app_draft) {
                    if !state.settings.is_terminal_process(&next) {
                        state.settings.terminal_process_names.push(next);
                        state.persist_settings();
                    }
                }
                state.new_terminal_app_draft.clear();
            }
            if styled_button(ui, theme, &ui_text("恢复默认"), None, None, ButtonStyle::ghost(theme), true).clicked() {
                state.settings.terminal_process_names = default_terminal_processes();
                state.persist_settings();
            }
        });
    });
}
