//! The questions of the app: closing a tab with unsaved changes (#31), quitting (#69),
//! overwriting a file that has changed (#51) and loading a large file (#102). Here is how
//! each is drawn, the list of the questions that are open (ADR-0275), what the answers do,
//! and the tests.
//!
//! [`Question`] and its choices stay in `main.rs`, with `Shell` itself, and so do the
//! effects with which the core asks for a question. The arm of `LoadCancelled` is short and
//! stays in `dispatch`. Reading a file, which can find that it has to ask, is in
//! `opening.rs`. The bar about a file that has changed on disk is not one of the questions.
//! It is in `outside_changes.rs`, and is drawn like them.

#[cfg(doc)]
use super::Effect;
use super::{CloseChoice, Message, OverwriteChoice, Question, QuitChoice, Shell, core, theme};
use crate::opening::{FileText, decode};
use crate::pause::pause;
use iced::widget::text::Wrapping;
use iced::widget::{Button, Container, Row, container, row};
use iced::{Element, Task};
use notepad_core::{DiskMeta, FileToRead, Look, TabId};
use std::borrow::Cow;
use std::mem::{Discriminant, discriminant};
use std::path::{Path, PathBuf};

impl Question {
    /// What tells one question from another: its kind, and the tab or the file it is about.
    pub(super) fn key(&self) -> (Discriminant<Question>, u64) {
        let about = match self {
            Question::Close(id) => *id,
            Question::Quit(_) => 0,
            Question::Load(load) => load.id,
            Question::Overwrite(save) => save.id,
        };
        (discriminant(self), about)
    }

    /// The tab whose file it would load again or overwrite.
    pub(super) fn tab_of_file(&self) -> Option<TabId> {
        match self {
            Question::Load(load) => load.file.tab,
            Question::Overwrite(save) => Some(save.id),
            Question::Close(_) | Question::Quit(_) => None,
        }
    }
}

/// A file that is loaded only if the user says yes, because it is large (#102, #236) or
/// because "Reopen as…" would throw away the unsaved changes of its tab (#212). It does
/// not hold the text, because a yes loads what is in the file by then (#210).
#[derive(Debug, Clone)]
pub(super) struct PendingLoad {
    /// A different number for each waiting file, so that an answer only counts for the
    /// file it was given for (#148). The bar for the next file appears in the same
    /// place with the same buttons. Without the id, two clicks that arrive together would
    /// answer for two files. A later one comes too early for the next file ([`pause`]).
    pub(super) id: u64,
    pub(super) file: FileToRead,
    /// What is large about it, for the prompt. `None` if the file is not large.
    pub(super) large: Option<String>,
    /// The file as it was read, to tell whether it is opened again (#410).
    pub(super) disk: DiskMeta,
    /// The text that was read, if the file is a pipe or a command, which gives its text only
    /// once (#366, ADR-0336). `Open anyway` opens this, and no file is read again.
    pub(super) kept: Option<FileText>,
}

/// Whether `path` is not a normal file, such as a pipe from a command (#366). Such a file
/// gives its text only once, and reading it again can hang the window.
pub(super) fn is_pipe_like(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| !m.is_file())
}

/// A document whose save waits for an answer. The file has changed on disk since we
/// loaded or saved it (#51, ADR-0271), some of its bytes could not be read (#214, ADR-0224),
/// or another tab is just saving to it (ADR-0221), so the core sent
/// [`Effect::ConfirmOverwrite`] instead of writing.
#[derive(Debug, Clone)]
pub(super) struct PendingOverwrite {
    pub(super) id: TabId,
    /// The file that the question is about, and that "Overwrite" writes.
    pub(super) path: PathBuf,
    /// What the file at `path` looked like when the question came up, once the app has seen
    /// it. The answer is only about that version (ADR-0271).
    pub(super) look: Option<Look>,
}

/// Whether loading `file` throws away unsaved changes, because it replaces the text of a
/// tab that has some.
pub(super) fn loses_edits(core: &core::State, file: &FileToRead) -> bool {
    let loses = |d: &core::Document| Some(d.id) == file.tab && d.loses_changes_if_read_again();
    core.docs.iter().any(loses)
}

/// What the bar for a waiting file says. If the file is not large, that is only what a
/// yes loses (#212). For a large one (#102, ADR-0298) it is what is large about it and
/// what that means. `loses_edits` says whether a yes throws away unsaved edits, and
/// `waiting` is the number of large files that come after this one.
fn load_prompt(pending: &PendingLoad, loses_edits: bool, waiting: usize) -> String {
    let path = &pending.file.path;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let name = core::text::isolated(name.into());
    let Some(reason) = &pending.large else {
        return format!(
            "\u{201c}{name}\u{201d} has unsaved edits. Loading it again will lose them."
        );
    };
    let edits = if loses_edits {
        " Loading it again will lose your unsaved edits."
    } else {
        ""
    };
    let queue = match waiting {
        0 => String::new(),
        1 => " 1 more large file is waiting.".to_string(),
        n => format!(" {n} more large files are waiting."),
    };
    format!("\u{201c}{name}\u{201d} {reason}. Working in it may be slow.{edits}{queue}")
}

impl Shell {
    /// Carry out the answer to the question about closing tab `id` (#31).
    pub(super) fn close_answered(&mut self, id: TabId, choice: CloseChoice) -> Task<Message> {
        // The bar may be about another tab by now. That question stays.
        self.take_question(|q| matches!(q, Question::Close(tab) if *tab == id));
        match choice {
            CloseChoice::Save => self.apply_core(core::Message::TabCloseSave(id)),
            CloseChoice::Discard => self.apply_core(core::Message::TabCloseDiscard(id)),
            CloseChoice::Cancel => Task::none(),
        }
    }

    /// Carry out the answer to the question about quitting (#69).
    pub(super) fn quit_answered(&mut self, choice: QuitChoice) -> Task<Message> {
        self.take_question(|q| matches!(q, Question::Quit(_)));
        match choice {
            QuitChoice::SaveAll => self.apply_core(core::Message::QuitSaveAll),
            QuitChoice::DiscardAll { counted } => {
                self.apply_core(core::Message::QuitDiscardAll { counted })
            }
            QuitChoice::Cancel => Task::none(),
        }
    }

    /// Load the file that the answer was meant for, if it still waits. The others keep
    /// their turn. The file is read here and not in the background (ADR-0298).
    pub(super) fn load_answered(&mut self, id: u64) -> Task<Message> {
        match self.take_load(id) {
            Some(p) => {
                if let Some(text) = p.kept {
                    return self.load_file(p.file, Ok(text), true);
                }
                let path = &p.file.path;
                // A pipe gives its text only once, and reading it again can hang the
                // window. Only a pipe that has turned up since the question came stays here.
                let result = if is_pipe_like(path) {
                    Err(format!(
                        "\u{201c}{}\u{201d} cannot be read a second time. Save its text to \
                         a file and open that.",
                        core::text::isolated(path.display().to_string().into())
                    ))
                } else {
                    core::io::read_file_bytes(path)
                };
                let result = decode(&p.file, result);
                self.load_file(p.file, result, true)
            }
            None => Task::none(),
        }
    }

    /// Carry out the answer to the question about overwriting the file at `path` with
    /// document `id`. A cancel has to reach the core, as from the save dialog, so that a
    /// close or a quit that waited for this save is called off (#207). A click may come
    /// after the bar has moved on to a question about another tab, or about another file of
    /// the same one (#609), and then it counts for nothing (ADR-0007).
    pub(super) fn overwrite_answered(
        &mut self,
        id: TabId,
        path: PathBuf,
        choice: OverwriteChoice,
    ) -> Task<Message> {
        let asked = |q: &Question| matches!(q, Question::Overwrite(save) if save.id == id && save.path == path);
        let Some(Question::Overwrite(PendingOverwrite { look, .. })) = self.take_question(asked)
        else {
            return Task::none();
        };
        let answer = match choice {
            OverwriteChoice::Overwrite => core::Message::OverwriteConfirmed { id, path, look },
            OverwriteChoice::SaveAs => core::Message::SaveAsRequested { id },
            OverwriteChoice::Cancel => core::Message::SaveAbandoned {
                id,
                asks_still: false,
            },
        };
        self.apply_core(answer)
    }

    /// Close the question about overwriting the file of document `id`, if there is one,
    /// because the file has been read again and the question was about the file as it was
    /// before (#214). That counts as cancelled, so nothing waits any longer for this save.
    pub(super) fn withdraw_overwrite_question(&mut self, id: TabId) -> Task<Message> {
        match self.take_overwrite(id) {
            Some(_) => {
                let cancelled = core::Message::SaveAbandoned {
                    id,
                    asks_still: false,
                };
                self.apply_core(cancelled)
            }
            None => Task::none(),
        }
    }

    /// Ask `question`, before the others because the user has just asked for it, or after them
    /// if it comes up `by_itself` (ADR-0275). One that is there already is still about the file
    /// as it was when it came up, because the user may have read it (ADR-0271).
    pub(super) fn ask(&mut self, question: Question, by_itself: bool) {
        let key = question.key();
        let is_it = |q: &Question| q.key() == key;
        if !by_itself {
            let question = self.take_question(is_it).unwrap_or(question);
            self.questions.push_front(question);
        } else if !self.questions.iter().any(is_it) {
            self.questions.push_back(question);
        }
    }

    /// Take out the question that is `wanted`, for its answer or because it has no point any
    /// more. A click can come when the question is gone or another one is shown. It counts
    /// only for the one it names (ADR-0007).
    pub(super) fn take_question(&mut self, wanted: impl Fn(&Question) -> bool) -> Option<Question> {
        let place = self.questions.iter().position(wanted)?;
        self.questions.remove(place)
    }

    /// Take out the question about overwriting the file of document `id`.
    pub(super) fn take_overwrite(&mut self, id: TabId) -> Option<PendingOverwrite> {
        match self.take_question(|q| matches!(q, Question::Overwrite(save) if save.id == id))? {
            Question::Overwrite(save) => Some(save),
            _ => None,
        }
    }

    /// Take out the question about loading the file with this `id` (#148, ADR-0298).
    pub(super) fn take_load(&mut self, id: u64) -> Option<PendingLoad> {
        match self.take_question(|q| matches!(q, Question::Load(load) if load.id == id))? {
            Question::Load(load) => Some(load),
            _ => None,
        }
    }

    /// Look again what is unsaved for the question about quitting (#448), and take back
    /// each question about unsaved changes that are saved or undone by now (#338). One
    /// about a large file stays.
    pub(super) fn refresh_questions(&mut self) {
        let core = &self.core;
        self.questions.retain_mut(|question| match question {
            Question::Close(id) => core.is_unsaved(*id),
            Question::Quit(unsaved) => {
                *unsaved = core.unsaved();
                !unsaved.is_empty()
            }
            Question::Load(load) => load.large.is_some() || loses_edits(core, &load.file),
            Question::Overwrite(_) => true,
        });
    }

    /// The card of a question: its words, and its answers beside them, or all together on a
    /// new row if there is no room (#212, #256).
    pub(super) fn question_bar<'a>(
        &self,
        words: String,
        answers: impl IntoIterator<Item = Button<'a, Message>>,
    ) -> Container<'a, Message> {
        let chrome = self.chrome();
        let answers = Row::with_children(answers.into_iter().map(Element::from)).spacing(8);
        // If the words took the width that is left, the answers would be at the right edge
        // and not beside them.
        // A long name without spaces breaks between two letters (#244).
        let words = chrome.text(words).wrapping(Wrapping::WordOrGlyph);
        let bar = row![words, answers]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .wrap();
        container(bar).padding(10).style(theme::card(chrome.tokens))
    }

    /// The bar that asks "close with unsaved changes?" (#31, ADR-0007). Its buttons,
    /// Save, Don't Save and Cancel, send a [`CloseChoice`] with the id of the document.
    /// So the right tab closes, even if the tabs have moved meanwhile.
    pub(super) fn confirm_bar(&self, id: TabId) -> Element<'_, Message> {
        let chrome = self.chrome();
        let t = chrome.tokens;
        // Read when the bar is drawn, because "Save As" can change it while the bar is open.
        let title = self.title_of(id);
        let name = core::text::isolated(Cow::Borrowed(&title));
        let prompt = format!("\u{201c}{name}\u{201d} has unsaved edits.");
        let answer = |choice| Message::CloseChoiceMade { id, choice };
        let bar = self.question_bar(
            prompt,
            [
                chrome
                    .button("Save", theme::accent(t))
                    .on_press(answer(CloseChoice::Save)),
                chrome
                    .button("Don\u{2019}t Save", theme::danger(t))
                    .on_press(answer(CloseChoice::Discard)),
                chrome
                    .button("Cancel", theme::ghost(t))
                    .on_press(answer(CloseChoice::Cancel)),
            ],
        );
        pause((id, title), bar)
    }

    /// The name of tab `id`, or nothing if it is closed.
    fn title_of(&self, id: TabId) -> Cow<'_, str> {
        let doc = self.core.docs.iter().find(|doc| doc.id == id);
        doc.map(|doc| doc.title()).unwrap_or_default()
    }

    /// The bar that asks before quitting with unsaved changes (#69, ADR-0171). It is
    /// like [`Shell::confirm_bar`], but for all documents. Its buttons, Save all,
    /// Discard all and Cancel, send a [`QuitChoice`].
    pub(super) fn quit_confirm_bar<'a>(&'a self, unsaved: &'a Vec<TabId>) -> Element<'a, Message> {
        let (dirty, counted) = (unsaved.len(), unsaved.clone());
        let chrome = self.chrome();
        let t = chrome.tokens;
        let noun = if dirty == 1 { "document" } else { "documents" };
        let prompt = format!("{dirty} unsaved {noun}.");
        let bar = self.question_bar(
            prompt,
            [
                chrome
                    .button("Save all", theme::accent(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::SaveAll)),
                chrome
                    .button("Discard all", theme::danger(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::DiscardAll { counted })),
                chrome
                    .button("Cancel", theme::ghost(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::Cancel)),
            ],
        );
        pause(unsaved, bar)
    }

    /// The bar for a file that is only loaded after a yes. If that loses unsaved edits, it
    /// says so, and the button is red.
    pub(super) fn load_confirm_bar<'a>(&'a self, pending: &'a PendingLoad) -> Element<'a, Message> {
        let chrome = self.chrome();
        let t = chrome.tokens;
        let loses_edits = loses_edits(&self.core, &pending.file);
        let is_large = |q: &&Question| matches!(q, Question::Load(p) if p.large.is_some());
        let waiting = self.questions.iter().skip(1).filter(is_large).count();
        let prompt = load_prompt(pending, loses_edits, waiting);
        let label = if pending.file.tab.is_none() {
            "Open anyway"
        } else {
            "Load anyway"
        };
        let yes = if loses_edits {
            chrome.button(label, theme::danger(t))
        } else {
            chrome.button(label, theme::accent(t))
        };
        let yes = yes.on_press(Message::LoadConfirmed(pending.id));
        let no = chrome.button("Cancel", theme::ghost(t));
        let bar = self.question_bar(
            prompt,
            [yes, no.on_press(Message::LoadCancelled(pending.id))],
        );
        // What the words depend on.
        let says = (loses_edits, waiting);
        pause((pending.id, says), bar)
    }

    /// The name of the file in the question about overwriting it, in quotes. If another
    /// tab has a different file with the same name, the folder comes after it (#314).
    fn file_in_overwrite_question(&self, pending: &PendingOverwrite) -> String {
        let name = core::text::basename(&pending.path);
        let same_name = self.core.docs.iter().any(|doc| {
            let other = doc.path.as_ref().filter(|_| doc.id != pending.id);
            other.is_some_and(|path| *path != pending.path && core::text::basename(path) == name)
        });
        let name = format!("\u{201c}{}\u{201d}", core::text::isolated(name));
        match pending.path.parent().filter(|_| same_name) {
            Some(folder) => {
                let folder = core::text::isolated(folder.display().to_string().into());
                format!("{name} in {folder}")
            }
            None => name,
        }
    }

    /// The bar that asks before a save writes over a file (see [`PendingOverwrite`]) and
    /// says why. Save As writes to another file, Overwrite writes anyway, and Cancel does
    /// not write.
    pub(super) fn overwrite_confirm_bar<'a>(
        &'a self,
        pending: &'a PendingOverwrite,
    ) -> Element<'a, Message> {
        let chrome = self.chrome();
        let t = chrome.tokens;
        let id = pending.id;
        // Read when the bar is drawn, because the file can also change while it is open.
        // What the tab knows is about its own file, which can be another one (#538).
        let doc = self.core.docs.iter().find(|doc| doc.id == id);
        let doc = doc.filter(|doc| doc.path.as_ref() == Some(&pending.path));
        let name = self.file_in_overwrite_question(pending);
        let changed = doc.is_some_and(|doc| doc.disk_status.save_asks());
        let lossy = doc.is_some_and(|doc| doc.lossy());
        let prompt = match (changed, lossy) {
            (false, true) => {
                format!("Parts of {name} could not be read. Overwrite it and lose them?")
            }
            (true, true) => {
                format!("{name} changed on disk, and parts of it could not be read. Overwrite it?")
            }
            // Only if that is the one reason: the other save can fail, and then "Overwrite"
            // writes over what is in the file now (#627).
            (false, false) if self.core.another_tab_saves(id, &pending.path) => {
                format!("Another tab is saving {name}. Overwrite it?")
            }
            _ => format!("{name} changed on disk. Overwrite it?"),
        };
        // The path is the file that "Overwrite" writes.
        let asked = (id, &pending.path, prompt.clone());
        let path = pending.path.clone();
        let answer = move |choice| Message::OverwriteChoiceMade {
            id,
            path: path.clone(),
            choice,
        };
        let bar = self.question_bar(
            prompt,
            [
                chrome
                    .button("Save As\u{2026}", theme::accent(t))
                    .on_press(answer(OverwriteChoice::SaveAs)),
                chrome
                    .button("Overwrite", theme::danger(t))
                    .on_press(answer(OverwriteChoice::Overwrite)),
                chrome
                    .button("Cancel", theme::ghost(t))
                    .on_press(answer(OverwriteChoice::Cancel)),
            ],
        );
        pause(asked, bar)
    }
}

#[cfg(test)]
mod tests {
    //! Tests without a window: they send messages and check the state. The window asks one
    //! question at a time (#305, ADR-0275), and the random test is about that.
    use super::*;
    use crate::EXIT_REQUESTED;
    use crate::large_file::tests::{long_line, many_lines};
    use crate::large_file::why_large;
    use crate::test_support::*;
    use iced::Point;
    use notepad_core::DiskStatus;
    use notepad_core::io::NotSaved;
    use proptest::prelude::*;
    use std::collections::HashSet;
    use std::path::Path;
    use std::sync::atomic::Ordering;

    // ---- Closing with unsaved changes (#31) ----

    #[test]
    fn an_answer_about_one_tab_leaves_the_question_about_another_open() {
        // The app can ask about another tab just before a click on the first question is
        // handled, for example because a file has been written. Here, closing the second
        // tab does that.
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "one");
            let _ = shell.update(Message::Edit(paste("two ")));
            id
        });
        let _ = shell.update(close_tab(&shell, 0));
        let _ = shell.update(close_tab(&shell, 1));
        let _ = shell.update(Message::CloseChoiceMade {
            id: first,
            choice: CloseChoice::Discard,
        });
        assert!(!is_open(&shell, first));
        assert_eq!(shell.asks_to_close(), Some(second));
    }

    #[test]
    fn closing_a_dirty_tab_asks_before_removing_it() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("unsaved")));
        assert!(shell.core.active_doc().dirty());
        let _ = shell.update(close_tab(&shell, 0));
        // The tab is still there, and the bar asks first.
        assert!(shell.core.active_doc().dirty());
        assert!(shell.asks_to_close().is_some());
    }

    #[test]
    fn closing_a_clean_tab_removes_it_without_asking() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/a.txt", read_as("aaa"))); // doc 0, clean
        let _ = shell.update(Message::Core(core::Message::NewTab)); // doc 1, pristine blank, active
        let _ = shell.update(close_tab(&shell, 0)); // close the clean loaded tab
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.asks_to_close().is_none());
    }

    #[test]
    fn cancelling_the_close_keeps_the_tab_and_clears_the_prompt() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("stay")));
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 0));
        assert!(shell.asks_to_close().is_some());
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Cancel,
        });
        assert!(shell.asks_to_close().is_none());
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.core.active_doc().dirty());
        assert_eq!(shell.active_editor().text().trim_end(), "stay");
    }

    #[test]
    fn the_question_about_a_tab_goes_away_when_nothing_is_left_to_save() {
        // Regression (#338): it stayed and offered "Don't Save" in red.
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "one");
            let _ = shell.update(Message::Edit(paste("two ")));
            id
        });
        let asks_about = |shell: &Shell| shell.asks_to_close();
        // Undo in another tab does not count, and neither do its changes.
        let _ = shell.update(close_tab(&shell, 0));
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(asks_about(&shell), Some(first));
        let _ = shell.update(Message::Core(core::Message::Redo));
        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(asks_about(&shell), None);
        // It does not come back with the changes, and no tab has closed.
        let _ = shell.update(Message::Core(core::Message::Redo));
        assert_eq!(asks_about(&shell), None);
        assert!(is_open(&shell, first) && is_open(&shell, second));

        // Ctrl+S leaves nothing to save either.
        let _ = shell.update(close_tab(&shell, 0));
        assert_eq!(asks_about(&shell), Some(first));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        written(&mut shell, first);
        assert_eq!(asks_about(&shell), None);
        assert!(is_open(&shell, first));
    }

    #[test]
    fn discarding_via_the_shell_removes_the_tab_and_resyncs_the_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/keep.txt", read_as("keep"))); // doc 0, clean
        let _ = shell.update(Message::Core(core::Message::NewTab)); // doc 1, active
        let _ = shell.update(Message::Edit(paste("throwaway"))); // doc 1 dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 1)); // asks
        assert!(shell.asks_to_close().is_some());
        let _ = shell.update(Message::TabSelected(0)); // look at doc 0 before answering
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Discard,
        });
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.asks_to_close().is_none());
        // The editor shows the document that is left.
        assert_eq!(shell.active_editor().text().trim_end(), "keep");
    }

    #[test]
    fn a_tab_closed_with_save_goes_once_the_file_is_written() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/doc.txt", read_as("orig"))); // doc 0, clean, titled
        let _ = shell.update(Message::Core(core::Message::NewTab)); // doc 1 (blank), active
        let _ = shell.update(Message::Edit(paste("second"))); // doc 1 content
        let _ = shell.update(Message::TabSelected(0)); // focus doc 0
        let _ = shell.update(Message::Edit(paste("edited"))); // doc 0 dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 0)); // asks
        let _ = shell.update(Message::TabSelected(1)); // look at doc 1 before answering
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        });
        // The tab stays open until the write has finished.
        assert_eq!(shell.core.docs.len(), 2);
        saved(&mut shell, id, "/tmp/doc.txt", changed_meta());
        assert_eq!(shell.core.docs.len(), 1);
        // The editor shows the second tab, the one that is left.
        assert_eq!(shell.active_editor().text().trim_end(), "second");
    }

    #[test]
    fn cancelling_the_save_picker_during_close_does_not_close_later() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("scratch"))); // untitled, dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 0)); // asks
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        }); // → save picker
        let _ = shell.update(Message::Core(core::Message::NewTab)); // another tab is active
        let _ = shell.update(Message::SavePicked { id, path: None }); // user cancels
        assert_eq!(shell.core.docs[0].id, id); // still open
        // A later save of the same tab must not close it by surprise.
        saved(&mut shell, id, "/tmp/x.txt", changed_meta());
        assert_eq!(shell.core.docs[0].id, id);
    }

    // ---- Opening large files (#102) ----
    // These test that the app asks first (ADR-0298).

    #[test]
    fn opening_a_many_line_file_asks_before_loading() {
        let (mut shell, _) = Shell::new();
        // The lines are short, so only the limit for the *number of lines* is reached:
        // 1 MB is far below the limit for the size, and no line is near the one for a
        // single line.
        let big = many_lines();
        let _ = shell.update(file_read("/tmp/huge.log", read_as(big)));
        // The file waits for the answer. Nothing is loaded.
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("a file with many lines is asked about");
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}huge.log\u{201d} has 500000 lines (1.0 MiB). Working in it may be slow."
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.active_editor().text().trim_end(), "");
        let _ = shell.view(); // the bar can be built, here with many lines
    }

    #[test]
    fn opening_a_many_megabyte_file_asks_before_loading() {
        // Fewer lines than the limit and none of them long, but 41 MB in total, so only
        // the limit for the *size* is reached.
        let (mut shell, _) = Shell::new();
        let wide = format!("{}\n", "a".repeat(255)).repeat(160_000);
        let _ = shell.update(file_read("/tmp/wide.csv", read_as(wide)));
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("a file of many megabytes is asked about");
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}wide.csv\u{201d} is 39.1 MiB. Working in it may be slow."
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.active_editor().text().trim_end(), "");
        let _ = shell.view(); // the bar can be built, here with the size
    }

    #[test]
    fn opening_one_enormous_line_asks_before_loading() {
        // A single long line is fast to *open* but slow to *edit*. So its length has a
        // separate limit, although this is only 1 line (#102). 500 KB are below the
        // limit for the size, so only this one is reached.
        let (mut shell, _) = Shell::new();
        let long = long_line("a");
        let _ = shell.update(file_read("/tmp/oneline.txt", read_as(long)));
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("a file with one very long line is asked about");
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}oneline.txt\u{201d} has a very long line. Working in it may be slow."
        );
        assert_eq!(shell.active_editor().text().trim_end(), "");
        let _ = shell.view(); // the bar can be built, here with a long line
    }

    #[test]
    fn an_ordinary_file_opens_without_asking() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(
            "/tmp/small.txt",
            read_as("just a few lines\nnothing huge\n"),
        ));
        assert!(
            shell.asks_to_load().is_empty(),
            "no prompt for a small file"
        );
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "just a few lines\nnothing huge"
        );
    }

    /// Opens a file called `name` in `dir` that is over the limit for a single line, as
    /// far as the question. One long line loads quickly, so a test can say yes to it.
    fn ask_about_long_line(shell: &mut Shell, dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, long_line("a")).expect("write the file");
        drop_file(shell, &path);
        path
    }

    /// The files that wait for an answer, in their order.
    fn queued(shell: &Shell) -> Vec<&Path> {
        shell
            .asks_to_load()
            .iter()
            .map(|p| p.file.path.as_path())
            .collect()
    }

    #[test]
    fn confirming_a_large_open_loads_the_file_as_it_is_then() {
        // Another program changes the file while the question waits. With the older text
        // and its fingerprint in the tab, the change would never be noticed, and the
        // next save would overwrite the newer file (#210).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let path = ask_about_long_line(&mut shell, dir.path(), "oneline.txt");
        // Still over the limit, and longer than before. The user has said yes, so
        // nothing asks a second time.
        let newer = long_line("b") + "b";
        std::fs::write(&path, &newer).expect("change the file");

        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "nothing asks again");
        let doc = shell.core.active_doc();
        assert_eq!(doc.title(), "oneline.txt");
        assert!(doc.content() == newer, "the tab has the newer text");
        assert!(shell.active_editor().text() == newer, "and shows it");
        assert_eq!(
            doc.disk_meta(),
            Some(&fingerprint(&path, newer.as_bytes())),
            "the next change is compared with the text in the tab"
        );
    }

    /// A shell with two tabs, the file at `path` and an active blank one. The first tab's
    /// file was read again and is large now, so the shell asks before it loads it. Only a
    /// test that says yes needs a real file there.
    fn asking_to_load_again(path: &str, disk: bool) -> (Shell, TabId) {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path, "small");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let big = long_line("a");
        let _ = shell.update(reload_result(id, path, &big, disk));
        (shell, id)
    }

    #[test]
    fn a_yes_to_a_file_that_cannot_be_loaded_any_more_changes_no_text() {
        // The file is deleted while the question waits: the error shows, and no tab
        // opens (#210).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let path = ask_about_long_line(&mut shell, dir.path(), "oneline.txt");
        std::fs::remove_file(&path).expect("delete the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error().is_some(), "the error is shown");
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");

        // `Reopen as UTF-8`, and by the time of the yes the file has a byte that is not
        // valid there. It is refused, as without the question.
        let path = dir.path().join("grown.log");
        let (mut shell, id) = asking_to_load_again(path.to_str().unwrap(), false);
        std::fs::write(&path, [0xFF]).expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error().is_some(), "the refusal is shown");
        assert_eq!(shell.core.docs[0].content(), "small");
        assert_eq!(shell.buffers.get(id).text(), "small");
    }

    #[cfg(unix)]
    #[test]
    fn a_yes_never_reads_what_is_no_normal_file_again() {
        // A pipe gives its text only once, and reading it again can hang the window
        // (#210). `/dev/null` is no normal file either, but reading it ends at once, and it
        // holds nothing. So a yes must open the text that was read before the question, and
        // not what `/dev/null` holds now (#366, ADR-0336). Without the check the tab is empty.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/dev/null", read_as(long_line("a"))));
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error().is_none(), "{:?}", shell.error());
        assert!(shell.core.active_doc().content() == long_line("a"));
    }

    #[test]
    fn a_large_file_with_unreadable_bytes_says_so_once_it_is_open() {
        let (mut shell, _) = Shell::new();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("huge.log");
        let start = b"\xEF\xBB\xBF\xFF";
        let bytes = [start, long_line("a").as_bytes()].concat();
        std::fs::write(&path, bytes).expect("write the file");
        drop_file(&mut shell, &path);
        assert_eq!(shell.asks_to_load().len(), 1);
        assert!(shell.error().is_none(), "nothing is open yet");
        // The yes reads the file again. By now it is short, which is quicker to lay out.
        std::fs::write(&path, start).expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.error().is_some());
        assert!(shell.core.active_doc().lossy());
    }

    /// A pipe gives its text only once. The text that was read for the question stays, so
    /// `Open anyway` opens it, and the pipe is not read again (#366, ADR-0336). The writer
    /// is a real named pipe, as `notepad-extra <(seq 1 500001)` gives the app. A text of this
    /// many lines is large (ADR-0298).
    #[cfg(unix)]
    #[test]
    fn a_pipe_keeps_its_text_while_the_question_waits() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("seq");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.is_ok_and(|s| s.success()), "mkfifo");
        let to_write = path.clone();
        let writer = std::thread::spawn(move || {
            use std::io::Write;
            let mut pipe = std::fs::OpenOptions::new()
                .write(true)
                .open(to_write)
                .expect("pipe");
            for line in 1..=500_001 {
                writeln!(pipe, "{line}").expect("write");
            }
        });
        let file = FileToRead::opening(&path);
        let result = decode(&file, core::io::read_file_bytes(&path));
        writer.join().expect("the writer ends");

        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead { file, result });
        assert_eq!(
            queued(&shell).len(),
            1,
            "the large text waits for the answer"
        );
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error().is_none(), "{:?}", shell.error());
        assert_eq!(shell.core.active_doc().content().lines().count(), 500_001);
    }

    #[test]
    fn cancelling_a_large_open_loads_nothing() {
        let (mut shell, _) = Shell::new();
        shell.ask(
            Question::Load(PendingLoad {
                kept: None,
                id: 0,
                file: FileToRead::opening("/tmp/huge.log"),
                large: why_large(&many_lines()),
                disk: DiskMeta {
                    modified: None,
                    len: 0,
                    hash: 0,
                },
            }),
            true,
        );
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "cancelling clears the bar");
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "nothing was loaded"
        );
    }

    #[test]
    fn a_second_large_file_waits_behind_the_first_instead_of_replacing_it() {
        // Two large files that come together, from one drop or from the command line.
        // The second one must not take the place of the first, because then the first
        // would neither open nor be mentioned (#148).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/many.log", read_as(many_lines())));
        let wide = ask_about_long_line(&mut shell, dir.path(), "wide.txt");
        assert_eq!(queued(&shell), [Path::new("/tmp/many.log"), &wide]);

        // Cancel drops only the first file. The second one gets the bar.
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert_eq!(queued(&shell), [&wide]);
        assert_eq!(shell.core.docs.len(), 1, "nothing was opened");
        let _ = shell.view(); // the bar can be built for the second file

        // Now the second file is opened. The first was never loaded.
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.active_doc().title(), "wide.txt");
        assert_eq!(shell.core.docs.len(), 1, "it reused the blank tab");
    }

    #[test]
    fn opening_one_large_file_still_offers_the_next() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        ask_about_long_line(&mut shell, dir.path(), "wide.txt");
        let _ = shell.update(file_read("/tmp/many.log", read_as(many_lines())));
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert_eq!(shell.core.active_doc().title(), "wide.txt");
        assert_eq!(
            queued(&shell),
            [Path::new("/tmp/many.log")],
            "the second file is still offered after the first opens"
        );
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.docs.len(), 1);
    }

    #[test]
    fn a_cr_only_file_reports_its_real_line_count() {
        // A file from classic Mac OS: 6 MB in lines of 12 bytes that end in a lone `\r`.
        // For `str::lines` that is one line of 6 MB, but the editor shows 500,000 short
        // ones. So the prompt must not say "has a very long line" (#148).
        let (mut shell, _) = Shell::new();
        let mac = "abcdefghijk\r".repeat(500_000);
        let _ = shell.update(file_read("/tmp/mac.txt", read_as(mac)));
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("the app asks before it opens the file");
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}mac.txt\u{201d} has 500000 lines (5.7 MiB). Working in it may be slow."
        );
    }

    #[test]
    fn a_cr_only_file_below_the_limits_opens_without_asking() {
        // 540 KB in 45,000 lines that end in a lone `\r`. For the core, which ends a line
        // only at `\n`, that is one very long line, but a key in it is as fast as in any
        // other file (#703, #704).
        let (mut shell, _) = Shell::new();
        let mac = "abcdefghijk\r".repeat(45_000);
        let _ = shell.update(file_read("/tmp/mac.txt", read_as(mac.clone())));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.active_doc().content(), mac);
    }

    #[test]
    fn an_answer_for_a_file_the_bar_no_longer_shows_is_ignored() {
        // An answer carries the id of the file that the bar showed (#148). Two clicks
        // that arrive together both name the first file. The second one must not answer
        // for the second file, which has the bar by then.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        ask_about_long_line(&mut shell, dir.path(), "first.txt");
        let second = ask_about_long_line(&mut shell, dir.path(), "second.txt");
        let first = front_id(&shell);
        let _ = shell.update(Message::LoadConfirmed(first));
        assert_eq!(shell.core.active_doc().title(), "first.txt");

        // The same click again, and then a late Cancel. Both name the first file.
        let _ = shell.update(Message::LoadConfirmed(first));
        let _ = shell.update(Message::LoadCancelled(first));
        assert_eq!(queued(&shell), [&second]);
        assert_eq!(shell.core.docs.len(), 1, "the second file was not opened");

        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
    }

    #[test]
    fn the_prompt_says_how_many_more_large_files_are_waiting() {
        // The bar comes back for each waiting file. The first one says so, so that this
        // surprises nobody (#148).
        let pending = PendingLoad {
            kept: None,
            id: 0,
            file: FileToRead::opening("/tmp/huge.log"),
            large: why_large(&many_lines()),
            disk: DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            },
        };
        let base =
            "\u{201c}huge.log\u{201d} has 500000 lines (1.0 MiB). Working in it may be slow.";
        assert_eq!(load_prompt(&pending, false, 0), base);
        assert_eq!(
            load_prompt(&pending, false, 1),
            format!("{base} 1 more large file is waiting.")
        );
        assert_eq!(
            load_prompt(&pending, false, 2),
            format!("{base} 2 more large files are waiting.")
        );
    }

    #[test]
    fn the_prompt_fits_a_file_that_is_already_open() {
        let pending = PendingLoad {
            kept: None,
            id: 0,
            file: FileToRead {
                tab: Some(1),
                ..FileToRead::opening("/tmp/huge.log")
            },
            large: why_large(&many_lines()),
            disk: DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            },
        };
        let base =
            "\u{201c}huge.log\u{201d} has 500000 lines (1.0 MiB). Working in it may be slow.";
        assert_eq!(load_prompt(&pending, false, 0), base);
        assert_eq!(
            load_prompt(&pending, true, 1),
            format!(
                "{base} Loading it again will lose your unsaved edits. 1 more large file is waiting."
            )
        );
    }

    #[test]
    fn a_large_file_that_is_opened_twice_gets_one_tab() {
        // A file can still be asked about twice, for example if a link is pointed at
        // another file that waits. What was read before a question says nothing about the
        // file as it is after the answer. Taking it for that hid a change by another
        // program, and the next save overwrote it (#209).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        for (id, name) in (0..).zip(["a.txt", "a.txt", "sub/../a.txt"]) {
            shell.ask(
                Question::Load(PendingLoad {
                    kept: None,
                    id,
                    file: FileToRead::opening(dir.path().join(name)),
                    large: why_large(&many_lines()),
                    disk: DiskMeta {
                        modified: None,
                        len: 0,
                        hash: 0,
                    },
                }),
                true,
            );
        }
        let _ = shell.update(Message::LoadConfirmed(0));
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let caret = shell.active_editor().cursor();

        std::fs::write(&path, "from another program").expect("change the file");
        update_and_finish(&mut shell, Message::LoadConfirmed(1));
        assert_eq!(shell.core.docs.len(), 1, "one tab for the file");
        let doc = shell.core.active_doc();
        assert_eq!(doc.content(), "mine, old");
        assert!(
            matches!(doc.disk_status, DiskStatus::Modified(_)),
            "the tab has to say that the file changed, not {:?}",
            doc.disk_status
        );
        assert_eq!(shell.active_editor().cursor(), caret, "the caret stays");

        // Now the tab knows the file as it is, and the last question is from before that.
        let _ = shell.update(keep(&shell));
        update_and_finish(&mut shell, Message::LoadConfirmed(2));
        assert_eq!(shell.core.docs.len(), 1, "it is open by another path");
        let doc = shell.core.active_doc();
        assert_eq!(doc.content(), "mine, old");
        assert!(!doc.disk_status.is_announced(), "no change since then");
    }

    #[test]
    fn a_large_file_that_is_opened_again_before_the_answer_is_asked_about_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        let wide = ask_about_long_line(&mut shell, dir.path(), "wide.txt");

        #[cfg(unix)]
        std::os::unix::fs::symlink("wide.txt", dir.path().join("link.txt")).expect("a link");
        let others = [
            "wide.txt",
            "wide.txt",
            "./wide.txt",
            "sub/../wide.txt",
            #[cfg(unix)]
            "link.txt",
        ];
        for other in others {
            drop_file(&mut shell, &dir.path().join(other));
            assert_eq!(queued(&shell), [&wide], "{other}");
        }

        // Another large file has its own question, and is asked about once too.
        let second = ask_about_long_line(&mut shell, dir.path(), "second.txt");
        drop_file(&mut shell, &second);
        drop_file(&mut shell, &wide);
        assert_eq!(queued(&shell), [&wide, &second]);

        // After a "Cancel", opening the file asks again.
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        drop_file(&mut shell, &wide);
        assert_eq!(queued(&shell), [&second, &wide]);
    }

    #[test]
    fn a_waiting_file_that_measured_differently_is_not_looked_up() {
        // The disk is asked for real paths on the window's thread, and a network drive
        // may not answer, so only a waiting file with the same fingerprint is looked up.
        // Here the file has changed in between, to another text of the same size, which
        // shows it: it is asked about twice.
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        let wide = ask_about_long_line(&mut shell, dir.path(), "wide.txt");
        std::fs::write(&wide, long_line("b")).expect("change the file");

        // By the very same path the disk is not needed.
        drop_file(&mut shell, &wide);
        assert_eq!(queued(&shell), [&wide]);
        let other = dir.path().join("sub/../wide.txt");
        drop_file(&mut shell, &other);
        assert_eq!(queued(&shell), [&wide, &other]);
    }

    #[test]
    fn two_large_files_that_are_gone_are_still_two() {
        // Neither has a real path any more, and that does not make them one file.
        let (mut shell, _) = Shell::new();
        for path in ["/nowhere/a.txt", "/nowhere/b.txt"] {
            let _ = shell.update(file_read(path, read_as(long_line("a"))));
        }
        assert_eq!(shell.asks_to_load().len(), 2);
    }

    #[test]
    fn a_question_about_loading_again_does_not_stand_for_opening_the_file() {
        // By another path a changed file is not found in its tab (ADR-0221). The
        // question to load that tab again opens nothing, so opening asks its own.
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        std::fs::write(&path, long_line("a")).expect("change the file");
        let id = shell.core.active_doc().id;
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReloadFromDisk { id }),
        );
        assert_eq!(queued(&shell), [&path]);

        let other = dir.path().join("sub/../a.txt");
        drop_file(&mut shell, &other);
        assert_eq!(queued(&shell), [&other, &path]);

        // The other way round, the question about opening it does not stand for loading
        // its tab again.
        let load = shell.asks_to_load()[1].id;
        let _ = shell.update(Message::LoadCancelled(load));
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReloadFromDisk { id }),
        );
        assert_eq!(queued(&shell), [&path, &other]);
    }

    // ---- Quitting and closing the window (#69) ----

    #[test]
    fn quitting_with_a_dirty_tab_asks_before_exiting() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("unsaved")));
        assert!(shell.core.active_doc().dirty());
        assert!(
            !update_and_finish(&mut shell, Message::Core(core::Message::QuitRequested)),
            "the app stays open"
        );
        // The quit bar shows, with the number of unsaved documents.
        let id = shell.core.active_doc().id;
        assert_eq!(shell.asks_to_quit(), Some(vec![id]));
        assert_eq!(shell.core.docs.len(), 1);
        let _ = shell.view(); // the quit bar can be built
    }

    #[test]
    fn quitting_clean_exits_without_a_prompt() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.active_doc().dirty());
        assert!(
            update_and_finish(&mut shell, Message::Core(core::Message::QuitRequested)),
            "the app exits"
        );
        assert!(
            shell.asks_to_quit().is_none(),
            "a clean quit raises no prompt"
        );
        // Without this, `run` would take the end for a lost connection (#187).
        assert!(EXIT_REQUESTED.load(Ordering::Relaxed));
    }

    #[test]
    fn the_quit_bar_counts_every_unsaved_document() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one"))); // doc 0 dirty
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste("two"))); // doc 1 dirty
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let both = shell.core.docs.iter().map(|doc| doc.id).collect();
        assert_eq!(shell.asks_to_quit(), Some(both));
        let _ = shell.view();
    }

    #[test]
    fn cancelling_quit_keeps_the_app_and_clears_the_prompt() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("stay")));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert!(shell.asks_to_quit().is_some());
        let cancel = Message::QuitChoiceMade(QuitChoice::Cancel);
        assert!(!update_and_finish(&mut shell, cancel), "the app stays open");
        assert!(shell.asks_to_quit().is_none());
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.core.active_doc().dirty(), "the doc keeps its changes");
        assert_eq!(shell.active_editor().text().trim_end(), "stay");
    }

    #[test]
    fn discarding_all_on_quit_exits() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("throwaway")));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert!(shell.asks_to_quit().is_some());
        let counted = shell.core.unsaved();
        let discard_all = Message::QuitChoiceMade(QuitChoice::DiscardAll { counted });
        assert!(update_and_finish(&mut shell, discard_all), "the app exits");
    }

    #[test]
    fn saving_all_on_quit_writes_each_dirty_doc() {
        let dir = tempfile::tempdir().expect("tempdir");
        let files = ["a.txt", "b.txt"].map(|name| dir.path().join(name));
        let (mut shell, _) = Shell::new();
        for path in &files {
            std::fs::write(path, "orig").expect("seed file");
            drop_file(&mut shell, path);
            let _ = shell.update(Message::Edit(paste("edited ")));
        }
        let save_all = Message::QuitChoiceMade(QuitChoice::SaveAll);
        assert!(update_and_finish(&mut shell, save_all), "the app exits");
        for path in &files {
            assert_eq!(std::fs::read_to_string(path).unwrap(), "edited orig");
        }
    }

    #[test]
    fn cancelling_a_save_picker_during_quit_keeps_the_app() {
        // For an Untitled document, Save all opens the Save As dialog. Cancelling that
        // cancels quitting too, and the tab is still there (#69).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("scratch"))); // untitled, dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll)); // → save picker
        let cancel = Message::SavePicked { id, path: None };
        assert!(!update_and_finish(&mut shell, cancel), "the app stays open");
        assert!(shell.asks_to_quit().is_none(), "the question is answered");
        assert_eq!(shell.core.docs.len(), 1, "still open");
        assert!(shell.core.active_doc().dirty(), "the changes are kept");
        // A later save of the same tab must not end the app by surprise.
        let dir = tempfile::tempdir().unwrap();
        let path = Some(dir.path().join("x.txt"));
        let save = Message::SavePicked { id, path };
        assert!(!update_and_finish(&mut shell, save), "the app stays open");
        assert!(!shell.core.active_doc().dirty(), "it is saved");
    }

    #[test]
    fn a_file_that_is_dropped_or_agreed_to_while_the_app_waits_to_close_keeps_it_open() {
        // Regression (#516): the app went away with the file that had just been opened.
        let dir = tempfile::tempdir().expect("tempdir");
        let [slow, small] = ["slow.txt", "small.txt"].map(|name| dir.path().join(name));
        for path in [&slow, &small] {
            std::fs::write(path, "orig").expect("seed file");
        }
        for agrees in [false, true] {
            let (mut shell, _) = Shell::new();
            drop_file(&mut shell, &slow);
            let _ = shell.update(Message::Edit(paste("edited ")));
            let id = shell.core.active_doc().id;
            let large = ask_about_long_line(&mut shell, dir.path(), "large.txt");
            // This write does not end yet.
            let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
            let opened = if agrees {
                let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
                &large
            } else {
                drop_file(&mut shell, &small);
                &small
            };
            let done = file_saved(id, slow.clone(), "edited orig", Ok(changed_meta()));
            assert!(!update_and_finish(&mut shell, done), "the app stays open");
            assert_eq!(shell.core.active_doc().path.as_ref(), Some(opened));
        }
    }

    // ---- Loading a file again and "Reopen as…" (#212, #236) ----

    #[test]
    fn reading_an_open_file_again_asks_first_if_it_is_large() {
        // Shaping a large file blocks the window for seconds, no matter why it is read
        // (#236). `Load anyway` replaces the text of the tab that asked for it, which is
        // not the active one here, and opens no other tab. The file has changed once more
        // by then, and the tab gets that text (#210).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grown.log");
        let newer = long_line("b");
        std::fs::write(&path, &newer).expect("write the file");
        for disk in [true, false] {
            let (mut shell, id) = asking_to_load_again(path.to_str().unwrap(), disk);
            assert_eq!(queued(&shell), [path.as_path()], "disk = {disk}");
            assert_eq!(shell.core.docs[0].content(), "small", "disk = {disk}");

            let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
            assert!(shell.asks_to_load().is_empty());
            assert_eq!(shell.core.docs.len(), 2, "disk = {disk}");
            let doc = &shell.core.docs[0];
            assert_eq!(doc.id, id);
            assert!(doc.content() == newer, "disk = {disk}");
            assert_eq!(
                doc.disk_meta(),
                Some(&fingerprint(&path, newer.as_bytes())),
                "the next change is compared with the text in the tab (disk = {disk})"
            );
            assert_eq!(shell.buffers.get(id).text(), doc.content());
            assert_eq!(shell.core.active_doc().content(), "");
        }
    }

    #[test]
    fn saving_a_tab_withdraws_the_question_about_loading_it_again() {
        // Whether the tab was saved to its file or under another name, it has the text of
        // its file now (#236). The question has no point any more, and it names the old
        // file.
        for path in ["/tmp/grown.log", "/tmp/other.log"] {
            let (mut shell, id) = asking_to_load_again("/tmp/grown.log", true);
            let question = front_id(&shell);
            let _ = shell.update(file_read("/tmp/new.log", read_as(long_line("b"))));
            let _ = shell.update(Message::TabSelected(0));
            let _ = shell.update(Message::Edit(paste("mine ")));
            saved(&mut shell, id, path, changed_meta());
            assert_eq!(
                queued(&shell),
                [Path::new("/tmp/new.log")],
                "saved to {path}: only the question about the other file stays"
            );
            // A late click on the question changes nothing either.
            let _ = shell.update(Message::LoadConfirmed(question));
            assert_eq!(shell.core.active_doc().content(), "mine small");
        }
    }

    #[test]
    fn loading_a_tab_again_withdraws_the_question_about_overwriting_its_file() {
        // Both questions can wait for the same tab: Reload, and then Ctrl+S. After the
        // file is loaded there is nothing left to overwrite.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grown.log");
        std::fs::write(&path, "new").expect("write the file");
        let (mut shell, id) = asking_to_load_again(path.to_str().unwrap(), true);
        let other = open_file(&mut shell, "/tmp/other.txt", "other");
        let _ = shell.update(Message::TabSelected(0));
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(shell.asks_to_overwrite(), Some(id));

        let _ = shell.update(reload_result(other, "/tmp/other.txt", "newer", true));
        assert!(shell.asks_to_overwrite().is_some(), "that was another tab");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_overwrite().is_none());
    }

    #[test]
    fn a_question_about_loading_again_goes_when_its_tab_has_no_use_for_it() {
        // Closing the tab.
        let (mut shell, _) = asking_to_load_again("/tmp/grown.log", true);
        let _ = shell.update(file_read("/tmp/new.log", read_as(long_line("b"))));
        let _ = shell.update(close_tab(&shell, 0));
        assert_eq!(
            queued(&shell),
            [Path::new("/tmp/new.log")],
            "only the question about a file that is not open yet stays"
        );

        // Reading the file once more: another encoding was picked, or the file is small
        // again, or cannot be read.
        let (mut shell, id) = asking_to_load_again("/tmp/grown.log", false);
        let old = front_id(&shell);
        let big = long_line("b");
        let _ = shell.update(reload_result(id, "/tmp/grown.log", &big, false));
        assert_eq!(shell.asks_to_load().len(), 1);
        assert_ne!(front_id(&shell), old);
        let _ = shell.update(reload_result(id, "/tmp/grown.log", "cut", true));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.docs[0].content(), "cut");

        let (mut shell, id) = asking_to_load_again("/tmp/grown.log", false);
        let _ = shell.update(file_read_again(
            id,
            "/tmp/grown.log",
            core::Decode::Keep(core::FileEncoding::default()),
            Err("gone".to_string()),
        ));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.error(), Some("gone"));
    }

    /// A shell whose only tab has a file at `path` that holds `bytes`. The word "mine" was
    /// typed in front of its text and is not saved.
    fn edited_file(path: &Path, bytes: &[u8]) -> Shell {
        std::fs::write(path, bytes).expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, path);
        let _ = shell.update(Message::Edit(paste("mine ")));
        shell
    }

    #[test]
    fn reopening_asks_before_it_loses_unsaved_changes() {
        // Regression (#212): the typed word was gone, and Undo did not bring it back.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let reopen = Message::Core(core::Message::ReopenAs("ISO-8859-2".to_string()));
        update_and_finish(&mut shell, reopen.clone());
        assert_eq!(shell.core.active_doc().content(), "mine café");
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        let doc = shell.core.active_doc();
        assert_eq!((doc.content(), doc.dirty()), ("mine café", true));
        assert_eq!(shell.status().encoding, "Windows-1252");

        // This time a yes, from another tab. It loads what is in the file by then.
        update_and_finish(&mut shell, reopen);
        let _ = shell.update(Message::Core(core::Message::NewTab));
        std::fs::write(&path, b"\xe9t\xe9").expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "nothing asks again");
        assert_eq!(shell.core.active_doc().content(), "");
        let doc = &shell.core.docs[0];
        assert_eq!((doc.content(), doc.dirty()), ("été", false));
        assert_eq!(doc.encoding.label(), "ISO-8859-2");
        assert_eq!(shell.buffers.get(doc.id).text(), "été");
    }

    #[test]
    fn the_question_before_reopening_goes_away_with_the_unsaved_changes() {
        // Regression (#338): it still said that they will be lost.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let reopen = Message::Core(core::Message::ReopenAs("ISO-8859-2".to_string()));
        update_and_finish(&mut shell, reopen.clone());
        assert_eq!(queued(&shell), [path.as_path()]);
        assert!(!update_and_finish(
            &mut shell,
            Message::Core(core::Message::Undo)
        ));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.active_editor().text(), "café");
        assert_eq!(shell.status().encoding, "Windows-1252");

        // A large file is asked about in any case.
        let _ = shell.update(Message::Core(core::Message::Redo));
        std::fs::write(&path, long_line("a")).expect("change the file");
        update_and_finish(&mut shell, reopen);
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn the_question_about_reopening_stays_when_a_save_to_the_file_the_tab_leaves_ends() {
        // Regression (#587): the question went away without an answer.
        let dir = tempfile::tempdir().expect("tempdir");
        let [path, other] = ["a.txt", "b.txt"].map(|name| dir.path().join(name));
        let mut shell = edited_file(&path, b"abc");
        let id = shell.core.active_doc().id;
        // Neither of the two writes is done, as on a slow drive.
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::SavePicked {
            id,
            path: Some(other),
        });
        let _ = shell.update(Message::Edit(paste("more ")));
        let reopen = Message::Core(core::Message::ReopenAs("ISO-8859-2".to_string()));
        update_and_finish(&mut shell, reopen);
        assert_eq!(queued(&shell), [path.as_path()]);
        let done = file_saved(id, &path, "mine abc", Ok(fingerprint(&path, b"mine abc")));
        let _ = shell.update(done);
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn the_question_to_overwrite_stays_when_a_save_as_to_another_file_ends() {
        // Regression (#629): the question went away, and the file that was picked last was
        // not written.
        let dir = tempfile::tempdir().expect("tempdir");
        let [path, other] = ["own.txt", "elsewhere.txt"].map(|name| dir.path().join(name));
        // A byte order mark, and a byte that is not UTF-8.
        let mut shell = edited_file(&path, b"\xef\xbb\xbfa\xffb");
        let id = shell.core.active_doc().id;
        // The write is not done, as on a slow drive.
        let picked = Some(other.clone());
        let _ = shell.update(Message::SavePicked { id, path: picked });
        let _ = shell.update(Message::Edit(paste("more ")));
        let picked = Some(path);
        let _ = shell.update(Message::SavePicked { id, path: picked });
        assert_eq!(shell.asks_to_overwrite(), Some(id));
        let disk = fingerprint(&other, b"mine a");
        let _ = shell.update(file_saved(id, &other, "mine a", Ok(disk)));
        assert_eq!(shell.asks_to_overwrite(), Some(id));
    }

    #[test]
    fn reopening_asks_about_an_encoding_that_was_picked_and_not_saved() {
        // That makes a tab unsaved without an edit, and closing the tab asks too.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("abc.txt");
        std::fs::write(&path, "abc").expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "UTF-16 LE".to_string(),
        )));
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReopenAs("Windows-1252".to_string())),
        );
        assert_eq!(shell.status().encoding, "UTF-16 LE");
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn reopening_asks_before_it_loses_a_text_that_was_kept() {
        // Regression (#404): the text was gone, and it was nowhere else.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "theirs").expect("change the file");
        update_and_finish(&mut shell, watched(&path));
        let _ = shell.update(keep(&shell));
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReopenAs("Windows-1252".to_string())),
        );
        assert_eq!(shell.core.active_doc().content(), "hello");
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn reopening_asks_while_the_app_asks_about_overwriting_the_file() {
        // Regression (#575): the loaded text, which the user has just wanted to save, was
        // replaced without a word.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(reload_result(id, "/tmp/note.txt", "other", false));
        assert_eq!(shell.asks_to_load().len(), 1);
        assert_eq!(shell.core.active_doc().content(), "hello");
    }

    #[test]
    fn reopening_does_not_ask_if_the_file_still_has_the_text_that_a_save_asks_about() {
        // Its unreadable bytes are why the save asks, and why the user picks an encoding.
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        let _ = shell.update(reload_result(id, "/tmp/old.txt", "all of it", false));
        assert!(shell.questions.is_empty());
        assert_eq!(shell.core.active_doc().content(), "all of it");
    }

    #[test]
    fn a_refused_reopening_does_not_ask_and_keeps_the_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let reopen = Message::Core(core::Message::ReopenAs("UTF-8".to_string()));
        update_and_finish(&mut shell, reopen.clone());
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error().is_some(), "the refusal is shown");
        assert_eq!(shell.core.active_doc().content(), "mine café");

        // The bytes fit, but not any more when the user says yes.
        std::fs::write(&path, "café").expect("change the file");
        let _ = shell.update(Message::DismissError);
        update_and_finish(&mut shell, reopen);
        assert!(shell.error().is_none());
        std::fs::write(&path, b"caf\xe9").expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.error().is_some(), "the refusal is shown");
        assert_eq!(shell.core.active_doc().content(), "mine café");
    }

    #[test]
    fn reopening_a_large_file_with_unsaved_changes_asks_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grown.txt");
        let mut shell = edited_file(&path, b"small");
        std::fs::write(&path, long_line("a")).expect("change the file");
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReopenAs("UTF-8".to_string())),
        );
        assert_eq!(queued(&shell), [path.as_path()]);
        assert!(
            shell.asks_to_load()[0].large.is_some(),
            "it says that the file is large"
        );
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "nothing asks again");
        assert_eq!(shell.core.active_doc().char_count(), long_line("a").len());
    }

    #[test]
    fn the_question_about_unsaved_changes_comes_before_those_about_large_files() {
        // The user has just picked the encoding, so the answer to that cannot wait.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let _ = shell.update(file_read("/tmp/many.log", read_as(many_lines())));
        // The second pick takes the place of the first.
        for encoding in ["ISO-8859-2", "ISO-8859-15"] {
            update_and_finish(
                &mut shell,
                Message::Core(core::Message::ReopenAs(encoding.to_string())),
            );
            assert_eq!(queued(&shell), [&path, Path::new("/tmp/many.log")]);
        }
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert_eq!(shell.status().encoding, "ISO-8859-15");
        assert_eq!(queued(&shell), [Path::new("/tmp/many.log")]);
    }

    // ---- Overwriting a file (#51, #218) ----

    #[test]
    fn saving_over_a_changed_file_shows_the_overwrite_bar_and_cancel_closes_it() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        // The user has unsaved edits, and then the file changes on disk.
        let _ = shell.update(Message::Edit(paste(" world")));
        assert!(shell.core.active_doc().dirty());
        checked(&mut shell, id, Some(changed_meta()));
        // Ctrl+S now asks before it writes over the newer file.
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(
            shell.asks_to_overwrite().is_some(),
            "the file has changed, so the save shows the overwrite bar and writes nothing"
        );
        assert!(!offers_reload(&shell), "one card about the file is enough");
        // Cancel does not write. The text and the file stay as they are.
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        assert!(shell.asks_to_overwrite().is_none());
        assert!(offers_reload(&shell));
        assert!(
            shell.core.active_doc().dirty(),
            "the buffer keeps its unsaved edits"
        );
    }

    #[test]
    fn a_save_of_an_unchanged_file_never_shows_the_overwrite_bar() {
        // A save must not ask anything if the file has not changed on disk.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(
            shell.asks_to_overwrite().is_none(),
            "a normal save writes straight through"
        );
    }

    /// The write of document `id` is done, and it was this `text`.
    fn written_as(shell: &mut Shell, id: TabId, text: &str) {
        let _ = shell.update(file_saved(id, path_of(shell, id), text, Ok(changed_meta())));
    }

    #[test]
    fn the_question_about_quitting_counts_again_when_a_save_ends() {
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "hello");
            let _ = shell.update(Message::Edit(paste("!")));
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            id
        });
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert_eq!(shell.asks_to_quit(), Some(vec![first, second]));
        written(&mut shell, first);
        assert_eq!(shell.asks_to_quit(), Some(vec![second]));
        written(&mut shell, second);
        assert_eq!(shell.asks_to_quit(), None);
    }

    #[test]
    fn an_answer_to_a_question_that_is_gone_does_nothing() {
        // iced may handle a finished write before a click on the bar as it was drawn
        // before that write. The bar is then about the next file.
        let (mut shell, _) = Shell::new();
        let first = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        let second = open_edited_and_changed(&mut shell, "/tmp/second.txt");
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        written(&mut shell, first);
        assert_eq!(overwrite_question(&shell), Some(second));
        let task = shell.update(Message::OverwriteChoiceMade {
            id: first,
            path: path_of(&shell, first),
            choice: OverwriteChoice::Overwrite,
        });
        assert_eq!(task.units(), 0, "nothing is written");
        assert_eq!(overwrite_question(&shell), Some(second));
    }

    #[test]
    fn a_late_click_leaves_the_question_of_another_tab_about_the_same_file() {
        let (mut shell, path, _dir) = open_a_real_file();
        let first = shell.core.active_doc().id;
        let (second, saved) = save_new_tab_as(&mut shell, &path, "second");
        deliver(&mut shell, saved);
        for id in [first, second] {
            checked(&mut shell, id, Some(changed_meta()));
        }
        for index in [1, 0] {
            let _ = shell.update(Message::TabSelected(index));
            let _ = shell.update(Message::Edit(paste("mine ")));
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
        }
        assert_eq!(overwrite_question(&shell), Some(first));
        let click = overwrite_click(&shell, first, OverwriteChoice::Cancel);
        for _ in 0..2 {
            let _ = shell.update(click.clone());
            assert_eq!(overwrite_question(&shell), Some(second));
        }
    }

    #[test]
    fn the_overwrite_question_goes_away_with_its_tab_and_quitting_goes_on() {
        // Regression (#313): the question stayed, and the app asked about nothing more.
        let close = |shell: &mut Shell, id| {
            let choice = CloseChoice::Discard;
            update_and_finish(shell, Message::CloseChoiceMade { id, choice })
        };
        let (mut shell, _) = Shell::new();
        let first = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        let second = open_edited_and_changed(&mut shell, "/tmp/second.txt");
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        assert_eq!(overwrite_question(&shell), Some(first));
        assert!(!close(&mut shell, first), "the second file is not saved");
        assert_eq!(overwrite_question(&shell), Some(second));
        // What is typed now is asked about after that.
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste("typed later")));
        assert!(!close(&mut shell, second));
        assert_eq!(overwrite_question(&shell), None);
        assert_eq!(shell.asks_to_quit(), Some(vec![shell.core.active_doc().id]));

        // Without another file, the app closes.
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        assert!(close(&mut shell, id));
    }

    #[test]
    fn saving_the_file_that_is_being_asked_about_does_not_call_off_its_close() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        written(&mut shell, id);
        assert!(!is_open(&shell, id));
    }

    #[test]
    fn a_save_of_another_file_that_ends_leaves_the_question_about_overwriting() {
        // Regression (#575): the question went without an answer, the app quit, and the
        // newer text was in neither file.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "old");
        let _ = shell.update(Message::Edit(paste("1")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested)); // slow
        let _ = shell.update(Message::Edit(paste("2")));
        saved(&mut shell, id, "/tmp/b.txt", changed_meta());
        let theirs = DiskMeta {
            hash: 1,
            ..changed_meta()
        };
        checked(&mut shell, id, Some(theirs));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        let _ = shell.update(file_saved(id, "/tmp/a.txt", "1old", Ok(changed_meta())));
        assert_eq!(overwrite_question(&shell), Some(id));
        assert!(shell.core.is_unsaved(id));
    }

    #[test]
    fn cancelling_the_overwrite_question_calls_off_the_close_that_waits_for_it() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        assert_eq!(overwrite_question(&shell), Some(id));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        // A later save is an ordinary one again and closes nothing.
        written(&mut shell, id);
        assert!(is_open(&shell, id));
    }

    #[test]
    fn save_as_in_the_overwrite_question_is_about_the_file_it_names() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        open_file(&mut shell, "/tmp/active.txt", "another tab");
        // Save As in the toolbar is about the active tab, so the question stays.
        let _ = shell.update(Message::SaveAs);
        assert_eq!(overwrite_question(&shell), Some(id));
        // The one in the question asks for a place for the tab it names. There is no such tab
        // here, so there is nothing to ask for, although another tab is active.
        shell.ask(
            Question::Overwrite(PendingOverwrite {
                id: id + 100,
                path: PathBuf::from("/tmp/closed.txt"),
                look: None,
            }),
            false,
        );
        let task = answer_overwrite(&mut shell, OverwriteChoice::SaveAs);
        assert_eq!(task.units(), 0, "no file picker for the active tab");
    }

    #[test]
    fn save_as_in_the_toolbar_takes_the_place_of_the_question_about_its_tab() {
        let (mut shell, _) = Shell::new();
        open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let task = shell.update(Message::SaveAs);
        assert_eq!(task.units(), 1, "the file picker opens");
        assert_eq!(overwrite_question(&shell), None);
    }

    /// Whether the window shows exactly this text somewhere.
    fn shows(shell: &Shell, text: &str) -> bool {
        iced_test::simulator(shell.view()).find(text).is_ok()
    }

    #[test]
    fn a_file_with_unreadable_bytes_says_so_and_asks_before_a_save() {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        assert!(shows(
            &shell,
            "\u{201c}old.txt\u{201d}: Parts of \u{201c}old.txt\u{201d} could not be read and show as \u{FFFD}. If the \
             encoding is wrong, close this message and choose another one under \
             \u{201c}Reopen as\u{2026}\u{201d}."
        ));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shows(
            &shell,
            "Parts of \u{201c}old.txt\u{201d} could not be read. Overwrite it and lose them?"
        ));
        let task = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        assert_eq!(task.units(), 0, "nothing is written");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        let task = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert_eq!(task.units(), 1, "the file is written");
        // One more save waits for the first one, and its answer holds for both (#353).
        assert_eq!(
            shell
                .update(Message::Core(core::Message::SaveRequested))
                .units(),
            0
        );
        assert_eq!(overwrite_question(&shell), None);
        written(&mut shell, id);
        assert_eq!(
            shell
                .update(Message::Core(core::Message::SaveRequested))
                .units(),
            1,
            "and again"
        );
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn one_question_names_both_reasons_not_to_overwrite_a_file() {
        for kept in [false, true] {
            both_reasons_in_one_question(kept);
        }
    }

    /// `kept` is whether the user answers "Keep mine" before the save.
    fn both_reasons_in_one_question(kept: bool) {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        checked(&mut shell, id, Some(changed_meta()));
        // The message about the bytes does not take the place of this one.
        assert!(shell.error().is_some());
        assert!(shows(&shell, "\u{201c}old.txt\u{201d} changed on disk."));
        if kept {
            let _ = shell.update(keep(&shell));
        }
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shows(
            &shell,
            "\u{201c}old.txt\u{201d} changed on disk, and parts of it could not be read. \
             Overwrite it?"
        ));
        let task = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert_eq!(task.units(), 1, "one answer is enough");
        written(&mut shell, id);
        // Only the change on disk is left when all bytes could be read.
        let _ = shell.update(reload_result(id, "/tmp/old.txt", "ab", true));
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shows(
            &shell,
            "\u{201c}old.txt\u{201d} changed on disk. Overwrite it?"
        ));
    }

    #[test]
    fn reading_a_file_again_takes_back_the_question_about_overwriting_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("old.txt");
        std::fs::write(&path, "all of it").expect("seed the file");
        let path = path.to_str().expect("UTF-8");
        for disk in [true, false] {
            for open in [open_unreadable, open_edited_and_changed] {
                let (mut shell, _) = Shell::new();
                let id = open(&mut shell, path);
                let lossy = shell.core.active_doc().lossy();
                let step = format!("disk = {disk}, lossy = {lossy}");
                let _ = shell.update(Message::Edit(paste("!")));
                let choice = CloseChoice::Save;
                let _ = shell.update(Message::CloseChoiceMade { id, choice });
                assert_eq!(overwrite_question(&shell), Some(id), "{step}");
                // Another file that is read does not matter.
                open_file(&mut shell, "/tmp/other.txt", "other");
                assert_eq!(overwrite_question(&shell), Some(id), "{step}");
                let _ = shell.update(reload_result(id, path, "all of it", disk));
                if !disk {
                    // "Reopen as…" asks first, because of the unsaved changes (#212).
                    assert_eq!(shell.questions.len(), 2, "{step}");
                    let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
                }
                assert!(shell.questions.is_empty(), "{step}");
                // The tab no longer waits for a save to close.
                written(&mut shell, id);
                assert!(is_open(&shell, id), "{step}");
            }
        }
    }

    #[test]
    fn reading_another_file_again_leaves_the_overwrite_question() {
        let (mut shell, _) = Shell::new();
        let other = open_file(&mut shell, "/tmp/other.txt", "other");
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        for disk in [true, false] {
            let _ = shell.update(reload_result(other, "/tmp/other.txt", "other again", disk));
            assert_eq!(overwrite_question(&shell), Some(id), "disk = {disk}");
        }
    }

    #[test]
    fn a_refused_reopen_leaves_the_overwrite_question() {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let strict = core::Decode::Strict(core::FileEncoding::default());
        let _ = shell.update(file_read_again(
            id,
            "/tmp/old.txt",
            strict,
            read_as(b"a\xFFb"),
        ));
        assert!(shell.error().is_some());
        assert_eq!(overwrite_question(&shell), Some(id));
    }

    #[test]
    fn the_overwrite_question_says_what_is_true_of_its_own_file_and_not_of_the_active_tab() {
        let (mut shell, _) = Shell::new();
        open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        open_file(&mut shell, "/tmp/active.txt", "another tab");
        assert!(shows(
            &shell,
            "Parts of \u{201c}old.txt\u{201d} could not be read. Overwrite it and lose them?"
        ));
    }

    #[test]
    fn a_finished_save_takes_back_the_question_of_a_second_save() {
        // Ctrl+S comes while the file picker of `Save As` is still open, and then the user
        // picks the same file there. The question must not stay and say that another
        // program has changed it.
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/old.txt");
        let other = open_file(&mut shell, "/tmp/other.txt", "other");
        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::SaveAs);
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let path = Some(PathBuf::from("/tmp/old.txt"));
        let _ = shell.update(Message::SavePicked { id, path });
        assert_eq!(overwrite_question(&shell), Some(id));
        // The save of another file has nothing to do with it.
        let _ = shell.update(Message::TabSelected(1));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        written(&mut shell, other);
        assert_eq!(overwrite_question(&shell), Some(id));
        written(&mut shell, id);
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn the_overwrite_question_names_the_folder_if_two_open_files_have_the_same_name() {
        // The steps of #314.
        let (mut shell, _) = Shell::new();
        for path in ["/tmp/x/notes.txt", "/tmp/y/notes.txt", "/tmp/y/other.txt"] {
            open_edited_and_changed(&mut shell, path);
        }
        for (tab, question) in [
            (
                0,
                "\u{201c}notes.txt\u{201d} in /tmp/x changed on disk. Overwrite it?",
            ),
            (
                1,
                "\u{201c}notes.txt\u{201d} in /tmp/y changed on disk. Overwrite it?",
            ),
            (
                2,
                "\u{201c}other.txt\u{201d} changed on disk. Overwrite it?",
            ),
        ] {
            let _ = shell.update(Message::TabSelected(tab));
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            assert!(shows(&shell, question), "{question}");
        }
    }

    #[test]
    fn every_form_of_the_overwrite_question_can_name_the_folder() {
        let (mut shell, _) = Shell::new();
        open_unreadable(&mut shell, "/tmp/x/old.txt");
        open_unreadable(&mut shell, "/tmp/y/old.txt");
        let _ = shell.update(Message::DismissError);
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shows(
            &shell,
            "Parts of \u{201c}old.txt\u{201d} in /tmp/y could not be read. Overwrite it and lose them?"
        ));
    }

    #[test]
    fn the_bar_speaks_of_the_file_that_overwrite_writes() {
        // The tab's own file has bytes that could not be read, and the question is about
        // the one that it is on its way to (#538).
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let pick = |shell: &mut Shell, id, path: &str| {
            let path = Some(PathBuf::from(path));
            let _ = shell.update(onto_an_open_file(Message::SavePicked { id, path }));
        };
        pick(&mut shell, id, "/tmp/new.txt");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste("second")));
        let other = shell.core.active_doc().id;
        pick(&mut shell, other, "/tmp/new.txt");
        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shows(
            &shell,
            "Another tab is saving \u{201c}new.txt\u{201d}. Overwrite it?"
        ));
        // The first save fails, so the tab keeps its own file. The second one is written.
        let failed = Err(NotSaved::Failed("disk full".into()));
        let _ = shell.update(file_saved(id, "/tmp/new.txt", "", failed));
        let _ = shell.update(Message::DismissError);
        let done = file_saved(other, "/tmp/new.txt", "second", Ok(changed_meta()));
        let _ = shell.update(done);
        assert_eq!(path_of(&shell, id), Path::new("/tmp/old.txt"));
        assert!(shows(
            &shell,
            "\u{201c}new.txt\u{201d} changed on disk. Overwrite it?"
        ));
    }

    #[test]
    fn the_overwrite_bar_says_when_another_tab_is_just_saving_the_file() {
        // The steps of #627. Nobody has opened the file, and nothing is in it yet.
        let (mut shell, _) = Shell::new();
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("first")));
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let second = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("second")));
        for id in [first, second] {
            let path = Some(PathBuf::from("/tmp/new.txt"));
            let _ = shell.update(onto_an_open_file(Message::SavePicked { id, path }));
        }
        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let is_saving = "Another tab is saving \u{201c}new.txt\u{201d}. Overwrite it?";
        assert!(shows(&shell, is_saving));
        let done = |id, text: &str| file_saved(id, "/tmp/new.txt", text, Ok(changed_meta()));
        let _ = shell.update(done(first, "first"));
        assert!(shows(&shell, is_saving), "its own save is not the last one");
        let _ = shell.update(done(second, "second"));
        assert!(shows(
            &shell,
            "\u{201c}new.txt\u{201d} changed on disk. Overwrite it?"
        ));
    }

    #[test]
    fn another_save_does_not_hide_what_overwrite_would_lose() {
        // If the other save fails, "Overwrite" writes over what is in the file now.
        let lossy = open_unreadable;
        let changed = open_edited_and_changed;
        let both = |shell: &mut Shell, path: &str| {
            let id = open_unreadable(shell, path);
            checked(shell, id, Some(changed_meta()));
            id
        };
        type Open<'a> = &'a dyn Fn(&mut Shell, &str) -> TabId;
        let ways: [(Open, &str); 3] = [
            (
                &lossy,
                "Parts of \u{201c}old.txt\u{201d} could not be read. Overwrite it and lose them?",
            ),
            (
                &changed,
                "\u{201c}old.txt\u{201d} changed on disk. Overwrite it?",
            ),
            (
                &both,
                "\u{201c}old.txt\u{201d} changed on disk, and parts of it could not be read. \
                 Overwrite it?",
            ),
        ];
        for (open, says) in ways {
            let (mut shell, _) = Shell::new();
            let id = open(&mut shell, "/tmp/old.txt");
            let _ = shell.update(Message::Core(core::Message::NewTab));
            let _ = shell.update(Message::Edit(paste("other")));
            let other = shell.core.active_doc().id;
            let path = Some(PathBuf::from("/tmp/old.txt"));
            let _ = shell.update(onto_an_open_file(Message::SavePicked { id: other, path }));
            assert!(shell.core.another_tab_saves(id, Path::new("/tmp/old.txt")));
            let _ = shell.update(Message::TabSelected(0));
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            assert_eq!(overwrite_question(&shell), Some(id), "{says}");
            assert!(shows(&shell, says), "{says}");
        }
    }

    #[test]
    fn a_finished_save_as_takes_back_the_question_about_the_old_file() {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::SaveAs);
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let path = Some(PathBuf::from("/tmp/new.txt"));
        let _ = shell.update(Message::SavePicked { id, path });
        assert_eq!(overwrite_question(&shell), Some(id));
        saved(&mut shell, id, "/tmp/new.txt", changed_meta());
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn a_close_or_quit_goes_on_when_a_finished_save_takes_back_its_question() {
        use iced_test::futures::futures::executor::block_on_stream;
        // The user closes the tab or quits while the file picker of `Save As` is open, is
        // asked about overwriting, and then picks another file. Without newer text the tab
        // closes when the write is done. With newer text the app asks about that.
        for quit in [false, true] {
            for newer in [false, true] {
                let (mut shell, _) = Shell::new();
                let id = open_unreadable(&mut shell, "/tmp/old.txt");
                let _ = shell.update(Message::Edit(paste("first ")));
                let content = shell.core.active_doc().content().to_string();
                let _ = shell.update(Message::SaveAs);
                let _ = shell.update(if quit {
                    Message::QuitChoiceMade(QuitChoice::SaveAll)
                } else {
                    let choice = CloseChoice::Save;
                    Message::CloseChoiceMade { id, choice }
                });
                let path = Some(PathBuf::from("/tmp/new.txt"));
                let _ = shell.update(Message::SavePicked { id, path });
                if newer {
                    let _ = shell.update(Message::Edit(paste("second ")));
                }
                assert_eq!(overwrite_question(&shell), Some(id));
                let task = shell.update(Message::Saved {
                    id,
                    path: PathBuf::from("/tmp/new.txt"),
                    content: content.into(),
                    encoding: shell.core.active_doc().encoding,
                    result: Ok(changed_meta()),
                });
                let step = format!("quit = {quit}, newer = {newer}");
                assert_eq!(overwrite_question(&shell), None, "{step}");
                assert_eq!(shell.asks_to_quit().is_some(), quit && newer, "{step}");
                assert_eq!(shell.asks_to_close().is_some(), !quit && newer, "{step}");
                assert_eq!(is_open(&shell, id), quit || newer, "{step}");
                // Quitting closes the window before anything else happens.
                let actions = iced_test::runtime::task::into_stream(task).expect("a task");
                let first = block_on_stream(actions).next();
                let closes = matches!(first, Some(iced_test::runtime::Action::Window(_)));
                assert_eq!(closes, quit && !newer, "{step}");
            }
        }
    }

    /// The user types `text` in a new tab and picks `path` for it. Returns the tab, and
    /// what the app hears of the write, if it has not to wait.
    fn save_new_tab_as(shell: &mut Shell, path: &Path, text: &str) -> (TabId, Vec<Message>) {
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste(text)));
        let id = shell.core.active_doc().id;
        let path = Some(path.to_path_buf());
        let picked = onto_an_open_file(Message::SavePicked { id, path });
        (id, finish(shell.update(picked)))
    }

    /// The app hears of `running`, and of all that follows from it.
    fn hear_all(shell: &mut Shell, mut running: Vec<Message>) {
        while let Some(message) = running.pop() {
            running.extend(finish(shell.update(message)));
        }
    }

    /// The saves in `running` were not done after all, and left no file.
    fn fail(mut running: Vec<Message>) -> Vec<Message> {
        for message in &mut running {
            if let Message::Saved { path, result, .. } = message {
                let _ = std::fs::remove_file(path);
                *result = Err(NotSaved::Failed("disk full".into()));
            }
        }
        running
    }

    /// While the save `running` of the tab at `index` to `path` has not been heard of, a new
    /// tab saves there too, and Ctrl+S in the first one asks. Returns the look at the file.
    fn ask_behind_a_second_tab(shell: &mut Shell, index: usize, path: &Path) -> Vec<Message> {
        let (_, waiting) = save_new_tab_as(shell, path, "second");
        assert!(waiting.is_empty(), "it waits for the first one");
        let _ = shell.update(Message::TabSelected(index));
        let id = shell.core.active_doc().id;
        let look = finish(shell.update(Message::Core(core::Message::SaveRequested)));
        assert_eq!(overwrite_question(shell), Some(id));
        look
    }

    #[test]
    fn overwrite_asked_while_save_as_is_running_is_about_the_new_file() {
        // Regression (#609): the question took the tab's file, and a new tab has none while its
        // "Save As" is running. So nobody looked at the new file, and "Overwrite" wrote over
        // what another program had put there since the question came up.
        let (mut shell, _, dir) = open_a_real_file();
        let path = dir.path().join("b.txt");
        let (first, running) = save_new_tab_as(&mut shell, &path, "one");
        let look = ask_behind_a_second_tab(&mut shell, 1, &path);
        deliver(&mut shell, look);
        hear_all(&mut shell, running); // both saves end
        // As long as the first text, so that the app reads it when the watch reports it (#309).
        write_with_time(&path, "two", std::time::UNIX_EPOCH);
        check_file(&mut shell, &path);
        let written = finish(answer_overwrite(&mut shell, OverwriteChoice::Overwrite));
        hear_all(&mut shell, written);
        assert_eq!(std::fs::read_to_string(&path).expect("b.txt"), "two");
        assert_eq!(overwrite_question(&shell), Some(first), "it asks again");
    }

    #[test]
    fn overwrite_writes_the_file_of_the_question_and_not_the_one_the_tab_has() {
        // The tab's own file is not the one in the question, because its "Save As" has not
        // been heard of yet (#538).
        let (mut shell, _, dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let old = path_of(&shell, id);
        let before = std::fs::read_to_string(&old).expect("the old file");
        let path = dir.path().join("b.txt");
        let _ = shell.update(Message::Edit(paste("mine ")));
        let text = shell.core.active_doc().content().to_string();
        let picked = Some(path.clone());
        let mut running =
            finish(shell.update(onto_an_open_file(Message::SavePicked { id, path: picked })));
        let look = ask_behind_a_second_tab(&mut shell, 0, &path);
        deliver(&mut shell, look);
        running.extend(finish(answer_overwrite(
            &mut shell,
            OverwriteChoice::Overwrite,
        )));
        hear_all(&mut shell, running);
        assert_eq!(std::fs::read_to_string(&old).expect("the old file"), before);
        assert_eq!(std::fs::read_to_string(&path).expect("b.txt"), text);
    }

    #[test]
    fn a_click_on_the_question_about_another_file_of_the_tab_does_nothing() {
        // Regression (#609): the answer named only the tab, so a click on the question about
        // `b.txt` answered the one about `a.txt` that had just taken its place, and wrote over
        // another program's text.
        let (mut shell, a, dir) = open_a_real_file();
        let b = dir.path().join("b.txt");
        let _ = shell.update(Message::Edit(paste("mine ")));
        let id = shell.core.active_doc().id;
        let picked = Some(b.clone());
        let mut running =
            finish(shell.update(onto_an_open_file(Message::SavePicked { id, path: picked })));
        let look = ask_behind_a_second_tab(&mut shell, 0, &b);
        deliver(&mut shell, look);
        // The "Save As" fails after all, and the question about b.txt stays.
        running = fail(running);
        hear_all(&mut shell, running);
        let click = overwrite_click(&shell, id, OverwriteChoice::Overwrite);
        write_with_time(&a, "theirs", std::time::UNIX_EPOCH);
        let _ = shell.update(Message::TabSelected(0));
        // The save finds the other text, and the question about a.txt takes the old one's place.
        let held_back = finish(shell.update(Message::Core(core::Message::SaveRequested)));
        let mut late: Vec<_> = held_back
            .into_iter()
            .flat_map(|message| finish(shell.update(message)))
            .collect();
        assert_eq!(overwrite_question(&shell), Some(id));
        late.extend(finish(shell.update(click)));
        hear_all(&mut shell, late);
        assert_eq!(std::fs::read_to_string(&a).expect("a.txt"), "theirs");
        let is_about_a = |q: &Question| matches!(q, Question::Overwrite(save) if save.path == a);
        assert!(shell.questions.iter().any(is_about_a), "it is not answered");
    }

    #[test]
    fn overwrite_asks_again_about_another_file_that_has_changed_since_the_question() {
        // The question is about b.txt, and the tab is at its own file again, because the
        // "Save As" has failed (#538). All that the app knows of b.txt is how it looked.
        let (mut shell, _, dir) = open_a_real_file();
        let b = dir.path().join("b.txt");
        let _ = shell.update(Message::Edit(paste("mine ")));
        let id = shell.core.active_doc().id;
        let picked = Some(b.clone());
        let running =
            finish(shell.update(onto_an_open_file(Message::SavePicked { id, path: picked })));
        let look = ask_behind_a_second_tab(&mut shell, 0, &b);
        deliver(&mut shell, look);
        hear_all(&mut shell, fail(running)); // the second tab writes b.txt
        write_with_time(&b, "theirs", std::time::UNIX_EPOCH);
        let written = finish(answer_overwrite(&mut shell, OverwriteChoice::Overwrite));
        hear_all(&mut shell, written);
        assert_eq!(std::fs::read_to_string(&b).expect("b.txt"), "theirs");
        // The app asks once more, and does not only report an error (#628).
        assert_eq!(
            (overwrite_question(&shell), &shell.error()),
            (Some(id), &None)
        );
    }

    #[test]
    fn overwrite_asks_again_about_another_file_that_the_app_has_not_looked_at() {
        // Both saves fail, and the look at b.txt has not come back (#538). The click comes
        // before or after the second one fails, and another program writes b.txt.
        for clicks_early in [false, true] {
            let (mut shell, _, dir) = open_a_real_file();
            let b = dir.path().join("b.txt");
            let _ = shell.update(Message::Edit(paste("mine ")));
            let text = shell.core.active_doc().content().to_string();
            let id = shell.core.active_doc().id;
            let picked = Some(b.clone());
            let running =
                finish(shell.update(onto_an_open_file(Message::SavePicked { id, path: picked })));
            let (_, waiting) = save_new_tab_as(&mut shell, &b, "second");
            assert!(waiting.is_empty());
            let _ = shell.update(Message::TabSelected(0));
            let _late = finish(shell.update(Message::Core(core::Message::SaveRequested)));
            let second = fail(running).into_iter();
            let second: Vec<_> = second
                .flat_map(|message| finish(shell.update(message)))
                .collect();
            let mut click = || finish(answer_overwrite(&mut shell, OverwriteChoice::Overwrite));
            let early = clicks_early.then(&mut click);
            let second = fail(second);
            write_with_time(&b, "theirs", std::time::UNIX_EPOCH);
            let look = early.unwrap_or_else(click);
            hear_all(&mut shell, second);
            hear_all(&mut shell, look);
            assert_eq!(std::fs::read_to_string(&b).expect("b.txt"), "theirs");
            assert_eq!(overwrite_question(&shell), Some(id), "it asks again");
            if clicks_early {
                continue; // that look is older than the text of the other program (#628)
            }
            let written = finish(answer_overwrite(&mut shell, OverwriteChoice::Overwrite));
            hear_all(&mut shell, written);
            assert_eq!(std::fs::read_to_string(&b).expect("b.txt"), text);
        }
    }

    #[test]
    fn overwrite_after_only_the_apps_own_saves_asks_once_for_a_tab_with_a_file() {
        // The tab has another file while its "Save As" is running (#609). A question about
        // that one did not learn what the app itself then wrote to the new file.
        let (mut shell, _, dir) = open_a_real_file();
        let path = dir.path().join("b.txt");
        let _ = shell.update(Message::Edit(paste("mine ")));
        let id = shell.core.active_doc().id;
        let picked = Some(path.clone());
        let running =
            finish(shell.update(onto_an_open_file(Message::SavePicked { id, path: picked })));
        let look = ask_behind_a_second_tab(&mut shell, 0, &path);
        deliver(&mut shell, look);
        hear_all(&mut shell, running);
        let written = finish(answer_overwrite(&mut shell, OverwriteChoice::Overwrite));
        hear_all(&mut shell, written);
        assert_eq!(overwrite_question(&shell), None, "it does not ask again");
        assert_eq!(std::fs::read_to_string(&path).expect("b.txt"), "mine hello");
    }

    #[test]
    fn a_question_about_the_old_file_makes_way_for_one_about_the_new_file() {
        // The app asks about a.txt while the picker of "Save As" is still open, and then
        // about b.txt, which was picked. The first question stayed and took the answer (#609).
        // With the look at its file it asked once more than needed. Without it, "Overwrite"
        // wrote over what another program had put in b.txt.
        for other_writes in [false, true] {
            let (mut shell, a, dir) = open_a_real_file();
            let path = dir.path().join("b.txt");
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine ")));
            let _ = shell.update(Message::SaveAs); // the picker is open from here on
            write_with_time(&a, "changed", std::time::UNIX_EPOCH);
            check_file(&mut shell, &a);
            let look = finish(shell.update(Message::Core(core::Message::SaveRequested)));
            assert_eq!(overwrite_question(&shell), Some(id));
            if !other_writes {
                deliver(&mut shell, look); // else the drive has not answered yet
            }
            let picked = Some(path.clone());
            let running =
                finish(shell.update(onto_an_open_file(Message::SavePicked { id, path: picked })));
            let look = ask_behind_a_second_tab(&mut shell, 0, &path);
            deliver(&mut shell, look);
            hear_all(&mut shell, running);
            if other_writes {
                // As long as the text of the first save, so that the app reads it (#309).
                write_with_time(&path, "their hello", std::time::UNIX_EPOCH);
                check_file(&mut shell, &path);
            }
            let written = finish(answer_overwrite(&mut shell, OverwriteChoice::Overwrite));
            hear_all(&mut shell, written);
            let (text, asked) = if other_writes {
                ("their hello", Some(id))
            } else {
                ("mine hello", None)
            };
            assert_eq!(std::fs::read_to_string(&path).expect("b.txt"), text);
            assert_eq!(
                overwrite_question(&shell),
                asked,
                "other_writes: {other_writes}"
            );
        }
    }

    #[test]
    fn overwrite_is_about_the_file_as_it_was_when_the_question_came_up() {
        for (grows_again, is_reported) in [(false, false), (true, false), (true, true)] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let choice = OverwriteChoice::Overwrite;
            let overwrite = || Message::OverwriteChoiceMade {
                id,
                path: path.clone(),
                choice,
            };
            let _ = shell.update(Message::Edit(paste("mine, ")));
            // A log grows, and the app does not read it again for each new line (#309). After
            // "Keep mine", one question is enough all the same.
            std::fs::write(&path, "line 1, line 2").expect("change the file");
            check_file(&mut shell, &path);
            let _ = shell.update(keep(&shell));
            std::fs::write(&path, "line 1, line 2, line 3").expect("change the file");
            update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
            assert_eq!(overwrite_question(&shell), Some(id));
            if grows_again {
                // That happens while the user thinks about the answer.
                let longer = "line 1, line 2, line 3, line 4";
                std::fs::write(&path, longer).expect("change the file");
                if is_reported {
                    update_and_finish(&mut shell, watched(&path));
                }
                update_and_finish(&mut shell, overwrite());
                assert_eq!(overwrite_question(&shell), Some(id), "a new version");
                assert_eq!(text_in(&path).as_deref(), Some(longer));
            }
            update_and_finish(&mut shell, overwrite());
            assert_eq!(overwrite_question(&shell), None);
            assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
        }
    }

    #[test]
    fn the_question_about_quitting_counts_a_text_that_comes_back() {
        let (mut shell, path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let save = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste("another text")));
        let _ = shell.update(close_tab(&shell, 0));
        let choice = CloseChoice::Discard;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert_eq!(shell.asks_to_quit().as_ref().map(Vec::len), Some(1));
        // The save ends while the user thinks about the answer.
        std::fs::write(&path, "their text").expect("change the file");
        for message in finish(save) {
            update_and_finish(&mut shell, message);
        }
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.asks_to_quit(), Some(shell.core.unsaved()));
        assert_eq!(shell.core.unsaved().len(), 2);
    }

    #[test]
    fn the_question_about_quitting_never_speaks_of_no_document() {
        let (mut shell, _path, _dir) = open_a_real_file();
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let save = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert!(shell.asks_to_quit().is_some());
        // The save works while the question is open, and nothing is unsaved any more.
        for message in finish(save) {
            update_and_finish(&mut shell, message);
        }
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.asks_to_quit(), None);
    }

    #[test]
    fn a_tab_asks_once_about_the_save_of_another_tab() {
        // The question is open when that save ends, or waits behind another one.
        for waits in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let first = shell.core.active_doc().id;
            let _ = shell.update(Message::Core(core::Message::NewTab));
            let _ = shell.update(Message::Edit(paste("a second tab")));
            let id = shell.core.active_doc().id;
            let picked = Some(path.clone());
            update_and_finish(
                &mut shell,
                onto_an_open_file(Message::SavePicked { id, path: picked }),
            );
            // It saves once more, and the first tab asks before that is done.
            let _ = shell.update(Message::Edit(paste("!")));
            let slow = shell.update(Message::Core(core::Message::SaveRequested));
            let _ = shell.update(Message::TabSelected(0));
            update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
            assert_eq!(overwrite_question(&shell), Some(first));
            if waits {
                let _ = shell.update(file_read("/tmp/a.log", read_as(many_lines())));
            }
            let ended = finish(slow);
            assert_eq!(text_in(&path).as_deref(), Some("a second tab!"));
            deliver(&mut shell, ended);
            if waits {
                let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
            }
            let (id, choice) = (first, OverwriteChoice::Overwrite);
            let click = overwrite_click(&shell, id, choice);
            update_and_finish(&mut shell, click);
            assert_eq!(overwrite_question(&shell), None);
            assert_eq!(text_in(&path).as_deref(), Some("hello"));
        }
    }

    #[test]
    fn a_question_that_waits_is_about_the_file_as_it_was_when_it_came_up() {
        for changes_again in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            std::fs::write(&path, "their text").expect("change the file");
            check_file(&mut shell, &path);
            // Nobody has reported this version yet.
            std::fs::write(&path, "their newer text").expect("change the file");
            // Another question comes before the app has looked at the file.
            let look = shell.update(Message::Core(core::Message::SaveRequested));
            let _ = shell.update(file_read("/tmp/a.log", read_as(many_lines())));
            let look = finish(look);
            deliver(&mut shell, look);
            if changes_again {
                std::fs::write(&path, "their newest text").expect("change the file");
            }
            let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
            let choice = OverwriteChoice::Overwrite;
            let click = overwrite_click(&shell, id, choice);
            update_and_finish(&mut shell, click);
            let (question, text) = match changes_again {
                true => (Some(id), "their newest text"),
                false => (None, "mine, hello"),
            };
            assert_eq!(overwrite_question(&shell), question);
            assert_eq!(text_in(&path).as_deref(), Some(text));
        }
    }

    #[test]
    fn save_all_asks_again_if_the_file_changes_while_its_question_is_open() {
        // The other file is written, or the save finds that it has changed too.
        for other_has_changed in [false, true] {
            let (mut shell, path, dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            std::fs::write(&path, "their text").expect("change the file");
            update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
            let other = dir.path().join("b.txt");
            std::fs::write(&other, "other").expect("make another file");
            drop_file(&mut shell, &other);
            let _ = shell.update(Message::Edit(paste("an")));
            if other_has_changed {
                std::fs::write(&other, "their other text").expect("change the file");
            }
            let slow = finish(shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll)));
            // The user reads this question, and nothing on the screen changes from now on.
            assert_eq!(overwrite_question(&shell), Some(id));
            std::fs::write(&path, "their newer text").expect("change the file");
            // Now "Save all" comes to the file and asks the same.
            for message in slow {
                update_and_finish(&mut shell, message);
            }
            assert_eq!(overwrite_question(&shell), Some(id));
            let choice = OverwriteChoice::Overwrite;
            let overwrite = overwrite_click(&shell, id, choice);
            assert!(!update_and_finish(&mut shell, overwrite.clone()));
            assert_eq!(text_in(&path).as_deref(), Some("their newer text"));
            assert_eq!(overwrite_question(&shell), Some(id), "a new version");
            let closes = update_and_finish(&mut shell, overwrite);
            assert_eq!(closes, !other_has_changed);
            assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
        }
    }

    #[test]
    fn the_question_about_closing_a_tab_has_the_name_that_the_tab_has_now() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/old.txt", "text");
        let _ = shell.update(Message::Edit(paste("1 ")));
        let _ = shell.update(Message::Core(core::Message::TabClosed(id)));
        let path = Some("/tmp/new.txt".into());
        let _ = shell.update(Message::SavePicked { id, path });
        // Something is typed before the file is written.
        let _ = shell.update(Message::Edit(paste("2 ")));
        saved(&mut shell, id, "/tmp/new.txt", changed_meta());
        assert_eq!(shell.asks_to_close(), Some(id));
        let says = "\u{201c}new.txt\u{201d} has unsaved edits.";
        assert!(iced_test::simulator(shell.view()).find(says).is_ok());
    }

    #[test]
    fn a_save_of_another_file_does_not_touch_an_open_question() {
        let (mut shell, path, dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("mine, ")));
        std::fs::write(&path, "their text").expect("change the file");
        let other = dir.path().join("b.txt");
        std::fs::write(&other, "other").expect("make another file");
        open_file(&mut shell, other.to_str().expect("a UTF-8 path"), "other");
        let _ = shell.update(Message::Edit(paste("an")));
        let slow = finish(shell.update(Message::Core(core::Message::SaveRequested)));
        let _ = shell.update(Message::TabSelected(0));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        deliver(&mut shell, slow);
        assert_eq!(text_in(&other).as_deref(), Some("another"));
        let choice = OverwriteChoice::Overwrite;
        let click = overwrite_click(&shell, id, choice);
        update_and_finish(&mut shell, click);
        assert_eq!(overwrite_question(&shell), None, "one answer is enough");
        assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
    }

    // ---- One question at a time (#305) ----

    /// The questions that wait for an answer, in short. The window shows the first one.
    fn asked(shell: &Shell) -> Vec<String> {
        let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        let in_short = |question: &Question| match question {
            Question::Close(id) => format!("close {}", shell.title_of(*id)),
            Question::Quit(_) => "quit".to_string(),
            Question::Load(load) if load.file.tab.is_none() => {
                format!("open {}", name(&load.file.path))
            }
            Question::Load(load) if load.large.is_none() => {
                format!("reopen {}", name(&load.file.path))
            }
            Question::Load(load) => format!("load {}", name(&load.file.path)),
            Question::Overwrite(save) => {
                format!("overwrite {}", core::text::basename(&save.path))
            }
        };
        shell.questions.iter().map(in_short).collect()
    }

    fn answers(shell: &mut Shell, by: Answer) {
        let message = answer(shell, by);
        let _ = shell.update(message);
    }

    /// A window with these files, each with an edit and changed by another program.
    fn with_changed_files<const N: usize>(names: [&str; N]) -> (Shell, [TabId; N]) {
        let (mut shell, _) = Shell::new();
        let ids = names.map(|name| open_edited_and_changed(&mut shell, &format!("/tmp/{name}")));
        (shell, ids)
    }

    fn select(shell: &mut Shell, id: TabId) {
        let index = shell.core.docs.iter().position(|doc| doc.id == id);
        let _ = shell.update(Message::TabSelected(index.expect("an open tab")));
    }

    /// `Reopen as…` has read the file of tab `id`.
    fn reopened(shell: &Shell, id: TabId) -> Message {
        reload_result(id, path_of(shell, id).to_str().unwrap(), "text", false)
    }

    fn large(name: &str) -> Message {
        file_read(format!("/tmp/{name}"), read_as(many_lines()))
    }

    /// Tab `id` is closed with `Save`, and nothing asks about its file.
    fn closes_and_saves(shell: &mut Shell, id: TabId) {
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::Core(core::Message::TabClosed(id)));
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
    }

    #[test]
    fn what_the_user_asks_for_comes_first_and_the_open_question_comes_back() {
        let (mut shell, [a, b]) = with_changed_files(["a.txt", "b.txt"]);
        let steps = [
            (
                Message::Core(core::Message::SaveRequested),
                "overwrite b.txt",
            ),
            (Message::Core(core::Message::TabClosed(a)), "close a.txt"),
            (Message::Core(core::Message::QuitRequested), "quit"),
            (large("one.log"), "open one.log"),
            (reopened(&shell, b), "reopen b.txt"),
            (large("two.log"), "open two.log"),
            (Message::Core(core::Message::TabClosed(b)), "close b.txt"),
        ];
        let mut all = vec![];
        for (message, question) in steps {
            let _ = shell.update(message);
            all.insert(0, question);
            assert_eq!(asked(&shell), all);
        }
        // Each question is there once, although the user asks for the same again.
        for (message, question) in [
            (Message::Core(core::Message::QuitRequested), "quit"),
            (large("one.log"), "open one.log"),
        ] {
            let _ = shell.update(message);
            all.retain(|other| *other != question);
            all.insert(0, question);
            assert_eq!(asked(&shell), all);
        }

        // The window shows only the first one.
        let mut ui = iced_test::simulator(shell.view());
        assert!(ui.find("Open anyway").is_ok());
        for button in ["Discard all", "Don’t Save", "Load anyway", "Overwrite"] {
            assert!(ui.find(button).is_err(), "{button}");
        }
        drop(ui);
        while !all.is_empty() {
            answers(&mut shell, Answer::Cancel);
            all.remove(0);
            assert_eq!(asked(&shell), all);
        }
    }

    #[test]
    fn saving_another_changed_file_does_not_cancel_the_first_question() {
        let (mut shell, [first, _]) = with_changed_files(["first.txt", "second.txt"]);
        closes_and_saves(&mut shell, first);
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(
            asked(&shell),
            ["overwrite second.txt", "overwrite first.txt"]
        );
        answers(&mut shell, Answer::Cancel);
        assert_eq!(asked(&shell), ["overwrite first.txt"]);
        answers(&mut shell, Answer::Yes);
        written(&mut shell, first);
        assert!(!is_open(&shell, first), "it still closes");
    }

    #[test]
    fn a_question_that_comes_up_by_itself_waits_for_the_answer_to_the_open_one() {
        // The tab was edited while it was saved for closing.
        let (mut shell, _) = Shell::new();
        let [slow, other] = ["/tmp/slow.txt", "/tmp/other.txt"].map(|path| {
            let id = open_file(&mut shell, path, "text");
            let _ = shell.update(Message::Edit(paste("!")));
            id
        });
        closes_and_saves(&mut shell, slow);
        select(&mut shell, slow);
        let _ = shell.update(Message::Edit(paste("typed later")));
        let _ = shell.update(Message::Core(core::Message::TabClosed(other)));
        written_as(&mut shell, slow, "!text");
        assert_eq!(asked(&shell), ["close other.txt", "close slow.txt"]);
        answers(&mut shell, Answer::No);
        assert_eq!(asked(&shell), ["close slow.txt"]);
        answers(&mut shell, Answer::No);
        assert!(!is_open(&shell, slow) && !is_open(&shell, other));

        // "Save all" goes on with the next changed file, and quitting asks once more.
        let (mut shell, [first, second]) = with_changed_files(["first.txt", "second.txt"]);
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        answers(&mut shell, Answer::Yes);
        answers(&mut shell, Answer::Yes);
        let _ = shell.update(large("large.log"));
        written(&mut shell, first);
        assert_eq!(asked(&shell), ["open large.log", "overwrite second.txt"]);
        answers(&mut shell, Answer::Cancel);
        answers(&mut shell, Answer::Yes);
        select(&mut shell, first);
        let _ = shell.update(Message::Edit(paste("typed later")));
        let _ = shell.update(large("large.log"));
        written(&mut shell, second);
        assert_eq!(asked(&shell), ["open large.log", "quit"]);
        answers(&mut shell, Answer::Cancel);
        assert_eq!(shell.asks_to_quit(), Some(vec![first]));
    }

    /// The question comes from the user's own save, and only later because the file is looked
    /// at right before it is written (ADR-0271).
    #[test]
    fn a_save_that_finds_a_changed_file_asks_at_once() {
        let (mut shell, _) = Shell::new();
        let [a, b] = ["/tmp/a.txt", "/tmp/b.txt"].map(|path| {
            let id = open_file(&mut shell, path, "text");
            let _ = shell.update(Message::Edit(paste("!")));
            id
        });
        let _ = shell.update(Message::Core(core::Message::TabClosed(a)));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(file_saved(
            b,
            path_of(&shell, b),
            "!text",
            Err(NotSaved::Changed(Ok(changed_meta()))),
        ));
        assert_eq!(asked(&shell), ["overwrite b.txt", "close a.txt"]);
    }

    #[test]
    fn a_question_that_comes_up_again_by_itself_stays_where_it_is() {
        let (mut shell, [first, second]) = with_changed_files(["first.txt", "second.txt"]);
        let _ = shell.update(large("large.log"));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        answers(&mut shell, Answer::Yes);
        let all = [
            "overwrite first.txt",
            "overwrite second.txt",
            "open large.log",
        ];
        assert_eq!(asked(&shell), all);
        answers(&mut shell, Answer::Yes);
        // Now "Save all" asks about the second file too.
        written(&mut shell, first);
        assert_eq!(asked(&shell), all[1..]);
        assert!(shell.core.is_unsaved(second));
    }

    #[test]
    fn a_question_that_waits_goes_away_when_it_has_no_point_any_more() {
        type Ends = fn(&mut Shell, TabId);
        let closes: Ends = |shell, id| {
            let _ = shell.update(Message::CloseChoiceMade {
                id,
                choice: CloseChoice::Discard,
            });
        };
        let is_saved: Ends = |shell, id| written(shell, id);
        let is_read: Ends = |shell, id| {
            let path = path_of(shell, id);
            let _ = shell.update(reload_result(id, path.to_str().unwrap(), "new", true));
        };
        for (what, ends, left) in [
            ("its tab is closed", closes, &["open large.log"][..]),
            ("its tab is saved", is_saved, &["open large.log"]),
            ("its file is read again", is_read, &["open large.log"]),
        ] {
            let (mut shell, [id]) = with_changed_files(["a.txt"]);
            for message in [
                Message::Core(core::Message::SaveRequested),
                Message::Core(core::Message::QuitRequested),
                Message::Core(core::Message::TabClosed(id)),
                reopened(&shell, id),
                large("large.log"),
            ] {
                let _ = shell.update(message);
            }
            assert_eq!(asked(&shell).len(), 5);
            ends(&mut shell, id);
            assert_eq!(asked(&shell), left, "{what}");
        }
    }

    #[test]
    fn a_question_about_closing_or_quitting_that_waits_goes_away_with_undo() {
        let (mut shell, [id]) = with_changed_files(["a.txt"]);
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let _ = shell.update(Message::Core(core::Message::TabClosed(id)));
        let _ = shell.update(reopened(&shell, id));
        let _ = shell.update(large("large.log"));
        assert_eq!(asked(&shell).len(), 4);
        select(&mut shell, id);
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(asked(&shell), ["open large.log"]);
    }

    #[test]
    fn undo_takes_no_question_away_while_the_app_asks_about_overwriting() {
        let (mut shell, [id]) = with_changed_files(["a.txt"]);
        for message in [
            Message::Core(core::Message::SaveRequested),
            Message::Core(core::Message::QuitRequested),
            Message::Core(core::Message::TabClosed(id)),
            reopened(&shell, id),
        ] {
            let _ = shell.update(message);
        }
        let all = ["reopen a.txt", "close a.txt", "quit", "overwrite a.txt"];
        assert_eq!(asked(&shell), all);
        select(&mut shell, id);
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(asked(&shell), all);
    }

    #[test]
    fn a_question_about_overwriting_hides_the_message_about_the_file_only_while_it_is_shown() {
        let (mut shell, _) = with_changed_files(["a.txt"]);
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(!shell.announces_disk_change());
        let _ = shell.update(large("large.log"));
        assert_eq!(asked(&shell), ["open large.log", "overwrite a.txt"]);
        assert!(shell.announces_disk_change());
    }

    #[test]
    fn a_question_that_gets_its_turn_closes_an_open_menu() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("text")));
        let id = shell.core.active_doc().id;
        let _ = shell.update(large("large.log"));
        let _ = shell.update(Message::Core(core::Message::TabClosed(id)));
        let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
        // Undo takes the changes back.
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(asked(&shell), ["open large.log"]);
        assert!(shell.context_menu.is_none());

        // The next one can be of the same kind.
        let (mut shell, [first, second]) = with_changed_files(["first.txt", "second.txt"]);
        let _ = shell.update(Message::Core(core::Message::TabClosed(first)));
        let _ = shell.update(Message::Core(core::Message::TabClosed(second)));
        let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(asked(&shell), ["close first.txt"]);
        assert!(shell.context_menu.is_none());
    }

    #[test]
    fn a_file_that_the_user_opens_or_loads_is_asked_about_first() {
        let (mut shell, [a]) = with_changed_files(["a.txt"]);
        for (message, all) in [
            (large("one.log"), &["open one.log"][..]),
            // One after the other, as when several are dropped.
            (large("two.log"), &["open one.log", "open two.log"]),
            (large("one.log"), &["open one.log", "open two.log"]),
            (
                reopened(&shell, a),
                &["reopen a.txt", "open one.log", "open two.log"],
            ),
            (
                large("two.log"),
                &["open two.log", "reopen a.txt", "open one.log"],
            ),
            (
                large("three.log"),
                &[
                    "open two.log",
                    "open three.log",
                    "reopen a.txt",
                    "open one.log",
                ],
            ),
        ] {
            let _ = shell.update(message);
            assert_eq!(asked(&shell), all);
        }
        // Only the large ones are counted as such.
        let says = load_prompt(shell.asks_to_load()[0], false, 2);
        assert!(says.ends_with("2 more large files are waiting."));
        assert!(iced_test::simulator(shell.view()).find(says).is_ok());
    }

    const FILES: [&str; 3] = ["a.txt", "b.txt", "c.txt"];

    /// A window with three files, and what is outside of it in the random test below.
    struct World {
        shell: Shell,
        dir: tempfile::TempDir,
        /// What the app has read and written, but has not heard of yet.
        results: Vec<Message>,
        /// The tabs that the user wants to close, and whether they want to quit. Whatever may
        /// call that off takes it back here.
        closing: HashSet<TabId>,
        quits: bool,
        has_quit: bool,
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("a folder");
            let (mut shell, _) = Shell::new();
            for path in FILES.map(|name| dir.path().join(name)) {
                std::fs::write(&path, "text").expect("a file");
                drop_file(&mut shell, &path);
            }
            World {
                shell,
                dir,
                results: vec![],
                closing: HashSet::new(),
                quits: false,
                has_quit: false,
            }
        }

        /// Something has happened to tab `id` that can call off closing it, and quitting.
        fn may_stay_open(&mut self, id: TabId) {
            self.closing.remove(&id);
            self.quits = false;
        }

        /// Hand `message` to the app. The questions may only change as ADR-0275 says.
        fn send(&mut self, message: Message) -> Result<(), TestCaseError> {
            let sent: String = format!("{message:?}").chars().take(80).collect();
            // The user has not just asked for something that may need an answer.
            let by_itself = matches!(
                message,
                Message::Saved { result: Ok(_), .. }
                    | Message::Edit(_)
                    | Message::Core(core::Message::Undo)
                    | Message::TabSelected(_)
                    | Message::DiskEvent { .. }
                    | Message::DiskChangeObserved { .. }
            );
            let (mut is_answer, mut opened, mut held_back) = (false, None, None);
            // The tab whose file has been read or written.
            let mut tab = None;
            match &message {
                Message::Core(core::Message::TabClosed(id)) => {
                    self.closing.insert(*id);
                }
                Message::CloseChoiceMade { id, choice } => {
                    is_answer = true;
                    if let CloseChoice::Cancel = choice {
                        self.closing.remove(id);
                    }
                }
                Message::Core(core::Message::QuitRequested) => self.quits = true,
                Message::QuitChoiceMade(choice) => {
                    is_answer = true;
                    match choice {
                        QuitChoice::SaveAll => {}
                        QuitChoice::DiscardAll { .. } => self.closing.clear(),
                        QuitChoice::Cancel => self.quits = false,
                    }
                }
                Message::OverwriteChoiceMade { id, choice, .. } => {
                    is_answer = true;
                    if let OverwriteChoice::Cancel = choice {
                        self.may_stay_open(*id);
                    }
                }
                Message::LoadCancelled(_) => is_answer = true,
                Message::LoadConfirmed(_) => {
                    is_answer = true;
                    tab = self.shell.asks_to_load()[0].file.tab;
                    self.closing.retain(|id| Some(*id) != tab);
                    self.quits = false;
                }
                Message::FileRead { file, .. } => {
                    match file.tab {
                        Some(id) => {
                            tab = file.tab;
                            self.closing.remove(&id);
                        }
                        None => {
                            opened = file.path.file_name().map(|name| name.to_owned());
                            // If it has a tab by now, that one stays open (#409).
                            let core = &self.shell.core;
                            if let Some(index) = core.tab_of(&file.path) {
                                self.closing.remove(&core.docs[index].id);
                            }
                        }
                    }
                    self.quits = false;
                }
                Message::FileDropped(_) => {
                    self.closing.clear();
                    self.quits = false;
                }
                Message::Saved { id, result, .. } => match result {
                    Ok(_) => tab = Some(*id),
                    Err(NotSaved::Changed(_)) => held_back = Some(*id),
                    Err(NotSaved::Failed(_) | NotSaved::Partly { .. }) => self.may_stay_open(*id),
                },
                _ => {}
            }
            let title = |id| {
                let doc = self.shell.core.docs.iter().find(|doc| Some(doc.id) == id);
                doc.map(|doc| doc.title().into_owned())
            };
            let of_file = title(tab);

            let before = asked(&self.shell);
            let task = self.shell.update(message);
            let after = asked(&self.shell);
            let core = &self.shell.core;
            let parts = |question: &String| {
                let (kind, name) = question.split_once(' ').unwrap_or((question, ""));
                (kind.to_string(), name.to_string())
            };
            let has_no_point = |question: &String| {
                let (kind, name) = parts(question);
                // Several tabs can be called "Untitled".
                let mut docs = core.docs.iter().filter(|doc| doc.title() == name);
                match kind.as_str() {
                    "quit" => core.unsaved().is_empty(),
                    "close" => !docs.any(|doc| doc.dirty()),
                    "reopen" => !docs.any(|doc| doc.loses_changes_if_read_again()),
                    "load" | "overwrite" => docs.next().is_none(),
                    _ => false,
                }
            };
            for question in &after {
                prop_assert!(!has_no_point(question), "{question} stays after {sent}");
            }
            // Until the answer, the tab needs a question before it closes (#575).
            for question in &self.shell.questions {
                if let Question::Overwrite(save) = question {
                    let id = save.id;
                    let is_covered = core.is_unsaved(id) || core.is_being_saved(id);
                    prop_assert!(is_covered, "{:?} can close after {sent}", save.path);
                }
            }
            // The other way round, no tab waits for a question that is not there. There is no
            // file picker here, which could take the place of one.
            for doc in core.docs.iter().filter(|doc| doc.asks_to_overwrite()) {
                let is_it =
                    |q: &Question| matches!(q, Question::Overwrite(save) if save.id == doc.id);
                let is_asked = self.shell.questions.iter().any(is_it);
                prop_assert!(
                    is_asked,
                    "{} waits for no question after {sent}",
                    doc.title()
                );
            }
            for question in before.iter().filter(|q| !after.contains(q)) {
                if is_answer && *question == before[0] {
                    continue;
                }
                let (kind, name) = parts(question);
                let is_of_file = of_file.as_ref() == Some(&name) && kind != "close";
                let may_go = is_of_file || has_no_point(question);
                prop_assert!(may_go, "{question} is lost after {sent}");
                // Nobody has to answer it any more, so nothing closes because of it.
                match kind.as_str() {
                    "quit" => self.quits = false,
                    "close" => {
                        for doc in core.docs.iter().filter(|doc| doc.title() == name) {
                            self.closing.remove(&doc.id);
                        }
                    }
                    _ => {}
                }
            }

            let is_new = |question: &&String| !before.contains(question);
            let mut expected = before.clone();
            expected.retain(|question| after.contains(question));
            let new = after.iter().find(is_new);
            let opened = opened.map(|name| format!("open {}", name.display()));
            if by_itself {
                expected.extend(after.iter().filter(is_new).cloned());
            } else if let Some(file) = opened.filter(|file| after.contains(file)) {
                // Several files that are opened one after the other keep their order.
                let is_file = |question: &&String| question.starts_with("open");
                let files = expected.iter().take_while(is_file).count();
                if !expected[..files].contains(&file) {
                    expected.retain(|question| *question != file);
                    expected.insert(files, file);
                }
            } else if let Some(wanted) = new.or(after.first()) {
                // It comes first, and can have been there already.
                expected.retain(|question| question != wanted);
                expected.insert(0, wanted.clone());
            }
            prop_assert_eq!(&after, &expected, "after {}", sent);

            if let Some(id) = held_back
                && self.shell.error().is_some()
            {
                self.may_stay_open(id); // there was no tab to ask about any more
            }
            self.run(task);
            // A text whose save has failed can come back in a tab of its own (ADR-0274). The
            // user does not want it. Saving it needs a file picker, which `pickers` in
            // `saving.rs` plays.
            let docs = &self.shell.core.docs;
            if let Some(doc) = docs.iter().find(|doc| doc.path.is_none() && doc.dirty())
                && self.shell.asks_to_close() != Some(doc.id)
            {
                let (id, choice) = (doc.id, CloseChoice::Discard);
                self.send(Message::Core(core::Message::TabClosed(id)))?;
                self.send(Message::CloseChoiceMade { id, choice })?;
            }
            Ok(())
        }

        /// Do what the app has asked for. It hears of the result later. This test has no file
        /// picker (see `pickers` in `saving.rs`), so one must not be asked for.
        fn run(&mut self, task: Task<Message>) {
            let (messages, closes) = outcome(task);
            let picks = |m: &Message| matches!(m, Message::PickerAnswered { .. });
            assert!(!messages.iter().any(picks), "a file picker was asked for");
            self.results.extend(messages);
            self.has_quit |= closes;
        }

        /// One thing that the user, the drives or other programs do.
        fn step(&mut self, n: usize, kind: u8, file: usize) -> Result<(), TestCaseError> {
            let path = self.dir.path().join(FILES[file]);
            let core = &self.shell.core;
            let doc = &core.docs[file.min(core.docs.len() - 1)];
            let (id, active) = (doc.id, core.active_doc());
            let message = match kind {
                0..=3 => Message::TabSelected(file),
                4..=7 if active.path.is_some() => Message::Edit(paste(&format!("{n} "))),
                8 => Message::Core(core::Message::Undo),
                9..=11 if active.path.is_some() => Message::Core(core::Message::SaveRequested),
                12..=14 => {
                    let question = format!("close {}", doc.title());
                    let asks = doc.dirty();
                    self.send(Message::Core(core::Message::TabClosed(id)))?;
                    let is_first = asked(&self.shell).first() == Some(&question);
                    prop_assert!(is_first || !asks, "{} is not asked", question);
                    return Ok(());
                }
                15 | 16 => {
                    let asks = !core.unsaved().is_empty();
                    self.send(Message::Core(core::Message::QuitRequested))?;
                    prop_assert!(self.shell.asks_to_quit().is_some() || !asks);
                    return Ok(());
                }
                17..=22 if !self.shell.questions.is_empty() => {
                    let by = [Answer::Yes, Answer::No, Answer::Cancel];
                    let by = by.into_iter().nth(file).expect("an answer");
                    answer(&self.shell, by)
                }
                23 | 24 => {
                    std::fs::write(&path, format!("other {n}")).expect("a file");
                    return Ok(());
                }
                25 | 26 => watched(&path),
                27..=32 if !self.results.is_empty() => self.results.remove(n % self.results.len()),
                33 => {
                    for result in &mut self.results {
                        if let Message::Saved { result, .. } = result {
                            *result = Err(NotSaved::Failed("disk full".into()));
                        }
                    }
                    return Ok(());
                }
                34 | 35 => large(["one.log", "two.log", "three.log"][file]),
                36 if doc.path.is_some() => {
                    let path = path_of(&self.shell, id);
                    let text = many_lines();
                    reload_result(id, path.to_str().unwrap(), &text, true)
                }
                37 if active.path.is_some() => {
                    Message::Core(core::Message::ReopenAs("UTF-8".into()))
                }
                38 if doc.disk_status.is_announced() => {
                    Message::Core(core::Message::ReloadFromDisk { id })
                }
                39 => Message::FileDropped(path),
                _ => return Ok(()),
            };
            self.send(message)
        }

        /// The user says yes to everything until nothing is left to answer, and every save
        /// works.
        fn finish(&mut self) -> Result<(), TestCaseError> {
            for _ in 0..1000 {
                let next = if self.has_quit {
                    return Ok(());
                } else if !self.shell.questions.is_empty() {
                    answer(&self.shell, Answer::Yes)
                } else if !self.results.is_empty() {
                    self.results.remove(0)
                } else {
                    return Ok(());
                };
                self.send(next)?;
            }
            Err(TestCaseError::fail("it never ends"))
        }
    }

    /// What happens in the random test. Often a question comes up by itself soon while another
    /// one is open.
    fn steps() -> impl Strategy<Value = Vec<(u8, usize)>> {
        let type_in = |file| [(0, file), (4, 0)];
        // `a.txt` is edited while it is saved for closing.
        let closes = [
            &type_in(0)[..],
            &[(12, 0), (17, 0)],
            &type_in(0),
            &type_in(1),
            &[(12, 1)],
        ];
        // `a.txt` and `b.txt` have changed, and "Save all" has asked about the first.
        let changes = |file| [(23, file), (25, file), (27, 0)];
        let saves_all = [
            &type_in(0)[..],
            &changes(0),
            &type_in(1),
            &changes(1),
            &[(15, 0), (17, 0), (17, 0)],
            &type_in(2),
            &[(12, 2)],
        ];
        let start = prop_oneof![
            Just(vec![]),
            Just(closes.concat()),
            Just(saves_all.concat()),
        ];
        let steps = proptest::collection::vec((0u8..40, 0usize..3), 0..60);
        (start, steps).prop_map(|(start, steps)| [start, steps].concat())
    }

    proptest! {
        /// Whatever is asked and answered in any order while files are read and written: no
        /// question goes away without an answer while it has a point, only what the user does
        /// brings another one to the front, and each gets its turn. In the end every tab that
        /// should close is closed, and the app has quit if it should.
        #[test]
        fn every_question_gets_its_turn(steps in steps()) {
            let mut world = World::new();
            for (n, (kind, file)) in steps.into_iter().enumerate() {
                world.step(n, kind, file)?;
                if world.has_quit {
                    return Ok(());
                }
            }
            world.finish()?;
            if world.has_quit {
                return Ok(());
            }
            prop_assert!(!world.quits, "quitting is forgotten");
            prop_assert!(!world.shell.core.closing_waits_for_save(), "something waits");
            let stays = world.closing.iter().find(|id| is_open(&world.shell, **id));
            prop_assert_eq!(stays, None, "closing is forgotten");
        }
    }
}

/// The questions in the real `view`, with clicks, as in `ui_tests` of `main.rs`.
#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::large_file::tests::{long_line, many_lines};
    use crate::test_support::{ui::checked, ui::*, *};
    use crate::text_editor;
    use iced::Point;
    use iced_test::simulator;
    use std::path::Path;

    /// Type a letter into the tab at `index`.
    fn type_into(shell: &mut Shell, index: usize) {
        let _ = shell.update(Message::TabSelected(index));
        let letter = text_editor::Edit::Insert('x');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(letter)));
    }

    /// Regression (#448): the number was the one from the moment the app asked.
    #[test]
    fn the_question_about_quitting_says_how_many_documents_are_unsaved_now() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Core(core::Message::NewTab));
        type_into(&mut shell, 1);
        let shows = |shell: &Shell, text: &str| simulator(shell.view()).find(text).is_ok();
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert!(shows(&shell, "1 unsaved document."));
        type_into(&mut shell, 0);
        assert!(shows(&shell, "2 unsaved documents."));
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert!(shows(&shell, "1 unsaved document."));
        // With the last one, the question goes away for good.
        let _ = shell.update(Message::TabSelected(1));
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert!(!shows(&shell, "Discard all"));
        type_into(&mut shell, 1);
        assert!(!shows(&shell, "Discard all"));
    }

    /// Regression (#448): in a busy app, a click can come before the new number is drawn.
    /// The number alone would not do: here it is 1 both times.
    #[test]
    fn discard_all_does_not_drop_what_the_question_had_not_counted() {
        for takes_back in [false, true] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Core(core::Message::NewTab));
            type_into(&mut shell, 1);
            let _ = shell.update(Message::Core(core::Message::QuitRequested));
            let click = |shell: &Shell| {
                let mut ui = after_the_pause(simulator(shell.view()));
                ui.click("Discard all").expect("Discard all");
                let messages: Vec<Message> = ui.into_messages().collect();
                messages
            };
            let messages = click(&shell);
            type_into(&mut shell, 0);
            if takes_back {
                let _ = shell.update(Message::TabSelected(1));
                let _ = shell.update(Message::Core(core::Message::Undo));
            }
            for message in messages {
                assert!(!update_and_finish(&mut shell, message), "it asks again");
            }
            // The next answer is about all that is unsaved.
            let messages = click(&shell);
            let mut ends = messages.into_iter();
            assert!(ends.any(|message| update_and_finish(&mut shell, message)));
        }
    }

    /// Regression (#575): the tab has the loaded text, so it closed at once, and the text
    /// that the user had just wanted to save was gone.
    #[test]
    fn a_tab_does_not_close_while_the_window_asks_about_overwriting_its_file() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/a.txt", read_as("mine")));
        let changed = DiskMeta {
            hash: 1,
            ..fingerprint(Path::new(""), b"other")
        };
        let message = checked(&shell, Some(changed));
        let _ = shell.update(message);
        let click = |shell: &mut Shell, button: &str| {
            let mut ui = after_the_pause(simulator(shell.view()));
            ui.click(button).expect(button);
            for message in ui.into_messages().collect::<Vec<_>>() {
                assert!(!update_and_finish(shell, message), "the app closed");
            }
        };
        let shows = |shell: &Shell, text: &str| simulator(shell.view()).find(text).is_ok();
        let question = "\u{201c}a.txt\u{201d} changed on disk. Overwrite it?";
        assert!(shows(&shell, "a.txt"));
        // Not through `click`: the look at the file that follows would report it as gone.
        let mut ui = simulator(shell.view());
        ui.click("Save").expect("Save in the toolbar");
        for message in ui.into_messages().collect::<Vec<_>>() {
            let _ = shell.update(message);
        }
        assert!(shows(&shell, question));
        assert!(shows(&shell, "a.txt \u{2022}"));

        click(&mut shell, "\u{00d7}");
        assert!(shows(&shell, "\u{201c}a.txt\u{201d} has unsaved edits."));
        click(&mut shell, "Cancel");
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert!(shows(&shell, "1 unsaved document."));
        click(&mut shell, "Cancel");
        assert!(shows(&shell, question));

        // After "Cancel" all is as it was before "Save".
        click(&mut shell, "Cancel");
        assert!(shows(&shell, "a.txt"));
        click(&mut shell, "\u{00d7}");
        assert!(shows(&shell, "Untitled"), "the tab has closed");
    }

    // ---- Opening large files, with real clicks (#102) ----
    // These use the bar as a user would: a file that is really too large makes it
    // appear, and a real click on one of its buttons answers. If the bar does not
    // appear any more, `find` and `click` fail. If a button sends no message any more,
    // the check after it fails.

    #[test]
    fn large_file_bar_cancel_button_loads_nothing() {
        // A file with exactly as many lines as the limit makes the bar appear.
        // The user cancels, so nothing is loaded. The limit and the Cancel button are
        // the real ones.
        let (mut shell, _) = Shell::new();
        let big = many_lines();
        let _ = shell.update(file_read("/tmp/huge.log", read_as(big)));
        assert!(
            !shell.asks_to_load().is_empty(),
            "the big file brought up the question"
        );

        let mut ui = after_the_pause(simulator(shell.view()));
        // Both buttons have to be there.
        assert!(
            ui.find("Open anyway").is_ok(),
            "the confirm bar offers an Open anyway button"
        );
        ui.click("Cancel").expect("the large-file Cancel button");
        send(ui.into_messages(), &mut shell);

        assert!(shell.asks_to_load().is_empty(), "Cancel dismissed the bar");
        assert_eq!(shell.core.docs.len(), 1, "nothing was opened");
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "the editor stays empty after cancelling"
        );
    }

    #[test]
    fn large_file_bar_open_anyway_button_loads_the_file() {
        // A real click on Open anyway loads the file. It has a single huge line, which is
        // over the limit for its length.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("oneline.txt");
        let long = long_line("a");
        std::fs::write(&path, &long).expect("write the file");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as(long)));
        assert!(
            !shell.asks_to_load().is_empty(),
            "the long line brought up the question"
        );

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Open anyway")
            .expect("the large-file Open anyway button");
        send(ui.into_messages(), &mut shell);

        assert!(
            shell.asks_to_load().is_empty(),
            "Open anyway dismissed the bar"
        );
        assert_eq!(
            shell.active_editor().text().trim_end().len(),
            long_line("a").len(),
            "Open anyway loaded the whole line into the editor"
        );
    }

    #[test]
    fn large_file_bar_shows_the_file_its_buttons_answer_for() {
        // The buttons answer for the first file that waits. So the bar has to name that
        // one, and say how many others there are (#148).
        let (mut shell, _) = Shell::new();
        for (path, big) in [
            ("/tmp/huge.log", many_lines()),
            ("/tmp/oneline.txt", long_line("a")),
        ] {
            let _ = shell.update(file_read(path, read_as(big)));
        }
        let front = load_prompt(shell.asks_to_load()[0], false, 1);
        let back = load_prompt(shell.asks_to_load()[1], false, 1);
        let mut ui = simulator(shell.view());
        assert!(
            ui.find(front.as_str()).is_ok(),
            "the bar names the front file"
        );
        assert!(ui.find(back.as_str()).is_err(), "not the one behind it");
    }

    #[test]
    fn large_file_bar_offers_the_next_queued_file_after_cancel() {
        // Two large files at once (#148). After a click on Cancel for the first, the
        // bar has to come back for the second, and its Open anyway has to load that
        // one.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("oneline.txt");
        let long = long_line("a");
        std::fs::write(&path, &long).expect("write the file");
        let (mut shell, _) = Shell::new();
        for (path, big) in [(Path::new("/tmp/huge.log"), many_lines()), (&path, long)] {
            let _ = shell.update(file_read(path, read_as(big)));
        }

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the first file's Cancel button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.core.docs.len(), 1, "the first file was not opened");

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Open anyway")
            .expect("the bar is back for the second file");
        send(ui.into_messages(), &mut shell);
        assert!(shell.asks_to_load().is_empty(), "nothing left waiting");
        assert_eq!(shell.core.active_doc().title(), "oneline.txt");
    }

    // ---- "Reopen as…" with unsaved changes (#212) ----

    /// A shell with an unsaved edit in its only tab, after "Reopen as…" has read its file
    /// again and found `text` in it.
    fn shell_asking_to_reopen(path: &str, text: String) -> Shell {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as(b"hello")));
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(
            text_editor::Edit::Insert('x'),
        )));
        let id = shell.core.active_doc().id;
        let strict = core::Decode::Strict(core::FileEncoding::default());
        let _ = shell.update(file_read_again(id, path, strict, read_as(text)));
        shell
    }

    #[test]
    fn the_question_before_reopening_says_what_is_lost_and_its_buttons_answer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "hello").expect("write the file");
        for (answer, text) in [("Cancel", "xhello"), ("Load anyway", "hello")] {
            let mut shell = shell_asking_to_reopen(path.to_str().unwrap(), "hello".to_string());
            let mut ui = after_the_pause(simulator(shell.view()));
            let prompt = "\u{201c}note.txt\u{201d} has unsaved edits. Loading it again will lose \
                          them.";
            let question = ui.find(prompt).expect("the question").bounds();
            let button = ui.click(answer).expect("the button").bounds();
            assert_eq!(button.y, question.y, "it is beside the text");
            send(ui.into_messages(), &mut shell);
            assert_eq!(shell.core.active_doc().content(), text, "{answer}");
            assert_eq!(shell.active_editor().text(), text, "{answer}");
            let mut ui = simulator(shell.view());
            assert!(ui.find("Load anyway").is_err(), "the question is gone");
        }
    }

    #[test]
    fn a_double_click_in_the_list_of_reopen_as_does_not_answer_the_question() {
        // The first click picks an encoding, and the question can be there before the
        // second. In a window this low, the list reaches as high up as the answers. They
        // are not under it, because they are not at the right edge. In a window that is only
        // just wide enough for the question they are, and only the pause helps (#305).
        let click_at = |ui: &mut iced_test::Simulator<'_, Message>, at: Point| {
            ui.point_at(at);
            // A list picks what the pointer last moved over.
            let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })]);
            let _ = ui.simulate(simulator::click());
        };
        for text in ["hello".to_string(), long_line("a")] {
            let shell = shell_asking_to_reopen("/tmp/note.txt", text);
            let window = || {
                let size = iced::Size::new(1024.0, 420.0);
                iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view())
            };
            let mut ui = window();
            let answers = ui.find("Load anyway").expect("the button").bounds();
            for x in (880..1010).step_by(20) {
                let entry = Point::new(x as f32, answers.center_y());
                let mut ui = window();
                click_at(&mut ui, Point::new(940.0, 402.0)); // opens the list
                click_at(&mut ui, entry);
                assert!(
                    ui.into_messages()
                        .any(|m| matches!(m, Message::Core(core::Message::ReopenAs(_)))),
                    "there is an entry at {entry:?}"
                );
                let mut ui = after_the_pause(window());
                click_at(&mut ui, entry);
                for message in ui.into_messages() {
                    assert!(
                        !matches!(
                            message,
                            Message::LoadConfirmed(_) | Message::LoadCancelled(_)
                        ),
                        "the second click at {entry:?} answers: {message:?}"
                    );
                }
            }
        }
    }

    // ---- Loading a large file again (#236) ----

    /// [`shell_with_disk_change`] after Reload was chosen and the file turned out to be
    /// large (#236). Only a test that says yes needs a real file at `path`.
    fn shell_asking_to_reload(path: &str) -> Shell {
        let (mut shell, id) = shell_with_disk_change(path);
        let _ = shell.update(file_read_again(
            id,
            path,
            core::Decode::Keep(core::FileEncoding::default()),
            read_as(long_line("a")),
        ));
        shell
    }

    #[test]
    fn cancelling_the_reload_of_a_large_file_keeps_the_text_and_the_announcement() {
        let mut shell = shell_asking_to_reload("/tmp/note.txt");
        let mut ui = after_the_pause(simulator(shell.view()));
        assert!(
            ui.find("Reload").is_err(),
            "the question takes the place of the announcement"
        );
        ui.click("Cancel").expect("the large-file Cancel button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text(), "hello");
        assert_eq!(shell.core.active_doc().content(), "hello");
        let mut ui = simulator(shell.view());
        assert!(ui.find("Load anyway").is_err(), "the question is gone");
        assert!(ui.find("Reload").is_ok(), "the announcement is back");
    }

    #[test]
    fn load_anyway_button_reloads_a_large_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, long_line("a")).expect("write the file");
        let mut shell = shell_asking_to_reload(path.to_str().unwrap());
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Load anyway").expect("the Load anyway button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text().len(), long_line("a").len());
        let mut ui = simulator(shell.view());
        assert!(ui.find("Load anyway").is_err(), "the question is gone");
        assert!(ui.find("Reload").is_err(), "and so is the announcement");
    }

    #[test]
    fn load_anyway_for_a_deleted_file_shows_the_error_and_the_announcement() {
        // The file is deleted while the question waits (#210), and the watch reports it.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_asking_to_reload(path.to_str().unwrap());
        let _ = shell.update(checked(&shell, None));
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Load anyway").expect("the Load anyway button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text(), "hello");
        let error = shell.error_words();
        let mut ui = simulator(shell.view());
        assert!(ui.find("Load anyway").is_err(), "the question is gone");
        assert!(ui.find(error.as_str()).is_ok(), "the error is shown");
        assert!(
            ui.find("Keep in editor").is_ok(),
            "the announcement says that the file was deleted"
        );
    }

    #[test]
    fn the_question_about_another_tab_warns_about_its_edits_and_hides_no_announcement() {
        // The app asks about note.txt, while other.txt is active and has changed too.
        let mut shell = shell_asking_to_reload("/tmp/note.txt");
        let _ = shell.update(file_read("/tmp/other.txt", read_as(b"other")));
        let _ = shell.update(checked(&shell, None));
        let warns = |shell: &Shell| {
            let prompt = load_prompt(shell.asks_to_load()[0], true, 0);
            simulator(shell.view()).find(prompt.as_str()).is_ok()
        };
        assert!(!warns(&shell), "nothing would be lost yet");

        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(
            text_editor::Edit::Insert('x'),
        )));
        let _ = shell.update(Message::TabSelected(1));
        assert!(warns(&shell), "the edit in note.txt would be lost");
        assert!(
            simulator(shell.view()).find("Keep in editor").is_ok(),
            "the announcement for other.txt stays"
        );
    }

    // ---- Overwriting a file, with real clicks (#51, #218) ----

    /// A shell that asks whether to write "ours" over the file at `path`, in which
    /// another program has put "theirs".
    fn shell_with_overwrite_question(path: &Path) -> Shell {
        std::fs::write(path, "ours").expect("seed file");
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.to_path_buf()));
        std::fs::write(path, "theirs").expect("change the file");
        let theirs = fingerprint(path, b"theirs");
        let _ = shell.update(checked(&shell, Some(theirs)));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "theirs");
        shell
    }

    #[test]
    fn save_as_is_the_first_answer_in_the_overwrite_bar() {
        // It keeps both versions, so it is the recommended one (#243).
        let dir = tempfile::tempdir().expect("tempdir");
        let shell = shell_with_overwrite_question(&dir.path().join("note.txt"));
        assert_eq!(
            from_the_left(&shell, &["Overwrite", "Save As\u{2026}", "Cancel"]),
            ["Save As\u{2026}", "Overwrite", "Cancel"]
        );
    }

    #[test]
    fn overwrite_bar_cancel_button_abandons_the_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_overwrite_question(&path);
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the overwrite Cancel button");
        send_and_finish(ui.into_messages(), &mut shell);
        assert!(shell.asks_to_overwrite().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs");
    }

    #[test]
    fn overwrite_bar_save_as_button_is_about_the_file_it_names() {
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        shell.ask(
            Question::Overwrite(PendingOverwrite {
                id,
                path: PathBuf::from("/tmp/note.txt"),
                look: None,
            }),
            false,
        );

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Save As\u{2026}").expect("the Save As… button");
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            matches!(
                messages[..],
                [Message::OverwriteChoiceMade {
                    id: named,
                    choice: OverwriteChoice::SaveAs,
                    ..
                }] if named == id
            ),
            "not the message for the active tab, got {messages:?}"
        );
    }

    #[test]
    fn overwrite_bar_overwrite_button_writes_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_overwrite_question(&path);
        // The question stays about its file when another tab is active.
        let other = dir.path().join("other.txt");
        std::fs::write(&other, "other").expect("seed file");
        update_and_finish(&mut shell, Message::FileDropped(other));
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Overwrite").expect("the Overwrite button");
        send_and_finish(ui.into_messages(), &mut shell);
        assert!(shell.asks_to_overwrite().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ours");
    }

    #[test]
    fn a_narrow_window_shows_every_answer_of_the_overwrite_question() {
        // The answers used to be squeezed or pushed over the edge (#214).
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        shell.ask(
            Question::Overwrite(PendingOverwrite {
                id,
                path: PathBuf::from("/tmp/a file with quite a long name, as they often are.txt"),
                look: None,
            }),
            false,
        );
        let bounds = |width: f32, answer: &str| {
            let size = iced::Size::new(width, 700.0);
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
            ui.find(answer).expect("the answer").bounds()
        };
        for answer in ["Overwrite", "Save As\u{2026}", "Cancel"] {
            let natural = bounds(4000.0, answer).width;
            let narrow = bounds(600.0, answer);
            assert!(
                (narrow.width - natural).abs() < 0.5 && narrow.x + narrow.width < 600.0,
                "{answer} needs {natural} px and is at {narrow:?}"
            );
        }
    }

    // ---- Closing and quitting, with real clicks (#31, #69) ----

    #[test]
    fn save_in_the_question_about_closing_writes_the_file_and_closes_the_tab() {
        use iced_test::selector::Candidate;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(close_tab(&shell, 0));

        let mut ui = after_the_pause(simulator(shell.view()));
        // The toolbar has a `Save` too. It comes first, so the last one is in the question.
        let mut save = Point::ORIGIN;
        let _ = ui.find(|found: Candidate<'_>| {
            if let Candidate::Text {
                content, bounds, ..
            } = found
                && content == "Save"
            {
                save = bounds.center();
            }
            None::<()>
        });
        click_at(&mut ui, save);
        send_and_finish(sent(ui), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xhello");
        assert_eq!(
            shell.core.active_doc().title(),
            "Untitled",
            "the tab closed"
        );
    }

    #[test]
    fn dont_save_in_the_question_about_closing_closes_the_tab_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(close_tab(&shell, 0));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Don\u{2019}t Save")
            .expect("the Don\u{2019}t Save button");
        send_and_finish(ui.into_messages(), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
        assert_eq!(
            shell.core.active_doc().title(),
            "Untitled",
            "the tab closed"
        );
    }

    #[test]
    fn cancel_in_the_question_about_closing_keeps_the_tab_and_its_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(close_tab(&shell, 0));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the Cancel button");
        send_and_finish(ui.into_messages(), &mut shell);

        assert!(shell.asks_to_close().is_none(), "the question is gone");
        assert_eq!(shell.core.active_doc().content(), "xhello");
        assert!(shell.core.active_doc().dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }

    #[test]
    fn save_all_in_the_question_about_quitting_writes_the_file_and_quits() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(Message::Core(core::Message::QuitRequested));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Save all").expect("the Save all button");
        let ended = send_and_finish(ui.into_messages(), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xhello");
        assert!(ended, "the app quit");
    }

    #[test]
    fn cancel_in_the_question_about_quitting_keeps_the_app_and_the_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(Message::Core(core::Message::QuitRequested));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the Cancel button");
        let ended = send_and_finish(ui.into_messages(), &mut shell);

        assert!(!ended, "the app goes on");
        assert!(shell.asks_to_quit().is_none(), "the question is gone");
        assert_eq!(shell.core.active_doc().content(), "xhello");
        assert!(shell.core.active_doc().dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }
}
