//! Bundled UI fonts (4 English + 6 Persian/Arabic), compiled into the exe and registered
//! with GPUI on startup, plus helpers for independent English / Persian font selection and
//! system font enumeration.

use std::borrow::Cow;
use std::collections::HashSet;

macro_rules! font {
    ($name:literal) => {
        include_bytes!(concat!("../../assets/fonts/", $name)).as_slice()
    };
}

pub const DEFAULT_ENGLISH_FONT: &str = "Open Sans";
pub const DEFAULT_PERSIAN_FONT: &str = "Vazirmatn";

/// Embedded English (Latin) font families shown at the top of the English font dropdown.
pub const EMBEDDED_ENGLISH_FONTS: &[&str] = &[
    "Open Sans",
    "Google Sans",
    "Calibri",
    "Verdana",
];

/// Embedded Persian / Arabic font families shown at the top of the Persian font dropdown.
pub const EMBEDDED_PERSIAN_FONTS: &[&str] = &[
    "Vazirmatn",
    "Alibaba",
    "Estedad",
    "Samim",
    "Parastoo",
    "Sahel",
];

/// (file name, expected family name, bytes) of every bundled font.
pub const FONTS: &[(&str, &str, &[u8])] = &[
    // Embedded English fonts (4 families × Regular, Bold, Italic, BoldItalic)
    ("OpenSans-Regular.ttf", "Open Sans", font!("OpenSans-Regular.ttf")),
    ("OpenSans-Bold.ttf", "Open Sans", font!("OpenSans-Bold.ttf")),
    ("OpenSans-Italic.ttf", "Open Sans", font!("OpenSans-Italic.ttf")),
    ("OpenSans-BoldItalic.ttf", "Open Sans", font!("OpenSans-BoldItalic.ttf")),
    ("GoogleSans-Regular.ttf", "Google Sans", font!("GoogleSans-Regular.ttf")),
    ("GoogleSans-Bold.ttf", "Google Sans", font!("GoogleSans-Bold.ttf")),
    ("GoogleSans-Italic.ttf", "Google Sans", font!("GoogleSans-Italic.ttf")),
    ("GoogleSans-BoldItalic.ttf", "Google Sans", font!("GoogleSans-BoldItalic.ttf")),
    ("Calibri-Regular.ttf", "Calibri", font!("Calibri-Regular.ttf")),
    ("Calibri-Bold.ttf", "Calibri", font!("Calibri-Bold.ttf")),
    ("Calibri-Italic.ttf", "Calibri", font!("Calibri-Italic.ttf")),
    ("Calibri-BoldItalic.ttf", "Calibri", font!("Calibri-BoldItalic.ttf")),
    ("Verdana-Regular.ttf", "Verdana", font!("Verdana-Regular.ttf")),
    ("Verdana-Bold.ttf", "Verdana", font!("Verdana-Bold.ttf")),
    ("Verdana-Italic.ttf", "Verdana", font!("Verdana-Italic.ttf")),
    ("Verdana-BoldItalic.ttf", "Verdana", font!("Verdana-BoldItalic.ttf")),
    // Embedded Persian / Arabic fonts (6 families × Regular, Bold)
    ("Vazirmatn-Regular.ttf", "Vazirmatn", font!("Vazirmatn-Regular.ttf")),
    ("Vazirmatn-Bold.ttf", "Vazirmatn", font!("Vazirmatn-Bold.ttf")),
    ("Alibaba-Regular.ttf", "Alibaba", font!("Alibaba-Regular.ttf")),
    ("Alibaba-Bold.ttf", "Alibaba", font!("Alibaba-Bold.ttf")),
    ("Estedad-Regular.ttf", "Estedad", font!("Estedad-Regular.ttf")),
    ("Estedad-Bold.ttf", "Estedad", font!("Estedad-Bold.ttf")),
    ("Samim-Regular.ttf", "Samim", font!("Samim-Regular.ttf")),
    ("Samim-Bold.ttf", "Samim", font!("Samim-Bold.ttf")),
    ("Parastoo-Regular.ttf", "Parastoo", font!("Parastoo-Regular.ttf")),
    ("Parastoo-Bold.ttf", "Parastoo", font!("Parastoo-Bold.ttf")),
    ("Sahel-Regular.ttf", "Sahel", font!("Sahel-Regular.ttf")),
    ("Sahel-Bold.ttf", "Sahel", font!("Sahel-Bold.ttf")),
];

/// The application icon embedded in the exe by build.rs.
#[cfg(test)]
pub const APP_ICO: &[u8] = include_bytes!("../../assets/app.ico");

pub fn font_data() -> Vec<Cow<'static, [u8]>> {
    FONTS.iter().map(|(_, _, b)| Cow::Borrowed(*b)).collect()
}

/// Resolves the stored English / primary UI font family (empty falls back to Open Sans).
pub fn resolve_english_family(stored: &str) -> String {
    let s = stored.trim();
    if s.is_empty() {
        DEFAULT_ENGLISH_FONT.to_string()
    } else {
        s.to_string()
    }
}

/// Resolves the stored Persian / Arabic fallback font family (empty falls back to Vazirmatn).
pub fn resolve_persian_family(stored: &str) -> String {
    let s = stored.trim();
    if s.is_empty() {
        DEFAULT_PERSIAN_FONT.to_string()
    } else {
        s.to_string()
    }
}

/// Fallback chain tried when the primary English family has no glyph (e.g. Persian/Arabic text).
pub fn fallbacks_for(english: &str, persian: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut push_unique = |name: &str| {
        if !name.is_empty()
            && !name.eq_ignore_ascii_case(english)
            && !v.iter().any(|x: &String| x.eq_ignore_ascii_case(name))
        {
            v.push(name.to_string());
        }
    };
    push_unique(persian);
    push_unique(DEFAULT_PERSIAN_FONT);
    push_unique("Segoe UI");
    v
}

/// Filters installed system font names to remove blanks, duplicates, and any families already
/// listed in the embedded section, then sorts alphabetically (case-insensitive).
pub fn system_font_list(all_fonts: &[String], embedded: &[&str]) -> Vec<String> {
    let mut seen: HashSet<String> = embedded.iter().map(|s| s.to_lowercase()).collect();
    let mut out = Vec::new();
    for raw in all_fonts {
        let name = raw.trim();
        if name.is_empty() || name.starts_with('@') {
            continue;
        }
        let key = name.to_lowercase();
        if seen.insert(key) {
            out.push(name.to_string());
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

pub const ZOOM_MIN: f32 = 0.6;
pub const ZOOM_MAX: f32 = 1.6;

pub fn clamp_zoom(z: f32) -> f32 {
    if !z.is_finite() || z <= 0.0 { 1.0 } else { z.clamp(ZOOM_MIN, ZOOM_MAX) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_font_is_a_truetype_file() {
        assert_eq!(FONTS.len(), 28);
        for (name, family, bytes) in FONTS {
            assert!(bytes.len() > 10_000, "{name}");
            assert!(bytes[..4] == [0, 1, 0, 0] || &bytes[..4] == b"OTTO", "{name}");
            let utf16: Vec<u8> = family.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
            assert!(
                bytes.windows(utf16.len()).any(|w| w == utf16.as_slice()),
                "{name} missing family name {family}"
            );
        }
    }

    #[test]
    fn app_icon_is_a_windows_icon_with_several_sizes() {
        assert_eq!(&APP_ICO[..4], &[0, 0, 1, 0]);
        let count = u16::from_le_bytes([APP_ICO[4], APP_ICO[5]]);
        assert!(count >= 4, "icon images: {count}");
    }

    #[test]
    fn font_choice_resolution_and_fallbacks() {
        assert_eq!(resolve_english_family(""), "Open Sans");
        assert_eq!(resolve_english_family("Google Sans"), "Google Sans");
        assert_eq!(resolve_english_family("Arial"), "Arial");
        assert_eq!(resolve_persian_family(""), "Vazirmatn");
        assert_eq!(resolve_persian_family("Estedad"), "Estedad");
        assert_eq!(
            fallbacks_for("Calibri", "Sahel"),
            vec!["Sahel".to_string(), "Vazirmatn".to_string(), "Segoe UI".to_string()]
        );
        assert_eq!(
            fallbacks_for("Open Sans", "Vazirmatn"),
            vec!["Vazirmatn".to_string(), "Segoe UI".to_string()]
        );
        assert_eq!(
            fallbacks_for("Vazirmatn", "Vazirmatn"),
            vec!["Segoe UI".to_string()]
        );
    }

    #[test]
    fn system_font_list_deduplicates_excludes_embedded_and_sorts() {
        let raw = vec![
            "Tahoma".into(),
            "Open Sans".into(),
            "open sans".into(),
            "Arial".into(),
            "arial".into(),
            "@VerticalFont".into(),
            "  ".into(),
            "Consolas".into(),
            "Calibri".into(),
        ];
        let sys = system_font_list(&raw, EMBEDDED_ENGLISH_FONTS);
        assert_eq!(sys, vec!["Arial", "Consolas", "Tahoma"]);
    }

    #[test]
    fn zoom_is_clamped_to_original_range() {
        assert_eq!(clamp_zoom(0.1), 0.6);
        assert_eq!(clamp_zoom(3.0), 1.6);
        assert_eq!(clamp_zoom(1.25), 1.25);
        assert_eq!(clamp_zoom(0.0), 1.0);
        assert_eq!(clamp_zoom(f32::NAN), 1.0);
    }
}
