//! Palette taken from 1by1Player/App.axaml (dark + light theme dictionaries, brand purple accent),
//! plus the named colour themes of the RoslynPad / RoslynDroid theme catalog.

use gpui::{Rgba, rgb};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg: Rgba,
    pub fg: Rgba,
    pub subtle: Rgba,
    pub hover: Rgba,
    pub accent: Rgba,
}

/// One selectable theme. "name" is the value stored in settings.json.
#[derive(Clone, Copy, Debug)]
pub struct ThemeEntry {
    pub name: &'static str,
    /// True when the theme paints on a dark background.
    #[cfg_attr(not(test), allow(dead_code))]
    pub dark: bool,
    theme: Option<Theme>,
}

const fn rgb_const(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

const fn palette(bg: u32, fg: u32, subtle: u32, hover: u32, accent: u32) -> Theme {
    Theme {
        bg: rgb_const(bg),
        fg: rgb_const(fg),
        subtle: rgb_const(subtle),
        hover: rgb_const(hover),
        accent: rgb_const(accent),
    }
}

/// Every selectable theme, in display order. "System", "Dark" and "Light" keep their original
/// meaning and palettes; the named themes come from the RoslynPad catalog
/// (bg = background, fg = text, subtle = border, hover = alternate surface, accent = accent).
pub const THEMES: &[ThemeEntry] = &[
    ThemeEntry { name: "System", dark: true, theme: None },
    ThemeEntry { name: "Dark", dark: true, theme: None },
    ThemeEntry { name: "Light", dark: false, theme: None },
    //                               bg        fg        border    surface   accent
    ThemeEntry { name: "VS Dark+", dark: true, theme: Some(palette(0x181818, 0xD4D4D4, 0x333333, 0x282828, 0x007ACC)) },
    ThemeEntry { name: "Monokai", dark: true, theme: Some(palette(0x1E1F1C, 0xF8F8F2, 0x414339, 0x34352E, 0xA6E22E)) },
    ThemeEntry { name: "One Dark Pro", dark: true, theme: Some(palette(0x21252B, 0xABB2BF, 0x3B4048, 0x313640, 0x61AFEF)) },
    ThemeEntry { name: "Dracula", dark: true, theme: Some(palette(0x21222C, 0xF8F8F2, 0x44475A, 0x343746, 0xBD93F9)) },
    ThemeEntry { name: "Blazer", dark: true, theme: Some(palette(0x09121C, 0xD9E6F2, 0x20374F, 0x16293D, 0x7A7AB8)) },
    ThemeEntry { name: "QB64 Super Dark Blue", dark: true, theme: Some(palette(0x000027, 0xD4D4D4, 0x1C2A52, 0x0D1440, 0x007ACC)) },
    ThemeEntry { name: "Nord", dark: true, theme: Some(palette(0x242933, 0xD8DEE9, 0x434C5E, 0x3B4252, 0x88C0D0)) },
    ThemeEntry { name: "Ubuntu", dark: true, theme: Some(palette(0x300A24, 0xD4D4D4, 0x632550, 0x4A1438, 0xE95420)) },
    ThemeEntry { name: "VS Blue", dark: false, theme: Some(palette(0xCBD6EC, 0x1B1B1B, 0x9AAED4, 0xBCCAE6, 0x3E5896)) },
    ThemeEntry { name: "VS Light", dark: false, theme: Some(palette(0xF3F3F3, 0x1E1E1E, 0xD0D0D0, 0xE0E0E0, 0x005FB8)) },
];

/// Returns the canonical catalog name for a stored value (trimmed, case-insensitive),
/// or None if it is not a known theme.
pub fn canonical_theme_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name)).map(|t| t.name)
}

/// Normalizes a stored theme preference: known names become canonical, anything else "System".
pub fn sanitize_theme_name(name: &str) -> &'static str {
    canonical_theme_name(name).unwrap_or("System")
}

fn theme_entry(canonical: &str) -> &'static ThemeEntry {
    THEMES.iter().find(|t| t.name == canonical).unwrap_or(&THEMES[0])
}

/// Palette used for the preview swatch of a catalog entry (System shows the current OS palette).
pub fn preview_theme(entry: &ThemeEntry) -> Theme {
    Theme::resolve(entry.name)
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            bg: rgb(0x2B2B2E),
            fg: rgb(0xE6E6E6),
            subtle: rgb(0x45454B),
            hover: rgb(0x3A3A40),
            accent: rgb(0x8A63D2),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: rgb(0xFAFAFA),
            fg: rgb(0x1F1F1F),
            subtle: rgb(0xD0D0D6),
            hover: rgb(0xE9E9EE),
            accent: rgb(0x8A63D2),
        }
    }

    /// Resolves a stored preference ("System", "Dark", "Light" or any named catalog theme).
    pub fn resolve(preference: &str) -> Self {
        match sanitize_theme_name(preference) {
            "Light" => Self::light(),
            "Dark" => Self::dark(),
            "System" => {
                if system_prefers_dark() { Self::dark() } else { Self::light() }
            }
            named => theme_entry(named).theme.unwrap_or_else(Self::dark),
        }
    }
}

/// Reads the Windows "AppsUseLightTheme" setting (same as WinTheme.IsDark in the C# player).
#[cfg(windows)]
pub fn system_prefers_dark() -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            hkey: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            typ: *mut u32,
            data: *mut u8,
            data_len: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0".encode_utf16().collect();
    let val: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut data: u32 = 1;
    let mut len: u32 = 4;
    // SAFETY: all pointers reference valid, correctly sized buffers for the duration of the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut u8,
            &mut len,
        )
    };
    status == 0 && data == 0
}

#[cfg(not(windows))]
pub fn system_prefers_dark() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Rgba) -> u32 {
        let ch = |v: f32| (v * 255.0).round() as u32;
        (ch(c.r) << 16) | (ch(c.g) << 8) | ch(c.b)
    }

    #[test]
    fn catalog_keeps_legacy_names_and_has_all_roslynpad_themes() {
        let names: Vec<&str> = THEMES.iter().map(|t| t.name).collect();
        assert_eq!(&names[..3], &["System", "Dark", "Light"]);
        for n in [
            "VS Dark+", "Monokai", "One Dark Pro", "Dracula", "Blazer", "QB64 Super Dark Blue",
            "Nord", "Ubuntu", "VS Blue", "VS Light",
        ] {
            assert!(names.contains(&n), "missing {n}");
        }
        assert_eq!(names.len(), 13);
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "duplicate theme names");
    }

    #[test]
    fn legacy_preferences_resolve_to_original_palettes() {
        assert_eq!(hex(Theme::resolve("Dark").bg), 0x2B2B2E);
        assert_eq!(hex(Theme::resolve("Light").bg), 0xFAFAFA);
        let system = hex(Theme::resolve("System").bg);
        assert!(system == 0x2B2B2E || system == 0xFAFAFA);
        assert_eq!(hex(Theme::resolve("System").bg), hex(Theme::resolve("").bg));
    }

    #[test]
    fn named_themes_resolve_to_their_palettes() {
        let dracula = Theme::resolve("Dracula");
        assert_eq!(hex(dracula.bg), 0x21222C);
        assert_eq!(hex(dracula.fg), 0xF8F8F2);
        assert_eq!(hex(dracula.accent), 0xBD93F9);
        assert_eq!(hex(Theme::resolve("ubuntu").bg), 0x300A24);
        assert_eq!(hex(Theme::resolve("  VS Light ").bg), 0xF3F3F3);
        assert_eq!(hex(Theme::resolve("QB64 Super Dark Blue").bg), 0x000027);
        for entry in THEMES.iter().filter(|t| t.theme.is_some()) {
            let p = preview_theme(entry);
            assert_eq!(hex(p.bg), hex(entry.theme.unwrap().bg));
            assert_ne!(hex(p.bg), hex(p.fg), "{} has no contrast", entry.name);
        }
        let light: Vec<&str> = THEMES.iter().filter(|t| !t.dark).map(|t| t.name).collect();
        assert_eq!(light, vec!["Light", "VS Blue", "VS Light"]);
    }

    #[test]
    fn theme_names_are_sanitized() {
        assert_eq!(sanitize_theme_name("System"), "System");
        assert_eq!(sanitize_theme_name("Dark"), "Dark");
        assert_eq!(sanitize_theme_name("Light"), "Light");
        assert_eq!(sanitize_theme_name("dracula"), "Dracula");
        assert_eq!(sanitize_theme_name(" one dark pro "), "One Dark Pro");
        assert_eq!(sanitize_theme_name("vs dark+"), "VS Dark+");
        assert_eq!(sanitize_theme_name("Blue"), "System");
        assert_eq!(sanitize_theme_name(""), "System");
        assert_eq!(canonical_theme_name("Nope"), None);
        assert_eq!(hex(Theme::resolve("Blue").bg), hex(Theme::resolve("System").bg));
    }
}
