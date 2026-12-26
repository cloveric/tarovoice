use std::f32::consts::{FRAC_PI_2, PI};

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Image, Layout, Margin,
    Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shadow, Stroke, StrokeKind,
    TextEdit, TextureHandle, Ui, Vec2,
};
use qingyu_core::{
    ui_text, DiffSegment, DiffSegmentKind, EngineLocation, InterfaceLanguage,
};

use crate::icons::{draw_icon, icon_for_location, paint_icon, Icon};
use crate::pearl::{ball, Ball};
use crate::porcelain::{capsule, glow, mark_dot, porcelain, porcelain_combo, porcelain_frame, sheen, tray};
use crate::theme::{lerp_color, with_alpha, Theme, TypeScale};

pub fn card_frame(theme: &Theme, padding: i8) -> Frame {
    Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(Theme::CARD_RADIUS))
        .inner_margin(Margin::same(padding))
}

pub fn section_card<R>(
    ui: &mut Ui,
    theme: &Theme,
    padding: i8,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let contents = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let w = ui.available_width();
            ui.set_width(w);
            ui.set_max_width(w);
            add_contents(ui)
        })
        .inner
    };
    if theme.is_pearl() {
        // As large as with the border of the other palettes.
        porcelain_frame(ui, theme, Theme::CARD_RADIUS, Margin::same(padding + 1), contents)
    } else {
        card_frame(theme, padding).show(ui, contents)
    }
}

/// Height of the window buttons at the top right.
pub const CAPTION_H: f32 = 48.0;
/// The title row of a page, and the line its title is centered on, level with the logo in the sidebar.
const TITLE_ROW_H: f32 = 60.0;
const TITLE_CENTER_Y: f32 = 36.0;
const CAPTION_BUTTON_W: f32 = 46.0;
/// Margins of everything below the title row of a page.
pub const PAGE_MARGIN: Margin = Margin { left: 24, right: 24, top: 0, bottom: 24 };

/// The pinned top row of a page: its title, and the buttons left of the window buttons. The rest of
/// the page scrolls below it, so nothing ever slides under the window buttons.
pub fn page_title_bar(ui: &mut Ui, theme: &Theme, title: &str, actions: impl FnOnce(&mut Ui)) {
    let top = ui.cursor().min;
    let row = Rect::from_min_size(top, vec2(ui.available_width(), TITLE_ROW_H));
    window_drag_area(ui, row, "page_title_bar");

    let inner = Rect::from_min_max(
        pos2(row.left() + PAGE_MARGIN.leftf(), row.top() + 2.0 * TITLE_CENTER_Y - TITLE_ROW_H),
        pos2(row.right() - 3.0 * CAPTION_BUTTON_W - 10.0, row.bottom()),
    );
    let mut side = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("page_title_actions")
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    side.spacing_mut().item_spacing.x = 8.0;
    actions(&mut side);
    let used = side.min_rect().width();
    let title_w = (inner.width() - if used > 0.0 { used + 16.0 } else { 0.0 }).max(60.0);
    let galley = elided_galley(ui.painter(), title, if theme.is_pearl() { theme.font(TypeScale::Title) } else { theme.font_bold(TypeScale::Title) }, theme.ink, title_w);
    let pos = pos2(inner.left(), inner.center().y - galley.size().y * 0.5);
    ui.painter().galley(pos, galley, theme.ink);

    ui.allocate_rect(row, Sense::hover());
    ui.add_space(-ui.spacing().item_spacing.y);
}

/// What a page is for, as the first line below its title.
pub fn page_subtitle(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).font(theme.font(TypeScale::Body)).color(theme.ink_secondary)).wrap());
}

/// Moves the window when `rect` is dragged, and maximizes or restores it on a double click, like a
/// native title bar. Add it before the controls inside it, which then keep their clicks.
pub fn window_drag_area(ui: &Ui, rect: Rect, id_salt: &str) {
    let resp = ui.interact(rect, ui.id().with(id_salt), Sense::click_and_drag());
    if resp.double_clicked_by(egui::PointerButton::Primary) {
        toggle_maximized(ui.ctx());
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized == Some(true))
}

fn toggle_maximized(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized(ctx)));
}

/// Minimize, maximize and close in the top right corner, in place of the native title bar. They
/// stay on top of dialogs, as native ones would.
pub fn window_buttons(ctx: &egui::Context, theme: &Theme) {
    let screen = ctx.screen_rect();
    let size = vec2(CAPTION_BUTTON_W, CAPTION_H);
    egui::Area::new(Id::new("window_buttons"))
        .order(egui::Order::Tooltip)
        .fade_in(false)
        .constrain(false)
        .fixed_pos(pos2(screen.right() - 3.0 * size.x, screen.top()))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                let maximized = is_maximized(ctx);
                let maximize = if maximized { ui_text("还原") } else { ui_text("最大化") };
                for (i, name) in [ui_text("最小化"), maximize, ui_text("关闭")].iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
                    let close = i == 2;
                    let mut ink = theme.ink;
                    if resp.hovered() {
                        let fill = if close {
                            ink = Color32::WHITE;
                            Color32::from_rgb(0xC4, 0x2B, 0x1C)
                        } else {
                            with_alpha(theme.ink, 0.08)
                        };
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
                    }
                    let stroke = Stroke::new(1.0_f32, ink);
                    let p = ui.painter();
                    let c = rect.center().round();
                    let r = 5.0;
                    match i {
                        0 => {
                            p.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], stroke);
                        }
                        1 if maximized => {
                            let front = Rect::from_min_max(pos2(c.x - r, c.y - r + 2.0), pos2(c.x + r - 2.0, c.y + r));
                            p.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Middle);
                            p.line(
                                vec![
                                    pos2(c.x - r + 2.0, c.y - r + 2.0),
                                    pos2(c.x - r + 2.0, c.y - r),
                                    pos2(c.x + r, c.y - r),
                                    pos2(c.x + r, c.y + r - 2.0),
                                    pos2(c.x + r - 2.0, c.y + r - 2.0),
                                ],
                                stroke,
                            );
                        }
                        1 => {
                            let frame = Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r));
                            p.rect_stroke(frame, CornerRadius::same(1), stroke, StrokeKind::Middle);
                        }
                        _ => {
                            p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], stroke);
                            p.line_segment([pos2(c.x - r, c.y + r), pos2(c.x + r, c.y - r)], stroke);
                        }
                    }
                    if resp.clicked() {
                        match i {
                            0 => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                            1 => toggle_maximized(ctx),
                            _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        }
                    }
                    resp.hint(name);
                }
            });
        });
}

pub fn hairline_divider(ui: &mut Ui, color: Color32) {
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let y = rect.center().y.round();
        ui.painter()
            .line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0_f32, color));
    }
}

pub fn vertical_divider(ui: &mut Ui, height: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let x = rect.center().x.round();
        ui.painter()
            .line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0_f32, color));
    }
}

const PILL_ICON: f32 = 12.5;
const PILL_GAP: f32 = 4.0;
const PILL_PAD: Vec2 = vec2(8.0, 3.5);

fn pill_size_for(text: Vec2, has_icon: bool) -> Vec2 {
    let (icon_w, icon_h) = if has_icon { (PILL_ICON + PILL_GAP, PILL_ICON) } else { (0.0, 0.0) };
    vec2(
        PILL_PAD.x * 2.0 + icon_w + text.x,
        (text.y.max(icon_h) + PILL_PAD.y * 2.0).ceil(),
    )
}

/// Size `pill_tag` will take for the same text.
pub fn pill_size(ui: &Ui, theme: &Theme, text: &str, has_icon: bool) -> Vec2 {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme.font(TypeScale::Caption), theme.ink);
    pill_size_for(galley.size(), has_icon)
}

pub fn pill_tag(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
    icon: Option<Icon>,
) -> Response {
    let font = theme.font(TypeScale::Caption);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let icon_sz = if icon.is_some() { PILL_ICON } else { 0.0 };
    let gap = if icon.is_some() { PILL_GAP } else { 0.0 };
    let pad_x = PILL_PAD.x;
    let size = pill_size_for(galley.size(), icon.is_some());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same((rect.height() * 0.5).ceil().min(255.0) as u8);
        p.rect_filled(rect, radius, bg);
        if border != Color32::TRANSPARENT {
            p.rect_stroke(rect, radius, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }
        let mut x = rect.left() + pad_x;
        if let Some(ic) = icon {
            let ic_rect = Rect::from_center_size(pos2(x + icon_sz * 0.5, rect.center().y), vec2(icon_sz, icon_sz));
            paint_icon(p, ic_rect, ic, fg);
            x += icon_sz + gap;
        }
        let ty = rect.center().y - galley.size().y * 0.5;
        p.galley(pos2(x, ty), galley, fg);
    }
    resp
}

pub fn engine_location_badge(ui: &mut Ui, theme: &Theme, loc: EngineLocation, compact: bool) -> Response {
    let (fg, bg) = match loc {
        EngineLocation::Simulated => (theme.ink_tertiary, theme.surface_subtle),
        _ => (theme.place(loc), theme.place_soft(loc)),
    };
    let text = if compact { loc.label() } else { loc.detail_label() };
    pill_tag(ui, theme, &text, fg, bg, Color32::TRANSPARENT, Some(icon_for_location(loc)))
}

pub fn keycap_badge(ui: &mut Ui, theme: &Theme, text: &str, highlighted: bool) -> Response {
    let fg = if highlighted { theme.accent_button_fg } else { theme.ink_secondary };
    let bg = if highlighted { theme.accent_button_bg } else { theme.surface_subtle };
    let border = if highlighted { theme.accent_button_bg } else { theme.border };
    let font = theme.font_bold(TypeScale::Caption);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let w = (galley.size().x + 12.0).max(26.0);
    let h = (galley.size().y + 8.0).max(26.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if theme.is_pearl() && !highlighted {
            p.add(porcelain(p, theme, rect, CornerRadius::same(6)));
        } else {
            p.rect_filled(rect, CornerRadius::same(6), bg);
            p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }
        p.galley(rect.center() - galley.size() * 0.5, galley, fg);
    }
    resp
}

/// Thin chevron for `ComboBox::icon`, instead of egui's solid triangle.
pub fn combo_chevron(ui: &Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, open: bool, _: egui::AboveOrBelow) {
    let icon = if open { Icon::ChevronUp } else { Icon::ChevronDown };
    let rect = Rect::from_center_size(rect.center(), vec2(12.0, 12.0));
    paint_icon(ui.painter(), rect, icon, visuals.fg_stroke.color);
}

pub trait HintExt {
    /// Tooltip for the main window. The HUD, launcher and tray popover are barely larger than a
    /// tooltip, which would cover their own controls because egui draws it inside the same window.
    fn hint(self, text: impl AsRef<str>) -> Self;
}

impl HintExt for Response {
    fn hint(self, text: impl AsRef<str>) -> Self {
        let text = text.as_ref();
        if text.is_empty() || self.ctx.viewport_id() != egui::ViewportId::ROOT {
            self
        } else {
            self.on_hover_text(text)
        }
    }
}

/// Suggested continuation: the text in ink, where it comes from in a smaller tinted label.
pub fn suggestion_chip(ui: &mut Ui, theme: &Theme, text: &str, source: &str, clickable: bool) -> Response {
    const PAD: f32 = 9.0;
    const GAP: f32 = 6.0;
    let p = ui.painter();
    let text = p.layout_no_wrap(text.to_string(), theme.font(TypeScale::Action), theme.ink);
    let source = p.layout_no_wrap(source.to_string(), theme.font(TypeScale::Caption), theme.assoc);
    let size = vec2(
        (PAD * 2.0 + text.size().x + if source.is_empty() { 0.0 } else { GAP + source.size().x }).ceil(),
        (text.size().y + 8.0).max(28.0).round(),
    );
    let (rect, resp) = ui.allocate_exact_size(size, if clickable { Sense::click() } else { Sense::hover() });
    let resp = if clickable { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    if ui.is_rect_visible(rect) {
        let fill = if resp.is_pointer_button_down_on() {
            lerp_color(theme.assoc_soft, theme.assoc, 0.2)
        } else if clickable && resp.hovered() {
            lerp_color(theme.assoc_soft, theme.assoc, 0.12)
        } else {
            theme.assoc_soft
        };
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), fill);
        let cy = rect.center().y;
        let tx = rect.left() + PAD;
        let sx = tx + text.size().x + GAP;
        p.galley(pos2(tx, cy - text.size().y * 0.5), text, theme.ink);
        p.galley(pos2(sx, cy - source.size().y * 0.5), source, theme.assoc);
    }
    resp
}

/// Pill with a leading icon, a label and a `×`. Returns `true` when the `×` was clicked.
///
/// The size is known before anything is painted, so a row of chips wraps inside
/// `horizontal_wrapped` instead of running off the card.
pub fn removable_chip(ui: &mut Ui, theme: &Theme, icon: Icon, label: &str, muted: bool) -> bool {
    const PAD_L: f32 = 9.0;
    const ICON: f32 = 12.0;
    const ICON_GAP: f32 = 5.0;
    const CLOSE: f32 = 22.0;

    let fg = if muted { theme.ink_tertiary } else { theme.ink_secondary };
    let font = theme.font(TypeScale::Caption);
    let max_text = (ui.max_rect().width() - PAD_L - ICON - ICON_GAP - CLOSE - 4.0).max(40.0);
    let mut job = LayoutJob::simple_singleline(label.to_string(), font, fg);
    job.wrap = TextWrapping::truncate_at_width(max_text);
    let galley = ui.painter().layout_job(job);
    let height = (galley.size().y + 9.0).max(26.0).round();
    let width = (PAD_L + ICON + ICON_GAP + galley.size().x + 2.0 + CLOSE).ceil();

    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let close_rect = Rect::from_min_max(pos2(rect.right() - CLOSE, rect.top()), rect.max);
    let close = ui
        .interact(close_rect, ui.id().with(("chip_remove", label)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same((height * 0.5) as u8);
        p.rect_filled(rect, radius, if muted { theme.surface } else { theme.surface_subtle });
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme.border), StrokeKind::Inside);
        let cy = rect.center().y;
        let icon_rect = Rect::from_center_size(pos2(rect.left() + PAD_L + ICON * 0.5, cy), vec2(ICON, ICON));
        paint_icon(p, icon_rect, icon, theme.ink_tertiary);
        let tx = icon_rect.right() + ICON_GAP;
        p.galley(pos2(tx, cy - galley.size().y * 0.5), galley, fg);

        let c = pos2(close_rect.center().x - 1.0, cy);
        if close.hovered() {
            p.circle_filled(c, 8.0, theme.danger_soft);
        }
        let stroke = Stroke::new(1.2_f32, if close.hovered() { theme.danger } else { theme.ink_tertiary });
        let r = 2.8;
        p.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
        p.line_segment([c + vec2(r, -r), c + vec2(-r, r)], stroke);
    }
    close.clicked()
}

/// Visuals of a selectable card (engine, rewrite mode, shortcut): same fill, border and radius
/// everywhere so that selection reads the same on every page.
pub fn choice_card(
    ui: &mut Ui,
    theme: &Theme,
    size: Vec2,
    active: bool,
    id_salt: impl std::hash::Hash,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    const PAD: f32 = 13.0;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(10);
        let fill = if active {
            with_alpha(theme.accent_soft, 0.7)
        } else if resp.hovered() {
            lerp_color(theme.surface, theme.surface_subtle, 0.9)
        } else {
            lerp_color(theme.surface, theme.surface_subtle, 0.5)
        };
        let stroke = if active {
            Stroke::new(1.4_f32, theme.accent_border)
        } else {
            Stroke::new(1.0_f32, if resp.hovered() { theme.border_strong } else { theme.border })
        };
        ui.painter().rect_filled(rect, radius, fill);
        ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    }
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id_salt)
            .max_rect(rect.shrink(PAD))
            .layout(Layout::top_down(Align::LEFT)),
    );
    content.style_mut().interaction.selectable_labels = false;
    content.spacing_mut().item_spacing = vec2(8.0, 5.0);
    add_contents(&mut content);
    resp
}

/// Row of radio-style cards: title and check mark on the first line, description below, all equally
/// tall. Returns the index of the clicked card.
pub fn option_cards(
    ui: &mut Ui,
    theme: &Theme,
    id_salt: &str,
    gap: f32,
    items: &[(String, String, bool)],
) -> Option<usize> {
    let n = items.len().max(1) as f32;
    let card_w = (ui.available_width() - gap * (n - 1.0)) / n;
    let text_w = card_w - 26.0;
    let note_font = theme.font(TypeScale::Note);
    let title_font = theme.font_bold(TypeScale::Body);
    let title_h = wrapped_height(ui, "Ag", title_font.clone(), f32::INFINITY).max(18.0);
    let note_h = items
        .iter()
        .map(|(_, note, _)| wrapped_height(ui, note, note_font.clone(), text_w))
        .fold(0.0_f32, f32::max);
    let card_h = (26.0 + title_h + 5.0 + note_h).ceil().max(68.0);
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, (title, note, active)) in items.iter().enumerate() {
            let resp = choice_card(ui, theme, vec2(card_w, card_h), *active, (id_salt, i), |ui| {
                centered_row(ui, text_w, title_h, |ui| {
                    ui.label(RichText::new(title).font(title_font.clone()).color(theme.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| radio_mark(ui, theme, *active));
                });
                ui.add(egui::Label::new(RichText::new(note).font(note_font.clone()).color(theme.ink_secondary)).wrap());
            });
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// Makes the next `ui.horizontal` start as tall as its tallest button. egui centers each widget in
/// the height the row has so far, so text placed before a taller button would sit too high.
pub fn set_button_row_height(ui: &mut Ui, theme: &Theme, scale: TypeScale, min_height: f32) {
    let text_h = wrapped_height(ui, "Ag", theme.font_bold(scale), f32::INFINITY);
    ui.spacing_mut().interact_size.y = (text_h + 10.0).max(min_height);
}

/// Fixed-size row whose widgets are all centered on the same line, whatever their own height.
pub fn centered_row(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(width, height), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(vec2(width, height));
        ui.set_max_width(width);
        add(ui);
    });
}

/// Text on the left, controls of a known size on the right. The text wraps in the space that is left
/// instead of running underneath the controls, which matters for EN/JA, large text and the smallest
/// window. `left_height` gets the width available to the left side.
pub fn split_row(
    ui: &mut Ui,
    right_size: Vec2,
    left_height: impl FnOnce(&Ui, f32) -> f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    const GAP: f32 = 12.0;
    let width = ui.available_width();
    let left_w = (width - right_size.x - GAP).max(80.0);
    let height = left_height(ui, left_w).max(right_size.y).ceil();
    centered_row(ui, width, height, |ui| {
        centered_row(ui, left_w, height, left);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

pub fn radio_mark(ui: &mut Ui, theme: &Theme, active: bool) {
    let (icon, color) = if active {
        (Icon::CheckCircle, theme.accent)
    } else {
        (Icon::CircleOutline, theme.border_strong)
    };
    draw_icon(ui, icon, 16.0, color);
}

/// Small square `+` / `−` button.
pub fn stepper_button(ui: &mut Ui, theme: &Theme, plus: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), sense);
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if theme.is_pearl() {
            p.add(porcelain(p, theme, rect, CornerRadius::same(7)));
        } else {
            let fill = if enabled && resp.hovered() { theme.surface_subtle } else { theme.surface };
            p.rect_filled(rect, CornerRadius::same(7), fill);
            p.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0_f32, theme.border), StrokeKind::Inside);
        }
        let ink = if enabled { theme.ink_secondary } else { with_alpha(theme.ink_tertiary, 0.45) };
        let stroke = Stroke::new(1.4_f32, ink);
        let c = rect.center();
        p.line_segment([c - vec2(4.5, 0.0), c + vec2(4.5, 0.0)], stroke);
        if plus {
            p.line_segment([c - vec2(0.0, 4.5), c + vec2(0.0, 4.5)], stroke);
        }
    }
    resp
}

pub fn text_width(ui: &Ui, text: &str, font: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x
}

/// Height `text` takes when wrapped to `width`. Used to give cards in one row the same height.
pub fn wrapped_height(ui: &Ui, text: &str, font: egui::FontId, width: f32) -> f32 {
    ui.painter().layout(text.to_string(), font, Color32::WHITE, width).size().y
}

/// What a button is made of. `Plain` is its own colours; the others only exist under the pearl.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonLook {
    Plain,
    /// Lit in the colours of the pearl.
    Lit,
    Porcelain,
}

#[derive(Clone, Copy)]
pub struct ButtonStyle {
    pub look: ButtonLook,
    pub bg: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub fg: Color32,
    pub border: Color32,
    pub radius: u8,
    pub pad_x: f32,
    pub min_height: f32,
    pub min_width: f32,
    pub scale: TypeScale,
    pub bold: bool,
}

impl ButtonStyle {
    pub fn primary(theme: &Theme) -> Self {
        let hover = if theme.dark {
            lerp_color(theme.accent_button_bg, Color32::WHITE, 0.08)
        } else {
            lerp_color(theme.accent_button_bg, Color32::BLACK, 0.12)
        };
        Self {
            look: if theme.is_pearl() { ButtonLook::Lit } else { ButtonLook::Plain },
            bg: theme.accent_button_bg,
            bg_hover: hover,
            bg_active: lerp_color(theme.accent_button_bg, Color32::BLACK, 0.2),
            fg: theme.primary_ink(),
            border: Color32::TRANSPARENT,
            radius: 8,
            pad_x: 13.0,
            min_height: theme.control_height(),
            min_width: 0.0,
            scale: TypeScale::Action,
            bold: true,
        }
    }

    fn key(theme: &Theme) -> ButtonLook {
        if theme.is_pearl() { ButtonLook::Porcelain } else { ButtonLook::Plain }
    }

    pub fn secondary(theme: &Theme) -> Self {
        Self {
            look: Self::key(theme),
            bg: theme.surface,
            bg_hover: theme.surface_subtle,
            bg_active: theme.accent_soft,
            fg: theme.ink,
            border: theme.border,
            radius: 8,
            pad_x: 11.0,
            min_height: theme.control_height(),
            min_width: 0.0,
            scale: TypeScale::Action,
            bold: false,
        }
    }

    pub fn subtle(theme: &Theme) -> Self {
        Self {
            look: Self::key(theme),
            bg: theme.surface_subtle,
            bg_hover: theme.accent_soft,
            bg_active: theme.accent_border,
            fg: theme.ink,
            border: theme.border,
            radius: 8,
            pad_x: 10.0,
            min_height: theme.control_height(),
            min_width: 0.0,
            scale: TypeScale::Action,
            bold: false,
        }
    }

    pub fn accent_soft(theme: &Theme) -> Self {
        Self {
            look: ButtonLook::Plain,
            bg: theme.accent_soft,
            bg_hover: lerp_color(theme.accent_soft, theme.accent, 0.10),
            bg_active: lerp_color(theme.accent_soft, theme.accent, 0.18),
            fg: theme.accent,
            border: theme.accent_border,
            radius: 8,
            pad_x: 11.0,
            min_height: theme.control_height(),
            min_width: 0.0,
            scale: TypeScale::Action,
            bold: true,
        }
    }

    pub fn ghost(theme: &Theme) -> Self {
        Self {
            look: ButtonLook::Plain,
            bg: Color32::TRANSPARENT,
            bg_hover: with_alpha(theme.accent_soft, 0.8),
            bg_active: theme.accent_soft,
            fg: theme.ink_secondary,
            border: Color32::TRANSPARENT,
            radius: 8,
            pad_x: 8.0,
            min_height: theme.control_height() - 2.0,
            min_width: 0.0,
            scale: TypeScale::Action,
            bold: false,
        }
    }

    pub fn danger_soft(theme: &Theme) -> Self {
        Self {
            look: ButtonLook::Plain,
            bg: theme.danger_soft,
            bg_hover: lerp_color(theme.danger_soft, theme.danger, 0.12),
            bg_active: lerp_color(theme.danger_soft, theme.danger, 0.20),
            fg: theme.danger,
            border: theme.danger_border,
            radius: 8,
            pad_x: 10.0,
            min_height: theme.control_height(),
            min_width: 0.0,
            scale: TypeScale::Action,
            bold: false,
        }
    }
}

pub fn styled_button(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    leading: Option<Icon>,
    trailing: Option<Icon>,
    style: ButtonStyle,
    enabled: bool,
) -> Response {
    let font = if style.bold { theme.font_bold(style.scale) } else { theme.font(style.scale) };
    let fg = if enabled { style.fg } else { with_alpha(style.fg, 0.50) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let icon_sz = (theme.size(style.scale) + 1.0).clamp(13.0, 18.0);
    let icon_gap = if text.is_empty() { 0.0 } else { 5.0 };
    let lead_w = if leading.is_some() { icon_sz + icon_gap } else { 0.0 };
    let trail_w = if trailing.is_some() { icon_sz + icon_gap } else { 0.0 };
    let content_w = lead_w + galley.size().x + trail_w;
    let w = (content_w + style.pad_x * 2.0).max(style.min_width);
    let h = (galley.size().y + 10.0).max(style.min_height);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let raw_bg = if !enabled {
            with_alpha(style.bg, 0.55)
        } else if resp.is_pointer_button_down_on() {
            style.bg_active
        } else if resp.hovered() {
            style.bg_hover
        } else {
            style.bg
        };
        let rad = if style.radius == 255 {
            CornerRadius::same((rect.height() * 0.5).ceil().min(255.0) as u8)
        } else {
            CornerRadius::same(style.radius)
        };
        if style.look == ButtonLook::Plain {
            if raw_bg != Color32::TRANSPARENT {
                p.rect_filled(rect, rad, raw_bg);
            }
            if style.border != Color32::TRANSPARENT {
                p.rect_stroke(rect, rad, Stroke::new(1.0_f32, style.border), StrokeKind::Inside);
            }
        } else {
            let lit = style.look == ButtonLook::Lit;
            p.add(if lit { glow(p, theme, rect, rad, if enabled { 1.0 } else { 0.55 }) } else { porcelain(p, theme, rect, rad) });
            if enabled && resp.hovered() {
                p.rect_filled(rect, rad, with_alpha(theme.ink, if resp.is_pointer_button_down_on() { 0.09 } else { 0.04 }));
            }
        }
        let mut x = rect.center().x - content_w * 0.5;
        let cy = rect.center().y;
        if let Some(ic) = leading {
            paint_icon(p, Rect::from_center_size(pos2(x + icon_sz * 0.5, cy), vec2(icon_sz, icon_sz)), ic, fg);
            x += icon_sz + 5.0;
        }
        p.galley(pos2(x, cy - galley.size().y * 0.5), galley.clone(), fg);
        x += galley.size().x;
        if let Some(ic) = trailing {
            x += 5.0;
            paint_icon(p, Rect::from_center_size(pos2(x + icon_sz * 0.5, cy), vec2(icon_sz, icon_sz)), ic, fg);
        }
    }
    resp
}

pub fn primary_button(ui: &mut Ui, theme: &Theme, text: &str, icon: Option<Icon>) -> Response {
    styled_button(ui, theme, text, icon, None, ButtonStyle::primary(theme), true)
}

pub fn primary_button_enabled(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    icon: Option<Icon>,
    enabled: bool,
) -> Response {
    styled_button(ui, theme, text, icon, None, ButtonStyle::primary(theme), enabled)
}

pub fn secondary_button(ui: &mut Ui, theme: &Theme, text: &str, icon: Option<Icon>) -> Response {
    styled_button(ui, theme, text, icon, None, ButtonStyle::secondary(theme), true)
}

/// Width of a `secondary_button` without an icon.
pub fn secondary_button_width(ui: &Ui, theme: &Theme, text: &str) -> f32 {
    let style = ButtonStyle::secondary(theme);
    let font = if style.bold { theme.font_bold(style.scale) } else { theme.font(style.scale) };
    (text_width(ui, text, font) + style.pad_x * 2.0).max(style.min_width)
}

#[allow(dead_code)]
pub fn ghost_button(ui: &mut Ui, theme: &Theme, text: &str, icon: Option<Icon>) -> Response {
    styled_button(ui, theme, text, icon, None, ButtonStyle::ghost(theme), true)
}

pub fn danger_button(ui: &mut Ui, theme: &Theme, text: &str, icon: Option<Icon>) -> Response {
    styled_button(ui, theme, text, icon, None, ButtonStyle::danger_soft(theme), true)
}

pub fn icon_button(
    ui: &mut Ui,
    theme: &Theme,
    icon: Icon,
    box_size: f32,
    icon_size: f32,
    fg: Color32,
    bg: Color32,
    circle: bool,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(box_size, box_size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fill = if resp.is_pointer_button_down_on() {
            theme.accent_soft
        } else if resp.hovered() {
            if bg == Color32::TRANSPARENT {
                with_alpha(theme.accent_soft, 0.85)
            } else {
                theme.accent_soft
            }
        } else {
            bg
        };
        if fill != Color32::TRANSPARENT {
            if circle {
                p.circle_filled(rect.center(), box_size * 0.5, fill);
            } else {
                p.rect_filled(rect, CornerRadius::same(10), fill);
            }
        }
        let ic_rect = Rect::from_center_size(rect.center(), vec2(icon_size, icon_size));
        paint_icon(p, ic_rect, icon, fg);
    }
    resp.hint(tooltip)
}

/// Capsule toggle with smooth animated knob and crisp checkmark inside active track.
pub fn panel_switch(ui: &mut Ui, theme: &Theme, id_salt: impl std::hash::Hash, on: &mut bool) -> Response {
    let desired = vec2(50.0, 28.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let id = ui.make_persistent_id(id_salt);
    let t = ui.ctx().animate_bool_with_time(id, *on, 0.14);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same(14);
        let knob_r = 10.5;
        let knob_x = egui::lerp((rect.left() + 3.5 + knob_r)..=(rect.right() - 3.5 - knob_r), t);
        if theme.is_pearl() {
            p.rect_filled(rect, radius, with_alpha(theme.ink, 0.13));
            p.add(glow(p, theme, rect, radius, t));
            p.rect_stroke(rect, radius, Stroke::new(1.0_f32, with_alpha(theme.ink, 0.08)), StrokeKind::Inside);
            white_knob(p, pos2(knob_x, rect.center().y), knob_r);
        } else {
            let track_bg = lerp_color(theme.surface_subtle, theme.accent_button_bg, t);
            p.rect_filled(rect, radius, track_bg);
            p.rect_stroke(rect, radius, Stroke::new(1.0_f32, with_alpha(theme.border_strong, 0.7)), StrokeKind::Inside);
            let knob_color = lerp_color(theme.ink_secondary, theme.accent_button_fg, t);
            p.circle_filled(pos2(knob_x, rect.center().y), knob_r, knob_color);
        }

        if t > 0.35 {
            let alpha = ((t - 0.35) / 0.65).clamp(0.0, 1.0);
            let ck_rect = Rect::from_center_size(pos2(rect.left() + 13.5, rect.center().y), vec2(12.0, 12.0));
            paint_icon(p, ck_rect, Icon::Check, with_alpha(theme.primary_ink(), alpha));
        }
    }
    resp
}

/// The white knob of a switch under the pearl, a little above its track.
fn white_knob(p: &Painter, center: Pos2, radius: f32) {
    let shade = Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(60) };
    let at = Rect::from_center_size(center, vec2(2.0 * radius, 2.0 * radius));
    p.add(shade.as_shape(at, capsule(at)));
    p.circle_filled(center, radius, Color32::WHITE);
}

pub fn compact_switch(ui: &mut Ui, theme: &Theme, id_salt: impl std::hash::Hash, on: &mut bool) -> Response {
    switch_sized(ui, theme, id_salt, on, vec2(40.0, 22.0))
}

/// For a column of switches, where the usual size would dominate the list.
pub const MINI_SWITCH: Vec2 = vec2(32.0, 18.0);

pub fn mini_switch(ui: &mut Ui, theme: &Theme, id_salt: impl std::hash::Hash, on: &mut bool) -> Response {
    switch_sized(ui, theme, id_salt, on, MINI_SWITCH)
}

fn switch_sized(ui: &mut Ui, theme: &Theme, id_salt: impl std::hash::Hash, on: &mut bool, size: Vec2) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let id = ui.make_persistent_id(id_salt);
    let t = ui.ctx().animate_bool_with_time(id, *on, 0.14);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same((size.y * 0.5) as u8);
        if theme.is_pearl() {
            p.rect_filled(rect, radius, with_alpha(theme.ink, 0.14 * (1.0 - t)));
            p.rect_filled(rect, radius, with_alpha(theme.mark(), t));
            p.add(sheen(p, theme, rect, t));
            let knob_r = size.y * 0.5 - 2.0;
            let knob_x = egui::lerp((rect.left() + 2.0 + knob_r)..=(rect.right() - 2.0 - knob_r), t);
            white_knob(p, pos2(knob_x, rect.center().y), knob_r);
        } else {
            let track_bg = lerp_color(theme.surface_subtle, theme.accent_button_bg, t);
            p.rect_filled(rect, radius, track_bg);
            p.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme.border_strong), StrokeKind::Inside);
            let knob_r = size.y * 0.5 - 3.0;
            let knob_x = egui::lerp((rect.left() + 3.0 + knob_r)..=(rect.right() - 3.0 - knob_r), t);
            let knob_color = lerp_color(theme.ink_secondary, theme.accent_button_fg, t);
            p.circle_filled(pos2(knob_x, rect.center().y), knob_r, knob_color);
        }
    }
    resp
}

pub fn checkbox_row(
    ui: &mut Ui,
    theme: &Theme,
    checked: &mut bool,
    label: &str,
    bold: bool,
) -> Response {
    const BOX: f32 = 18.0;
    const GAP: f32 = 8.0;
    let font = if bold { theme.font_bold(TypeScale::Action) } else { theme.font(TypeScale::Action) };
    let label_h = wrapped_height(ui, label, font.clone(), ui.available_width() - BOX - GAP);
    let mut changed = false;
    // Start with the final height so that the box and a label of two lines share a center.
    let row_h = ui.spacing().interact_size.y;
    ui.spacing_mut().interact_size.y = label_h.max(row_h);
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let (box_rect, box_resp) = ui.allocate_exact_size(vec2(BOX, BOX), Sense::click());
            let box_resp = box_resp.on_hover_cursor(CursorIcon::PointingHand);
            if box_resp.clicked() {
                *checked = !*checked;
                changed = true;
            }
            if ui.is_rect_visible(box_rect) {
                let p = ui.painter();
                let bg = if *checked { theme.accent_button_bg } else { theme.surface };
                let border = if *checked { theme.accent_button_bg } else { theme.border_strong };
                if theme.is_pearl() && *checked {
                    p.add(glow(p, theme, box_rect, CornerRadius::same(4), 1.0));
                } else {
                    p.rect_filled(box_rect, CornerRadius::same(4), bg);
                    p.rect_stroke(box_rect, CornerRadius::same(4), Stroke::new(1.2_f32, border), StrokeKind::Inside);
                }
                if *checked {
                    paint_icon(p, box_rect.shrink(3.0), Icon::Check, theme.primary_ink());
                }
            }
            let lbl_resp = ui
                .add(egui::Label::new(RichText::new(label).font(font).color(theme.ink)).sense(Sense::click()).wrap())
                .on_hover_cursor(CursorIcon::PointingHand);
            if lbl_resp.clicked() {
                *checked = !*checked;
                changed = true;
            }
        })
        .response;
    ui.spacing_mut().interact_size.y = row_h;
    let mut r = resp;
    if changed {
        r.mark_changed();
    }
    r
}

pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    current: &mut T,
    items: &[(T, String)],
    total_width: f32,
    height: f32,
) -> bool {
    let mut changed = false;
    let n = items.len().max(1);
    let pad = 3.0;
    let gap = 2.0;
    // Grow segment width if a localized label (e.g. EN/JA) exceeds the requested minimum width.
    let font_bold = theme.font_bold(TypeScale::Action);
    let label_ws: Vec<f32> = items.iter().map(|(_, l)| text_width(ui, l, font_bold.clone())).collect();
    let max_label_w = label_ws.iter().copied().fold(0.0_f32, f32::max);
    let gaps = pad * 2.0 + gap * (n - 1) as f32;
    let min_needed = (max_label_w + 18.0) * n as f32 + gaps;
    let effective_width = total_width.max(min_needed).min(ui.available_width().max(total_width));
    // Equal segments while every label fits, otherwise each gets what its own label needs.
    let spare = (effective_width - gaps - label_ws.iter().sum::<f32>()) / n as f32;
    let equal = min_needed <= effective_width;
    let seg_w = |label_w: f32| if equal { (effective_width - gaps) / n as f32 } else { label_w + spare }.max(28.0);
    let seg_h = (height - pad * 2.0).max(20.0);

    let (outer, track) = ui.allocate_exact_size(vec2(effective_width, height), Sense::hover());
    // In dark mode `surface` is darker than the track, which made the selection look sunken.
    let raised = if theme.dark { lerp_color(theme.surface_subtle, Color32::WHITE, 0.11) } else { theme.surface };
    if ui.is_rect_visible(outer) {
        let p = ui.painter();
        if theme.is_pearl() {
            tray(p, theme, outer, 11);
        } else {
            p.rect_filled(outer, CornerRadius::same(10), theme.surface_subtle);
            p.rect_stroke(outer, CornerRadius::same(10), Stroke::new(1.0_f32, theme.border), StrokeKind::Inside);
        }
    }

    let mut x = outer.left() + pad;
    for (i, ((val, label), label_w)) in items.iter().zip(label_ws).enumerate() {
        let seg_rect = Rect::from_min_size(pos2(x, outer.top() + pad), vec2(seg_w(label_w), seg_h));
        x = seg_rect.right() + gap;
        // Already allocated with the track. Allocating again would push the rest of a row down.
        let resp = ui
            .interact(seg_rect, track.id.with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let selected = *current == *val;
        if resp.clicked() && !selected {
            *current = *val;
            changed = true;
        }
        if ui.is_rect_visible(seg_rect) {
            let p = ui.painter();
            if selected && theme.is_pearl() {
                p.add(porcelain(p, theme, seg_rect, CornerRadius::same(8)));
            } else if selected {
                p.rect_filled(seg_rect, CornerRadius::same(7), raised);
                p.rect_stroke(seg_rect, CornerRadius::same(7), Stroke::new(1.0_f32, theme.border), StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(seg_rect, CornerRadius::same(7), with_alpha(raised, 0.55));
            }
            let fg = if selected { theme.ink } else { theme.ink_secondary };
            let font = if selected { theme.font_bold(TypeScale::Action) } else { theme.font(TypeScale::Action) };
            let galley = elided_galley(p, label, font, fg, seg_rect.width() - 4.0);
            // The dot of the chosen one, where there is room for it.
            let dot = if selected && theme.is_pearl() && galley.size().x + 26.0 <= seg_rect.width() { 11.0 } else { 0.0 };
            let left = seg_rect.center() - vec2(galley.size().x + dot, galley.size().y) * 0.5;
            if dot > 0.0 {
                mark_dot(p, theme, pos2(left.x, seg_rect.center().y));
            }
            p.galley(left + vec2(dot, 0.0), galley, fg);
        }
    }
    changed
}

/// The bundled Windows icon is already cropped to the 824x824 squircle tile from the 1024x1024
/// macOS master (matching the previous 26/256 inset inside the padded source). Trim ~1.25 px so
/// the anti-aliased edge stays inside our painted border without double-cropping.
const LOGO_TILE_UV: (f32, f32) = (1.25 / 256.0, 254.75 / 256.0);

/// App icon tile. When `recording`, adds a red dot at the top right corner.
pub fn logo_mark(
    ui: &mut Ui,
    theme: &Theme,
    texture: Option<&TextureHandle>,
    size: f32,
    recording: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if ui.is_rect_visible(rect) {
        let cr = (size * 0.24).round().clamp(3.0, 255.0) as u8;
        let radius = CornerRadius::same(cr);
        if let Some(tex) = texture {
            let (lo, hi) = LOGO_TILE_UV;
            Image::new(tex)
                .uv(Rect::from_min_max(pos2(lo, lo), pos2(hi, hi)))
                .fit_to_exact_size(vec2(size, size))
                .corner_radius(radius)
                .paint_at(ui, rect);
        } else {
            ui.painter().rect_filled(rect, radius, Color32::from_rgb(240, 120, 40));
            ui.painter().circle_filled(rect.center(), size * 0.24, Color32::WHITE);
        }
        let edge = if theme.dark { Color32::from_black_alpha(90) } else { Color32::from_black_alpha(26) };
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
        if recording {
            let dot = (size * 0.28).clamp(7.0, 13.0);
            let center = pos2(rect.right() - dot * 0.15, rect.top() + dot * 0.15);
            ui.painter().circle_filled(center, dot * 0.5 + 1.6, theme.hud_background);
            ui.painter().circle_filled(center, dot * 0.5, Color32::from_rgb(250, 55, 50));
        }
    }
    resp
}

/// Balanced vertical rounded waveform ribbon matching `SandboxView.swift`.
pub fn sound_ribbon(ui: &mut Ui, theme: &Theme, width: f32, height: f32, levels: &[f32]) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(40.0), height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    let count = ((rect.width() / 7.0) as usize).max(1);
    let total_span = (count.saturating_sub(1)) as f32 * 7.0 + 3.6;
    let start_x = rect.center().x - total_span * 0.5;
    let c0 = with_alpha(theme.accent, 0.28);
    let c1 = theme.accent;
    let c2 = theme.bird_flame;
    let c3 = with_alpha(theme.accent, 0.38);

    for i in 0..count {
        let t = i as f32 / (count.saturating_sub(1).max(1) as f32);
        let color = if t < 0.33 {
            lerp_color(c0, c1, t / 0.33)
        } else if t < 0.66 {
            lerp_color(c1, c2, (t - 0.33) / 0.33)
        } else {
            lerp_color(c2, c3, (t - 0.66) / 0.34)
        };
        let mag = if levels.is_empty() {
            let env = (PI * t).sin() * (0.62 + 0.34 * (5.0 * PI * t).cos());
            env * (0.28 + 0.68 * (t * 43.0).sin().abs())
        } else {
            let idx = ((t * levels.len() as f32) as usize).min(levels.len() - 1);
            levels[idx]
        };
        let h = (mag.clamp(0.0, 1.0) * rect.height()).max(4.0);
        let x = start_x + i as f32 * 7.0;
        let bar = Rect::from_min_size(pos2(x, rect.center().y - h * 0.5), vec2(3.6, h));
        p.rect_filled(bar, CornerRadius::same(2), color);
    }
}

/// Concentric soft warm rings flanked by mirrored sound bars matching `LocalSetupView.swift`.
pub fn voice_illustration(ui: &mut Ui, theme: &Theme, icon: Icon, width: f32) {
    let height = 118.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(220.0), height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    if theme.is_pearl() {
        ball(ui, theme, "voice_illustration", rect, Ball { reach: 1.2, still: true, ..Ball::new(40.0, 50.0) });
        return;
    }
    let p = ui.painter();
    let mid = rect.center();
    let half_w = rect.width() * 0.5;
    let flame = theme.bird_flame;
    let accent = theme.accent;

    for dir in [-1.0_f32, 1.0_f32] {
        for i in 0..19 {
            let t = i as f32 / 18.0;
            let travel = (half_w - 76.0).max(20.0);
            let x = mid.x + dir * (62.0 + t * travel);
            let env = 0.65 + 0.34 * (t * 11.0).cos();
            let osc = 0.64 + 0.36 * (t * 35.0).sin();
            let mag = (1.0 - t) * env * osc;
            let h = (mag * 64.0).max(4.0);
            let base = if i < 10 { flame } else { accent };
            let alpha = (0.92 - 0.68 * t).clamp(0.12, 0.95);
            let bar = Rect::from_center_size(pos2(x, mid.y), vec2(4.0, h));
            p.rect_filled(bar, CornerRadius::same(2), with_alpha(base, alpha));
        }
    }

    let ring_base = theme.surface;
    p.circle_filled(mid, 58.0, lerp_color(ring_base, flame, if theme.dark { 0.09 } else { 0.055 }));
    p.circle_stroke(mid, 48.0, Stroke::new(1.0_f32, lerp_color(ring_base, flame, if theme.dark { 0.24 } else { 0.18 })));
    p.circle_filled(mid, 38.0, lerp_color(ring_base, flame, if theme.dark { 0.20 } else { 0.14 }));
    let ic_rect = Rect::from_center_size(mid, vec2(34.0, 34.0));
    paint_icon(p, ic_rect, icon, flame);
}

/// Token-level inline diff with red strikethrough deletions and green underlined insertions.
pub fn inline_diff_view(ui: &mut Ui, theme: &Theme, segments: &[DiffSegment]) {
    let mut job = LayoutJob::default();
    let wrap_w = ui.available_width().max(80.0);
    job.wrap.max_width = wrap_w;

    for seg in segments {
        let visible = seg.text.replace('\n', " ↵\n");
        let fmt = match seg.kind {
            DiffSegmentKind::Unchanged => TextFormat {
                font_id: theme.font(TypeScale::Body),
                color: theme.ink,
                extra_letter_spacing: 0.0,
                line_height: Some(theme.size(TypeScale::Body) + 6.0),
                ..Default::default()
            },
            DiffSegmentKind::Deleted => TextFormat {
                font_id: theme.font(TypeScale::Body),
                color: theme.danger,
                background: theme.diff_delete_bg,
                strikethrough: Stroke::new(1.2_f32, theme.danger),
                line_height: Some(theme.size(TypeScale::Body) + 6.0),
                ..Default::default()
            },
            DiffSegmentKind::Inserted => TextFormat {
                font_id: theme.font_bold(TypeScale::Body),
                color: theme.success,
                background: theme.diff_insert_bg,
                underline: Stroke::new(1.2_f32, theme.success),
                line_height: Some(theme.size(TypeScale::Body) + 6.0),
                ..Default::default()
            },
        };
        job.append(&visible, 0.0, fmt);
    }

    ui.add(egui::Label::new(job).selectable(true).wrap());
}

/// Paints a smooth horizontal linear-gradient rounded rectangle using a triangle fan mesh.
pub fn paint_horizontal_gradient_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    left_color: Color32,
    right_color: Color32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    let mut ring: Vec<Pos2> = Vec::with_capacity(40);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -FRAC_PI_2, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, FRAC_PI_2),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2, PI),
        (pos2(rect.left() + r, rect.top() + r), PI, PI + FRAC_PI_2),
    ];
    let segs = 8usize;
    for (c, a0, a1) in corners {
        for i in 0..=segs {
            let a = a0 + (a1 - a0) * (i as f32 / segs as f32);
            ring.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    let w = rect.width().max(1.0);
    let color_at = |x: f32| lerp_color(left_color, right_color, ((x - rect.left()) / w).clamp(0.0, 1.0));
    let mut mesh = Mesh::default();
    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: WHITE_UV,
        color: color_at(center.x),
    });
    for pt in &ring {
        mesh.vertices.push(Vertex {
            pos: *pt,
            uv: WHITE_UV,
            color: color_at(pt.x),
        });
    }
    let n = ring.len() as u32;
    for i in 0..n {
        let next = if i + 1 == n { 1 } else { i + 2 };
        mesh.indices.extend_from_slice(&[0, i + 1, next]);
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[allow(dead_code)]
pub fn draw_dashed_rounded_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut pts: Vec<Pos2> = Vec::with_capacity(64);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -FRAC_PI_2, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, FRAC_PI_2),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2, PI),
        (pos2(rect.left() + r, rect.top() + r), PI, PI + FRAC_PI_2),
    ];
    let segs = 6usize;
    for (c, a0, a1) in corners {
        for i in 0..=segs {
            let a = a0 + (a1 - a0) * (i as f32 / segs as f32);
            pts.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    if let Some(&first) = pts.first() {
        pts.push(first);
    }

    let period = (dash + gap).max(1.0);
    let mut dist = 0.0_f32;
    for win in pts.windows(2) {
        let a = win[0];
        let b = win[1];
        let seg_vec = b - a;
        let seg_len = seg_vec.length();
        if seg_len <= 0.001 {
            continue;
        }
        let dir = seg_vec / seg_len;
        let mut cur = 0.0_f32;
        while cur < seg_len {
            let phase = (dist + cur) % period;
            if phase < dash {
                let take = (dash - phase).min(seg_len - cur);
                painter.line_segment([a + dir * cur, a + dir * (cur + take)], stroke);
                cur += take;
            } else {
                let skip = (period - phase).min(seg_len - cur);
                cur += skip;
            }
        }
        dist += seg_len;
    }
}

#[allow(dead_code)]
pub fn dashed_frame<R>(
    ui: &mut Ui,
    theme: &Theme,
    min_height: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let inner = Frame::new()
        .fill(with_alpha(theme.surface_subtle, 0.45))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                ui.set_min_width(ui.available_width());
                ui.set_min_height((min_height - 32.0).max(40.0));
                add_contents(ui)
            })
            .inner
        });
    draw_dashed_rounded_rect(
        ui.painter(),
        inner.response.rect,
        14.0,
        Stroke::new(1.0_f32, theme.border),
        5.0,
        4.0,
    );
    inner
}

pub fn styled_text_edit(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut String,
    placeholder: &str,
    password: bool,
    width: f32,
    id_override: Option<Id>,
) -> Response {
    let mut frame = Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .begin(ui);
    let resp = {
        let ui = &mut frame.content_ui;
        ui.set_width((width - 22.0).max(40.0)); // padding + border
        let mut te = TextEdit::singleline(value)
            .frame(false)
            .password(password)
            .font(theme.font(TypeScale::Action))
            .text_color(theme.ink)
            .hint_text(
                RichText::new(placeholder)
                    .font(theme.font(TypeScale::Action))
                    .color(theme.ink_tertiary),
            )
            .desired_width(f32::INFINITY);
        if let Some(id) = id_override {
            te = te.id(id);
        }
        ui.add(te)
    };
    if resp.has_focus() {
        frame.frame.stroke.color = theme.accent;
    }
    frame.end(ui);
    resp
}

/// A text field that hands over its text when it is left or Enter is pressed, not on every key.
pub fn committed_text_edit(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    current: &str,
    placeholder: &str,
    width: f32,
) -> Option<String> {
    let mut draft = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| current.to_owned());
    let resp = styled_text_edit(ui, theme, &mut draft, placeholder, false, width, Some(id));
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, draft));
        return None;
    }
    ui.data_mut(|d| d.remove_temp::<String>(id));
    (resp.lost_focus() && draft != current).then_some(draft)
}

/// Outlines the control that Tab has reached. Text fields show their focus themselves.
pub fn keyboard_focus_ring(ctx: &egui::Context, theme: &Theme) {
    let Some(resp) = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)) else {
        return;
    };
    if TextEdit::load_state(ctx, resp.id).is_none() && resp.interact_rect.is_positive() {
        ctx.layer_painter(resp.layer_id).rect_stroke(
            resp.interact_rect.expand(2.0),
            CornerRadius::same(8),
            Stroke::new(1.5_f32, theme.accent),
            StrokeKind::Outside,
        );
    }
}

/// Several lines of text to write, right on what is below it.
pub fn text_area(ui: &mut Ui, theme: &Theme, id_salt: &str, value: &mut String, placeholder: &str, height: f32, font: egui::FontId) -> Response {
    ScrollArea::vertical()
        .id_salt(id_salt)
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let te = TextEdit::multiline(value)
                .frame(false)
                .font(font.clone())
                .text_color(theme.ink)
                .hint_text(RichText::new(placeholder).font(font).color(theme.ink_tertiary))
                .desired_width(f32::INFINITY)
                .min_size(vec2(ui.available_width(), height - 4.0));
            ui.add(te)
        })
        .inner
}

pub fn styled_multiline_edit(
    ui: &mut Ui,
    theme: &Theme,
    id_salt: &str,
    value: &mut String,
    placeholder: &str,
    height: f32,
    bg: Color32,
    font_scale: TypeScale,
    mono: bool,
) -> Response {
    let mut frame = Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(10))
        .begin(ui);
    let resp = {
        let ui = &mut frame.content_ui;
        let inner_h = (height - 20.0).max(40.0);
        ui.set_min_height(inner_h);
        ui.set_width(ui.available_width());
        text_area(ui, theme, id_salt, value, placeholder, inner_h, if mono { theme.font_mono(font_scale) } else { theme.font(font_scale) })
    };
    if resp.has_focus() {
        frame.frame.stroke.color = theme.accent;
    }
    frame.end(ui);
    resp
}

/// Compact globe dropdown for switching `InterfaceLanguage`.
pub fn language_menu_ui(
    ui: &mut Ui,
    theme: &Theme,
    current: InterfaceLanguage,
    compact: bool,
    id_salt: &str,
) -> Option<InterfaceLanguage> {
    let mut picked: Option<InterfaceLanguage> = None;
    let id = ui.make_persistent_id(id_salt);
    let label_text = current.resolved().display_name();
    let (btn_rect, btn_resp) = if compact {
        ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click())
    } else {
        let galley = ui
            .painter()
            .layout_no_wrap(label_text.clone(), theme.font(TypeScale::Action), theme.ink_secondary);
        let w = 16.0 + 6.0 + galley.size().x + 6.0 + 12.0 + 12.0;
        ui.allocate_exact_size(vec2(w, 32.0), Sense::click())
    };
    let btn_resp = btn_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(ui_text("切换界面语言不会改变语音识别语言。"));
    if btn_resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    if ui.is_rect_visible(btn_rect) {
        let p = ui.painter();
        if btn_resp.hovered() || ui.memory(|m| m.is_popup_open(id)) {
            p.rect_filled(btn_rect, CornerRadius::same(8), with_alpha(theme.surface, 0.85));
        }
        if compact {
            paint_icon(p, Rect::from_center_size(btn_rect.center(), vec2(17.0, 17.0)), Icon::Globe, theme.ink_secondary);
        } else {
            let mut x = btn_rect.left() + 6.0;
            let cy = btn_rect.center().y;
            paint_icon(p, Rect::from_center_size(pos2(x + 8.0, cy), vec2(16.0, 16.0)), Icon::Globe, theme.ink_secondary);
            x += 22.0;
            let galley = p.layout_no_wrap(label_text, theme.font(TypeScale::Action), theme.ink_secondary);
            p.galley(pos2(x, cy - galley.size().y * 0.5), galley.clone(), theme.ink_secondary);
            x += galley.size().x + 6.0;
            paint_icon(p, Rect::from_center_size(pos2(x + 6.0, cy), vec2(12.0, 12.0)), Icon::ChevronDown, theme.ink_secondary);
        }
    }

    egui::popup_above_or_below_widget(
        ui,
        id,
        &btn_resp,
        egui::AboveOrBelow::Below,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(142.0);
            for opt in InterfaceLanguage::ALL {
                let selected = opt == current;
                let row = ui
                    .horizontal(|ui| {
                        let ic_color = if selected { theme.accent } else { Color32::TRANSPARENT };
                        draw_icon(ui, Icon::Check, 13.0, ic_color);
                        let lbl = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(opt.display_name())
                                        .font(if selected {
                                            theme.font_bold(TypeScale::Action)
                                        } else {
                                            theme.font(TypeScale::Action)
                                        })
                                        .color(if selected { theme.accent } else { theme.ink }),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if lbl.clicked() {
                            picked = Some(opt);
                            ui.close_menu();
                        }
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if row.clicked() {
                    picked = Some(opt);
                    ui.close_menu();
                }
            }
        },
    );
    picked
}

/// One setting: name and a short note on the left, its control of a known size on the right. The
/// control moves below the text when it would leave too little room, as with EN/JA or large text.
pub fn setting_row(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    note: &str,
    control_size: Vec2,
    control: impl FnOnce(&mut Ui),
) {
    const GAP: f32 = 3.0;
    let title_font = theme.font_bold(TypeScale::Body);
    let note_font = theme.font(TypeScale::Caption);
    let text = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            ui.add(egui::Label::new(RichText::new(title).font(title_font.clone()).color(theme.ink)).wrap());
            ui.add(egui::Label::new(RichText::new(note).font(note_font.clone()).color(theme.ink_tertiary)).wrap());
        });
    };
    if ui.available_width() - control_size.x < 200.0 {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            text(ui);
            ui.horizontal(control);
        });
        return;
    }
    split_row(
        ui,
        control_size,
        |ui, w| {
            wrapped_height(ui, title, title_font.clone(), w) + GAP + wrapped_height(ui, note, note_font.clone(), w)
        },
        text,
        control,
    );
}

/// `setting_row` with a switch. Returns `true` when it was flipped.
pub fn setting_switch(ui: &mut Ui, theme: &Theme, id: &str, title: &str, note: &str, on: &mut bool) -> bool {
    let mut changed = false;
    setting_row(ui, theme, title, note, vec2(40.0, 22.0), |ui| {
        changed = compact_switch(ui, theme, id, on).changed();
    });
    changed
}

/// Width `segmented_control` needs so that every label fits.
pub fn segmented_width<T>(ui: &Ui, theme: &Theme, items: &[(T, String)], min_segment: f32) -> f32 {
    let widest = items
        .iter()
        .map(|(_, label)| text_width(ui, label, theme.font_bold(TypeScale::Action)) + 24.0)
        .fold(min_segment, f32::max);
    (widest * items.len() as f32 + 6.0 + 2.0 * items.len().saturating_sub(1) as f32).ceil()
}

/// `setting_row` with a segmented control. Returns the newly picked value.
pub fn setting_segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    note: &str,
    current: T,
    items: &[(T, String)],
    min_segment: f32,
) -> Option<T> {
    let width = segmented_width(ui, theme, items, min_segment).min(ui.available_width());
    let height = theme.control_height().max(32.0);
    let mut value = current;
    let mut changed = false;
    setting_row(ui, theme, title, note, vec2(width, height), |ui| {
        changed = segmented_control(ui, theme, &mut value, items, width, height);
    });
    changed.then_some(value)
}

/// Drop-down with themed text. Returns the newly picked value.
pub fn picker<T: Copy>(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    width: f32,
    selected_text: &str,
    items: &[(T, String, bool)],
) -> Option<T> {
    let mut picked = None;
    porcelain_combo(ui, theme, |ui| {
        egui::ComboBox::from_id_salt(id)
            .icon(combo_chevron)
            .width(width)
            .selected_text(RichText::new(selected_text).font(theme.font(TypeScale::Caption)).color(theme.ink))
            .show_ui(ui, |ui| {
                for (value, label, selected) in items {
                    if ui.selectable_label(*selected, label).clicked() {
                        picked = Some(*value);
                    }
                }
            })
    });
    picked
}

/// Width `picker` needs for its longest entry.
pub fn picker_width<T>(ui: &Ui, theme: &Theme, items: &[(T, String, bool)], min: f32) -> f32 {
    items
        .iter()
        .map(|(_, label, _)| text_width(ui, label, theme.font(TypeScale::Caption)))
        .fold(min, f32::max)
        + 42.0
}

/// Before/after example. Rows are `(label, text, emphasized)`.
pub fn sample_box(ui: &mut Ui, theme: &Theme, rows: &[(String, String, bool)]) {
    Frame::new().fill(theme.surface_subtle).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(13)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        sample_lines(ui, theme, rows);
    });
}

/// The same without a box of its own.
pub fn sample_lines(ui: &mut Ui, theme: &Theme, rows: &[(String, String, bool)]) {
    let width = ui.available_width();
    let label_font = theme.font(TypeScale::Caption);
    let label_w = rows
        .iter()
        .map(|(label, _, _)| text_width(ui, label, label_font.clone()))
        .fold(62.0_f32, f32::max)
        .min(width * 0.35);
    ui.spacing_mut().item_spacing.y = 10.0;
    for (label, text, strong) in rows {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.set_width(label_w);
                ui.add_space(1.5);
                ui.add(egui::Label::new(RichText::new(label).font(label_font.clone()).color(theme.ink_tertiary)).wrap());
            });
            let (font, color) = if *strong {
                (theme.font_bold(TypeScale::Action), theme.ink)
            } else {
                (theme.font(TypeScale::Action), theme.ink_secondary)
            };
            ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).wrap());
        });
    }
}

/// Check mark or warning sign with its text, used for the state of a service.
pub fn status_label(ui: &mut Ui, theme: &Theme, text: &str, ok: bool) {
    let color = if ok { theme.ready() } else { theme.warning };
    let size = vec2(status_label_width(ui, theme, text), 22.0);
    centered_row(ui, size.x, size.y, |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        draw_icon(ui, if ok { Icon::CheckCircle } else { Icon::AlertTriangle }, 14.0, color);
        ui.label(RichText::new(text).font(theme.font(TypeScale::Action)).color(color));
    });
}

pub fn status_label_width(ui: &Ui, theme: &Theme, text: &str) -> f32 {
    (text_width(ui, text, theme.font(TypeScale::Action)) + 20.0).ceil()
}

/// Simple disclosure toggle header (`▸ Label` / `▾ Label`).
pub fn disclosure_header(ui: &mut Ui, theme: &Theme, open: &mut bool, label: &str) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *open = !*open;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let ic = if *open { Icon::ChevronDown } else { Icon::ChevronRight };
        paint_icon(
            p,
            Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), vec2(12.0, 12.0)),
            ic,
            theme.ink_secondary,
        );
        p.text(
            pos2(rect.left() + 18.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme.font(TypeScale::Action),
            theme.ink_secondary,
        );
    }
    resp
}

/// The name of a group of settings, above its card. `trailing` takes the end of the line, from the right.
pub fn part_title(ui: &mut Ui, theme: &Theme, icon: Option<Icon>, title: &str, note: &str, trailing: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    centered_row(ui, width, 24.0, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(2.0);
        let ink = if let Some(icon) = icon {
            draw_icon(ui, icon, 16.0, theme.accent);
            theme.accent
        } else {
            theme.ink
        };
        ui.label(RichText::new(title).font(theme.font_bold(TypeScale::Section)).color(ink));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            trailing(ui);
            if !note.is_empty() {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let room = ui.available_width() - 8.0;
                    elided_line(ui, note, theme.font(TypeScale::Note), theme.ink_tertiary, room);
                });
            }
        });
    });
    ui.add_space(-4.0);
}

/// Where the names begin in the rows below, and whatever is under them.
pub const ROW_INSET: f32 = 47.0;
const ROW_PAD: f32 = 16.0;
const LIST_ROW_H: f32 = 48.0;
const SWITCH: Vec2 = vec2(40.0, 22.0);

fn row_icon(p: &Painter, theme: &Theme, rect: Rect, icon: Icon) {
    let at = pos2(rect.left() + 26.0, rect.center().y);
    paint_icon(p, Rect::from_center_size(at, vec2(16.0, 16.0)), icon, theme.ink_tertiary);
}

/// One setting is one line: a symbol, its name, a few words if the name is not enough, and the control at the end.
/// The words go below the name where the line is too short for them, and the control below both where it leaves them
/// too little room. `control` lays out from the right. Returns the line, for a tooltip that says more.
pub fn line_row(ui: &mut Ui, theme: &Theme, icon: Icon, name: &str, note: &str, size: Vec2, control: impl FnOnce(&mut Ui)) -> Response {
    let width = ui.available_width();
    let p = ui.painter().clone();
    let name_font = theme.font_bold(TypeScale::Body);
    let note_font = theme.font(TypeScale::Note);
    let whole = p.layout_no_wrap(name.to_string(), name_font.clone(), theme.ink);
    let beside = width - ROW_INSET - ROW_PAD - size.x - 12.0;
    let below = beside < whole.size().x.min(150.0);
    let room = if below { width - ROW_INSET - ROW_PAD } else { beside };
    let words = p.layout_no_wrap(note.to_string(), note_font.clone(), theme.ink_tertiary);
    let one_line = note.is_empty() || whole.size().x + 15.0 + words.size().x <= room;
    let (whole, words) = if one_line {
        (whole, words)
    } else {
        (p.layout(name.to_string(), name_font, theme.ink, room), p.layout(note.to_string(), note_font, theme.ink_tertiary, room))
    };
    let text_h = if one_line { whole.size().y } else { whole.size().y + 2.0 + words.size().y };
    let text_row = (text_h + 14.0).max(if below { 0.0 } else { size.y + 12.0 }).max(LIST_ROW_H).ceil();
    let height = text_row + if below { size.y + 10.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let line = Rect::from_min_size(rect.min, vec2(width, text_row));
    if ui.is_rect_visible(rect) {
        row_icon(&p, theme, line, icon);
        let left = rect.left() + ROW_INSET;
        let mid = line.center().y;
        if one_line {
            let end = left + whole.size().x;
            p.galley(pos2(left, mid - whole.size().y * 0.5), whole, theme.ink);
            if !note.is_empty() {
                p.galley(pos2(end + 15.0, mid - words.size().y * 0.5 + 0.5), words, theme.ink_tertiary);
            }
        } else {
            let top = mid - text_h * 0.5;
            let under = top + whole.size().y + 2.0;
            p.galley(pos2(left, top), whole, theme.ink);
            p.galley(pos2(left, under), words, theme.ink_tertiary);
        }
    }
    let place = if below {
        Rect::from_min_size(pos2(rect.left() + ROW_INSET, line.bottom()), size)
    } else {
        Rect::from_min_max(pos2(rect.right() - ROW_PAD - size.x, line.center().y - size.y * 0.5), pos2(rect.right() - ROW_PAD, line.center().y + size.y * 0.5))
    };
    let layout = if below { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("line_row", name)).max_rect(place).layout(layout));
    child.spacing_mut().item_spacing.x = 8.0;
    control(&mut child);
    resp
}

/// A line with a switch. Returns whether it was flipped.
pub fn switch_row(ui: &mut Ui, theme: &Theme, id: &str, icon: Icon, name: &str, note: &str, on: &mut bool) -> bool {
    switch_row_with_tip(ui, theme, id, icon, name, note, "", on)
}

pub fn switch_row_with_tip(ui: &mut Ui, theme: &Theme, id: &str, icon: Icon, name: &str, note: &str, tip: &str, on: &mut bool) -> bool {
    let mut changed = false;
    line_row(ui, theme, icon, name, note, SWITCH, |ui| changed = compact_switch(ui, theme, id, on).changed()).hint(tip);
    changed
}

/// A line with a few choices side by side. Returns the newly picked one.
pub fn segments_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    icon: Icon,
    name: &str,
    note: &str,
    current: T,
    items: &[(T, String)],
    min_segment: f32,
) -> Option<T> {
    let height = theme.control_height();
    let width = segmented_width(ui, theme, items, min_segment).min(ui.available_width() - ROW_INSET - ROW_PAD);
    let mut value = current;
    let mut changed = false;
    line_row(ui, theme, icon, name, note, vec2(width, height), |ui| changed = segmented_control(ui, theme, &mut value, items, width, height));
    changed.then_some(value)
}

/// One line for what is folded away under it: its name and how much there is.
pub fn fold_row(ui: &mut Ui, theme: &Theme, icon: Icon, name: &str, count: Option<usize>, note: &str, open: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), LIST_ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, name));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let y = rect.center().y;
        row_icon(p, theme, rect, icon);
        let mut x = rect.left() + ROW_INSET;
        let mut put = |text: std::sync::Arc<egui::Galley>, gap: f32, ink: Color32, down: f32| {
            let size = text.size();
            p.galley(pos2(x, y - size.y * 0.5 + down), text, ink);
            x += size.x + gap;
        };
        put(p.layout_no_wrap(name.to_string(), theme.font_bold(TypeScale::Body), theme.ink), 9.0, theme.ink, 0.0);
        if let Some(count) = count {
            put(p.layout_no_wrap(count.to_string(), theme.font(TypeScale::Note), theme.ink_tertiary), 9.0, theme.ink_tertiary, 0.5);
        }
        let chevron = Rect::from_center_size(pos2(rect.right() - 22.0, y), vec2(12.0, 12.0));
        if !note.is_empty() {
            let left = x + 6.0;
            let words = elided_galley(p, note, theme.font(TypeScale::Note), theme.ink_tertiary, chevron.left() - 12.0 - left);
            p.galley(pos2(left, y - words.size().y * 0.5 + 0.5), words, theme.ink_tertiary);
        }
        paint_icon(p, chevron, if open { Icon::ChevronDown } else { Icon::ChevronRight }, theme.ink_tertiary);
    }
    resp.clicked()
}

/// What belongs to a folded line, below its name.
pub fn fold_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = Margin { left: ROW_INSET as i8, right: ROW_PAD as i8, top: 0, bottom: 14 };
    Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Where to look something up on a page.
pub fn search_field(ui: &mut Ui, theme: &Theme, id: Id, value: &mut String, prompt: &str, width: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), with_alpha(theme.ink, 0.055));
    if focused {
        p.rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0_f32, theme.accent), StrokeKind::Inside);
    }
    let y = rect.center().y;
    paint_icon(p, Rect::from_center_size(pos2(rect.left() + 18.0, y), vec2(14.0, 14.0)), Icon::Search, theme.ink_tertiary);
    let close = Rect::from_center_size(pos2(rect.right() - 16.0, y), vec2(24.0, 24.0));
    let text = Rect::from_min_max(pos2(rect.left() + 32.0, rect.top()), pos2(close.left() - 2.0, rect.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(text).layout(Layout::left_to_right(Align::Center)));
    let font = theme.font(TypeScale::Action);
    let resp = child.add(
        TextEdit::singleline(value)
            .id(id)
            .frame(false)
            .margin(Margin::ZERO)
            .font(font.clone())
            .text_color(theme.ink)
            .hint_text(RichText::new(prompt).font(font).color(theme.ink_tertiary))
            .desired_width(text.width()),
    );
    if !value.is_empty() {
        let clear = ui.interact(close, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(ui_text("清除搜索词"));
        paint_icon(ui.painter(), close.shrink(4.0), Icon::XCircle, theme.ink_tertiary);
        if clear.clicked() {
            value.clear();
        }
    }
    resp
}

/// One line of a menu. `None` between two groups.
pub type MenuItem = Option<(String, bool)>;

pub const MENU_H: f32 = 32.0;

/// Width of a `menu_button` that has room for all of these.
pub fn menu_width<'a>(ui: &Ui, theme: &Theme, titles: impl IntoIterator<Item = &'a str>, min: f32) -> f32 {
    let font = theme.font_bold(TypeScale::Action);
    (titles.into_iter().map(|title| text_width(ui, title, font.clone())).fold(min, f32::max) + 44.0).ceil()
}

/// A key, and behind it everything that can be done with it. Returns the index of what was picked.
pub fn key_menu(ui: &mut Ui, theme: &Theme, id: impl std::hash::Hash, title: &str, tip: &str, items: &[MenuItem]) -> Option<usize> {
    let width = menu_width(ui, theme, [title], 0.0);
    menu_button(ui, theme, id, title, tip, width, true, items)
}

/// One of several, with the others behind it. Returns the newly picked one.
pub fn choice_menu<T: Copy>(ui: &mut Ui, theme: &Theme, id: impl std::hash::Hash, title: &str, width: f32, choices: &[(T, String, bool)]) -> Option<T> {
    let items: Vec<MenuItem> = choices.iter().map(|(_, name, on)| Some((name.clone(), *on))).collect();
    menu_button(ui, theme, id, title, "", width, false, &items).map(|i| choices[i].0)
}

#[allow(clippy::too_many_arguments)]
fn menu_button(ui: &mut Ui, theme: &Theme, id: impl std::hash::Hash, title: &str, tip: &str, width: f32, is_key: bool, items: &[MenuItem]) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, MENU_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, ui.is_enabled(), format!("{tip} {title}")));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let (font, ink) = if is_key { (theme.font_bold(TypeScale::Action), theme.accent) } else { (theme.font(TypeScale::Action), theme.ink) };
        if theme.is_pearl() {
            p.add(porcelain(p, theme, rect, CornerRadius::same(9)));
        } else {
            p.rect(rect, CornerRadius::same(9), theme.surface, Stroke::new(1.0_f32, theme.border), StrokeKind::Inside);
        }
        let words = elided_galley(p, title, font, ink, width - 40.0);
        p.galley(pos2(rect.left() + 12.0, rect.center().y - words.size().y * 0.5), words, ink);
        let chevron = Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(10.0, 10.0));
        paint_icon(p, chevron, Icon::ChevronDown, theme.ink_tertiary);
    }
    menu_below(ui, theme, ui.make_persistent_id(("menu", id)), &resp, items)
}

/// Opens below `button` when it is clicked. Returns the index of what was picked.
pub fn menu_below(ui: &mut Ui, theme: &Theme, id: Id, button: &Response, items: &[MenuItem]) -> Option<usize> {
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let mut picked = None;
    let font = theme.font(TypeScale::Action);
    let widest = items.iter().flatten().map(|(name, _)| text_width(ui, name, font.clone())).fold(0.0, f32::max);
    // Grows to the left, so that it stays on the page.
    let anchor = button.clone().with_new_rect(Rect::from_min_max(pos2((button.rect.right() - widest - 40.0).min(button.rect.left()), button.rect.top()), button.rect.max));
    egui::popup_above_or_below_widget(ui, id, &anchor, egui::AboveOrBelow::Below, egui::PopupCloseBehavior::CloseOnClick, |ui| {
        ui.set_min_width(widest + 26.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, item) in items.iter().enumerate() {
            match item {
                Some((name, on)) => {
                    if ui.selectable_label(*on, RichText::new(name).font(font.clone())).clicked() {
                        picked = Some(i);
                    }
                }
                None => hairline_divider(ui, theme.border),
            }
        }
    });
    picked
}

/// Between two of these rows.
pub fn row_divider(ui: &mut Ui, theme: &Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.left() + 16.0..=rect.right() - 16.0, rect.center().y.round(), Stroke::new(1.0_f32, theme.border));
}

/// Dims the window behind a dialog. Returns whether it was clicked. The top row still moves the
/// window, as a native title bar would.
pub fn modal_backdrop(ctx: &egui::Context, theme: &Theme, id: &str) -> bool {
    let screen = ctx.screen_rect();
    let backdrop = Id::new(format!("{id}_backdrop"));
    // Clicking the scrim raises its Area and egui remembers that z-order after
    // dismissal. Keep the dialog above its scrim on every open, including reuse.
    ctx.set_sublayer(
        egui::LayerId::new(egui::Order::Foreground, backdrop),
        egui::LayerId::new(egui::Order::Foreground, Id::new(id)),
    );
    egui::Area::new(backdrop)
        .order(egui::Order::Foreground)
        .fade_in(false)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            let scrim = if theme.dark {
                Color32::from_black_alpha(150)
            } else {
                with_alpha(Color32::from_rgb(40, 36, 32), 0.34)
            };
            ui.painter().rect_filled(screen, CornerRadius::ZERO, scrim);
            window_drag_area(ui, screen.with_max_y(screen.top() + CAPTION_H), "title_bar");
            resp.clicked()
        })
        .inner
}

/// Draws a dimmed centered modal card overlay and returns the inner value.
pub fn modal_card<R>(
    ctx: &egui::Context,
    theme: &Theme,
    id: &str,
    size: Vec2,
    corner_radius: u8,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> (egui::InnerResponse<R>, bool) {
    let screen = ctx.screen_rect();
    let backdrop_clicked = modal_backdrop(ctx, theme, id);

    let card_w = size.x.min((screen.width() - 32.0).max(360.0));
    let card_h = size.y.min((screen.height() - 32.0).max(320.0));
    let pos = pos2(
        screen.center().x - card_w * 0.5,
        screen.center().y - card_h * 0.5,
    );

    let area_resp = egui::Area::new(Id::new(id))
        .order(egui::Order::Foreground)
        .fade_in(false)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let inner = Frame::new()
                .fill(theme.surface)
                .stroke(Stroke::new(1.0_f32,
                    if theme.dark {
                        with_alpha(Color32::WHITE, 0.11)
                    } else {
                        Color32::from_black_alpha(22)
                    },
                ))
                .corner_radius(CornerRadius::same(corner_radius))
                .shadow(Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(if theme.dark { 140 } else { 52 }),
                })
                .show(ui, |ui| {
                    ui.set_min_size(vec2(card_w, card_h));
                    ui.set_max_size(vec2(card_w, card_h));
                    add_contents(ui)
                });
            inner.inner
        });

    (area_resp, backdrop_clicked)
}

/// Extracts hostname from an HTTP(S) URL string without pulling `url` as a direct dependency.
pub fn extract_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (_, rest) = trimmed.split_once("://")?;
    let auth = rest.split(['/', '?', '#']).next()?;
    let host_part = auth.rsplit('@').next()?;
    if host_part.starts_with('[') {
        let end = host_part.find(']')?;
        Some(host_part[..=end].to_string())
    } else {
        let h = host_part.split(':').next()?;
        if h.is_empty() { None } else { Some(h.to_string()) }
    }
}

pub fn is_loopback_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1" | "[::1]"
    )
}

pub fn elided_galley(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    // Enough for any of the fixed-width panels, without laying out a whole dictation every frame.
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    let mut job = LayoutJob::simple_singleline(line, font, color);
    job.wrap = TextWrapping::truncate_at_width(max_width);
    painter.layout_job(job)
}

/// One line of text, cut with `…` at `max_width`. Unlike `Label::truncate` it never opens a tooltip,
/// which would not fit into the small floating windows.
pub fn elided_line(ui: &mut Ui, text: &str, font: egui::FontId, color: Color32, max_width: f32) -> Response {
    let galley = elided_galley(ui.painter(), text, font, color, max_width);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, color);
    }
    resp
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let prefix: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
