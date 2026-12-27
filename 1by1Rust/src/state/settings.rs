//! JSON settings persistence: %APPDATA%\1by1\settings.json (app config dir).

use super::queue::RepeatMode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};


/// Active window/view mode persisted across launches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WindowMode {
    #[default]
    Normal,
    ExpandedCassette,
    FloatingCassette,
}

impl WindowMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::ExpandedCassette => "ExpandedCassette",
            Self::FloatingCassette => "FloatingCassette",
        }
    }

    pub fn from_setting(name: &str) -> Self {
        match name.trim() {
            "ExpandedCassette" => Self::ExpandedCassette,
            "FloatingCassette" => Self::FloatingCassette,
            _ => Self::Normal,
        }
    }

    pub fn sanitize_setting(name: &str) -> &'static str {
        Self::from_setting(name).name()
    }
}

fn default_window_mode() -> String {
    WindowMode::Normal.name().into()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Last browsed folder ("" = drive list).
    pub last_path: String,
    /// Volume slider position 0..=1 (the original stores the slider position, not the gain).
    pub volume: f32,
    pub muted: bool,
    pub repeat_mode: RepeatMode,
    /// Shuffle is independent of repeat: the next track is picked at random.
    pub shuffle: bool,
    /// "System" | "Dark" | "Light"
    pub theme: String,
    /// Primary / English UI font family (default: "Open Sans").
    pub font_family: String,
    /// Persian / Arabic fallback font family (default: "Vazirmatn").
    pub persian_font_family: String,
    pub font_bold: bool,
    pub font_italic: bool,
    /// Whole-UI zoom multiplier, 0.6..=1.6 (1.0 = default), as in the original.
    pub ui_zoom: f32,
    /// SoundFont selection for MIDI: "" = default (Weeds GM4 if present), an original "@token",
    /// or a path to a .sf2 file.
    pub sound_font: String,
    /// Equalizer on/off (the band gains are kept while it is off).
    pub eq_enabled: bool,
    /// 10 EQ band gains in dB, -12..=12 (31 Hz .. 16 kHz).
    pub eq_gains: Vec<f32>,
    /// Name of the last chosen EQ preset, or "Custom".
    pub eq_preset: String,
    /// Playback speed (tempo, pitch preserved), 0.2..=5.0.
    pub speed: f32,
    /// Pitch shift in semitones, -10..=10.
    pub pitch: f32,
    /// Show playback progress on the Windows taskbar button.
    pub taskbar_progress: bool,
    /// Keep the window above other windows ("Pin to top" titlebar toggle).
    pub always_on_top: bool,
    /// Cassette plastic-shell colour: "Random" (default) or a fixed colour name
    /// (Slate, Charcoal, Ivory, Cobalt, Burgundy, Forest, Amber, Smoke).
    #[serde(default = "default_cassette_shell")]
    pub cassette_shell: String,
    /// Active window/view mode: "Normal" | "ExpandedCassette" | "FloatingCassette".
    #[serde(default = "default_window_mode")]
    pub window_mode: String,
    /// Saved normal window outer rectangle (physical screen px on Windows).
    #[serde(default)]
    pub window_x: Option<i32>,
    #[serde(default)]
    pub window_y: Option<i32>,
    #[serde(default)]
    pub window_width: Option<i32>,
    #[serde(default)]
    pub window_height: Option<i32>,
    /// Saved floating cassette window outer rectangle (physical screen px on Windows).
    #[serde(default)]
    pub floating_x: Option<i32>,
    #[serde(default)]
    pub floating_y: Option<i32>,
    #[serde(default)]
    pub floating_width: Option<i32>,
    #[serde(default)]
    pub floating_height: Option<i32>,
    /// Last loaded/playing audio file path (restored paused at last_position_ms on next launch).
    #[serde(default)]
    pub last_track: String,
    /// Last playback position in milliseconds.
    #[serde(default)]
    pub last_position_ms: u64,
    /// Height of the track/folder list rows, as a percentage of the default row height
    /// (50..=200, 100 = default).
    #[serde(default = "default_list_item_height_pct")]
    pub list_item_height_pct: u16,
}

/// Default list row height percentage.
pub const LIST_ITEM_HEIGHT_PCT_DEFAULT: u16 = 100;
/// Smallest list row height percentage.
pub const LIST_ITEM_HEIGHT_PCT_MIN: u16 = 50;
/// Largest list row height percentage.
pub const LIST_ITEM_HEIGHT_PCT_MAX: u16 = 200;
/// Default (100 %) track/folder list row height, in rem.
pub const LIST_ROW_HEIGHT_REM: f32 = 1.5;

fn default_list_item_height_pct() -> u16 {
    LIST_ITEM_HEIGHT_PCT_DEFAULT
}

/// Clamps a list row height percentage into 50..=200.
pub fn clamp_list_item_height_pct(pct: u16) -> u16 {
    pct.clamp(LIST_ITEM_HEIGHT_PCT_MIN, LIST_ITEM_HEIGHT_PCT_MAX)
}

/// Track/folder list row height in rem for a given percentage.
pub fn list_row_height_rem(pct: u16) -> f32 {
    LIST_ROW_HEIGHT_REM * clamp_list_item_height_pct(pct) as f32 / 100.0
}

fn default_cassette_shell() -> String {
    "Random".into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last_path: String::new(),
            volume: 0.7,
            muted: false,
            repeat_mode: RepeatMode::None,
            shuffle: false,
            theme: "System".into(),
            font_family: crate::ui::fonts::DEFAULT_ENGLISH_FONT.into(),
            persian_font_family: crate::ui::fonts::DEFAULT_PERSIAN_FONT.into(),
            font_bold: false,
            font_italic: false,
            ui_zoom: 1.0,
            sound_font: String::new(),
            eq_enabled: true,
            eq_gains: vec![0.0; crate::audio::eq::BAND_COUNT],
            eq_preset: "Flat".into(),
            speed: 1.0,
            pitch: 0.0,
            taskbar_progress: true,
            always_on_top: false,
            cassette_shell: default_cassette_shell(),
            window_mode: default_window_mode(),
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            floating_x: None,
            floating_y: None,
            floating_width: None,
            floating_height: None,
            last_track: String::new(),
            last_position_ms: 0,
            list_item_height_pct: default_list_item_height_pct(),
        }
    }
}

impl Settings {
    /// The EQ gains as a fixed-size array (missing bands are 0 dB, values clamped).
    pub fn eq_gain_array(&self) -> [f32; crate::audio::eq::BAND_COUNT] {
        std::array::from_fn(|i| crate::audio::eq::clamp_gain(self.eq_gains.get(i).copied().unwrap_or(0.0)))
    }



    pub fn saved_window_rect(&self) -> Option<crate::platform::SavedWindowRect> {
        Some(crate::platform::SavedWindowRect {
            x: self.window_x?,
            y: self.window_y?,
            width: self.window_width.filter(|&w| w > 0)?,
            height: self.window_height.filter(|&h| h > 0)?,
        })
    }

    pub fn saved_floating_rect(&self) -> Option<crate::platform::SavedWindowRect> {
        Some(crate::platform::SavedWindowRect {
            x: self.floating_x?,
            y: self.floating_y?,
            width: self.floating_width.filter(|&w| w > 0)?,
            height: self.floating_height.filter(|&h| h > 0)?,
        })
    }

    pub fn sanitized(mut self) -> Self {
        if !self.volume.is_finite() {
            self.volume = 0.7;
        }
        self.volume = self.volume.clamp(0.0, 1.0);
        self.ui_zoom = crate::ui::fonts::clamp_zoom(self.ui_zoom);
        self.font_family = crate::ui::fonts::resolve_english_family(&self.font_family);
        self.persian_font_family = crate::ui::fonts::resolve_persian_family(&self.persian_font_family);
        self.eq_gains = self.eq_gain_array().to_vec();
        self.speed = crate::audio::speed::clamp_speed(self.speed);
        self.pitch = crate::audio::speed::clamp_pitch(self.pitch);
        if self.eq_preset != crate::audio::eq::CUSTOM_PRESET && crate::audio::eq::preset_gains(&self.eq_preset).is_none() {
            self.eq_preset = crate::audio::eq::preset_for_gains(&self.eq_gain_array()).to_string();
        }
        self.theme = crate::ui::theme::sanitize_theme_name(&self.theme).to_string();
        self.cassette_shell = crate::ui::cassette::CassetteShellColor::sanitize_setting(&self.cassette_shell).to_string();
        self.window_mode = WindowMode::sanitize_setting(&self.window_mode).to_string();
        self.list_item_height_pct = clamp_list_item_height_pct(self.list_item_height_pct);
        if self.window_width.is_some_and(|w| w <= 0) || self.window_height.is_some_and(|h| h <= 0) {
            self.window_x = None;
            self.window_y = None;
            self.window_width = None;
            self.window_height = None;
        }
        if self.floating_width.is_some_and(|w| w <= 0) || self.floating_height.is_some_and(|h| h <= 0) {
            self.floating_x = None;
            self.floating_y = None;
            self.floating_width = None;
            self.floating_height = None;
        }
        // Older files stored shuffle as a fourth repeat mode.
        if self.repeat_mode == RepeatMode::LegacyShuffle {
            self.shuffle = true;
            self.repeat_mode = RepeatMode::None;
        }
        self
    }

    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str::<Settings>(text.trim_start_matches('\u{feff}'))
                .unwrap_or_default()
                .sanitized(),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // write to a temp file then rename so a crash can't leave a half-written file
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }
}

/// %APPDATA%\1by1\settings.json on Windows; $XDG_CONFIG_HOME/1by1/settings.json elsewhere.
pub fn settings_path() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_else(|| PathBuf::from(".")).join("1by1").join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_values() {
        let s = Settings {
            last_path: "D:\\Music\\آهنگ".into(),
            volume: 0.35,
            muted: true,
            repeat_mode: RepeatMode::RepeatAll,
            shuffle: true,
            theme: "Dark".into(),
            font_family: "Google Sans".into(),
            persian_font_family: "Estedad".into(),
            font_bold: true,
            font_italic: false,
            ui_zoom: 1.3,
            sound_font: String::new(),
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"shuffle\":true"));
        assert!(!json.contains("\"Shuffle\""));
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn missing_fields_use_defaults_and_unknown_fields_are_ignored() {
        let s: Settings = serde_json::from_str(r#"{ "volume": 0.2, "future_field": 1 }"#).unwrap();
        assert_eq!(s.volume, 0.2);
        assert_eq!(s.repeat_mode, RepeatMode::None);
        assert!(!s.shuffle);
        assert_eq!(s.last_path, "");
        let bad: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(bad, Settings::default());
    }

    #[test]
    fn volume_is_clamped_on_load() {
        let s: Settings = serde_json::from_str(r#"{ "volume": 4.0 }"#).unwrap();
        assert_eq!(s.sanitized().volume, 1.0);
    }

    #[test]
    fn save_and_load_from_disk() {
        let dir = std::env::temp_dir().join(format!("1by1-settings-test-{}", std::process::id()));
        let path = dir.join("nested").join("settings.json");
        let s = Settings { last_path: "C:\\".into(), repeat_mode: RepeatMode::RepeatOne, ..Default::default() };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn font_and_zoom_round_trip_through_disk() {
        let dir = std::env::temp_dir().join(format!("1by1-fontzoom-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = Settings {
            font_family: "Calibri".into(),
            persian_font_family: "Alibaba".into(),
            font_bold: false,
            font_italic: true,
            ui_zoom: 0.8,
            ..Default::default()
        };
        s.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"font_family\""));
        assert!(text.contains("\"persian_font_family\""));
        assert!(text.contains("\"ui_zoom\""));
        assert_eq!(Settings::load_from(&path), s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn font_and_zoom_are_sanitized_and_default_for_old_files() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.font_family, "Open Sans");
        assert_eq!(old.persian_font_family, "Vazirmatn");
        assert!(!old.font_bold && !old.font_italic);
        assert_eq!(old.ui_zoom, 1.0);
        // Legacy empty string migrates cleanly to defaults; custom system fonts are preserved.
        let legacy: Settings = serde_json::from_str::<Settings>(r#"{ "font_family": "", "persian_font_family": "  " }"#).unwrap().sanitized();
        assert_eq!(legacy.font_family, "Open Sans");
        assert_eq!(legacy.persian_font_family, "Vazirmatn");
        let wild: Settings = serde_json::from_str::<Settings>(r#"{ "ui_zoom": 9.0, "font_family": "Comic Sans MS", "persian_font_family": "Sahel", "theme": "Blue" }"#).unwrap().sanitized();
        assert_eq!(wild.ui_zoom, 1.6);
        assert_eq!(wild.font_family, "Comic Sans MS");
        assert_eq!(wild.persian_font_family, "Sahel");
        assert_eq!(wild.theme, "System");
        let small: Settings = serde_json::from_str(r#"{ "ui_zoom": 0.2 }"#).unwrap();
        assert_eq!(small.sanitized().ui_zoom, 0.6);
    }
    #[test]
    fn sound_font_round_trips_and_defaults_for_old_files() {
        let dir = std::env::temp_dir().join(format!("1by1-soundfont-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = Settings { sound_font: "D:\\SoundFonts\\Mine.sf2".into(), ..Default::default() };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
        let old: Settings = serde_json::from_str(r#"{ "volume": 0.5, "ui_zoom": 1.2 }"#).unwrap();
        assert_eq!(old.sound_font, "");
        assert_eq!(Settings::default().sound_font, "");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn eq_speed_pitch_round_trip_default_and_clamp() {
        let dir = std::env::temp_dir().join(format!("1by1-eq-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = Settings {
            eq_enabled: false,
            eq_gains: vec![1.0, 2.0, 3.0, 0.0, -1.0, -2.0, 0.5, 0.0, 4.0, 5.0],
            eq_preset: "Custom".into(),
            speed: 1.25,
            pitch: -3.0,
            ..Default::default()
        };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
        let _ = std::fs::remove_dir_all(&dir);

        let old: Settings = serde_json::from_str::<Settings>(r#"{ "volume": 0.5, "sound_font": "" }"#).unwrap().sanitized();
        assert!(old.eq_enabled);
        assert_eq!(old.eq_gains, vec![0.0; 10]);
        assert_eq!(old.eq_preset, "Flat");
        assert_eq!(old.speed, 1.0);
        assert_eq!(old.pitch, 0.0);

        let wild: Settings = serde_json::from_str::<Settings>(
            r#"{ "eq_gains": [40, -40, 3], "speed": 12, "pitch": -30, "eq_preset": "Nope" }"#,
        ).unwrap().sanitized();
        assert_eq!(wild.eq_gains, vec![12.0, -12.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(wild.speed, 5.0);
        assert_eq!(wild.pitch, -10.0);
        assert_eq!(wild.eq_preset, "Custom");
    }

    #[test]
    fn legacy_shuffle_repeat_mode_migrates_to_shuffle_flag() {
        let dir = std::env::temp_dir().join(format!("1by1-shuffle-migrate-{}", std::process::id()));
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{ "volume": 0.5, "repeat_mode": "Shuffle" }"#).unwrap();
        let s = Settings::load_from(&path);
        assert!(s.shuffle);
        assert_eq!(s.repeat_mode, RepeatMode::None);
        assert_eq!(s.volume, 0.5);
        s.save_to(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\"shuffle\": true"));
        assert!(!saved.contains("\"Shuffle\""));
        let again = Settings::load_from(&path);
        assert_eq!(again, s);

        let both: Settings = serde_json::from_str::<Settings>(r#"{ "repeat_mode": "RepeatOne", "shuffle": true }"#).unwrap().sanitized();
        assert!(both.shuffle);
        assert_eq!(both.repeat_mode, RepeatMode::RepeatOne);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn taskbar_progress_defaults_true_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("1by1-taskbar-setting-{}", std::process::id()));
        let path = dir.join("settings.json");
        let old: Settings = serde_json::from_str::<Settings>(r#"{ "volume": 0.5 }"#).unwrap().sanitized();
        assert!(old.taskbar_progress);
        assert!(Settings::default().taskbar_progress);

        let off = Settings { taskbar_progress: false, ..Default::default() };
        off.save_to(&path).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(!loaded.taskbar_progress);
        assert_eq!(loaded, off);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn always_on_top_defaults_false_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("1by1-always-on-top-setting-{}", std::process::id()));
        let path = dir.join("settings.json");
        // Settings files written before the pin-to-top button existed have no such key.
        let old: Settings = serde_json::from_str::<Settings>(r#"{ "volume": 0.5 }"#).unwrap().sanitized();
        assert!(!old.always_on_top);
        assert!(!Settings::default().always_on_top);

        let on = Settings { always_on_top: true, ..Default::default() };
        on.save_to(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("always_on_top"));
        let loaded = Settings::load_from(&path);
        assert!(loaded.always_on_top);
        assert_eq!(loaded, on);

        let off = Settings { always_on_top: false, ..on };
        off.save_to(&path).unwrap();
        assert!(!Settings::load_from(&path).always_on_top);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cassette_shell_defaults_random_sanitizes_and_round_trips() {
        assert_eq!(Settings::default().cassette_shell, "Random");
        // Files written before the setting existed have no such key.
        let old: Settings = serde_json::from_str::<Settings>(r#"{ "volume": 0.5 }"#).unwrap().sanitized();
        assert_eq!(old.cassette_shell, "Random");
        let unknown: Settings = serde_json::from_str::<Settings>(r#"{ "cassette_shell": "Neon" }"#).unwrap().sanitized();
        assert_eq!(unknown.cassette_shell, "Random");
        let lower: Settings = serde_json::from_str::<Settings>(r#"{ "cassette_shell": "ivory" }"#).unwrap().sanitized();
        assert_eq!(lower.cassette_shell, "Ivory");

        let dir = std::env::temp_dir().join(format!("1by1-cassette-shell-setting-{}", std::process::id()));
        let path = dir.join("settings.json");
        for name in ["Burgundy", "Random", "Smoke"] {
            let s = Settings { cassette_shell: name.into(), ..Default::default() };
            s.save_to(&path).unwrap();
            let loaded = Settings::load_from(&path);
            assert_eq!(loaded.cassette_shell, name);
            assert_eq!(loaded, s);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_mode_rects_and_playback_state_roundtrip_and_backcompat() {
        // Legacy JSON missing new fields deserializes cleanly with defaults.
        let legacy: Settings = serde_json::from_str(r#"{"volume": 0.5, "shuffle": true}"#).unwrap();
        let legacy = legacy.sanitized();
        assert_eq!(legacy.window_mode, "Normal");
        assert!(legacy.saved_window_rect().is_none());
        assert!(legacy.saved_floating_rect().is_none());
        assert_eq!(legacy.last_track, "");
        assert_eq!(legacy.last_position_ms, 0);

        // Full round-trip preserves normal rect, floating rect, view mode, and playback state.
        let s = Settings {
            window_mode: "FloatingCassette".into(),
            window_x: Some(120),
            window_y: Some(80),
            window_width: Some(500),
            window_height: Some(640),
            floating_x: Some(900),
            floating_y: Some(200),
            floating_width: Some(420),
            floating_height: Some(290),
            last_track: r"D:Musicsong.mp3".into(),
            last_position_ms: 42_500,
            ..Settings::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str::<Settings>(&json).unwrap().sanitized();
        assert_eq!(back.window_mode, "FloatingCassette");
        assert_eq!(back.saved_window_rect(), Some(crate::platform::SavedWindowRect { x: 120, y: 80, width: 500, height: 640 }));
        assert_eq!(back.saved_floating_rect(), Some(crate::platform::SavedWindowRect { x: 900, y: 200, width: 420, height: 290 }));
        assert_eq!(back.last_track, r"D:Musicsong.mp3");
        assert_eq!(back.last_position_ms, 42_500);

        // Invalid dimensions and unknown window mode sanitize safely.
        let bad = Settings {
            window_mode: "UnknownMode".into(),
            window_x: Some(10),
            window_y: Some(10),
            window_width: Some(-50),
            window_height: Some(300),
            ..Settings::default()
        }.sanitized();
        assert_eq!(bad.window_mode, "Normal");
        assert!(bad.saved_window_rect().is_none());
    }
}

#[cfg(test)]
mod list_item_height_tests {
    use super::*;

    #[test]
    fn list_item_height_defaults_to_100() {
        assert_eq!(Settings::default().list_item_height_pct, 100);
        assert_eq!(default_list_item_height_pct(), LIST_ITEM_HEIGHT_PCT_DEFAULT);
    }

    #[test]
    fn list_item_height_is_clamped_to_50_200() {
        assert_eq!(clamp_list_item_height_pct(0), 50);
        assert_eq!(clamp_list_item_height_pct(49), 50);
        assert_eq!(clamp_list_item_height_pct(50), 50);
        assert_eq!(clamp_list_item_height_pct(100), 100);
        assert_eq!(clamp_list_item_height_pct(200), 200);
        assert_eq!(clamp_list_item_height_pct(201), 200);
        assert_eq!(clamp_list_item_height_pct(u16::MAX), 200);
        let low: Settings = serde_json::from_str(r#"{ "list_item_height_pct": 10 }"#).unwrap();
        assert_eq!(low.sanitized().list_item_height_pct, 50);
        let high: Settings = serde_json::from_str(r#"{ "list_item_height_pct": 900 }"#).unwrap();
        assert_eq!(high.sanitized().list_item_height_pct, 200);
    }

    #[test]
    fn list_item_height_round_trips_and_old_files_default() {
        let s = Settings { list_item_height_pct: 135, ..Settings::default() };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""list_item_height_pct":135"#));
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.list_item_height_pct, 135);
        assert_eq!(back.sanitized().list_item_height_pct, 135);
        // Files written before this setting existed have no key: they load with 100 %.
        let old: Settings = serde_json::from_str(r#"{ "volume": 0.5, "ui_zoom": 1.2 }"#).unwrap();
        assert_eq!(old.list_item_height_pct, 100);
        let empty: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.list_item_height_pct, 100);
    }

    #[test]
    fn list_row_height_scales_with_percentage() {
        assert!((list_row_height_rem(100) - 1.5).abs() < 1e-6);
        assert!((list_row_height_rem(50) - 0.75).abs() < 1e-6);
        assert!((list_row_height_rem(200) - 3.0).abs() < 1e-6);
        // Out-of-range values are clamped before scaling.
        assert!((list_row_height_rem(10) - 0.75).abs() < 1e-6);
        assert!((list_row_height_rem(1000) - 3.0).abs() < 1e-6);
    }
}
