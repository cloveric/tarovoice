use egui::{vec2, Align, Frame, Layout, RichText, ScrollArea, Ui};
use qingyu_core::{ui_text, CommitStyle, DictationAction, HotkeyPreset, TerminalPaste};

use crate::hud::action_icon;
use crate::icons::{draw_icon, Icon};
use crate::state::{AppState, AppTab};
use crate::theme::{Theme, TypeScale};
use crate::widgets::{
    centered_row, checkbox_row, choice_card, compact_switch, hairline_divider, keycap_badge, page_subtitle,
    page_title_bar, picker, picker_width, primary_button, radio_mark, secondary_button, secondary_button_width,
    section_card, segmented_control, set_button_row_height, text_width, wrapped_height, PAGE_MARGIN,
};

const PRESET_ORDER: [HotkeyPreset; 4] = HotkeyPreset::ALL;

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
    if recording && draft.is_some_and(|k| k.is_valid() && k.modifiers == 0 && !k.is_modifier() && !(112..=131).contains(&k.key)) {
        ui.label(RichText::new(ui_text("单独用这个键会影响正常打字，建议加修饰键。")).font(theme.font(TypeScale::Note)).color(theme.warning));
    }
}

/// Extra dictation keys. Each one gives its text one treatment: a translation, a style, or a translation in a style.
/// One of each is always listed. More can be added below them.
fn action_shortcuts(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let unready = !state.capturing_hotkey && state.settings.dictation_shortcuts.iter().any(|s| s.hotkey.is_some())
        && !state.is_rewrite_configured_cached(None, None);
    let (hint, color) = if unready {
        ("AI 润色服务还没有配置好，这些快捷键暂时用不了。", theme.warning)
    } else {
        ("用这些键说话，说完直接得到译文或对应的风格，也可以两样一起。原来的快捷键不受影响。由「识别与润色」里的 AI 润色服务生成。", theme.ink_secondary)
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(ui_text(hint)).font(theme.font(TypeScale::Note)).color(color));
        if unready && ui.link(RichText::new(ui_text("去设置")).font(theme.font(TypeScale::Note)).color(theme.accent)).clicked() {
            state.open_rewrite_settings();
        }
    });

    for shortcut in state.settings.main_shortcuts() {
        action_key_editor(ui, theme, state, shortcut.action, RowPlace::Main);
    }

    let listed = |action| state.settings.dictation_shortcuts.iter().any(|s| s.action == action);
    let choices: Vec<_> = state.settings.next_styled_translation().map(|a| (a, ui_text("翻译＋风格"), false)).into_iter()
        .chain(DictationAction::all().filter(|a| one_kind(*a) && !listed(*a)).map(|a| (a, a.title(), false))).collect();
    let adding = state.capturing_action.filter(|a| !listed(*a));
    ui.horizontal(|ui| {
        ui.label(RichText::new(ui_text("更多快捷键")).font(theme.font_bold(TypeScale::Action)).color(theme.ink));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if state.capturing_hotkey || choices.is_empty() { ui.disable(); }
            let width = picker_width(ui, theme, &choices, 130.0);
            if let Some(action) = picker(ui, theme, "add_shortcut", width, &ui_text("添加翻译或风格"), &choices) {
                state.begin_action_capture(action);
            }
        });
    });
    for action in state.settings.added_shortcuts().into_iter().map(|s| s.action).chain(adding) {
        action_key_editor(ui, theme, state, action, RowPlace::Added);
    }
}

/// The translation key on the first page, so that people find it without looking for it.
pub fn home_translation_row(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let translations: Vec<_> = state.settings.main_shortcuts().into_iter().filter(|s| s.action.language().is_some()).collect();
    // The one in use, when only the key that does both has been recorded.
    let Some(action) = translations.iter().find(|s| s.hotkey.is_some()).or(translations.first()).map(|s| s.action) else { return };
    action_key_editor(ui, theme, state, action, RowPlace::Home);
    if state.settings.hotkey_for(action).is_some() && !state.capturing_hotkey && !state.is_rewrite_configured_cached(None, None) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ui_text("AI 润色服务还没有配置好，翻译暂时用不了。")).font(theme.font(TypeScale::Note)).color(theme.warning));
            if ui.link(RichText::new(ui_text("去设置")).font(theme.font(TypeScale::Note)).color(theme.accent)).clicked() {
                state.open_rewrite_settings();
            }
        });
    }
}

/// A translation or a style, not both.
fn one_kind(action: DictationAction) -> bool { action.language().is_none() || action.tone().is_none() }

#[derive(Clone, Copy, PartialEq)]
enum RowPlace { Main, Added, Home }

fn action_key_editor(ui: &mut Ui, theme: &Theme, state: &mut AppState, action: DictationAction, place: RowPlace) {
    let (main, home) = (place != RowPlace::Added, place == RowPlace::Home);
    let recording = state.capturing_action == Some(action);
    let saved = state.settings.hotkey_for(action);
    let key = if recording { state.hotkey_draft } else { saved };
    let problem = key.and_then(|k| state.settings.shortcut_problem(k, action));
    set_button_row_height(ui, theme, TypeScale::Action, theme.control_height());
    ui.push_id(("shortcut", action.title()), |ui| ui.horizontal_wrapped(|ui| {
        if state.capturing_hotkey && !recording { ui.disable(); }
        ui.spacing_mut().item_spacing.x = 10.0;
        draw_icon(ui, action_icon(action), 17.0, theme.ink_secondary);
        let both = action.language().is_some() && action.tone().is_some();
        let kinds = if home { vec![ui_text("翻译成")] } else { ["翻译", "风格", "翻译＋风格"].map(ui_text).to_vec() };
        let kind = &kinds[if home { 0 } else if both { 2 } else { usize::from(action.language().is_none()) }];
        // The same widths in every row, so the keys line up.
        let kind_width = kinds.iter().map(|k| text_width(ui, k, theme.font(TypeScale::Action))).fold(0.0, f32::max).ceil();
        let row = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(vec2(kind_width, row), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(kind_width);
            ui.label(RichText::new(kind).font(theme.font(TypeScale::Action)).color(theme.ink));
        });
        let indent = ui.cursor().min.x - ui.min_rect().left();
        // One that is being added has nothing to change yet, so its choice only moves the recording.
        let adding = recording && !state.settings.dictation_shortcuts.iter().any(|s| s.action == action);
        let mut choose = |ui: &mut Ui, id: &str, name: fn(DictationAction) -> String, offered: &dyn Fn(DictationAction) -> bool| {
            let every: Vec<_> = DictationAction::all().filter(|a| offered(*a) || !both && one_kind(*a)).map(|a| (a, name(a), false)).collect();
            let width = picker_width(ui, theme, &every, 74.0);
            // Leaves out what other rows already do.
            let choices: Vec<_> = DictationAction::all()
                .filter(|a| *a == action || offered(*a) && !state.settings.dictation_shortcuts.iter().any(|s| s.action == *a))
                .map(|a| (a, name(a), a == action)).collect();
            ui.add_enabled_ui(!recording || adding, |ui| {
                if let Some(next) = picker(ui, theme, id, width, &name(action), &choices) {
                    if adding { state.capturing_action = Some(next); } else { state.change_shortcut(action, next); }
                }
            });
        };
        if both {
            choose(ui, "language", |a| a.language().map(|l| l.title().to_owned()).unwrap_or_default(),
                   &|a| a.language().is_some() && a.tone() == action.tone());
            choose(ui, "tone", |a| a.tone().map(|t| t.title()).unwrap_or_default(),
                   &|a| a.language() == action.language() && a.tone().is_some());
        } else {
            choose(ui, "choice", DictationAction::choice, &|a| a.is_same_kind(action));
        }
        let modes = [(true, ui_text("按住说话")), (false, ui_text("按键切换"))];
        let width = crate::widgets::segmented_width(ui, theme, &modes, 86.0);
        let key = key.filter(|k| k.is_valid());
        let buttons: Vec<_> = if recording {
            std::iter::once("取消").chain(key.filter(|_| problem.is_none()).map(|_| "保存")).collect()
        } else {
            std::iter::once(if saved.is_some() { "更改按键" } else { "录制快捷键" })
                .chain((saved.is_some() || !main).then_some(if main { "清除" } else { "删除" })).collect()
        };
        // What follows the key name stays together, on a second line when there is no room for all of it.
        let mut rest = if key.is_some() { width + 10.0 } else { 0.0 };
        rest += buttons.iter().map(|b| secondary_button_width(ui, theme, &ui_text(b)) + 10.0).sum::<f32>();
        if home && !recording { rest += text_width(ui, &ui_text("更多"), theme.font(TypeScale::Action)) + 17.0 + 10.0; }
        let start_controls = |ui: &mut Ui| if ui.available_size_before_wrap().x < rest {
            ui.end_row();
            ui.add_space(indent);
        };
        if let Some(mut k) = key {
            ui.label(RichText::new(k.title()).font(theme.font_bold(TypeScale::Body)).color(theme.accent));
            start_controls(ui);
            if segmented_control(ui, theme, &mut k.hold, &modes, width, theme.control_height()) {
                if recording { state.hotkey_draft = Some(k); } else { state.select_action_key(action, k); }
            }
        } else {
            let (text, color) = if recording { ("按下快捷键，Esc 取消", theme.accent)
            } else {
                (if home { "录一个键，用它说话，说完直接得到译文" } else { "未设置" }, theme.ink_tertiary)
            };
            let text = ui_text(text);
            // The first page can do without the hint.
            let room = ui.available_size_before_wrap().x - text_width(ui, &text, theme.font(TypeScale::Action)) - 10.0;
            if !home || recording || room >= rest {
                ui.label(RichText::new(text).font(theme.font(TypeScale::Action)).color(color));
            }
            start_controls(ui);
        }
        for button in buttons {
            let label = ui_text(button);
            let clicked = if button == "保存" { primary_button(ui, theme, &label, None) } else { secondary_button(ui, theme, &label, None) }.clicked();
            match button {
                _ if !clicked => {}
                "取消" => state.end_hotkey_capture(),
                "保存" => if let Some(k) = key { state.select_action_key(action, k) },
                "清除" | "删除" => state.remove_shortcut(action),
                _ => state.begin_action_capture(action),
            }
        }
        if home && !recording {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                draw_icon(ui, Icon::ChevronRight, 13.0, theme.ink_secondary);
                ui.spacing_mut().item_spacing.x = 4.0;
                let more = RichText::new(ui_text("更多")).font(theme.font(TypeScale::Action)).color(theme.ink_secondary);
                if ui.add(egui::Label::new(more).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    state.selected_tab = AppTab::Shortcuts;
                }
            });
        }
    }));
    let note = |ui: &mut Ui, text: String| ui.label(RichText::new(text).font(theme.font(TypeScale::Note)).color(theme.warning));
    if let Some(problem) = problem {
        note(ui, problem);
    } else if recording && key.is_some_and(|k| k.modifiers == 0 && !k.is_modifier() && !(112..=131).contains(&k.key)) {
        note(ui, ui_text("单独用这个键会影响正常打字，建议加修饰键。"));
    }
}

fn cancel_key_editor(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let recording = state.capturing_cancel_key;
    let key = if recording { state.hotkey_draft } else { Some(state.settings.active_cancel_hotkey()) };
    let conflict = recording && key.is_some_and(|k| state.settings.conflicts_with_trigger(k));
    set_button_row_height(ui, theme, TypeScale::Action, theme.control_height());
    ui.horizontal_wrapped(|ui| {
        if state.capturing_hotkey && !recording { ui.disable(); }
        ui.spacing_mut().item_spacing.x = 10.0;
        draw_icon(ui, Icon::Keyboard, 17.0, theme.ink_secondary);
        ui.label(RichText::new(ui_text("取消听写")).font(theme.font(TypeScale::Action)).color(theme.ink));
        if let Some(k) = key.filter(|k| !recording || k.is_valid()) {
            ui.label(RichText::new(k.title()).font(theme.font_bold(TypeScale::Body)).color(theme.accent));
        }
        if recording {
            if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
                state.end_hotkey_capture();
            }
            if let Some(k) = key.filter(|k| k.is_valid() && !conflict) {
                if primary_button(ui, theme, &ui_text("保存"), None).clicked() {
                    state.select_cancel_key(Some(k));
                }
            }
        } else {
            if secondary_button(ui, theme, &ui_text("更改按键"), None).clicked() {
                state.begin_cancel_capture();
            }
            if state.settings.cancel_hotkey.is_some() && secondary_button(ui, theme, &ui_text("恢复 Esc"), None).clicked() {
                state.select_cancel_key(None);
            }
        }
    });
    let (hint, color) = if conflict {
        ("与听写快捷键重复", theme.warning)
    } else if recording && key.is_some_and(|k| !k.is_valid()) {
        ("未识别这个按键，请换一个", theme.warning)
    } else if recording {
        ("按下快捷键，Esc 取消", theme.ink_secondary)
    } else {
        ("仅在录音、识别或上屏前润色时生效。", theme.ink_secondary)
    };
    ui.label(RichText::new(ui_text(hint)).font(theme.font(TypeScale::Note)).color(color));
}

pub fn title_bar(ui: &mut Ui, theme: &Theme, _state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("快捷键与翻译"), |_| {});
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ScrollArea::vertical()
        .id_salt("shortcuts_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
                let w = ui.available_width().max(560.0);
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 18.0;
                page_subtitle(ui, theme, &ui_text("在任何输入框里按键说话。用翻译键说话，说完直接得到译文。"));
                let title = |ui: &mut Ui, text: &str| ui.label(RichText::new(ui_text(text)).font(theme.font_bold(TypeScale::Section)).color(theme.ink));

                section_card(ui, theme, 18, |ui| {
                    let iw = ui.available_width();
                    ui.spacing_mut().item_spacing.y = 12.0;
                    title(ui, "听写");
                    let cw = ((iw - 10.0) / 2.0).max(170.0);
                    let text_w = cw - 26.0;
                    let note_h = PRESET_ORDER
                        .iter()
                        .map(|p| wrapped_height(ui, &p.note(), theme.font(TypeScale::Note), text_w))
                        .fold(0.0_f32, f32::max);
                    let ch = (26.0 + 28.0 + 7.0 + note_h).ceil();
                    for pair in PRESET_ORDER.chunks(2) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            for &preset in pair {
                                let active = state.settings.active_hotkey().is_none() && state.settings.hotkey_preset == preset;
                                let resp = choice_card(ui, theme, vec2(cw, ch), active, ("hotkey", preset.title()), |ui| {
                                    ui.spacing_mut().item_spacing.y = 7.0;
                                    centered_row(ui, text_w, 28.0, |ui| {
                                        keycap_badge(ui, theme, &preset.title(), active);
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| radio_mark(ui, theme, active));
                                    });
                                    ui.add(egui::Label::new(RichText::new(preset.note()).font(theme.font(TypeScale::Note)).color(theme.ink_secondary)).wrap());
                                });
                                if resp.clicked() {
                                    state.select_hotkey_preset(preset);
                                }
                            }
                        });
                    }

                    shortcut_editor(ui, theme, state);
                    if state.hotkey_registration_failed {
                        ui.horizontal(|ui| {
                            draw_icon(ui, Icon::AlertTriangle, 14.0, theme.warning);
                            ui.label(
                                RichText::new(ui_text("快捷键注册失败，请检查按键冲突或切换组合后重试"))
                                    .font(theme.font(TypeScale::Action))
                                    .color(theme.warning),
                            );
                        });
                    }
                });

                section_card(ui, theme, 18, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    title(ui, "翻译与风格");
                    action_shortcuts(ui, theme, state);
                });

                section_card(ui, theme, 18, |ui| {
                    let iw = ui.available_width();
                    ui.spacing_mut().item_spacing.y = 12.0;
                    title(ui, "上屏与取消");
                    cancel_key_editor(ui, theme, state);
                    hairline_divider(ui, theme.border);
                    ui.spacing_mut().item_spacing.y = 7.0;
                    let mut direct = state.settings.commit_style == CommitStyle::DirectWithUndo;
                    if checkbox_row(
                        ui,
                        theme,
                        &mut direct,
                        &ui_text("说完直接把文字插入当前输入框（关闭则先弹出浮窗确认）"),
                        false,
                    )
                    .changed()
                    {
                        state.settings.commit_style = if direct {
                            CommitStyle::DirectWithUndo
                        } else {
                            CommitStyle::CandidateBar
                        };
                        state.persist_settings();
                    }

                    let mut changed = false;
                    changed |= checkbox_row(
                        ui,
                        theme,
                        &mut state.settings.guard_focus_change,
                        &ui_text("手动上屏前也检测前台应用变化（自动上屏始终检测）"),
                        false,
                    )
                    .changed();
                    changed |= checkbox_row(
                        ui,
                        theme,
                        &mut state.settings.show_floating_hud,
                        &ui_text("显示录音和识别浮窗（需确认或处理错误时仍会显示）"),
                        false,
                    )
                    .changed();
                    let shows_hud = state.settings.show_floating_hud;
                    changed |= ui
                        .add_enabled_ui(shows_hud, |ui| {
                            checkbox_row(
                                ui,
                                theme,
                                &mut state.settings.show_paste_notice,
                                &ui_text("上屏后显示「已请求粘贴」提示，可以在提示里撤销或复制"),
                                false,
                            )
                            .changed()
                        })
                        .inner;
                    changed |= checkbox_row(
                        ui,
                        theme,
                        &mut state.settings.restore_clipboard,
                        &ui_text("自动上屏粘贴后恢复原剪贴板内容"),
                        false,
                    )
                    .changed();
                    ui.add_space(4.0);
                    ui.label(RichText::new(ui_text("终端与远程桌面粘贴快捷键"))
                        .font(theme.font_bold(TypeScale::Action)).color(theme.ink));
                    let choices = [TerminalPaste::CtrlV, TerminalPaste::CtrlShiftV, TerminalPaste::ShiftInsert]
                        .map(|key| (key, key.label().to_owned()));
                    changed |= segmented_control(ui, theme, &mut state.settings.terminal_paste,
                        &choices, iw.min(490.0), 36.0);
                    ui.label(RichText::new(ui_text("适用于 Windows Terminal、PuTTY、Xshell、远程桌面等。其他应用仍用 Ctrl+V。"))
                        .font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                    if changed {
                        state.persist_settings();
                    }

                    ui.horizontal(|ui| {
                        let mut auto = state.app_autostart_enabled;
                        if compact_switch(ui, theme, "app_autostart_sw", &mut auto).changed() {
                            state.set_autostart(auto);
                        }
                        ui.label(
                            RichText::new(ui_text("开机自启（登录 Windows 后自动在系统托盘运行）"))
                                .font(theme.font(TypeScale::Action))
                                .color(theme.ink),
                        );
                    });
                });
            });
        });
}
