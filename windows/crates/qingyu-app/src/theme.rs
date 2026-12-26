use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Visuals};
use qingyu_core::{AppPalette, EngineLocation, PearlColour, RecordingLook};

pub const FONT_BOLD: &str = "qingyu_bold";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeScale {
    Caption,
    Note,
    Action,
    Body,
    Section,
    Editor,
    Heading,
    Title,
}

impl TypeScale {
    pub fn base_size(self) -> f32 {
        match self {
            Self::Caption => 13.0,
            Self::Note => 13.5,
            Self::Action => 14.0,
            Self::Body => 15.0,
            Self::Section => 16.0,
            Self::Editor => 17.0,
            Self::Heading => 20.0,
            Self::Title => 26.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PaletteTokens {
    canvas: (u32, u32),
    sidebar: (u32, u32),
    surface: (u32, u32),
    surface_subtle: (u32, u32),
    hud_background: (u32, u32),
    border: (u32, u32),
    border_strong: (u32, u32),
    ink: (u32, u32),
    ink_secondary: (u32, u32),
    ink_tertiary: (u32, u32),
    accent: (u32, u32),
    accent_soft: (u32, u32),
    accent_border: (u32, u32),
    accent_button_bg: (u32, u32),
    accent_button_fg: (u32, u32),
    assoc: (u32, u32),
    assoc_soft: (u32, u32),
    assoc_border: (u32, u32),
}

/// The colours of a ball and what goes with them. Same as on the Mac (Pearl.swift) and the phone.
pub struct PearlInk {
    /// Of a lit key, from its upper left to its lower right corner.
    pub glow: [u32; 4],
    /// Small marks.
    pub mark: u32,
    /// Words on the light and on the dark ground.
    pub words: (u32, u32),
    /// What the ball lies on. Close to white by day: the colour is in the ball and its marks.
    pub ground: (u32, u32),
}

const fn ink(glow: [u32; 4], mark: u32, words: (u32, u32), ground: (u32, u32)) -> PearlInk {
    PearlInk { glow, mark, words, ground }
}

static PEARLS: [PearlInk; 8] = [
    ink([0xFFF1DC, 0xFFDCE2, 0xE9DDFB, 0xD6ECF3], 0xE79A97, (0x7D4C93, 0xE3BDF2), (0xFDFBFC, 0x231A20)),
    ink([0xDDF6F2, 0xC9EBF8, 0xBBDCFA, 0xB4CCF4], 0x1B7FDB, (0x1560AE, 0x8FC7FF), (0xFAFCFD, 0x131D27)),
    ink([0xF6F3D2, 0xDCF0CF, 0xBFE8D2, 0xA9DCCB], 0x12936F, (0x0B6E52, 0x7EDDB8), (0xFAFCFB, 0x13201A)),
    ink([0xFFF2E2, 0xFFE0D0, 0xFFCFC8, 0xFBC0C8], 0xF06F6B, (0xA8473F, 0xFFB0A6), (0xFDFBFA, 0x261A18)),
    ink([0xFBE4F1, 0xEBD6FB, 0xD6C8F9, 0xC4BEF2], 0x7A4BE0, (0x6536C8, 0xCDB4FF), (0xFBFBFE, 0x1D192A)),
    ink([0xFFF3D0, 0xFFE3A8, 0xFFD08C, 0xF9BC82], 0xE28416, (0x9A5200, 0xFFC774), (0xFDFCF9, 0x241D12)),
    ink([0xFFFFFF, 0xF8F3F3, 0xECEEF6, 0xDFE6F2], 0x8FA3C4, (0x46597C, 0xC3D2EE), (0xFBFCFD, 0x1A1E26)),
    ink([0x5A5D6B, 0x454856, 0x343743, 0x262833], 0x343743, (0x343743, 0xD5D7E2), (0xFAFBFB, 0x171719)),
];

pub fn pearl_ink(pearl: PearlColour) -> &'static PearlInk {
    &PEARLS[pearl.index()]
}

/// A grey as it looks on the ground of the chosen pearl.
fn on_ground(pearl: PearlColour, light: u32, dark: u32, share: f64) -> (u32, u32) {
    let shift = |grey: u32, from: u32, to: u32| {
        [16, 8, 0].into_iter().fold(0, |sum, bit| {
            let part = |v: u32| f64::from((v >> bit) & 0xFF);
            sum | (((part(grey) + (part(to) - part(from)) * share).clamp(0.0, 255.0).round() as u32) << bit)
        })
    };
    let ground = pearl_ink(pearl).ground;
    (shift(light, 0xFBFBFC, ground.0), shift(dark, 0x1B1B1F, ground.1))
}

/// Upper and lower end of a porcelain key.
fn porcelain_ends(pearl: PearlColour, dark: bool) -> [u32; 2] {
    let (top, low) = (on_ground(pearl, 0xFFFFFF, 0x2E2E34, 1.0), on_ground(pearl, 0xFEFEFE, 0x28282D, 0.7));
    if dark { [top.1, low.1] } else { [0xFFFFFF, low.0] }
}

fn tokens_for(palette: AppPalette, pearl: PearlColour) -> PaletteTokens {
    match palette {
        AppPalette::Pearl => {
            let on = |light, dark, share| on_ground(pearl, light, dark, share);
            let of = pearl_ink(pearl);
            PaletteTokens {
                canvas: of.ground,
                sidebar: of.ground,
                surface: (0xFFFFFF, on(0xFFFFFF, 0x28282E, 1.0).1),
                surface_subtle: on(0xF8F8FA, 0x313138, 0.6),
                hud_background: on(0xFEFEFF, 0x26262C, 0.8),
                border: on(0xE0E0E8, 0x3A3A43, 1.0),
                border_strong: on(0xC7C8D2, 0x5A5A66, 1.0),
                ink: (0x34313E, 0xF2F1F8),
                ink_secondary: (0x55525F, 0xCDCBD8),
                ink_tertiary: (0x656271, 0xA5A3B2),
                accent: of.words,
                accent_soft: on(0xF6F6F9, 0x33333B, 0.8),
                accent_border: on(0xD9D9E3, 0x4B4B56, 1.0),
                accent_button_bg: of.words,
                accent_button_fg: (0xFFFFFF, 0x1B1B1F),
                assoc: (0x55525F, 0xCDCBD8),
                assoc_soft: on(0xF6F6F9, 0x33333B, 0.8),
                assoc_border: on(0xD9D9E3, 0x4B4B56, 1.0),
            }
        }
        AppPalette::MonoWarmGray => PaletteTokens {
            canvas: (0xF9F8F6, 0x151514),
            sidebar: (0xEFEDE9, 0x1D1C1B),
            surface: (0xFFFFFF, 0x232220),
            surface_subtle: (0xF6F5F3, 0x2E2C29),
            hud_background: (0xFFFFFF, 0x1A1A1A),
            border: (0xE4E0DA, 0x3B3935),
            border_strong: (0xC6C1BA, 0x59554F),
            ink: (0x171717, 0xEEEEEE),
            ink_secondary: (0x424242, 0xCCCCCC),
            ink_tertiary: (0x595959, 0xA8A49E),
            accent: (0x554C42, 0xC4B8A8),
            accent_soft: (0xF0EDE9, 0x2D2A27),
            accent_border: (0xCFC8BF, 0x524B43),
            accent_button_bg: (0x554C42, 0xEAE5DF),
            accent_button_fg: (0xFFFFFF, 0x171614),
            assoc: (0x5C4C73, 0xC2B3D9),
            assoc_soft: (0xF1EEF5, 0x2B2633),
            assoc_border: (0xD4CCE0, 0x4E455C),
        },
        AppPalette::WhiteOrange => PaletteTokens {
            canvas: (0xFCFCFC, 0x191C21),
            sidebar: (0xF4F1F1, 0x14171B),
            surface: (0xFFFFFF, 0x21252B),
            surface_subtle: (0xF6F7F9, 0x252A31),
            hud_background: (0xFFFFFF, 0x1F2329),
            border: (0xE8EAEE, 0x353C45),
            border_strong: (0xCDD2DA, 0x505B68),
            ink: (0x20242B, 0xEDF0F5),
            ink_secondary: (0x424A56, 0xC7CED8),
            ink_tertiary: (0x565F6D, 0xA4AEBB),
            accent: (0xB6530B, 0xEDBA87),
            accent_soft: (0xFFF5EA, 0x372B20),
            accent_border: (0xF1CFAA, 0x70583C),
            accent_button_bg: (0xB6530B, 0xEDBA87),
            accent_button_fg: (0xFFFFFF, 0x17202B),
            assoc: (0x6B4A8E, 0xC6ADF3),
            assoc_soft: (0xF5F0FF, 0x30273F),
            assoc_border: (0xD9C8F5, 0x655080),
        },
        AppPalette::WhiteViolet => PaletteTokens {
            canvas: (0xFCFCFD, 0x191C21),
            sidebar: (0xF2F1F6, 0x14171B),
            surface: (0xFFFFFF, 0x21252B),
            surface_subtle: (0xF6F7F9, 0x252A31),
            hud_background: (0xFFFFFF, 0x1F2329),
            border: (0xE8EAEE, 0x353C45),
            border_strong: (0xCDD2DA, 0x505B68),
            ink: (0x20242B, 0xEDF0F5),
            ink_secondary: (0x424A56, 0xC7CED8),
            ink_tertiary: (0x565F6D, 0xA4AEBB),
            accent: (0x6442B0, 0xC6ADF3),
            accent_soft: (0xF5F0FF, 0x30273F),
            accent_border: (0xD9C8F5, 0x655080),
            accent_button_bg: (0x6442B0, 0xC6ADF3),
            accent_button_fg: (0xFFFFFF, 0x17202B),
            assoc: (0x5B4B75, 0xD2C0F0),
            assoc_soft: (0xEEE6FC, 0x362C47),
            assoc_border: (0xCFC0EA, 0x5F4D7B),
        },
        AppPalette::WhiteBlue => PaletteTokens {
            canvas: (0xFCFCFD, 0x191C21),
            sidebar: (0xF0F2F8, 0x14171B),
            surface: (0xFFFFFF, 0x21252B),
            surface_subtle: (0xF6F7F9, 0x252A31),
            hud_background: (0xFFFFFF, 0x1F2329),
            border: (0xE8EAEE, 0x353C45),
            border_strong: (0xCDD2DA, 0x505B68),
            ink: (0x20242B, 0xEDF0F5),
            ink_secondary: (0x424A56, 0xC7CED8),
            ink_tertiary: (0x565F6D, 0xA4AEBB),
            accent: (0x1D4ED8, 0x98BCFF),
            accent_soft: (0xEFF5FF, 0x202C43),
            accent_border: (0xC4D8FF, 0x435A7E),
            accent_button_bg: (0x1D4ED8, 0x98BCFF),
            accent_button_fg: (0xFFFFFF, 0x17202B),
            assoc: (0x5C4C73, 0xC6ADF3),
            assoc_soft: (0xF3F0FA, 0x2B253A),
            assoc_border: (0xD6CCE8, 0x52466B),
        },
    }
}

#[inline]
pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb(((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8)
}

/// Scales an (already premultiplied) color by `alpha` in gamma space.
///
/// `Color32::from_rgba_unmultiplied` premultiplies in *linear* space while egui blends in gamma
/// space, so a soft tint such as `accent_soft @ 0.7` came out brighter than both the tint and the
/// white card below it and simply vanished in light mode. Premultiplying in gamma space matches
/// SwiftUI's `.opacity(_)` on the macOS app.
#[inline]
pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let a = alpha.clamp(0.0, 1.0);
    let scale = |v: u8| -> u8 { (v as f32 * a).round() as u8 };
    Color32::from_rgba_premultiplied(scale(c.r()), scale(c.g()), scale(c.b()), scale(c.a()))
}

/// Interpolates two premultiplied colors. The result is still premultiplied, so it must not be
/// premultiplied a second time.
#[inline]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { ((x as f32) + ((y as f32) - (x as f32)) * t).round() as u8 };
    Color32::from_rgba_premultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

/// Who draws the outline and corners of the HUD, launcher and tray windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingChrome {
    /// We paint a rounded card with border and shadow on a transparent surface.
    Painted,
    /// Windows 11 DWM rounds the window and draws its 1px border. Painting a second outline inside
    /// it would show up as a double edge.
    Dwm,
    /// Opaque window without DWM rounding (Windows 10): square corners, border painted by us.
    Square,
}

/// Stop button while recording. White text stays readable on it in both appearances, unlike on the
/// light red `danger` of dark mode.
pub const RECORDING_BG: Color32 = Color32::from_rgb(181, 38, 36);

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub palette: AppPalette,
    /// Which ball, where one is shown. The other palettes know it too, for the gallery.
    pub pearl: PearlColour,
    pub recording_look: RecordingLook,
    pub dark: bool,
    pub floating_chrome: FloatingChrome,

    pub canvas: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_subtle: Color32,
    pub hud_background: Color32,
    pub border: Color32,
    pub border_strong: Color32,

    pub ink: Color32,
    pub ink_secondary: Color32,
    pub ink_tertiary: Color32,

    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub accent_button_bg: Color32,
    pub accent_button_fg: Color32,

    pub bird_flame: Color32,

    pub success: Color32,
    pub success_soft: Color32,
    pub success_border: Color32,

    pub warning: Color32,
    pub warning_soft: Color32,
    pub warning_border: Color32,

    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_border: Color32,

    pub assoc: Color32,
    pub assoc_soft: Color32,
    pub assoc_border: Color32,

    pub diff_delete_bg: Color32,
    pub diff_insert_bg: Color32,
}

impl Theme {
    pub const CARD_RADIUS: u8 = 16;
    pub const PANEL_RADIUS: u8 = 14;
    pub const CHIP_RADIUS: u8 = 8;

    pub fn new(palette: AppPalette, pearl: PearlColour, dark: bool) -> Self {
        let t = tokens_for(palette, pearl);
        let pick = |pair: (u32, u32)| hex(if dark { pair.1 } else { pair.0 });
        Self {
            palette,
            pearl,
            recording_look: RecordingLook::Bar,
            dark,
            canvas: pick(t.canvas),
            sidebar: pick(t.sidebar),
            surface: pick(t.surface),
            surface_subtle: pick(t.surface_subtle),
            hud_background: pick(t.hud_background),
            border: pick(t.border),
            border_strong: pick(t.border_strong),
            ink: pick(t.ink),
            ink_secondary: pick(t.ink_secondary),
            ink_tertiary: pick(t.ink_tertiary),
            accent: pick(t.accent),
            accent_soft: pick(t.accent_soft),
            accent_border: pick(t.accent_border),
            accent_button_bg: pick(t.accent_button_bg),
            accent_button_fg: pick(t.accent_button_fg),
            bird_flame: pick((0xD95816, 0xFF8C42)),
            success: pick((0x217038, 0x7AD08E)),
            success_soft: pick((0xEBF6EE, 0x182C1E)),
            success_border: pick((0xB4DEC0, 0x2E573A)),
            warning: pick((0x9A5608, 0xF0B95B)),
            warning_soft: pick((0xFEF5E7, 0x302614)),
            warning_border: pick((0xEED09D, 0x604B25)),
            danger: pick((0xB8302C, 0xFF8A85)),
            danger_soft: pick((0xFDECEC, 0x341919)),
            danger_border: pick((0xF0B9B7, 0x6B302F)),
            assoc: pick(t.assoc),
            assoc_soft: pick(t.assoc_soft),
            assoc_border: pick(t.assoc_border),
            diff_delete_bg: pick((0xFDECEC, 0x3A1B1C)),
            diff_insert_bg: pick((0xEBF6EE, 0x173120)),
            floating_chrome: FloatingChrome::Painted,
        }
    }

    pub fn with_floating_chrome(mut self, chrome: FloatingChrome) -> Self {
        self.floating_chrome = chrome;
        self
    }

    pub fn is_pearl(&self) -> bool {
        self.palette == AppPalette::Pearl
    }

    /// Words and marks on what `primary` fills. Dark on a lit pearl, light only on 墨晶.
    pub fn primary_ink(&self) -> Color32 {
        if !self.is_pearl() {
            self.accent_button_fg
        } else if self.pearl == PearlColour::Smoke {
            Color32::WHITE
        } else {
            hex(0x34313E)
        }
    }

    /// The dots that mark the chosen one, and a switch that is on.
    pub fn mark(&self) -> Color32 {
        // 墨晶 alone would vanish on its own dark ground.
        if self.is_pearl() && !(self.dark && self.pearl == PearlColour::Smoke) { hex(pearl_ink(self.pearl).mark) } else { self.accent }
    }

    /// Everything is fine. Under the pearl that is its own colour, so only what needs attention stands out.
    pub fn ready(&self) -> Color32 {
        if self.is_pearl() { self.accent } else { self.success }
    }

    pub fn ready_soft(&self) -> Color32 {
        if self.is_pearl() { self.accent_soft } else { self.success_soft }
    }

    pub fn ready_border(&self) -> Color32 {
        if self.is_pearl() { self.accent_border } else { self.success_border }
    }

    /// The symbol and the word tell where speech goes. Under the pearl both places have its colour.
    pub fn place(&self, location: EngineLocation) -> Color32 {
        match location {
            EngineLocation::Local => self.ready(),
            EngineLocation::Cloud => if self.is_pearl() { self.accent } else { self.warning },
            EngineLocation::Simulated => self.ink_tertiary,
        }
    }

    pub fn place_soft(&self, location: EngineLocation) -> Color32 {
        match location {
            EngineLocation::Local => self.ready_soft(),
            EngineLocation::Cloud => if self.is_pearl() { self.accent_soft } else { self.warning_soft },
            EngineLocation::Simulated => self.surface_subtle,
        }
    }

    /// Four colours of a lit key, from the upper left to the lower right.
    pub fn glow(&self) -> [Color32; 4] {
        pearl_ink(self.pearl).glow.map(hex)
    }

    /// Upper and lower end of a porcelain key.
    pub fn porcelain(&self) -> [Color32; 2] {
        porcelain_ends(self.pearl, self.dark).map(hex)
    }

    pub fn floating_radius(&self, r: u8) -> CornerRadius {
        CornerRadius::same(match self.floating_chrome {
            FloatingChrome::Painted => r,
            FloatingChrome::Dwm => 8,
            FloatingChrome::Square => 0,
        })
    }

    pub fn floating_shadow(&self, painted: Shadow) -> Shadow {
        match self.floating_chrome {
            FloatingChrome::Painted => painted,
            FloatingChrome::Dwm | FloatingChrome::Square => Shadow::NONE,
        }
    }

    pub fn floating_stroke(&self, color: Color32) -> Stroke {
        match self.floating_chrome {
            FloatingChrome::Dwm => Stroke::NONE,
            FloatingChrome::Painted | FloatingChrome::Square => Stroke::new(1.0_f32, color),
        }
    }

    /// Neutral outline for floating surfaces, a touch softer than `border` on light desktops.
    pub fn floating_border(&self) -> Color32 {
        if self.dark {
            lerp_color(self.hud_background, Color32::WHITE, 0.14)
        } else {
            lerp_color(self.border, self.border_strong, 0.18)
        }
    }

    pub fn sidebar_width(&self) -> f32 {
        238.0
    }

    pub fn hud_width(&self) -> f32 {
        522.0
    }

    pub fn quick_panel_width(&self) -> f32 {
        374.0
    }

    pub fn control_height(&self) -> f32 {
        34.0
    }

    pub fn size(&self, scale: TypeScale) -> f32 {
        scale.base_size()
    }

    pub fn font(&self, scale: TypeScale) -> FontId {
        FontId::proportional(self.size(scale))
    }

    pub fn font_bold(&self, scale: TypeScale) -> FontId {
        FontId::new(self.size(scale), FontFamily::Name(FONT_BOLD.into()))
    }

    pub fn font_mono(&self, scale: TypeScale) -> FontId {
        FontId::monospace(self.size(scale))
    }

    pub fn hud_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 8],
            blur: if self.dark { 28 } else { 22 },
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 105 } else { 36 }),
        }
    }

    pub fn soft_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 85 } else { 28 }),
        }
    }

    pub fn apply_to_egui_context(&self, ctx: &egui::Context) {
        let mut visuals = if self.dark { Visuals::dark() } else { Visuals::light() };
        visuals.override_text_color = Some(self.ink);
        visuals.panel_fill = self.canvas;
        visuals.window_fill = self.surface;
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.window_shadow = self.soft_shadow();
        visuals.popup_shadow = self.soft_shadow();
        visuals.faint_bg_color = self.surface_subtle;
        visuals.extreme_bg_color = self.surface;
        visuals.hyperlink_color = self.accent;
        visuals.warn_fg_color = self.warning;
        visuals.error_fg_color = self.danger;

        visuals.selection.bg_fill = self.accent_soft;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.accent);
        visuals.text_cursor.stroke = Stroke::new(1.8_f32, self.accent);

        visuals.widgets.noninteractive.bg_fill = self.surface;
        visuals.widgets.noninteractive.weak_bg_fill = self.surface_subtle;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.ink);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(Self::CHIP_RADIUS);

        visuals.widgets.inactive.bg_fill = self.surface_subtle;
        visuals.widgets.inactive.weak_bg_fill = self.surface_subtle;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.ink);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(Self::CHIP_RADIUS);

        visuals.widgets.hovered.bg_fill = self.accent_soft;
        visuals.widgets.hovered.weak_bg_fill = self.accent_soft;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.accent_border);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.ink);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(Self::CHIP_RADIUS);
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = self.accent_soft;
        visuals.widgets.active.weak_bg_fill = self.accent_soft;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.ink);
        visuals.widgets.active.corner_radius = CornerRadius::same(Self::CHIP_RADIUS);
        visuals.widgets.active.expansion = 0.0;

        visuals.widgets.open.bg_fill = self.surface;
        visuals.widgets.open.weak_bg_fill = self.accent_soft;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, self.accent_border);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, self.ink);
        visuals.widgets.open.corner_radius = CornerRadius::same(Self::CHIP_RADIUS);

        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.resize_corner_size = 0.0;
        visuals.button_frame = true;

        let mut style = (*ctx.style()).clone();
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style.spacing.interact_size = egui::vec2(32.0, 28.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.spacing.combo_height = 280.0;
        style.interaction.tooltip_delay = 0.35;

        style.text_styles.insert(TextStyle::Small, self.font(TypeScale::Caption));
        style.text_styles.insert(TextStyle::Body, self.font(TypeScale::Body));
        style.text_styles.insert(TextStyle::Button, self.font(TypeScale::Action));
        style.text_styles.insert(TextStyle::Heading, self.font_bold(TypeScale::Heading));
        style.text_styles.insert(TextStyle::Monospace, self.font_mono(TypeScale::Note));

        ctx.set_style(style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What egui's renderer does: premultiplied source-over in gamma space.
    fn over(src: Color32, dst: Color32) -> [u8; 3] {
        let k = 1.0 - src.a() as f32 / 255.0;
        let mix = |s: u8, d: u8| (s as f32 + d as f32 * k).round().min(255.0) as u8;
        [mix(src.r(), dst.r()), mix(src.g(), dst.g()), mix(src.b(), dst.b())]
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let part = |v: u8| {
                let x = f32::from(v) / 255.0;
                if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn words_can_be_read_on_every_pearl() {
        let on = |c: Color32, ground: Color32| {
            let [r, g, b] = over(c, ground);
            Color32::from_rgb(r, g, b)
        };
        for pearl in PearlColour::ALL {
            for dark in [false, true] {
                let t = Theme::new(AppPalette::Pearl, pearl, dark);
                let [upper, lower] = t.porcelain();
                let grounds = [t.canvas, t.sidebar, t.surface, t.surface_subtle, t.hud_background, upper, lower];
                for ground in grounds {
                    let tray = on(with_alpha(t.ink, 0.055), ground);
                    for (name, words) in [("ink", t.ink), ("secondary", t.ink_secondary), ("tertiary", t.ink_tertiary), ("accent", t.accent)] {
                        let c = contrast(words, ground);
                        assert!(c >= 4.5, "{pearl:?} dark={dark}: {name} on {ground:?} is {c:.2}");
                    }
                    assert!(contrast(t.ink_secondary, tray) >= 4.5, "{pearl:?} dark={dark}: a tab that is not chosen");
                    for (name, words) in [("warning", t.warning), ("success", t.success), ("danger", t.danger)] {
                        let c = contrast(words, ground);
                        assert!(c >= 4.5, "{pearl:?} dark={dark}: {name} on {ground:?} is {c:.2}");
                    }
                }
                for glow in t.glow() {
                    let c = contrast(t.primary_ink(), glow);
                    assert!(c >= 4.5, "{pearl:?} dark={dark}: words on a lit key, {c:.2}");
                }
                assert!(contrast(t.accent, t.accent_soft) >= 4.5, "{pearl:?} dark={dark}: a chosen filter");
            }
            // By day every window is close to white.
            let day = Theme::new(AppPalette::Pearl, pearl, false);
            assert!([day.canvas.r(), day.canvas.g(), day.canvas.b()].iter().all(|c| *c >= 248), "{pearl:?}");
        }
    }

    #[test]
    fn translucent_tint_lands_between_tint_and_background() {
        for palette in AppPalette::ALL {
            let t = Theme::new(palette, PearlColour::Dawn, false);
            let got = over(with_alpha(t.accent_soft, 0.7), Color32::WHITE);
            let want = lerp_color(Color32::WHITE, t.accent_soft, 0.7);
            for (g, w) in got.iter().zip([want.r(), want.g(), want.b()]) {
                assert!(g.abs_diff(w) <= 1, "{palette:?}: {got:?} vs {want:?}");
            }
            assert_ne!(got, [255, 255, 255], "{palette:?} tint must stay visible on white");
        }
    }

    #[test]
    fn interpolating_translucent_colors_does_not_premultiply_twice() {
        let half = with_alpha(Color32::from_rgb(200, 100, 40), 0.5);
        assert_eq!(lerp_color(half, half, 0.5), half);
        assert_eq!(lerp_color(half, Color32::WHITE, 0.0), half);
        assert_eq!(lerp_color(half, Color32::WHITE, 1.0), Color32::WHITE);
    }

    #[test]
    fn dwm_chrome_leaves_outline_and_shadow_to_the_system() {
        let t = Theme::new(AppPalette::MonoWarmGray, PearlColour::Dawn, true);
        let dwm = t.with_floating_chrome(FloatingChrome::Dwm);
        assert_eq!(dwm.floating_stroke(t.border), Stroke::NONE);
        assert_eq!(dwm.floating_shadow(t.hud_shadow()), Shadow::NONE);
        let square = t.with_floating_chrome(FloatingChrome::Square);
        assert_eq!(square.floating_radius(16), CornerRadius::ZERO);
        assert_ne!(square.floating_stroke(t.border), Stroke::NONE);
    }
}
