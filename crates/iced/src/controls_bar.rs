//! The controls bar (#70): the pickers for the editor font, the font of the interface and
//! the language. The list `Text ops…` and the zoom buttons are not here: they are on the
//! toolbar ([`super::toolbar`]). The encoding pickers are in the status bar.

use super::{Chrome, Message, Shell, core, fonts, theme};
use crate::chrome::{group_header, is_group_header};
use iced::widget::{Row, container, pick_list, row};
use iced::{Element, Fill, Length, Task};
use std::sync::OnceLock;

impl Shell {
    /// The controls bar, which goes on in more rows if the window is too narrow.
    pub(super) fn controls_bar(&self, chrome: Chrome) -> Element<'_, Message> {
        let t = chrome.tokens;
        // The font pickers (#61), one for the editor and one for the interface. Each
        // lists the built-in family and all installed ones. A choice shows at once, and
        // the UI font also changes these pickers.
        let families = fonts::available_families();
        // The language picker (#32) shows the language *in use*, whether it was
        // detected or chosen by the user. So for a `.toml` file it says "TOML".
        // "Auto-detect" is in the list to give up a choice. `language()` only returns
        // languages that are in `language_options()`, so the picker always has
        // something to show.
        let language_selection = self.language_picker_selection();
        // The controls bar (#70) holds the pickers for the editor font, the UI font and
        // the language. It lies *above* the tab strip (ADR-0054). A label and its
        // picker are one unit, so they never end up in different rows. Unlike the
        // toolbar, this bar wraps by the real widths of the units (`Row::wrap`), not by
        // estimates (#169, ADR-0056).
        let editor_font_unit = row![
            chrome.text("Editor font:"),
            chrome.dropdown(
                pick_list(
                    families,
                    Some(self.core.preferences().editor_font.clone()),
                    |family| Message::Core(core::Message::SetEditorFont(family)),
                )
                // A fixed width, so that a font with a long name does not make the
                // picker wider and crowd the bar.
                .width(Length::Fixed(200.0)),
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let ui_font_unit = row![
            chrome.text("UI font:"),
            chrome.dropdown(
                pick_list(
                    families,
                    Some(self.core.preferences().ui_font.clone()),
                    |family| Message::Core(core::Message::SetUiFont(family)),
                )
                .width(Length::Fixed(200.0)),
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let language_unit = row![
            chrome.text("Language:"),
            chrome.dropdown(pick_list(
                language_options(),
                Some(language_selection),
                Message::SetLanguage,
            )),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let controls_units = [editor_font_unit, ui_font_unit, language_unit]
            .into_iter()
            .zip(CONTROLS_UNIT_IDS)
            .map(|(unit, id)| container(unit).id(id).into());
        container(
            container(
                Row::with_children(controls_units)
                    .spacing(6)
                    .align_y(iced::Alignment::Center)
                    .wrap(),
            )
            .padding([4, 8])
            .width(Fill),
        )
        .style(theme::bar(t.toolbar_bg))
        .width(Fill)
        .into()
    }

    /// What the language picker shows as chosen (#32): the language the active tab
    /// uses, whether it was detected or chosen by the user. So for a `.toml` file it
    /// says "TOML". It is always one of the [`language_options`], so the `pick_list`
    /// can show it.
    fn language_picker_selection(&self) -> String {
        self.core.active_doc().language().to_string()
    }

    /// The language picker (#32). "Auto-detect" gives up the user's own choice,
    /// a group heading does nothing, and any other label sets that language. It
    /// applies to this tab only, and the text stays the same.
    pub(super) fn pick_language(&mut self, label: String) -> Task<Message> {
        if is_group_header(&label) {
            Task::none()
        } else {
            let choice = (label != AUTO_DETECT_LABEL).then_some(label);
            self.apply_core(core::Message::SetLanguage(choice))
        }
    }
}

/// The picker entry that gives up the user's own choice, so that the language is
/// detected from the file name again. No syntax has this name.
const AUTO_DETECT_LABEL: &str = "Auto-detect";

/// The entries of the language picker, built once: "Auto-detect", "Plain Text", then
/// each group of the catalogue as a heading with its languages below it.
fn language_options() -> &'static [String] {
    static OPTS: OnceLock<Vec<String>> = OnceLock::new();
    OPTS.get_or_init(|| {
        let mut opts = vec![
            AUTO_DETECT_LABEL.to_string(),
            notepad_syntax::PLAIN_TEXT.to_string(),
        ];
        for group in notepad_syntax::catalog() {
            opts.push(group_header(group.name));
            opts.extend(group.languages.iter().map(|s| (*s).to_string()));
        }
        opts
    })
}

/// The widget ids of the three "label + picker" units on the controls bar, in their
/// order (#169). Tests use them to find where each unit is.
const CONTROLS_UNIT_IDS: [&str; 3] = [
    "controls-editor-font",
    "controls-ui-font",
    "controls-language",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    // ---- Language selection (#32) ----

    #[test]
    fn set_language_message_pins_then_reverts_and_status_follows() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        assert_eq!(shell.status().language, "Rust"); // auto-detected

        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_eq!(shell.core.active_doc().language(), "Python");
        assert_eq!(
            shell.status().language,
            "Python",
            "status follows the override"
        );
        let _ = shell.view(); // the view with highlighting can still be built

        // "Auto-detect" gives up the user's own choice, and the detected language is
        // back.
        let _ = shell.update(Message::SetLanguage(AUTO_DETECT_LABEL.to_string()));
        assert_eq!(shell.core.active_doc().language(), "Rust");
        assert_eq!(shell.core.active_doc().manual_lang, None);
    }

    #[test]
    fn picker_shows_the_auto_detected_language() {
        let (mut shell, _) = Shell::new();
        // A new Untitled tab has no known language, so the picker says "Plain Text".
        assert_eq!(shell.language_picker_selection(), "Plain Text");

        // For a file that is opened, the picker shows the detected language without any
        // choice by the user.
        let _ = shell.update(file_read(
            "/tmp/Cargo.toml",
            read_as("[package]\nname = \"x\"\n"),
        ));
        assert_eq!(shell.core.active_doc().manual_lang, None, "still on auto");
        assert_eq!(
            shell.language_picker_selection(),
            "TOML",
            "the picker reflects the auto-detected language"
        );
        // A language that the user chose is shown too. It is always one of the picker's
        // options.
        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_eq!(shell.language_picker_selection(), "Python");
        assert!(
            language_options()
                .iter()
                .any(|o| *o == shell.language_picker_selection()),
            "the selection must be one of the picker's options"
        );
    }

    #[test]
    fn plain_text_selection_disables_highlighting_label() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        let _ = shell.update(Message::SetLanguage(notepad_syntax::PLAIN_TEXT.to_string()));
        assert_eq!(shell.core.active_doc().language(), "Plain Text");
    }

    #[test]
    fn selecting_a_group_header_does_nothing() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("code")));
        let _ = shell.update(Message::SetLanguage("Python".into()));
        let _ = shell.update(Message::SetLanguage(group_header("Popular")));
        assert_eq!(
            shell.core.active_doc().manual_lang,
            Some("Python"),
            "a group header must not change the language"
        );
    }

    #[test]
    fn language_options_lead_with_auto_and_plain_text_and_include_headers() {
        let opts = language_options();
        assert_eq!(opts[0], AUTO_DETECT_LABEL);
        assert_eq!(opts[1], notepad_syntax::PLAIN_TEXT);
        assert!(opts.iter().any(|o| is_group_header(o)), "has group headers");
        assert!(opts.iter().any(|o| o == "Rust"), "lists real languages");
        assert!(!is_group_header("Rust"), "a language is not a header");
    }

    // ---- The font pickers (#61) ----

    #[test]
    fn font_pickers_change_the_core_fonts_independently() {
        // Each picker changes its own setting and leaves the other alone. Both start
        // with the built-in font.
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.preferences().editor_font, fonts::BUNDLED_FAMILY);
        assert_eq!(shell.core.preferences().ui_font, fonts::BUNDLED_FAMILY);

        let _ = shell.update(Message::Core(core::Message::SetEditorFont(
            "Iosevka".into(),
        )));
        assert_eq!(shell.core.preferences().editor_font, "Iosevka");
        assert_eq!(
            shell.core.preferences().ui_font,
            fonts::BUNDLED_FAMILY,
            "UI font untouched by the editor picker"
        );

        let _ = shell.update(Message::Core(core::Message::SetUiFont("Noto Sans".into())));
        assert_eq!(shell.core.preferences().ui_font, "Noto Sans");
        assert_eq!(
            shell.core.preferences().editor_font,
            "Iosevka",
            "editor font untouched"
        );
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use iced_test::Simulator;

    #[test]
    fn the_controls_bar_wraps_a_picker_instead_of_squeezing_it_off_the_edge() {
        // The controls bar used to wrap by estimated widths, which were too small
        // (ADR-0056). In windows 542 to 626 px and 858 to 1038 px wide, its last unit
        // was squeezed: at the default 1024 px, the Language unit got 391 of its 406 px
        // (#169). In every window that has room for the widest unit, each unit has to
        // be as wide as in a wide window, and must not reach into the padding of the
        // bar.
        use iced::{Rectangle, Size};
        use iced_test::selector;

        const BAR_PADDING_X: f32 = 8.0;
        let units_at = |shell: &mut Shell, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                Size::new(width, 768.0),
                shell.view(),
            );
            CONTROLS_UNIT_IDS
                .iter()
                .map(|id| {
                    ui.find(selector::id(*id))
                        .unwrap_or_else(|e| panic!("{id}: {e:?}"))
                        .bounds()
                })
                .collect::<Vec<Rectangle>>()
        };

        let (mut shell, _) = Shell::new();
        let natural = units_at(&mut shell, 4000.0);
        assert!(
            natural.windows(2).all(|pair| pair[0].y == pair[1].y),
            "a wide window holds the whole bar on one row: {natural:?}"
        );
        let widest = natural.iter().map(|unit| unit.width).fold(0.0, f32::max);
        let narrowest_fit = (widest + 2.0 * BAR_PADDING_X).ceil() as u32;
        // In steps of 4 px. The narrowest range of widths in which a unit was squeezed,
        // 612 to 626 px (the UI font unit), is 15 px wide.
        for width in (narrowest_fit..=1400).step_by(4) {
            let width = width as f32;
            let units = units_at(&mut shell, width);
            for ((id, unit), wide) in CONTROLS_UNIT_IDS.iter().zip(&units).zip(&natural) {
                assert!(
                    (unit.width - wide.width).abs() < 0.5,
                    "{id} on a {width} px window: squeezed to {} px of its {} px",
                    unit.width,
                    wide.width
                );
                assert!(
                    unit.x + unit.width <= width - BAR_PADDING_X + 0.5,
                    "{id} on a {width} px window: ends at {} px, past the bar's edge",
                    unit.x + unit.width
                );
            }
        }
    }
}
