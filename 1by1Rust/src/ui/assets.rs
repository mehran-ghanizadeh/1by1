//! Embedded UI assets. Every SVG under assets/icons is compiled into the executable with
//! include_bytes!, so the player stays a single self-contained exe.

use gpui::{AssetSource, Rgba, SharedString, Styled, Svg, rems, svg};
use std::borrow::Cow;

macro_rules! icon {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../../assets/", $name)).as_slice())
    };
}

/// (asset path, bytes) of every embedded icon.
pub const ICONS: &[(&str, &[u8])] = &[
    icon!("icons/prev.svg"),
    icon!("icons/play.svg"),
    icon!("icons/pause.svg"),
    icon!("icons/next.svg"),
    icon!("icons/stop.svg"),
    icon!("icons/repeat.svg"),
    icon!("icons/repeat-off.svg"),
    icon!("icons/repeat-all.svg"),
    icon!("icons/repeat-one.svg"),
    icon!("icons/shuffle.svg"),
    icon!("icons/volume.svg"),
    icon!("icons/volume-mute.svg"),
    icon!("icons/sun.svg"),
    icon!("icons/moon.svg"),
    icon!("icons/up.svg"),
    icon!("icons/drive.svg"),
    icon!("icons/folder.svg"),
    icon!("icons/audio.svg"),
    icon!("icons/settings.svg"),
    icon!("icons/back.svg"),
    icon!("icons/eq.svg"),
    icon!("icons/font.svg"),
    icon!("icons/chevron-down.svg"),
    icon!("icons/win-min.svg"),
    icon!("icons/win-max.svg"),
    icon!("icons/win-restore.svg"),
    icon!("icons/win-close.svg"),
    icon!("icons/pin.svg"),
    icon!("icons/pin-filled.svg"),
    icon!("icons/reset.svg"),
    icon!("icons/integration.svg"),
    icon!("icons/cassette.svg"),
];

/// Non-SVG raster images embedded into the executable (e.g. titlebar app icon).
pub const IMAGES: &[(&str, &[u8])] = &[
    ("app-icon.png", include_bytes!("../../assets/app-icon.png").as_slice()),
];

pub mod icon_path {
    pub const PREV: &str = "icons/prev.svg";
    pub const PLAY: &str = "icons/play.svg";
    pub const PAUSE: &str = "icons/pause.svg";
    pub const NEXT: &str = "icons/next.svg";
    pub const STOP: &str = "icons/stop.svg";
    #[cfg_attr(not(test), allow(dead_code))]
    pub const REPEAT_OFF: &str = "icons/repeat-off.svg";
    pub const REPEAT_ALL: &str = "icons/repeat-all.svg";
    pub const REPEAT_ONE: &str = "icons/repeat-one.svg";
    pub const SHUFFLE: &str = "icons/shuffle.svg";
    pub const VOLUME: &str = "icons/volume.svg";
    pub const VOLUME_MUTE: &str = "icons/volume-mute.svg";
    pub const SUN: &str = "icons/sun.svg";
    pub const MOON: &str = "icons/moon.svg";
    pub const UP: &str = "icons/up.svg";
    pub const DRIVE: &str = "icons/drive.svg";
    pub const FOLDER: &str = "icons/folder.svg";
    pub const AUDIO: &str = "icons/audio.svg";
    pub const SETTINGS: &str = "icons/settings.svg";
    pub const BACK: &str = "icons/back.svg";
    pub const EQ: &str = "icons/eq.svg";
    pub const FONT: &str = "icons/font.svg";
    pub const CHEVRON_DOWN: &str = "icons/chevron-down.svg";
    pub const WIN_MIN: &str = "icons/win-min.svg";
    pub const WIN_MAX: &str = "icons/win-max.svg";
    pub const WIN_RESTORE: &str = "icons/win-restore.svg";
    pub const WIN_CLOSE: &str = "icons/win-close.svg";
    pub const PIN: &str = "icons/pin.svg";
    pub const PIN_FILLED: &str = "icons/pin-filled.svg";
    pub const RESET: &str = "icons/reset.svg";
    pub const INTEGRATION: &str = "icons/integration.svg";
    pub const CASSETTE: &str = "icons/cassette.svg";
}

/// Serves the embedded icons to GPUI's SVG renderer.
pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let path = path.trim_start_matches('/');
        Ok(ICONS
            .iter()
            .chain(IMAGES.iter())
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let prefix = path.trim_start_matches('/').trim_end_matches('/');
        Ok(ICONS
            .iter()
            .chain(IMAGES.iter())
            .filter(|(p, _)| prefix.is_empty() || p.starts_with(prefix))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}

/// An icon from the embedded set, square, tinted with the given colour.
/// GPUI renders SVGs as alpha masks, so the colour comes from text_color and works in both themes.
pub fn icon_element(path: &'static str, size: f32, color: Rgba) -> Svg {
    svg().path(path).size(rems(size / 16.)).flex_shrink_0().text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_asset_resolves_to_non_empty_svg() {
        let assets = EmbeddedAssets;
        for (path, bytes) in ICONS {
            let loaded = assets.load(path).unwrap().unwrap_or_else(|| panic!("missing {path}"));
            assert!(!loaded.is_empty(), "{path} is empty");
            let text = std::str::from_utf8(&loaded).unwrap_or_else(|_| panic!("{path} is not UTF-8"));
            assert!(text.contains("<svg"), "{path} is not an SVG");
            assert!(text.contains("</svg>"), "{path} is truncated");
            assert!(text.contains("currentColor"), "{path} does not use currentColor");
            assert_eq!(loaded.as_ref(), *bytes);
        }
        assert!(assets.load("icons/does-not-exist.svg").unwrap().is_none());
    }

    #[test]
    fn every_named_icon_path_is_embedded() {
        use icon_path::*;
        for p in [
            PREV, PLAY, PAUSE, NEXT, STOP, REPEAT_OFF, REPEAT_ALL, REPEAT_ONE, SHUFFLE, VOLUME,
            VOLUME_MUTE, SUN, MOON, UP, DRIVE, FOLDER, AUDIO, SETTINGS, BACK, EQ, FONT, CHEVRON_DOWN,
            WIN_MIN, WIN_MAX, WIN_RESTORE, WIN_CLOSE, PIN, PIN_FILLED, RESET, INTEGRATION, CASSETTE,
        ] {
            assert!(ICONS.iter().any(|(q, _)| *q == p), "{p} not embedded");
        }
        assert_eq!(EmbeddedAssets.list("icons").unwrap().len(), ICONS.len());
    }
}
