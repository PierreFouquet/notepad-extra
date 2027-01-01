//! The row at the bottom of the window (#37): where the caret is, how large the document
//! is, its language, line ending and encoding with the two lists that change it (#50), or
//! a read or save error in its place (#97).
//!
//! Not here: the values are worked out once per update by `Shell::refresh_readouts` in
//! `main.rs`, because the bracket highlight needs them too. The language is picked on the
//! controls bar.

use super::{Chrome, Message, Shell, core, theme};
#[cfg(doc)]
use crate::buffers::Buffers;
use crate::ends::ends;
use crate::pause::pause;
use iced::widget::{container, pick_list, row};
use iced::{Element, Fill};
use std::sync::OnceLock;

impl Shell {
    /// What the status bar shows for the active document (#37, #55). [`Shell::update`]
    /// has worked it out after the last message ([`Buffers::readouts`]). This only reads it,
    /// so `view` may call it on every frame (#126).
    pub(super) fn status(&self) -> &core::StatusBar {
        &self.readouts.status
    }

    /// The row at the bottom of the window: where the caret is, how large the document is,
    /// its language, line ending and encoding, or in their place a read or save error.
    pub(super) fn status_bar(&self, chrome: Chrome) -> Element<'_, Message> {
        let t = chrome.tokens;
        let status: Element<'_, Message> = match &self.error {
            // A read or save error takes the place of the status bar, with a `×` to
            // close it (#97 item 7, ADR-0166). An edit closes it too (see
            // `Message::Edit` in `dispatch`).
            Some(e) => {
                let bar = row![
                    chrome.text(format!("Error: {e}")).width(Fill),
                    chrome
                        .button("\u{00d7}", theme::ghost(t))
                        .on_press(Message::DismissError),
                ];
                pause(e, bar.spacing(16).align_y(iced::Alignment::Center))
            }
            None => {
                let s = self.status();
                // On the left: where the caret is, how much is selected, and how large
                // the document is.
                //
                // "Sel n" is only shown when something is selected (#97 item 8,
                // ADR-0059). For an empty selection `core::status` gives 0, and the
                // check below relies on that.
                let mut cells: Vec<String> = vec![format!("Ln {}, Col {}", s.line, s.column)];
                if s.selection > 0 {
                    cells.push(format!("Sel {}", s.selection));
                }
                cells.push(format!("{} chars", s.chars));
                cells.push(format!("{} words", s.words));
                cells.push(format!("{} lines", s.lines));
                let mut left = row![].spacing(16);
                for c in cells {
                    left = left.push(chrome.text(c));
                }
                // On the right: the language, the line endings, and two dropdowns for
                // the encoding (#50, ADR-0038). The first one shows the document's
                // encoding. Choosing another *converts*: the next save writes that one,
                // unless characters would be lost. The detected encoding may be a rare
                // one that is not in the list, but it is shown all the same, so this is
                // never empty. The second one, "Reopen as…", reads the file again in
                // the chosen encoding, if its bytes are valid in it. It never shows a
                // choice.
                let mode = container(chrome.text(s.language).size(11))
                    .padding([1, 9])
                    .style(theme::pill(t));
                let right = row![
                    mode,
                    chrome.text(s.eol),
                    chrome.dropdown(pick_list(encoding_options(), Some(&s.encoding), |label| {
                        Message::Core(core::Message::SetEncoding(label))
                    })),
                    chrome.dropdown(
                        pick_list(encoding_options(), None::<String>, |label| Message::Core(
                            core::Message::ReopenAs(label)
                        ))
                        .placeholder("Reopen as…"),
                    ),
                ]
                .spacing(16)
                .align_y(iced::Alignment::Center);
                // If the window is too narrow for both groups, the right one with its
                // dropdowns gets its own row (ADR-0324).
                ends(left, right, 16.0, 4.0)
            }
        };
        container(status)
            .width(Fill)
            .padding([4, 12])
            .style(theme::status_bar(t))
            .into()
    }
}

/// The entries of the two encoding pickers (#50), built once from the core's list, so
/// that the two lists cannot differ. `pick_list` wants its own `String`s.
fn encoding_options() -> &'static [String] {
    static OPTS: OnceLock<Vec<String>> = OnceLock::new();
    OPTS.get_or_init(|| {
        core::encoding::options()
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::text_editor::{self, Cursor, Position};

    // ---- Status bar (#37) ----

    #[test]
    fn status_reports_the_caret_line_and_column() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        // Paste leaves the caret at the end of "three" on line 3.
        let s = shell.status();
        assert_eq!(s.line, 3);
        assert_eq!(s.column, 6); // after the 5 chars of "three"
        assert_eq!(s.selection, 0);
    }

    #[test]
    fn status_follows_go_to_line() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let _ = shell.update(Message::GoToInputChanged("2".into()));
        let _ = shell.update(Message::GoToSubmit);
        let s = shell.status();
        assert_eq!((s.line, s.column), (2, 1));
    }

    #[test]
    fn status_reports_the_selection_length() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("hello")));
        // Nothing is selected, so the number is 0, and `status_bar` leaves out "Sel" (its
        // `if s.selection > 0`, #97 item 8, ADR-0059).
        assert_eq!(shell.status().selection, 0);
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let s = shell.status();
        assert_eq!(s.selection, 5);
        // The widget's own selected text has to agree.
        assert_eq!(
            shell
                .active_editor()
                .selection()
                .as_deref()
                .map(|t| t.chars().count()),
            Some(5)
        );
    }

    #[test]
    fn a_double_clicked_word_and_a_triple_clicked_line_count_in_the_status_bar() {
        // The caret goes to the end of the word (#307), or stays where it is in the line.
        for (select, (length, column)) in CLICK_SELECTIONS.into_iter().zip([(5, 6), (12, 2)]) {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste("one\nzwölf wörter")));
            shell.active_editor_mut().move_to(Cursor {
                position: Position { line: 1, column: 1 },
                selection: None,
            });
            let _ = shell.update(Message::Edit(select.clone()));
            let s = shell.status();
            assert_eq!(s.selection, length, "{select:?}");
            assert_eq!((s.line, s.column), (2, column), "{select:?}");
            // Moving the caret ends the selection, and with it the number.
            let _ = shell.update(Message::Edit(text_editor::Action::Move(
                text_editor::Motion::Right,
            )));
            assert_eq!(shell.status().selection, 0, "after {select:?}");
        }
    }

    #[test]
    fn status_reflects_language_eol_and_encoding_after_load() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\r\nok\r\n")));
        let s = shell.status();
        assert_eq!(s.language, "Rust");
        assert_eq!(s.eol, "CRLF");
        assert_eq!(s.encoding, "UTF-8");
    }

    #[test]
    fn a_real_edit_clears_the_error_banner_but_a_cursor_move_does_not() {
        // The error banner covers the status bar. The next *real* edit closes it, so
        // that Ln/Col and the rest are back. Only moving the caret leaves it open (#97
        // item 7).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/nope", Err("boom".to_string())));
        assert_eq!(shell.error.as_deref(), Some("boom"));

        // Moving the caret is no edit, so the banner has to stay.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Right,
        )));
        assert_eq!(
            shell.error.as_deref(),
            Some("boom"),
            "a non-edit action must not clear the banner"
        );

        // After a real edit the banner has to be gone.
        let _ = shell.update(Message::Edit(paste("typed")));
        assert!(shell.error.is_none(), "an edit clears the banner");
    }

    #[test]
    fn dismissing_the_error_restores_the_status_row_without_touching_the_doc() {
        // The `×` closes the banner at once (#97 item 7), and leaves the text alone.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        let _ = shell.update(file_read("/tmp/nope", Err("boom".to_string())));
        assert_eq!(shell.error.as_deref(), Some("boom"));

        let _ = shell.update(Message::DismissError);
        assert!(shell.error.is_none(), "dismiss clears the banner");
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
    }

    #[test]
    fn set_encoding_on_an_untitled_tab_converts_and_marks_dirty() {
        let (mut shell, _) = Shell::new();
        // The blank tab has no file. Choosing an encoding *converts* it all the same:
        // the encoding is noted for the next save, and the tab counts as changed.
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "UTF-16 LE".to_string(),
        )));
        assert_eq!(shell.status().encoding, "UTF-16 LE");
        assert!(
            shell.core.active_doc().dirty(),
            "a convert marks the tab dirty"
        );
    }

    #[test]
    fn set_encoding_with_an_unknown_label_is_ignored() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "UTF-16 LE".to_string(),
        )));
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "nonsense".to_string(),
        )));
        assert_eq!(shell.status().encoding, "UTF-16 LE");
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::{file_read, paste, read_as, ui::*};
    use crate::text_editor;
    use iced_test::simulator;

    #[test]
    fn the_status_bar_is_right_immediately_after_the_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.rs");
        std::fs::write(&path, "fn a() {}\n// b\n").expect("write the file");
        let (shell, _) = Shell::boot_with(core::Preferences::default(), vec![path]);
        let mut ui = simulator(shell.view());
        assert!(ui.find("3 lines").is_ok(), "the lines of the file");
        assert!(ui.find("Rust").is_ok(), "and its language");
    }

    #[test]
    fn the_status_bar_says_how_much_is_selected() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("hello")));
        let shows = |shell: &Shell| simulator(shell.view()).find("Sel 5").is_ok();
        assert!(!shows(&shell), "nothing is selected");
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert!(shows(&shell), "the whole text is selected");
    }

    /// All numbers are different, so that one in the place of another is noticed.
    #[test]
    fn the_status_bar_shows_each_value_in_its_place() {
        let (mut shell, _) = Shell::new();
        let text = "one two\r\nthree\r\n\r\nx y";
        let _ = shell.update(file_read("/tmp/a.txt", read_as(text)));
        let _ = shell.update(Message::GoToInputChanged("2".into()));
        let _ = shell.update(Message::GoToSubmit);
        let mut ui = simulator(shell.view());
        for value in ["Ln 2, Col 1", "18 chars", "5 words", "4 lines", "CRLF"] {
            assert!(ui.find(value).is_ok(), "{value}");
        }
    }

    #[test]
    fn the_status_bar_has_two_rows_in_a_narrow_window() {
        // Otherwise the dropdowns for the encoding would be squeezed or cut off (ADR-0056).
        let (mut shell, _) = Shell::new();
        for (width, rows) in [(1200.0, 1), (500.0, 2)] {
            let _ = shell.update(Message::WindowResized(width));
            let size = iced::Size::new(width, 700.0);
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
            let [left, right] = ["1 lines", "LF"].map(|text| ui.find(text).expect(text).bounds());
            let in_one_row = (left.center_y() - right.center_y()).abs() < 1.0;
            assert_eq!(in_one_row, rows == 1, "{width} px: {left:?}, {right:?}");
        }
    }

    #[test]
    fn the_status_bar_squeezes_nothing_in_any_width() {
        // #244: the widths were estimated, so a second row came too late.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste(&"word ".repeat(200_000))));
        let bounds = |shell: &mut Shell, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let size = iced::Size::new(width, 700.0);
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
            ["1 lines", "Plain Text", "LF"].map(|text| ui.find(text).expect(text).bounds())
        };
        // Where the right part ends if it has all the room it needs.
        let from_the_right = 2000.0 - bounds(&mut shell, 2000.0)[2].x;
        for width in (500..1400).step_by(5).map(|width| width as f32) {
            let [lines, language, eol] = bounds(&mut shell, width);
            assert!(
                (width - eol.x - from_the_right).abs() < 0.5,
                "{width} px: the dropdowns are squeezed, {eol:?}"
            );
            let in_one_row = (lines.center_y() - language.center_y()).abs() < 1.0;
            // 16 px between the two parts, and 9 px of the pill.
            assert!(
                !in_one_row || lines.x + lines.width + 25.0 <= language.x + 0.5,
                "{width} px: {lines:?} and {language:?} are too close"
            );
        }
    }

    #[test]
    fn a_long_error_leaves_room_for_its_close_button() {
        // The text used to take the place of the `×` (#214).
        let (mut shell, _) = Shell::new();
        // Short words fill each line nearly to its end.
        let error = "a ".repeat(200);
        shell.error = Some(error.clone());
        let size = iced::Size::new(600.0, 700.0);
        let ui = iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
        let mut ui = after_the_pause(ui);
        let shown = format!("Error: {error}");
        let text = ui.find(shown.as_str()).expect("the error").bounds();
        // The middle of the `×`: 12 px of padding, and half of the button.
        ui.point_at(iced::Point::new(600.0 - 12.0 - 15.0, text.center_y()));
        let _ = ui.simulate(iced_test::simulator::click());
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            matches!(messages[..], [Message::DismissError]),
            "a click on the `×` closes the error, got {messages:?}"
        );
    }
}
