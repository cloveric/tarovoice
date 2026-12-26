use std::time::Instant;

use egui::{vec2, Align, Color32, Frame, Layout, Margin, RichText, ScrollArea};
use qingyu_core::{
    ui_text, CandidateSession, ChineseFormatter, DictationAction, EngineLocation, FocusTarget, RecordingLook, RewriteToneStyle, SceneMode,
};
use qingyu_platform::FocusSnapshot;

use crate::hud::{
    render_candidate_hud, render_committed_toast, render_error_card, render_focus_mismatch_card,
    render_learning_notice, render_recording_capsule, render_transcribing_capsule,
};
use crate::learning::{LearningNews, LearningNotice};
use crate::quick_panel::{render_floating_launcher, render_quick_panel};
use crate::state::{
    AppState, CommittedToast, FocusMismatchPrompt, HUDDrawer, HUDErrorInfo, HUDErrorKind,
};
use crate::theme::{FloatingChrome, Theme, TypeScale};

const SAMPLE_LEVELS: [f32; 24] = [
    0.16, 0.28, 0.48, 0.72, 0.56, 0.88, 0.94, 0.64, 0.38, 0.74, 0.86, 0.52,
    0.34, 0.50, 0.78, 0.60, 0.28, 0.22, 0.46, 0.68, 0.52, 0.30, 0.18, 0.14,
];

pub fn render_hud_showcase(ctx: &egui::Context, theme: &Theme, state: &AppState) {
    let bg = if theme.dark {
        Color32::from_rgb(10, 10, 10)
    } else {
        Color32::from_rgb(232, 227, 222)
    };
    let Some(ref pr) = state.preview else { return };
    let Some(ref session) = pr.showcase_session else { return };
    let Some(ref enum_session) = pr.showcase_enum_session else { return };

    egui::CentralPanel::default()
        .frame(Frame::new().fill(bg).inner_margin(Margin::same(26)))
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;

                    // Left column
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        let mut dummy = Vec::new();
                        section_tag(ui, theme, &ui_text("默认态（收起抽屉 · 单个可编辑结果）"));
                        render_candidate_hud(
                            ui,
                            theme,
                            state.logo_texture.as_ref(),
                            session,
                            None,
                            None,
                            false,
                            false,
                            "sc_default",
                            &mut dummy,
                        );

                        let has_sug = !session.suggested_edits().is_empty();
                        section_tag(
                            ui,
                            theme,
                            &ui_text(if has_sug {
                                "按需展开「建议」抽屉（高风险改口 / 同音默认不静默覆盖）"
                            } else {
                                "查看其他候选"
                            }),
                        );
                        render_candidate_hud(
                            ui,
                            theme,
                            state.logo_texture.as_ref(),
                            session,
                            Some(if has_sug { HUDDrawer::Suggestions } else { HUDDrawer::Alternatives }),
                            None,
                            false,
                            false,
                            "sc_sug",
                            &mut dummy,
                        );
                    });

                    // Right column
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        let mut dummy = Vec::new();
                        section_tag(ui, theme, &ui_text("按需展开「改动」抽屉（原文差异对比 + 逐项撤销 + 一键恢复）"));
                        render_candidate_hud(
                            ui,
                            theme,
                            state.logo_texture.as_ref(),
                            enum_session,
                            Some(HUDDrawer::Changes),
                            None,
                            false,
                            false,
                            "sc_changes",
                            &mut dummy,
                        );

                        section_tag(ui, theme, &ui_text("全状态胶囊（录音 / 识别中 / 完成 / 焦点切换 / 失败恢复）"));
                        render_recording_capsule(
                            ui,
                            theme,
                            state.logo_texture.as_ref(),
                            &ui_text("微信"),
                            SceneMode::Chat,
                            EngineLocation::Local,
                            None,
                            3.4,
                            &SAMPLE_LEVELS,
                            false,
                            false,
                            &mut dummy,
                        );

                        render_transcribing_capsule(
                            ui,
                            theme,
                            state.logo_texture.as_ref(),
                            "Qwen3-ASR 0.6B",
                            EngineLocation::Local,
                            false,
                            None,
                            false,
                            false,
                            &mut dummy,
                        );

                        let toast = CommittedToast {
                            text: ui_text("明天下午三点半开产品评审会。"),
                            raw_text: ui_text("明天下午三点半开产品评审会。"),
                            inserted_into_sandbox: false,
                            outcome_title: ui_text("已请求粘贴"),
                            outcome_note: ui_text("微信"),
                            is_clipboard_fallback: false,
                            can_undo: true,
                            polish_pending: false,
                            late_polished_text: None,
                            late_polish_label: None,
                            history_record_id: None,
                            show_more: false,
                            committed_at: Instant::now(),
                        };
                        render_committed_toast(ui, theme, &toast, false, &mut dummy);

                        let prompt = FocusMismatchPrompt {
                            text: session.edited_text.clone(),
                            raw_text: session.raw_text.clone(),
                            style: session.primary_style,
                            session: session.clone(),
                            expected: FocusSnapshot {
                                target: FocusTarget::new(100, "wechat.exe", ui_text("微信")),
                                is_password: false,
                                element_runtime_id: None,
                                caret: None,
                                hwnd: 1,
                                is_elevated: false,
                            },
                            actual: FocusSnapshot {
                                target: FocusTarget::new(200, "cursor.exe", "Cursor"),
                                is_password: false,
                                element_runtime_id: None,
                                caret: None,
                                hwnd: 2,
                                is_elevated: false,
                            },
                        };
                        render_focus_mismatch_card(ui, theme, &prompt, false, &mut dummy);

                        let err = HUDErrorInfo {
                            kind: HUDErrorKind::EngineUnavailable,
                            title: ui_text("识别服务不可用"),
                            message: ui_text("无法连接 127.0.0.1:8412。你的录音已暂存，服务恢复后可直接重试。"),
                            location: EngineLocation::Local,
                            can_retry_audio: true,
                            can_retry_recording: false,
                            can_open_mic_settings: false,
                            can_recheck_engine: true,
                            preserved_text: None,
                        };
                        render_error_card(ui, theme, &err, false, &mut dummy);
                    });
                });
            });
        });
}

/// What stands on the desktop while somebody speaks, in both looks: where windows can be see-through, and on Windows.
pub fn render_recording_showcase(ctx: &egui::Context, theme: &Theme, state: &AppState) {
    let bg = if theme.dark { Color32::from_rgb(28, 32, 44) } else { Color32::from_rgb(196, 206, 220) };
    let action = DictationAction::TranslateInStyle(qingyu_core::TranslationLanguage::English, RewriteToneStyle::Warm);
    egui::CentralPanel::default().frame(Frame::new().fill(bg).inner_margin(Margin::same(26))).show(ctx, |ui| {
        ui.columns(2, |uis| for (i, chrome) in [FloatingChrome::Painted, FloatingChrome::Dwm].into_iter().enumerate() {
            let (ui, logo, mut dummy) = (&mut uis[i], state.logo_texture.as_ref(), Vec::new());
            ui.spacing_mut().item_spacing.y = 14.0;
            for look in RecordingLook::ALL {
                let theme = Theme { recording_look: look, ..theme.with_floating_chrome(chrome) };
                let action = (look == RecordingLook::Bar).then_some(action);
                ui.push_id((look.title(), i), |ui| {
                    render_recording_capsule(ui, &theme, logo, &ui_text("微信"), SceneMode::Chat, EngineLocation::Local, action,
                                             3.4, &SAMPLE_LEVELS, false, false, &mut dummy);
                    ui.push_id("working", |ui| render_transcribing_capsule(ui, &theme, logo, "DeepSeek", EngineLocation::Cloud, false, None,
                                                false, false, &mut dummy));
                });
            }
            let _ = render_floating_launcher(ui, &theme.with_floating_chrome(chrome), state, false, None);
        });
    });
}

pub fn render_shortcuts_showcase(ctx: &egui::Context, theme: &Theme, state: &AppState) {
    let bg = if theme.dark { Color32::from_rgb(10, 10, 10) } else { Color32::from_rgb(232, 227, 222) };
    let session = |action, result: Option<&str>| {
        let raw = "嗯，明天下午三点半我们开产品评审会，记得带上资料。";
        let base = state.build_showcase_session(raw, SceneMode::Chat, &ui_text("微信"), 410);
        let out = ChineseFormatter::format_for_action(raw, base.scene, &state.settings, &state.entries, result, Some(action));
        CandidateSession {
            edited_text: out.primary_text, primary_style: out.primary_style, candidates: out.candidates, edits: out.edits,
            associations: Vec::new(), cached_llm_polish: result.map(str::to_owned), action: Some(action), ..base
        }
    };
    let columns = [
        (DictationAction::Translate(qingyu_core::TranslationLanguage::English),
         "We're having the product review tomorrow at 3:30 p.m. Don't forget to bring your materials."),
        (DictationAction::TranslateInStyle(qingyu_core::TranslationLanguage::English, RewriteToneStyle::Warm),
         "We're having our product review tomorrow at 3:30 p.m. Please remember to bring your materials, and take care!"),
    ];
    egui::CentralPanel::default()
        .frame(Frame::new().fill(bg).inner_margin(Margin::same(26)))
        .show(ctx, |ui| {
            ui.columns(2, |uis| for (i, (action, result)) in columns.into_iter().enumerate() {
                let ui = &mut uis[i];
                ui.spacing_mut().item_spacing.y = 18.0;
                let (logo, mut dummy) = (state.logo_texture.as_ref(), Vec::new());
                render_recording_capsule(ui, theme, logo, &ui_text("微信"), SceneMode::Chat, EngineLocation::Local, Some(action),
                                         3.4, &SAMPLE_LEVELS, false, false, &mut dummy);
                render_transcribing_capsule(ui, theme, logo, "DeepSeek", EngineLocation::Cloud, true, Some(action),
                                            false, false, &mut dummy);
                for (id, session) in [("done", session(action, Some(result))), ("original", session(action, None))] {
                    render_candidate_hud(ui, theme, logo, &session, None, None, false, false, &format!("{id}{i}"), &mut dummy);
                }
            });
        });
}

pub fn render_learning_showcase(ctx: &egui::Context, theme: &Theme, state: &AppState) {
    let learned: Vec<_> =
        state.learned.iter().filter(|i| i.state == qingyu_core::LearnedState::Learned).cloned().collect();
    let Some(first) = learned.first().cloned() else { return };
    let news = [
        LearningNews::Learned(vec![first.clone()]),
        LearningNews::Learned(learned),
        LearningNews::Forgotten(first),
    ];
    egui::CentralPanel::default().frame(Frame::new().fill(theme.canvas).inner_margin(Margin::same(24))).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 16.0;
        for (i, news) in news.into_iter().enumerate() {
            ui.push_id(i, |ui| render_learning_notice(ui, theme, &LearningNotice::new(news), false, &mut Vec::new()));
        }
    });
}

pub fn render_panels_showcase(ctx: &egui::Context, theme: &Theme, state: &AppState) {
    let bg = if theme.dark {
        Color32::from_rgb(18, 18, 17)
    } else {
        theme.sidebar
    };
    egui::CentralPanel::default()
        .frame(Frame::new().fill(bg).inner_margin(Margin::same(32)))
        .show(ctx, |ui| {
            let total = ui.available_size();
            let panel_w = theme.quick_panel_width();
            let group_w = panel_w * 2.0 + 52.0;
            let pad_x = ((total.x - group_w) * 0.5).max(0.0);
            let pad_y = ((total.y - 600.0) * 0.5).max(0.0);
            ui.add_space(pad_y);
            ui.horizontal_top(|ui| {
                if pad_x > 0.0 {
                    ui.add_space(pad_x);
                }
                ui.spacing_mut().item_spacing.x = 52.0;

                ui.allocate_ui_with_layout(vec2(panel_w, 600.0), Layout::top_down(Align::Center), |ui| {
                    ui.add_space(44.0);
                    ui.spacing_mut().item_spacing.y = 24.0;
                    let _ = render_floating_launcher(ui, theme, state, false, None);
                    let _ = render_quick_panel(ui, theme, state, true, false, "sc_floating");
                });

                let _ = render_quick_panel(ui, theme, state, false, false, "sc_tray");
            });
        });
}

fn section_tag(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme.font_bold(TypeScale::Note))
            .color(theme.ink_secondary),
    );
}
