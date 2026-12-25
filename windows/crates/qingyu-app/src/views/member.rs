//! The owner's account: signing in, what is shared, and the devices. Nothing is sold here.

use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use egui::{
    pos2, vec2, Align, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Frame, Id, Image, Key, Label, Layout, Margin,
    Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
};
use qingyu_core::{
    current_interface_language, ui_text, ui_text_fmt, CloudDevice, CloudMember, CloudMembership, CloudMembershipSource,
    InterfaceLanguage, SharedClip, SignInProvider, Visitor,
};
use qingyu_platform::open_url;

use crate::icons::{draw_icon, paint_spinner, Icon};
use crate::member::{KeyStep, MemberPhase, MemberProblem, MemberView, RecoveryCheck};
use crate::state::AppState;
use crate::theme::{Theme, TypeScale};
use crate::widgets::{
    danger_button, elided_line, hairline_divider, icon_button, page_subtitle, page_title_bar, secondary_button,
    secondary_button_width, section_card, setting_switch, split_row, styled_button, styled_text_edit, wrapped_height,
    ButtonStyle, HintExt,
    PAGE_MARGIN,
};

pub fn title_bar(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let view = state.member.view();
    page_title_bar(ui, theme, &ui_text("会员与同步"), |ui| {
        if view.phase == MemberPhase::SignedIn && view.key_step.is_none() {
            let title = ui_text(if view.syncing { "正在同步…" } else { "立即同步" });
            if styled_button(ui, theme, &title, None, None, ButtonStyle::secondary(theme), !view.syncing).clicked() {
                state.member.refresh();
            }
        }
    });
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    state.member.page_is_open();
    let view = state.member.view();
    ScrollArea::vertical().id_salt("member_scroll").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
            let w = ui.available_width().max(560.0);
            ui.set_width(w);
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 18.0;

            page_subtitle(ui, theme, &ui_text("手机和电脑用同一份词库，在一台设备上复制，到另一台就能粘贴。"));
            if let Some(problem) = &view.problem {
                notice(ui, theme, &problem_text(problem, &view.phase));
            }
            match view.phase {
                MemberPhase::SignedOut | MemberPhase::SigningIn => signed_out(ui, theme, state, view.phase == MemberPhase::SigningIn),
                MemberPhase::SignedIn => signed_in(ui, theme, state, &view),
            }
        });
    });
}

fn problem_text(problem: &MemberProblem, phase: &MemberPhase) -> String {
    match problem {
        MemberProblem::Offline if *phase == MemberPhase::SignedOut => ui_text("现在连不上同步服务，请稍后再登录。"),
        MemberProblem::Offline => ui_text("现在连不上同步服务，连上后会自动继续。听写和本机词库不受影响。"),
        MemberProblem::Outdated => ui_text("和手机的安全校验没有通过，请再试一次。如果一直这样，请更新手机版和电脑版。"),
        MemberProblem::SignInFailed => ui_text("没有登录成功，请再试一次。"),
        MemberProblem::SignedOutElsewhere => ui_text("这台电脑已被移出账号。词库仍在本机，需要同步请重新登录。"),
        MemberProblem::NoCredentials => ui_text("Windows 凭据管理器里的登录信息读不到或存不进去，请重新登录。"),
        MemberProblem::Unreadable => ui_text("本机词库文件读不出来，已暂停同步，避免影响其他设备。"),
        MemberProblem::NotSaved => ui_text("同步来的词没能写入磁盘，请检查剩余空间。"),
        MemberProblem::Other(detail) => ui_text_fmt("同步遇到问题：{0}", &[detail]),
    }
}

fn notice(ui: &mut Ui, theme: &Theme, text: &str) {
    Frame::new().fill(theme.warning_soft).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            draw_icon(ui, Icon::AlertTriangle, 17.0, theme.warning);
            wrapped(ui, theme, text, TypeScale::Action, theme.ink);
        });
    });
}

fn wrapped(ui: &mut Ui, theme: &Theme, text: &str, scale: TypeScale, color: Color32) {
    ui.add(Label::new(RichText::new(text).font(theme.font(scale)).color(color)).wrap());
}

fn bold(ui: &mut Ui, theme: &Theme, text: &str, scale: TypeScale) {
    ui.add(Label::new(RichText::new(text).font(theme.font_bold(scale)).color(theme.ink)).wrap());
}

fn main_button(ui: &mut Ui, theme: &Theme, text: &str) -> bool {
    styled_button(ui, theme, text, None, None, main_style(theme), true).clicked()
}

fn main_style(theme: &Theme) -> ButtonStyle {
    ButtonStyle { radius: 10, pad_x: 20.0, min_width: 84.0, min_height: 36.0, scale: TypeScale::Body, ..ButtonStyle::primary(theme) }
}

// MARK: Signed out

fn signed_out(ui: &mut Ui, theme: &Theme, state: &mut AppState, signing_in: bool) {
    section_card(ui, theme, 24, |ui| {
        ui.spacing_mut().item_spacing.y = 20.0;
        heading(ui, theme, &ui_text("登录 TaroBird 会员"), &ui_text("会员在手机版清语里开通，电脑登录后自动继承，不用再买。"));
        if signing_in {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.set_min_height(40.0);
                spinner(ui, theme);
                ui.label(RichText::new(ui_text("请在浏览器里完成登录…")).font(theme.font(TypeScale::Body)).color(theme.ink));
                if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
                    state.member.cancel_sign_in();
                }
            });
        } else {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (provider, title) in [(SignInProvider::Apple, "用 Apple 登录"), (SignInProvider::Google, "用 Google 登录")] {
                        if provider_button(ui, theme, provider, &ui_text(title)) {
                            state.member.sign_in(provider, open_url);
                        }
                    }
                });
                wrapped(ui, theme, &ui_text("手机上用哪一种登录，这里就选哪一种。"), TypeScale::Caption, theme.ink_tertiary);
            });
        }
        hairline_divider(ui, theme.border);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            for (icon, title, text) in [
                (Icon::Lexicon, "词库和联想", "在哪台设备上教过的词，其他设备都会。"),
                (Icon::Copy, "剪贴板", "手机上复制，电脑上直接粘贴，反过来也一样。由你决定开不开。"),
                (Icon::Lock, "只有你的设备能看", "内容先在本机加密再上传，服务器读不出来。"),
            ] {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    draw_icon(ui, icon, 20.0, theme.accent);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        bold(ui, theme, &ui_text(title), TypeScale::Body);
                        wrapped(ui, theme, &ui_text(text), TypeScale::Action, theme.ink_secondary);
                    });
                });
            }
        });
        wrapped(ui, theme, &ui_text("不登录也能正常使用：听写、润色、本机词库都不受影响。"), TypeScale::Caption, theme.ink_tertiary);
    });
}

fn heading(ui: &mut Ui, theme: &Theme, title: &str, note: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        bold(ui, theme, title, TypeScale::Heading);
        wrapped(ui, theme, note, TypeScale::Body, theme.ink_secondary);
    });
}

fn spinner(ui: &mut Ui, theme: &Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    paint_spinner(ui.painter(), rect, theme.ink_secondary, ui.input(|i| i.time));
    ui.ctx().request_repaint_after(Duration::from_millis(80));
}

/// Black on light, white on dark, the way both companies want it.
fn provider_button(ui: &mut Ui, theme: &Theme, provider: SignInProvider, title: &str) -> bool {
    const MARK: f32 = 18.0;
    const GAP: f32 = 9.0;
    let black = provider == SignInProvider::Apple && !theme.dark;
    let (fill, hovered, ink) = if black {
        (Color32::BLACK, Color32::from_gray(48), Color32::WHITE)
    } else {
        (Color32::WHITE, Color32::from_gray(240), Color32::from_gray(31))
    };
    let text = ui.painter().layout_no_wrap(title.into(), theme.font_bold(TypeScale::Body), ink);
    let width = MARK + GAP + text.size().x;
    let (rect, response) = ui.allocate_exact_size(vec2((width + 36.0).max(172.0), 40.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    let edge = if provider == SignInProvider::Google { theme.border } else { Color32::TRANSPARENT };
    let fill = if response.hovered() { hovered } else { fill };
    ui.painter().rect(rect, CornerRadius::same(10), fill, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    let left = rect.center().x - width / 2.0;
    if let Some(mark) = mark(ui, provider, MARK) {
        // The leaf makes the apple look too low.
        let up = if provider == SignInProvider::Apple { 1.0 } else { 0.0 };
        let place = Rect::from_center_size(pos2(left + MARK / 2.0, rect.center().y - up), vec2(MARK, MARK));
        let tint = if provider == SignInProvider::Apple { ink } else { Color32::WHITE };
        Image::new(&mark).tint(tint).paint_at(ui, place);
    }
    ui.painter().galley(pos2(left + MARK + GAP, rect.center().y - text.size().y / 2.0), text, ink);
    response.clicked()
}

/// The companies' own marks, in as many pixels as the screen shows.
fn mark(ui: &Ui, provider: SignInProvider, size: f32) -> Option<TextureHandle> {
    let pixels = (size * ui.ctx().pixels_per_point()).round() as u32;
    let id = Id::new(("member_mark", provider.as_str(), pixels));
    if let Some(known) = ui.data(|data| data.get_temp(id)) {
        return Some(known);
    }
    let file: &[u8] = match provider {
        SignInProvider::Apple => include_bytes!("../../../../assets/icons/apple.png"),
        SignInProvider::Google => include_bytes!("../../../../assets/icons/google.png"),
    };
    let mark = image::load_from_memory(file).ok()?.resize(pixels, pixels, image::imageops::FilterType::Lanczos3).to_rgba8();
    let mark = ColorImage::from_rgba_unmultiplied([mark.width() as usize, mark.height() as usize], &mark);
    let mark = ui.ctx().load_texture(provider.as_str(), mark, TextureOptions::LINEAR);
    ui.data_mut(|data| data.insert_temp(id, mark.clone()));
    Some(mark)
}

// MARK: Getting the key

/// Signed in, and the words are still locked for this computer.
fn key_card(ui: &mut Ui, theme: &Theme, state: &mut AppState, step: &KeyStep, recovery: Option<RecoveryCheck>) {
    let hint = match step {
        KeyStep::Idle => ui_text("你的词库是加密的，要由手机把钥匙交给这台电脑。"),
        KeyStep::Asking => ui_text("在手机上打开清语，两边会出现同样的 6 位数字。"),
        KeyStep::Digits { on: Some(device), .. } => ui_text_fmt("「{0}」上也是这 6 位数字，就在那边点「允许」。不一样就点「不是我」。", &[device]),
        KeyStep::Digits { .. } => ui_text("手机上也是这 6 位数字，就点「允许」。不一样就点「不是我」。"),
        KeyStep::NobodyHasOne => ui_text("这个账号还没有在手机上用过。先在手机上打开清语，用同一个账号登录。"),
    };
    section_card(ui, theme, 24, |ui| {
        ui.spacing_mut().item_spacing.y = 16.0;
        heading(ui, theme, &ui_text("还差一步：在手机上点「允许」"), &hint);
        match step {
            KeyStep::Digits { digits, .. } => large(ui, theme, digits),
            KeyStep::Asking | KeyStep::NobodyHasOne => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    spinner(ui, theme);
                    wrapped(ui, theme, &ui_text("正在等手机…"), TypeScale::Action, theme.ink_tertiary);
                });
            }
            KeyStep::Idle => {
                if main_button(ui, theme, &ui_text("向手机请求")) {
                    state.member.ask_for_key();
                }
            }
        }
        if *step != KeyStep::NobodyHasOne {
            recovery_code(ui, theme, state, recovery);
        }
    });
}

fn large(ui: &mut Ui, theme: &Theme, digits: &str) {
    let digits = format!("{} {}", &digits[..3], &digits[3..]);
    Frame::new().fill(theme.surface_subtle).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(24, 12)).show(ui, |ui| {
        let font = FontId::new(40.0, theme.font_bold(TypeScale::Title).family);
        ui.add(Label::new(RichText::new(digits).font(font).color(theme.ink)).extend());
    });
}

/// Another device of the owner, or of somebody who should not be there.
fn visitor_card(ui: &mut Ui, theme: &Theme, state: &mut AppState, visitor: &Visitor) {
    section_card(ui, theme, 24, |ui| {
        ui.spacing_mut().item_spacing.y = 16.0;
        let note = "那台设备上也是这 6 位数字，才点「允许」。它就能看到你的词库和同步的剪贴板。";
        heading(ui, theme, &ui_text_fmt("「{0}」想加入你的账号", &[&visitor.name]), &ui_text(note));
        large(ui, theme, &visitor.digits);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if main_button(ui, theme, &ui_text("允许")) {
                state.member.answer_visitor(visitor, true);
            }
            let style = ButtonStyle { min_height: 36.0, ..ButtonStyle::secondary(theme) };
            if styled_button(ui, theme, &ui_text("不是我"), None, None, style, true).clicked() {
                state.member.answer_visitor(visitor, false);
            }
        });
    });
}

fn recovery_code(ui: &mut Ui, theme: &Theme, state: &mut AppState, check: Option<RecoveryCheck>) {
    let Some(code) = &mut state.recovery_code else {
        let link = RichText::new(ui_text("手机不在身边？用恢复码")).font(theme.font(TypeScale::Action)).color(theme.accent);
        if ui.add(Label::new(link).selectable(false).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            state.recovery_code = Some(String::new());
        }
        return;
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let width = 420.0;
            let field = styled_text_edit(ui, theme, code, "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX", false, width, None);
            let ready = !code.trim().is_empty() && check != Some(RecoveryCheck::Checking);
            let button = styled_button(ui, theme, &ui_text("确定"), None, None, ButtonStyle::secondary(theme), ready);
            if ready && (button.clicked() || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                state.member.use_recovery_code(code);
            }
        });
        let (note, color) = match check {
            Some(RecoveryCheck::WrongCode) => ("恢复码不对，请核对后再输入。", theme.warning),
            Some(RecoveryCheck::Offline) => ("现在连不上同步服务，请稍后再试。", theme.warning),
            _ => ("开通时手机上显示过的 28 位代码。", theme.ink_tertiary),
        };
        wrapped(ui, theme, &ui_text(note), TypeScale::Caption, color);
    });
}

// MARK: Signed in

fn signed_in(ui: &mut Ui, theme: &Theme, state: &mut AppState, view: &MemberView) {
    if let Some(visitor) = &view.visitor {
        visitor_card(ui, theme, state, visitor);
    }
    if let Some(count) = view.deleted_words {
        deleted_words(ui, theme, state, count);
    }
    membership(ui, theme, state, view);
    if let Some(step) = &view.key_step {
        if view.is_active() {
            key_card(ui, theme, state, step, view.recovery);
        }
    } else {
        state.recovery_code = None;
        switches(ui, theme, state);
        if state.settings.sync_clipboard && !view.clips.is_empty() {
            recent_clips(ui, theme, state, &view.clips);
        }
    }
    if let Some(member) = &view.member {
        devices(ui, theme, state, &member.devices);
    }
}

fn deleted_words(ui: &mut Ui, theme: &Theme, state: &mut AppState, count: usize) {
    section_card(ui, theme, 16, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        ui.horizontal(|ui| {
            draw_icon(ui, Icon::HelpCircle, 18.0, theme.ink);
            bold(ui, theme, &ui_text_fmt("这台电脑少了 {0} 个词", &[&count.to_string()]), TypeScale::Section);
        });
        wrapped(ui, theme, &ui_text("为了避免误删，同步已暂停。这些词是你要删掉的吗？"), TypeScale::Action, theme.ink_secondary);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if main_button(ui, theme, &ui_text("不是，取回来")) {
                state.member.answer_deleted_words(false);
            }
            let style = ButtonStyle { min_height: 36.0, ..ButtonStyle::secondary(theme) };
            if styled_button(ui, theme, &ui_text("是，所有设备都删掉"), None, None, style, true).clicked() {
                state.member.answer_deleted_words(true);
            }
        });
    });
}

fn membership(ui: &mut Ui, theme: &Theme, state: &mut AppState, view: &MemberView) {
    let (title, note) = (membership_title(view), membership_note(view));
    let sign_out = ui_text("退出登录");
    let active = view.is_active();
    row_card(ui, theme, |ui| {
        icon_row(
            ui,
            theme,
            if active { (Icon::CheckCircle, theme.success) } else { (Icon::CircleOutline, theme.ink_tertiary) },
            (&title, TypeScale::Section),
            (&note, TypeScale::Action, theme.ink_secondary),
            vec2(secondary_button_width(ui, theme, &sign_out), theme.control_height()),
            |ui| {
                if secondary_button(ui, theme, &sign_out, None).hint(ui_text("词库留在这台电脑上，只是不再同步。")).clicked() {
                    state.member.sign_out();
                }
            },
        );
    });
}

fn row_card(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui)) {
    section_card(ui, theme, 16, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        add(ui);
    });
}

/// An icon, two lines of text, and something of a known size on the right.
fn icon_row(
    ui: &mut Ui,
    theme: &Theme,
    (icon, tint): (Icon, Color32),
    (title, title_scale): (&str, TypeScale),
    (note, note_scale, note_color): (&str, TypeScale, Color32),
    right_size: egui::Vec2,
    right: impl FnOnce(&mut Ui),
) {
    const ICON: f32 = 22.0;
    const GAP: f32 = 14.0;
    split_row(
        ui,
        right_size,
        |ui, w| {
            let w = w - ICON - GAP;
            wrapped_height(ui, title, theme.font_bold(title_scale), w) + 3.0 + wrapped_height(ui, note, theme.font(note_scale), w)
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            draw_icon(ui, icon, ICON, tint);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                bold(ui, theme, title, title_scale);
                wrapped(ui, theme, note, note_scale, note_color);
            });
        },
        right,
    );
}

fn membership_title(view: &MemberView) -> String {
    let Some(member) = &view.member else { return ui_text("正在读取会员状态…") };
    match (member.membership.active, member.membership.until) {
        (false, _) if member.membership.sources.is_empty() => ui_text("还没有会员"),
        (false, _) => ui_text("会员已到期"),
        (true, None) => ui_text("会员有效"),
        (true, Some(until)) => ui_text_fmt("会员有效，到 {0}", &[&date(until)]),
    }
}

fn membership_note(view: &MemberView) -> String {
    let google = view.provider == Some(SignInProvider::Google);
    if let Some(member) = view.member.as_ref().filter(|member| !member.membership.active) {
        let note = ui_text("在手机版清语里开通后，这台电脑会自动继承。本机功能不受影响。");
        if !member.membership.sources.is_empty() {
            return note;
        }
        // Bought with the other one: nothing else on this page would say why it is missing.
        let other = if google { "如果手机上用的是 Apple 登录，请退出后换成 Apple。" } else { "如果手机上用的是 Google 登录，请退出后换成 Google。" };
        return format!("{note}\n{}", ui_text(other));
    }
    if view.key_step.is_some() {
        return ui_text(if google { "已用 Google 登录" } else { "已用 Apple 登录" });
    }
    match view.last_sync {
        None => ui_text("正在同步…"),
        Some(at) => ui_text_fmt("上次同步：{0}", &[&time(at)]),
    }
}

fn in_english() -> bool {
    current_interface_language().resolved() == InterfaceLanguage::En
}

fn date(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format(if in_english() { "%B %-d, %Y" } else { "%Y年%-m月%-d日" }).to_string()
}

fn time(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format(if in_english() { "%-I:%M %p" } else { "%H:%M" }).to_string()
}

fn ago(at: DateTime<Utc>) -> String {
    let minutes = (Utc::now() - at).num_minutes();
    match (minutes, minutes / 60, minutes / 1440) {
        (..=0, ..) => ui_text("刚刚"),
        (_, 0, _) => ui_text_fmt("{0} 分钟前", &[&minutes.to_string()]),
        (_, hours, 0) => ui_text_fmt("{0} 小时前", &[&hours.to_string()]),
        (_, _, 1) => ui_text("昨天"),
        (_, _, days) => ui_text_fmt("{0} 天前", &[&days.to_string()]),
    }
}

fn switches(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let mut changed = false;
    row_card(ui, theme, |ui| {
        let settings = &mut state.settings;
        let mut switch = |ui: &mut Ui, id, title, note, on: &mut bool| changed |= setting_switch(ui, theme, id, &ui_text(title), &ui_text(note), on);
        switch(ui, "member_lexicon", "同步词库和联想", "新教的词、改过的词和删掉的词，在所有设备上保持一致。", &mut settings.sync_lexicon);
        hairline_divider(ui, theme.border);
        switch(
            ui,
            "member_clipboard",
            "同步剪贴板",
            "复制的文字会加密传到你的其他设备。密码管理器和隐私应用里的内容不会传。",
            &mut settings.sync_clipboard,
        );
        if settings.sync_clipboard {
            hairline_divider(ui, theme.border);
            switch(
                ui,
                "member_take",
                "收到后可直接粘贴",
                "其他设备上刚复制的文字，自动放进这台电脑的剪贴板。关闭后只在下面列出。",
                &mut settings.take_remote_clipboard,
            );
        }
    });
    if changed {
        state.persist_settings();
        state.member.settings_changed();
    }
}

fn recent_clips(ui: &mut Ui, theme: &Theme, state: &mut AppState, clips: &[SharedClip]) {
    row_card(ui, theme, |ui| {
        bold(ui, theme, &ui_text("最近复制"), TypeScale::Section);
        ui.spacing_mut().item_spacing.y = 4.0;
        for clip in clips.iter().take(8) {
            ui.horizontal(|ui| {
                let text_w = ui.available_width() - 38.0;
                let row = ui.scope_builder(egui::UiBuilder::new().id_salt(&clip.id).sense(Sense::click()), |ui| {
                    ui.set_width(text_w);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add_space(4.0);
                        let text = clip.text.lines().filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
                        elided_line(ui, &text, theme.font(TypeScale::Body), theme.ink, text_w);
                        let about = format!("{} · {}", clip.from, ago(clip.at));
                        elided_line(ui, &about, theme.font(TypeScale::Caption), theme.ink_tertiary, text_w);
                        ui.add_space(4.0);
                    });
                });
                if row.response.on_hover_cursor(CursorIcon::PointingHand).hint(ui_text("点一下复制")).clicked() {
                    state.member.copy(clip);
                    state.show_banner(ui_text("已复制到剪贴板"), false);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let tooltip = ui_text("从所有设备删除");
                    if icon_button(ui, theme, Icon::X, 26.0, 12.0, theme.ink_tertiary, Color32::TRANSPARENT, false, &tooltip).clicked() {
                        state.member.remove(clip);
                    }
                });
            });
        }
    });
}

fn devices(ui: &mut Ui, theme: &Theme, state: &mut AppState, devices: &[CloudDevice]) {
    let remove = ui_text("移除");
    row_card(ui, theme, |ui| {
        bold(ui, theme, &ui_text("我的设备"), TypeScale::Section);
        for device in devices {
            let icon = match device.platform.as_str() {
                "ios" | "android" => Icon::Phone,
                "windows" => Icon::Monitor,
                _ => Icon::Laptop,
            };
            let asking = !device.is_this && state.removing_device.as_ref() == Some(&device.id);
            let (title, note) = if asking {
                (ui_text_fmt("移除「{0}」？", &[&device.name]), ui_text("它会立刻退出登录，已经同步过去的词仍留在那台设备上。"))
            } else if device.is_this {
                (device.name.clone(), ui_text("这台电脑"))
            } else {
                (device.name.clone(), ui_text_fmt("上次在线：{0}", &[&ago(device.last_seen_at)]))
            };
            let cancel = ui_text("取消");
            let mut right = vec2(0.0, theme.control_height());
            if !device.is_this {
                right.x = secondary_button_width(ui, theme, &remove);
            }
            if asking {
                right.x += 8.0 + secondary_button_width(ui, theme, &cancel);
            }
            icon_row(
                ui,
                theme,
                (icon, theme.ink_secondary),
                (&title, TypeScale::Body),
                (&note, TypeScale::Caption, theme.ink_tertiary),
                right,
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if asking {
                        if danger_button(ui, theme, &remove, None).clicked() {
                            state.member.remove_device(&device.id);
                            state.removing_device = None;
                        }
                        if secondary_button(ui, theme, &cancel, None).clicked() {
                            state.removing_device = None;
                        }
                    } else if !device.is_this && secondary_button(ui, theme, &remove, None).clicked() {
                        state.removing_device = Some(device.id.clone());
                    }
                },
            );
        }
    });
}

/// Sample accounts for the preview pictures.
pub fn pose(screen: &str) -> MemberView {
    let at = |minutes: i64| Utc::now() - chrono::Duration::minutes(minutes);
    let account = |active: bool| {
        let until = at(if active { -43_200 } else { 2_880 });
        let device = |id: &str, name: &str, platform: &str, minutes| CloudDevice {
            id: id.into(),
            name: name.into(),
            platform: platform.into(),
            last_seen_at: at(minutes),
            is_this: id == "1",
        };
        CloudMember {
            account_id: "demo".into(),
            key_id: None,
            membership: CloudMembership {
                active,
                readable: true,
                until: Some(until),
                sources: vec![CloudMembershipSource { source: "apple".into(), until, renews: active, active }],
            },
            devices: vec![
                device("1", "Windows PC", "windows", 0),
                device("2", "iPhone", "ios", 6),
                device("3", "MacBook Pro", "macos", 1200),
            ],
        }
    };
    let clip = |id: &str, text: String, minutes, from: &str| SharedClip { id: id.into(), text, at: at(minutes), from: from.into() };
    let waits = |step, recovery| MemberView {
        phase: MemberPhase::SignedIn,
        provider: Some(SignInProvider::Google),
        key_step: Some(step),
        recovery,
        member: Some(account(true)),
        ..MemberView::default()
    };
    match screen {
        "member_browser" => MemberView { phase: MemberPhase::SigningIn, ..MemberView::default() },
        "member_digits" => waits(KeyStep::Digits { digits: "241257".into(), on: Some("iPhone".into()) }, None),
        "member_asking" => waits(KeyStep::Asking, None),
        "member_recovery" => waits(KeyStep::Idle, Some(RecoveryCheck::WrongCode)),
        "member_no_phone" => waits(KeyStep::NobodyHasOne, None),
        "member_none" => {
            let mut view = waits(KeyStep::Idle, None);
            view.member.as_mut().unwrap().membership = CloudMembership { active: false, readable: false, until: None, sources: Vec::new() };
            view
        }
        "member_signed_in" => MemberView {
            phase: MemberPhase::SignedIn,
            member: Some(account(true)),
            clips: vec![
                clip("1", ui_text("明天下午三点半开产品评审会。"), 0, "iPhone"),
                clip("2", "https://github.com/cloveric/tarovoice".into(), 15, "MacBook Pro"),
            ],
            last_sync: Some(Utc::now()),
            ..MemberView::default()
        },
        "member_visitor" => MemberView {
            phase: MemberPhase::SignedIn,
            member: Some(account(true)),
            last_sync: Some(Utc::now()),
            visitor: Some(Visitor { id: String::new(), name: "iPhone".into(), platform: "ios".into(), digits: "241257".into() }),
            ..MemberView::default()
        },
        "member_ended" => MemberView {
            phase: MemberPhase::SignedIn,
            member: Some(account(false)),
            last_sync: Some(Utc::now()),
            deleted_words: Some(34),
            ..MemberView::default()
        },
        "member_low" => MemberView {
            phase: MemberPhase::SignedIn,
            member: Some(account(true)),
            problem: Some(MemberProblem::Offline),
            last_sync: Some(at(95)),
            ..MemberView::default()
        },
        _ => MemberView::default(),
    }
}
