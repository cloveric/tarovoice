use std::f32::consts::{FRAC_PI_2, PI, TAU};

use egui::epaint::{CubicBezierShape, PathShape, QuadraticBezierShape};
use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use qingyu_core::{ASREngineMode, EngineLocation, LexiconCategory};

use crate::theme::with_alpha;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Home,
    Suggest,
    Lexicon,
    Associations,
    Modes,
    Engines,
    Theme,
    History,
    Permissions,
    Mic,
    MicOff,
    Stop,
    Laptop,
    Cloud,
    Flame,
    Sparkles,
    Waveform,
    Cpu,
    Bolt,
    Broadcast,
    Sliders,
    Check,
    CheckCircle,
    PauseCircle,
    CircleOutline,
    X,
    XCircle,
    Plus,
    Edit,
    Trash,
    Pin,
    PinFilled,
    Copy,
    Undo,
    Refresh,
    Search,
    Upload,
    Download,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    ArrowRight,
    ArrowLeft,
    ArrowUpRight,
    Globe,
    HelpCircle,
    MoreHorizontal,
    Shield,
    ShieldAlert,
    AlertTriangle,
    AlertCircle,
    Info,
    ExternalLink,
    Folder,
    Panel,
    Power,
    Sidebar,
    CornerDownLeft,
    Clock,
    TextCursor,
    Key,
    Lock,
    Volume,
    AlignLeft,
    Wand,
    Keyboard,
    RecordDot,
    Lightbulb,
    List,
    Swap,
    Star,
    Terminal,
    Blocks,
    Person,
    Quote,
    Contrast,
    Grid,
    Space,
    Scissors,
    Eye,
    Heart,
    Message,
    Clipboard,
    TextCheck,
    More,
}

pub fn icon_for_provider(mode: ASREngineMode) -> Icon {
    match mode {
        ASREngineMode::LocalQwenHTTP => Icon::Laptop,
        ASREngineMode::AliyunQwen => Icon::Cloud,
        ASREngineMode::VolcengineDoubao => Icon::Flame,
        ASREngineMode::GoogleGemini => Icon::Sparkles,
        ASREngineMode::GoogleCloudSTT => Icon::Broadcast,
        ASREngineMode::OpenAI => Icon::Waveform,
        ASREngineMode::Groq => Icon::Bolt,
        ASREngineMode::Deepgram => Icon::Volume,
        ASREngineMode::OpenAICompatibleCloud => Icon::Sliders,
    }
}

pub fn icon_for_location(loc: EngineLocation) -> Icon {
    match loc {
        EngineLocation::Local => Icon::Laptop,
        EngineLocation::Cloud => Icon::Cloud,
        EngineLocation::Simulated => Icon::Cpu,
    }
}

/// Allocates a square icon box and paints the vector icon centered inside it.
pub fn draw_icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui.painter(), rect, icon, color);
    }
    resp
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s * 0.5, s * 0.5);
    let p = |x: f32, y: f32| pos2(o.x + x * s, o.y + y * s);
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(p(x, y), vec2(w * s, h * s));
    let lw = (s * 0.095).clamp(1.15, 2.2);
    let stroke = Stroke::new(lw, color);
    let thin = Stroke::new((lw * 0.85).max(1.0), color);
    let bold = Stroke::new((lw * 1.25).min(2.6), color);
    let cr = |f: f32| CornerRadius::same((f * s).round().clamp(1.0, 255.0) as u8);

    let line = |a: (f32, f32), b: (f32, f32), st: Stroke| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], st);
    };

    match icon {
        Icon::Home => {
            painter.add(Shape::line(vec![p(0.10, 0.48), p(0.50, 0.14), p(0.90, 0.48)], stroke));
            painter.add(Shape::line(vec![p(0.22, 0.40), p(0.22, 0.84), p(0.78, 0.84), p(0.78, 0.40)], stroke));
            painter.add(Shape::line(vec![p(0.41, 0.84), p(0.41, 0.60), p(0.59, 0.60), p(0.59, 0.84)], stroke));
        }
        Icon::Suggest => {
            painter.rect_stroke(r(0.12, 0.16, 0.76, 0.56), cr(0.14), stroke, StrokeKind::Inside);
            painter.add(Shape::line(vec![p(0.34, 0.70), p(0.24, 0.86), p(0.48, 0.70)], stroke));
            line((0.36, 0.36), (0.64, 0.36), thin);
            line((0.50, 0.30), (0.50, 0.58), thin);
            line((0.38, 0.48), (0.62, 0.48), thin);
        }
        Icon::Lexicon => {
            painter.rect_stroke(r(0.16, 0.18, 0.18, 0.64), cr(0.04), stroke, StrokeKind::Inside);
            painter.rect_stroke(r(0.40, 0.14, 0.18, 0.68), cr(0.04), stroke, StrokeKind::Inside);
            painter.add(Shape::convex_polygon(
                vec![p(0.64, 0.22), p(0.78, 0.18), p(0.86, 0.79), p(0.72, 0.82)],
                Color32::TRANSPARENT,
                stroke,
            ));
        }
        Icon::Associations => {
            painter.rect_stroke(r(0.16, 0.32, 0.68, 0.50), cr(0.12), stroke, StrokeKind::Inside);
            line((0.26, 0.20), (0.74, 0.20), thin);
            line((0.50, 0.44), (0.50, 0.70), stroke);
            line((0.37, 0.57), (0.63, 0.57), stroke);
        }
        Icon::Modes | Icon::Sliders => {
            for &(y, kx) in &[(0.28, 0.34), (0.50, 0.66), (0.72, 0.42)] {
                line((0.14, y), (kx - 0.08, y), stroke);
                line((kx + 0.08, y), (0.86, y), stroke);
                painter.circle_stroke(p(kx, y), s * 0.075, stroke);
            }
        }
        Icon::Engines => {
            for &(x, h) in &[(0.18, 0.22), (0.31, 0.46), (0.44, 0.30)] {
                line((x, 0.50 - h * 0.5), (x, 0.50 + h * 0.5), stroke);
            }
            painter.circle_stroke(p(0.64, 0.46), s * 0.15, stroke);
            line((0.75, 0.57), (0.87, 0.70), bold);
        }
        Icon::History => {
            paint_arc(painter, p(0.52, 0.50), s * 0.34, -0.75 * PI, 0.9 * PI, stroke, 20);
            painter.add(Shape::line(vec![p(0.18, 0.22), p(0.20, 0.40), p(0.38, 0.36)], stroke));
            line((0.52, 0.31), (0.52, 0.51), stroke);
            line((0.52, 0.51), (0.66, 0.59), stroke);
        }
        Icon::Clock => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.36, stroke);
            line((0.5, 0.28), (0.5, 0.52), stroke);
            line((0.5, 0.52), (0.67, 0.60), stroke);
        }
        Icon::Permissions => {
            // Raised palm outline (clean geometric silhouette)
            painter.rect_stroke(r(0.28, 0.44, 0.44, 0.42), cr(0.14), stroke, StrokeKind::Inside);
            for &(x, top) in &[(0.34, 0.22), (0.46, 0.15), (0.58, 0.18), (0.68, 0.27)] {
                line((x, top), (x, 0.47), stroke);
            }
            line((0.28, 0.62), (0.18, 0.48), stroke);
        }
        Icon::Mic => {
            painter.rect_filled(r(0.36, 0.14, 0.28, 0.46), cr(0.14), color);
            paint_arc(painter, p(0.50, 0.46), s * 0.26, 0.0, PI, stroke, 18);
            line((0.50, 0.72), (0.50, 0.87), stroke);
            line((0.36, 0.87), (0.64, 0.87), stroke);
        }
        Icon::MicOff => {
            painter.rect_stroke(r(0.36, 0.14, 0.28, 0.46), cr(0.14), stroke, StrokeKind::Inside);
            paint_arc(painter, p(0.50, 0.46), s * 0.26, 0.15, PI - 0.15, stroke, 16);
            line((0.50, 0.72), (0.50, 0.87), stroke);
            line((0.18, 0.18), (0.82, 0.82), bold);
        }
        Icon::Stop => {
            painter.rect_filled(r(0.24, 0.24, 0.52, 0.52), cr(0.12), color);
        }
        Icon::Laptop => {
            painter.rect_stroke(r(0.18, 0.22, 0.64, 0.46), cr(0.08), stroke, StrokeKind::Inside);
            line((0.10, 0.76), (0.90, 0.76), bold);
        }
        Icon::Cloud => {
            let pts = vec![
                p(0.28, 0.74),
                p(0.73, 0.74),
                p(0.84, 0.68),
                p(0.86, 0.56),
                p(0.78, 0.46),
                p(0.68, 0.45),
                p(0.61, 0.30),
                p(0.45, 0.26),
                p(0.33, 0.36),
                p(0.30, 0.48),
                p(0.19, 0.52),
                p(0.16, 0.63),
                p(0.21, 0.72),
            ];
            painter.add(PathShape::closed_line(pts, stroke));
        }
        Icon::Flame => {
            let pts = vec![
                p(0.50, 0.14),
                p(0.66, 0.34),
                p(0.76, 0.52),
                p(0.74, 0.70),
                p(0.62, 0.84),
                p(0.50, 0.86),
                p(0.36, 0.82),
                p(0.25, 0.68),
                p(0.26, 0.50),
                p(0.38, 0.34),
            ];
            painter.add(PathShape::closed_line(pts, stroke));
            let inner = vec![p(0.50, 0.48), p(0.59, 0.62), p(0.54, 0.74), p(0.44, 0.74), p(0.41, 0.62)];
            painter.add(PathShape::closed_line(inner, thin));
        }
        Icon::Sparkles => {
            let star = vec![
                p(0.50, 0.12),
                p(0.58, 0.40),
                p(0.86, 0.48),
                p(0.58, 0.56),
                p(0.50, 0.84),
                p(0.42, 0.56),
                p(0.14, 0.48),
                p(0.42, 0.40),
            ];
            painter.add(Shape::Path(PathShape {
                points: star,
                closed: true,
                fill: with_alpha(color, 0.18),
                stroke: stroke.into(),
            }));
            line((0.78, 0.16), (0.78, 0.28), thin);
            line((0.72, 0.22), (0.84, 0.22), thin);
        }
        Icon::Waveform => {
            for &(x, h) in &[(0.18, 0.20), (0.34, 0.50), (0.50, 0.74), (0.66, 0.44), (0.82, 0.22)] {
                line((x, 0.50 - h * 0.5), (x, 0.50 + h * 0.5), stroke);
            }
        }
        Icon::Cpu => {
            painter.rect_stroke(r(0.28, 0.28, 0.44, 0.44), cr(0.08), stroke, StrokeKind::Inside);
            painter.rect_filled(r(0.41, 0.41, 0.18, 0.18), cr(0.03), color);
            for &t in &[0.40, 0.60] {
                line((t, 0.14), (t, 0.26), thin);
                line((t, 0.74), (t, 0.86), thin);
                line((0.14, t), (0.26, t), thin);
                line((0.74, t), (0.86, t), thin);
            }
        }
        Icon::Bolt => {
            let pts = vec![
                p(0.56, 0.12),
                p(0.24, 0.54),
                p(0.49, 0.54),
                p(0.43, 0.88),
                p(0.76, 0.44),
                p(0.51, 0.44),
            ];
            painter.add(PathShape::closed_line(pts, stroke));
        }
        Icon::Broadcast => {
            painter.circle_filled(p(0.5, 0.5), s * 0.08, color);
            for &rad in &[0.21, 0.35] {
                paint_arc(painter, p(0.5, 0.5), s * rad, -0.75, 0.75, thin, 12);
                paint_arc(painter, p(0.5, 0.5), s * rad, PI - 0.75, PI + 0.75, thin, 12);
            }
        }
        Icon::Volume => {
            let body = vec![p(0.18, 0.39), p(0.35, 0.39), p(0.54, 0.22), p(0.54, 0.78), p(0.35, 0.61), p(0.18, 0.61)];
            painter.add(PathShape::closed_line(body, stroke));
            paint_arc(painter, p(0.56, 0.50), s * 0.18, -0.75, 0.75, thin, 10);
            paint_arc(painter, p(0.56, 0.50), s * 0.30, -0.75, 0.75, thin, 12);
        }
        Icon::Check => {
            painter.add(Shape::line(vec![p(0.20, 0.52), p(0.42, 0.74), p(0.82, 0.28)], bold));
        }
        Icon::CheckCircle => {
            painter.circle_filled(p(0.5, 0.5), s * 0.40, color);
            let check_color = if color.r() as u16 + color.g() as u16 + color.b() as u16 > 420 {
                Color32::from_rgb(20, 20, 20)
            } else {
                Color32::WHITE
            };
            painter.add(Shape::line(
                vec![p(0.31, 0.51), p(0.45, 0.65), p(0.71, 0.36)],
                Stroke::new(lw * 1.1, check_color),
            ));
        }
        Icon::PauseCircle => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.37, stroke);
            line((0.40, 0.34), (0.40, 0.66), stroke);
            line((0.60, 0.34), (0.60, 0.66), stroke);
        }
        Icon::CircleOutline => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.38, stroke);
        }
        Icon::X => {
            line((0.24, 0.24), (0.76, 0.76), stroke);
            line((0.76, 0.24), (0.24, 0.76), stroke);
        }
        Icon::XCircle => {
            painter.circle_filled(p(0.5, 0.5), s * 0.38, with_alpha(color, 0.22));
            line((0.34, 0.34), (0.66, 0.66), stroke);
            line((0.66, 0.34), (0.34, 0.66), stroke);
        }
        Icon::Plus => {
            line((0.50, 0.20), (0.50, 0.80), bold);
            line((0.20, 0.50), (0.80, 0.50), bold);
        }
        Icon::Edit => {
            painter.add(PathShape::closed_line(
                vec![p(0.20, 0.80), p(0.25, 0.60), p(0.68, 0.17), p(0.83, 0.32), p(0.40, 0.75)],
                stroke,
            ));
            line((0.58, 0.27), (0.73, 0.42), thin);
        }
        Icon::Trash => {
            line((0.18, 0.28), (0.82, 0.28), stroke);
            line((0.38, 0.18), (0.62, 0.18), stroke);
            painter.rect_stroke(r(0.26, 0.28, 0.48, 0.56), cr(0.06), stroke, StrokeKind::Inside);
            line((0.42, 0.42), (0.42, 0.70), thin);
            line((0.58, 0.42), (0.58, 0.70), thin);
        }
        Icon::Pin => {
            line((0.34, 0.22), (0.66, 0.22), stroke);
            line((0.40, 0.22), (0.36, 0.48), stroke);
            line((0.60, 0.22), (0.64, 0.48), stroke);
            line((0.26, 0.54), (0.74, 0.54), stroke);
            line((0.50, 0.54), (0.50, 0.84), stroke);
        }
        Icon::PinFilled => {
            painter.rect_filled(r(0.35, 0.20, 0.30, 0.26), cr(0.05), color);
            painter.rect_filled(r(0.24, 0.46, 0.52, 0.11), cr(0.04), color);
            line((0.50, 0.57), (0.50, 0.85), bold);
        }
        Icon::Copy => {
            painter.rect_stroke(r(0.36, 0.16, 0.46, 0.52), cr(0.08), stroke, StrokeKind::Inside);
            painter.add(Shape::line(
                vec![p(0.36, 0.32), p(0.20, 0.32), p(0.20, 0.84), p(0.64, 0.84), p(0.64, 0.68)],
                stroke,
            ));
        }
        Icon::Undo => {
            painter.add(Shape::line(vec![p(0.34, 0.24), p(0.16, 0.40), p(0.34, 0.56)], stroke));
            line((0.18, 0.40), (0.62, 0.40), stroke);
            paint_arc(painter, p(0.62, 0.59), s * 0.19, -FRAC_PI_2, FRAC_PI_2, stroke, 12);
            line((0.62, 0.78), (0.36, 0.78), stroke);
        }
        Icon::Refresh => {
            paint_arc(painter, p(0.5, 0.5), s * 0.32, -0.35, 1.55 * PI, stroke, 20);
            painter.add(Shape::line(vec![p(0.66, 0.18), p(0.80, 0.34), p(0.60, 0.38)], stroke));
        }
        Icon::Search => {
            painter.circle_stroke(p(0.45, 0.45), s * 0.27, stroke);
            line((0.64, 0.64), (0.85, 0.85), bold);
        }
        Icon::Upload => {
            line((0.50, 0.62), (0.50, 0.18), stroke);
            painter.add(Shape::line(vec![p(0.32, 0.34), p(0.50, 0.16), p(0.68, 0.34)], stroke));
            painter.add(Shape::line(vec![p(0.18, 0.58), p(0.18, 0.82), p(0.82, 0.82), p(0.82, 0.58)], stroke));
        }
        Icon::Download => {
            line((0.50, 0.18), (0.50, 0.62), stroke);
            painter.add(Shape::line(vec![p(0.32, 0.46), p(0.50, 0.64), p(0.68, 0.46)], stroke));
            painter.add(Shape::line(vec![p(0.18, 0.58), p(0.18, 0.82), p(0.82, 0.82), p(0.82, 0.58)], stroke));
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(vec![p(0.24, 0.38), p(0.50, 0.64), p(0.76, 0.38)], stroke));
        }
        Icon::ChevronUp => {
            painter.add(Shape::line(vec![p(0.24, 0.62), p(0.50, 0.36), p(0.76, 0.62)], stroke));
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(vec![p(0.38, 0.24), p(0.64, 0.50), p(0.38, 0.76)], stroke));
        }
        Icon::ArrowRight => {
            line((0.20, 0.50), (0.78, 0.50), stroke);
            painter.add(Shape::line(vec![p(0.56, 0.28), p(0.80, 0.50), p(0.56, 0.72)], stroke));
        }
        Icon::ArrowLeft => {
            line((0.80, 0.50), (0.22, 0.50), stroke);
            painter.add(Shape::line(vec![p(0.44, 0.28), p(0.20, 0.50), p(0.44, 0.72)], stroke));
        }
        Icon::ArrowUpRight => {
            line((0.24, 0.76), (0.76, 0.24), stroke);
            painter.add(Shape::line(vec![p(0.40, 0.24), p(0.76, 0.24), p(0.76, 0.60)], stroke));
        }
        Icon::Globe => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.36, stroke);
            line((0.14, 0.50), (0.86, 0.50), thin);
            line((0.50, 0.14), (0.50, 0.86), thin);
            paint_ellipse_stroke(painter, p(0.5, 0.5), s * 0.18, s * 0.36, thin, 20);
        }
        Icon::HelpCircle => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.38, stroke);
            // Screen coordinates are +y down, so negative angles trace the top arch of '?'.
            paint_arc(painter, p(0.50, 0.39), s * 0.13, -PI * 0.88, PI * 0.22, stroke, 14);
            painter.add(Shape::line(vec![p(0.60, 0.46), p(0.50, 0.53), p(0.50, 0.59)], stroke));
            painter.circle_filled(p(0.50, 0.70), s * 0.055, color);
        }
        Icon::MoreHorizontal => {
            for &x in &[0.24, 0.50, 0.76] {
                painter.circle_filled(p(x, 0.50), s * 0.075, color);
            }
        }
        Icon::Shield => {
            let pts = vec![p(0.50, 0.12), p(0.82, 0.24), p(0.80, 0.54), p(0.50, 0.86), p(0.20, 0.54), p(0.18, 0.24)];
            painter.add(PathShape::closed_line(pts, stroke));
            painter.add(Shape::line(vec![p(0.36, 0.49), p(0.47, 0.60), p(0.66, 0.39)], thin));
        }
        Icon::ShieldAlert => {
            let pts = vec![p(0.50, 0.12), p(0.82, 0.24), p(0.80, 0.54), p(0.50, 0.86), p(0.20, 0.54), p(0.18, 0.24)];
            painter.add(PathShape::closed_line(pts, stroke));
            line((0.50, 0.32), (0.50, 0.54), stroke);
            painter.circle_filled(p(0.50, 0.66), s * 0.055, color);
        }
        Icon::AlertTriangle => {
            let pts = vec![p(0.50, 0.14), p(0.88, 0.82), p(0.12, 0.82)];
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            let fg = if color.r() as u16 + color.g() as u16 + color.b() as u16 > 420 {
                Color32::from_rgb(20, 20, 20)
            } else {
                Color32::WHITE
            };
            painter.line_segment([p(0.50, 0.38), p(0.50, 0.59)], Stroke::new(lw, fg));
            painter.circle_filled(p(0.50, 0.71), s * 0.055, fg);
        }
        Icon::AlertCircle => {
            painter.circle_filled(p(0.5, 0.5), s * 0.40, color);
            let fg = if color.r() as u16 + color.g() as u16 + color.b() as u16 > 420 {
                Color32::from_rgb(20, 20, 20)
            } else {
                Color32::WHITE
            };
            painter.line_segment([p(0.50, 0.29), p(0.50, 0.56)], Stroke::new(lw * 1.05, fg));
            painter.circle_filled(p(0.50, 0.70), s * 0.06, fg);
        }
        Icon::Info => {
            painter.circle_filled(p(0.5, 0.5), s * 0.39, color);
            let fg = if color.r() as u16 + color.g() as u16 + color.b() as u16 > 420 {
                Color32::from_rgb(20, 20, 20)
            } else {
                Color32::WHITE
            };
            painter.circle_filled(p(0.50, 0.31), s * 0.055, fg);
            painter.line_segment([p(0.50, 0.45), p(0.50, 0.71)], Stroke::new(lw * 1.05, fg));
        }
        Icon::ExternalLink => {
            painter.rect_stroke(r(0.16, 0.22, 0.62, 0.62), cr(0.09), stroke, StrokeKind::Inside);
            line((0.46, 0.54), (0.84, 0.16), stroke);
            painter.add(Shape::line(vec![p(0.58, 0.16), p(0.84, 0.16), p(0.84, 0.42)], stroke));
        }
        Icon::Folder => {
            let pts = vec![
                p(0.14, 0.28),
                p(0.40, 0.28),
                p(0.48, 0.38),
                p(0.86, 0.38),
                p(0.86, 0.78),
                p(0.14, 0.78),
            ];
            painter.add(PathShape::closed_line(pts, stroke));
        }
        Icon::Panel => {
            painter.rect_stroke(r(0.12, 0.18, 0.76, 0.64), cr(0.10), stroke, StrokeKind::Inside);
            line((0.12, 0.36), (0.88, 0.36), thin);
        }
        Icon::Power => {
            line((0.50, 0.14), (0.50, 0.50), bold);
            paint_arc(painter, p(0.50, 0.52), s * 0.30, -0.82, PI + 0.82, stroke, 18);
        }
        Icon::Sidebar => {
            painter.rect_stroke(r(0.12, 0.18, 0.76, 0.64), cr(0.10), stroke, StrokeKind::Inside);
            line((0.40, 0.18), (0.40, 0.82), stroke);
        }
        Icon::CornerDownLeft => {
            painter.add(Shape::line(vec![p(0.76, 0.22), p(0.76, 0.58), p(0.24, 0.58)], stroke));
            painter.add(Shape::line(vec![p(0.42, 0.40), p(0.22, 0.58), p(0.42, 0.76)], stroke));
        }
        Icon::TextCursor => {
            line((0.42, 0.18), (0.58, 0.18), stroke);
            line((0.50, 0.18), (0.50, 0.82), stroke);
            line((0.42, 0.82), (0.58, 0.82), stroke);
            line((0.20, 0.42), (0.34, 0.42), thin);
            line((0.27, 0.42), (0.27, 0.68), thin);
        }
        Icon::Key => {
            painter.circle_stroke(p(0.32, 0.50), s * 0.16, stroke);
            line((0.48, 0.50), (0.86, 0.50), stroke);
            line((0.72, 0.50), (0.72, 0.64), stroke);
            line((0.84, 0.50), (0.84, 0.62), stroke);
        }
        Icon::Lock => {
            painter.rect_filled(r(0.22, 0.46, 0.56, 0.40), cr(0.08), color);
            paint_arc(painter, p(0.50, 0.44), s * 0.17, PI, TAU, stroke, 14);
        }
        Icon::AlignLeft => {
            line((0.16, 0.28), (0.84, 0.28), stroke);
            line((0.16, 0.50), (0.64, 0.50), stroke);
            line((0.16, 0.72), (0.76, 0.72), stroke);
        }
        Icon::Wand => {
            line((0.20, 0.80), (0.76, 0.24), bold);
            line((0.62, 0.14), (0.62, 0.24), thin);
            line((0.80, 0.42), (0.88, 0.42), thin);
            line((0.42, 0.20), (0.48, 0.26), thin);
        }
        Icon::Keyboard => {
            painter.rect_stroke(r(0.10, 0.24, 0.80, 0.52), cr(0.09), stroke, StrokeKind::Inside);
            for &x in &[0.24, 0.40, 0.56, 0.72] {
                painter.circle_filled(p(x, 0.42), s * 0.04, color);
            }
            line((0.30, 0.60), (0.70, 0.60), thin);
        }
        Icon::RecordDot => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.38, stroke);
            painter.circle_filled(p(0.5, 0.5), s * 0.20, color);
        }
        Icon::Lightbulb => {
            paint_arc(painter, p(0.50, 0.40), s * 0.24, 0.75 * PI, 2.25 * PI, stroke, 16);
            line((0.38, 0.62), (0.62, 0.62), stroke);
            line((0.40, 0.74), (0.60, 0.74), thin);
            line((0.44, 0.84), (0.56, 0.84), thin);
        }
        Icon::Theme => {
            painter.circle_stroke(p(0.50, 0.52), s * 0.36, stroke);
            painter.circle_filled(p(0.36, 0.42), s * 0.055, color);
            painter.circle_filled(p(0.50, 0.34), s * 0.055, color);
            painter.circle_filled(p(0.64, 0.42), s * 0.055, color);
            painter.circle_filled(p(0.38, 0.58), s * 0.055, color);
            painter.circle_stroke(p(0.60, 0.62), s * 0.075, stroke);
        }
        Icon::List => {
            for &y in &[0.28, 0.50, 0.72] {
                painter.circle_filled(p(0.22, y), s * 0.055, color);
                line((0.38, y), (0.84, y), stroke);
            }
        }
        Icon::Swap => {
            line((0.16, 0.34), (0.82, 0.34), stroke);
            painter.add(Shape::line(vec![p(0.34, 0.16), p(0.16, 0.34), p(0.34, 0.52)], stroke));
            line((0.18, 0.68), (0.84, 0.68), stroke);
            painter.add(Shape::line(vec![p(0.66, 0.50), p(0.84, 0.68), p(0.66, 0.86)], stroke));
        }
        Icon::Star => {
            let points = (0..10)
                .map(|i| {
                    let (angle, far) = (i as f32 * PI / 5.0 - FRAC_PI_2, if i % 2 == 0 { 0.40 } else { 0.175 });
                    p(0.5 + far * angle.cos(), 0.53 + far * angle.sin())
                })
                .collect();
            painter.add(PathShape::closed_line(points, stroke));
        }
        Icon::Terminal => {
            painter.rect_stroke(r(0.12, 0.18, 0.76, 0.64), cr(0.10), stroke, StrokeKind::Inside);
            painter.add(Shape::line(vec![p(0.27, 0.36), p(0.41, 0.48), p(0.27, 0.60)], thin));
            line((0.50, 0.62), (0.68, 0.62), thin);
        }
        Icon::Blocks => {
            painter.rect_stroke(r(0.12, 0.18, 0.34, 0.64), cr(0.08), stroke, StrokeKind::Inside);
            painter.rect_stroke(r(0.56, 0.18, 0.32, 0.26), cr(0.07), stroke, StrokeKind::Inside);
            painter.rect_stroke(r(0.56, 0.56, 0.32, 0.26), cr(0.07), stroke, StrokeKind::Inside);
        }
        Icon::Person => {
            painter.circle_stroke(p(0.50, 0.34), s * 0.16, stroke);
            paint_arc(painter, p(0.50, 0.86), s * 0.30, -PI, 0.0, stroke, 16);
        }
        Icon::Contrast => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.36, stroke);
            let half = (0..=16).map(|i| FRAC_PI_2 + PI * i as f32 / 16.0).map(|a| p(0.5 + 0.36 * a.cos(), 0.5 + 0.36 * a.sin())).collect();
            painter.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Grid => {
            for (x, y) in [(0.16, 0.16), (0.55, 0.16), (0.16, 0.55), (0.55, 0.55)] {
                painter.rect_stroke(r(x, y, 0.29, 0.29), cr(0.06), stroke, StrokeKind::Inside);
            }
        }
        Icon::Space => {
            painter.add(Shape::line(vec![p(0.16, 0.44), p(0.16, 0.66), p(0.84, 0.66), p(0.84, 0.44)], stroke));
        }
        Icon::Scissors => {
            painter.circle_stroke(p(0.26, 0.28), s * 0.11, stroke);
            painter.circle_stroke(p(0.26, 0.72), s * 0.11, stroke);
            line((0.35, 0.35), (0.86, 0.74), stroke);
            line((0.35, 0.65), (0.86, 0.26), stroke);
        }
        Icon::Eye => {
            let lid = |up: f32| (0..=12).map(|i| i as f32 / 12.0).map(|t| p(0.10 + 0.80 * t, 0.50 + up * 0.26 * (PI * t).sin())).collect();
            painter.add(Shape::line(lid(-1.0), stroke));
            painter.add(Shape::line(lid(1.0), stroke));
            painter.circle_stroke(p(0.5, 0.5), s * 0.12, stroke);
        }
        Icon::Heart => {
            let points = (0..28)
                .map(|i| TAU * i as f32 / 28.0)
                .map(|a| {
                    let y = 13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos();
                    p(0.5 + 0.0235 * 16.0 * a.sin().powi(3), 0.48 - 0.0235 * y)
                })
                .collect();
            painter.add(PathShape::closed_line(points, stroke));
        }
        Icon::Message => {
            painter.rect_stroke(r(0.12, 0.18, 0.76, 0.52), cr(0.14), stroke, StrokeKind::Inside);
            painter.add(Shape::line(vec![p(0.30, 0.69), p(0.30, 0.86), p(0.48, 0.69)], stroke));
        }
        Icon::Clipboard => {
            painter.rect_stroke(r(0.22, 0.20, 0.56, 0.66), cr(0.08), stroke, StrokeKind::Inside);
            painter.rect_filled(r(0.36, 0.12, 0.28, 0.16), cr(0.05), color);
            line((0.35, 0.46), (0.65, 0.46), thin);
            line((0.35, 0.62), (0.56, 0.62), thin);
        }
        Icon::More => {
            for x in [0.2, 0.5, 0.8] {
                painter.circle_filled(p(x, 0.5), s * 0.075, color);
            }
        }
        Icon::TextCheck => {
            line((0.14, 0.28), (0.82, 0.28), stroke);
            line((0.14, 0.50), (0.52, 0.50), stroke);
            line((0.14, 0.72), (0.40, 0.72), stroke);
            painter.add(Shape::line(vec![p(0.54, 0.68), p(0.66, 0.80), p(0.88, 0.52)], stroke));
        }
        Icon::Quote => {
            for x in [0.32, 0.68] {
                painter.circle_filled(p(x, 0.58), s * 0.10, color);
                paint_arc(painter, p(x + 0.06, 0.56), s * 0.16, -PI, -0.45 * PI, stroke, 8);
            }
        }
    }
}

pub fn icon_for_category(category: LexiconCategory) -> Icon {
    match category {
        LexiconCategory::General => Icon::AlignLeft,
        LexiconCategory::Tech => Icon::Terminal,
        LexiconCategory::Product => Icon::Blocks,
        LexiconCategory::PeopleBrand => Icon::Person,
        LexiconCategory::Phrase => Icon::Quote,
        LexiconCategory::Custom => Icon::Star,
    }
}

pub fn paint_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start: f32,
    end: f32,
    stroke: Stroke,
    steps: usize,
) {
    let steps = steps.max(4);
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start + (end - start) * t;
            pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(Shape::line(pts, stroke));
}

fn paint_ellipse_stroke(
    painter: &Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    stroke: Stroke,
    steps: usize,
) {
    let pts: Vec<Pos2> = (0..steps)
        .map(|i| {
            let a = TAU * (i as f32) / (steps as f32);
            pos2(center.x + rx * a.cos(), center.y + ry * a.sin())
        })
        .collect();
    painter.add(PathShape::closed_line(pts, stroke));
}

/// Crisp 8-tick rotating spinner matching macOS `ProgressView()`.
pub fn paint_spinner(painter: &Painter, rect: Rect, color: Color32, time_secs: f64) {
    let c = rect.center();
    let r_outer = rect.width().min(rect.height()) * 0.44;
    let r_inner = r_outer * 0.46;
    let ticks = 8;
    let active = ((time_secs * 8.0) as isize).rem_euclid(ticks) as usize;
    let lw = (r_outer * 0.28).clamp(1.6, 2.6);
    for i in 0..ticks as usize {
        let angle = -FRAC_PI_2 + TAU * (i as f32) / (ticks as f32);
        let dist = (active + ticks as usize - i) % ticks as usize;
        let alpha = 1.0 - (dist as f32 / ticks as f32) * 0.78;
        let a = pos2(c.x + r_inner * angle.cos(), c.y + r_inner * angle.sin());
        let b = pos2(c.x + r_outer * angle.cos(), c.y + r_outer * angle.sin());
        painter.line_segment([a, b], Stroke::new(lw, with_alpha(color, alpha)));
    }
}

/// Restrained monochrome TaroBird crest-and-bird silhouette for empty states.
pub fn paint_tarobird_silhouette(painter: &Painter, rect: Rect, tint: Color32) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s * 0.5, s * 0.5);
    let p = |x: f32, y: f32| pos2(o.x + x * s, o.y + y * s);
    let c = with_alpha(tint, 0.50);

    // Body ellipse
    let body_pts: Vec<Pos2> = (0..24)
        .map(|i| {
            let a = TAU * (i as f32) / 24.0;
            pos2(o.x + (0.46 + 0.28 * a.cos()) * s, o.y + (0.59 + 0.25 * a.sin()) * s)
        })
        .collect();
    painter.add(Shape::convex_polygon(body_pts, c, Stroke::NONE));

    // Crest plume
    let crest = CubicBezierShape::from_points_stroke(
        [p(0.45, 0.36), p(0.48, 0.18), p(0.68, 0.24), p(0.74, 0.14)],
        false,
        Color32::TRANSPARENT,
        Stroke::new((s * 0.08).max(2.0), c),
    );
    painter.add(crest);

    // Beak
    painter.add(Shape::convex_polygon(vec![p(0.20, 0.53), p(0.09, 0.58), p(0.20, 0.63)], c, Stroke::NONE));

    // Tail stroke
    let tail = QuadraticBezierShape::from_points_stroke(
        [p(0.71, 0.68), p(0.90, 0.66), p(0.91, 0.48)],
        false,
        Color32::TRANSPARENT,
        Stroke::new((s * 0.06).max(1.6), c),
    );
    painter.add(tail);

    // Quiet sound-wave arc
    paint_arc(
        painter,
        p(0.18, 0.56),
        s * 0.14,
        145.0_f32.to_radians(),
        215.0_f32.to_radians(),
        Stroke::new((s * 0.045).max(1.3), c),
        10,
    );
}
