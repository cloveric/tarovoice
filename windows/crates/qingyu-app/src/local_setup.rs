use std::time::Instant;

use egui::{pos2, vec2, Align, Align2, Color32, CursorIcon, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use qingyu_core::{
    paraformer_setup_prompt, setup_prompt, ui_text, ui_text_fmt, ASREngineMode, EngineLocation, LocalQwenASRClient,
    LocalServiceState, LOCAL_ASR_GUIDE_URL, sense_voice_setup_prompt, xasr_setup_prompt, XASR_MODEL_URL,
    MODEL_DOWNLOAD_URL, PARAFORMER_MODEL_URL, SENSE_VOICE_MODEL_URL,
};

use crate::icons::{draw_icon, paint_icon, Icon};
use crate::state::{local_is_default_address, AppState};
use crate::theme::{lerp_color, Theme, TypeScale};
use crate::widgets::{
    compact_switch, disclosure_header, elided_galley, hairline_divider, pill_tag, segmented_control,
    setting_row, styled_button, ButtonLook, ButtonStyle,
};

fn model_picker(ui: &mut Ui, theme: &Theme, selected: &mut &'static str, shared: bool) -> bool {
    let choices = [
        (LocalQwenASRClient::SENSE_VOICE_ADDRESS, "SenseVoice".to_owned(), ui_text("轻量快速")),
        (LocalQwenASRClient::PARAFORMER_ADDRESS, "Paraformer".to_owned(), ui_text("省内存")),
        (LocalQwenASRClient::XASR_ADDRESS, "X-ASR".to_owned(), ui_text("中英流式")),
        if shared {
            (LocalQwenASRClient::SHARED_ADDRESS, ui_text("共享服务"), "8412".to_owned())
        } else {
            (LocalQwenASRClient::SHARED_ADDRESS, "Qwen3-ASR".to_owned(), ui_text("多语言"))
        },
    ];
    let mut picked = None;
    let width = (ui.available_width() - 10.0 * (choices.len() - 1) as f32) / choices.len() as f32;
    let height = 94.0;
    let advice = ui_text("建议开润色");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (url, name, note) in choices {
            let active = url == *selected;
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
            let response = response.on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() && !active { picked = Some(url); }
            let p = ui.painter();
            let bg = if active { theme.accent_soft } else if response.hovered() {
                lerp_color(theme.surface_subtle, theme.accent, 0.06)
            } else { theme.surface_subtle };
            p.rect_filled(rect, 12, bg);
            let fg = if active { theme.accent } else { theme.ink };
            let name = elided_galley(p, &name, theme.font_bold(TypeScale::Body), fg, width - 10.0);
            let note = elided_galley(p, &note, theme.font(TypeScale::Caption), theme.ink_tertiary, width - 10.0);
            if active {
                p.rect_stroke(rect, 12, Stroke::new(1.0_f32, theme.accent_border), StrokeKind::Inside);
                let mark = Rect::from_center_size(rect.right_top() + vec2(-13.0, 12.0), vec2(15.0, 15.0));
                paint_icon(p, mark, Icon::CheckCircle, theme.accent);
            }
            // Every local model but Qwen reads better after AI polish, so its card says so.
            let advice = (url != LocalQwenASRClient::SHARED_ADDRESS)
                .then(|| elided_galley(p, &advice, theme.font(TypeScale::Caption), theme.accent, width - 10.0));
            let lines = [Some((name, fg)), Some((note, theme.ink_tertiary)), advice.map(|text| (text, theme.accent))];
            let gap = 5.0;
            let block: f32 = lines.iter().flatten().map(|(text, _)| text.size().y + gap).sum::<f32>() - gap;
            let mut y = rect.center().y - block / 2.0;
            for (text, color) in lines.into_iter().flatten() {
                let size = text.size();
                p.galley(pos2(rect.center().x - size.x / 2.0, y), text, color);
                y += size.y + gap;
            }
        }
    });
    if let Some(url) = picked { *selected = url; }
    picked.is_some()
}

fn service_header(ui: &mut Ui, theme: &Theme, expanded: &mut bool, resident: bool) {
    hairline_divider(ui, theme.border);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() { *expanded = !*expanded; }
    let p = ui.painter();
    let fg = theme.ink_secondary;
    let icon = if *expanded { Icon::ChevronDown } else { Icon::ChevronRight };
    paint_icon(p, Rect::from_center_size(rect.left_center() + vec2(8.0, 0.0), vec2(16.0, 16.0)), Icon::Sliders, fg);
    paint_icon(p, Rect::from_center_size(rect.right_center() - vec2(6.0, 0.0), vec2(12.0, 12.0)), icon, fg);
    let label = p.text(rect.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER,
                       ui_text("服务与安装"), theme.font(TypeScale::Action), fg);
    let summary = if resident { ui_text("清语常驻中") } else { ui_text("使用已有服务") };
    let note = elided_galley(p, &summary, theme.font(TypeScale::Caption), theme.ink_tertiary,
                            (rect.right() - label.right() - 32.0).max(1.0));
    p.galley(rect.right_center() - vec2(note.size().x + 22.0, note.size().y / 2.0), note, theme.ink_tertiary);
}

/// `quiet_when_ready` drops the headline once the service works and aligns everything to the left.
pub fn render_local_setup(ui: &mut Ui, theme: &Theme, state: &mut AppState, compact: bool, quiet_when_ready: bool) {
    let standard = local_is_default_address(&state.settings.local_qwen_url);
    let xasr = LocalQwenASRClient::is_xasr_address(&state.settings.local_qwen_url);
    let paraformer = LocalQwenASRClient::is_paraformer_address(&state.settings.local_qwen_url);
    let dedicated_name = LocalQwenASRClient::dedicated_name(&state.settings.local_qwen_url);
    let dedicated = dedicated_name.is_some();
    let running_name = state.local_asr_label(ASREngineMode::LocalQwenHTTP);
    let local_state = state.engine_health.local_state;
    let offline = local_state == Some(LocalServiceState::Offline);
    let ready = state.engine_health.is_healthy && state.engine_health.location == EngineLocation::Local;
    let resident_running = state.local_service_status.running;
    let autostart = state.local_service_status.autostart_enabled;
    let installed = state.local_install.is_complete();
    let offer_agent = standard && !resident_running && !autostart && offline && installed;
    let needs_setup = if dedicated {
        matches!(local_state, Some(LocalServiceState::Offline | LocalServiceState::Conflict | LocalServiceState::Failed))
    } else {
        standard && offline && !resident_running && !autostart && !offer_agent
    };
    let warning = local_state.is_some_and(LocalServiceState::has_conflict)
        || local_state == Some(LocalServiceState::Failed)
        || state.local_service_message.is_some();

    let title = if ready && local_state == Some(LocalServiceState::ResidentWithConflict) {
        ui_text("端口冲突，已切换到清语常驻")
    } else if let Some(name) = running_name.filter(|_| ready) {
        ui_text_fmt("{0} 已就绪", &[name])
    } else if let Some(name) = dedicated_name.filter(|_| offline) {
        ui_text_fmt("设置本机 {0}", &[name])
    } else if let Some(name) = dedicated_name.filter(|_| local_state.is_none()) {
        ui_text_fmt("正在检测 {0}", &[name])
    } else if ready {
        if local_state == Some(LocalServiceState::Resident) {
            ui_text("本机千问常驻中")
        } else {
            ui_text("本机千问已就绪")
        }
    } else if offline && standard {
        if resident_running || autostart {
            ui_text("等待常驻服务连接")
        } else if offer_agent {
            ui_text("本机千问已安装")
        } else if state.local_install.model.is_some() {
            ui_text("已找到千问模型")
        } else {
            ui_text("设置本机千问")
        }
    } else if local_state.is_none() {
        ui_text("正在检测本机千问")
    } else {
        state.engine_health.title.clone()
    };

    let description = if dedicated && local_state.is_none() {
        state.settings.local_qwen_url.clone()
    } else if ready || warning || (!offline && local_state.is_some()) || !standard {
        state.engine_health.detail.clone()
    } else {
        ui_text("Qwen3-ASR-0.6B · 语音在这台 Mac 上识别")
    };

    let hint = if dedicated && offline {
        ui_text("把提示词发给本机 AI 助手，或按指南启动服务。")
    } else if let Some(ref msg) = state.local_service_message {
        msg.clone()
    } else if ready {
        if local_state == Some(LocalServiceState::ResidentWithConflict) {
            ui_text("原有程序仍在运行，无需更改它的设置。")
        } else if local_state == Some(LocalServiceState::Resident) {
            if autostart { ui_text("登录后自动启动，退出清语也能保持运行。") } else { String::new() }
        } else if standard && autostart {
            ui_text("优先使用已有服务，清语常驻待命。")
        } else {
            ui_text("正在复用已有服务，无需重复安装。")
        }
    } else if local_state == Some(LocalServiceState::Conflict) {
        ui_text("可在「识别与润色」更改地址。清语不会停止已有服务。")
    } else if local_state == Some(LocalServiceState::Failed) {
        ui_text("请按安装指南检查，完成后点「重新检测」。")
    } else if !offline {
        String::new()
    } else if !standard {
        ui_text("请检查自定义地址，或在「识别与润色」恢复默认地址。")
    } else if resident_running || autostart {
        ui_text("正在自动检测。若长时间未连接，请检查运行环境和开机启动。")
    } else if offer_agent {
        ui_text("点「启动」立即使用。选择「开启常驻」还会在登录时自动启动。")
    } else if state.local_install.model.is_some() {
        ui_text("还需配置运行环境。把提示词交给 AI 助手，已有模型可复用。")
    } else if state.local_install.python.is_some() {
        ui_text("运行环境已找到。请选择模型文件夹，或按指南下载模型。")
    } else {
        ui_text("可请 AI 助手帮你配置，也可以按指南安装。完成后自动检测。")
    };

    let avail_w = ui.available_width().max(260.0);
    let quiet = quiet_when_ready && ready && !warning;
    let align = if compact { Align::LEFT } else { Align::Center };
    ui.with_layout(Layout::top_down(align), |ui| {
        ui.spacing_mut().item_spacing.y = if compact { 11.0 } else { 14.0 };

        if standard || dedicated {
            let mut url = if xasr {
                LocalQwenASRClient::XASR_ADDRESS
            } else if paraformer {
                LocalQwenASRClient::PARAFORMER_ADDRESS
            } else if dedicated {
                LocalQwenASRClient::SENSE_VOICE_ADDRESS
            } else {
                LocalQwenASRClient::SHARED_ADDRESS
            };
            let shared = standard && running_name.is_some();
            let changed = if compact {
                model_picker(ui, theme, &mut url, shared)
            } else {
                let shared_name = if shared { ui_text("共享服务 · 8412") } else { "Qwen3-ASR".to_owned() };
                let choices = [
                    (LocalQwenASRClient::SENSE_VOICE_ADDRESS, "SenseVoice".to_owned()),
                    (LocalQwenASRClient::PARAFORMER_ADDRESS, "Paraformer".to_owned()),
                    (LocalQwenASRClient::XASR_ADDRESS, "X-ASR".to_owned()),
                    (LocalQwenASRClient::SHARED_ADDRESS, shared_name),
                ];
                segmented_control(ui, theme, &mut url, &choices, avail_w.min(490.0), 36.0)
            };
            if changed && state.settings.set_local_qwen_url(url) == Ok(true) {
                state.persist_settings();
                state.refresh_engine_health();
            }
        }

        if state.can_preview_xasr() {
            let mut enabled = state.settings.xasr_inline_preview;
            let preview = ui_text("在输入框实时预览");
            let note = if compact || state.settings.ai_polish_enabled {
                ui_text("中英混说 · 边说边识别，暂不支持日语。")
            } else {
                ui_text("中英混说 · 边说边识别，暂不支持日语。建议开启 AI 润色。")
            };
            let help = ui_text("听写时直接写入当前输入框。说完后定稿。不支持时仍在结束后上屏。");
            if compact {
                let row = ui.vertical(|ui| {
                    setting_row(ui, theme, &preview, &note, vec2(40.0, 22.0), |ui| {
                        compact_switch(ui, theme, "xasr_preview", &mut enabled);
                    });
                }).response;
                let label = Rect::from_min_max(row.rect.min, row.rect.max - vec2(48.0, 0.0));
                if ui.interact(label, row.id.with("preview-label"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(help).clicked() {
                    enabled = !enabled;
                }
            } else {
                ui.horizontal(|ui| {
                    let label = ui.add(egui::Label::new(RichText::new(preview)
                        .font(theme.font(TypeScale::Action)).color(theme.ink)).sense(Sense::click()));
                    let switch = compact_switch(ui, theme, "xasr_preview", &mut enabled);
                    if label.clicked() { enabled = !enabled; }
                    label.union(switch).on_hover_text(help);
                });
            }
            if enabled != state.settings.xasr_inline_preview {
                state.settings.xasr_inline_preview = enabled;
                state.persist_settings();
            }
            if enabled && ready && !state.engine_health.supports_xasr_preview
                && ui.link(ui_text("请更新本机 X-ASR 服务以启用预览")).clicked() {
                state.open_external_url(&format!("{LOCAL_ASR_GUIDE_URL}#x-asr"));
            }
            if !compact {
                ui.label(RichText::new(note).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
            }
        } else if running_name.is_some() && !state.settings.ai_polish_enabled && !warning
            && (!compact || !offline || paraformer)
        {
            let tip = if state.uses_paraformer() {
                ui_text("出字快、省内存，以中文为主。不加标点，强烈建议开启 AI 润色。")
            } else {
                ui_text("SenseVoice 出字快，建议开启 AI 润色，帮助纠错和断句。")
            };
            if compact {
                let text = ui.painter().layout(tip, theme.font(TypeScale::Action), theme.accent, avail_w - 50.0);
                let (rect, response) = ui.allocate_exact_size(vec2(avail_w, text.size().y.max(32.0)), Sense::click());
                let p = ui.painter();
                paint_icon(p, Rect::from_center_size(rect.left_center() + vec2(8.0, 0.0), vec2(16.0, 16.0)), Icon::Sparkles, theme.accent);
                paint_icon(p, Rect::from_center_size(rect.right_center() - vec2(6.0, 0.0), vec2(12.0, 12.0)), Icon::ChevronRight, theme.accent);
                p.galley(rect.left_center() + vec2(26.0, -text.size().y / 2.0), text, theme.accent);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    state.engines_ui.page = crate::state::EnginesPage::Polish;
                }
            } else {
                ui.label(RichText::new(tip).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
            }
        }

        if quiet {
            service_header(ui, theme, &mut state.engine_show_local_advanced,
                           local_state == Some(LocalServiceState::Resident));
            if !state.engine_show_local_advanced { return; }
        }

        // Status badge when ready or conflict/loading/failed
        if let Some(st) = local_state.filter(|_| !quiet) {
            match st {
                LocalServiceState::Shared => {
                    pill_tag(ui, theme, &state.engine_health.title, theme.ready(), theme.ready_soft(), Color32::TRANSPARENT, Some(Icon::CheckCircle));
                }
                LocalServiceState::Resident => {
                    pill_tag(ui, theme, &ui_text("清语常驻中"), theme.ready(), theme.ready_soft(), Color32::TRANSPARENT, Some(Icon::CheckCircle));
                }
                LocalServiceState::ResidentWithConflict => {
                    pill_tag(ui, theme, &ui_text("常驻可用 · 8412 冲突"), theme.warning, theme.warning_soft, Color32::TRANSPARENT, Some(Icon::AlertTriangle));
                }
                LocalServiceState::Loading | LocalServiceState::Busy => {
                    pill_tag(ui, theme, &state.engine_health.title, theme.accent, theme.accent_soft, Color32::TRANSPARENT, Some(Icon::Clock));
                }
                LocalServiceState::Conflict | LocalServiceState::Failed => {
                    pill_tag(ui, theme, &state.engine_health.title, theme.warning, theme.warning_soft, Color32::TRANSPARENT, Some(Icon::AlertTriangle));
                }
                LocalServiceState::Offline => {}
            }
        }

        if !quiet {
            ui.label(
                RichText::new(title)
                    .font(theme.font_bold(if compact { TypeScale::Editor } else { TypeScale::Title }))
                    .color(theme.ink),
            );
        }
        ui.label(
            RichText::new(description)
                .font(theme.font(TypeScale::Action))
                .color(if warning { theme.warning } else { theme.ink_secondary }),
        );

        if !hint.is_empty() && (!quiet || (standard && autostart)) {
            ui.add(
                egui::Label::new(
                    RichText::new(hint)
                        .font(theme.font(TypeScale::Body))
                        .color(if warning {
                            theme.warning
                        } else if ready && !quiet {
                            theme.ready()
                        } else {
                            theme.ink_secondary
                        }),
                )
                .wrap(),
            );
        }

        let btn_area_w = avail_w.min(440.0);
        if needs_setup {
            let copied = state.local_prompt_copied_at.is_some();
            let show_download = dedicated || state.local_install.model.is_none();
            let each_w = if show_download { (btn_area_w - 12.0) * 0.5 } else { btn_area_w.min(240.0) };
            ui.allocate_ui_with_layout(
                vec2(if show_download { btn_area_w } else { each_w }, 46.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let mut pstyle = ButtonStyle::primary(theme);
                    pstyle.radius = 13;
                    pstyle.min_width = each_w;
                    pstyle.min_height = 46.0;
                    let lbl = ui_text(if copied { "已复制提示词" } else { "复制安装提示词" });
                    let ic = if copied { Icon::Check } else { Icon::Copy };
                    if styled_button(ui, theme, &lbl, Some(ic), None, pstyle, true).clicked() {
                        copy_setup_prompt(state, dedicated);
                    }

                    if show_download {
                        let sstyle = ButtonStyle {
                            look: ButtonLook::Plain,
                            bg: theme.accent_soft,
                            bg_hover: lerp_color(theme.accent_soft, theme.accent, 0.1),
                            bg_active: lerp_color(theme.accent_soft, theme.accent, 0.18),
                            fg: theme.accent,
                            border: Color32::TRANSPARENT,
                            radius: 13,
                            pad_x: 12.0,
                            min_height: 46.0,
                            min_width: each_w,
                            scale: TypeScale::Action,
                            bold: true,
                        };
                        if styled_button(ui, theme, &ui_text("模型下载页"), Some(Icon::ArrowUpRight), None, sstyle, true)
                            .clicked()
                        {
                            state.open_external_url(if xasr { XASR_MODEL_URL } else if paraformer { PARAFORMER_MODEL_URL } else if dedicated { SENSE_VOICE_MODEL_URL } else { MODEL_DOWNLOAD_URL });
                        }
                    }
                },
            );
        } else if offer_agent {
            // Offline users should be able to start once without also enabling logon.
            ui.allocate_ui_with_layout(vec2(btn_area_w, 46.0), Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (label, autostart, mut style) in [
                    ("启动", false, ButtonStyle::primary(theme)),
                    ("开启常驻", true, ButtonStyle::accent_soft(theme)),
                ] {
                    style.radius = 13;
                    style.min_width = (btn_area_w - 12.0) * 0.5;
                    style.min_height = 46.0;
                    let enabled = !state.changing_local_service;
                    if styled_button(ui, theme, &ui_text(label), None, None, style, enabled).clicked() {
                        state.start_local_resident(autostart);
                    }
                }
            });
        } else if installed && standard && (ready || resident_running || autostart) {
            // Resident autostart toggle + start/stop controls
            ui.horizontal(|ui| {
                let mut auto = state.local_service_status.autostart_enabled;
                if ui.add_enabled_ui(!state.changing_local_service, |ui| {
                    compact_switch(ui, theme, "local_res_autostart", &mut auto).changed()
                }).inner {
                    state.set_local_resident_autostart(auto);
                }
                ui.label(
                    RichText::new(ui_text("开机常驻本机千问 (18412)"))
                        .font(theme.font(TypeScale::Action))
                        .color(theme.ink),
                );
                ui.add_space(10.0);
                if resident_running {
                    let st = ButtonStyle::subtle(theme);
                    if styled_button(ui, theme, &ui_text("停止"), Some(Icon::Power), None, st, !state.changing_local_service).clicked() {
                        state.stop_local_resident();
                    }
                } else if !matches!(local_state, Some(LocalServiceState::Resident | LocalServiceState::ResidentWithConflict)) {
                    let st = ButtonStyle::accent_soft(theme);
                    if styled_button(ui, theme, &ui_text("启动"), Some(Icon::Power), None, st, !state.changing_local_service).clicked() {
                        state.start_local_resident(false);
                    }
                }
            });
        }

        // Inline utility links row (centered inside the setup card)
        let mut clicked_guide = false;
        let mut clicked_model = false;
        let mut clicked_stop = false;
        let mut clicked_recheck = false;
        let guide_lbl = ui_text("安装指南");
        let show_prompt_link = ready && running_name.is_some();
        let prompt_lbl = ui_text(if state.local_prompt_copied_at.is_some() { "已复制提示词" } else { "复制安装提示词" });
        let model_lbl = ui_text("选择模型文件夹");
        let stop_lbl = ui_text("关闭清语常驻");
        let recheck_lbl = ui_text(if state.is_checking_health { "检测中…" } else { "重新检测" });
        let font = theme.font(TypeScale::Action);
        let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), theme.accent).size().x;
        let mut links_w = measure(&guide_lbl);
        let mut link_count = 1usize;
        if !compact {
            links_w += measure(&recheck_lbl) + 17.0;
            link_count += 1;
        }
        if show_prompt_link {
            links_w += measure(&prompt_lbl);
            link_count += 1;
        }
        if standard && (needs_setup || offer_agent || installed) {
            links_w += measure(&model_lbl);
            link_count += 1;
        }
        if standard && (resident_running || autostart) {
            links_w += measure(&stop_lbl);
            link_count += 1;
        }
        links_w += (link_count.saturating_sub(1) as f32) * 18.0 + 4.0;
        let row_w = links_w.min(avail_w);

        ui.allocate_ui_with_layout(vec2(row_w, 24.0), Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
            ui.spacing_mut().item_spacing = vec2(18.0, 6.0);
            let link_btn = |ui: &mut Ui, text: &str, icon: Option<Icon>| -> bool {
                ui.horizontal(|ui| {
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(ic) = icon {
                        draw_icon(ui, ic, 13.0, theme.accent);
                    }
                    ui.label(RichText::new(text).font(theme.font(TypeScale::Action)).color(theme.accent));
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            };

            if link_btn(ui, &guide_lbl, None) {
                clicked_guide = true;
            }
            if show_prompt_link && link_btn(ui, &prompt_lbl, None) {
                copy_setup_prompt(state, true);
            }
            if standard && (needs_setup || offer_agent || installed) {
                if link_btn(ui, &model_lbl, None) {
                    clicked_model = true;
                }
            }
            if standard && (resident_running || autostart) {
                if link_btn(ui, &stop_lbl, None) && !state.changing_local_service {
                    clicked_stop = true;
                }
            }
            if !compact && link_btn(ui, &recheck_lbl, Some(Icon::Refresh)) {
                clicked_recheck = true;
            }
        });

        if clicked_guide {
            if state.uses_xasr() {
                state.open_external_url(&format!("{LOCAL_ASR_GUIDE_URL}#x-asr"));
            } else if state.uses_paraformer() {
                state.open_external_url(&format!("{LOCAL_ASR_GUIDE_URL}#paraformer"));
            } else if state.uses_sense_voice() {
                state.open_external_url(&format!("{LOCAL_ASR_GUIDE_URL}#sensevoice"));
            } else {
                state.open_external_url(LOCAL_ASR_GUIDE_URL);
            }
        }
        if clicked_model {
            state.choose_local_model_folder();
        }
        if clicked_stop {
            state.stop_local_resident();
        }
        if clicked_recheck {
            state.recheck_engine();
        }
        if quiet_when_ready && !quiet {
            disclosure_header(ui, theme, &mut state.engine_show_local_advanced, &ui_text("服务地址"));
        }
    });
}

fn copy_setup_prompt(state: &mut AppState, sense_voice: bool) {
    let prompt = if state.uses_xasr() { xasr_setup_prompt() } else if state.uses_paraformer() { paraformer_setup_prompt() } else if sense_voice { sense_voice_setup_prompt() } else { setup_prompt() };
    if state.copy_text(&prompt) {
        state.local_prompt_copied_at = Some(Instant::now());
        state.show_banner(ui_text("已复制安装提示词"), false);
    }
}
