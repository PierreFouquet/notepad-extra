//! The settings that are kept from one run to the next (#38): zoom (#35), word wrap
//! (#34), line numbers (#41), theme (#36) and the two fonts (#61). A version number
//! is saved with them (ADR-0050).
//!
//! This module turns them into text and back, and copes with a damaged or older
//! file (ADR-0049). The shell only knows where the file is, and reads and writes
//! it.

use crate::app::State;
use notepad_syntax::ThemeMode;
use serde::{Deserialize, Serialize};

/// The version number written to the file. Raise it only when an existing field
/// changes its meaning and [`Preferences::migrated`] has to convert it. A new field
/// with a `#[serde(default)]` needs no new number (ADR-0050).
pub const CURRENT_VERSION: u32 = 1;

/// The settings as they are saved in a JSON file. Every field needs a `serde`
/// default. Without one, a file that lacks the field cannot be read at all, and all
/// the other settings in it are lost too (ADR-0050).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    /// Version number of the file, always [`CURRENT_VERSION`] after loading. Used
    /// by [`Preferences::migrated`].
    #[serde(default = "default_version")]
    pub version: u32,
    /// Editor font size in points (#35). [`State::apply_preferences`] moves a value
    /// outside the zoom range into it, so a file edited by hand cannot set a size
    /// that is not allowed.
    #[serde(default = "default_font_size")]
    pub font_size: u16,
    /// Whether long lines wrap (#34).
    #[serde(default = "default_word_wrap")]
    pub word_wrap: bool,
    /// Whether the line numbers are shown (#41). On, if an older file does not have
    /// this setting.
    #[serde(default = "default_show_line_numbers")]
    pub show_line_numbers: bool,
    /// The font of the text (#61, ADR-0061): the name of the bundled font or of one
    /// installed on the system. An unknown name is not an error, the text is then
    /// drawn in another font. [`State::apply_preferences`] turns an empty name into
    /// the default.
    #[serde(default = "default_editor_font")]
    pub editor_font: String,
    /// The font of the interface (#61), chosen separately from `editor_font`. The
    /// same rules apply.
    #[serde(default = "default_ui_font")]
    pub ui_font: String,
    /// The light or dark theme (#36), which also sets the colours of the code.
    /// Light, if an older file does not have this setting (ADR-0060). Saved as
    /// `"light"` or `"dark"` (see [`ThemeMode`]).
    #[serde(default = "default_theme")]
    pub theme: ThemeMode,
}

fn default_version() -> u32 {
    CURRENT_VERSION
}

fn default_font_size() -> u16 {
    State::DEFAULT_FONT_SIZE
}

fn default_word_wrap() -> bool {
    false
}

fn default_show_line_numbers() -> bool {
    true
}

fn default_editor_font() -> String {
    State::DEFAULT_EDITOR_FONT.to_string()
}

fn default_ui_font() -> String {
    State::DEFAULT_UI_FONT.to_string()
}

fn default_theme() -> ThemeMode {
    ThemeMode::default()
}

impl Default for Preferences {
    /// The values a new [`State`] starts with, so a missing or unreadable file
    /// gives the same as the first run.
    fn default() -> Self {
        Preferences {
            version: default_version(),
            font_size: default_font_size(),
            word_wrap: default_word_wrap(),
            show_line_numbers: default_show_line_numbers(),
            editor_font: default_editor_font(),
            ui_font: default_ui_font(),
            theme: default_theme(),
        }
    }
}

impl Preferences {
    /// The settings as JSON, laid out so that people can read and edit the file
    /// (ADR-0157).
    ///
    /// This cannot fail, because all fields are simple values.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Read the settings from `text`. A missing field gets its default. A file that
    /// cannot be read as settings gives all defaults. It never panics and never
    /// stops the app from starting (ADR-0050).
    ///
    /// Unknown fields are ignored, so a file from a newer version loads too.
    pub fn from_json(text: &str) -> Preferences {
        serde_json::from_str::<Preferences>(text)
            .unwrap_or_default()
            .migrated()
    }

    /// Bring settings from an older file up to the current version. No field has
    /// changed its meaning so far, so this only sets the number. When one does,
    /// convert it here, before the number is set.
    fn migrated(mut self) -> Preferences {
        self.version = CURRENT_VERSION;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, Message, update};

    #[test]
    fn round_trips_through_json() {
        let prefs = Preferences {
            version: CURRENT_VERSION,
            font_size: 22,
            word_wrap: true,
            show_line_numbers: false,
            editor_font: "JetBrains Mono".to_string(),
            ui_font: "Inter".to_string(),
            theme: ThemeMode::Dark,
        };
        assert_eq!(Preferences::from_json(&prefs.to_json()), prefs);
    }

    #[test]
    fn theme_serialises_to_a_stable_wire_form() {
        // The theme is saved as its name in lower case, which people can read and
        // which stays the same in later releases (#36).
        let dark = Preferences {
            theme: ThemeMode::Dark,
            ..Preferences::default()
        };
        let json = dark.to_json();
        assert!(
            json.contains("\"theme\": \"dark\""),
            "dark theme should persist as \"theme\": \"dark\", got: {json}"
        );
        assert_eq!(Preferences::from_json(&json).theme, ThemeMode::Dark);
    }

    #[test]
    fn default_matches_a_fresh_state() {
        // Without a file, everything has to be as on the first run, so the defaults
        // must equal what a new `State` reports.
        let state = State::default();
        let prefs = Preferences::default();
        assert_eq!(prefs.font_size, state.font_size());
        assert_eq!(prefs.word_wrap, state.word_wrap());
        assert_eq!(prefs.show_line_numbers, state.show_line_numbers());
        assert_eq!(prefs.editor_font, state.editor_font());
        assert_eq!(prefs.ui_font, state.ui_font());
        assert_eq!(prefs.theme, state.theme());
    }

    /// The file of the first start, byte for byte. Files that users already have look
    /// like this, so a change of a name or of the order is a change of the format.
    const FIRST_START: &str = r#"{
  "version": 1,
  "font_size": 14,
  "word_wrap": false,
  "show_line_numbers": true,
  "editor_font": "DejaVu Sans Mono",
  "ui_font": "DejaVu Sans Mono",
  "theme": "light"
}"#;

    /// The file after every setting has been changed.
    const ALL_CHANGED: &str = r#"{
  "version": 1,
  "font_size": 15,
  "word_wrap": true,
  "show_line_numbers": false,
  "editor_font": "Fira Code",
  "ui_font": "Inter",
  "theme": "dark"
}"#;

    #[test]
    fn the_file_of_the_first_start_is_exactly_this() {
        assert_eq!(Preferences::default().to_json(), FIRST_START);
        assert_eq!(State::default().preferences().to_json(), FIRST_START);
    }

    #[test]
    fn every_changed_setting_is_saved_and_loaded() {
        let mut state = State::default();
        let mut saved = String::new();
        for message in [
            Message::ZoomIn,
            Message::ToggleWordWrap,
            Message::ToggleLineNumbers,
            Message::SetEditorFont("Fira Code".into()),
            Message::SetUiFont("Inter".into()),
            Message::ToggleTheme,
        ] {
            match &update(&mut state, message)[..] {
                [Effect::SavePreferences(prefs)] => saved = prefs.to_json(),
                other => panic!("no save: {other:?}"),
            }
        }
        assert_eq!(saved, ALL_CHANGED);

        let mut next_start = State::default();
        next_start.apply_preferences(&Preferences::from_json(&saved));
        assert_eq!(next_start.preferences().to_json(), ALL_CHANGED);
    }

    #[test]
    fn a_setting_is_saved_even_if_it_stays_as_it_is() {
        let mut state = State::default();
        for _ in 0..100 {
            update(&mut state, Message::ZoomIn);
        }
        // The size is at its largest, and the font is the one that is set already.
        for message in [
            Message::ZoomIn,
            Message::SetUiFont(State::DEFAULT_UI_FONT.into()),
        ] {
            let effects = update(&mut state, message);
            assert!(matches!(effects[..], [Effect::SavePreferences(_)]));
        }
    }

    #[test]
    fn each_missing_field_gets_its_first_value() {
        let changed: serde_json::Value = serde_json::from_str(ALL_CHANGED).unwrap();
        let first: serde_json::Value = serde_json::from_str(FIRST_START).unwrap();
        for name in first.as_object().unwrap().keys() {
            let mut file = changed.clone();
            file.as_object_mut().unwrap().remove(name);
            let mut expected = changed.clone();
            expected[name] = first[name].clone();
            let loaded = Preferences::from_json(&file.to_string());
            let loaded: serde_json::Value = serde_json::from_str(&loaded.to_json()).unwrap();
            assert_eq!(loaded, expected, "without {name}");
        }
    }

    #[test]
    fn nothing_gets_into_the_state_as_the_file_has_it() {
        // Values that only a file or a caller can hold.
        let mut state = State::default();
        state.apply_preferences(&Preferences {
            version: 9,
            font_size: 0,
            editor_font: "  ".to_string(),
            ui_font: " Inter ".to_string(),
            ..Preferences::default()
        });
        let prefs = state.preferences();
        assert_eq!(prefs.version, CURRENT_VERSION);
        assert_eq!(prefs.font_size, State::MIN_FONT_SIZE);
        assert_eq!(prefs.editor_font, State::DEFAULT_EDITOR_FONT);
        assert_eq!(prefs.ui_font, "Inter");
    }

    #[test]
    fn corrupt_input_recovers_to_defaults() {
        for junk in [
            "",
            "not json",
            "{",
            "[]",
            "null",
            "\0\0\0",
            "{\"font_size\":",
        ] {
            assert_eq!(
                Preferences::from_json(junk),
                Preferences::default(),
                "corrupt input {junk:?} should recover to defaults"
            );
        }
    }

    #[test]
    fn wrong_typed_field_recovers_to_defaults() {
        // A value of the wrong type makes the whole file unreadable. That gives the
        // defaults, not a panic.
        let json = r#"{"version":1,"font_size":"huge","word_wrap":true}"#;
        assert_eq!(Preferences::from_json(json), Preferences::default());
    }

    #[test]
    fn missing_fields_fall_back_per_field() {
        // Only word_wrap is there. The font size and the version get their
        // defaults, and the rest of the file still loads.
        let prefs = Preferences::from_json(r#"{"word_wrap":true}"#);
        assert!(prefs.word_wrap);
        assert_eq!(prefs.font_size, default_font_size());
        assert_eq!(prefs.version, CURRENT_VERSION);
        // A file from before the line numbers has them on.
        assert!(prefs.show_line_numbers);
        // A file from before the font settings (#61) gets the default fonts, not
        // empty names.
        assert_eq!(prefs.editor_font, default_editor_font());
        assert_eq!(prefs.ui_font, default_ui_font());
        // A file from before the themes (#36) gets the light one, and can still be
        // read.
        assert_eq!(prefs.theme, ThemeMode::Light);
    }

    #[test]
    fn unknown_fields_are_ignored_forward_compat() {
        // A file from a newer version, with a setting this one does not know
        // (`future`), must still load.
        let prefs = Preferences::from_json(
            r#"{"version":9,"font_size":18,"word_wrap":true,"theme":"dark","future":"?"}"#,
        );
        assert_eq!(prefs.font_size, 18);
        assert!(prefs.word_wrap);
        // The theme is read, and `future` is ignored.
        assert_eq!(prefs.theme, ThemeMode::Dark);
        // The version is set to the current one on load, also from a newer file.
        assert_eq!(prefs.version, CURRENT_VERSION);
    }

    use proptest::prelude::*;

    proptest! {
        /// Any settings can be saved and loaded again without a change (#38).
        #[test]
        fn json_round_trips_any_prefs(
            font_size in any::<u16>(),
            word_wrap in any::<bool>(),
            show_line_numbers in any::<bool>(),
            editor_font in any::<String>(),
            ui_font in any::<String>(),
            dark in any::<bool>(),
        ) {
            let prefs = Preferences {
                version: CURRENT_VERSION,
                font_size,
                word_wrap,
                show_line_numbers,
                editor_font,
                ui_font,
                theme: if dark { ThemeMode::Dark } else { ThemeMode::Light },
            };
            prop_assert_eq!(Preferences::from_json(&prefs.to_json()), prefs);
        }

        /// Whatever the text, reading it never panics and always gives usable
        /// settings.
        #[test]
        fn parsing_arbitrary_text_never_panics(text in any::<String>()) {
            let prefs = Preferences::from_json(&text);
            // Whatever came out carries the current version number.
            prop_assert_eq!(prefs.version, CURRENT_VERSION);
        }
    }
}
