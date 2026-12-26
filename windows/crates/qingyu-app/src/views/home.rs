use egui::{
    vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use qingyu_core::{ui_text, CommitStyle};

use crate::hud::{clamp_physical_rect, render_hud_mode, HudAction};
use crate::icons::{draw_icon, icon_for_location, Icon};
use crate::pearl::Voice;
use crate::pearl_views::{stage, voice_of};
use crate::porcelain::porcelain_frame;
use crate::state::{AppState, HUDMode};
use crate::theme::{with_alpha, Theme, TypeScale, RECORDING_BG};
use crate::widgets::{
    ghost_button, keycap_badge, page_title_bar, paint_horizontal_gradient_rect, part_title, section_card, segmented_control,
    segmented_width, sound_ribbon, styled_button, ButtonStyle, PAGE_MARGIN,
};

pub fn title_bar(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("首页"), |ui| {
        let mut style = state.settings.commit_style;
        let styles = [
            (CommitStyle::DirectWithUndo, ui_text("直接上屏")),
            (CommitStyle::CandidateBar, ui_text("浮窗确认")),
        ];
        let width = segmented_width(ui, theme, &styles, 76.0);
        if segmented_control(ui, theme, &mut style, &styles, width, 34.0) {
            state.settings.commit_style = style;
            state.persist_settings();
        }
        if ghost_button(ui, theme, &ui_text("音频文件转文字…"), Some(Icon::Waveform))
            .on_hover_text(ui_text("选一段录音，转出来的文字会出现在这一页"))
            .clicked()
        {
            pick_audio_file(state);
        }
    });
}

/// The first page: the pearl, the key that translates, and under them what was said here.
pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let page_h = ui.available_height();
    ScrollArea::vertical()
        .id_salt("home_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
                let content_w = ui.available_width().max(520.0);
                ui.set_width(content_w);
                ui.spacing_mut().item_spacing.y = 16.0;

                if theme.is_pearl() {
                    ui.add_space(air(state, page_h));
                    if stage(ui, theme, state, false, PAGE_MARGIN.leftf()).on_hover_text(ui_text("说完的文字会出现在下面，不会打进别的应用")).clicked() {
                        state.toggle_recording(true);
                    }
                    porcelain_frame(ui, theme, 16, Margin::ZERO, |ui| {
                        ui.set_width(ui.available_width());
                        super::shortcuts::home_translation_row(ui, theme, state);
                    });
                } else {
                    render_voice_strip(ui, theme, state, content_w);
                }

                // Active candidate / dictation bar (hidden when idle)
                if !state.hud_mode.is_hidden() && !state.is_quietly_done() {
                    render_candidate_stage(ui, theme, state);
                }
                if !state.home_text.is_empty() || !state.home_draft.is_empty() {
                    said(ui, theme, state);
                }
            });
        });
}

fn render_voice_strip(ui: &mut Ui, theme: &Theme, state: &mut AppState, width: f32) {
    let recording = state.recorder.is_recording();
    let status = match state.hud_mode {
        HUDMode::Recording { .. } => ui_text("正在听写"),
        HUDMode::Transcribing { is_polishing: true, .. } => ui_text("正在润色"),
        HUDMode::Transcribing { .. } => ui_text("正在识别"),
        _ => state.current_asr_title(),
    };
    let loc = state.current_engine_location();
    let tint = if recording { theme.danger } else { theme.accent };
    // The strip with the translation key below it, as tall as that row was last time.
    let row_id = Id::new("voice_strip_translation");
    let row_h: f32 = ui.data(|d| d.get_temp(row_id)).unwrap_or(48.0);
    let height = 18.0 + 62.0 + 19.0 + row_h + 7.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_horizontal_gradient_rect(
            ui.painter(),
            rect,
            18.0,
            theme.surface,
            with_alpha(theme.accent_soft, 0.92),
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, with_alpha(theme.accent_border, 0.74)),
            StrokeKind::Inside,
        );
    }

    let inner = egui::Rect::from_min_size(rect.min + vec2(22.0, 18.0), vec2(width - 44.0, 62.0));
    let mut toggle_clicked = false;
    // A detached child: `allocate_new_ui` would pull the parent cursor back up to the end of the
    // padded inner rect and swallow most of the gap below the strip.
    let mut strip = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    {
        let ui = &mut strip;
        let gap = 18.0;
        ui.spacing_mut().item_spacing.x = gap;
        let lbl = ui_text(if recording { "结束听写" } else { "开始听写" });
        let btn_text_w = ui.painter().layout_no_wrap(lbl.clone(), theme.font_bold(TypeScale::Section), theme.ink).size().x;
        let right_w = (btn_text_w + 54.0).clamp(148.0, 200.0);
        let key_title = state.settings.hotkey_title();
        let hint = if state.hotkey_registration_failed {
            ui_text("快捷键不可用")
        } else {
            super::shortcuts::hotkey_hint(&state.settings)
        };
        let key_w = ui.painter().layout_no_wrap(key_title.clone(), theme.font_bold(TypeScale::Caption), theme.ink).size().x + 14.0;
        let hint_w = ui.painter().layout_no_wrap(hint.clone(), theme.font(TypeScale::Action), theme.ink).size().x;
        let title_w = ui.painter().layout_no_wrap(status.clone(), theme.font_bold(TypeScale::Editor), theme.ink).size().x
            + ui.painter().layout_no_wrap(loc.label(), theme.font_bold(TypeScale::Caption), theme.ink).size().x
            + 38.0;
        let desired_left = (key_w + hint_w + 14.0).max(title_w).max(260.0);
        let max_left = (inner.width() - right_w - gap * 2.0 - 96.0).max(220.0);
        let left_w = desired_left.min(max_left);
        let ribbon_w = (inner.width() - left_w - right_w - gap * 2.0).max(80.0);

        ui.allocate_ui_with_layout(vec2(left_w, inner.height()), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(left_w);
            ui.set_max_width(left_w);
            ui.spacing_mut().item_spacing.y = 9.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                draw_icon(
                    ui,
                    if recording { Icon::RecordDot } else { icon_for_location(loc) },
                    18.0,
                    tint,
                );
                ui.label(
                    RichText::new(&status)
                        .font(theme.font_bold(TypeScale::Editor))
                        .color(theme.ink),
                );
                ui.label(
                    RichText::new(loc.label())
                        .font(theme.font_bold(TypeScale::Caption))
                        .color(theme.place(loc)),
                );
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                keycap_badge(ui, theme, &key_title, false);
                let hint_max = (left_w - key_w - 10.0).max(80.0);
                if hint_w <= hint_max {
                    ui.label(RichText::new(&hint).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
                } else {
                    ui.allocate_ui_with_layout(vec2(hint_max, 0.0), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_width(hint_max);
                        ui.set_max_width(hint_max);
                        ui.add(egui::Label::new(RichText::new(&hint).font(theme.font(TypeScale::Action)).color(theme.ink_secondary)).wrap());
                    });
                }
            });
        });

        let bars = if recording { state.recorder.meter_bars().to_vec() } else { Vec::new() };
        sound_ribbon(ui, theme, ribbon_w, 56.0, &bars);

        let mut bstyle = ButtonStyle::primary(theme);
        if recording {
            bstyle.bg = RECORDING_BG;
            bstyle.bg_hover = Color32::from_rgb(156, 30, 28);
            bstyle.fg = Color32::WHITE;
        }
        bstyle.scale = TypeScale::Section;
        bstyle.radius = 14;
        bstyle.min_width = right_w;
        bstyle.min_height = 48.0;
        let ic = if recording { Icon::Stop } else { Icon::Mic };
        if styled_button(ui, theme, &lbl, Some(ic), None, bstyle, true)
            .on_hover_text(ui_text("说完的文字会出现在下面，不会打进别的应用"))
            .clicked()
        {
            toggle_clicked = true;
        }
    }

    let line = inner.bottom() + 13.0;
    ui.painter().hline(inner.x_range(), line, Stroke::new(1.0_f32, with_alpha(theme.accent_border, 0.6)));
    // The row brings its own margins.
    let below = egui::Rect::from_min_size(egui::pos2(inner.left() - 16.0, line + 6.0), vec2(inner.width() + 32.0, row_h));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(below).layout(Layout::top_down(Align::LEFT)));
    super::shortcuts::home_translation_row(&mut row, theme, state);
    let used = row.min_rect().height();
    if (used - row_h).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(row_id, used));
        ui.ctx().request_discard("translation row height changed");
    }

    if toggle_clicked {
        state.toggle_recording(true);
    }
}

/// The pearl does not hang at the top of an empty page, and keeps its place when words appear below it.
/// Only in a low window it makes way for words to confirm, or the button for that would be out of sight.
fn air(state: &AppState, height: f32) -> f32 {
    let air = (height - 330.0) * 0.22;
    let room = if matches!(state.hud_mode, HUDMode::Candidates { .. }) { height - 330.0 - 240.0 } else { f32::MAX };
    air.min(room).max(0.0)
}

/// Only there once something was said.
fn said(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    part_title(ui, theme, None, &ui_text("刚才说的"), "", |ui| {
        if state.home_text.is_empty() {
            return;
        }
        ui.spacing_mut().item_spacing.x = 14.0;
        let link = |ui: &mut Ui, text: &str, ink: Color32| {
            let words = RichText::new(ui_text(text)).font(theme.font_bold(TypeScale::Action)).color(ink);
            ui.add(egui::Label::new(words).selectable(false).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked()
        };
        if link(ui, "复制", theme.accent) {
            let text = state.home_text.clone();
            let copied = state.copy_text(&text);
            state.show_banner(ui_text(if copied { "已复制到剪贴板" } else { "剪贴板写入失败，请重试" }), false);
        }
        if link(ui, "清空", theme.ink_secondary) {
            state.home_text.clear();
        }
    });
    section_card(ui, theme, 16, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        for (text, ink) in [(&state.home_text, theme.ink), (&state.home_draft, theme.ink_tertiary)] {
            if !text.is_empty() {
                ui.add(egui::Label::new(RichText::new(text).font(theme.font(TypeScale::Editor)).color(ink)).wrap());
            }
        }
    });
}

fn pick_audio_file(state: &mut AppState) {
    if let Some(path) = rfd::FileDialog::new()
        .set_title(ui_text("选择本地音频文件"))
        .add_filter("Audio", &["wav", "mp3", "m4a", "flac", "ogg", "aiff"])
        .pick_file()
    {
        state.transcribe_local_audio_file(path);
    }
}

fn render_candidate_stage(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let mut actions = Vec::new();
    let hud_w = theme.hud_width();
    // While somebody speaks, the ball above says all there is to say.
    let quiet = !theme.is_pearl() || voice_of(state) == Voice::Quiet;
    let avail = ui.available_width();
    let pad_left = ((avail - hud_w) * 0.5).max(0.0);
    if quiet {
        ui.horizontal(|ui| {
            if pad_left > 0.0 {
                ui.add_space(pad_left);
            }
            let bars = state.recorder.meter_bars();
            let elapsed = state.recorder.elapsed_secs();
            let warning = state.candidate_warning.as_ref().map(|(s, _)| s.as_str());
            actions = render_hud_mode(
                ui,
                theme,
                state.logo_texture.as_ref(),
                &state.hud_mode,
                state.recording_action,
                &bars,
                elapsed,
                warning,
                false,
                true,
            );
        });
    }

    if state.can_cancel_dictation()
        && state.settings.active_cancel_hotkey() == qingyu_core::CustomHotkey::ESCAPE
        && !state.show_onboarding
        && !state.frame_had_popup
        && !ui.memory(|m| m.any_popup_open())
        && ui.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        && !actions.iter().any(|a| matches!(a, HudAction::Cancel))
    {
        actions.push(HudAction::CancelByKey);
    }
    apply_hud_actions(state, actions, None);
}

pub fn apply_hud_actions(state: &mut AppState, actions: Vec<HudAction>, ctx: Option<&egui::Context>) {
    for action in actions {
        match action {
            HudAction::StopRecording => state.stop_recording_and_transcribe(),
            HudAction::Cancel => state.cancel_transcription(),
            HudAction::CancelByKey => state.cancel_dictation_by_key(),
            HudAction::ToggleDrawer(d) => state.toggle_drawer(d),
            HudAction::EditText(t) => state.update_edited_text(t),
            HudAction::SwitchScene(s) => state.switch_candidate_scene(s),
            HudAction::ToggleEdit(id) => state.toggle_edit(&id),
            HudAction::LearnPair(a, b) => state.learn_pair(&a, &b),
            HudAction::RestoreRaw => state.restore_raw_text(),
            HudAction::UseAlternative(c) => state.use_alternative_candidate(&c),
            HudAction::ApplyAssociation(a) => state.append_association_to_candidate(&a),
            HudAction::CopyCurrent => {
                if let HUDMode::Candidates { ref session, .. } = state.hud_mode {
                    let t = session.edited_text.clone();
                    let copied = state.copy_text(&t);
                    state.show_banner(ui_text(if copied { "已复制到剪贴板" } else { "剪贴板写入失败，请重试" }), false);
                }
            }
            HudAction::Commit => state.commit_current_result(),
            HudAction::ManualPolish => state.trigger_manual_polish(),
            HudAction::ResolveFocusMismatch(r) => state.resolve_focus_mismatch(r),
            HudAction::UndoCommit => state.undo_last_commit(),
            HudAction::ActOnNotice => state.act_on_notice(),
            HudAction::ToggleToastMore => {
                if let HUDMode::Committed(toast) = &mut state.hud_mode {
                    toast.show_more = !toast.show_more;
                    toast.committed_at = std::time::Instant::now();
                }
            }
            HudAction::RevertCommitToRaw => state.revert_last_commit_to_raw(),
            HudAction::ApplyLatePolish => state.apply_late_polished_commit(),
            HudAction::RetryAudio => state.retry_preserved_audio(),
            HudAction::RetryRecording => state.retry_recording(),
            HudAction::OpenMicSettings => state.open_mic_settings(),
            HudAction::RecheckEngine => state.recheck_engine(),
            HudAction::CopyText(t) => {
                let copied = state.copy_text(&t);
                if let HUDMode::Committed(toast) = &mut state.hud_mode {
                    toast.outcome_note = ui_text(if copied { "已复制到剪贴板" } else { "剪贴板写入失败，请重试" });
                    toast.committed_at = std::time::Instant::now();
                }
            }
            HudAction::DragStarted(press_offset) => {
                state.is_dragging_hud = true;
                state.hud_drag_offset_phys = press_offset.or_else(|| {
                    let hwnd = qingyu_platform::find_own_window_by_title("QingYuHUD")?;
                    let (cx, cy) = qingyu_platform::cursor_screen_pos_physical()?;
                    let (wx, wy, _, _) = qingyu_platform::window_rect_physical(hwnd)?;
                    Some((cx - wx, cy - wy))
                });
            }
            HudAction::DragMoved(pos) => {
                if let (Some((ox, oy)), Some(hwnd), Some((cx, cy))) = (
                    state.hud_drag_offset_phys,
                    qingyu_platform::find_own_window_by_title("QingYuHUD"),
                    qingyu_platform::cursor_screen_pos_physical(),
                ) {
                    // Use SWP_NOSIZE during drag so crossing DPI boundaries doesn't clip to old size.
                    qingyu_platform::move_window_no_activate(hwnd, cx - ox, cy - oy, true);
                } else if let Some(c) = ctx {
                    c.send_viewport_cmd_to(
                        egui::ViewportId::from_hash_of("qingyu_hud"),
                        egui::ViewportCommand::OuterPosition(pos),
                    );
                }
            }
            HudAction::DragEnded(pos) => {
                state.is_dragging_hud = false;
                let hwnd = qingyu_platform::find_own_window_by_title("QingYuHUD");
                if let (Some(h), Some((ox, oy)), Some((cx, cy))) = (
                    hwnd,
                    state.hud_drag_offset_phys,
                    qingyu_platform::cursor_screen_pos_physical(),
                ) {
                    qingyu_platform::move_window_no_activate(h, cx - ox, cy - oy, true);
                }
                state.hud_drag_offset_phys = None;
                // Read monitor & DPI of the window's final position so cross-DPI drops scale once.
                let mon = hwnd
                    .map(qingyu_platform::window_monitor_work_area)
                    .unwrap_or_else(qingyu_platform::current_monitor_work_area);
                let scale = mon.scale_factor.max(1.0) as f64;
                let (lx, ly) = if let Some(h) = hwnd {
                    if let Some((wx, wy, _, _)) = qingyu_platform::window_rect_physical(h) {
                        (wx as f64 / scale, wy as f64 / scale)
                    } else {
                        (pos.x as f64, pos.y as f64)
                    }
                } else {
                    (pos.x as f64, pos.y as f64)
                };
                let raw_frame = qingyu_core::ScreenRect::new(
                    lx,
                    ly,
                    state.hud_last_size.x as f64,
                    state.hud_last_size.y as f64,
                );
                let hud_pos = qingyu_core::HUDPosition::from_frame(raw_frame, mon.work_area, Some(mon.id));
                let clamped = qingyu_core::HUDPosition::frame_for(
                    raw_frame.width,
                    raw_frame.height,
                    mon.work_area,
                    Some(&hud_pos),
                );
                state.hud_position = Some(hud_pos);
                if let Some(h) = hwnd {
                    let (px, py, pw, ph) = clamp_physical_rect(
                        clamped.x,
                        clamped.y,
                        clamped.width,
                        clamped.height,
                        mon.work_area,
                        scale,
                    );
                    qingyu_platform::set_window_position_no_activate(h, px, py, pw, ph, true);
                }
            }
        }
    }
}
