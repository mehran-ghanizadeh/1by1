//! Settings categories shown in the Options sidebar.
//! New categories (for example Online / Ahaang) are added by extending the enum, ALL and the
//! three match arms below.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsCategory {
    Display,
    Font,
    AudioMidi,
    Integration,
}

impl SettingsCategory {
    /// Sidebar order.
    pub const ALL: [SettingsCategory; 4] = [
        SettingsCategory::Display,
        SettingsCategory::Font,
        SettingsCategory::AudioMidi,
        SettingsCategory::Integration,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SettingsCategory::Display => "Display",
            SettingsCategory::Font => "Font",
            SettingsCategory::AudioMidi => "Audio & MIDI",
            SettingsCategory::Integration => "Integration",
        }
    }

    /// Short label for the compact sidebar.
    pub fn sidebar_label(self) -> &'static str {
        match self {
            SettingsCategory::Display => "Display",
            SettingsCategory::Font => "Font",
            SettingsCategory::AudioMidi => "Audio",
            SettingsCategory::Integration => "Integration",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            SettingsCategory::Display => crate::ui::assets::icon_path::SUN,
            SettingsCategory::Font => crate::ui::assets::icon_path::FONT,
            SettingsCategory::AudioMidi => crate::ui::assets::icon_path::AUDIO,
            SettingsCategory::Integration => crate::ui::assets::icon_path::INTEGRATION,
        }
    }

    #[cfg(test)]
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_have_titles_icons_and_stable_order() {
        assert_eq!(SettingsCategory::ALL.len(), 4);
        assert_eq!(SettingsCategory::ALL[0], SettingsCategory::Display);
        for (i, c) in SettingsCategory::ALL.iter().enumerate() {
            assert_eq!(c.index(), i);
            assert!(!c.title().is_empty());
            assert!(!c.sidebar_label().is_empty());
            assert!(crate::ui::assets::ICONS.iter().any(|(p, _)| *p == c.icon()), "{:?} icon missing", c);
        }
        assert_eq!(SettingsCategory::AudioMidi.title(), "Audio & MIDI");
    }
}
