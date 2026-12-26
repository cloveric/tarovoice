use egui::{vec2, Frame, Margin, ScrollArea, Ui, Vec2};
use qingyu_core::{
    default_private_apps, is_bundle_identifier, normalize_private_app_entry,
    private_app_display_order, ui_text, ui_text_fmt, CommitStyle,
};
use qingyu_platform::MicPermissionStatus;

use crate::icons::Icon;
use crate::state::{mic_permission_label, AppState, UpdateDownloadState, APP_VERSION};
use crate::theme::Theme;
use crate::widgets::{
    fold_body, fold_row, line_row, page_title_bar, part_title, primary_button, removable_chip, row_divider, secondary_button,
    secondary_button_width, section_card, status_label, status_label_width, styled_button, styled_text_edit, switch_row, ButtonStyle, HintExt,
    PAGE_MARGIN,
};

const BUTTON_H: f32 = 32.0;

pub fn title_bar(ui: &mut Ui, theme: &Theme, _state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("权限与隐私"), |_| {});
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ScrollArea::vertical().id_salt("permissions_scroll").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { top: 8, ..PAGE_MARGIN }).show(ui, |ui| {
            let w = ui.available_width().max(560.0);
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 14.0;

            part_title(ui, theme, None, &ui_text("权限"), "", |_| {});
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                microphone_row(ui, theme, state);
                row_divider(ui, theme);
                insertion_row(ui, theme, state);
            });

            ui.add_space(6.0);
            part_title(ui, theme, None, &ui_text("隐私与数据"), "", |_| {});
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                private_apps(ui, theme, state);
                row_divider(ui, theme);
                let open = ui_text("打开文件夹");
                let size = vec2(secondary_button_width(ui, theme, &open), BUTTON_H);
                let mut clicked = false;
                line_row(ui, theme, Icon::Folder, &ui_text("本机数据"), &ui_text("词库、设置和历史只存在这台电脑上"), size, |ui| {
                    clicked = secondary_button(ui, theme, &open, None).clicked();
                })
                .hint(&format!("{}\n{}", state.data_directory.display(), ui_text("词库、联想、设置和历史记录保存在本机独立目录，API 密钥不写入配置文件。")));
                if clicked {
                    state.open_data_folder();
                }
            });

            ui.add_space(6.0);
            part_title(ui, theme, None, &ui_text("版本与更新"), "", |_| {});
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                version_row(ui, theme, state);
                row_divider(ui, theme);
                let updates = &mut state.ui_preferences.automatically_check_for_updates;
                if switch_row(ui, theme, "auto_updates", Icon::Refresh, &ui_text("自动检查 GitHub 新版本"), "", updates) {
                    state.persist_ui_preferences();
                }
                row_divider(ui, theme);
                let mut autostart = state.app_autostart_enabled;
                if switch_row(ui, theme, "app_autostart_sw", Icon::Power, &ui_text("开机自启"), &ui_text("登录 Windows 后在托盘里等着"), &mut autostart) {
                    state.set_autostart(autostart);
                }
                row_divider(ui, theme);
                let star = ui_text("在 GitHub 加星");
                let size = vec2(secondary_button_width(ui, theme, &star), BUTTON_H);
                line_row(ui, theme, Icon::Star, &ui_text("喜欢清语？"), "", size, |ui| {
                    if secondary_button(ui, theme, &star, None).clicked() {
                        crate::invitation::open_repository(state);
                    }
                });
            });
        });
    });
}

/// Granted needs no button. Otherwise the way to grant it.
fn microphone_row(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let granted = state.mic_permission == MicPermissionStatus::Granted;
    let ok = granted && state.has_input_device;
    let note = ui_text(if state.has_input_device { "只在你开始听写后录音" } else { "未检测到可用麦克风输入设备，请检查系统音频设置。" });
    let status = mic_permission_label(state.mic_permission);
    let open = ui_text("打开系统设置");
    let mut size = vec2(status_label_width(ui, theme, &status), BUTTON_H);
    if !ok {
        size.x += secondary_button_width(ui, theme, &open) + 12.0;
    }
    let mut clicked = false;
    line_row(ui, theme, Icon::Mic, &ui_text("麦克风"), &note, size, |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if !ok {
            clicked = secondary_button(ui, theme, &open, None).clicked();
        }
        status_label(ui, theme, &status, granted);
    })
    .hint(&ui_text("仅在你开始听写后录音。识别成功后删除录音，失败时暂存以便重试。"));
    if clicked {
        state.open_mic_settings();
    }
}

fn insertion_row(ui: &mut Ui, theme: &Theme, state: &AppState) {
    // Automatic insertion always checks the target; confirming by hand only does when asked to.
    let on = state.settings.commit_style == CommitStyle::DirectWithUndo || state.settings.guard_focus_change;
    let status = ui_text(if on { "已启用" } else { "已关闭" });
    let size = vec2(status_label_width(ui, theme, &status), BUTTON_H);
    line_row(ui, theme, Icon::Shield, &ui_text("自动输入与焦点保护"), &ui_text("密码框和管理员权限的窗口只复制"), size, |ui| {
        if on {
            status_label(ui, theme, &status, true);
        } else {
            ui.label(egui::RichText::new(&status).font(theme.font(crate::theme::TypeScale::Action)).color(theme.ink_secondary));
        }
    })
    .hint(&ui_text("发出粘贴请求后，若目标窗口未收到文字，可在浮窗点「复制」后手动粘贴。密码框或管理员权限窗口只复制。"));
}

fn version_row(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let tag = state.available_release.as_ref().map(|r| r.tag_name.clone());
    let ready = state.update_state.is_ready();
    let active = state.update_state.is_active();
    let update = if ready {
        Some(ui_text("立即重启安装"))
    } else if active {
        Some(match state.update_state {
            UpdateDownloadState::Downloading { downloaded, total } if total > 0 => {
                let percent = ((downloaded as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u64;
                ui_text_fmt("更新中 {0}%", &[&percent.to_string()])
            }
            _ => ui_text("正在准备安装并重启…"),
        })
    } else {
        tag.is_some().then(|| ui_text("立即更新"))
    };
    let check = (!ready && !active).then(|| ui_text(if state.checking_updates { "检查中…" } else { "检查更新" }));
    let widths: Vec<f32> = [&update, &check].into_iter().flatten().map(|text| secondary_button_width(ui, theme, text)).collect();
    let size = Vec2::new(widths.iter().sum::<f32>() + 8.0 * (widths.len() as f32 - 1.0), BUTTON_H);
    let note = tag.map(|tag| ui_text_fmt("发现新版本 {0}", &[&tag])).unwrap_or_default();
    let (mut show, mut look) = (false, false);
    line_row(ui, theme, Icon::Download, &ui_text_fmt("清语 {0}", &[&format!("v{APP_VERSION}")]), &note, size, |ui| {
        if let Some(text) = &check {
            look = styled_button(ui, theme, text, None, None, ButtonStyle::secondary(theme), !state.checking_updates).clicked();
        }
        if let Some(text) = &update {
            show = primary_button(ui, theme, text, None).clicked();
        }
    });
    if show {
        state.show_update_dialog = true;
    } else if look {
        state.check_updates(true);
    }
}

fn private_apps(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    // The macOS defaults never match here. Bundle identifiers the user added stay in the background.
    let defaults = default_private_apps();
    let apps = &state.settings.private_app_bundle_ids;
    let shown: Vec<usize> =
        private_app_display_order(apps).into_iter().filter(|&i| !(is_bundle_identifier(&apps[i]) && defaults.contains(&apps[i]))).collect();
    let open = state.private_apps_open;
    if fold_row(ui, theme, Icon::Lock, &ui_text("隐私应用"), Some(shown.len()), &ui_text("只用本机识别，不记历史"), open) {
        state.private_apps_open = !open;
    }
    if !open {
        return;
    }
    fold_body(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        let mut removed = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 7.0);
            for i in shown {
                let app = &state.settings.private_app_bundle_ids[i];
                if removable_chip(ui, theme, Icon::Lock, app, is_bundle_identifier(app)) {
                    removed = Some(i);
                }
            }
        });
        if let Some(i) = removed {
            state.settings.private_app_bundle_ids.remove(i);
            state.persist_settings();
        }
        ui.horizontal(|ui| {
            let field = styled_text_edit(ui, theme, &mut state.new_private_app_draft, &ui_text("添加进程名（如 keepass.exe）"), false, 260.0, None);
            let can_add = !state.new_private_app_draft.trim().is_empty();
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && can_add;
            if styled_button(ui, theme, &ui_text("添加"), None, None, ButtonStyle::secondary(theme), can_add).clicked() || entered {
                if let Some(next) = normalize_private_app_entry(&state.new_private_app_draft) {
                    if !state.settings.is_private_app(&next) {
                        state.settings.private_app_bundle_ids.push(next);
                        state.persist_settings();
                    }
                }
                state.new_private_app_draft.clear();
            }
            // Brings back what was removed and keeps what was added.
            if styled_button(ui, theme, &ui_text("恢复默认"), None, None, ButtonStyle::ghost(theme), true).clicked() {
                for app in default_private_apps() {
                    if !state.settings.private_app_bundle_ids.contains(&app) {
                        state.settings.private_app_bundle_ids.push(app);
                    }
                }
                state.persist_settings();
            }
        });
    });
}
