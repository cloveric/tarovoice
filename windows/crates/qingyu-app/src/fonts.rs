use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{ColorImage, Context, FontData, FontDefinitions, FontFamily, IconData, TextureHandle, TextureOptions};
use qingyu_core::InterfaceLanguage;

use crate::theme::FONT_BOLD;

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/icon-256.png");
pub const TRAY_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/tray-32.png");
pub const LOCAL_WORKER_PY: &[u8] = include_bytes!("../../../assets/qingyu_local_win.py");

/// Vertical metrics in em units, read the same way epaint reads them.
#[derive(Clone, Copy, Debug)]
struct VerticalMetrics {
    ascent: f32,
    descent: f32,
    line_gap: f32,
}

impl VerticalMetrics {
    fn read(bytes: &[u8], index: u32) -> Option<Self> {
        let face = ttf_parser::Face::parse(bytes, index).ok()?;
        let em = f32::from(face.units_per_em());
        if em <= 0.0 {
            return None;
        }
        Some(Self {
            ascent: f32::from(face.ascender()) / em,
            descent: f32::from(face.descender()) / em,
            line_gap: f32::from(face.line_gap()) / em,
        })
    }

    fn height(self) -> f32 {
        self.ascent - self.descent + self.line_gap
    }

    /// `FontTweak::y_offset_factor` value that puts glyphs of `self` on the baseline of `primary`.
    ///
    /// epaint centers the line box of a fallback font inside the primary font's line box (so fonts
    /// with a large line gap like Yu Gothic sit above Latin text), and multiplies `y_offset_factor`
    /// by `scale_in_points = font_size * (ascent - descent)` rather than `font_size` directly.
    fn baseline_shift(self, primary: Self) -> f32 {
        let shift = primary.ascent - self.ascent - 0.5 * (primary.height() - self.height());
        let font_scaling = (self.ascent - self.descent).max(0.01);
        (shift / font_scaling).clamp(-0.4, 0.4)
    }
}

/// Loads a fallback font and lines its baseline up with `primary`.
fn load_aligned_font(path: &PathBuf, index: u32, primary: Option<VerticalMetrics>) -> Option<(Arc<FontData>, Option<VerticalMetrics>)> {
    let bytes = fs::read(path).ok()?;
    let own = VerticalMetrics::read(&bytes, index);
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    if let (Some(primary), Some(own)) = (primary, own) {
        data.tweak.y_offset_factor = own.baseline_shift(primary);
    }
    Some((Arc::new(data), own))
}

/// Segoe UI, which leads every line of text on Windows.
#[cfg(any(test, not(target_os = "windows")))]
const SEGOE_UI: VerticalMetrics = VerticalMetrics { ascent: 1.079, descent: -0.251, line_gap: 0.0 };

/// Off Windows the app only renders previews. Placing the local fonts on Segoe UI's baseline shows
/// text at the height it has inside buttons and rows on Windows.
#[cfg(not(target_os = "windows"))]
fn load_font_file(path: &PathBuf, index: u32) -> Option<Arc<FontData>> {
    load_aligned_font(path, index, Some(SEGOE_UI)).map(|(data, _)| data)
}

fn push_unique(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|existing| existing == name) {
        list.push(name.to_string());
    }
}

pub fn install_fonts(ctx: &Context, language: InterfaceLanguage) {
    let _resolved_lang = language.resolved();
    let mut defs = FontDefinitions::default();
    let default_prop = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut prop_chain: Vec<String> = Vec::new();
    let mut bold_chain: Vec<String> = Vec::new();
    let mut mono_chain: Vec<String> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var_os("WINDIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let dir = windir.join("Fonts");

        // Load Latin UI + monospace + symbol fonts plus only the CJK family needed for the active
        // interface language (re-installed if the user switches language), cutting startup RAM.
        // Fallback fonts are aligned with the Latin font that leads their family.
        struct Use {
            prop: bool,
            bold: bool,
            mono: bool,
        }
        const REGULAR: Use = Use { prop: true, bold: false, mono: true };
        const BOLD: Use = Use { prop: false, bold: true, mono: false };
        let mut try_load = |name: &str, file: &str, uses: Use, primary: Option<VerticalMetrics>| {
            let (data, own) = load_aligned_font(&dir.join(file), 0, primary)?;
            defs.font_data.insert(name.to_string(), data);
            if uses.prop {
                push_unique(&mut prop_chain, name);
            }
            if uses.bold {
                push_unique(&mut bold_chain, name);
            }
            if uses.mono {
                push_unique(&mut mono_chain, name);
            }
            Some(own)
        };

        try_load("win_consola", "consola.ttf", Use { prop: false, bold: false, mono: true }, None);
        let latin = try_load("win_segoe_ui", "segoeui.ttf", Use { prop: true, bold: false, mono: false }, None).flatten();
        let latin_bold = try_load("win_segoe_sb", "seguisb.ttf", BOLD, None)
            .or_else(|| try_load("win_segoe_b", "segoeuib.ttf", BOLD, None))
            .flatten();

        match _resolved_lang {
            InterfaceLanguage::Ja => {
                if try_load("win_yugoth", "YuGothR.ttc", REGULAR, latin).is_none() {
                    try_load("win_meiryo", "meiryo.ttc", REGULAR, latin);
                }
                if try_load("win_yugoth_b", "YuGothB.ttc", BOLD, latin_bold).is_none() {
                    try_load("win_meiryo_b", "meiryob.ttc", BOLD, latin_bold);
                }
                // Keep Simplified Chinese regular fallback (including monospace paths) while in JA UI.
                try_load("win_msyh", "msyh.ttc", REGULAR, latin);
            }
            InterfaceLanguage::En => {
                try_load("win_msyh", "msyh.ttc", REGULAR, latin);
            }
            InterfaceLanguage::ZhHans | InterfaceLanguage::System => {
                try_load("win_msyh", "msyh.ttc", REGULAR, latin);
                try_load("win_msyh_bd", "msyhbd.ttc", BOLD, latin_bold);
            }
        }
        // Korean is one of the languages to translate into, and none of the fonts above has it.
        try_load("win_malgun", "malgun.ttf", REGULAR, latin);
        try_load("win_segoe_sym", "seguisym.ttf", Use { prop: true, bold: true, mono: true }, latin);
    }

    #[cfg(target_os = "macos")]
    {
        let sys = PathBuf::from("/System/Library/Fonts");
        let lib = PathBuf::from("/Library/Fonts");

        if let Some(fd) = load_font_file(&sys.join("Menlo.ttc"), 0) {
            defs.font_data.insert("mac_menlo".to_string(), fd);
            push_unique(&mut mono_chain, "mac_menlo");
        }

        let reg_candidates: &[(&str, &PathBuf, &str, u32)] = &[
            ("mac_pingfang_sc", &sys, "PingFang.ttc", 2),
            ("mac_hiragino_w3", &sys, "Hiragino Sans GB.ttc", 0),
            ("mac_stheiti_light", &sys, "STHeiti Light.ttc", 0),
            ("mac_hiragino_jp_w3", &sys, "ヒラギノ角ゴシック W3.ttc", 0),
            ("mac_sfns", &sys, "SFNS.ttf", 0),
            ("mac_lib_pingfang", &lib, "PingFang.ttc", 2),
            ("mac_korean", &sys, "AppleSDGothicNeo.ttc", 0),
            ("mac_cjk_sym", &sys, "CJKSymbolsFallback.ttc", 0),
            ("mac_symbols", &sys, "Apple Symbols.ttf", 0),
        ];

        for &(name, dir, file, idx) in reg_candidates {
            if let Some(fd) = load_font_file(&dir.join(file), idx) {
                defs.font_data.insert(name.to_string(), fd);
                push_unique(&mut prop_chain, name);
                push_unique(&mut mono_chain, name);
            }
        }

        let bold_candidates: &[(&str, &PathBuf, &str, u32)] = &[
            ("mac_pingfang_sc_semi", &sys, "PingFang.ttc", 8),
            ("mac_hiragino_w6", &sys, "Hiragino Sans GB.ttc", 2),
            ("mac_stheiti_med", &sys, "STHeiti Medium.ttc", 0),
            ("mac_hiragino_jp_w6", &sys, "ヒラギノ角ゴシック W6.ttc", 0),
        ];

        for &(name, dir, file, idx) in bold_candidates {
            if let Some(fd) = load_font_file(&dir.join(file), idx) {
                defs.font_data.insert(name.to_string(), fd);
                push_unique(&mut bold_chain, name);
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let linux_candidates: &[(&str, &str, u32, bool, bool)] = &[
            ("noto_cjk_sc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2, true, false),
            ("noto_cjk_sc_b", "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc", 2, false, true),
            ("noto_cjk_alt", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2, true, false),
            ("noto_cjk_alt_b", "/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc", 2, false, true),
            ("dejavu", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0, true, false),
            ("dejavu_b", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0, false, true),
        ];
        for &(name, path, idx, in_prop, in_bold) in linux_candidates {
            if let Some(fd) = load_font_file(&PathBuf::from(path), idx) {
                defs.font_data.insert(name.to_string(), fd);
                if in_prop {
                    push_unique(&mut prop_chain, name);
                    push_unique(&mut mono_chain, name);
                }
                if in_bold {
                    push_unique(&mut bold_chain, name);
                }
            }
        }
    }

    // Fall back from bold to regular, then to egui's bundled default fonts.
    for name in prop_chain.clone() {
        push_unique(&mut bold_chain, &name);
    }
    for name in &default_prop {
        push_unique(&mut prop_chain, name);
        push_unique(&mut bold_chain, name);
    }
    for name in &default_mono {
        push_unique(&mut mono_chain, name);
    }

    defs.families.insert(FontFamily::Proportional, prop_chain);
    defs.families.insert(FontFamily::Name(FONT_BOLD.into()), bold_chain);
    defs.families.insert(FontFamily::Monospace, mono_chain);

    ctx.set_fonts(defs);
}

pub fn load_app_icon_texture(ctx: &Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color_image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture("qingyu_app_icon", color_image, TextureOptions::LINEAR))
}

pub fn load_window_icon() -> Option<Arc<IconData>> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(Arc::new(IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_with_a_line_gap_are_moved_down_to_the_latin_baseline() {
        // Yu Gothic: a tight em box plus a large line gap.
        let yu = VerticalMetrics { ascent: 0.88, descent: -0.12, line_gap: 0.5 };
        let shift = yu.baseline_shift(SEGOE_UI);
        assert!((0.25..0.32).contains(&shift), "{shift}");
        // What epaint then does with it lands exactly on the Latin baseline.
        let baseline = yu.ascent + 0.5 * (SEGOE_UI.height() - yu.height()) + shift * (yu.ascent - yu.descent);
        assert!((baseline - SEGOE_UI.ascent).abs() < 1e-5);

        // Meiryo: ascent - descent = 1.5, so epaint scales y_offset_factor by 1.5.
        let meiryo = VerticalMetrics { ascent: 1.064, descent: -0.436, line_gap: 0.0 };
        let m_shift = meiryo.baseline_shift(SEGOE_UI);
        let m_baseline = meiryo.ascent
            + 0.5 * (SEGOE_UI.height() - meiryo.height())
            + m_shift * (meiryo.ascent - meiryo.descent);
        assert!((m_baseline - SEGOE_UI.ascent).abs() < 1e-5);
    }

    #[test]
    fn matching_metrics_need_no_shift() {
        assert_eq!(SEGOE_UI.baseline_shift(SEGOE_UI), 0.0);
        let yahei = VerticalMetrics { ascent: 1.058, descent: -0.262, line_gap: 0.0 };
        assert!(yahei.baseline_shift(SEGOE_UI).abs() < 0.03);
    }

    #[test]
    fn every_translation_language_can_be_read_in_every_interface_language() {
        // Server editions of Windows may come without the Korean font.
        #[cfg(target_os = "windows")]
        if !PathBuf::from(r"C:\Windows\Fonts\malgun.ttf").exists() {
            return;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        for language in [InterfaceLanguage::En, InterfaceLanguage::ZhHans, InterfaceLanguage::Ja] {
            let ctx = Context::default();
            install_fonts(&ctx, language);
            let _ = ctx.run(Default::default(), |_| {});
            for family in [FontFamily::Proportional, FontFamily::Name(FONT_BOLD.into()), FontFamily::Monospace] {
                let font = egui::FontId::new(14.0, family);
                for word in qingyu_core::TranslationLanguage::ALL.map(|l| l.title()) {
                    assert!(ctx.fonts(|f| f.has_glyphs(&font, word)), "{word} in {font:?}, interface {language:?}");
                }
            }
        }
    }

    #[test]
    fn broken_font_files_are_ignored() {
        assert!(VerticalMetrics::read(b"not a font", 0).is_none());
    }

    #[test]
    fn bundled_windows_icons_keep_the_phoenix_silhouette() {
        for (label, bytes, expected) in [
            ("icon-256.png", APP_ICON_PNG, 256u32),
            ("tray-32.png", TRAY_ICON_PNG, 32u32),
        ] {
            let img = image::load_from_memory(bytes).expect(label).to_rgba8();
            assert_eq!(img.dimensions(), (expected, expected), "{label}");
            let mid = expected / 2;
            // The old square tile touched all four edges. Leave room around the crest and beak.
            assert!(img.get_pixel(mid, mid)[3] >= 200, "{label} center");
            let mut bounds = (expected, expected, 0, 0);
            for (x, y, pixel) in img.enumerate_pixels() {
                if pixel[3] >= 128 {
                    bounds.0 = bounds.0.min(x);
                    bounds.1 = bounds.1.min(y);
                    bounds.2 = bounds.2.max(x);
                    bounds.3 = bounds.3.max(y);
                }
            }
            let (left, top, right, bottom) = bounds;
            assert!(left > 0 && top > 0 && right + 1 < expected && bottom + 1 < expected, "{label} clipped");
            assert!(right - left >= expected * 7 / 10 && bottom - top >= expected * 4 / 5, "{label} inset");
            assert_eq!(img.get_pixel(mid / 2, expected / 8)[3], 0, "{label} square backing");
        }
    }
}
