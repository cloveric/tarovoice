use egui::{
    vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use qingyu_core::{ui_text, CommitStyle, EngineLocation, HotkeyPreset, SceneMode};

use crate::hud::{clamp_physical_rect, render_hud_mode, HudAction};
use crate::icons::{draw_icon, icon_for_location, Icon};
use crate::pearl::Voice;
use crate::pearl_views::{stage, voice_of};
use crate::porcelain::{porcelain_combo, porcelain_frame};
use crate::state::{AppState, HUDMode};
use crate::theme::{with_alpha, Theme, TypeScale, RECORDING_BG};
use crate::widgets::{
    combo_chevron, keycap_badge, matched_card, page_subtitle, page_title_bar,
    paint_horizontal_gradient_rect, segmented_control, sound_ribbon, styled_button,
    styled_multiline_edit, suggestion_chip, ButtonStyle, PAGE_MARGIN,
};

pub fn title_bar(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("试写与浮窗"), |ui| {
        let mut cs = state.settings.commit_style;
        let items = [
            (CommitStyle::DirectWithUndo, ui_text("直接上屏")),
            (CommitStyle::CandidateBar, ui_text("浮窗确认")),
        ];
        if segmented_control(ui, theme, &mut cs, &items, 236.0, 36.0) {
            state.settings.commit_style = cs;
            state.persist_settings();
        }
    });
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {

    ScrollArea::vertical()
        .id_salt("sandbox_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
                let content_w = ui.available_width().max(520.0);
                ui.set_width(content_w);
                ui.spacing_mut().item_spacing.y = 16.0;

                if theme.is_pearl() {
                    if stage(ui, theme, state, false, PAGE_MARGIN.leftf()).on_hover_text(ui_text("在试写区录音，使用当前选择的识别引擎")).clicked() {
                        state.toggle_recording(true);
                    }
                    porcelain_frame(ui, theme, 16, Margin::symmetric(18, 10), |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 5.0;
                        super::shortcuts::home_translation_row(ui, theme, state);
                    });
                } else {
                    page_subtitle(ui, theme, &ui_text("在这里练习听写和整理文字，不会写入其他应用。"));

                    // 2. Full-width voice strip with horizontal gradient
                    render_voice_strip(ui, theme, state, content_w);
                }

                // 3. Two-column input & result
                let gap = 16.0;
                let col_w = ((content_w - gap) * 0.5).max(260.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.allocate_ui_with_layout(vec2(col_w, 260.0), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        render_left_input(ui, theme, state);
                    });
                    ui.allocate_ui_with_layout(vec2(col_w, 260.0), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        render_right_result(ui, theme, state);
                    });
                });

                // 4. Active candidate / dictation bar (hidden when idle)
                if !state.hud_mode.is_hidden() && !state.is_quietly_done() {
                    render_candidate_stage(ui, theme, state, content_w);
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
    let row_h: f32 = ui.data(|d| d.get_temp(row_id)).unwrap_or(36.0);
    let height = 18.0 + 62.0 + 25.0 + row_h + 13.0;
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
        } else if let Some(k) = state.settings.active_hotkey() {
            ui_text(if k.hold { "按住说话，松开结束" } else { "按一下开始，再按一下结束" })
        } else if matches!(state.settings.hotkey_preset, HotkeyPreset::RightOptionHold | HotkeyPreset::RightControlDoubleTap) {
            state.settings.hotkey_preset.note()
        } else {
            ui_text("按一下开始，再按一下结束")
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
                        .color(if loc == EngineLocation::Cloud { theme.warning } else { theme.success }),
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
            .on_hover_text(ui_text("在试写区录音，使用当前选择的识别引擎"))
            .clicked()
        {
            toggle_clicked = true;
        }
    }

    let line = inner.bottom() + 13.0;
    ui.painter().hline(inner.x_range(), line, Stroke::new(1.0_f32, with_alpha(theme.accent_border, 0.6)));
    let below = egui::Rect::from_min_size(egui::pos2(inner.left(), line + 12.0), vec2(inner.width(), row_h));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(below).layout(Layout::top_down(Align::LEFT)));
    row.spacing_mut().item_spacing.y = 5.0;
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

/// The pearl takes more room than the strip did. While words wait below to be confirmed, the editors make way,
/// so that the button for it is in sight.
fn editor_height(theme: &Theme, state: &AppState) -> f32 {
    let waiting = theme.is_pearl() && !state.hud_mode.is_hidden() && !state.is_quietly_done() && voice_of(state) == Voice::Quiet;
    if waiting { 76.0 } else { 126.0 }
}

fn render_left_input(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let editor_h = editor_height(theme, state);
    matched_card(ui, theme, 16, ("sandbox_io", 0), true, |ui, missing| {
        let editor_h = editor_h + missing;
        ui.spacing_mut().item_spacing.y = 12.0;

        ui.horizontal(|ui| {
            draw_icon(ui, Icon::Waveform, 16.0, theme.ink);
            ui.label(
                RichText::new(ui_text("听写原文"))
                    .font(theme.font_bold(TypeScale::Body))
                    .color(theme.ink),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                porcelain_combo(ui, theme, |ui| {
                    egui::ComboBox::from_id_salt("sandbox_scene_combo")
                        .width(120.0)
                        .icon(combo_chevron)
                        .selected_text(RichText::new(state.sandbox_scene.title()).font(theme.font(TypeScale::Action)))
                        .show_ui(ui, |ui| {
                            for mode in SceneMode::CONCRETE {
                                ui.selectable_value(
                                    &mut state.sandbox_scene,
                                    mode,
                                    RichText::new(mode.title()).font(theme.font(TypeScale::Action)),
                                );
                            }
                        })
                });
            });
        });

        styled_multiline_edit(
            ui,
            theme,
            "sandbox_raw_edit",
            &mut state.sandbox_raw_input,
            &ui_text("输入或粘贴一段口语听写原文…"),
            editor_h,
            with_alpha(theme.surface_subtle, 0.78),
            TypeScale::Editor,
            false,
        );

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut pstyle = ButtonStyle::primary(theme);
            pstyle.min_height = 36.0;
            pstyle.pad_x = 13.0;
            if styled_button(ui, theme, &ui_text("整理文字"), Some(Icon::Wand), None, pstyle, true).clicked() {
                let raw = state.sandbox_raw_input.clone();
                state.simulate_raw_text(&raw, state.sandbox_scene, false);
            }

            let mut sstyle = ButtonStyle::subtle(theme);
            sstyle.min_height = 36.0;
            if styled_button(ui, theme, &ui_text("音频文件"), Some(Icon::Folder), None, sstyle, true).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(&ui_text("选择本地音频文件"))
                    .add_filter("Audio", &["wav", "mp3", "m4a", "flac", "ogg", "aiff"])
                    .pick_file()
                {
                    state.transcribe_local_audio_file(path);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let sample_id = Id::new("sandbox_samples_menu");
                let sbtn = ui
                    .horizontal(|ui| {
                        ui.style_mut().interaction.selectable_labels = false;
                        ui.spacing_mut().item_spacing.x = 3.0;
                        draw_icon(ui, Icon::ChevronDown, 11.0, theme.ink_secondary);
                        ui.label(
                            RichText::new(ui_text("样例"))
                                .font(theme.font(TypeScale::Action))
                                .color(theme.ink),
                        );
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(ui_text("载入试写样例"));
                if sbtn.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(sample_id));
                }
                let samples = AppState::demo_samples();
                let mut picked = None;
                egui::popup_above_or_below_widget(
                    ui,
                    sample_id,
                    &sbtn,
                    egui::AboveOrBelow::Below,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(220.0);
                        for sample in &samples {
                            let label = format!("{} · {}", sample.title, sample.tag);
                            if ui.button(RichText::new(label).font(theme.font(TypeScale::Action))).clicked() {
                                picked = Some(sample.clone());
                                ui.close_menu();
                            }
                        }
                    },
                );
                if let Some(s) = picked {
                    state.load_demo_sample(&s);
                }
            });
        });
    });
}

fn render_right_result(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let editor_h = editor_height(theme, state);
    matched_card(ui, theme, 16, ("sandbox_io", 1), true, |ui, missing| {
        let editor_h = editor_h + missing;
        ui.spacing_mut().item_spacing.y = 12.0;

        ui.horizontal(|ui| {
            draw_icon(ui, Icon::AlignLeft, 16.0, theme.ink);
            ui.label(
                RichText::new(ui_text("试写结果"))
                    .font(theme.font_bold(TypeScale::Body))
                    .color(theme.ink),
            );
            if !state.sandbox_text.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new(ui_text("清空"))
                                    .font(theme.font(TypeScale::Action))
                                    .color(theme.ink_secondary),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.sandbox_text.clear();
                        state.update_sandbox_live_associations();
                    }
                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new(ui_text("复制"))
                                    .font(theme.font(TypeScale::Action))
                                    .color(theme.accent),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        let txt = state.sandbox_text.clone();
                        let copied = state.copy_text(&txt);
                        state.show_banner(ui_text(if copied { "已复制到剪贴板" } else { "剪贴板写入失败，请重试" }), false);
                    }
                });
            }
        });

        let ph = if state.settings.commit_style == CommitStyle::DirectWithUndo {
            ui_text("听写或整理后的文字会直接出现在这里。也可以自己输入文字试试联想。")
        } else {
            ui_text("在下方浮窗确认后，文字会出现在这里。")
        };
        let resp = styled_multiline_edit(
            ui,
            theme,
            "sandbox_result_edit",
            &mut state.sandbox_text,
            &ph,
            editor_h,
            with_alpha(theme.surface_subtle, 0.5),
            TypeScale::Editor,
            false,
        );
        if resp.changed() {
            state.update_sandbox_live_associations();
        }

        if !state.sandbox_live_associations.is_empty() {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.label(
                RichText::new(ui_text("点击补全"))
                    .font(theme.font(TypeScale::Caption))
                    .color(theme.ink_secondary),
            );
            let items = state.sandbox_live_associations.clone();
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                for item in &items {
                    if suggestion_chip(ui, theme, &item.display_text, &item.source.label(), true).clicked() {
                        chosen = Some(item.clone());
                    }
                }
            });
            if let Some(item) = chosen {
                state.apply_sandbox_live_association(&item);
            }
        } else {
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::Lightbulb, 14.0, theme.ink_tertiary);
                // Must wrap: the English hint at the large size would push the card out of the window.
                let hint = RichText::new(ui_text("试试输入「收到」或「产品评」，查看联想。"))
                    .font(theme.font(TypeScale::Note))
                    .color(theme.ink_tertiary);
                ui.add(egui::Label::new(hint).wrap());
            });
        }
    });
}

fn render_candidate_stage(ui: &mut Ui, theme: &Theme, state: &mut AppState, _width: f32) {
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
