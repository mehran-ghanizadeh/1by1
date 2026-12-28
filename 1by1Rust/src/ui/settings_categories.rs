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
    /// Sidebar order (standalone).
    pub const ALL: [SettingsCategory; 4] = [
        SettingsCategory::Display,
        SettingsCategory::Font,
        SettingsCategory::AudioMidi,
        SettingsCategory::Integration,
    ];

    /// Sidebar order when embedded in Visual Studio (OS shell Integration tab is omitted).
    pub const EMBEDDED: [SettingsCategory; 3] = [
        SettingsCategory::Display,
        SettingsCategory::Font,
        SettingsCategory::AudioMidi,
    ];

    /// Visible categories for the current launch mode.
    pub fn visible(embedded: bool) -> &'static [SettingsCategory] {
        if embedded { &Self::EMBEDDED } else { &Self::ALL }
    }

    /// Ensures the active category is valid for the current launch mode, falling back to Display.
    pub fn normalize(self, embedded: bool) -> SettingsCategory {
        if embedded && self == SettingsCategory::Integration {
            SettingsCategory::Display
        } else {
            self
        }
    }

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

    #[test]
    fn embedded_mode_hides_integration_and_normalizes_to_display() {
        assert_eq!(SettingsCategory::visible(false), &SettingsCategory::ALL);
        assert_eq!(SettingsCategory::visible(true), &SettingsCategory::EMBEDDED);
        assert!(!SettingsCategory::visible(true).contains(&SettingsCategory::Integration));
        assert_eq!(SettingsCategory::Integration.normalize(true), SettingsCategory::Display);
        assert_eq!(SettingsCategory::Integration.normalize(false), SettingsCategory::Integration);
        assert_eq!(SettingsCategory::Font.normalize(true), SettingsCategory::Font);
        assert_eq!(SettingsCategory::AudioMidi.normalize(true), SettingsCategory::AudioMidi);
    }
}
