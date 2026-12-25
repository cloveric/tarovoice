use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Rect,
    RichText, Sense, Ui,
};
use qingyu_core::{ui_text, ASREngineMode, CommitStyle, HistoryRecord, RewriteToneStyle, TranslationLanguage};
use uuid::Uuid;

use crate::icons::{draw_icon, icon_for_provider, paint_icon, Icon};
use crate::state::{AppState, AppTab, LauncherState};
use crate::pearl::{ball, Ball};
use crate::pearl_views::{live_ball, stage};
use crate::porcelain::{capsule, porcelain};
use crate::theme::{lerp_color, with_alpha, FloatingChrome, Theme, TypeScale, RECORDING_BG};
use crate::widgets::{
    elided_galley, engine_location_badge, hairline_divider, icon_button, logo_mark, panel_switch, picker,
    picker_width, HintExt,
};

#[derive(Clone, Debug)]
pub enum QuickPanelAction {
    ToggleRecording,
    CancelTranscribing,
    SetLauncher(LauncherState),
    SetCommitDirect(bool),
    SetAIPolish(bool),
    SetTranslation(Option<TranslationLanguage>),
    SetTone(RewriteToneStyle),
    SelectEngine(ASREngineMode),
    OpenMain(Option<AppTab>),
    CopyHistory(Uuid, String),
    Quit,
}

pub fn render_floating_launcher(
    ui: &mut Ui,
    theme: &Theme,
    state: &AppState,
    interactive: bool,
    mut drag_actions: Option<&mut Vec<crate::hud::HudAction>>,
) -> Vec<QuickPanelAction> {
    if theme.is_pearl() {
        return pearl_launcher(ui, theme, state, interactive, drag_actions);
    }
    let mut actions = Vec::new();
    let recording = state.recorder.is_recording();

    // 42pt mic button with 6pt around it, 34pt logo with 10pt: both sit at equal distance from the
    // three edges next to them.
    const MIC: f32 = 42.0;
    const PAD: f32 = 6.0;
    const LOGO: f32 = 34.0;
    let name = ui
        .painter()
        .layout_no_wrap(ui_text("清语"), theme.font_bold(TypeScale::Section), theme.ink);
    let logo_inset = (MIC - LOGO) * 0.5;
    let left_w = (logo_inset + LOGO + 9.0 + name.size().x + 5.0 + 13.0 + 9.0).ceil();

    Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.floating_border()))
        .corner_radius(theme.floating_radius(27))
        .shadow(theme.floating_shadow(theme.soft_shadow()))
        .inner_margin(Margin::same(PAD as i8))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(vec2(left_w + MIC, MIC), Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (lrect, left) = ui.allocate_exact_size(vec2(left_w, MIC), Sense::click_and_drag());
                let left = left
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .hint(ui_text("展开清语面板"));
                let mut row = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(lrect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                row.spacing_mut().item_spacing.x = 0.0;
                row.add_space(logo_inset);
                logo_mark(&mut row, theme, state.logo_texture.as_ref(), LOGO, false);
                let x = lrect.left() + logo_inset + LOGO + 9.0;
                let cy = lrect.center().y;
                let chevron = Rect::from_center_size(pos2(x + name.size().x + 5.0 + 6.5, cy + 0.5), vec2(13.0, 13.0));
                let p = ui.painter();
                p.galley(pos2(x, cy - name.size().y * 0.5), name.clone(), theme.ink);
                paint_icon(p, chevron, Icon::ChevronUp, if left.hovered() { theme.ink } else { theme.ink_tertiary });
                let dragged = if let (true, Some(da)) = (interactive, drag_actions.as_deref_mut()) {
                    crate::hud::attach_hud_drag_to_response(
                        ui,
                        &left,
                        Id::new("compact_launcher_drag"),
                        da,
                    )
                } else {
                    false
                };
                if left.clicked() && interactive && !dragged {
                    actions.push(QuickPanelAction::SetLauncher(LauncherState::Expanded));
                }

                let mic_bg = if recording { RECORDING_BG } else { theme.accent_button_bg };
                let mic_fg = if recording { Color32::WHITE } else { theme.accent_button_fg };
                let tip = format!(
                    "{} · {}",
                    ui_text(if recording { "结束听写" } else { "开始听写" }),
                    state.settings.hotkey_title()
                );
                let (mrect, mresp) = ui.allocate_exact_size(vec2(MIC, MIC), Sense::click());
                let mresp = mresp.on_hover_cursor(CursorIcon::PointingHand).hint(tip);
                if ui.is_rect_visible(mrect) {
                    let fill = if mresp.hovered() {
                        lerp_color(mic_bg, if theme.dark { Color32::WHITE } else { Color32::BLACK }, 0.1)
                    } else {
                        mic_bg
                    };
                    ui.painter().circle_filled(mrect.center(), MIC * 0.5, fill);
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(mrect.center(), vec2(18.0, 18.0)),
                        if recording { Icon::Stop } else { Icon::Mic },
                        mic_fg,
                    );
                }
                if mresp.clicked() && interactive {
                    actions.push(QuickPanelAction::ToggleRecording);
                }
            });
        });

    actions
}

/// The ball on the left, where it also is in the bar while somebody speaks. No logo next to it.
fn pearl_launcher(
    ui: &mut Ui,
    theme: &Theme,
    state: &AppState,
    interactive: bool,
    drag_actions: Option<&mut Vec<crate::hud::HudAction>>,
) -> Vec<QuickPanelAction> {
    let mut actions = Vec::new();
    let (mut ignored, held) = (Vec::new(), drag_actions.is_some() && interactive);
    let drags = drag_actions.unwrap_or(&mut ignored);
    let name = ui.painter().layout_no_wrap(ui_text("清语"), theme.font_bold(TypeScale::Section), theme.ink);
    let painted = theme.floating_chrome == FloatingChrome::Painted;
    let ground = ui.painter().add(egui::Shape::Noop);
    let frame = if painted {
        Frame::new()
    } else {
        Frame::new().fill(theme.hud_background).stroke(theme.floating_stroke(theme.floating_border())).corner_radius(theme.floating_radius(27))
    };
    let shown = frame.inner_margin(Margin::same(6)).show(ui, |ui| {
        ui.allocate_ui_with_layout(vec2(52.0 + 14.0 + name.size().x + 20.0, 44.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (at, resp) = ui.allocate_exact_size(vec2(52.0, 44.0), Sense::click_and_drag());
            let tip = ui_text(if state.recorder.is_recording() { "结束听写" } else { "开始听写" });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &tip));
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand).hint(format!("{tip} · {}", state.settings.hotkey_title()));
            ball(ui, theme, "launcher", at.expand2(vec2(0.0, 6.0)), Ball { ripples: false, still: !interactive, ..live_ball(state, 17.0, 27.0) });
            let dragged = held && crate::hud::attach_hud_drag_to_response(ui, &resp, Id::new("compact_launcher_ball_drag"), drags);
            if resp.clicked() && interactive && !dragged {
                actions.push(QuickPanelAction::ToggleRecording);
            }

            let (at, resp) = ui.allocate_exact_size(vec2(14.0 + name.size().x + 20.0, 44.0), Sense::click_and_drag());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand).hint(ui_text("展开清语面板"));
            let left = at.left() + 7.0;
            let chevron = Rect::from_center_size(pos2(left + name.size().x + 7.0 + 6.5, at.center().y + 0.5), vec2(13.0, 13.0));
            ui.painter().galley(pos2(left, at.center().y - name.size().y * 0.5), name, theme.ink);
            paint_icon(ui.painter(), chevron, Icon::ChevronUp, if resp.hovered() { theme.ink } else { theme.ink_tertiary });
            let dragged = held && crate::hud::attach_hud_drag_to_response(ui, &resp, Id::new("compact_launcher_drag"), drags);
            if resp.clicked() && interactive && !dragged {
                actions.push(QuickPanelAction::SetLauncher(LauncherState::Expanded));
            }
        });
    });
    if painted {
        let rect = shown.response.rect;
        ui.painter().set(ground, porcelain(ui.painter(), theme, rect, capsule(rect)));
    }
    actions
}

pub fn render_quick_panel(
    ui: &mut Ui,
    theme: &Theme,
    state: &AppState,
    floating: bool,
    interactive: bool,
    id_prefix: &str,
) -> Vec<QuickPanelAction> {
    let mut actions = Vec::new();
    let width = theme.quick_panel_width();
    let recording = state.recorder.is_recording();
    let busy = matches!(state.hud_mode, crate::state::HUDMode::Transcribing { .. });
    let polishing = matches!(state.hud_mode, crate::state::HUDMode::Transcribing { is_polishing: true, .. });

    let frame = Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.floating_border()))
        .corner_radius(theme.floating_radius(20))
        .shadow(theme.floating_shadow(theme.hud_shadow()))
        .inner_margin(Margin::same(19));

    frame.show(ui, |ui| {
        let inner_w = width - 38.0;
        ui.vertical(|ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.spacing_mut().item_spacing = vec2(8.0, if floating { 14.0 } else { 11.0 });

        // Header
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 11.0;
            logo_mark(ui, theme, state.logo_texture.as_ref(), 42.0, false);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(ui_text("清语输入法"))
                        .font(theme.font_bold(TypeScale::Editor))
                        .color(theme.ink),
                );
                if busy || recording {
                    ui.label(
                        RichText::new(state.engine_status_line())
                            .font(theme.font(TypeScale::Note))
                            .color(theme.ink_secondary),
                    );
                } else {
                    render_engine_dropdown(ui, theme, state, interactive, id_prefix, &mut actions);
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if floating {
                    if icon_button(
                        ui,
                        theme,
                        Icon::X,
                        34.0,
                        15.0,
                        theme.ink_secondary,
                        theme.surface_subtle,
                        true,
                        &ui_text("关闭浮标"),
                    )
                    .clicked()
                        && interactive
                    {
                        actions.push(QuickPanelAction::SetLauncher(LauncherState::Closed));
                    }
                    if icon_button(
                        ui,
                        theme,
                        Icon::ChevronDown,
                        34.0,
                        15.0,
                        theme.ink_secondary,
                        theme.surface_subtle,
                        true,
                        &ui_text("收起为浮标"),
                    )
                    .clicked()
                        && interactive
                    {
                        actions.push(QuickPanelAction::SetLauncher(LauncherState::Compact));
                    }
                } else {
                    engine_location_badge(ui, theme, state.current_engine_location(), true);
                }
            });
        });

        if theme.is_pearl() {
            // The panel's own margin belongs to the waves.
            ui.add_space(-6.0);
            if stage(ui, theme, state, true, 18.0).clicked() && interactive {
                actions.push(if busy { QuickPanelAction::CancelTranscribing } else { QuickPanelAction::ToggleRecording });
            }
        } else {
            // Big 56px primary action button
            let btn_bg = if recording { RECORDING_BG } else { theme.accent_button_bg };
            let btn_fg = if recording { Color32::WHITE } else { theme.accent_button_fg };
            let (brect, bresp) = ui.allocate_exact_size(vec2(inner_w, 56.0), Sense::click());
            let bresp = bresp.on_hover_cursor(CursorIcon::PointingHand);
            if ui.is_rect_visible(brect) {
                let p = ui.painter();
                let fill = if bresp.hovered() {
                    lerp_color(btn_bg, if theme.dark { Color32::WHITE } else { Color32::BLACK }, 0.08)
                } else {
                    btn_bg
                };
                p.rect_filled(brect, CornerRadius::same(14), fill);
                let ic = if busy {
                    Icon::XCircle
                } else if recording {
                    Icon::Stop
                } else {
                    Icon::Mic
                };
                paint_icon(
                    p,
                    Rect::from_center_size(pos2(brect.left() + 26.0, brect.center().y), vec2(20.0, 20.0)),
                    ic,
                    btn_fg,
                );
                let label = ui_text(if polishing {
                    "取消润色"
                } else if busy {
                    "取消识别"
                } else if recording {
                    "结束听写"
                } else {
                    "开始听写"
                });
                let galley = p.layout_no_wrap(label, theme.font_bold(TypeScale::Section), btn_fg);
                p.galley(pos2(brect.left() + 44.0, brect.center().y - galley.size().y * 0.5), galley, btn_fg);

                if !busy {
                    let key_text = state.settings.hotkey_title();
                    let kg = p.layout_no_wrap(key_text, theme.font(TypeScale::Note), btn_fg);
                    let chip_size = vec2(kg.size().x + 18.0, kg.size().y + 10.0);
                    let chip_rect = Rect::from_min_size(
                        pos2(brect.right() - 14.0 - chip_size.x, brect.center().y - chip_size.y * 0.5),
                        chip_size,
                    );
                    let chip_bg = lerp_color(fill, btn_fg, if theme.dark && !recording { 0.10 } else { 0.14 });
                    p.rect_filled(chip_rect, CornerRadius::same(7), chip_bg);
                    p.galley(chip_rect.center() - kg.size() * 0.5, kg, btn_fg);
                }
            }
            if bresp.clicked() && interactive {
                if busy {
                    actions.push(QuickPanelAction::CancelTranscribing);
                } else {
                    actions.push(QuickPanelAction::ToggleRecording);
                }
            }
        }

        if state.hotkey_registration_failed {
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::AlertTriangle, 14.0, theme.warning);
                ui.add(
                    egui::Label::new(
                        RichText::new(ui_text("快捷键不可用，请在「快捷键与翻译」中更换"))
                            .font(theme.font(TypeScale::Note))
                            .color(theme.warning),
                    )
                    .wrap(),
                );
            });
        }

        // Toggle rows
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let mut is_direct = state.settings.commit_style == CommitStyle::DirectWithUndo;
            ui.allocate_ui_with_layout(vec2(inner_w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                draw_icon(ui, Icon::TextCursor, 16.0, theme.ink);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(ui_text("直接上屏"))
                        .font(theme.font_bold(TypeScale::Body))
                        .color(theme.ink),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if panel_switch(ui, theme, (id_prefix, "direct_sw"), &mut is_direct).changed() && interactive {
                        actions.push(QuickPanelAction::SetCommitDirect(is_direct));
                    }
                });
            });

            if !floating {
                let mut launcher_on = state.launcher != LauncherState::Closed;
                ui.allocate_ui_with_layout(vec2(inner_w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                    draw_icon(ui, Icon::Panel, 16.0, theme.ink);
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(ui_text("桌面浮标"))
                                .font(theme.font_bold(TypeScale::Body))
                                .color(theme.ink),
                        )
                        .selectable(false),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if panel_switch(ui, theme, (id_prefix, "launcher_sw"), &mut launcher_on).changed() && interactive {
                            actions.push(QuickPanelAction::SetLauncher(if launcher_on {
                                LauncherState::Compact
                            } else {
                                LauncherState::Closed
                            }));
                        }
                    });
                });
            }

            let mut ai_on = state.settings.ai_polish_enabled;
            ui.allocate_ui_with_layout(vec2(inner_w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                draw_icon(ui, Icon::Sparkles, 16.0, theme.ink);
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(ui_text("AI 润色"))
                            .font(theme.font_bold(TypeScale::Body))
                            .color(theme.ink),
                    )
                    .selectable(false),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if panel_switch(ui, theme, (id_prefix, "ai_polish_sw"), &mut ai_on).changed() && interactive {
                        actions.push(QuickPanelAction::SetAIPolish(ai_on));
                    }
                });
            });

            let language = state.settings.dictation_translation;
            let languages: Vec<_> = std::iter::once(None).chain(TranslationLanguage::ALL.map(Some))
                .map(|l| (l, l.map_or_else(|| ui_text("不翻译"), |l| l.title().to_owned()), l == language)).collect();
            let tone = state.settings.everyday_tone();
            let tones: Vec<_> = RewriteToneStyle::ALL.into_iter()
                .map(|t| (t, if t == RewriteToneStyle::None { ui_text("不选风格") } else { t.title() }, t == tone)).collect();
            // As wide as each other.
            let choice_w = picker_width(ui, theme, &languages, 74.0).max(picker_width(ui, theme, &tones, 74.0));
            if let Some(next) = panel_choice(ui, theme, id_prefix, Icon::Globe, "翻译", choice_w, &languages).filter(|_| interactive) {
                actions.push(QuickPanelAction::SetTranslation(next));
            }
            if let Some(next) = panel_choice(ui, theme, id_prefix, Icon::Wand, "风格", choice_w, &tones).filter(|_| interactive) {
                actions.push(QuickPanelAction::SetTone(next));
            }
        });

        hairline_divider(ui, theme.border);

        if !floating && !state.history.is_empty() {
            let copied_id = state.copied_history_id.map(|(id, _)| id);
            render_recent_dictations(
                ui,
                theme,
                &state.history[..state.history.len().min(3)],
                copied_id,
                interactive,
                &mut actions,
            );
        }

        // Footer
        ui.allocate_ui_with_layout(vec2(inner_w, 32.0), Layout::left_to_right(Align::Center), |ui| {
            let open_resp = ui
                .horizontal(|ui| {
                    ui.style_mut().interaction.selectable_labels = false;
                    draw_icon(ui, Icon::Sidebar, 15.0, theme.ink);
                    ui.label(
                        RichText::new(ui_text("打开主窗口"))
                            .font(theme.font(TypeScale::Action))
                            .color(theme.ink),
                    );
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if open_resp.clicked() && interactive {
                actions.push(QuickPanelAction::OpenMain(None));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if floating {
                    engine_location_badge(ui, theme, state.current_engine_location(), true);
                } else {
                    let quit_resp = ui
                        .horizontal(|ui| {
                            ui.style_mut().interaction.selectable_labels = false;
                            ui.label(
                                RichText::new(ui_text("退出"))
                                    .font(theme.font(TypeScale::Action))
                                    .color(theme.ink_secondary),
                            );
                            draw_icon(ui, Icon::Power, 15.0, theme.ink_secondary);
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if quit_resp.clicked() && interactive {
                        actions.push(QuickPanelAction::Quit);
                    }
                }
            });
        });
        });
    });

    actions
}

/// One setting of ordinary dictation. The first option turns it off.
fn panel_choice<T: Copy>(
    ui: &mut Ui,
    theme: &Theme,
    id_prefix: &str,
    icon: Icon,
    title: &str,
    choice_w: f32,
    options: &[(T, String, bool)],
) -> Option<T> {
    let mut picked = None;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, 34.0), Layout::left_to_right(Align::Center), |ui| {
        draw_icon(ui, icon, 16.0, theme.ink);
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(ui_text(title)).font(theme.font_bold(TypeScale::Body)).color(theme.ink)).selectable(false));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let current = options.iter().find(|o| o.2).map_or("", |o| o.1.as_str());
            picked = ui.push_id((id_prefix, title), |ui| picker(ui, theme, "choice", choice_w, current, options)).inner;
        });
    });
    picked
}

fn render_engine_dropdown(
    ui: &mut Ui,
    theme: &Theme,
    state: &AppState,
    interactive: bool,
    id_prefix: &str,
    actions: &mut Vec<QuickPanelAction>,
) {
    let popup_id = Id::new((id_prefix, "engine_menu"));
    let btn = ui
        .horizontal(|ui| {
            ui.style_mut().interaction.selectable_labels = false;
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(
                RichText::new(state.current_asr_title())
                    .font(theme.font_bold(TypeScale::Action))
                    .color(theme.accent),
            );
            draw_icon(ui, Icon::ChevronDown, 10.5, theme.accent);
            ui.label(
                RichText::new(&state.engine_health.title)
                    .font(theme.font(TypeScale::Caption))
                    .color(theme.ink_secondary),
            );
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if btn.clicked() && interactive {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    egui::popup_above_or_below_widget(
        ui,
        popup_id,
        &btn,
        egui::AboveOrBelow::Below,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(176.0);
            for mode in ASREngineMode::ALL {
                let sel = mode == state.settings.asr_mode;
                ui.horizontal(|ui| {
                    draw_icon(ui, icon_for_provider(mode), 13.0, if sel { theme.accent } else { theme.ink_secondary });
                    let label = state.local_asr_label(mode).map_or_else(|| mode.short_title(), str::to_owned);
                    if ui
                        .selectable_label(sel, RichText::new(label).font(theme.font(TypeScale::Action)))
                        .clicked()
                    {
                        actions.push(QuickPanelAction::SelectEngine(mode));
                        ui.close_menu();
                    }
                });
            }
            ui.separator();
            if ui
                .button(RichText::new(ui_text("识别与润色设置…")).font(theme.font(TypeScale::Action)))
                .clicked()
            {
                actions.push(QuickPanelAction::OpenMain(Some(AppTab::Engines)));
                ui.close_menu();
            }
        },
    );
}

fn render_recent_dictations(
    ui: &mut Ui,
    theme: &Theme,
    items: &[HistoryRecord],
    copied_id: Option<Uuid>,
    interactive: bool,
    actions: &mut Vec<QuickPanelAction>,
) {
    let w = ui.available_width();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.allocate_ui_with_layout(vec2(w, 24.0), Layout::left_to_right(Align::Center), |ui| {
            // Keep the nested link row as tall as this one, or its text sits lower than the title.
            ui.spacing_mut().interact_size.y = 24.0;
            draw_icon(ui, Icon::History, 15.0, theme.ink);
            ui.label(
                RichText::new(ui_text("最近听写"))
                    .font(theme.font_bold(TypeScale::Body))
                    .color(theme.ink),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let all_resp = ui
                    .horizontal(|ui| {
                        ui.style_mut().interaction.selectable_labels = false;
                        draw_icon(ui, Icon::ChevronRight, 11.0, theme.accent);
                        ui.label(
                            RichText::new(ui_text("查看全部"))
                                .font(theme.font(TypeScale::Note))
                                .color(theme.accent),
                        );
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if all_resp.clicked() && interactive {
                    actions.push(QuickPanelAction::OpenMain(Some(AppTab::History)));
                }
            });
        });

        Frame::new()
            .fill(theme.surface_subtle)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (idx, item) in items.iter().enumerate() {
                    if idx > 0 {
                        Frame::new().inner_margin(Margin::symmetric(11, 0)).show(ui, |ui| {
                            hairline_divider(ui, with_alpha(theme.border, 0.85));
                        });
                    }
                    let done = copied_id == Some(item.id);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .hint(ui_text(if done { "已复制" } else { "点击复制全文" }));
                    if ui.is_rect_visible(r) {
                        let p = ui.painter();
                        let bg = if done {
                            theme.success_soft
                        } else if resp.hovered() {
                            theme.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        };
                        if bg != Color32::TRANSPARENT {
                            p.rect_filled(r, CornerRadius::same(if idx == 0 || idx + 1 == items.len() { 8 } else { 0 }), bg);
                        }
                        let g = elided_galley(p, item.display_text(), theme.font(TypeScale::Action), theme.ink, w - 52.0);
                        p.galley(pos2(r.left() + 12.0, r.center().y - g.size().y * 0.5), g, theme.ink);
                        let ic_rect = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(15.0, 15.0));
                        paint_icon(
                            p,
                            ic_rect,
                            if done { Icon::CheckCircle } else { Icon::Copy },
                            if done { theme.success } else { theme.ink_secondary },
                        );
                    }
                    if resp.clicked() && interactive {
                        actions.push(QuickPanelAction::CopyHistory(item.id, item.display_text().to_owned()));
                    }
                }
            });
    });
}
