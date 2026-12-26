use egui::{vec2, Align, Color32, CursorIcon, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, Ui};
use qingyu_core::{ui_text, CommitStyle};

use crate::hud::{clamp_physical_rect, render_hud_mode, HudAction};
use crate::icons::Icon;
use crate::pearl::Voice;
use crate::pearl_views::{stage, voice_of};
use crate::porcelain::porcelain_frame;
use crate::state::{AppState, HUDMode};
use crate::theme::{Theme, TypeScale};
use crate::widgets::{ghost_button, page_title_bar, part_title, section_card, segmented_control, segmented_width, PAGE_MARGIN};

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

/// The first page: the pearl beside the keys, and under them what was said here.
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

                ui.add_space(air(state, page_h));
                pearl_and_keys(ui, theme, state, content_w);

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

fn pearl_and_keys(ui: &mut Ui, theme: &Theme, state: &mut AppState, width: f32) {
    const STAGE_H: f32 = 260.0;
    let top = ui.cursor().min;
    let stage_w = (width * 0.37).min(330.0);
    // The pearl stands beside the middle of the card, as tall as that was last time.
    let id = Id::new("home_keys_height");
    let last: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(310.0);
    let place = egui::Rect::from_min_size(top + vec2(0.0, (last - STAGE_H) * 0.5), vec2(stage_w, STAGE_H));
    let mut left = ui.new_child(egui::UiBuilder::new().id_salt("home_pearl").max_rect(place).layout(Layout::top_down(Align::LEFT)));
    // Its waves run on into the margin and below the card, which is painted later.
    if stage(&mut left, theme, state, false, PAGE_MARGIN.leftf()).on_hover_text(ui_text("说完的文字会出现在下面，不会打进别的应用")).clicked() {
        state.toggle_recording(true);
    }
    let place = egui::Rect::from_min_size(top + vec2(stage_w + 18.0, 0.0), vec2(width - stage_w - 18.0, last));
    let mut right = ui.new_child(egui::UiBuilder::new().id_salt("home_keys").max_rect(place).layout(Layout::top_down(Align::LEFT)));
    let card = porcelain_frame(&mut right, theme, 18, Margin::ZERO, |ui| {
        ui.set_width(ui.available_width());
        super::shortcuts::home_keys(ui, theme, state);
    });
    let height = card.response.rect.height();
    if (height - last).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, height));
        ui.ctx().request_discard("the card with the keys changed its height");
    }
    ui.allocate_rect(egui::Rect::from_min_size(top, vec2(width, height.max(STAGE_H))), Sense::hover());
}

/// The pearl does not hang at the top of an empty page, and keeps its place when words appear below it.
/// Only in a low window it makes way for words to confirm, or the button for that would be out of sight.
fn air(state: &AppState, height: f32) -> f32 {
    let air = (height - 330.0) * 0.36;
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
    let quiet = voice_of(state) == Voice::Quiet;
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
