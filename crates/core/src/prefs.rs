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

/// The version number written to the file.
// Raise it only when an existing field changes its meaning and
// `Preferences::migrated` has to convert it. A new field needs no new number, because
// an older file gets its first value (ADR-0050).
pub const CURRENT_VERSION: u32 = 1;

/// The theme that the user has chosen (#87). Saved as `"light"`, `"system"` or `"dark"`.
/// A name that is not one of these reads as `System`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", from = "String")]
pub enum ThemeChoice {
    Light,
    /// Light or dark, as the computer says. The first choice (ADR-0349).
    #[default]
    System,
    Dark,
}

impl ThemeChoice {
    /// The theme to draw, with `system` for what the computer says.
    pub fn mode(self, system: ThemeMode) -> ThemeMode {
        match self {
            ThemeChoice::Light => ThemeMode::Light,
            ThemeChoice::System => system,
            ThemeChoice::Dark => ThemeMode::Dark,
        }
    }
}

impl From<String> for ThemeChoice {
    fn from(name: String) -> Self {
        match name.as_str() {
            "light" => ThemeChoice::Light,
            "dark" => ThemeChoice::Dark,
            _ => ThemeChoice::System,
        }
    }
}

/// The settings, as [`State`] holds them and as they are saved in a JSON file. A field
/// that the file lacks gets its first value, and all the others are kept (ADR-0050).
// A new setting is a field here and its first value in `Preferences::default`. If not
// every value makes sense, `make_valid` corrects it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// The version of the file's format, [`CURRENT_VERSION`] in a [`State`] and so
    /// in every file that is saved, whatever the loaded file said.
    pub version: u32,
    /// Editor font size in points (#35), within the zoom range in a [`State`].
    pub font_size: u16,
    /// Whether long lines wrap (#34).
    pub word_wrap: bool,
    /// Whether the line numbers are shown (#41).
    pub show_line_numbers: bool,
    /// The font of the text (#61, ADR-0061): the name of the bundled font or of one
    /// installed on the system. Never empty in a [`State`]. An unknown name is not
    /// an error, the text is then drawn in another font.
    pub editor_font: String,
    /// The font of the interface (#61), chosen separately from `editor_font`. The
    /// same rules apply.
    pub ui_font: String,
    /// The light or dark theme (#36), or the system's (#87). It also sets the colours
    /// of the code.
    pub theme: ThemeChoice,
}

impl Default for Preferences {
    /// The settings of the first start: what a new [`State`] has, and what stands in
    /// for whatever a file does not give.
    fn default() -> Self {
        Preferences {
            version: CURRENT_VERSION,
            font_size: State::DEFAULT_FONT_SIZE,
            word_wrap: false,
            show_line_numbers: true,
            editor_font: State::DEFAULT_EDITOR_FONT.to_string(),
            ui_font: State::DEFAULT_UI_FONT.to_string(),
            theme: ThemeChoice::default(), // ADR-0349
        }
    }
}

impl Preferences {
    /// The settings as JSON, laid out so that people can read and edit the file
    /// (ADR-0157).
    ///
    /// It cannot fail.
    pub fn to_json(&self) -> String {
        // All fields are simple values, so there is nothing that can fail.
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

    /// Correct values that make no sense, from a file edited by hand or from a
    /// change. A [`State`] does this to all settings it takes (ADR-0050). The font
    /// size moves into the zoom range. Spaces around a font name are cut off, and an
    /// empty name becomes the default font.
    pub(crate) fn make_valid(&mut self) {
        self.version = CURRENT_VERSION;
        self.font_size = self
            .font_size
            .clamp(State::MIN_FONT_SIZE, State::MAX_FONT_SIZE);
        for (name, default) in [
            (&mut self.editor_font, State::DEFAULT_EDITOR_FONT),
            (&mut self.ui_font, State::DEFAULT_UI_FONT),
        ] {
            match name.trim() {
                "" => *name = default.to_string(),
                trimmed if trimmed.len() < name.len() => *name = trimmed.to_string(),
                _ => {}
            }
        }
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
            theme: ThemeChoice::Dark,
        };
        assert_eq!(Preferences::from_json(&prefs.to_json()), prefs);
    }

    #[test]
    fn theme_serialises_to_a_stable_wire_form() {
        // The theme is saved as its name in lower case, which people can read and
        // which stays the same in later releases (#36, #87).
        for (theme, name) in [
            (ThemeChoice::Light, "light"),
            (ThemeChoice::System, "system"),
            (ThemeChoice::Dark, "dark"),
        ] {
            let json = Preferences {
                theme,
                ..Preferences::default()
            }
            .to_json();
            assert!(json.contains(&format!("\"theme\": \"{name}\"")), "{json}");
            assert_eq!(Preferences::from_json(&json).theme, theme);
        }
    }

    #[test]
    fn a_file_without_a_known_theme_follows_the_system() {
        // An older version wrote "light" or "dark", and both stay. Without a theme, or
        // with a name this version does not know, the system decides (#87). The other
        // settings are kept.
        for (file, theme) in [
            (r#"{"version":1,"theme":"light"}"#, ThemeChoice::Light),
            (r#"{"version":1,"theme":"dark"}"#, ThemeChoice::Dark),
            (r#"{"version":1}"#, ThemeChoice::System),
            (r#"{"theme":"sepia","font_size":18}"#, ThemeChoice::System),
        ] {
            assert_eq!(Preferences::from_json(file).theme, theme, "{file}");
        }
        let kept = Preferences::from_json(r#"{"theme":"sepia","font_size":18}"#);
        assert_eq!(kept.font_size, 18);
    }

    #[test]
    fn only_a_system_theme_follows_the_system() {
        for system in [ThemeMode::Light, ThemeMode::Dark] {
            assert_eq!(ThemeChoice::System.mode(system), system);
            assert_eq!(ThemeChoice::Light.mode(system), ThemeMode::Light);
            assert_eq!(ThemeChoice::Dark.mode(system), ThemeMode::Dark);
        }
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
  "theme": "system"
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
            Message::SetTheme(ThemeChoice::Dark),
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
            assert_eq!(
                effects,
                [Effect::SavePreferences(state.preferences().clone())]
            );
        }
    }

    #[test]
    fn each_missing_field_gets_its_first_value() {
        let changed: serde_json::Value = serde_json::from_str(ALL_CHANGED).unwrap();
        let first: serde_json::Value = serde_json::from_str(FIRST_START).unwrap();
        for name in first.as_object().unwrap().keys() {
            assert!(
                name == "version" || changed[name] != first[name],
                "{name} is not changed"
            );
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
            // Every value of these makes sense.
            word_wrap: false,
            show_line_numbers: true,
            theme: ThemeChoice::Light,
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
        assert_eq!(prefs.font_size, State::DEFAULT_FONT_SIZE);
        assert_eq!(prefs.version, CURRENT_VERSION);
        // A file from before the line numbers has them on.
        assert!(prefs.show_line_numbers);
        // A file from before the font settings (#61) gets the default fonts, not
        // empty names.
        assert_eq!(prefs.editor_font, State::DEFAULT_EDITOR_FONT);
        assert_eq!(prefs.ui_font, State::DEFAULT_UI_FONT);
        // A file from before the themes (#36) follows the system, and can still be
        // read.
        assert_eq!(prefs.theme, ThemeChoice::System);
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
        assert_eq!(prefs.theme, ThemeChoice::Dark);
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
            theme in prop::sample::select(vec![
                ThemeChoice::Light,
                ThemeChoice::System,
                ThemeChoice::Dark,
            ]),
        ) {
            let prefs = Preferences {
                version: CURRENT_VERSION,
                font_size,
                word_wrap,
                show_line_numbers,
                editor_font,
                ui_font,
                theme,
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
