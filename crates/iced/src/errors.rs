//! The errors from opening and saving (#240, ADR-0346): the list of them, and the card
//! under the tabs that shows the oldest.

use super::{Message, Shell, core, theme};
use crate::pause::pause;
use iced::Element;
use std::path::{Path, PathBuf};

/// An error about a file.
pub(super) struct FileError {
    file: PathBuf,
    /// The sentence for the user.
    text: String,
}

impl FileError {
    /// What the card says: the name of the file, and the sentence. A sentence that has the
    /// quoted name in it, or begins with a quoted path, gets none before it.
    fn words(&self) -> String {
        let name = core::text::isolated(core::text::basename(&self.file));
        let name = format!("\u{201c}{name}\u{201d}");
        if self.text.starts_with('\u{201c}') || self.text.contains(&name) {
            return self.text.clone();
        }
        format!("{name}: {}", self.text)
    }
}

impl Shell {
    /// Keep an error about `file` until it is closed, unless it is there already.
    pub(super) fn show_error(&mut self, file: PathBuf, text: String) {
        let same = |e: &FileError| e.file == file && e.text == text;
        if !self.errors.iter().any(same) {
            self.errors.push_back(FileError { file, text });
        }
    }

    /// `file` has been opened or saved without a problem, so what was wrong with it is over.
    pub(super) fn drop_errors_about(&mut self, file: &Path) {
        self.errors.retain(|e| e.file != file);
    }

    /// The card of the oldest error, with a `×` that closes it.
    pub(super) fn error_card(&self) -> Option<Element<'_, Message>> {
        let words = self.errors.front()?.words();
        let chrome = self.chrome();
        let close = chrome
            .button("\u{00d7}", theme::ghost(chrome.tokens))
            .on_press(Message::DismissError);
        // With the pause, a double click does not close the next error too.
        Some(pause(words.clone(), self.question_bar(words, [close])))
    }

    /// The sentence of the error that the card shows.
    #[cfg(test)]
    pub(super) fn error(&self) -> Option<&str> {
        self.errors.front().map(|e| e.text.as_str())
    }

    /// All that the card says.
    #[cfg(test)]
    pub(super) fn error_words(&self) -> String {
        self.errors.front().expect("an error").words()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Message, Shell};
    use crate::test_support::ui::after_the_pause;
    use crate::test_support::*;
    use iced_test::Simulator;

    /// Whether the window shows `words`.
    fn shows(shell: &Shell, words: &str) -> bool {
        Simulator::new(shell.view()).find(words).is_ok()
    }

    fn cannot_read(shell: &mut Shell, path: &str) {
        let _ = shell.update(file_read(path, Err("Failed to read file: gone".into())));
    }

    const ONE: &str = "\u{201c}one.txt\u{201d}: Failed to read file: gone";
    const TWO: &str = "\u{201c}two.txt\u{201d}: Failed to read file: gone";

    #[test]
    fn an_error_names_its_file_and_stays_while_other_files_open_and_the_user_types() {
        let (mut shell, _) = Shell::new();
        cannot_read(&mut shell, "/tmp/one.txt");
        open_file(&mut shell, "/tmp/good.txt", "good");
        assert!(shows(&shell, ONE), "gone after another file opened");
        let _ = shell.update(Message::Edit(paste("typed")));
        assert!(shows(&shell, ONE), "gone after typing");
        // The status bar stays beside it.
        assert!(shows(&shell, "1 lines"));
    }

    #[test]
    fn errors_are_shown_one_after_the_other_the_oldest_first() {
        let (mut shell, _) = Shell::new();
        cannot_read(&mut shell, "/tmp/one.txt");
        cannot_read(&mut shell, "/tmp/two.txt");
        // The same error again is not kept twice.
        cannot_read(&mut shell, "/tmp/one.txt");
        assert!(shows(&shell, ONE) && !shows(&shell, TWO));
        let _ = shell.update(Message::DismissError);
        assert!(!shows(&shell, ONE) && shows(&shell, TWO));
        let _ = shell.update(Message::DismissError);
        assert!(!shows(&shell, ONE) && !shows(&shell, TWO));
    }

    #[test]
    fn an_error_goes_when_its_own_file_opens_or_is_saved() {
        let (mut shell, _) = Shell::new();
        cannot_read(&mut shell, "/a/one.txt");
        cannot_read(&mut shell, "/tmp/two.txt");
        // Another file with the same name does not count.
        open_file(&mut shell, "/b/one.txt", "x");
        assert!(shows(&shell, ONE));
        open_file(&mut shell, "/a/one.txt", "x");
        assert!(!shows(&shell, ONE) && shows(&shell, TWO));

        let id = open_file(&mut shell, "/tmp/other.txt", "text");
        let disk = fingerprint(std::path::Path::new("/tmp/two.txt"), b"text");
        let _ = shell.update(file_saved(id, "/tmp/two.txt", "text", Ok(disk)));
        assert!(!shows(&shell, TWO), "its file has been saved");
    }

    #[test]
    fn the_name_in_front_keeps_its_direction_to_itself() {
        let (mut shell, _) = Shell::new();
        cannot_read(&mut shell, "/tmp/\u{5d0}.txt");
        let words = "\u{201c}\u{2068}\u{5d0}.txt\u{2069}\u{201d}: Failed to read file: gone";
        assert!(shows(&shell, words));
    }

    #[test]
    fn a_sentence_that_names_its_file_gets_no_name_before_it() {
        let (mut shell, _) = Shell::new();
        let sentence =
            "\u{201c}a.txt\u{201d} is already open in another tab, so nothing was saved.";
        shell.show_error("/tmp/a.txt".into(), sentence.into());
        assert!(shows(&shell, sentence));
        let _ = shell.update(Message::DismissError);
        let later = "Parts of \u{201c}a.txt\u{201d} could not be read.";
        shell.show_error("/tmp/a.txt".into(), later.into());
        assert!(shows(&shell, later));
    }

    #[test]
    fn a_long_error_leaves_room_for_its_close_button() {
        // The text used to take the place of the `×` (#214).
        let (mut shell, _) = Shell::new();
        // Short words fill each line nearly to its end.
        let error = "a ".repeat(200);
        shell.show_error("/tmp/a.txt".into(), error.clone());
        let size = iced::Size::new(600.0, 700.0);
        let ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
        let mut ui = after_the_pause(ui);
        let shown = format!("\u{201c}a.txt\u{201d}: {error}");
        let words = ui.find(shown.as_str()).expect("the error").bounds();
        // The `×` is below or beside the words, inside the window.
        for y in [words.center_y(), words.y + words.height + 20.0] {
            for step in 0..58 {
                ui.point_at(iced::Point::new(590.0 - 10.0 * step as f32, y));
                let _ = ui.simulate(iced_test::simulator::click());
            }
        }
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            messages.iter().any(|m| matches!(m, Message::DismissError)),
            "a click on the `×` closes the error, got {messages:?}"
        );
    }
}
