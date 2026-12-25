//! The surfaces of the pearl look: porcelain for what can be pressed or read, and the pearl's own colours for
//! what is lit. Same numbers as `PorcelainGround` and `primaryFill` on the Mac.
use egui::{
    epaint::RectShape, vec2, Color32, ColorImage, CornerRadius, Frame, Id, Margin, Painter, Rect, Shadow, Shape, Stroke, TextureHandle, TextureId,
    TextureOptions, Ui,
};

use crate::theme::{lerp_color, with_alpha, FloatingChrome, Theme};

/// Size of a gradient's texture.
const N: usize = 48;

#[derive(Clone, Copy, Hash)]
enum Brush {
    Glow,
    Porcelain,
    /// The light on the rim, already lying on the porcelain.
    Rim,
    /// White light from the upper left, on a switch.
    Sheen,
}

fn colour_at(stops: &[Color32], t: f32) -> Color32 {
    let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (x as usize).min(stops.len() - 2);
    lerp_color(stops[i], stops[i + 1], x - i as f32)
}

/// A small picture of the gradient. As a texture it keeps the smooth corners of a filled rectangle.
fn brush(ctx: &egui::Context, theme: &Theme, brush: Brush) -> TextureId {
    let key = Id::new(("porcelain", brush, theme.pearl.index(), theme.dark));
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return texture.id();
    }
    let [top, low] = theme.porcelain();
    let rim = |t: f32| with_alpha(Color32::WHITE, if theme.dark { 0.10 - 0.08 * t } else { 1.0 - 0.8 * t });
    let over = |light: Color32, ground: Color32| lerp_color(ground, Color32::WHITE, f32::from(light.a()) / 255.0);
    let at = |x: f32, y: f32| match brush {
        Brush::Glow => colour_at(&theme.glow(), x + y),
        Brush::Porcelain => lerp_color(top, low, y),
        Brush::Rim => over(rim(y), lerp_color(top, low, y)),
        Brush::Sheen => with_alpha(Color32::WHITE, 0.28 * (1.0 - x - y)),
    };
    let image = ColorImage {
        size: [N, N],
        pixels: (0..N * N).map(|i| at((i % N) as f32 / (N - 1) as f32, (i / N) as f32 / (N - 1) as f32)).collect(),
    };
    let texture = ctx.load_texture("porcelain", image, TextureOptions::LINEAR);
    let id = texture.id();
    ctx.data_mut(|d| d.insert_temp(key, texture));
    id
}

fn textured(p: &Painter, theme: &Theme, rect: Rect, radius: CornerRadius, of: Brush, alpha: f32) -> Shape {
    // From corner to corner, across the diagonal the rectangle really has.
    let (w, h) = (rect.width().powi(2), rect.height().powi(2));
    let end = match of {
        Brush::Glow | Brush::Sheen => vec2(w, h) / (w + h).max(1.0),
        Brush::Porcelain | Brush::Rim => vec2(1.0, 1.0),
    };
    // The first and last colours are in the middle of the outer texels.
    let n = N as f32;
    let uv = Rect::from_min_size(egui::pos2(0.5 / n, 0.5 / n), end * ((n - 1.0) / n));
    RectShape::filled(rect, radius, with_alpha(Color32::WHITE, alpha)).with_texture(brush(p.ctx(), theme, of), uv).into()
}

/// All of a capsule's corners, whatever its height.
pub fn capsule(rect: Rect) -> CornerRadius {
    CornerRadius::same((rect.height() * 0.5).ceil().clamp(0.0, 255.0) as u8)
}

fn shades(theme: &Theme) -> [Shadow; 2] {
    let shade = |alpha_light: f32, alpha_dark: f32| {
        if theme.dark { with_alpha(Color32::BLACK, alpha_dark) } else { with_alpha(Color32::from_rgb(51, 43, 82), alpha_light) }
    };
    [
        Shadow { offset: [0, 5], blur: 22, spread: 0, color: shade(0.075, 0.30) },
        Shadow { offset: [0, 1], blur: 2, spread: 0, color: shade(0.13, 0.45) },
    ]
}

/// White or, at night, a little lighter than the ground; lit from above, with a soft shadow.
pub fn porcelain(p: &Painter, theme: &Theme, rect: Rect, radius: impl Into<CornerRadius>) -> Shape {
    let radius = radius.into();
    let mut shapes: Vec<Shape> = shades(theme).iter().map(|shade| shade.as_shape(rect, radius).into()).collect();
    shapes.push(textured(p, theme, rect, radius, Brush::Rim, 1.0));
    shapes.push(textured(p, theme, rect.shrink(1.0), radius - CornerRadius::same(1), Brush::Porcelain, 1.0));
    Shape::Vec(shapes)
}

/// A key that is lit: the colours of the pearl.
pub fn glow(p: &Painter, theme: &Theme, rect: Rect, radius: impl Into<CornerRadius>, alpha: f32) -> Shape {
    let radius = radius.into();
    let shade = Shadow { offset: [0, 1], blur: 3, spread: 0, color: with_alpha(Color32::BLACK, 0.12 * alpha) };
    let mut shapes = vec![shade.as_shape(rect, radius).into(), textured(p, theme, rect, radius, Brush::Glow, alpha)];
    // 月白 is as white as what it lies on.
    if !theme.dark {
        shapes.push(RectShape::stroke(rect, radius, Stroke::new(1.0_f32, with_alpha(theme.ink, 0.07 * alpha)), egui::StrokeKind::Inside).into());
    }
    Shape::Vec(shapes)
}

/// What a filled control lies on: the pearl's colours, or the plain colour of the other palettes.
pub fn primary(p: &Painter, theme: &Theme, rect: Rect, radius: impl Into<CornerRadius>) -> Shape {
    if theme.is_pearl() { glow(p, theme, rect, radius, 1.0) } else { RectShape::filled(rect, radius, theme.accent_button_bg).into() }
}

pub fn sheen(p: &Painter, theme: &Theme, rect: Rect, alpha: f32) -> Shape {
    textured(p, theme, rect, capsule(rect), Brush::Sheen, alpha)
}

/// The tray in which keys of a group lie.
pub fn tray(p: &Painter, theme: &Theme, rect: Rect, radius: u8) {
    p.rect_filled(rect, CornerRadius::same(radius), with_alpha(theme.ink, 0.055));
}

/// A frame on porcelain. Used in place of `Frame::show`, since the ground is not a plain colour.
pub fn porcelain_frame<R>(ui: &mut Ui, theme: &Theme, radius: u8, margin: Margin, contents: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let ground = ui.painter().add(Shape::Noop);
    let inner = Frame::new().inner_margin(margin).show(ui, contents);
    ui.painter().set(ground, porcelain(ui.painter(), theme, inner.response.rect, CornerRadius::same(radius)));
    inner
}

/// The frame of a small floating bar. `meaning`: a line around it that says something, such as "done".
pub fn pill_frame<R>(ui: &mut Ui, theme: &Theme, meaning: Option<Color32>, margin: Margin, contents: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let ground = ui.painter().add(Shape::Noop);
    let frame = Frame::new().corner_radius(theme.floating_radius(28)).inner_margin(margin);
    if !theme.is_pearl() || theme.floating_chrome != FloatingChrome::Painted {
        let border = meaning.unwrap_or(theme.floating_border());
        let frame = frame.fill(theme.hud_background).stroke(theme.floating_stroke(border)).shadow(theme.floating_shadow(theme.hud_shadow()));
        return frame.show(ui, contents);
    }
    let inner = frame.stroke(Stroke::new(1.0_f32, meaning.unwrap_or(Color32::TRANSPARENT))).show(ui, contents);
    let rect = inner.response.rect;
    ui.painter().set(ground, porcelain(ui.painter(), theme, rect, capsule(rect)));
    inner
}

/// A drop-down that looks like a key. `combo` shows the `ComboBox` and says where it is.
pub fn porcelain_combo<R>(ui: &mut Ui, theme: &Theme, combo: impl FnOnce(&mut Ui) -> egui::InnerResponse<R>) -> egui::InnerResponse<R> {
    // The list that opens gets the ordinary colours back from the context's style.
    if !theme.is_pearl() {
        return combo(ui);
    }
    let ground = ui.painter().add(Shape::Noop);
    let inner = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            for look in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                look.weak_bg_fill = Color32::TRANSPARENT;
                look.bg_fill = Color32::TRANSPARENT;
                look.bg_stroke = Stroke::NONE;
            }
            combo(ui)
        })
        .inner;
    ui.painter().set(ground, porcelain(ui.painter(), theme, inner.response.rect, CornerRadius::same(9)));
    inner
}

/// The dot in front of the chosen one of several. Returns how far it moves the words.
pub fn mark_dot(p: &Painter, theme: &Theme, left_center: egui::Pos2) {
    p.circle_filled(left_center + vec2(2.5, 0.0), 2.5, theme.mark());
}
