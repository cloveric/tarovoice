use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use qingyu_core::{
    ui_text, ui_text_fmt, ASREngineMode, CommitStyle, CredentialStorageMode, HotkeyPreset,
    SecretSlot, VolcengineAuthMode,
};
use qingyu_platform::MicPermissionStatus;

use crate::icons::{draw_icon, icon_for_provider, paint_icon, Icon};
use crate::local_setup::render_local_setup;
use crate::porcelain::primary;
use crate::state::AppState;
use crate::theme::{Theme, TypeScale};
use crate::views::engines::key_placeholder;
use crate::widgets::{
    option_cards,
    checkbox_row, hairline_divider, language_menu_ui, logo_mark, modal_card, pill_tag,
    primary_button_enabled, secondary_button, segmented_control, styled_button, styled_text_edit,
    vertical_divider, voice_illustration, ButtonStyle,
};

const FEATURED_MODES: [ASREngineMode; 4] = [
    ASREngineMode::LocalQwenHTTP,
    ASREngineMode::AliyunQwen,
    ASREngineMode::VolcengineDoubao,
    ASREngineMode::GoogleGemini,
];

const MORE_MODES: [ASREngineMode; 5] = [
    ASREngineMode::GoogleCloudSTT,
    ASREngineMode::OpenAI,
    ASREngineMode::Groq,
    ASREngineMode::Deepgram,
    ASREngineMode::OpenAICompatibleCloud,
];

const SHORTCUT_ORDER: [HotkeyPreset; 4] = HotkeyPreset::ALL;

pub fn render_onboarding_modal(ctx: &egui::Context, theme: &Theme, state: &mut AppState) {
    let (_resp, _backdrop) = modal_card(ctx, theme, "onboarding_modal", vec2(864.0, 642.0), 18, |ui| {
        let total_w = ui.available_width();
        let total_h = ui.available_height();
        ui.spacing_mut().item_spacing.y = 0.0;

        // 1. Header (84px)
        Frame::new()
            .fill(theme.surface)
            .corner_radius(CornerRadius { nw: 18, ne: 18, sw: 0, se: 0 })
            .inner_margin(Margin::symmetric(30, 18))
            .show(ui, |ui| {
                ui.set_width(total_w - 60.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    logo_mark(ui, theme, state.logo_texture.as_ref(), 44.0, false);
                    ui.label(
                        RichText::new(ui_text("欢迎使用清语"))
                            .font(theme.font_bold(TypeScale::Heading))
                            .color(theme.ink),
                    );
                    let s0 = ui_text("识别引擎");
                    let s1 = ui_text("快捷键与权限");
                    let s2 = ui_text("开始使用");
                    let font = theme.font_bold(TypeScale::Action);
                    let m = |t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), theme.ink).size().x;
                    let steps_w = (26.0 + 7.0 + m(&s0))
                        + (26.0 + 7.0 + m(&s1))
                        + (26.0 + 7.0 + m(&s2))
                        + 18.0 * 2.0
                        + 10.0 * 4.0
                        + 8.0;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.allocate_ui_with_layout(vec2(steps_w, 28.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let engine_ready = state.is_provider_quick_ready(state.settings.asr_mode);
                            step_pill(ui, theme, 0, &s0, engine_ready, &mut state.onboarding_step);
                            step_connector(ui, theme);
                            step_pill(ui, theme, 1, &s1, true, &mut state.onboarding_step);
                            step_connector(ui, theme);
                            step_pill(ui, theme, 2, &s2, true, &mut state.onboarding_step);
                        });
                    });
                });
            });

        hairline_divider(ui, theme.border);

        // 2. Body on canvas background
        let body_h = (total_h - 82.0 - 72.0).max(320.0);
        Frame::new()
            .fill(theme.canvas)
            .inner_margin(Margin::symmetric(26, 22))
            .show(ui, |ui| {
                ui.set_min_size(vec2(total_w - 52.0, body_h - 44.0));
                ui.set_max_size(vec2(total_w - 52.0, body_h - 44.0));
                ScrollArea::vertical()
                    .id_salt(("onboarding_body", state.onboarding_step))
                    .show(ui, |ui| {
                        ui.set_width(total_w - 52.0);
                        match state.onboarding_step {
                            0 => render_step_engine(ui, theme, state),
                            1 => render_step_hotkey(ui, theme, state),
                            _ => render_step_ready(ui, theme, state),
                        }
                    });
            });

        hairline_divider(ui, theme.border);

        // 3. Footer (70px)
        Frame::new()
            .fill(theme.surface)
            .corner_radius(CornerRadius { nw: 0, ne: 0, sw: 18, se: 18 })
            .inner_margin(Margin::symmetric(26, 14))
            .show(ui, |ui| {
                ui.set_width(total_w - 52.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if let Some(lang) = language_menu_ui(
                        ui,
                        theme,
                        state.ui_preferences.interface_language,
                        false,
                        "onboarding_lang",
                    ) {
                        state.select_language(lang);
                    }
                    vertical_divider(ui, 18.0, theme.border);
                    let skip = ui
                        .add(
                            egui::Label::new(
                                RichText::new(ui_text("跳过，先去试写区"))
                                    .font(theme.font(TypeScale::Action))
                                    .color(theme.ink_secondary),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if skip.clicked() {
                        state.complete_onboarding();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let mut next_style = ButtonStyle::primary(theme);
                        next_style.scale = TypeScale::Body;
                        next_style.radius = 12;
                        next_style.min_height = 42.0;
                        next_style.pad_x = 20.0;
                        let next_lbl = ui_text(if state.onboarding_step < 2 {
                            "下一步"
                        } else {
                            "开始使用清语"
                        });
                        if styled_button(ui, theme, &next_lbl, None, Some(Icon::ArrowRight), next_style, true)
                            .clicked()
                        {
                            if !save_key_drafts(state) {
                                state.onboarding_step = 0;
                            } else if state.onboarding_step < 2 {
                                state.onboarding_step += 1;
                            } else {
                                state.complete_onboarding();
                            }
                        }

                        if state.onboarding_step > 0 {
                            let mut back_style = ButtonStyle::secondary(theme);
                            back_style.min_height = 38.0;
                            back_style.radius = 10;
                            if styled_button(ui, theme, &ui_text("上一步"), None, None, back_style, true).clicked() {
                                state.onboarding_step -= 1;
                            }
                        }
                    });
                });
            });
    });
}

/// Saves the key and App ID typed on the first step. `false` when one could not be saved.
fn save_key_drafts(state: &mut AppState) -> bool {
    let mode = state.settings.asr_mode;
    let app_id = state.onboarding_app_id_draft.clone();
    if !app_id.trim().is_empty() {
        if !state.save_secret(&app_id, mode, SecretSlot::Secondary) {
            return false;
        }
        state.onboarding_app_id_draft.clear();
    }
    let key = state.onboarding_key_draft.clone();
    if !key.trim().is_empty() {
        if !state.save_secret(&key, mode, SecretSlot::Primary) {
            return false;
        }
        state.onboarding_key_draft.clear();
    }
    true
}

fn step_connector(ui: &mut Ui, theme: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(18.0, 2.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)],
        Stroke::new(1.0_f32, theme.border_strong),
    );
}

fn step_pill(ui: &mut Ui, theme: &Theme, index: usize, title: &str, ready: bool, current_step: &mut usize) {
    let current = *current_step == index;
    let done = *current_step > index && ready;
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let (cr, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            ui.style_mut().interaction.selectable_labels = false;
            let p = ui.painter();
            if current {
                p.add(primary(p, theme, cr, CornerRadius::same(13)));
            } else {
                p.circle_filled(cr.center(), 13.0, theme.surface_subtle);
            }
            if done {
                paint_icon(p, Rect::from_center_size(cr.center(), vec2(13.0, 13.0)), Icon::Check, theme.success);
            } else {
                p.text(
                    cr.center(),
                    Align2::CENTER_CENTER,
                    (index + 1).to_string(),
                    theme.font_bold(TypeScale::Action),
                    if current { theme.primary_ink() } else { theme.ink_secondary },
                );
            }
            ui.label(
                RichText::new(title)
                    .font(if current {
                        theme.font_bold(TypeScale::Action)
                    } else {
                        theme.font(TypeScale::Action)
                    })
                    .color(if current { theme.ink } else { theme.ink_secondary }),
            );
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *current_step = index;
    }
}

fn render_step_engine(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let total_w = ui.available_width();
    let left_w = 278.0_f32;
    let gap = 24.0_f32;
    let right_w = (total_w - left_w - gap).max(320.0);
    let active_mode = state.settings.asr_mode;

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Left column: 4 featured cards + more dropdown
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.spacing_mut().item_spacing.y = 9.0;
            ui.label(
                RichText::new(ui_text("选择识别引擎"))
                    .font(theme.font_bold(TypeScale::Heading))
                    .color(theme.ink),
            );
            ui.add_space(6.0);

            for mode in FEATURED_MODES {
                if featured_engine_card(ui, theme, mode, active_mode == mode, left_w) {
                    state.select_asr_provider(mode);
                }
            }

            let more_id = Id::new("onboarding_more_engines");
            let more_lbl = if MORE_MODES.contains(&active_mode) {
                active_mode.short_title()
            } else {
                ui_text("更多在线引擎")
            };
            let more_resp = Frame::new()
                .fill(theme.surface)
                .stroke(Stroke::new(1.0_f32, theme.border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.set_width(left_w - 30.0);
                    ui.horizontal(|ui| {
                        draw_icon(ui, Icon::MoreHorizontal, 15.0, theme.ink_secondary);
                        ui.label(
                            RichText::new(more_lbl)
                                .font(theme.font(TypeScale::Body))
                                .color(theme.ink_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            draw_icon(ui, Icon::ChevronDown, 13.0, theme.ink_secondary);
                        });
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if more_resp.clicked() {
                ui.memory_mut(|m| m.toggle_popup(more_id));
            }
            egui::popup_above_or_below_widget(
                ui,
                more_id,
                &more_resp,
                egui::AboveOrBelow::Below,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(190.0);
                    for mode in MORE_MODES {
                        if ui
                            .selectable_label(
                                mode == active_mode,
                                RichText::new(mode.short_title()).font(theme.font(TypeScale::Action)),
                            )
                            .clicked()
                        {
                            state.select_asr_provider(mode);
                            ui.close_menu();
                        }
                    }
                },
            );
        });

        // Right column: rounded surface card with VoiceIllustration + LocalSetup / inline cloud
        Frame::new()
            .fill(theme.surface)
            .stroke(Stroke::new(1.0_f32, theme.border))
            .corner_radius(CornerRadius::same(22))
            .inner_margin(Margin::symmetric(24, 22))
            .show(ui, |ui| {
                ui.set_min_size(vec2(right_w - 50.0, 396.0));
                ui.set_max_width(right_w - 50.0);
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 14.0;
                    voice_illustration(ui, theme, icon_for_provider(active_mode), right_w - 50.0);
                    if active_mode.is_cloud() {
                        ui.label(
                            RichText::new(active_mode.short_title())
                                .font(theme.font_bold(TypeScale::Title))
                                .color(theme.ink),
                        );
                        ui.label(
                            RichText::new(ui_text("使用在线识别时，音频会发给所选服务商。"))
                                .font(theme.font(TypeScale::Action))
                                .color(theme.ink_secondary),
                        );
                        render_inline_cloud_setup(ui, theme, state, active_mode, right_w - 50.0);
                    } else {
                        render_local_setup(ui, theme, state, false, false);
                    }
                });
            });
    });
}

fn featured_engine_card(
    ui: &mut Ui,
    theme: &Theme,
    mode: ASREngineMode,
    active: bool,
    width: f32,
) -> bool {
    let note = match mode {
        ASREngineMode::LocalQwenHTTP => ui_text("离线识别 · 无需密钥"),
        ASREngineMode::AliyunQwen => ui_text("在线 · 中文与方言"),
        ASREngineMode::VolcengineDoubao => ui_text("在线 · 日常口语"),
        ASREngineMode::GoogleGemini => ui_text("在线 · 多语言混输"),
        _ => mode.subtitle(),
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 70.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(15), theme.surface);
        p.rect_stroke(
            rect,
            CornerRadius::same(15),
            Stroke::new(if active { 1.5_f32 } else { 1.0_f32 }, if active { theme.accent } else { theme.border }),
            StrokeKind::Inside,
        );

        let icon_box = Rect::from_min_size(pos2(rect.left() + 14.0, rect.center().y - 19.0), vec2(38.0, 38.0));
        if active {
            p.add(primary(p, theme, icon_box, CornerRadius::same(11)));
        } else {
            p.rect_filled(icon_box, CornerRadius::same(11), theme.surface_subtle);
        }
        paint_icon(
            p,
            Rect::from_center_size(icon_box.center(), vec2(18.0, 18.0)),
            icon_for_provider(mode),
            if active { theme.primary_ink() } else { theme.ink_secondary },
        );

        let tx = icon_box.right() + 12.0;
        p.text(
            pos2(tx, rect.center().y - 10.0),
            Align2::LEFT_CENTER,
            if mode == ASREngineMode::LocalQwenHTTP { ui_text("本机识别") } else { mode.short_title() },
            theme.font_bold(TypeScale::Body),
            theme.ink,
        );
        p.text(
            pos2(tx, rect.center().y + 11.0),
            Align2::LEFT_CENTER,
            note,
            theme.font(TypeScale::Note),
            theme.ink_secondary,
        );

        if active {
            paint_icon(
                p,
                Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(18.0, 18.0)),
                Icon::CheckCircle,
                theme.accent,
            );
        }
    }
    resp.clicked()
}

fn render_inline_cloud_setup(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut AppState,
    mode: ASREngineMode,
    width: f32,
) {
    let cfg = state.settings.cloud_config(mode);
    let has_key = state.has_configured_secret(mode, SecretSlot::Primary);
    let mut consented = state.settings.is_upload_consented(mode);

    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let iw = width - 26.0;
            ui.set_width(iw);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(ui_text_fmt("{0} API Key（可稍后设置）", &[&mode.short_title()]))
                        .font(theme.font_bold(TypeScale::Action))
                        .color(theme.ink),
                );
                if let Some(url) = mode.console_url() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let r = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(ui_text("获取 Key"))
                                        .font(theme.font(TypeScale::Note))
                                        .color(theme.accent),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if r.clicked() {
                            state.open_external_url(url);
                        }
                    });
                }
            });

            if cfg.credential_mode == CredentialStorageMode::Environment {
                ui.add(
                    egui::Label::new(
                        RichText::new(ui_text_fmt(
                            "当前已设为环境变量模式（{0}），可在「识别与润色」中切换为钥匙串保存。",
                            &[&cfg.api_key_env_var],
                        ))
                        .font(theme.font(TypeScale::Note))
                        .color(theme.ink_secondary),
                    )
                    .wrap(),
                );
            } else {
                if mode == ASREngineMode::VolcengineDoubao && cfg.volc_auth_mode == VolcengineAuthMode::AppKeyPair {
                    styled_text_edit(
                        ui,
                        theme,
                        &mut state.onboarding_app_id_draft,
                        &ui_text("粘贴 App ID"),
                        true,
                        iw,
                        None,
                    );
                }
                ui.horizontal(|ui| {
                    let ph = if has_key {
                        ui_text("已保存（可留空继续）")
                    } else {
                        key_placeholder(mode, cfg.volc_auth_mode)
                    };
                    styled_text_edit(ui, theme, &mut state.onboarding_key_draft, &ph, true, (iw - 76.0).max(120.0), None);
                    let can_save = !state.onboarding_key_draft.trim().is_empty() || !state.onboarding_app_id_draft.trim().is_empty();
                    if primary_button_enabled(ui, theme, &ui_text("保存"), None, can_save).clicked() {
                        save_key_drafts(state);
                    }
                });
            }

            let recipient = state.upload_recipient(mode);
            let lbl = ui_text_fmt(
                "允许向「{0}」上传音频（密码/终端等隐私应用仍强制本机）",
                &[&recipient],
            );
            if checkbox_row(ui, theme, &mut consented, &lbl, false).changed() {
                state.set_upload_consent(consented, mode);
            }
        });
}

fn render_step_hotkey(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let w = ui.available_width();
    ui.spacing_mut().item_spacing.y = 14.0;

    ui.label(
        RichText::new(ui_text("选择语音输入快捷键"))
            .font(theme.font_bold(TypeScale::Section))
            .color(theme.ink),
    );
    let items = SHORTCUT_ORDER.map(|p| (p.key_names(), p.note(), state.settings.active_hotkey().is_none() && state.settings.hotkey_preset == p));
    for (row, pair) in items.chunks(2).enumerate() {
        if let Some(i) = option_cards(ui, theme, &format!("onboarding_shortcut_{row}"), 10.0, pair) {
            state.select_hotkey_preset(SHORTCUT_ORDER[row * 2 + i]);
        }
    }

    crate::views::shortcuts::shortcut_editor(ui, theme, state);
    if state.hotkey_registration_failed {
        ui.horizontal(|ui| {
            draw_icon(ui, Icon::AlertTriangle, 14.0, theme.warning);
            ui.label(
                RichText::new(ui_text("当前快捷键与其他应用冲突，请换一个组合"))
                    .font(theme.font(TypeScale::Note))
                    .color(theme.warning),
            );
        });
    }

    // Commit style row
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(w - 30.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(ui_text("说话结束后"))
                            .font(theme.font_bold(TypeScale::Body))
                            .color(theme.ink),
                    );
                    let sub = ui_text(if state.settings.commit_style == CommitStyle::DirectWithUndo {
                        "直接插入当前输入框，隐私应用先确认"
                    } else {
                        "先弹出简洁浮窗，编辑或按 ⌘↵ 后再上屏"
                    });
                    ui.label(RichText::new(sub).font(theme.font(TypeScale::Caption)).color(theme.ink_secondary));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut cs = state.settings.commit_style;
                    if segmented_control(
                        ui,
                        theme,
                        &mut cs,
                        &[
                            (CommitStyle::DirectWithUndo, ui_text("直接上屏")),
                            (CommitStyle::CandidateBar, ui_text("浮窗先确认")),
                        ],
                        236.0,
                        36.0,
                    ) {
                        state.settings.commit_style = cs;
                        state.persist_settings();
                    }
                });
            });
        });

    ui.label(
        RichText::new(ui_text("系统权限与状态"))
            .font(theme.font_bold(TypeScale::Section))
            .color(theme.ink),
    );

    let mic_ok = state.mic_permission == MicPermissionStatus::Granted;
    if permission_row(
        ui,
        theme,
        w,
        Icon::Mic,
        &ui_text("麦克风权限"),
        &ui_text("开始听写后才录音。识别成功后清理录音，失败时暂存以便重试。"),
        mic_ok,
        &ui_text("前往系统设置"),
    ) {
        state.open_mic_settings();
    }

    let _ = permission_row(
        ui,
        theme,
        w,
        Icon::TextCursor,
        &ui_text("自动上屏"),
        &ui_text("无需额外权限，文字会粘贴到光标处；管理员权限窗口只复制到剪贴板。"),
        true,
        &ui_text("已就绪"),
    );
}

#[allow(clippy::too_many_arguments)]
fn permission_row(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    icon: Icon,
    title: &str,
    detail: &str,
    granted: bool,
    btn_title: &str,
) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(width - 26.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (ir, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                ui.painter().rect_filled(
                    ir,
                    CornerRadius::same(9),
                    if granted { theme.success_soft } else { theme.surface_subtle },
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(ir.center(), vec2(17.0, 17.0)),
                    icon,
                    if granted { theme.success } else { theme.ink_secondary },
                );
                let text_w = (width - 200.0).max(200.0);
                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    ui.label(RichText::new(title).font(theme.font_bold(TypeScale::Body)).color(theme.ink));
                    ui.add(egui::Label::new(RichText::new(detail).font(theme.font(TypeScale::Note)).color(theme.ink_secondary)).wrap());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if granted {
                        pill_tag(
                            ui,
                            theme,
                            &ui_text("已允许"),
                            theme.success,
                            theme.success_soft,
                            Color32::TRANSPARENT,
                            Some(Icon::CheckCircle),
                        );
                    } else if secondary_button(ui, theme, btn_title, None).clicked() {
                        clicked = true;
                    }
                });
            });
        });
    clicked
}

fn render_step_ready(ui: &mut Ui, theme: &Theme, state: &AppState) {
    let active = state.settings.asr_mode;
    let w = ui.available_width();
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 16.0;
        ui.add_space(12.0);
        logo_mark(ui, theme, state.logo_texture.as_ref(), 76.0, false);

        ui.label(
            RichText::new(ui_text(if state.is_provider_quick_ready(active) {
                "引擎配置就绪"
            } else {
                "可先体验试写区"
            }))
            .font(theme.font_bold(TypeScale::Heading))
            .color(theme.ink),
        );
        ui.label(
            RichText::new(ui_text("语音输入需要可用的识别服务和麦克风权限，可在「识别与润色」中检查配置。"))
                .font(theme.font(TypeScale::Action))
                .color(theme.ink_secondary),
        );

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            summary_chip(ui, theme, &ui_text("当前引擎"), &state.current_asr_title(), icon_for_provider(active));
            summary_chip(ui, theme, &ui_text("快捷键"), &state.settings.hotkey_title(), Icon::Keyboard);
            summary_chip(ui, theme, &ui_text("安全保护"), &ui_text("隐私应用强制本机"), Icon::Shield);
        });

        let is_direct = state.settings.commit_style == CommitStyle::DirectWithUndo;
        let card_w = ((w - 24.0) / 3.0).max(200.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            tip_card(
                ui,
                theme,
                card_w,
                "1",
                &ui_text("在任意输入框按快捷键"),
                &ui_text("悬窗实时显示录音与本地/云端标识"),
            );
            tip_card(
                ui,
                theme,
                card_w,
                "2",
                &ui_text("安全整理不改原意"),
                &ui_text("自动去口水词与标点，高风险不静默覆盖"),
            );
            tip_card(
                ui,
                theme,
                card_w,
                "3",
                &ui_text(if is_direct { "说完直接出字" } else { "确认后一键上屏" }),
                &ui_text(if is_direct {
                    "隐私应用会先确认，其他输入框默认直接插入"
                } else {
                    "编辑或按 ⌘↵ 插入，切窗时自动防误贴"
                }),
            );
        });
    });
}

fn summary_chip(ui: &mut Ui, theme: &Theme, label: &str, value: &str, icon: Icon) {
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                draw_icon(ui, icon, 15.0, theme.accent);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(label).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary));
                    ui.label(RichText::new(value).font(theme.font_bold(TypeScale::Action)).color(theme.ink));
                });
            });
        });
}

fn tip_card(ui: &mut Ui, theme: &Theme, width: f32, num: &str, title: &str, detail: &str) {
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let ciw = width - 24.0;
            ui.allocate_ui_with_layout(vec2(ciw, 96.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(ciw);
                ui.set_max_width(ciw);
                ui.set_min_height(96.0);
                ui.spacing_mut().item_spacing.y = 5.0;
                let (nr, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                ui.painter().circle_filled(nr.center(), 11.0, theme.accent_soft);
                ui.painter().text(nr.center(), Align2::CENTER_CENTER, num, theme.font_bold(TypeScale::Caption), theme.accent);
                ui.label(RichText::new(title).font(theme.font_bold(TypeScale::Action)).color(theme.ink));
                ui.add(egui::Label::new(RichText::new(detail).font(theme.font(TypeScale::Caption)).color(theme.ink_secondary)).wrap());
            });
        });
}
