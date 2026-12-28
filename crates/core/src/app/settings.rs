//! The settings in the core (#38): zoom, word wrap, line numbers, theme and fonts. They are
//! the same for all tabs. Each message only changes one, which the shell reads when it
//! draws, and asks the shell to save them all. The text and the title stay. What is saved,
//! and which values are valid, is in [`crate::prefs`].

#[cfg(doc)]
use super::Message;
use super::{Effect, State};
use crate::prefs::Preferences;
use notepad_syntax::ThemeMode;

impl State {
    /// The smallest font size that zooming allows. It is not zero, so that text can
    /// still be selected and the layout does not collapse (#35).
    pub const MIN_FONT_SIZE: u16 = 6;
    /// The largest font size that zooming allows. It keeps the layout usable,
    /// however often the user zooms in (#35).
    pub const MAX_FONT_SIZE: u16 = 96;
    /// The font size at the first start, and the one "reset zoom" goes back to.
    pub const DEFAULT_FONT_SIZE: u16 = 14;
    /// How much one zoom step moves the font size, in points.
    const FONT_SIZE_STEP: u16 = 1;

    /// The font of the text at the first start (#61). It must be the one that is
    /// **built into** the shell: any other may be missing on a new system
    /// (ADR-0061).
    pub const DEFAULT_EDITOR_FONT: &'static str = "DejaVu Sans Mono";
    /// The font of the interface at the first start (#61): the built-in one too,
    /// like [`State::DEFAULT_EDITOR_FONT`]. It has its own picker.
    pub const DEFAULT_UI_FONT: &'static str = "DejaVu Sans Mono";

    /// The settings as they are now (#38). The shell draws by them.
    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// Apply the settings that were loaded at the start (#38). The file may have
    /// been edited by hand, so a font size outside the zoom range is moved into it, and
    /// an empty font name becomes the default. This does not ask for a save, because
    /// nothing has changed.
    pub fn apply_preferences(&mut self, prefs: &Preferences) {
        self.preferences = prefs.clone();
        self.preferences.make_valid();
    }

    /// Change a setting and ask the shell to save them all (#38), also if the value
    /// stays as it was.
    fn change_preference(&mut self, change: impl FnOnce(&mut Preferences)) -> Vec<Effect> {
        change(&mut self.preferences);
        self.preferences.make_valid();
        vec![Effect::SavePreferences(self.preferences.clone())]
    }
}

/// The font sizes (#35) must form a range with the default inside it. This is
/// checked while compiling, so constants that do not fit together do not build.
///
/// The limits themselves, 6 and 96 pt, are checked too (ADR-0058): with 40 pt as
/// the largest size, the other checks would still pass.
const _: () = {
    assert!(State::MIN_FONT_SIZE > 0);
    assert!(State::MIN_FONT_SIZE < State::MAX_FONT_SIZE);
    assert!(State::DEFAULT_FONT_SIZE >= State::MIN_FONT_SIZE);
    assert!(State::DEFAULT_FONT_SIZE <= State::MAX_FONT_SIZE);
    // The decided values. They must not change by accident.
    assert!(State::MIN_FONT_SIZE == 6);
    assert!(State::MAX_FONT_SIZE == 96);
};

/// [`Message::ZoomIn`].
pub(super) fn zoom_in(state: &mut State) -> Vec<Effect> {
    state.change_preference(|p| {
        p.font_size = p.font_size.saturating_add(State::FONT_SIZE_STEP);
    })
}

/// [`Message::ZoomOut`].
pub(super) fn zoom_out(state: &mut State) -> Vec<Effect> {
    state.change_preference(|p| {
        p.font_size = p.font_size.saturating_sub(State::FONT_SIZE_STEP);
    })
}

/// [`Message::ZoomReset`].
pub(super) fn zoom_reset(state: &mut State) -> Vec<Effect> {
    state.change_preference(|p| p.font_size = State::DEFAULT_FONT_SIZE)
}

/// [`Message::ToggleWordWrap`].
pub(super) fn toggle_word_wrap(state: &mut State) -> Vec<Effect> {
    state.change_preference(|p| p.word_wrap = !p.word_wrap)
}

/// [`Message::ToggleLineNumbers`].
pub(super) fn toggle_line_numbers(state: &mut State) -> Vec<Effect> {
    state.change_preference(|p| p.show_line_numbers = !p.show_line_numbers)
}

/// [`Message::ToggleTheme`].
pub(super) fn toggle_theme(state: &mut State) -> Vec<Effect> {
    state.change_preference(|p| {
        p.theme = match p.theme {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        };
    })
}

/// [`Message::SetEditorFont`].
pub(super) fn set_editor_font(state: &mut State, name: String) -> Vec<Effect> {
    state.change_preference(|p| p.editor_font = name)
}

/// [`Message::SetUiFont`].
pub(super) fn set_ui_font(state: &mut State, name: String) -> Vec<Effect> {
    state.change_preference(|p| p.ui_font = name)
}

#[cfg(test)]
mod tests {
    use super::super::{Message, update};
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_setting_changes_only_itself() {
        // None of them has its first value, so going back to one is noticed too.
        let before = Preferences {
            version: Preferences::default().version,
            font_size: 20,
            word_wrap: true,
            show_line_numbers: false,
            editor_font: "Font A".into(),
            ui_font: "Font B".into(),
            theme: ThemeMode::Dark,
        };
        type Change = fn(&mut Preferences);
        let all: [(Message, Change); 8] = [
            (Message::ZoomIn, |p| p.font_size = 21),
            (Message::ZoomOut, |p| p.font_size = 19),
            (Message::ZoomReset, |p| p.font_size = 14),
            (Message::ToggleWordWrap, |p| p.word_wrap = false),
            (Message::ToggleLineNumbers, |p| p.show_line_numbers = true),
            (Message::ToggleTheme, |p| p.theme = ThemeMode::Light),
            (Message::SetEditorFont("Font C".into()), |p| {
                p.editor_font = "Font C".into()
            }),
            (Message::SetUiFont("Font C".into()), |p| {
                p.ui_font = "Font C".into()
            }),
        ];
        for (message, change) in all {
            let mut s = State::default();
            s.apply_preferences(&before);
            update(&mut s, message.clone());
            let mut after = before.clone();
            change(&mut after);
            assert_eq!(*s.preferences(), after, "{message:?}");
        }
    }

    // ---- Light / Dark theme (#36) -----------------------------------------

    #[test]
    fn theme_defaults_to_light() {
        assert_eq!(State::default().preferences().theme, ThemeMode::Light);
    }

    #[test]
    fn toggle_theme_flips_and_persists() {
        let mut s = State::default();
        // Each toggle switches the theme and asks the shell to save the new
        // settings.
        let fx = update(&mut s, Message::ToggleTheme);
        assert_eq!(s.preferences().theme, ThemeMode::Dark);
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);

        let fx = update(&mut s, Message::ToggleTheme);
        assert_eq!(
            s.preferences().theme,
            ThemeMode::Light,
            "a second toggle returns to light"
        );
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
    }

    #[test]
    fn apply_preferences_restores_theme() {
        let mut s = State::default();
        let prefs = Preferences {
            theme: ThemeMode::Dark,
            ..Preferences::default()
        };
        s.apply_preferences(&prefs);
        assert_eq!(s.preferences().theme, ThemeMode::Dark);
    }

    #[test]
    fn toggling_theme_leaves_documents_untouched() {
        // The theme is only about how the app looks. Switching it must not open or
        // close a tab, change the text or make a tab unsaved.
        let mut s = State::default();
        update(&mut s, Message::Edited("keep".into()));
        let content = s.active_doc().content().to_string();
        let dirty = s.active_doc().dirty();
        update(&mut s, Message::ToggleTheme);
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().content(), content);
        assert_eq!(s.active_doc().dirty(), dirty);
    }

    // ---- Editor zoom / font size (#35) ----

    #[test]
    fn fresh_state_opens_at_the_default_font_size() {
        let s = State::default();
        assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
    }

    #[test]
    fn zoom_in_and_out_step_by_a_point_and_persist() {
        let mut s = State::default();
        let base = s.preferences().font_size;
        let fx = update(&mut s, Message::ZoomIn);
        assert_eq!(s.preferences().font_size, base + 1);
        // The font size is a saved setting (#38). Each change asks the shell to
        // save the settings as they are now.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
        update(&mut s, Message::ZoomOut);
        let fx = update(&mut s, Message::ZoomOut);
        assert_eq!(s.preferences().font_size, base - 1);
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
    }

    #[test]
    fn zoom_reset_returns_to_the_default_from_either_side() {
        let mut s = State::default();
        for _ in 0..10 {
            update(&mut s, Message::ZoomIn);
        }
        assert!(s.preferences().font_size > State::DEFAULT_FONT_SIZE);
        update(&mut s, Message::ZoomReset);
        assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
        for _ in 0..10 {
            update(&mut s, Message::ZoomOut);
        }
        assert!(s.preferences().font_size < State::DEFAULT_FONT_SIZE);
        let fx = update(&mut s, Message::ZoomReset);
        assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
        // The shell is asked to save this too.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
    }

    #[test]
    fn zoom_out_clamps_at_the_minimum_never_zero_or_negative() {
        let mut s = State::default();
        // Far more steps than the range has: the size must stop at MIN.
        for _ in 0..1000 {
            update(&mut s, Message::ZoomOut);
        }
        assert_eq!(s.preferences().font_size, State::MIN_FONT_SIZE);
        assert!(s.preferences().font_size > 0);
    }

    #[test]
    fn zoom_in_clamps_at_the_maximum_and_cannot_overflow() {
        let mut s = State::default();
        // More steps than a u16 can count: the size must stop at MAX and never
        // overflow.
        for _ in 0..100_000 {
            update(&mut s, Message::ZoomIn);
        }
        assert_eq!(s.preferences().font_size, State::MAX_FONT_SIZE);
    }

    proptest! {
        /// However zooming in, out and reset are mixed, the font size stays in its
        /// range, and a reset always gives the default. The saved settings (#38)
        /// rely on both.
        #[test]
        fn zoom_stays_in_range_and_reset_is_exact(ops in prop::collection::vec(0u8..3, 0..300)) {
            let mut s = State::default();
            for op in ops {
                let msg = match op {
                    0 => Message::ZoomIn,
                    1 => Message::ZoomOut,
                    _ => Message::ZoomReset,
                };
                let is_reset = matches!(msg, Message::ZoomReset);
                update(&mut s, msg);
                prop_assert!(s.preferences().font_size >= State::MIN_FONT_SIZE);
                prop_assert!(s.preferences().font_size <= State::MAX_FONT_SIZE);
                if is_reset {
                    prop_assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
                }
            }
        }
    }

    // ---- Word wrap (#34) ----

    #[test]
    fn word_wrap_is_off_by_default() {
        let s = State::default();
        assert!(!s.preferences().word_wrap, "wrap starts off by default");
    }

    #[test]
    fn toggle_word_wrap_flips_and_persists() {
        let mut s = State::default();
        let fx = update(&mut s, Message::ToggleWordWrap);
        assert!(s.preferences().word_wrap);
        // Word wrap is a saved setting (#38), so the toggle asks the shell to save
        // it.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
        update(&mut s, Message::ToggleWordWrap);
        assert!(!s.preferences().word_wrap, "a second toggle returns to off");
    }

    #[test]
    fn word_wrap_survives_edits_and_tab_changes() {
        // There is one word wrap setting for the whole app. Only the toggle changes
        // it, not editing and not switching tabs.
        let mut s = State::default();
        update(&mut s, Message::ToggleWordWrap);
        assert!(s.preferences().word_wrap);
        update(&mut s, Message::Edited("hello\nworld".into()));
        update(&mut s, Message::NewTab);
        update(&mut s, Message::TabSelected(0));
        assert!(
            s.preferences().word_wrap,
            "editing and switching tabs leave wrap untouched"
        );
    }

    // ---- Line numbers (#41) ----

    #[test]
    fn line_numbers_are_on_by_default() {
        let s = State::default();
        assert!(
            s.preferences().show_line_numbers,
            "line numbers start on by default"
        );
    }

    #[test]
    fn toggle_line_numbers_flips_and_persists() {
        let mut s = State::default();
        let fx = update(&mut s, Message::ToggleLineNumbers);
        assert!(!s.preferences().show_line_numbers);
        // Whether line numbers are shown is a saved setting (#38), so the toggle
        // asks the shell to save it.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
        update(&mut s, Message::ToggleLineNumbers);
        assert!(
            s.preferences().show_line_numbers,
            "a second toggle returns to on"
        );
    }

    #[test]
    fn odd_number_of_toggles_lands_on() {
        let mut s = State::default();
        for _ in 0..1001 {
            update(&mut s, Message::ToggleWordWrap);
        }
        assert!(s.preferences().word_wrap, "an odd toggle count ends on");
    }

    // ---- Font family selection (#61) ----

    #[test]
    fn default_fonts_are_the_bundled_defaults() {
        let s = State::default();
        assert_eq!(s.preferences().editor_font, State::DEFAULT_EDITOR_FONT);
        assert_eq!(s.preferences().ui_font, State::DEFAULT_UI_FONT);
    }

    #[test]
    fn set_editor_and_ui_fonts_change_independently_and_persist() {
        let mut s = State::default();
        let fx = update(&mut s, Message::SetEditorFont("Iosevka".into()));
        assert_eq!(s.preferences().editor_font, "Iosevka");
        // Unchanged: the two pickers are independent.
        assert_eq!(s.preferences().ui_font, State::DEFAULT_UI_FONT);
        // The font is a saved setting (#38).
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);

        let fx = update(&mut s, Message::SetUiFont("Inter".into()));
        assert_eq!(s.preferences().ui_font, "Inter");
        assert_eq!(
            s.preferences().editor_font,
            "Iosevka",
            "editor font untouched"
        );
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
    }

    #[test]
    fn empty_or_whitespace_font_name_falls_back_to_default() {
        // A name that is empty or only spaces, for example from a settings file
        // edited by hand, becomes the default font.
        let mut s = State::default();
        update(&mut s, Message::SetEditorFont("Hack".into()));
        update(&mut s, Message::SetEditorFont(String::new()));
        assert_eq!(s.preferences().editor_font, State::DEFAULT_EDITOR_FONT);

        update(&mut s, Message::SetUiFont("   ".into()));
        assert_eq!(s.preferences().ui_font, State::DEFAULT_UI_FONT);
    }

    #[test]
    fn font_name_is_trimmed() {
        // One space at one end, and white space that is not a space.
        for name in ["  JetBrains Mono  ", "JetBrains Mono ", "\tJetBrains Mono"] {
            let mut s = State::default();
            update(&mut s, Message::SetEditorFont(name.into()));
            assert_eq!(s.preferences().editor_font, "JetBrains Mono", "{name:?}");
        }
    }

    #[test]
    fn unknown_font_name_is_kept_verbatim_for_the_shell_to_resolve() {
        // The core does not know which fonts are installed.
        let mut s = State::default();
        update(&mut s, Message::SetEditorFont("Nonexistent Face".into()));
        assert_eq!(s.preferences().editor_font, "Nonexistent Face");
    }

    // ---- Saved settings (#38) ----

    #[test]
    fn apply_preferences_restores_zoom_and_wrap() {
        // As at the start of the app: applying the saved settings to a new state
        // must give the same font size, word wrap, line numbers, fonts and theme.
        let prefs = Preferences {
            version: crate::prefs::CURRENT_VERSION,
            font_size: 25,
            word_wrap: true,
            show_line_numbers: false,
            editor_font: "Fira Code".to_string(),
            ui_font: "Noto Sans".to_string(),
            theme: ThemeMode::Dark,
        };
        let mut s = State::default();
        s.apply_preferences(&prefs);
        assert_eq!(s.preferences().font_size, 25);
        assert!(s.preferences().word_wrap);
        assert!(
            !s.preferences().show_line_numbers,
            "the off gutter must be restored too"
        );
        assert_eq!(
            s.preferences().editor_font,
            "Fira Code",
            "editor font restored"
        );
        assert_eq!(s.preferences().ui_font, "Noto Sans", "UI font restored");
        assert_eq!(s.preferences().theme, ThemeMode::Dark, "theme restored");
        assert_eq!(*s.preferences(), prefs);
    }

    #[test]
    fn apply_preferences_clamps_out_of_range_font_size() {
        // A settings file edited by hand can hold any size. It must end up in the
        // range that zooming keeps to.
        let mut s = State::default();
        s.apply_preferences(&Preferences {
            version: 1,
            font_size: u16::MAX,
            ..Preferences::default()
        });
        assert_eq!(s.preferences().font_size, State::MAX_FONT_SIZE);

        s.apply_preferences(&Preferences {
            version: 1,
            font_size: 0,
            ..Preferences::default()
        });
        assert_eq!(s.preferences().font_size, State::MIN_FONT_SIZE);
    }
}
