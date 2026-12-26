use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui,
};
use qingyu_core::{
    ui_text, ui_text_fmt, AssociationItem, CandidateItem, CandidateSession, DictationAction, EditKind, EditRisk,
    EngineLocation, HUDPosition, SceneMode, ScreenRect, TextEditItem,
};

use crate::icons::{draw_icon, icon_for_location, paint_icon, paint_spinner, Icon};
use crate::learning::LearningNotice;
use crate::pearl::{ball, Ball, Voice};
use crate::pearl_views::{loudness, recording, Recording};
use crate::state::{
    CommittedToast, FocusMismatchPrompt, FocusMismatchResolution, HUDDrawer, HUDErrorInfo, HUDMode,
};
use crate::porcelain::pill_frame;
use crate::theme::{lerp_color, with_alpha, Theme, TypeScale};
use crate::widgets::{
    icon_button, suggestion_chip, text_width, HintExt,
    elided_line, hairline_divider, inline_diff_view, logo_mark, pill_tag, set_button_row_height, styled_button, truncate_chars,
    vertical_divider, ButtonLook, ButtonStyle,
};

#[derive(Clone, Debug)]
pub enum HudAction {
    StopRecording,
    Cancel,
    CancelByKey,
    ToggleDrawer(HUDDrawer),
    EditText(String),
    SwitchScene(SceneMode),
    ToggleEdit(String),
    LearnPair(String, String),
    RestoreRaw,
    UseAlternative(CandidateItem),
    ApplyAssociation(AssociationItem),
    CopyCurrent,
    Commit,
    ManualPolish,
    ResolveFocusMismatch(FocusMismatchResolution),
    UndoCommit,
    ActOnNotice,
    ToggleToastMore,
    RevertCommitToRaw,
    ApplyLatePolish,
    RetryAudio,
    RetryRecording,
    OpenMicSettings,
    RecheckEngine,
    CopyText(String),
    DragStarted(Option<(i32, i32)>),
    DragEnded(Pos2),
    DragMoved(Pos2),
}

pub fn location_color(theme: &Theme, loc: EngineLocation) -> Color32 {
    match loc {
        EngineLocation::Local => theme.success,
        EngineLocation::Cloud => theme.warning,
        EngineLocation::Simulated => theme.ink_tertiary,
    }
}

/// Outline color of the live HUD. Shared by our own painted frame and the DWM window border.
pub fn hud_border_color(theme: &Theme, mode: &HUDMode) -> Color32 {
    match mode {
        HUDMode::FocusMismatch(_) => theme.warning_border,
        HUDMode::Error(_) => theme.danger_border,
        HUDMode::Committed(t) if !t.is_paste_request() => theme.success_border,
        _ => theme.floating_border(),
    }
}

pub fn format_elapsed(secs: f32) -> String {
    let tenths_total = (secs.max(0.0) * 10.0) as u32;
    let mins = tenths_total / 600;
    let secs_part = (tenths_total % 600) / 10;
    let tenths = tenths_total % 10;
    format!("{mins}:{secs_part:02}.{tenths}")
}

/// Interactive drag overlay with a 3px threshold for repositioning the desktop HUD viewport.
pub fn attach_hud_drag(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    enabled: bool,
    actions: &mut Vec<HudAction>,
) -> bool {
    if !enabled {
        return false;
    }
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    attach_hud_drag_to_response(ui, &resp, id, actions)
}

/// Pointer travel (in points) after which a press on the HUD becomes a drag instead of a click.
const HUD_DRAG_THRESHOLD: f32 = 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DragPhase {
    #[default]
    Idle,
    /// Pressed on the handle, not moved far enough yet: may still turn out to be a click.
    Armed,
    Dragging,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragSignal {
    Start,
    Move,
    End,
}

impl DragPhase {
    /// `pressed`: the primary button went down on the handle this frame. `down`: it is still held.
    /// `travel`: distance from the press position.
    fn advance(self, pressed: bool, down: bool, travel: f32) -> (Self, Option<DragSignal>) {
        let phase = if pressed { Self::Armed } else { self };
        match phase {
            Self::Idle => (Self::Idle, None),
            Self::Armed if !down => (Self::Idle, None),
            Self::Armed if travel >= HUD_DRAG_THRESHOLD => (Self::Dragging, Some(DragSignal::Start)),
            Self::Armed => (Self::Armed, None),
            Self::Dragging if down => (Self::Dragging, Some(DragSignal::Move)),
            Self::Dragging => (Self::Idle, Some(DragSignal::End)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct HudDrag {
    phase: DragPhase,
    /// Press position relative to the window's top-left corner, in physical pixels.
    press_offset: Option<(i32, i32)>,
    last_pass: u64,
}

/// Where the button went down inside the HUD window. Taken from the press event itself rather than
/// from the cursor at some later frame, so the window follows the pointer without losing the
/// distance covered before the drag was recognized.
fn press_offset_in_window(ui: &Ui, press_origin: Pos2) -> Option<(i32, i32)> {
    let hwnd = qingyu_platform::find_own_window_by_title("QingYuHUD")?;
    let (cx, cy) = qingyu_platform::client_offset_physical(hwnd)?;
    let ppp = ui.ctx().pixels_per_point();
    Some((
        cx + (press_origin.x * ppp).round() as i32,
        cy + (press_origin.y * ppp).round() as i32,
    ))
}

/// Attaches the HUD drag state machine to an existing `Sense::click_and_drag` response. Returns
/// `true` while the press belongs to a drag, so the caller must not treat it as a click.
pub fn attach_hud_drag_to_response(
    ui: &mut Ui,
    resp: &egui::Response,
    id: Id,
    actions: &mut Vec<HudAction>,
) -> bool {
    let key = id.with("hud_drag");
    let pass = ui.ctx().cumulative_pass_nr();
    let (pressed, down, origin, pos, delta) = ui.input(|i| {
        let p = &i.pointer;
        (p.primary_pressed(), p.primary_down(), p.press_origin(), p.latest_pos(), p.delta())
    });
    let pressed = pressed && resp.is_pointer_button_down_on();

    let mut drag = ui
        .data(|d| d.get_temp::<HudDrag>(key))
        // The handle was not on screen in between (the HUD switched state): start over.
        .filter(|d| pass.saturating_sub(d.last_pass) <= 2)
        .unwrap_or_default();
    if pressed {
        drag.press_offset = origin.and_then(|o| press_offset_in_window(ui, o));
    }
    let travel = match (origin, pos) {
        (Some(o), Some(p)) => o.distance(p),
        _ => 0.0,
    };
    let was_dragging = drag.phase == DragPhase::Dragging;
    let (phase, signal) = drag.phase.advance(pressed, down, travel);
    drag.phase = phase;
    drag.last_pass = pass;
    ui.data_mut(|d| d.insert_temp(key, drag));

    // On Windows the window follows the cursor, so the position carried here is only a fallback.
    let outer = ui.ctx().input(|i| i.viewport().outer_rect).map(|r| r.min);
    match signal {
        Some(DragSignal::Start) => {
            actions.push(HudAction::DragStarted(drag.press_offset));
            actions.push(HudAction::DragMoved(outer.unwrap_or_default() + delta));
        }
        Some(DragSignal::Move) if cfg!(windows) || delta != egui::Vec2::ZERO => {
            actions.push(HudAction::DragMoved(outer.unwrap_or_default() + delta));
        }
        Some(DragSignal::End) => actions.push(HudAction::DragEnded(outer.unwrap_or_default())),
        _ => {}
    }
    if cfg!(windows) && phase == DragPhase::Dragging {
        ui.ctx().request_repaint();
    }
    was_dragging || phase == DragPhase::Dragging
}

pub fn render_hud_mode(
    ui: &mut Ui,
    theme: &Theme,
    logo: Option<&TextureHandle>,
    mode: &HUDMode,
    action: Option<DictationAction>,
    meter_bars: &[f32],
    elapsed_secs: f32,
    warning: Option<&str>,
    is_desktop: bool,
    interactive: bool,
) -> Vec<HudAction> {
    let mut actions = Vec::new();
    match mode {
        HUDMode::Hidden => {}
        HUDMode::Recording {
            app_name,
            scene,
            location,
        } => {
            render_recording_capsule(
                ui,
                theme,
                logo,
                app_name,
                *scene,
                *location,
                action,
                elapsed_secs,
                meter_bars,
                is_desktop,
                interactive,
                &mut actions,
            );
        }
        HUDMode::Transcribing {
            engine_label,
            location,
            is_polishing,
        } => {
            render_transcribing_capsule(
                ui,
                theme,
                logo,
                engine_label,
                *location,
                *is_polishing,
                action,
                is_desktop,
                interactive,
                &mut actions,
            );
        }
        HUDMode::Candidates {
            session,
            active_drawer,
            ..
        } => {
            render_candidate_hud(
                ui,
                theme,
                logo,
                session,
                *active_drawer,
                warning,
                is_desktop,
                interactive,
                "live_hud",
                &mut actions,
            );
        }
        HUDMode::FocusMismatch(prompt) => {
            render_focus_mismatch_card(ui, theme, prompt, is_desktop, &mut actions);
        }
        HUDMode::Committed(toast) => {
            render_committed_toast(ui, theme, toast, is_desktop, &mut actions);
        }
        HUDMode::Notice(notice) => {
            render_learning_notice(ui, theme, notice, is_desktop, &mut actions);
        }
        HUDMode::Error(info) => {
            render_error_card(ui, theme, info, is_desktop, &mut actions);
        }
    }
    actions
}

pub fn action_icon(action: DictationAction) -> Icon {
    if action.language().is_some() { Icon::Globe } else { Icon::Wand }
}

/// Shows at a glance what a feature shortcut will do with this dictation.
pub fn action_badge(ui: &mut Ui, theme: &Theme, action: DictationAction) {
    let icon = action_icon(action);
    let text = if action.language().is_some() { format!("→ {}", action.choice()) } else { action.choice() };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        // The candidate header fills from the right.
        let reversed = ui.layout().prefer_right_to_left();
        if !reversed { draw_icon(ui, icon, 12.5, theme.accent); }
        ui.add(egui::Label::new(
            RichText::new(text).font(theme.font(TypeScale::Caption)).color(theme.accent),
        ).selectable(false));
        if reversed { draw_icon(ui, icon, 12.5, theme.accent); }
    })
    .response
    .hint(action.title());
}

#[allow(clippy::too_many_arguments)]
pub fn render_recording_capsule(
    ui: &mut Ui,
    theme: &Theme,
    logo: Option<&TextureHandle>,
    app_name: &str,
    scene: SceneMode,
    location: EngineLocation,
    action: Option<DictationAction>,
    elapsed: f32,
    levels: &[f32],
    is_desktop: bool,
    interactive: bool,
    actions: &mut Vec<HudAction>,
) {
    if theme.is_pearl() {
        let hint = ui_text_fmt("目标：{0}（{1}）· {2}", &[app_name, &scene.title(), &location.detail_label()]);
        let what = Recording {
            voice: Voice::Listening, title: &ui_text("正在听"), elapsed: Some(elapsed), action, location, hint: &hint,
            loudness: loudness(levels), is_desktop, interactive,
        };
        return recording(ui, theme, &what, actions);
    }
    let frame = Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.floating_border()))
        .corner_radius(theme.floating_radius(28))
        .shadow(theme.floating_shadow(theme.hud_shadow()))
        .inner_margin(Margin {
            left: 10,
            right: 5,
            top: 5,
            bottom: 5,
        });

    let inner = frame.show(ui, |ui| {
        set_button_row_height(ui, theme, TypeScale::Note, 30.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let drag_resp = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    logo_mark(ui, theme, logo, 22.0, true);

                    ui.label(
                        RichText::new(ui_text("录音中"))
                            .font(theme.font_bold(TypeScale::Note))
                            .color(theme.danger),
                    );

                    let bar_count = 8usize;
                    let start_idx = levels.len().saturating_sub(bar_count);
                    let slice = &levels[start_idx..];
                    let bars_w = bar_count as f32 * 2.8 + (bar_count - 1) as f32 * 2.2;
                    let (bars_rect, _) = ui.allocate_exact_size(vec2(bars_w, 22.0), Sense::hover());
                    if ui.is_rect_visible(bars_rect) {
                        let p = ui.painter();
                        for i in 0..bar_count {
                            let lvl = slice.get(i).copied().unwrap_or(0.18).clamp(0.0, 1.0);
                            let h = (lvl * 20.0).max(4.0);
                            let x = bars_rect.left() + i as f32 * 5.0;
                            let r = Rect::from_min_size(pos2(x, bars_rect.center().y - h * 0.5), vec2(2.8, h));
                            p.rect_filled(r, CornerRadius::same(2), theme.bird_flame);
                        }
                    }

                    ui.label(
                        RichText::new(format_elapsed(elapsed))
                            .font(theme.font(TypeScale::Note))
                            .color(theme.ink_secondary),
                    );
                })
                .response;

            if is_desktop && interactive {
                attach_hud_drag(ui, drag_resp.rect, Id::new("hud_rec_drag"), true, actions);
            }

            vertical_divider(ui, 12.0, theme.border);
            if let Some(action) = action { action_badge(ui, theme, action); }

            let loc_col = location_color(theme, location);
            let loc_tip = ui_text_fmt(
                "目标：{0}（{1}）· {2}",
                &[app_name, &scene.title(), &location.detail_label()],
            );
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                draw_icon(ui, icon_for_location(location), 13.0, loc_col);
                ui.label(
                    RichText::new(location.label())
                        .font(theme.font(TypeScale::Caption))
                        .color(loc_col),
                );
            })
            .response
            .hint(loc_tip);

            if capsule_icon(ui, theme, Icon::X, "取消录音").clicked() && interactive {
                actions.push(HudAction::Cancel);
            }

            let mut done_style = ButtonStyle::primary(theme);
            done_style.radius = 255;
            done_style.min_height = 30.0;
            done_style.scale = TypeScale::Note;
            done_style.pad_x = 11.0;
            if styled_button(ui, theme, &ui_text("完成"), None, None, done_style, true).clicked() && interactive {
                actions.push(HudAction::StopRecording);
            }
        });
    });
    let _ = inner;
}

#[allow(clippy::too_many_arguments)]
pub fn render_transcribing_capsule(
    ui: &mut Ui,
    theme: &Theme,
    logo: Option<&TextureHandle>,
    engine_label: &str,
    location: EngineLocation,
    is_polishing: bool,
    action: Option<DictationAction>,
    is_desktop: bool,
    interactive: bool,
    actions: &mut Vec<HudAction>,
) {
    let title = ui_text(match (is_polishing, action.and_then(DictationAction::language)) {
        (false, _) => "识别中…",
        (true, None) => "AI 润色中…",
        (true, Some(_)) => "翻译中…",
    });
    if theme.is_pearl() {
        let what = Recording {
            voice: Voice::Working, title: &title, elapsed: None, action, location, hint: engine_label, loudness: 0.0, is_desktop, interactive,
        };
        return recording(ui, theme, &what, actions);
    }
    let frame = Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.floating_border()))
        .corner_radius(theme.floating_radius(26))
        .shadow(theme.floating_shadow(theme.hud_shadow()))
        .inner_margin(Margin::symmetric(13, 8));

    frame.show(ui, |ui| {
        set_button_row_height(ui, theme, TypeScale::Note, 28.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let drag_resp = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    logo_mark(ui, theme, logo, 24.0, false);
                    let (sp_rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    let t = ui.input(|i| i.time);
                    paint_spinner(ui.painter(), sp_rect, theme.ink_secondary, t);
                    ui.label(
                        RichText::new(title)
                            .font(theme.font(TypeScale::Action))
                            .color(theme.ink),
                    );
                    if let Some(action) = action { action_badge(ui, theme, action); }
                })
                .response;

            if is_desktop && interactive {
                attach_hud_drag(ui, drag_resp.rect, Id::new("hud_tr_drag"), true, actions);
            }

            let loc_col = location_color(theme, location);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                draw_icon(ui, icon_for_location(location), 13.0, loc_col);
                ui.label(
                    RichText::new(location.label())
                        .font(theme.font(TypeScale::Note))
                        .color(loc_col),
                );
            })
            .response
            .hint(engine_label);

            let mut cancel_style = ButtonStyle::ghost(theme);
            cancel_style.fg = theme.ink_tertiary;
            cancel_style.scale = TypeScale::Note;
            cancel_style.min_height = 28.0;
            if styled_button(ui, theme, &ui_text("取消"), None, None, cancel_style, true).clicked() && interactive {
                actions.push(HudAction::Cancel);
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_candidate_hud(
    ui: &mut Ui,
    theme: &Theme,
    logo: Option<&TextureHandle>,
    session: &CandidateSession,
    active_drawer: Option<HUDDrawer>,
    warning: Option<&str>,
    is_desktop: bool,
    interactive: bool,
    id_prefix: &str,
    actions: &mut Vec<HudAction>,
) {
    let width = theme.hud_width();
    let applied = session.applied_edits();
    let suggested = session.suggested_edits();
    let alternatives = session.alternative_candidates();
    let latency_text = match session.llm_latency_ms {
        Some(llm_ms) if session.asr_latency_ms > 0 => {
            format!("{}+{} ms", session.asr_latency_ms, llm_ms)
        }
        Some(llm_ms) => format!("{llm_ms} ms"),
        None => {
            let ms = if session.asr_latency_ms > 0 {
                session.asr_latency_ms
            } else {
                session.polish_latency_ms
            };
            format!("{ms} ms")
        }
    };

    let mut available_drawers: Vec<HUDDrawer> = Vec::new();
    if !applied.is_empty() || session.has_changes_from_raw() {
        available_drawers.push(HUDDrawer::Changes);
    }
    if !suggested.is_empty() {
        available_drawers.push(HUDDrawer::Suggestions);
    }
    if !alternatives.is_empty() {
        available_drawers.push(HUDDrawer::Alternatives);
    }
    if !session.associations.is_empty() {
        available_drawers.push(HUDDrawer::Associations);
    }

    let mut inline_drawers: Vec<HUDDrawer> = available_drawers.iter().copied().take(2).collect();
    if let Some(act) = active_drawer {
        if available_drawers.contains(&act) && !inline_drawers.contains(&act) {
            if inline_drawers.len() >= 2 {
                inline_drawers.pop();
            }
            inline_drawers.push(act);
        }
    }
    let overflow_drawers: Vec<HUDDrawer> = available_drawers
        .iter()
        .copied()
        .filter(|d| !inline_drawers.contains(d))
        .collect();
    let visible_drawer = active_drawer.filter(|d| available_drawers.contains(d));

    let frame = Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.floating_border()))
        .corner_radius(theme.floating_radius(16))
        .shadow(theme.floating_shadow(theme.hud_shadow()))
        .inner_margin(Margin::ZERO);

    let card = frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

        // 1. Header row
        let hdr_resp = Frame::new()
            .inner_margin(Margin {
                left: 16,
                right: 16,
                top: 12,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.set_width(width - 32.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if theme.is_pearl() {
                        let (at, _) = ui.allocate_exact_size(vec2(24.0, 26.0), Sense::hover());
                        ball(ui, theme, id_prefix, at.expand(4.0), Ball { ripples: false, still: !interactive, ..Ball::new(10.0, 16.0) });
                    } else {
                        logo_mark(ui, theme, logo, 22.0, false);
                    }

                    // Scene dropdown
                    let scene_popup_id = Id::new((id_prefix, "scene_menu"));
                    let scene_lbl = session.scene.short_title();
                    let scene_btn = ui
                        .horizontal(|ui| {
                            ui.style_mut().interaction.selectable_labels = false;
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let r1 = ui.label(
                                RichText::new(&scene_lbl)
                                    .font(theme.font(TypeScale::Note))
                                    .color(theme.ink_secondary),
                            );
                            draw_icon(ui, Icon::ChevronDown, 10.0, theme.ink_tertiary);
                            r1
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .hint(ui_text("切换场景（Tab）"));
                    if scene_btn.clicked() && interactive {
                        ui.memory_mut(|m| m.toggle_popup(scene_popup_id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        scene_popup_id,
                        &scene_btn,
                        egui::AboveOrBelow::Below,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(120.0);
                            for mode in SceneMode::CONCRETE {
                                let sel = mode == session.scene;
                                let row = ui
                                    .horizontal(|ui| {
                                        draw_icon(
                                            ui,
                                            Icon::Check,
                                            12.0,
                                            if sel { theme.accent } else { Color32::TRANSPARENT },
                                        );
                                        if ui
                                            .selectable_label(
                                                sel,
                                                RichText::new(mode.title()).font(theme.font(TypeScale::Action)),
                                            )
                                            .clicked()
                                        {
                                            actions.push(HudAction::SwitchScene(mode));
                                            ui.close_menu();
                                        }
                                    })
                                    .response;
                                let _ = row;
                            }
                        },
                    );

                    ui.label(RichText::new("·").font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary));
                    ui.label(
                        RichText::new(truncate_chars(&session.active_app_name, 18))
                            .font(theme.font(TypeScale::Note))
                            .color(theme.ink_tertiary),
                    );
                    if session.has_manual_edits {
                        ui.label(
                            RichText::new(ui_text("· 已编辑"))
                                .font(theme.font(TypeScale::Caption))
                                .color(theme.ink_tertiary),
                        );
                    }
                    if session.is_private_app {
                        draw_icon(ui, Icon::Lock, 11.5, theme.warning);
                        ui.label(
                            RichText::new(ui_text("隐私"))
                                .font(theme.font(TypeScale::Caption))
                                .color(theme.warning),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let loc_col = location_color(theme, session.engine_location);
                        let tip = format!(
                            "{} · {} · {}",
                            session.engine_location.detail_label(),
                            session.asr_engine_label,
                            latency_text
                        );
                        ui.label(
                            RichText::new(session.engine_location.label())
                                .font(theme.font(TypeScale::Caption))
                                .color(loc_col),
                        )
                        .hint(&tip);
                        draw_icon(ui, icon_for_location(session.engine_location), 13.0, loc_col)
                            .hint(&tip);

                        let translating = session.action.and_then(DictationAction::language).is_some();
                        if session.is_polishing {
                            ui.add_space(4.0);
                            pill_tag(
                                ui,
                                theme,
                                &ui_text(if translating { "翻译中…" } else { "AI 润色中…" }),
                                theme.accent,
                                theme.accent_soft,
                                Color32::TRANSPARENT,
                                Some(session.action.map_or(Icon::Sparkles, action_icon)),
                            );
                        } else if let Some(action) = session.action {
                            ui.add_space(4.0);
                            if session.primary_style == qingyu_core::CandidateStyle::AiPolished {
                                action_badge(ui, theme, action);
                            } else {
                                ui.add(egui::Label::new(
                                    RichText::new(ui_text(if translating { "未翻译" } else { "未润色" })).font(theme.font(TypeScale::Caption)).color(theme.warning),
                                ).selectable(false));
                                draw_icon(ui, Icon::AlertTriangle, 11.5, theme.warning);
                            }
                        } else if session.primary_style == qingyu_core::CandidateStyle::AiPolished {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&session.rewrite_engine_label)
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.accent),
                                )
                                .selectable(false),
                            );
                            draw_icon(ui, Icon::Sparkles, 11.5, theme.accent);
                        }
                    });
                });
            })
            .response;

        if is_desktop && interactive {
            let drag_rect = Rect::from_min_max(
                pos2(hdr_resp.rect.left() + 92.0, hdr_resp.rect.top()),
                pos2(hdr_resp.rect.right() - 72.0, hdr_resp.rect.bottom()),
            );
            if drag_rect.width() > 24.0 {
                attach_hud_drag(ui, drag_rect, Id::new((id_prefix, "hdr_drag")), true, actions);
            }
        }

        // 2. Editable borderless multiline text
        Frame::new()
            .inner_margin(Margin {
                left: 16,
                right: 16,
                top: 2,
                bottom: 10,
            })
            .show(ui, |ui| {
                let inner_w = width - 32.0;
                ui.set_width(inner_w);
                if interactive {
                    let mut draft = session.edited_text.clone();
                    let max_h = if visible_drawer.is_some() { 130.0 } else { 200.0 };
                    let mut te_resp: Option<egui::Response> = None;
                    ScrollArea::vertical()
                        .id_salt((id_prefix, "editor_scroll"))
                        .max_height(max_h)
                        .show(ui, |ui| {
                            let te = TextEdit::multiline(&mut draft)
                                .id(Id::new((id_prefix, "editor")))
                                .frame(false)
                                .font(theme.font(TypeScale::Editor))
                                .text_color(theme.ink)
                                .hint_text(
                                    RichText::new(ui_text("识别结果（可直接编辑）"))
                                        .font(theme.font(TypeScale::Editor))
                                        .color(theme.ink_tertiary),
                                )
                                .desired_rows(2)
                                .desired_width(inner_w);
                            te_resp = Some(ui.add(te));
                        });
                    let draft_chars = draft.chars().count();
                    let draft_changed = draft != session.edited_text;
                    if draft_changed {
                        actions.push(HudAction::EditText(draft));
                    }
                    if let Some(r) = te_resp {
                        let focus_key = Id::new((id_prefix, "editor_autofocused_session"));
                        let cursor_key = Id::new((id_prefix, "editor_cursor_set_session"));
                        let already_focused: Option<uuid::Uuid> =
                            ui.ctx().data(|d| d.get_temp(focus_key));
                        let cursor_set: Option<uuid::Uuid> =
                            ui.ctx().data(|d| d.get_temp(cursor_key));
                        if is_desktop && already_focused != Some(session.id) {
                            let pointer_pressed = ui.input(|i| i.pointer.any_pressed());
                            let vp_focused = ui.input(|i| i.focused);
                            let user_interacted =
                                r.clicked() || draft_changed || (pointer_pressed && r.hovered());
                            if user_interacted {
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(focus_key, session.id);
                                    d.insert_temp(cursor_key, session.id);
                                });
                            } else {
                                if cursor_set != Some(session.id) {
                                    let end = egui::text::CCursor::new(draft_chars);
                                    let mut te_state = egui::TextEdit::load_state(ui.ctx(), r.id)
                                        .unwrap_or_default();
                                    te_state
                                        .cursor
                                        .set_char_range(Some(egui::text::CCursorRange::one(end)));
                                    te_state.store(ui.ctx(), r.id);
                                    ui.ctx().data_mut(|d| d.insert_temp(cursor_key, session.id));
                                }
                                if r.has_focus() {
                                    ui.ctx().data_mut(|d| d.insert_temp(focus_key, session.id));
                                } else if vp_focused || ui.memory(|m| m.focused().is_none()) {
                                    r.request_focus();
                                    if vp_focused {
                                        ui.ctx().data_mut(|d| d.insert_temp(focus_key, session.id));
                                    }
                                }
                            }
                        }
                        if r.has_focus() || is_desktop {
                            let commit_key = ui.input_mut(|i| {
                                (i.modifiers.ctrl || i.modifiers.command) && i.consume_key(i.modifiers, Key::Enter)
                            });
                            let esc_key = ui.input_mut(|i| {
                                i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, Key::Escape)
                            });
                            let tab_key = is_desktop
                                && ui.input_mut(|i| {
                                    i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, Key::Tab)
                                });
                            if commit_key {
                                actions.push(HudAction::Commit);
                            } else if esc_key {
                                actions.push(HudAction::Cancel);
                            } else if tab_key {
                                let idx = SceneMode::CONCRETE
                                    .iter()
                                    .position(|s| *s == session.scene)
                                    .unwrap_or(0);
                                let next = SceneMode::CONCRETE[(idx + 1) % SceneMode::CONCRETE.len()];
                                actions.push(HudAction::SwitchScene(next));
                            }
                        }
                    }
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&session.edited_text)
                                .font(theme.font(TypeScale::Editor))
                                .color(theme.ink),
                        )
                        .wrap(),
                    );
                }
            });

        // 3. Optional expandable drawer (max height 224)
        if let Some(drawer) = visible_drawer {
            Frame::new()
                .inner_margin(Margin {
                    left: 12,
                    right: 12,
                    top: 0,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    let dw = width - 24.0;
                    Frame::new()
                        .fill(with_alpha(theme.surface_subtle, if theme.dark { 0.68 } else { 0.78 }))
                        .stroke(Stroke::new(0.6_f32, with_alpha(theme.border, 0.75)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(dw - 24.0);
                            ScrollArea::vertical()
                                .id_salt((id_prefix, "drawer_scroll", drawer))
                                .max_height(224.0)
                                .show(ui, |ui| {
                                    ui.set_width(dw - 24.0);
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    render_drawer_content(
                                        ui,
                                        theme,
                                        session,
                                        drawer,
                                        &alternatives,
                                        &latency_text,
                                        interactive,
                                        actions,
                                    );
                                });
                        });
                });
        }

        // 4. Thin divider
        hairline_divider(ui, with_alpha(theme.border, 0.75));

        // 5. Footer action bar
        Frame::new()
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(width - 24.0);
                set_button_row_height(ui, theme, TypeScale::Body, 34.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &d in &inline_drawers {
                        render_footer_drawer_link(
                            ui,
                            theme,
                            d,
                            active_drawer == Some(d),
                            applied.len(),
                            suggested.len(),
                            alternatives.len(),
                            session.associations.len(),
                            interactive,
                            actions,
                        );
                    }

                    if !overflow_drawers.is_empty() || session.has_changes_from_raw() {
                        let more_id = Id::new((id_prefix, "more_menu"));
                        let (mr, mresp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                        let mresp = mresp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .hint(ui_text("更多选项（其他候选、联想、恢复原文）"));
                        if mresp.hovered() {
                            ui.painter().rect_filled(mr, CornerRadius::same(7), theme.surface_subtle);
                        }
                        paint_icon(ui.painter(), Rect::from_center_size(mr.center(), vec2(15.0, 15.0)), Icon::MoreHorizontal, theme.ink_secondary);
                        if mresp.clicked() && interactive {
                            ui.memory_mut(|m| m.toggle_popup(more_id));
                        }
                        egui::popup_above_or_below_widget(
                            ui,
                            more_id,
                            &mresp,
                            egui::AboveOrBelow::Above,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(170.0);
                                for &d in &overflow_drawers {
                                    let lbl = drawer_label(
                                        d,
                                        applied.len(),
                                        suggested.len(),
                                        alternatives.len(),
                                        session.associations.len(),
                                    );
                                    if ui.button(RichText::new(lbl).font(theme.font(TypeScale::Action))).clicked() {
                                        actions.push(HudAction::ToggleDrawer(d));
                                        ui.close_menu();
                                    }
                                }
                                if session.has_changes_from_raw() {
                                    if !overflow_drawers.is_empty() {
                                        ui.separator();
                                    }
                                    if ui
                                        .button(RichText::new(ui_text("恢复原文")).font(theme.font(TypeScale::Action)))
                                        .clicked()
                                    {
                                        actions.push(HudAction::RestoreRaw);
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                ui.label(
                                    RichText::new(format!("{} · {}", session.asr_engine_label, latency_text))
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.ink_tertiary),
                                );
                            },
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // Primary `上屏 Ctrl+↵` button with crisp vector return icon
                        let commit_text = format!("{}  Ctrl", ui_text("上屏"));
                        let mut cstyle = ButtonStyle::primary(theme);
                        cstyle.scale = TypeScale::Body;
                        cstyle.pad_x = 12.0;
                        cstyle.min_height = 34.0;
                        let cresp = styled_button(ui, theme, &commit_text, None, Some(Icon::CornerDownLeft), cstyle, true)
                            .hint(ui_text_fmt("上屏到「{0}」（⌘↵）", &[&session.active_app_name]));
                        if cresp.clicked() && interactive {
                            actions.push(HudAction::Commit);
                        }

                        // Cancel
                        let mut kstyle = ButtonStyle::ghost(theme);
                        kstyle.min_height = 32.0;
                        kstyle.pad_x = 8.0;
                        if styled_button(ui, theme, &ui_text("取消"), None, None, kstyle, true)
                            .hint(ui_text("取消（Esc）"))
                            .clicked()
                            && interactive
                        {
                            actions.push(HudAction::Cancel);
                        }

                        // Copy icon
                        let (cr, cpresp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                        let cpresp = cpresp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .hint(ui_text("复制当前文本"));
                        if cpresp.hovered() {
                            ui.painter().rect_filled(cr, CornerRadius::same(7), theme.surface_subtle);
                        }
                        paint_icon(ui.painter(), Rect::from_center_size(cr.center(), vec2(16.0, 16.0)), Icon::Copy, theme.ink_secondary);
                        if cpresp.clicked() && interactive {
                            actions.push(HudAction::CopyCurrent);
                        }

                        if !session.is_private_app {
                            let mut ps = if session.is_polishing {
                                ButtonStyle {
                                    look: ButtonLook::Plain,
                                    bg: theme.warning_soft,
                                    bg_hover: lerp_color(theme.warning_soft, theme.warning, 0.08),
                                    bg_active: theme.warning_soft,
                                    fg: theme.warning,
                                    border: Color32::TRANSPARENT,
                                    radius: 255,
                                    pad_x: 8.0,
                                    min_height: 28.0,
                                    min_width: 0.0,
                                    scale: TypeScale::Caption,
                                    bold: false,
                                }
                            } else {
                                let mut s = ButtonStyle::accent_soft(theme);
                                s.border = Color32::TRANSPARENT;
                                s.radius = 255;
                                s.pad_x = 8.0;
                                s.min_height = 28.0;
                                s.scale = TypeScale::Caption;
                                s
                            };
                            ps.bold = false;
                            let translating = session.action.and_then(DictationAction::language).is_some();
                            let plbl = ui_text(match (session.is_polishing, session.cached_llm_polish.is_some(), translating) {
                                (true, _, false) => "取消润色",
                                (true, _, true) => "取消翻译",
                                (false, true, false) => "重新润色",
                                (false, true, true) => "重新翻译",
                                (false, false, false) if session.action.is_some() => "AI 润色",
                                (false, false, false) => "深度整理",
                                (false, false, true) => "翻译",
                            });
                            let pic = if session.is_polishing { Icon::X } else { session.action.map_or(Icon::Sparkles, action_icon) };
                            let hint = if session.action.is_some() { plbl.clone() } else { ui_text("使用 AI 后端润色当前听写（不限字数）") };
                            let galley = ui.painter().layout_no_wrap(
                                plbl.clone(),
                                theme.font(TypeScale::Caption),
                                ps.fg,
                            );
                            let full_w = galley.size().x + 14.0 + 6.0 + ps.pad_x * 2.0 + 6.0;
                            if ui.available_width() >= full_w {
                                if styled_button(ui, theme, &plbl, Some(pic), None, ps, true)
                                    .hint(hint)
                                    .clicked()
                                    && interactive
                                {
                                    actions.push(HudAction::ManualPolish);
                                }
                            } else {
                                let (pr, presp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                                let presp = presp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .hint(if session.action.is_some() { hint } else { format!("{plbl} · {hint}") });
                                let bg = if presp.hovered() { ps.bg_hover } else { ps.bg };
                                ui.painter().rect_filled(pr, CornerRadius::same(14), bg);
                                paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(pr.center(), vec2(14.0, 14.0)),
                                    pic,
                                    ps.fg,
                                );
                                if presp.clicked() && interactive {
                                    actions.push(HudAction::ManualPolish);
                                }
                            }
                        }
                    });
                });
            });
        });
    });

    if let Some(msg) = warning {
        let galley = ui
            .painter()
            .layout_no_wrap(msg.to_string(), theme.font(TypeScale::Caption), theme.warning);
        let pill_rect = Rect::from_center_size(
            pos2(card.response.rect.center().x, card.response.rect.top() + 18.0),
            galley.size() + vec2(18.0, 10.0),
        );
        ui.painter().rect_filled(pill_rect, CornerRadius::same(14), theme.warning_soft);
        ui.painter().rect_stroke(pill_rect, CornerRadius::same(14), Stroke::new(1.0_f32, theme.warning_border), StrokeKind::Inside);
        ui.painter().galley(pill_rect.center() - galley.size() * 0.5, galley, theme.warning);
    }
}

fn drawer_label(
    drawer: HUDDrawer,
    applied: usize,
    suggested: usize,
    alternatives: usize,
    associations: usize,
) -> String {
    match drawer {
        HUDDrawer::Changes => {
            if applied > 0 {
                ui_text_fmt("改动 {0}", &[&applied.to_string()])
            } else {
                ui_text("原文")
            }
        }
        HUDDrawer::Suggestions => ui_text_fmt("建议 {0}", &[&suggested.to_string()]),
        HUDDrawer::Alternatives => ui_text_fmt("候选 {0}", &[&alternatives.to_string()]),
        HUDDrawer::Associations => ui_text_fmt("联想 {0}", &[&associations.to_string()]),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_footer_drawer_link(
    ui: &mut Ui,
    theme: &Theme,
    drawer: HUDDrawer,
    is_open: bool,
    applied: usize,
    suggested: usize,
    alternatives: usize,
    associations: usize,
    interactive: bool,
    actions: &mut Vec<HudAction>,
) {
    let label = drawer_label(drawer, applied, suggested, alternatives, associations);
    let is_suggestion = drawer == HUDDrawer::Suggestions;
    let fg = if is_suggestion {
        theme.warning
    } else if is_open {
        if drawer == HUDDrawer::Associations {
            theme.assoc
        } else {
            theme.accent
        }
    } else {
        theme.ink_secondary
    };
    let bg = if !is_open {
        Color32::TRANSPARENT
    } else if is_suggestion {
        theme.warning_soft
    } else if drawer == HUDDrawer::Associations {
        theme.assoc_soft
    } else {
        theme.accent_soft
    };
    let style = ButtonStyle {
        look: ButtonLook::Plain,
        bg,
        bg_hover: if bg == Color32::TRANSPARENT {
            theme.surface_subtle
        } else {
            lerp_color(bg, fg, 0.08)
        },
        bg_active: theme.accent_soft,
        fg,
        border: Color32::TRANSPARENT,
        radius: 255,
        pad_x: if is_open { 9.0 } else { 6.0 },
        min_height: 28.0,
        min_width: 0.0,
        scale: TypeScale::Action,
        bold: is_open || is_suggestion,
    };
    let ic = if is_suggestion { Some(Icon::AlertCircle) } else { None };
    if styled_button(ui, theme, &label, ic, None, style, true).clicked() && interactive {
        actions.push(HudAction::ToggleDrawer(drawer));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_drawer_content(
    ui: &mut Ui,
    theme: &Theme,
    session: &CandidateSession,
    drawer: HUDDrawer,
    alternatives: &[&CandidateItem],
    latency_text: &str,
    interactive: bool,
    actions: &mut Vec<HudAction>,
) {
    match drawer {
        HUDDrawer::Changes => {
            ui.horizontal(|ui| {
                let restore = ui_text("一键恢复原文");
                let restore_w = text_width(ui, &restore, theme.font_bold(TypeScale::Caption)) + 24.0;
                let title_w = (ui.available_width() - restore_w).max(120.0);
                ui.allocate_ui_with_layout(vec2(title_w, 24.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_max_width(title_w);
                    ui.add(
                        egui::Label::new(
                            RichText::new(ui_text("改动对比（删除线为移除，下划线为新增）"))
                                .font(theme.font_bold(TypeScale::Caption))
                                .color(theme.ink_secondary),
                        )
                        .wrap(),
                    );
                });
                if session.has_changes_from_raw() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut st = ButtonStyle::ghost(theme);
                        st.fg = theme.accent;
                        st.bold = true;
                        st.scale = TypeScale::Caption;
                        st.min_height = 24.0;
                        st.pad_x = 6.0;
                        if styled_button(ui, theme, &restore, None, None, st, true).clicked()
                            && interactive
                        {
                            actions.push(HudAction::RestoreRaw);
                        }
                    });
                }
            });

            Frame::new()
                .fill(theme.surface)
                .stroke(Stroke::new(1.0_f32, theme.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    inline_diff_view(ui, theme, &session.diff_segments);
                });

            let applied = session.applied_edits();
            let visible_applied: Vec<_> = if let Some(llm) = applied
                .iter()
                .copied()
                .find(|e| e.kind == qingyu_core::EditKind::LlmRewrite)
            {
                vec![llm]
            } else {
                applied
            };
            for edit in visible_applied {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let ic = match edit.risk {
                        EditRisk::High => Icon::AlertCircle,
                        _ => Icon::Sparkles,
                    };
                    draw_icon(ui, ic, 13.0, theme.accent);
                    let summary = edit_summary(edit);
                    let text_w = (ui.available_width() - 62.0).max(80.0);
                    ui.allocate_ui(vec2(text_w, 24.0), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(summary).font(theme.font(TypeScale::Note)).color(theme.ink),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut st = ButtonStyle::secondary(theme);
                        st.scale = TypeScale::Caption;
                        st.min_height = 26.0;
                        st.pad_x = 9.0;
                        if styled_button(ui, theme, &ui_text("撤销"), None, None, st, true).clicked() && interactive {
                            actions.push(HudAction::ToggleEdit(edit.id.clone()));
                        }
                    });
                });
            }

            ui.label(
                RichText::new(format!(
                    "{} · {} · {}",
                    session.asr_engine_label,
                    latency_text,
                    session.primary_style.title()
                ))
                .font(theme.font(TypeScale::Caption))
                .color(theme.ink_tertiary),
            );
        }
        HUDDrawer::Suggestions => {
            ui.add(
                egui::Label::new(
                    RichText::new(ui_text("以下改动可能影响原意、人名或数字，默认未静默覆盖："))
                        .font(theme.font(TypeScale::Caption))
                        .color(theme.warning),
                )
                .wrap(),
            );
            for edit in session.suggested_edits() {
                Frame::new()
                    .fill(theme.surface)
                    .stroke(Stroke::new(1.0_f32, theme.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            draw_icon(ui, Icon::AlertCircle, 14.0, theme.warning);
                            let btn_reserve = if edit.learnable_pair { 142.0 } else { 62.0 };
                            let text_w = (ui.available_width() - btn_reserve).max(100.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(text_w);
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(edit_summary(edit))
                                            .font(theme.font_bold(TypeScale::Action))
                                            .color(theme.ink),
                                    )
                                    .wrap(),
                                );
                                if let Some(ref note) = edit.protection_note {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(note)
                                                .font(theme.font(TypeScale::Caption))
                                                .color(theme.ink_tertiary),
                                        )
                                        .wrap(),
                                    );
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let apply_style = ButtonStyle {
                                    look: ButtonLook::Plain,
                                    bg: theme.warning_soft,
                                    bg_hover: lerp_color(theme.warning_soft, theme.warning, 0.14),
                                    bg_active: lerp_color(theme.warning_soft, theme.warning, 0.22),
                                    fg: theme.warning,
                                    border: theme.warning_border,
                                    radius: 7,
                                    pad_x: 9.0,
                                    min_height: 28.0,
                                    min_width: 0.0,
                                    scale: TypeScale::Caption,
                                    bold: true,
                                };
                                if styled_button(ui, theme, &ui_text("应用"), None, None, apply_style, true).clicked()
                                    && interactive
                                {
                                    actions.push(HudAction::ToggleEdit(edit.id.clone()));
                                }
                                if edit.learnable_pair {
                                    let mut ls = ButtonStyle::secondary(theme);
                                    ls.scale = TypeScale::Caption;
                                    ls.min_height = 28.0;
                                    ls.pad_x = 8.0;
                                    if styled_button(ui, theme, &ui_text("记住词条"), None, None, ls, true).clicked()
                                        && interactive
                                    {
                                        actions.push(HudAction::LearnPair(
                                            edit.original.clone(),
                                            edit.replacement.clone(),
                                        ));
                                    }
                                }
                            });
                        });
                    });
            }
        }
        HUDDrawer::Alternatives => {
            for item in alternatives {
                Frame::new()
                    .fill(theme.surface)
                    .stroke(Stroke::new(1.0_f32, theme.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let text_w = (ui.available_width() - 68.0).max(100.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(text_w);
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(item.style.title())
                                            .font(theme.font_bold(TypeScale::Caption))
                                            .color(if item.is_high_risk { theme.warning } else { theme.accent }),
                                    );
                                    // The raw transcript uses its own title as the note, so skip the repeat.
                                    if let Some(note) = item.note.as_ref().filter(|n| **n != item.style.title()) {
                                        ui.label(
                                            RichText::new(note)
                                                .font(theme.font(TypeScale::Caption))
                                                .color(theme.ink_tertiary),
                                        );
                                    }
                                });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&item.text)
                                            .font(theme.font(TypeScale::Action))
                                            .color(theme.ink),
                                    )
                                    .wrap(),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut st = ButtonStyle::accent_soft(theme);
                                st.scale = TypeScale::Caption;
                                st.min_height = 28.0;
                                st.border = Color32::TRANSPARENT;
                                if styled_button(ui, theme, &ui_text("采用"), None, None, st, true).clicked()
                                    && interactive
                                {
                                    actions.push(HudAction::UseAlternative((*item).clone()));
                                }
                            });
                        });
                    });
            }
        }
        HUDDrawer::Associations => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for item in &session.associations {
                    let chip = suggestion_chip(ui, theme, &item.display_text, &item.source.label(), true);
                    if chip.clicked() && interactive {
                        actions.push(HudAction::ApplyAssociation(item.clone()));
                    }
                }
            });
        }
    }
}

fn edit_summary(edit: &TextEditItem) -> String {
    match edit.kind {
        EditKind::PunctuationAndSpacing | EditKind::Enumeration | EditKind::TonePolish => {
            ui_text_fmt("{0}：{1}", &[&edit.kind.label(), &edit.reason])
        }
        EditKind::FillerRemoval => edit.reason.clone(),
        EditKind::AliasCorrection | EditKind::TermRestoration | EditKind::Homophone | EditKind::SpokenNumber => {
            ui_text_fmt("{0} → {1}（{2}）", &[&edit.original, &edit.replacement, &edit.kind.label()])
        }
        EditKind::SelfCorrection | EditKind::LlmRewrite => {
            let orig = truncate_chars(&edit.original, 26);
            let rep = truncate_chars(&edit.replacement, 26);
            ui_text_fmt("{0}：{1}", &[&edit.reason, &format!("{orig} → {rep}")])
        }
    }
}

const FOCUS_CHOICES: [FocusMismatchResolution; 3] = [
    FocusMismatchResolution::CopyOnly,
    FocusMismatchResolution::InsertIntoActual,
    FocusMismatchResolution::ReturnToExpected,
];

// Process a whole frame in order. A key held across the transition must not confirm twice.
fn focus_shortcut(input: &mut egui::InputState, selected: &mut usize) -> Option<FocusMismatchResolution> {
    if !input.focused { return None; }
    let mut confirmed = None;
    input.events.retain(|event| {
        let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = event else {
            return true;
        };
        if !modifiers.is_none() { return true; }
        let n = FOCUS_CHOICES.len();
        match key {
            Key::ArrowUp => *selected = (*selected + n - 1) % n,
            Key::ArrowDown => *selected = (*selected + 1) % n,
            Key::Enter => {
                if !repeat && confirmed.is_none() { confirmed = Some(FOCUS_CHOICES[*selected]); }
            }
            _ => return true,
        }
        false
    });
    confirmed
}

pub fn render_focus_mismatch_card(
    ui: &mut Ui,
    theme: &Theme,
    prompt: &FocusMismatchPrompt,
    is_desktop: bool,
    actions: &mut Vec<HudAction>,
) {
    let width = theme.hud_width();
    Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.warning_border))
        .corner_radius(theme.floating_radius(Theme::PANEL_RADIUS))
        .shadow(theme.floating_shadow(theme.hud_shadow()))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width - 28.0);
                ui.set_max_width(width - 28.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 10.0);

            let hdr = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    draw_icon(ui, Icon::AlertTriangle, 17.0, theme.warning);
                    ui.label(
                        RichText::new(ui_text("焦点已切换，已暂停自动上屏"))
                            .font(theme.font_bold(TypeScale::Body))
                            .color(theme.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        pill_tag(
                            ui,
                            theme,
                            &ui_text("防误插入"),
                            theme.warning,
                            theme.warning_soft,
                            Color32::TRANSPARENT,
                            Some(Icon::ShieldAlert),
                        );
                    });
                })
                .response;
            if is_desktop {
                attach_hud_drag(ui, hdr.rect, Id::new("hud_fm_drag"), true, actions);
            }

            let explain = ui_text_fmt(
                "录音开始时你在「{0}」，当前前台是「{1}」。请选择上屏目标，或只复制文本。",
                &[&prompt.expected.target.app_name, &prompt.actual.target.app_name],
            );
            ui.add(egui::Label::new(RichText::new(explain).font(theme.font(TypeScale::Action)).color(theme.ink_secondary)).wrap());

            Frame::new()
                .fill(theme.surface_subtle)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&prompt.text, 90))
                                .font(theme.font(TypeScale::Action))
                                .color(theme.ink),
                        )
                        .wrap(),
                    );
                });

            let id = ui.make_persistent_id(("focus-choice", prompt.session.id));
            let mut selected = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or_default();
            let mut resolved = None;
            if is_desktop && !ui.memory(|m| m.any_popup_open()) {
                resolved = ui.input_mut(|i| focus_shortcut(i, &mut selected));
                ui.data_mut(|d| d.insert_temp(id, selected));
            }
            let labels = [
                ui_text("仅复制到剪贴板"),
                ui_text_fmt("插入「{0}」", &[&truncate_chars(&prompt.actual.target.app_name, 16)]),
                ui_text_fmt("切回「{0}」上屏", &[&truncate_chars(&prompt.expected.target.app_name, 16)]),
            ];
            ui.spacing_mut().item_spacing.y = 6.0;
            for (idx, label) in labels.iter().enumerate() {
                let mut style = if selected == idx {
                    ButtonStyle::primary(theme)
                } else {
                    ButtonStyle::secondary(theme)
                };
                style.min_width = ui.available_width();
                if styled_button(ui, theme, label, None, None, style, true).clicked() && resolved.is_none() {
                    resolved = Some(FOCUS_CHOICES[idx]);
                }
            }
            if is_desktop {
                ui.label(RichText::new(ui_text("↑↓ 选择 · Enter 确认 · Esc 取消"))
                    .font(theme.font(TypeScale::Caption)).color(theme.ink_secondary));
            }
            if let Some(choice) = resolved {
                actions.push(HudAction::ResolveFocusMismatch(choice));
            }
            });
        });
}

fn capsule_icon(ui: &mut Ui, theme: &Theme, icon: Icon, hint: &str) -> egui::Response {
    let size = 15.0;
    icon_button(ui, theme, icon, 30.0, size, theme.ink_secondary, Color32::TRANSPARENT, true, &ui_text(hint))
}

pub fn render_committed_toast(
    ui: &mut Ui,
    theme: &Theme,
    toast: &CommittedToast,
    is_desktop: bool,
    actions: &mut Vec<HudAction>,
) {
    let meaning = (!toast.is_paste_request()).then_some(theme.success_border);
    pill_frame(ui, theme, meaning, Margin { left: 14, right: 6, top: 4, bottom: 4 }, |ui| {
        set_button_row_height(ui, theme, TypeScale::Caption, 30.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let drag = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (icon, color) = if toast.is_paste_request() {
                        (Icon::ArrowUpRight, theme.accent)
                    } else {
                        (Icon::CheckCircle, theme.success)
                    };
                    draw_icon(ui, icon, 14.0, color);
                    elided_line(ui, &toast.outcome_title, theme.font(TypeScale::Caption), theme.ink_secondary, 190.0);
                    let (dot, _) = ui.allocate_exact_size(vec2(4.0, 12.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 1.5, theme.ink_tertiary);
                    let font = theme.font_bold(TypeScale::Note);
                    if toast.is_clipboard_fallback {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.set_max_width(255.0);
                            ui.label(RichText::new(&toast.outcome_note).font(font).color(theme.ink));
                            elided_line(ui, &toast.text, theme.font(TypeScale::Caption), theme.ink_tertiary, 255.0);
                        });
                    } else {
                        elided_line(ui, &toast.outcome_note, font, theme.ink, 178.0);
                    }
                })
                .response;
            if is_desktop {
                attach_hud_drag(ui, drag.rect, Id::new("hud_toast_drag"), true, actions);
            }
            ui.add_space(12.0);
            vertical_divider(ui, 16.0, theme.border);
            ui.add_space(5.0);

            let changed = toast.text != toast.raw_text;
            // A popup would be clipped by this borderless viewport. Reveal the command inline.
            if changed && (toast.show_more || toast.is_clipboard_fallback) {
                let mut st = ButtonStyle::accent_soft(theme);
                st.border = Color32::TRANSPARENT;
                st.scale = TypeScale::Caption;
                st.min_height = 28.0;
                st.pad_x = 8.0;
                let lbl = ui_text(if toast.is_clipboard_fallback { "复制原文" } else { "切回原文" });
                if styled_button(ui, theme, &lbl, None, None, st, true).clicked() {
                    actions.push(HudAction::RevertCommitToRaw);
                }
                ui.add_space(3.0);
            }
            if toast.is_paste_request()
                && capsule_icon(ui, theme, Icon::Copy, "未上屏？复制本次听写后手动粘贴").clicked()
            {
                actions.push(HudAction::CopyText(toast.text.clone()));
            }
            if toast.polish_pending {
                ui.add(
                    egui::Label::new(
                        RichText::new(ui_text("润色中…"))
                            .font(theme.font(TypeScale::Caption))
                            .color(theme.ink_secondary),
                    )
                    .selectable(false),
                );
            } else if toast.late_polished_text.is_some() {
                let mut st = ButtonStyle::primary(theme);
                st.scale = TypeScale::Note;
                st.min_height = 28.0;
                st.pad_x = 10.0;
                if styled_button(ui, theme, &ui_text("换成润色版"), None, None, st, true).clicked() {
                    actions.push(HudAction::ApplyLatePolish);
                }
            }
            if toast.can_undo && !toast.is_clipboard_fallback {
                let mut st = ButtonStyle::ghost(theme);
                st.fg = theme.ink;
                st.scale = TypeScale::Caption;
                st.pad_x = 6.0;
                st.min_height = 30.0;
                if styled_button(ui, theme, &ui_text("撤销"), None, None, st, true).clicked() {
                    actions.push(HudAction::UndoCommit);
                }
            }
            if changed && !toast.is_clipboard_fallback
                && capsule_icon(ui, theme, Icon::MoreHorizontal, "更多选项").clicked()
            {
                actions.push(HudAction::ToggleToastMore);
            }
            if capsule_icon(ui, theme, Icon::X, "关闭").clicked() {
                actions.push(HudAction::Cancel);
            }
        });
    });
}

pub fn render_learning_notice(
    ui: &mut Ui,
    theme: &Theme,
    notice: &LearningNotice,
    is_desktop: bool,
    actions: &mut Vec<HudAction>,
) {
    pill_frame(ui, theme, None, Margin { left: 14, right: 6, top: 4, bottom: 4 }, |ui| {
        set_button_row_height(ui, theme, TypeScale::Caption, 30.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let text = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    draw_icon(ui, notice.icon(), 14.0, theme.accent);
                    elided_line(ui, &notice.title(), theme.font(TypeScale::Caption), theme.ink_secondary, 190.0);
                    let detail = notice.detail();
                    if !detail.is_empty() {
                        elided_line(ui, &detail, theme.font_bold(TypeScale::Note), theme.ink, 260.0);
                    }
                })
                .response;
            if is_desktop {
                attach_hud_drag(ui, text.rect, Id::new("hud_notice_drag"), true, actions);
            }
            ui.add_space(12.0);
            vertical_divider(ui, 16.0, theme.border);
            ui.add_space(5.0);
            let mut st = ButtonStyle::ghost(theme);
            st.fg = theme.ink;
            st.scale = TypeScale::Caption;
            st.pad_x = 6.0;
            st.min_height = 30.0;
            if styled_button(ui, theme, &notice.action_title(), None, None, st, true).clicked() {
                actions.push(HudAction::ActOnNotice);
            }
            if capsule_icon(ui, theme, Icon::X, "关闭").clicked() {
                actions.push(HudAction::Cancel);
            }
        });
    });
}

pub fn render_error_card(
    ui: &mut Ui,
    theme: &Theme,
    info: &HUDErrorInfo,
    is_desktop: bool,
    actions: &mut Vec<HudAction>,
) {
    let width = theme.hud_width();
    Frame::new()
        .fill(theme.hud_background)
        .stroke(theme.floating_stroke(theme.danger_border))
        .corner_radius(theme.floating_radius(Theme::PANEL_RADIUS))
        .shadow(theme.floating_shadow(theme.hud_shadow()))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width - 28.0);
                ui.set_max_width(width - 28.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 10.0);

            let hdr = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    pill_tag(
                        ui,
                        theme,
                        &ui_text("操作未完成"),
                        theme.danger,
                        theme.danger_soft,
                        Color32::TRANSPARENT,
                        Some(Icon::AlertTriangle),
                    );
                    ui.label(
                        RichText::new(&info.title)
                            .font(theme.font_bold(TypeScale::Body))
                            .color(theme.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        crate::widgets::engine_location_badge(ui, theme, info.location, true);
                    });
                })
                .response;
            if is_desktop {
                attach_hud_drag(ui, hdr.rect, Id::new("hud_err_drag"), true, actions);
            }

            ui.add(
                egui::Label::new(
                    RichText::new(&info.message)
                        .font(theme.font(TypeScale::Action))
                        .color(theme.ink_secondary),
                )
                .wrap(),
            );

            ui.allocate_ui_with_layout(
                vec2(width - 28.0, 34.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.set_width(width - 28.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                let sec = ButtonStyle::subtle(theme);
                let pri = ButtonStyle::primary(theme);
                if styled_button(ui, theme, &ui_text("关闭"), None, None, sec, true).clicked() {
                    actions.push(HudAction::Cancel);
                }
                if info.can_retry_recording
                    && styled_button(ui, theme, &ui_text("重新录音"), None, None, pri, true).clicked()
                {
                    actions.push(HudAction::RetryRecording);
                }
                if info.can_retry_audio
                    && styled_button(ui, theme, &ui_text("重试识别"), None, None, pri, true).clicked()
                {
                    actions.push(HudAction::RetryAudio);
                }
                if let Some(ref text) = info.preserved_text {
                    if styled_button(ui, theme, &ui_text("再次复制"), None, None, sec, true).clicked() {
                        actions.push(HudAction::CopyText(text.clone()));
                    }
                }
                if info.can_open_mic_settings
                    && styled_button(ui, theme, &ui_text("打开麦克风设置"), None, None, pri, true).clicked()
                {
                    actions.push(HudAction::OpenMicSettings);
                }
                if info.can_recheck_engine
                    && styled_button(ui, theme, &ui_text("检测服务"), None, None, sec, true).clicked()
                {
                    actions.push(HudAction::RecheckEngine);
                }
            });
            });
        });
}

/// Computes HUD screen rect using `HUDPosition` fractions inside the active monitor work area.
pub fn compute_hud_rect(
    size: egui::Vec2,
    work_area: ScreenRect,
    position: Option<&HUDPosition>,
) -> ScreenRect {
    HUDPosition::frame_for(size.x as f64, size.y as f64, work_area, position)
}

pub fn clamp_physical_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    work_area: ScreenRect,
    scale: f64,
) -> (i32, i32, i32, i32) {
    let s = scale.max(1.0);
    let w_phys = (width * s).round().max(1.0) as i32;
    let h_phys = (height * s).round().max(1.0) as i32;
    let wa_left = (work_area.x * s).round() as i32;
    let wa_top = (work_area.y * s).round() as i32;
    let wa_right = (work_area.right() * s).round() as i32;
    let wa_bottom = (work_area.bottom() * s).round() as i32;
    let max_x = (wa_right - w_phys).max(wa_left);
    let max_y = (wa_bottom - h_phys).max(wa_top);
    let x_phys = ((x * s).round() as i32).clamp(wa_left, max_x);
    let y_phys = ((y * s).round() as i32).clamp(wa_top, max_y);
    (x_phys, y_phys, w_phys, h_phys)
}

/// Clamps a logical rect to `work_area` in physical pixels and returns both the logical
/// `(pos, size)` that `egui-winit` multiplies back to the exact same integer physical pixels
/// on `round()` and the physical `(x, y, w, h)` tuple for `SetWindowPos`.
pub fn clamp_viewport_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    work_area: ScreenRect,
    scale: f64,
) -> (Pos2, egui::Vec2, (i32, i32, i32, i32)) {
    let s = scale.max(1.0);
    let (px, py, pw, ph) = clamp_physical_rect(x, y, width, height, work_area, s);
    let pos = pos2((px as f64 / s) as f32, (py as f64 / s) as f32);
    let size = vec2((pw as f64 / s) as f32, (ph as f64 / s) as f32);
    (pos, size, (px, py, pw, ph))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_hud_preserves_click_targets_and_overflow_actions() {
        use egui::{Event, Modifiers, PointerButton};
        use qingyu_core::AppPalette;
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(egui::FontFamily::Name(crate::theme::FONT_BOLD.into()), prop);
        ctx.set_fonts(fonts);
        let theme = Theme::new(AppPalette::MonoWarmGray, qingyu_core::PearlColour::Dawn, false);
        theme.apply_to_egui_context(&ctx);

        let frame = |mode: &HUDMode, events: Vec<Event>| {
            let mut rect = Rect::NOTHING;
            let mut actions = Vec::new();
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    rect = ui.vertical(|ui| {
                        actions = render_hud_mode(ui, &theme, None, mode, None, &[0.5; 24], 3.4, None, true, true);
                    }).response.rect;
                });
            });
            (rect, actions)
        };
        let click = |mode: &HUDMode, pos: Pos2| {
            let button = |pressed| Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(mode, vec![Event::PointerMoved(pos), button(true)]);
            frame(mode, vec![button(false)]).1
        };
        let mut toast = CommittedToast {
            text: "Edited".into(), raw_text: "Original".into(),
            inserted_into_sandbox: false, is_clipboard_fallback: false,
            outcome_title: "Paste requested".into(), outcome_note: "TaroBird".into(),
            can_undo: true, polish_pending: false, late_polished_text: None, late_polish_label: None,
            history_record_id: None, show_more: false, committed_at: std::time::Instant::now(),
        };
        let mode = HUDMode::Committed(toast.clone());
        let (bar, _) = frame(&mode, vec![]);
        assert!(bar.width() < 400.0 && bar.height() < 50.0, "{bar:?}");
        assert!(matches!(click(&mode, bar.right_center() - vec2(51.0, 0.0)).as_slice(), [HudAction::ToggleToastMore]));
        assert!(matches!(click(&mode, bar.right_center() - vec2(21.0, 0.0)).as_slice(), [HudAction::Cancel]));
        toast.show_more = true;
        let expanded = HUDMode::Committed(toast.clone());
        let (expanded_bar, _) = frame(&expanded, vec![]);
        let extra = expanded_bar.width() - bar.width();
        assert!(extra > 25.0);
        toast.can_undo = false;
        toast.show_more = false;
        toast.raw_text = toast.text.clone();
        let (plain, _) = frame(&HUDMode::Committed(toast), vec![]);
        let first_action = plain.right_center() - vec2(66.0, 0.0);
        frame(&expanded, vec![]);
        assert!(matches!(click(&expanded, first_action + vec2(extra / 2.0, 0.0)).as_slice(), [HudAction::RevertCommitToRaw]));
        let rec = HUDMode::Recording { app_name: "Editor".into(), scene: SceneMode::General, location: EngineLocation::Local };
        let (record, _) = frame(&rec, vec![]);
        assert!(record.width() < 400.0 && record.height() < 50.0, "{record:?}");
        assert!(matches!(click(&rec, record.right_center() - vec2(22.0, 0.0)).as_slice(), [HudAction::StopRecording]));
    }

    #[test]
    fn desktop_candidate_editor_moves_cursor_to_end_on_second_session_when_unfocused_initially() {
        use chrono::Utc;
        use qingyu_core::{AppPalette, CandidateStyle, EngineLocation, FocusTarget, SceneMode};
        use uuid::Uuid;

        fn make_session(text: &str) -> CandidateSession {
            CandidateSession {
                spelling_context: Default::default(),
                id: Uuid::new_v4(),
                raw_text: text.to_string(),
                edited_text: text.to_string(),
                primary_style: CandidateStyle::Polished,
                has_manual_edits: false,
                audio_duration_ms: 1000,
                asr_latency_ms: 100,
                polish_latency_ms: 2,
                scene: SceneMode::General,
                active_app_name: "Test".to_string(),
                active_bundle_id: "test.exe".to_string(),
                target: Some(FocusTarget {
                    pid: 1,
                    bundle_id: "test.exe".to_string(),
                    app_name: "Test".to_string(),
                }),
                is_private_app: false,
                candidates: vec![],
                edits: vec![],
                diff_segments: vec![],
                applied_replacements: vec![],
                corrections: vec![],
                associations: vec![],
                asr_engine_label: "Local".to_string(),
                engine_location: EngineLocation::Local,
                selected_index: 0,
                rewrite_engine_label: String::new(),
                is_polishing: false,
                llm_latency_ms: None,
                polish_rejected: false,
                cached_llm_polish: None,
                llm_status_note: None,
                action: None,
                created_at: Utc::now(),
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(egui::FontFamily::Name(crate::theme::FONT_BOLD.into()), prop);
        ctx.set_fonts(fonts);
        let theme = Theme::new(AppPalette::MonoWarmGray, qingyu_core::PearlColour::Dawn, false);
        theme.apply_to_egui_context(&ctx);
        let editor_id = Id::new(("desktop_hud", "editor"));

        let s1 = make_session("你好世界测试文本"); // 8 chars
        let mut raw = egui::RawInput {
            focused: false,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_candidate_hud(ui, &theme, None, &s1, None, None, true, true, "desktop_hud", &mut actions);
            });
        });
        raw.focused = true;
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_candidate_hud(ui, &theme, None, &s1, None, None, true, true, "desktop_hud", &mut actions);
            });
        });
        let c1 = egui::TextEdit::load_state(&ctx, editor_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index);
        assert_eq!(c1, Some(8));

        // Second session: 30 chars, initially unfocused (like HUD before WM_ACTIVATE).
        let s2 = make_session("一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十");
        assert_eq!(s2.edited_text.chars().count(), 30);
        raw.focused = false;
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_candidate_hud(ui, &theme, None, &s2, None, None, true, true, "desktop_hud", &mut actions);
            });
        });
        raw.focused = true;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_candidate_hud(ui, &theme, None, &s2, None, None, true, true, "desktop_hud", &mut actions);
            });
        });
        let c2 = egui::TextEdit::load_state(&ctx, editor_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index);
        assert_eq!(c2, Some(30), "second session cursor must land at end, got {c2:?}");
    }

    #[test]
    fn clamp_physical_rect_never_exceeds_scaled_right_or_bottom_edge() {
        let wa = ScreenRect::new(0.0, 0.0, 2560.0 / 1.5, 1392.0 / 1.5);
        for w in [120.0_f64, 155.3, 161.0, 213.7, 522.0] {
            for h in [48.0_f64, 54.0, 67.3, 200.0] {
                let x = wa.right() - w;
                let y = wa.bottom() - h;
                let (px, py, pw, ph) = clamp_physical_rect(x, y, w, h, wa, 1.5);
                assert!(px >= 0 && px + pw <= 2560, "w={w}: px={px}, pw={pw}");
                assert!(py >= 0 && py + ph <= 1392, "h={h}: py={py}, ph={ph}");
            }
        }
        // Negative secondary monitor left of primary at 125% DPI.
        let left_wa = ScreenRect::new(-1920.0 / 1.25, 0.0, 1920.0 / 1.25, 1032.0 / 1.25);
        let (px, py, pw, ph) = clamp_physical_rect(-2000.0, -50.0, 300.0, 120.0, left_wa, 1.25);
        assert_eq!((px, py), (-1920, 0));
        assert!(px + pw <= 0 && py + ph <= 1032);
    }

    #[test]
    fn clamp_viewport_rect_roundtrips_through_winit_rounding_without_overflow() {
        for &scale in &[1.0_f64, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0] {
            let wa_w_px = 2560;
            let wa_h_px = 1528;
            let wa = ScreenRect::new(0.0, 0.0, wa_w_px as f64 / scale, wa_h_px as f64 / scale);
            for w in [159.0_f64, 160.5, 161.0, 161.3, 308.0, 522.0] {
                for h in [48.0_f64, 54.0, 67.3, 200.0] {
                    // Simulate dragging past bottom-right corner (`HUDPosition { 1.0, 1.0 }`).
                    let rect = HUDPosition::frame_for(
                        w,
                        h,
                        wa,
                        Some(&HUDPosition {
                            display_id: None,
                            x_frac: 1.0,
                            y_frac: 1.0,
                        }),
                    );
                    let (pos, size, (px, py, pw, ph)) =
                        clamp_viewport_rect(rect.x, rect.y, rect.width, rect.height, wa, scale);
                    let s = scale as f32;
                    let winit_x = (pos.x * s).round() as i32;
                    let winit_y = (pos.y * s).round() as i32;
                    let winit_w = (size.x * s).round() as i32;
                    let winit_h = (size.y * s).round() as i32;
                    assert_eq!((winit_x, winit_y, winit_w, winit_h), (px, py, pw, ph));
                    assert!(
                        winit_x >= 0 && winit_x + winit_w <= wa_w_px,
                        "scale={scale} w={w}: x={winit_x}, w={winit_w}, right={}",
                        winit_x + winit_w
                    );
                    assert!(
                        winit_y >= 0 && winit_y + winit_h <= wa_h_px,
                        "scale={scale} h={h}: y={winit_y}, h={winit_h}, bottom={}",
                        winit_y + winit_h
                    );
                }
            }
        }
    }

    fn run(frames: &[(bool, bool, f32)]) -> Vec<DragSignal> {
        let mut phase = DragPhase::default();
        let mut out = Vec::new();
        for &(pressed, down, travel) in frames {
            let (next, signal) = phase.advance(pressed, down, travel);
            phase = next;
            out.extend(signal);
        }
        out
    }

    #[test]
    fn short_press_stays_a_click() {
        assert!(run(&[(true, true, 0.0), (false, true, 1.0), (false, true, 2.9), (false, false, 2.9)]).is_empty());
    }

    #[test]
    fn drag_starts_on_the_first_frame_past_the_threshold() {
        use DragSignal::*;
        assert_eq!(
            run(&[(true, true, 0.0), (false, true, 12.0), (false, true, 24.0), (false, false, 24.0)]),
            vec![Start, Move, End]
        );
        // Press and first big move delivered in the same frame.
        assert_eq!(run(&[(true, true, 12.0), (false, false, 12.0)]), vec![Start, End]);
    }

    #[test]
    fn movement_without_a_press_on_the_handle_is_ignored() {
        assert!(run(&[(false, true, 50.0), (false, true, 80.0), (false, false, 80.0)]).is_empty());
    }
}

#[cfg(test)]
mod focus_key_tests {
    use super::*;

    #[test]
    fn focus_keys_copy_by_default_wrap_and_ignore_modified_or_repeated_enter() {
        use FocusMismatchResolution::*;
        let mut i = egui::InputState::default();
        i.focused = true;
        let mut selected = 0;
        let key = |key, repeat, modifiers| egui::Event::Key {
            key, physical_key: None, pressed: true, repeat, modifiers,
        };
        let plain = |k| key(k, false, egui::Modifiers::NONE);
        i.events = vec![plain(Key::Enter)];
        assert_eq!(focus_shortcut(&mut i, &mut selected), Some(CopyOnly));
        assert!(i.events.is_empty());
        i.events = vec![plain(Key::ArrowUp), plain(Key::Enter), plain(Key::Enter)];
        assert_eq!(focus_shortcut(&mut i, &mut selected), Some(ReturnToExpected));
        i.events = vec![plain(Key::ArrowDown), plain(Key::ArrowDown), plain(Key::Enter)];
        assert_eq!(focus_shortcut(&mut i, &mut selected), Some(InsertIntoActual));
        i.events = vec![key(Key::Enter, true, egui::Modifiers::NONE),
                        key(Key::Enter, false, egui::Modifiers::ALT), plain(Key::Escape)];
        assert_eq!(focus_shortcut(&mut i, &mut selected), None);
        assert_eq!(i.events.len(), 2);
        i.focused = false;
        i.events = vec![plain(Key::Enter)];
        assert_eq!(focus_shortcut(&mut i, &mut selected), None);
        assert_eq!(i.events.len(), 1);
    }
}
