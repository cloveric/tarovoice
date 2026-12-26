use egui::{
    vec2, Align, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use qingyu_core::{
    ui_text, ui_text_fmt, ASREngineMode, AliyunQwenASRClient, CredentialStorageMode,
    EngineLocation, LocalQwenASRClient, RewriteIntensity, RewritePreset, RewritePresetCatalog,
    RewriteToneStyle, RewriteTriggerMode, SecretSlot, VolcengineAuthMode,
};
use qingyu_platform::open_url;

use crate::icons::{draw_icon, icon_for_location, icon_for_provider, paint_icon, Icon};
use crate::local_setup::render_local_setup;
use crate::porcelain::primary;
use crate::state::{AppState, EnginesPage};
use crate::theme::{with_alpha, Theme, TypeScale};
use crate::widgets::{
    centered_row, checkbox_row, committed_text_edit, disclosure_header, elided_galley, extract_host, hairline_divider,
    is_loopback_host, page_title_bar, picker, picker_width, pill_tag, primary_button_enabled,
    sample_box, secondary_button, section_card, segmented_control, segmented_width, setting_row,
    setting_segments, setting_switch, split_row, status_label, status_label_width, styled_button,
    styled_text_edit, text_width, wrapped_height, ButtonLook, ButtonStyle, PAGE_MARGIN,
};

/// Where the names in the list start, past the icon of the group title.
const RAIL_INDENT: f32 = 33.0;

pub fn title_bar(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("识别与润色"), |ui| {
        let style = ButtonStyle::ghost(theme);
        if styled_button(ui, theme, &ui_text("快速上手向导"), Some(Icon::HelpCircle), None, style, true).clicked() {
            state.onboarding_step = 0;
            state.show_onboarding = true;
        }
    });
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let page = state.engines_ui.page;
    ScrollArea::vertical()
        .id_salt(("engines_scroll", page == EnginesPage::Polish))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(Margin { top: 8, ..PAGE_MARGIN }).show(ui, |ui| {
                let w = ui.available_width().max(560.0);
                ui.set_width(w);
                ui.set_max_width(w);
                ui.spacing_mut().item_spacing.y = 14.0;

                let tabs = [
                    (EnginesPage::Speech, ui_text("语音识别")),
                    (EnginesPage::Polish, ui_text("AI 润色")),
                ];
                let tabs_w = segmented_width(ui, theme, &tabs, 132.0);
                segmented_control(ui, theme, &mut state.engines_ui.page, &tabs, tabs_w, theme.control_height());

                match page {
                    EnginesPage::Speech => render_speech_page(ui, theme, state, w),
                    EnginesPage::Polish => render_polish_page(ui, theme, state, w),
                }
            });
        });
}

// MARK: - Speech recognition

fn render_speech_page(ui: &mut Ui, theme: &Theme, state: &mut AppState, w: f32) {
    let active = state.settings.asr_mode;
    section_card(ui, theme, 16, |ui| {
        let status = state.engine_health.title.clone();
        let check = ui_text(if state.is_checking_health { "检测中…" } else { "重新检测" });
        let check_w = text_width(ui, &check, theme.font(TypeScale::Action)) + 2.0 * ButtonStyle::secondary(theme).pad_x;
        let right = vec2(status_label_width(ui, theme, &status) + 12.0 + check_w, 40.0);
        let mut recheck = false;
        split_row(
            ui,
            right,
            |_, _| 42.0,
            |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (tile, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                let p = ui.painter();
                p.add(primary(p, theme, tile, CornerRadius::same(10)));
                paint_icon(
                    p,
                    Rect::from_center_size(tile.center(), vec2(19.0, 19.0)),
                    icon_for_provider(active),
                    theme.primary_ink(),
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(ui_text("正在使用"))
                            .font(theme.font(TypeScale::Caption))
                            .color(theme.ink_tertiary),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(state.local_asr_label(active).map_or_else(|| active.title(), str::to_owned)).font(theme.font_bold(TypeScale::Section)).color(theme.ink),
                        )
                        .truncate(),
                    );
                });
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let style = ButtonStyle::secondary(theme);
                recheck = styled_button(ui, theme, &check, None, None, style, !state.is_checking_health).clicked();
                status_label(ui, theme, &status, state.engine_health.is_healthy);
            },
        );
        if recheck {
            state.recheck_engine();
        }
    });

    split_pane(ui, theme, state, w, render_asr_rail, |ui, state, width| {
        let viewed = state.viewed_asr();
        if viewed == ASREngineMode::LocalQwenHTTP {
            render_local_config_panel(ui, theme, state, width);
        } else {
            render_cloud_config_panel(ui, theme, state, viewed, width);
        }
    });
}

fn render_asr_rail(ui: &mut Ui, theme: &Theme, state: &mut AppState, row_w: f32) {
    let viewed = state.viewed_asr();
    let active = state.settings.asr_mode;
    let mut picked = None;
    let mut row = |ui: &mut Ui, mode: ASREngineMode| {
        let ready = mode.is_cloud() && state.is_provider_quick_ready(mode);
        let label = if mode == ASREngineMode::LocalQwenHTTP { ui_text("本机识别") } else { mode.short_title() };
        if rail_row(ui, theme, &label, viewed == mode, active == mode, ready, row_w) {
            picked = Some(mode);
        }
    };
    rail_header(ui, theme, EngineLocation::Local, row_w);
    row(ui, ASREngineMode::LocalQwenHTTP);
    rail_divider(ui, theme, row_w);
    rail_header(ui, theme, EngineLocation::Cloud, row_w);
    for mode in ASREngineMode::CLOUD_PROVIDERS {
        row(ui, mode);
    }
    if let Some(mode) = picked {
        state.view_asr(mode);
    }
}

// MARK: - Shared pieces

/// List on the left, details on the right. Stacks when the window is too narrow.
fn split_pane(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut AppState,
    width: f32,
    rail: impl FnOnce(&mut Ui, &Theme, &mut AppState, f32),
    detail: impl FnOnce(&mut Ui, &mut AppState, f32),
) {
    let rail_w = 216.0;
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(Theme::CARD_RADIUS))
        .show(ui, |ui| {
            let box_w = (width - 2.0).max(240.0);
            ui.set_width(box_w);
            if box_w < 560.0 {
                ui.spacing_mut().item_spacing.y = 0.0;
                Frame::new().inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    rail(ui, theme, state, box_w - 20.0);
                });
                hairline_divider(ui, theme.border);
                Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    detail(ui, state, box_w - 32.0);
                });
                return;
            }

            // The background of the list is painted afterwards, once the taller side is known.
            let background = ui.painter().add(egui::Shape::Noop);
            let separator = ui.painter().add(egui::Shape::Noop);
            let origin = ui.cursor().min;
            let (left, right) = ui
                .horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let left = Frame::new()
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(rail_w - 20.0);
                                ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                                rail(ui, theme, state, rail_w - 20.0);
                            });
                        })
                        .response
                        .rect;
                    let detail_w = box_w - rail_w - 41.0;
                    let right = Frame::new()
                        .inner_margin(Margin::same(20))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(detail_w);
                                ui.set_max_width(detail_w);
                                ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                                detail(ui, state, detail_w);
                            });
                        })
                        .response
                        .rect;
                    (left, right)
                })
                .inner;
            let bottom = left.bottom().max(right.bottom());
            let x = origin.x + rail_w;
            let radius = Theme::CARD_RADIUS.saturating_sub(1);
            ui.painter().set(
                background,
                egui::Shape::rect_filled(
                    Rect::from_min_max(origin, egui::pos2(x, bottom)),
                    CornerRadius { nw: radius, sw: radius, ne: 0, se: 0 },
                    theme.surface_subtle,
                ),
            );
            ui.painter().set(
                separator,
                egui::Shape::line_segment(
                    [egui::pos2(x, origin.y), egui::pos2(x, bottom)],
                    Stroke::new(1.0_f32, theme.border),
                ),
            );
        });
}

/// Group title. Same icon and color as the local/online badge in the floating panel.
fn rail_header(ui: &mut Ui, theme: &Theme, location: EngineLocation, width: f32) {
    let local = location == EngineLocation::Local;
    let (title, note, color) = if local {
        (ui_text("本机"), ui_text("无需密钥"), theme.place(EngineLocation::Local))
    } else {
        (ui_text("在线"), ui_text("需要密钥"), theme.place(EngineLocation::Cloud))
    };
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let p = ui.painter();
    let icon = Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), vec2(15.0, 15.0));
    paint_icon(p, icon, icon_for_location(location), color);
    let middle = |x: f32, h: f32| egui::pos2(x, rect.center().y - h * 0.5);
    let title = p.layout_no_wrap(title, theme.font_bold(TypeScale::Action), color);
    p.galley(middle(rect.left() + RAIL_INDENT, title.size().y), title, color);
    let note = p.layout_no_wrap(note, theme.font(TypeScale::Caption), theme.ink_tertiary);
    p.galley(middle(rect.right() - 9.0 - note.size().x, note.size().y), note, theme.ink_tertiary);
}

fn rail_divider(ui: &mut Ui, theme: &Theme, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 15.0), Sense::hover());
    ui.painter().hline(
        rect.left() + 9.0..=rect.right() - 9.0,
        rect.center().y,
        Stroke::new(1.0_f32, theme.border),
    );
}

fn rail_row(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    selected: bool,
    in_use: bool,
    ready: bool,
    width: f32,
) -> bool {
    let height = 32.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if selected {
            p.rect(
                rect,
                CornerRadius::same(8),
                theme.surface,
                Stroke::new(1.0_f32, theme.accent_border),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(8), with_alpha(theme.surface, 0.55));
        }
        let mut text_right = rect.right() - 9.0;
        let note = if in_use {
            Some((ui_text("使用中"), theme.font_bold(TypeScale::Caption), theme.ready()))
        } else if ready {
            Some((ui_text("已配置"), theme.font(TypeScale::Caption), theme.ink_tertiary))
        } else {
            None
        };
        if let Some((text, font, color)) = note {
            let galley = p.layout_no_wrap(text, font, color);
            let size = galley.size();
            p.galley(egui::pos2(text_right - size.x, rect.center().y - size.y * 0.5), galley, color);
            text_right -= size.x + 6.0;
        }
        let (font, color) = if selected {
            (theme.font_bold(TypeScale::Action), theme.ink)
        } else {
            (theme.font(TypeScale::Action), theme.ink_secondary)
        };
        let left = rect.left() + RAIL_INDENT;
        let galley = elided_galley(ui.painter(), title, font, color, (text_right - left).max(40.0));
        ui.painter().galley(egui::pos2(left, rect.center().y - galley.size().y * 0.5), galley, color);
    }
    resp.clicked()
}

/// Panel title with an optional link on the right, below the title when both do not fit.
fn panel_title(ui: &mut Ui, theme: &Theme, title: &str, link: Option<(&str, &str)>) {
    let title_w = text_width(ui, title, theme.font_bold(TypeScale::Section));
    let label = |ui: &mut Ui| {
        ui.add(
            egui::Label::new(RichText::new(title).font(theme.font_bold(TypeScale::Section)).color(theme.ink)).wrap(),
        );
    };
    let Some((text, url)) = link else {
        label(ui);
        return;
    };
    let mut style = ButtonStyle::ghost(theme);
    style.fg = theme.accent;
    style.min_height = 24.0;
    style.pad_x = 4.0;
    let link_w = text_width(ui, text, theme.font(TypeScale::Action)) + 30.0;
    let button = |ui: &mut Ui| {
        if styled_button(ui, theme, text, Some(Icon::ArrowUpRight), None, style, true).clicked() {
            let _ = open_url(url);
        }
    };
    if title_w + link_w + 12.0 <= ui.available_width() {
        let width = ui.available_width();
        centered_row(ui, width, 26.0, |ui| {
            label(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), button);
        });
    } else {
        label(ui);
        button(ui);
    }
}

fn paragraph(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).font(theme.font(TypeScale::Action)).color(theme.ink_secondary)).wrap(),
    );
}

/// "Switch to …", with the reason next to it while the service cannot be used yet.
fn switch_button(ui: &mut Ui, theme: &Theme, name: &str, enabled: bool, blocked_note: &str) -> bool {
    let label = ui_text_fmt("切换到{0}", &[name]);
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
        if enabled {
            clicked = primary_button_enabled(ui, theme, &label, None, true).clicked();
            return;
        }
        let mut style = ButtonStyle::primary(theme);
        style.look = ButtonLook::Plain;
        style.bg = theme.accent_soft;
        style.fg = theme.ink_secondary;
        styled_button(ui, theme, &label, None, None, style, false);
        ui.label(RichText::new(blocked_note).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary));
    });
    clicked
}

/// Segments behind their label, or below it when both do not fit on one line.
fn labeled_segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    value: &mut T,
    items: &[(T, String)],
    width: f32,
) -> bool {
    let label_w = text_width(ui, label, theme.font(TypeScale::Action)) + 10.0;
    let control_w = segmented_width(ui, theme, items, 90.0);
    let text = RichText::new(label).font(theme.font(TypeScale::Action)).color(theme.ink_secondary);
    let mut changed = false;
    if label_w + control_w <= width {
        centered_row(ui, width, 34.0, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(text);
            changed = segmented_control(ui, theme, value, items, control_w, 34.0);
        });
    } else {
        ui.label(text);
        changed = segmented_control(ui, theme, value, items, control_w.min(width), 34.0);
    }
    changed
}

/// Where the API key is kept. Returns the newly picked mode.
fn credential_storage_row(
    ui: &mut Ui,
    theme: &Theme,
    current: CredentialStorageMode,
    width: f32,
) -> Option<CredentialStorageMode> {
    let items: Vec<(CredentialStorageMode, String)> =
        CredentialStorageMode::ALL.into_iter().map(|m| (m, m.title())).collect();
    let mut value = current;
    let changed = labeled_segments(ui, theme, &ui_text("密钥存放方式"), &mut value, &items, width);
    ui.add(
        egui::Label::new(
            RichText::new(value.subtitle()).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary),
        )
        .wrap(),
    );
    changed.then_some(value)
}

fn render_local_config_panel(ui: &mut Ui, theme: &Theme, state: &mut AppState, iw: f32) {
    let mode = ASREngineMode::LocalQwenHTTP;
    if state.settings.asr_mode == mode {
        panel_title(ui, theme, &ui_text("本机模型"), None);
        render_local_setup(ui, theme, state, true, true);
    } else {
        panel_title(ui, theme, &ui_text("本机识别"), None);
        paragraph(ui, theme, &ui_text("语音在这台 Mac 上识别，免费，音频不出电脑。"));
        if primary_button_enabled(ui, theme, &ui_text("切换到本机识别"), None, true).clicked() {
            state.select_asr_provider(mode);
        }
        disclosure_header(ui, theme, &mut state.engine_show_local_advanced, &ui_text("服务地址"));
    }

    if state.engine_show_local_advanced {
        let mut url = state.settings.local_qwen_url.clone();
        ui.label(
            RichText::new(ui_text("本机服务地址（仅限 127.0.0.1 / localhost）"))
                .font(theme.font(TypeScale::Note))
                .color(theme.ink_secondary),
        );
        if styled_text_edit(ui, theme, &mut url, LocalQwenASRClient::SHARED_ADDRESS, false, iw, None).changed()
            && state.settings.set_local_qwen_url(url).is_ok()
        {
            state.persist_settings();
        }
        if secondary_button(ui, theme, &ui_text("恢复默认地址"), None).clicked() {
            let _ = state.settings.set_local_qwen_url(LocalQwenASRClient::SHARED_ADDRESS);
            state.persist_settings();
            state.refresh_engine_health();
        }
    }
}

fn render_cloud_config_panel(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut AppState,
    mode: ASREngineMode,
    iw: f32,
) {
    let cfg = state.settings.cloud_config(mode);
    let mut consented = state.settings.is_upload_consented(mode);
    let has_primary = state.has_configured_secret(mode, SecretSlot::Primary);
    let has_secondary = state.has_configured_secret(mode, SecretSlot::Secondary);
    let is_loopback_custom = mode == ASREngineMode::OpenAICompatibleCloud
        && extract_host(&cfg.endpoint).as_deref().is_some_and(is_loopback_host);

    let link = ui_text("获取 API Key");
    panel_title(ui, theme, &mode.title(), mode.console_url().map(|url| (link.as_str(), url)));
    paragraph(ui, theme, &mode.subtitle());

    if !is_loopback_custom {
        let recipient = state.upload_recipient(mode);
        let consent = ui_text_fmt("允许向「{0}」上传音频", &[&recipient]);
        if checkbox_row(ui, theme, &mut consented, &consent, true).changed() {
            state.set_upload_consent(consented, mode);
        }

        // Volcengine auth mode toggle
        if mode == ASREngineMode::VolcengineDoubao {
            let mut auth = cfg.volc_auth_mode;
            let opts: Vec<(VolcengineAuthMode, String)> =
                VolcengineAuthMode::ALL.iter().map(|&a| (a, a.title())).collect();
            if labeled_segments(ui, theme, &ui_text("火山鉴权方式"), &mut auth, &opts, iw) {
                state.update_cloud_config(mode, |c| c.volc_auth_mode = auth);
                state.refresh_engine_health();
            }
        }

        // Secret input
        if cfg.credential_mode == CredentialStorageMode::Environment {
            let needs_pair = mode == ASREngineMode::VolcengineDoubao
                && cfg.volc_auth_mode == VolcengineAuthMode::AppKeyPair;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let fw = if needs_pair { (iw - 12.0) * 0.5 } else { iw };
                ui.vertical(|ui| {
                    ui.label(RichText::new(ui_text("API Key 环境变量名")).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                    if let Some(v) = committed_text_edit(ui, theme, Id::new((mode, "key_env")), &cfg.api_key_env_var, "API_KEY", fw) {
                        state.update_cloud_config(mode, |c| c.api_key_env_var = v);
                    }
                });
                if needs_pair {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(ui_text("App ID 环境变量名")).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                        if let Some(v) = committed_text_edit(ui, theme, Id::new((mode, "app_env")), &cfg.secondary_key_env_var, "APP_ID", fw) {
                            state.update_cloud_config(mode, |c| c.secondary_key_env_var = v);
                        }
                    });
                }
            });
            let env_msg = if has_primary {
                ui_text_fmt("✓ 当前进程已检测到环境变量 {0}。", &[&cfg.api_key_env_var])
            } else {
                ui_text_fmt(
                    "尚未检测到环境变量 {0}。也可以在「高级参数」里改成「钥匙串保存」。",
                    &[&cfg.api_key_env_var],
                )
            };
            ui.label(
                RichText::new(env_msg)
                    .font(theme.font(TypeScale::Note))
                    .color(if has_primary { theme.ready() } else { theme.ink_secondary }),
            );
        } else {
            if mode == ASREngineMode::VolcengineDoubao && cfg.volc_auth_mode == VolcengineAuthMode::AppKeyPair {
                let ph = if has_secondary {
                    ui_text("已保存，输入可替换")
                } else {
                    ui_text("粘贴火山引擎 App ID")
                };
                let mut do_save = false;
                let mut do_clear = false;
                secret_input_row(
                    ui,
                    theme,
                    "App ID",
                    &ph,
                    has_secondary,
                    &mut state.engine_secondary_draft,
                    iw,
                    &mut do_save,
                    &mut do_clear,
                );
                if do_save {
                    let val = state.engine_secondary_draft.clone();
                    if state.save_secret(&val, mode, SecretSlot::Secondary) {
                        state.engine_secondary_draft.clear();
                    }
                }
                if do_clear {
                    state.engine_secondary_draft.clear();
                    state.clear_secret(mode, SecretSlot::Secondary);
                }
            }

            let lbl = if mode == ASREngineMode::VolcengineDoubao
                && cfg.volc_auth_mode == VolcengineAuthMode::AppKeyPair
            {
                "Access Token"
            } else {
                "API Key"
            };
            let ph = if has_primary {
                ui_text("已保存，输入可替换")
            } else {
                key_placeholder(mode, cfg.volc_auth_mode)
            };
            let mut do_save = false;
            let mut do_clear = false;
            secret_input_row(
                ui,
                theme,
                lbl,
                &ph,
                has_primary,
                &mut state.engine_primary_draft,
                iw,
                &mut do_save,
                &mut do_clear,
            );
            if do_save {
                let val = state.engine_primary_draft.clone();
                if state.save_secret(&val, mode, SecretSlot::Primary) {
                    state.engine_primary_draft.clear();
                }
            }
            if do_clear {
                state.engine_primary_draft.clear();
                state.clear_secret(mode, SecretSlot::Primary);
            }
        }
    } else {
        ui.add(
            egui::Label::new(
                RichText::new(ui_text_fmt(
                    "当前地址为本机回环（{0}），无需 API Key，音频不会离开本机。",
                    &[&cfg.endpoint],
                ))
                .font(theme.font(TypeScale::Action))
                .color(theme.ready()),
            )
            .wrap(),
        );
    }

    disclosure_header(ui, theme, &mut state.engine_show_advanced, &ui_text("高级参数"));
    if state.engine_show_advanced {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            if !is_loopback_custom {
                if let Some(storage) = credential_storage_row(ui, theme, cfg.credential_mode, iw) {
                    state.update_cloud_config(mode, |c| c.credential_mode = storage);
                    state.refresh_engine_health();
                }
            }
            if mode == ASREngineMode::AliyunQwen {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(ui_text("地域节点")).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                    if quick_chip(ui, theme, &ui_text("中国北京（默认）")) {
                        state.update_cloud_config(mode, |c| {
                            c.endpoint = "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions".to_string();
                        });
                    }
                    if quick_chip(ui, theme, &ui_text("国际新加坡")) {
                        state.update_cloud_config(mode, |c| {
                            c.endpoint = "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions".to_string();
                        });
                    }
                });
            }

            if mode == ASREngineMode::OpenAICompatibleCloud {
                ui.label(
                    RichText::new(ui_text("接口地址（HTTPS 或本机回环，不含查询参数）"))
                        .font(theme.font(TypeScale::Note))
                        .color(theme.ink_secondary),
                );
                if let Some(ep) = committed_text_edit(ui, theme, Id::new((mode, "endpoint")), &cfg.endpoint, "https://...", iw) {
                    state.update_cloud_config(mode, |c| c.endpoint = ep);
                }
                ui.label(
                    RichText::new(ui_text("更换地址后需重新授权，并为新地址保存密钥。"))
                        .font(theme.font(TypeScale::Note))
                        .color(theme.ink_secondary),
                );
            } else {
                let addr = if mode == ASREngineMode::AliyunQwen {
                    AliyunQwenASRClient::request_url(&cfg.endpoint, &cfg.model)
                        .ok()
                        .map(|u| u.as_str().to_string())
                } else if mode.accepts_endpoint(&cfg.endpoint) {
                    Some(cfg.endpoint.clone())
                } else {
                    None
                };
                ui.label(
                    RichText::new(addr.unwrap_or_else(|| ui_text("接口地址无效，请恢复默认参数")))
                        .font(theme.font_mono(TypeScale::Caption))
                        .color(theme.ink_secondary),
                );
            }

            let half_w = (iw - 12.0) * 0.5;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.vertical(|ui| {
                    ui.set_max_width(half_w);
                    if mode == ASREngineMode::VolcengineDoubao {
                        ui.label(RichText::new(ui_text("Resource ID（如 volc.bigasr.auc_turbo）")).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                        if let Some(rid) = committed_text_edit(ui, theme, Id::new((mode, "resource")), &cfg.resource_id, "volc.bigasr.auc_turbo", half_w) {
                            state.update_cloud_config(mode, |c| c.resource_id = rid);
                        }
                    } else {
                        ui.label(RichText::new(ui_text("模型名")).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                        if let Some(m) = committed_text_edit(ui, theme, Id::new((mode, "model")), &cfg.model, "", half_w) {
                            state.update_cloud_config(mode, |c| c.model = m);
                        }
                    }
                });
                ui.vertical(|ui| {
                    ui.set_max_width(half_w);
                    let language_label = if matches!(mode, ASREngineMode::GoogleCloudSTT | ASREngineMode::Deepgram) {
                        "识别语言（如 zh / cmn-Hans-CN / multi）"
                    } else {
                        "识别语言（留空自动）"
                    };
                    ui.label(RichText::new(ui_text(language_label)).font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                    let hint = mode.default_config().language;
                    if let Some(lang) = committed_text_edit(ui, theme, Id::new((mode, "language")), &cfg.language, &hint, half_w) {
                        state.update_cloud_config(mode, |c| c.language = lang);
                    }
                });
            });

            let presets = mode.preset_models();
            if presets.len() > 1 && mode != ASREngineMode::VolcengineDoubao {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(ui_text("常用模型：")).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary));
                    for &m in presets {
                        if quick_chip(ui, theme, m) {
                            state.update_cloud_config(mode, |c| c.model = m.to_string());
                        }
                    }
                });
            } else if mode == ASREngineMode::VolcengineDoubao {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(ui_text("常用资源 ID：")).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary));
                    if quick_chip(ui, theme, "volc.bigasr.auc_turbo") {
                        state.update_cloud_config(mode, |c| c.resource_id = "volc.bigasr.auc_turbo".to_string());
                    }
                });
            }

            if mode == ASREngineMode::VolcengineDoubao {
                let mut ddc = cfg.enable_ddc;
                if checkbox_row(
                    ui,
                    theme,
                    &mut ddc,
                    &ui_text("启用豆包语义顺滑（enable_ddc，会直接去除原文中的停顿词与重复）"),
                    false,
                )
                .changed()
                {
                    state.update_cloud_config(mode, |c| c.enable_ddc = ddc);
                }
            }

            let show_itn = (mode == ASREngineMode::AliyunQwen && !AliyunQwenASRClient::uses_native_api(&cfg.model))
                || mode == ASREngineMode::VolcengineDoubao
                || mode == ASREngineMode::Deepgram;
            let itn_label = ui_text(if mode == ASREngineMode::Deepgram {
                "启用智能格式与标点（smart_format）"
            } else {
                "启用云端数字与标点规整（ITN）"
            });
            let reset_label = ui_text("恢复默认参数");
            let reset_w = text_width(ui, &reset_label, theme.font(TypeScale::Action)) + 2.0 * ButtonStyle::secondary(theme).pad_x;
            let mut itn = cfg.enable_itn;
            let mut reset = false;
            split_row(
                ui,
                vec2(reset_w, theme.control_height()),
                |ui, w| if show_itn { wrapped_height(ui, &itn_label, theme.font(TypeScale::Action), w - 26.0) } else { 0.0 },
                |ui| {
                    if show_itn {
                        checkbox_row(ui, theme, &mut itn, &itn_label, false);
                    }
                },
                |ui| reset = secondary_button(ui, theme, &reset_label, None).clicked(),
            );
            if itn != cfg.enable_itn {
                state.update_cloud_config(mode, |c| c.enable_itn = itn);
            }
            if reset {
                state.reset_cloud_config(mode);
            }
        });
    }

    if state.settings.asr_mode == mode {
        status_label(ui, theme, &ui_text("当前使用"), state.is_provider_quick_ready(mode));
    } else {
        let ready = state.is_provider_quick_ready(mode);
        let note = ui_text_fmt(
            "授权并保存密钥后可切换，现在仍使用{0}",
            &[&state.current_asr_title()],
        );
        if switch_button(ui, theme, &mode.short_title(), ready, &note) {
            state.select_asr_provider(mode);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn secret_input_row(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    placeholder: &str,
    is_saved: bool,
    draft: &mut String,
    width: f32,
    do_save: &mut bool,
    do_clear: &mut bool,
) {
    let save_label = ui_text("保存密钥");
    let clear_label = ui_text("清除");
    centered_row(ui, width, 38.0, |ui| {
        const GAP: f32 = 8.0;
        ui.spacing_mut().item_spacing.x = GAP;
        ui.label(RichText::new(label).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
        // The buttons end exactly at the right edge, whatever the language and text size.
        let save_w = text_width(ui, &save_label, theme.font_bold(TypeScale::Action)) + 2.0 * ButtonStyle::primary(theme).pad_x;
        let clear_w = if is_saved {
            text_width(ui, &clear_label, theme.font(TypeScale::Action)) + 2.0 * ButtonStyle::secondary(theme).pad_x + GAP
        } else {
            0.0
        };
        let input_w = (ui.available_width() - save_w - clear_w - GAP).max(160.0);
        let resp = styled_text_edit(ui, theme, draft, placeholder, true, input_w, None);
        let has_input = !draft.trim().is_empty();
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && has_input {
            *do_save = true;
        }
        if primary_button_enabled(ui, theme, &save_label, None, has_input).clicked() {
            *do_save = true;
        }
        if is_saved && secondary_button(ui, theme, &clear_label, None).clicked() {
            *do_clear = true;
        }
    });
}

/// What to paste into the key field of a service.
pub fn key_placeholder(mode: ASREngineMode, auth: VolcengineAuthMode) -> String {
    match mode {
        ASREngineMode::VolcengineDoubao if auth == VolcengineAuthMode::AppKeyPair => ui_text("粘贴 Access Token"),
        ASREngineMode::OpenAICompatibleCloud => ui_text("粘贴 API Key"),
        _ => ui_text_fmt("粘贴 {0} API Key", &[&mode.short_title()]),
    }
}

fn quick_chip(ui: &mut Ui, theme: &Theme, title: &str) -> bool {
    let mut st = ButtonStyle::secondary(theme);
    st.radius = 255;
    st.scale = TypeScale::Caption;
    st.min_height = 24.0;
    st.pad_x = 9.0;
    styled_button(ui, theme, title, None, None, st, true).clicked()
}

// MARK: - AI polish

fn render_polish_page(ui: &mut Ui, theme: &Theme, state: &mut AppState, w: f32) {
    section_card(ui, theme, 16, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let mut on = state.settings.ai_polish_enabled;
        let note = ui_text(if on {
            "说完后由大模型整理文字，不上传音频"
        } else {
            "已关闭，使用本机规则整理。原有设置会保留"
        });
        if setting_switch(ui, theme, "engines_ai_polish_sw", &ui_text("AI 润色"), &note, &mut on) {
            state.toggle_ai_polish(on);
        }

        hairline_divider(ui, theme.border);
        let preset = state.settings.active_rewrite_preset();
        let name = preset.localized_short_title();
        let model = state.settings.rewrite_config(Some(&preset.id)).model;
        let summary = if model.trim().is_empty() { name } else { format!("{name} · {model}") };
        let tested = state.rewrite_test_outcome.as_ref().map(|outcome| outcome.ok);
        let (status, ready) = match tested {
            _ if !state.is_rewrite_configured_cached(None, None) => (ui_text("待配置"), Some(false)),
            Some(true) => (ui_text("已就绪"), tested),
            Some(false) => (ui_text("测试失败"), tested),
            None => (ui_text("已填写，未测试"), None),
        };
        let open = state.engines_ui.model_picker_open;
        let button = ui_text(if open { "收起" } else { "更换" });
        let button_w = text_width(ui, &button, theme.font(TypeScale::Action)) + 2.0 * ButtonStyle::secondary(theme).pad_x;
        let size = vec2(status_label_width(ui, theme, &status) + 12.0 + button_w, theme.control_height());
        let mut toggled = false;
        setting_row(ui, theme, &ui_text("模型"), &summary, size, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            toggled = secondary_button(ui, theme, &button, None).clicked();
            match ready {
                Some(ok) => status_label(ui, theme, &status, ok),
                None => {
                    ui.label(RichText::new(&status).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
                }
            }
        });
        if toggled {
            state.engines_ui.model_picker_open = !open;
            state.view_rewrite_preset(None);
        }
    });

    if state.engines_ui.model_picker_open {
        split_pane(ui, theme, state, w, render_rewrite_rail, |ui, state, width| {
            let preset = RewritePresetCatalog::shared().preset(&state.viewed_rewrite_preset_id());
            let cfg = state.settings.rewrite_config(Some(&preset.id));
            let ready = state.is_rewrite_configured_cached(Some(&preset.id), Some(&cfg));
            render_rewrite_config_panel(ui, theme, state, preset, &cfg, ready, width);
        });
    }

    if state.settings.ai_polish_enabled {
        render_effect_card(ui, theme, state);
        render_more_card(ui, theme, state);
    }
}

fn render_effect_card(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    section_card(ui, theme, 16, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let tier = state.settings.rewrite_intensity;
        let tiers: Vec<(RewriteIntensity, String)> =
            RewriteIntensity::ALL.into_iter().map(|t| (t, t.title())).collect();
        if let Some(next) = setting_segments(ui, theme, &ui_text("整理程度"), &tier.summary(), tier, &tiers, 76.0) {
            state.settings.rewrite_intensity = next;
            state.persist_settings();
        }

        hairline_divider(ui, theme.border);
        let tone = state.settings.rewrite_tone_style;
        let tones: Vec<(RewriteToneStyle, String, bool)> =
            RewriteToneStyle::ALL.into_iter().map(|t| (t, t.title(), t == tone)).collect();
        let picker_w = picker_width(ui, theme, &tones, 110.0);
        let note = if tone == RewriteToneStyle::Counseling {
            ui_text("温和地表达感受和需要，尊重对方的节奏")
        } else {
            ui_text("只改口吻，不改事实和数字")
        };
        let mut picked = None;
        setting_row(
            ui,
            theme,
            &ui_text("语气风格"),
            &note,
            vec2(picker_w, 30.0),
            |ui| picked = picker(ui, theme, "engines_rewrite_tone_style", picker_w, &tone.title(), &tones),
        );
        if let Some(next) = picked {
            state.settings.rewrite_tone_style = next;
            state.persist_settings();
        }

        // Fixed examples, so the preview never calls a model.
        let before = if tone == RewriteToneStyle::Counseling {
            ui_text("嗯，你说你挺委屈的，就是想让我听你把话说完。")
        } else {
            ui_text("嗯，明天下午两点，不对，三点开评审会，我觉得那个文档还得再改一下，然后我晚点发群里。")
        };
        let after = ui_text(match (tone, tier) {
            (RewriteToneStyle::Counseling, RewriteIntensity::Light) => "你说你挺委屈的，就是想让我听你把话说完。",
            (RewriteToneStyle::Counseling, RewriteIntensity::Natural) => "听起来，你心里挺委屈的，只是希望我能听你把话说完。",
            (RewriteToneStyle::Counseling, RewriteIntensity::Concise) => "你很委屈，只想让我听你说完。",
            (_, RewriteIntensity::Light) => "明天下午三点开评审会，我觉得文档还得再改一下，然后我晚点发群里。",
            (_, RewriteIntensity::Natural) => "明天下午三点开评审会。文档还需要再改一下，我晚点发到群里。",
            (_, RewriteIntensity::Concise) => "明天下午三点评审会；文档改完后发群。",
        });
        let mut rows = vec![
            (ui_text("原话"), before, false),
            (tier.title(), after, true),
        ];
        if let Some(sample) = tone.sample_preview() {
            rows.push((tone.short_title(), sample, false));
        }
        sample_box(ui, theme, &rows);
    });
}

fn render_more_card(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    section_card(ui, theme, 16, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let mode = state.settings.rewrite_trigger_mode;
        let chars = state.settings.rewrite_min_chars;
        let secs = state.settings.rewrite_min_duration_seconds;
        let wait = state.settings.rewrite_direct_timeout_seconds;
        let trigger = match mode {
            RewriteTriggerMode::Always => ui_text("全部（每句都润色）"),
            RewriteTriggerMode::Chars => ui_text_fmt("满 {0} 字触发", &[&chars.to_string()]),
            RewriteTriggerMode::Duration => ui_text_fmt("满 {0} 秒语音触发", &[&secs.to_string()]),
        };
        let wait_text = ui_text_fmt("最多等 {0} 秒", &[&format!("{wait:.1}")]);
        let guard = ui_text(if state.settings.rewrite_strict_guard { "防跑偏已开" } else { "防跑偏未开" });
        let open = state.engines_ui.more_open;
        let button = ui_text(if open { "收起" } else { "展开" });
        let button_w = text_width(ui, &button, theme.font(TypeScale::Action)) + 2.0 * ButtonStyle::secondary(theme).pad_x;
        let mut toggled = false;
        setting_row(
            ui,
            theme,
            &ui_text("更多设置"),
            &format!("{trigger} · {wait_text} · {guard}"),
            vec2(button_w, theme.control_height()),
            |ui| toggled = secondary_button(ui, theme, &button, None).clicked(),
        );
        if toggled {
            state.engines_ui.more_open = !open;
        }
        if !open {
            return;
        }

        hairline_divider(ui, theme.border);
        let mut triggers = vec![(
            (RewriteTriggerMode::Always, 0),
            ui_text("全部（每句都润色）"),
            mode == RewriteTriggerMode::Always,
        )];
        for n in [40_u32, 60, 100] {
            let label = "满 {0} 字触发";
            triggers.push((
                (RewriteTriggerMode::Chars, n),
                ui_text_fmt(label, &[&n.to_string()]),
                mode == RewriteTriggerMode::Chars && chars == n as usize,
            ));
        }
        for n in [10_u32, 15] {
            triggers.push((
                (RewriteTriggerMode::Duration, n),
                ui_text_fmt("满 {0} 秒语音触发", &[&n.to_string()]),
                mode == RewriteTriggerMode::Duration && secs == n,
            ));
        }
        let width = picker_width(ui, theme, &triggers, 130.0);
        let mut picked = None;
        setting_row(
            ui,
            theme,
            &ui_text("自动触发"),
            &ui_text("代码和超过 1500 字的内容不触发"),
            vec2(width, 30.0),
            |ui| picked = picker(ui, theme, "engines_rewrite_trigger_combo", width, &trigger, &triggers),
        );
        if let Some((next, n)) = picked {
            state.settings.rewrite_trigger_mode = next;
            match next {
                RewriteTriggerMode::Always => {}
                RewriteTriggerMode::Chars => state.settings.rewrite_min_chars = n as usize,
                RewriteTriggerMode::Duration => state.settings.rewrite_min_duration_seconds = n,
            }
            state.persist_settings();
        }

        hairline_divider(ui, theme.border);
        let waits = [1.5_f64, 2.5, 4.0].map(|sec| {
            let label = if sec == 2.5 { "最多等 {0} 秒（推荐）" } else { "最多等 {0} 秒" };
            (sec, ui_text_fmt(label, &[&format!("{sec:.1}")]), (wait - sec).abs() < 0.1)
        });
        let width = picker_width(ui, theme, &waits, 100.0);
        let mut picked = None;
        setting_row(
            ui,
            theme,
            &ui_text("最多等待"),
            &ui_text("超时先用规则版，润色好后可一键替换"),
            vec2(width, 30.0),
            |ui| picked = picker(ui, theme, "engines_rewrite_wait_combo", width, &wait_text, &waits),
        );
        if let Some(sec) = picked {
            state.settings.rewrite_direct_timeout_seconds = sec;
            state.persist_settings();
        }

        hairline_divider(ui, theme.border);
        if setting_switch(
            ui,
            theme,
            "engines_rewrite_strict_guard_sw",
            &ui_text("防跑偏拦截"),
            &ui_text("数字、时间或否定词变化较大时，退回规则版"),
            &mut state.settings.rewrite_strict_guard,
        ) {
            state.persist_settings();
        }

        hairline_divider(ui, theme.border);
        let has_text = !state.settings.rewrite_custom_instruction.is_empty();
        let clear = ui_text("清空");
        let clear_w = text_width(ui, &clear, theme.font(TypeScale::Action)) + 2.0 * ButtonStyle::secondary(theme).pad_x;
        let edit_w = 300.0;
        let size = vec2(edit_w + if has_text { clear_w + 8.0 } else { 0.0 }, 36.0);
        let mut draft = state.settings.rewrite_custom_instruction.clone();
        let mut edited = false;
        setting_row(ui, theme, &ui_text("补充要求"), &ui_text("可选，最多 200 字"), size, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if has_text && secondary_button(ui, theme, &clear, None).clicked() {
                draft.clear();
                edited = true;
            }
            let hint = ui_text("例如：偏要点列表、保留英文原词…");
            edited |= styled_text_edit(ui, theme, &mut draft, &hint, false, edit_w, None).changed();
        });
        if edited {
            state.settings.rewrite_custom_instruction = draft.chars().take(200).collect();
            state.persist_settings();
        }
    });
}

fn render_rewrite_rail(ui: &mut Ui, theme: &Theme, state: &mut AppState, row_w: f32) {
    let catalog = RewritePresetCatalog::shared();
    let viewed = state.viewed_rewrite_preset_id();
    let mut picked = None;
    let mut row = |ui: &mut Ui, preset: &RewritePreset| {
        let in_use = state.settings.rewrite_preset_id == preset.id;
        let ready = state.is_rewrite_configured_cached(Some(&preset.id), None);
        if rail_row(ui, theme, &preset.localized_short_title(), viewed == preset.id, in_use, ready, row_w) {
            picked = Some(preset.id.clone());
        }
    };
    rail_header(ui, theme, EngineLocation::Cloud, row_w);
    for preset in catalog.online_presets() {
        row(ui, preset);
    }
    rail_divider(ui, theme, row_w);
    rail_header(ui, theme, EngineLocation::Local, row_w);
    for preset in catalog.local_presets() {
        row(ui, preset);
    }
    rail_divider(ui, theme, row_w);
    row(ui, catalog.custom_preset());
    if let Some(id) = picked {
        state.view_rewrite_preset(Some(&id));
    }
}

fn render_rewrite_config_panel(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut AppState,
    preset: &RewritePreset,
    cfg: &qingyu_core::RewriteProviderConfig,
    is_configured: bool,
    outer_w: f32,
) {
    let pid = preset.id.clone();
    let effective_ep = state.settings.effective_rewrite_endpoint(Some(&pid), Some(cfg));
    let is_local = qingyu_core::EngineEndpoint::parse_allowed(&effective_ep)
        .map(|u| qingyu_core::EngineEndpoint::loopback(&u))
        .unwrap_or_else(|| preset.is_local && cfg.endpoint.trim().is_empty());
    let has_own_key = state.has_configured_llm_secret(&pid);
    let active = state.settings.rewrite_preset_id == pid;
    let can_reuse_key = state.settings.can_reuse_speech_key(Some(&pid), Some(cfg));
    let reuses_key = cfg.reuse_asr_key && can_reuse_key;

    ui.vertical(|ui| {
        let iw = outer_w.max(200.0);
        ui.set_width(iw);
        ui.spacing_mut().item_spacing.y = 10.0;

        let link = preset.localized_console_label();
        let link = link.as_deref().zip(preset.console_url.as_deref());
        panel_title(ui, theme, &preset.localized_title(), link);

        ui.add(
            egui::Label::new(
                RichText::new(preset.localized_subtitle())
                    .font(theme.font(TypeScale::Caption))
                    .color(theme.ink_secondary),
            )
            .wrap(),
        );

            // Local port probe
            if active && preset.probe.is_some() {
                ui.horizontal_wrapped(|ui| {
                    let lbl = ui_text(if state.is_probing_local_llm {
                        "探测中…"
                    } else {
                        "探测本机服务"
                    });
                    if secondary_button(ui, theme, &lbl, Some(Icon::Search)).clicked()
                        && !state.is_probing_local_llm
                    {
                        state.probe_local_llm_models(&pid);
                    }
                    if let Some(ref probe) = state.local_llm_probe_result {
                        ui.label(
                            RichText::new(&probe.detail)
                                .font(theme.font(TypeScale::Caption))
                                .color(if probe.reachable { theme.ready() } else { theme.warning }),
                        );
                    }
                });
                if let Some(models) = state.local_llm_probe_result.as_ref().map(|p| p.models.clone()) {
                    if !models.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(ui_text("已安装模型："))
                                    .font(theme.font(TypeScale::Caption))
                                    .color(theme.ink_tertiary),
                            );
                            for m in models {
                                if quick_chip(ui, theme, &m) {
                                    state.update_rewrite_config(&pid, |c| c.model = m.clone());
                                }
                            }
                        });
                    }
                }
            }

            // Model field + suggested chips
            ui.label(
                RichText::new(ui_text("模型名"))
                    .font(theme.font(TypeScale::Note))
                    .color(theme.ink_secondary),
            );
            let mut model_val = cfg.model.clone();
            if styled_text_edit(ui, theme, &mut model_val, &preset.default_model, false, iw, None).changed() {
                state.update_rewrite_config(&pid, |c| c.model = model_val);
            }
            if !preset.suggested_models.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(ui_text("常用模型："))
                            .font(theme.font(TypeScale::Caption))
                            .color(theme.ink_tertiary),
                    );
                    for m in &preset.suggested_models {
                        if quick_chip(ui, theme, m) {
                            state.update_rewrite_config(&pid, |c| c.model = m.clone());
                        }
                    }
                });
            }
            if let Some(note) = preset.localized_model_note().filter(|s| !s.is_empty()) {
                Frame::new()
                    .fill(with_alpha(theme.surface, 0.72))
                    .stroke(Stroke::new(1.0_f32, theme.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        let note_w = (iw - 20.0).max(120.0);
                        ui.set_width(note_w);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.vertical(|ui| {
                                ui.add_space(1.5);
                                draw_icon(ui, Icon::Info, 13.0, theme.accent);
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(note)
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.ink_secondary),
                                )
                                .wrap(),
                            );
                        });
                    });
            }

            // Online credentials
            if !is_local {
                if let Some(asr_mode) = preset.reusable_asr().filter(|_| can_reuse_key) {
                    let asr_has = state
                        .pipeline
                        .resolve_credentials(asr_mode, None, true)
                        .has_primary;
                    let mut reuse = cfg.reuse_asr_key;
                    let short = asr_mode.short_title();
                    let lbl = if asr_has {
                        ui_text_fmt("复用已保存的 {0} 语音识别 Key（已检测到）", &[&short])
                    } else {
                        ui_text_fmt("复用已保存的 {0} 语音识别 Key（暂未配置）", &[&short])
                    };
                    if checkbox_row(ui, theme, &mut reuse, &lbl, false).changed() {
                        state.update_rewrite_config(&pid, |c| c.reuse_asr_key = reuse);
                    }
                }

                if !reuses_key {
                    if cfg.credential_mode == CredentialStorageMode::Environment {
                        ui.label(
                            RichText::new(ui_text("API Key 环境变量名"))
                                .font(theme.font(TypeScale::Note))
                                .color(theme.ink_secondary),
                        );
                        let mut env_name = cfg.api_key_env_var.clone();
                        if styled_text_edit(ui, theme, &mut env_name, &preset.env_var, false, iw, None).changed() {
                            state.update_rewrite_config(&pid, |c| c.api_key_env_var = env_name);
                        }
                    } else {
                        let placeholder = if has_own_key {
                            ui_text("已保存，输入可替换")
                        } else {
                            ui_text_fmt("粘贴 {0} API Key", &[&preset.localized_short_title()])
                        };
                        let mut do_save = false;
                        let mut do_clear = false;
                        secret_input_row(
                            ui,
                            theme,
                            "API Key",
                            &placeholder,
                            has_own_key,
                            &mut state.llm_key_draft,
                            iw,
                            &mut do_save,
                            &mut do_clear,
                        );
                        if do_save {
                            let val = state.llm_key_draft.clone();
                            if state.save_llm_secret(&val, &pid) {
                                state.llm_key_draft.clear();
                            }
                        } else if do_clear {
                            state.llm_key_draft.clear();
                            state.clear_llm_secret(&pid);
                        }
                    }
                }
            }

            if pid == "custom" {
                ui.label(
                    RichText::new(ui_text("Chat Completions 接口地址"))
                        .font(theme.font(TypeScale::Note))
                        .color(theme.ink_secondary),
                );
                let mut ep = cfg.endpoint.clone();
                if styled_text_edit(ui, theme, &mut ep, "https://...", false, iw, None).changed() {
                    state.update_rewrite_config(&pid, |c| c.endpoint = ep);
                }
            }

            disclosure_header(
                ui,
                theme,
                &mut state.rewrite_show_advanced,
                &ui_text("高级参数"),
            );
            if state.rewrite_show_advanced {
                if !is_local && !reuses_key {
                    if let Some(storage) = credential_storage_row(ui, theme, cfg.credential_mode, iw) {
                        state.llm_key_draft.clear();
                        state.update_rewrite_config(&pid, |c| c.credential_mode = storage);
                        state.refresh_llm_secret_presence(&pid);
                    }
                }
                if pid != "custom" {
                    ui.label(
                        RichText::new(ui_text("Chat Completions 接口地址"))
                            .font(theme.font(TypeScale::Note))
                            .color(theme.ink_secondary),
                    );
                    let mut ep = cfg.endpoint.clone();
                    if styled_text_edit(ui, theme, &mut ep, &preset.endpoint, false, iw, None).changed() {
                        state.update_rewrite_config(&pid, |c| c.endpoint = ep);
                    }
                }
                ui.label(
                    RichText::new(ui_text("额外请求体 JSON（可选，例如 {\"top_p\": 0.9}）"))
                        .font(theme.font(TypeScale::Note))
                        .color(theme.ink_secondary),
                );
                let mut extra = cfg.extra_body_json.clone();
                if styled_text_edit(ui, theme, &mut extra, "{\"top_p\": 0.9}", false, iw, None).changed() {
                    state.update_rewrite_config(&pid, |c| c.extra_body_json = extra);
                }
                let mut disable_think = cfg.disable_thinking;
                if checkbox_row(
                    ui,
                    theme,
                    &mut disable_think,
                    &ui_text("关闭深度思考（推荐，响应更快）"),
                    false,
                )
                .changed()
                {
                    state.update_rewrite_config(&pid, |c| c.disable_thinking = disable_think);
                }
                if secondary_button(ui, theme, &ui_text("恢复当前预设默认"), None).clicked() {
                    let def = preset.default_config();
                    state.update_rewrite_config(&pid, |c| *c = def);
                }
            }

            if !active {
                // Local servers are detected after switching, so they can be chosen before a model is known.
                let note = ui_text_fmt(
                    "保存密钥后可切换，现在仍使用{0}",
                    &[&state.settings.active_rewrite_preset().localized_short_title()],
                );
                let name = preset.localized_short_title();
                if switch_button(ui, theme, &name, is_configured || preset.is_local, &note) {
                    state.select_rewrite_preset(&pid);
                    state.view_rewrite_preset(None);
                }
                return;
            }

            // Test connection
            ui.horizontal_wrapped(|ui| {
                let lbl = ui_text(if state.is_testing_rewrite {
                    "试跑中…"
                } else {
                    "测试连接"
                });
                if primary_button_enabled(
                    ui,
                    theme,
                    &lbl,
                    None,
                    !state.is_testing_rewrite && is_configured,
                )
                .clicked()
                {
                    state.test_rewrite_connection();
                }
                if let Some(ref outcome) = state.rewrite_test_outcome {
                    let txt = if outcome.ok {
                        if outcome.model.is_empty() {
                            ui_text_fmt("成功 · {0} ms", &[&outcome.latency_ms.to_string()])
                        } else {
                            ui_text_fmt(
                                "成功 · {0} · {1} ms",
                                &[&outcome.model, &outcome.latency_ms.to_string()],
                            )
                        }
                    } else {
                        outcome.error_message.clone().unwrap_or_else(|| ui_text("测试失败"))
                    };
                    let color = if !outcome.ok {
                        theme.danger
                    } else if outcome.quality_note.is_some() {
                        theme.warning
                    } else {
                        theme.ready()
                    };
                    ui.label(
                        RichText::new(txt)
                            .font(theme.font_bold(TypeScale::Caption))
                            .color(color),
                    );
                }
            });

            if let Some(ref outcome) = state.rewrite_test_outcome {
                if outcome.ok {
                    let clean_pass = outcome.quality_note.is_none();
                    Frame::new()
                        .fill(if clean_pass {
                            with_alpha(theme.ready_soft(), 0.65)
                        } else {
                            theme.surface
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if clean_pass {
                                theme.ready_border()
                            } else {
                                theme.border
                            },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width((iw - 20.0).max(160.0));
                            ui.spacing_mut().item_spacing.y = 6.0;
                            let meta_txt = if outcome.tone_style == RewriteToneStyle::None {
                                outcome.intensity.title()
                            } else {
                                format!(
                                    "{} · {}",
                                    outcome.intensity.title(),
                                    outcome.tone_style.short_title()
                                )
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                if clean_pass {
                                    ui.label(
                                        RichText::new(ui_text_fmt(
                                            "最近试跑通过 · {0} ms",
                                            &[&outcome.latency_ms.to_string()],
                                        ))
                                        .font(theme.font_bold(TypeScale::Caption))
                                        .color(theme.ready()),
                                    );
                                } else if let Some(ref note) = outcome.quality_note {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(ui_text_fmt(
                                                "连接成功，但结果会被退回规则版（{0}）",
                                                &[note],
                                            ))
                                            .font(theme.font_bold(TypeScale::Caption))
                                            .color(theme.warning),
                                        )
                                        .wrap(),
                                    );
                                }
                                pill_tag(
                                    ui,
                                    theme,
                                    &meta_txt,
                                    theme.ink_tertiary,
                                    theme.surface,
                                    theme.border,
                                    None,
                                );
                            });
                            if outcome.thinking_detected {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(ui_text(
                                            "提示：检测到模型仍返回了思考内容，建议在高级参数中核对关思考字段。",
                                        ))
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.warning),
                                    )
                                    .wrap(),
                                );
                            }
                            if outcome.thinking_patch_dropped {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(ui_text(
                                            "提示：该接口拒绝了默认关思考参数，已自动去掉并记住。",
                                        ))
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.ink_secondary),
                                    )
                                    .wrap(),
                                );
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(ui_text_fmt("示例原文：{0}", &[&outcome.sample_input]))
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.ink_tertiary),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(ui_text_fmt("润色结果：{0}", &[&outcome.sample_output]))
                                        .font(theme.font(TypeScale::Note))
                                        .color(theme.ink),
                                )
                                .wrap(),
                            );
                        });
                }
            }
    });
}
