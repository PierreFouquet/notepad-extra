#![no_main]
//! Fuzz reading the preferences file (#38, ADR-0103). `Preferences::from_json` runs
//! at startup on whatever the file holds. It may be cut off, damaged or edited by
//! hand. Whatever the input, it must:
//!
//! * never panic, but use the defaults;
//! * return the current version number, and a font size that stays within the zoom
//!   range once it is applied, so a bad file cannot break the next start.

use libfuzzer_sys::fuzz_target;
use notepad_core::{Preferences, State};

fuzz_target!(|text: String| {
    let prefs = Preferences::from_json(&text);

    // Loading always sets the current version number.
    assert_eq!(prefs.version, notepad_core::prefs::CURRENT_VERSION);

    // `apply_preferences` moves a font size outside the range into it, whatever
    // value was in the file.
    let mut state = State::default();
    state.apply_preferences(&prefs);
    assert!(state.preferences().font_size >= State::MIN_FONT_SIZE);
    assert!(state.preferences().font_size <= State::MAX_FONT_SIZE);

    // Writing the applied preferences and reading them again changes nothing.
    let reparsed = Preferences::from_json(&state.preferences().to_json());
    assert_eq!(&reparsed, state.preferences());
});
