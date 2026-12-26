use egui::{Frame, Margin, ScrollArea, Ui};
use qingyu_core::{ui_text, ChineseFormatter, EditKind, PunctuationStyle, SceneMode};

use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::Theme;
use crate::widgets::{fold_body, fold_row, page_title_bar, part_title, row_divider, sample_lines, section_card, segments_row, switch_row, PAGE_MARGIN};

const SAMPLE_RAW: &str = "嗯，那个，我们先把Windows上的原型跑通,不对,是先测一下延迟!第一，响应够快。第二，支持中文排版。";

#[derive(Clone, Copy, PartialEq)]
enum RepairMode {
    Off,
    Suggest,
    Auto,
}

pub fn title_bar(ui: &mut Ui, theme: &Theme, _state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("场景与排版"), |_| {});
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ScrollArea::vertical().id_salt("modes_scroll").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { top: 8, ..PAGE_MARGIN }).show(ui, |ui| {
            let w = ui.available_width().max(560.0);
            ui.set_width(w);
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 14.0;

            part_title(ui, theme, None, &ui_text("排版"), "", |_| {});
            typography_card(ui, theme, state);

            ui.add_space(6.0);
            part_title(ui, theme, None, &ui_text("口语整理"), &ui_text("只管本机整理，交给 AI 润色的句子由 AI 处理"), |_| {});
            spoken_card(ui, theme, state);

            ui.add_space(6.0);
            example_card(ui, theme, state);
        });
    });
}

fn typography_card(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    section_card(ui, theme, 0, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let scene = state.settings.default_scene;
        let note = match scene {
            SceneMode::Auto => ui_text("跟着当前应用走"),
            SceneMode::Coding => ui_text("保留代码格式，不自动润色"),
            _ => scene.subtitle(),
        };
        let mut changed = false;
        let scenes = SceneMode::ALL.map(|m| (m, m.short_title()));
        if let Some(next) = segments_row(ui, theme, Icon::Grid, &ui_text("使用场景"), &note, scene, &scenes, 58.0) {
            state.settings.default_scene = next;
            changed = true;
        }
        row_divider(ui, theme);
        let style = state.settings.punctuation_style;
        let styles = PunctuationStyle::ALL.map(|s| (s, s.title()));
        let note = if style == PunctuationStyle::Standard { String::new() } else { style.summary() };
        if let Some(next) = segments_row(ui, theme, Icon::Quote, &ui_text("标点风格"), &note, style, &styles, 76.0) {
            state.settings.punctuation_style = next;
            changed = true;
        }
        let settings = &mut state.settings;
        if style != PunctuationStyle::Standard {
            row_divider(ui, theme);
            changed |= switch_row(ui, theme, "punct_chat", Icon::Message, &ui_text("只在聊天时用这种标点"), "", &mut settings.punctuation_chat_only);
        }
        row_divider(ui, theme);
        changed |= switch_row(ui, theme, "cjk_sp", Icon::Space, &ui_text("中英文之间加空格"), &ui_text("在 Mac 上用 Swift 开发"), &mut settings.auto_space_cjk);
        row_divider(ui, theme);
        changed |= switch_row(ui, theme, "norm_p", Icon::TextCheck, &ui_text("统一成中文标点"), &ui_text("网址和数字不变"), &mut settings.normalize_punctuation);
        if changed {
            state.persist_settings();
        }
    });
}

fn spoken_card(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    section_card(ui, theme, 0, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let settings = &mut state.settings;
        let mut changed = switch_row(ui, theme, "rm_fill", Icon::Scissors, &ui_text("去掉口水词"), &ui_text("嗯、啊、那个"), &mut settings.remove_fillers);
        row_divider(ui, theme);
        let auto_apply = settings.auto_apply_high_risk_edits;
        let repair = match (settings.apply_self_correction, auto_apply) {
            (false, _) => RepairMode::Off,
            (true, false) => RepairMode::Suggest,
            (true, true) => RepairMode::Auto,
        };
        let note = match repair {
            RepairMode::Suggest => ui_text("听到「不对，是……」时问你"),
            RepairMode::Auto => ui_text("直接删掉改口前的话，词库里的高风险别名也会自动替换"),
            // Settings saved by older versions can still combine these two.
            RepairMode::Off if auto_apply => ui_text("不检测改口，词库里的高风险别名仍会自动替换"),
            RepairMode::Off => String::new(),
        };
        let modes = [
            (RepairMode::Off, ui_text("关")),
            (RepairMode::Suggest, ui_text("只提示")),
            (RepairMode::Auto, ui_text("自动改")),
        ];
        if let Some(next) = segments_row(ui, theme, Icon::Undo, &ui_text("中途改口"), &note, repair, &modes, 58.0) {
            settings.apply_self_correction = next != RepairMode::Off;
            settings.auto_apply_high_risk_edits = next == RepairMode::Auto;
            changed = true;
        }
        row_divider(ui, theme);
        changed |= switch_row(ui, theme, "bullet", Icon::List, &ui_text("自动分点"), &ui_text("说「第一、第二」时排成列表"), &mut settings.auto_bulleted_list);
        if changed {
            state.persist_settings();
        }
    });
}

/// Runs the real offline formatter, so every switch above shows its effect here.
fn example_card(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    section_card(ui, theme, 0, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if fold_row(ui, theme, Icon::Eye, &ui_text("看看效果"), None, "", state.modes_example_open) {
            state.modes_example_open = !state.modes_example_open;
        }
        if !state.modes_example_open {
            return;
        }
        let scene = match state.settings.default_scene {
            SceneMode::Auto => SceneMode::General,
            scene => scene,
        };
        let output = ChineseFormatter::format(SAMPLE_RAW, scene, &state.settings, &state.entries, None);
        let pending_repair = output.edits.iter().any(|e| e.kind == EditKind::SelfCorrection && !e.applied);
        let mut rows = vec![
            (ui_text("原话"), SAMPLE_RAW.to_string(), false),
            (ui_text("本机整理"), output.primary_text, true),
        ];
        if pending_repair {
            rows.push((ui_text("提示"), ui_text("检测到一处改口，可在浮窗的「建议」里确认"), false));
        }
        fold_body(ui, |ui| sample_lines(ui, theme, &rows));
    });
}
