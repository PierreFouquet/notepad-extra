//! Opening a file in the core: the file picker, a file that was read or read again,
//! "Reopen as…" and the tab with the licences (ADR-0277). [`apply`](super::apply) hands each of
//! their messages to one function here.
//!
//! `Reload` and the rest of what happens when another program changes a file are in the
//! `outside_changes` module. Going to a tab that is open, and reading the file of a tab again, are
//! in `app` itself.

use super::find_bar::resync_find_after_doc_change;
use super::{
    DiskMeta, Effect, FileToRead, Message, State, TabId, about, apply, closing, go_to_tab,
    read_again, remove_doc,
};
use crate::document::Document;
use crate::encoding::{Decode, FileEncoding};
use crate::text::{self, EndOfLine};
use std::path::PathBuf;

/// The title of the tab with the licences (ADR-0277).
const LICENCES_TITLE: &str = "THIRD-PARTY-LICENSES.txt";

/// [`Message::OpenRequested`].
pub(super) fn pick_file() -> Vec<Effect> {
    vec![Effect::PickOpenPath]
}

/// [`Message::OpenPathChosen`].
pub(super) fn open_path(state: &mut State, path: PathBuf) -> Vec<Effect> {
    // The user has asked for the file, so neither the app (#516) nor its tab (#409) waits
    // to close any more.
    closing::keep_app_open(state);
    match state.tab_of(&path) {
        Some(index) => go_to_tab(state, index),
        None => vec![Effect::ReadFile(FileToRead::opening(path))],
    }
}

/// [`Message::FileLoaded`].
pub(super) fn loaded(
    state: &mut State,
    path: PathBuf,
    content: String,
    encoding: FileEncoding,
    lossy: bool,
    disk: Option<DiskMeta>,
) -> Vec<Effect> {
    // It may have got a tab while it was being read (ADR-0221). `disk` may be out
    // of date by now, so it says nothing about that tab.
    if let Some(index) = state.tab_of(&path) {
        return apply(state, Message::TabSelected(index));
    }
    closing::keep_app_open(state); // the user may have agreed to load it only now (#516)
    let (eol, normalized) = EndOfLine::normalize(content);
    let language = notepad_syntax::detect(&text::for_detection(&path));

    let mut doc = Document::blank(state.alloc_id());
    doc.path = Some(path);
    doc.detected_lang = language;
    doc.load(normalized, eol, encoding, lossy, disk);
    show_new_document(state, doc);
    Vec::from_iter(lossy_effect(state.active_doc()))
}

/// [`Message::FileReloaded`].
pub(super) fn reloaded(
    state: &mut State,
    id: TabId,
    content: String,
    encoding: FileEncoding,
    lossy: bool,
    disk: Option<DiskMeta>,
) -> Vec<Effect> {
    // The same file is read again, so do what a load does: replace the
    // text, detect the line endings again, start a new undo history,
    // remember the new fingerprint and clear a reported change on disk.
    // Only the path and the language stay (ADR-0065).
    let (eol, normalized) = EndOfLine::normalize(content);
    let is_saving = state.is_being_saved(id);
    let mut fx = Vec::new();
    if let Some(doc) = state.doc_mut(id) {
        doc.load(normalized, eol, encoding, lossy, disk);
        doc.outdated = is_saving; // the file gets the text of that save
        fx.push(Effect::TextReplaced { id });
        fx.extend(lossy_effect(doc));
    }
    resync_find_after_doc_change(state);
    fx
}

/// [`Message::ReopenAs`].
pub(super) fn reopen_as(state: &mut State, label: String) -> Vec<Effect> {
    // "Reopen as…": read the active file again and decode it strictly with the
    // chosen encoding, to correct a wrongly detected one. Bytes that are not
    // valid in it are refused. An unknown label is ignored, and so is an
    // untitled tab, because it has no file.
    let Some(encoding) = FileEncoding::from_label(&label) else {
        return vec![];
    };
    read_again(state.active_doc(), Decode::Strict(encoding))
}

/// [`Message::LicencesOpened`].
pub(super) fn open_licences(state: &mut State, text: String) -> Vec<Effect> {
    about::close(state);
    // The user has asked for a text, as for a file (#516).
    closing::keep_app_open(state);
    let open = state
        .docs
        .iter()
        .position(|d| d.path.is_none() && d.name == Some(LICENCES_TITLE));
    if let Some(index) = open {
        return go_to_tab(state, index);
    }
    let mut doc = Document::blank(state.alloc_id());
    doc.name = Some(LICENCES_TITLE);
    // A checkout may have changed the line endings of the file it was made from.
    let (eol, text) = EndOfLine::normalize(text);
    doc.load(text, eol, FileEncoding::default(), false, None);
    show_new_document(state, doc);
    vec![]
}

/// The error for a file that was just read into `doc`, if some of its bytes could not
/// be read (#214, ADR-0224).
fn lossy_effect(doc: &Document) -> Option<Effect> {
    doc.lossy().then(|| {
        let message = format!(
            "Parts of \u{201c}{}\u{201d} could not be read and show as \u{FFFD}. If the encoding \
             is wrong, close this message and choose another one under \
             \u{201c}Reopen as\u{2026}\u{201d}.",
            text::isolated(doc.title())
        );
        Effect::ShowError {
            file: doc.path.clone().unwrap_or_default(),
            message,
        }
    })
}

/// Add `doc` as the last tab and make it the active one. An untouched blank tab that is
/// alone gives up its place (ADR-0039), and a language picked there is dropped
/// (ADR-0132). `doc` still has an id of its own: a save dialog may be open for the
/// blank tab.
fn show_new_document(state: &mut State, doc: Document) {
    let takes_place = state.docs.len() == 1
        && state.docs[0].is_pristine_blank()
        && !state.is_being_saved(state.docs[0].id);
    if takes_place {
        remove_doc(state, 0);
    }
    state.docs.push(doc);
    state.active = state.docs.len() - 1;
    resync_find_after_doc_change(state);
}

#[cfg(test)]
mod tests {
    /// #653. The empty line makes `\n\r\n\r`, and there is a `\r\n` in the middle of that.
    #[test]
    fn a_file_with_lf_cr_and_an_empty_line_is_saved_as_it_was() {
        let file = "one\n\r\n\rtwo\n\rthree";
        let mut s = State::default();
        load(&mut s, "/tmp/old.txt", file);
        assert_eq!(s.active_doc().eol, EndOfLine::Lf);
        let fx = update(&mut s, Message::SaveRequested);
        let Some(Effect::WriteFile { content, eol, .. }) = write_file(&fx) else {
            panic!("nothing is written: {fx:?}");
        };
        assert_eq!(eol.join(content), file);
    }

    /// #515. In `Shift_JIS`, the second byte of `予` and of `表` is that of `\`.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf_8_is_not_cut_at_a_backslash() {
        use std::os::unix::ffi::OsStrExt;
        let path = |bytes| PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
        // `/tmp/予定表.rs`, and `功課.txt` in Big5.
        let shift_jis = path(b"/tmp/\x97\x5c\x92\xe8\x95\x5c.rs");
        let mut s = State::default();
        update(&mut s, file_loaded(shift_jis.clone(), "", None));
        let doc = s.active_doc();
        assert_eq!(doc.title(), "\u{FFFD}\\\u{FFFD}\u{FFFD}\\.rs");
        assert_eq!(doc.language(), "Rust");
        // Also when a name ends at the `\`, as `表` does, and after `Save As`.
        let id = doc.id;
        for (name, language) in [
            (&b"/tmp/\x95\x5c"[..], "Plain Text"),
            (b"/tmp/\x95\x5c.py", "Python"),
        ] {
            let chosen = path(name);
            let fx = update(&mut s, Message::SavePathChosen { id, path: chosen });
            update(&mut s, write_done(&fx));
            assert_eq!(s.active_doc().title(), String::from_utf8_lossy(&name[5..]));
            assert_eq!(s.active_doc().language(), language);
        }
    }

    use super::super::test_support::*;
    use super::super::{DiskStatus, update};
    use super::*;

    #[test]
    fn open_requested_only_asks_the_shell_for_a_path() {
        // Opening takes two steps: this message makes the shell show its dialog,
        // and only the `FileLoaded` that follows changes the documents.
        let mut s = State::default();
        update(&mut s, Message::Edited("draft".into()));
        assert_eq!(
            update(&mut s, Message::OpenRequested),
            vec![Effect::PickOpenPath]
        );
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().content(), "draft");
    }

    #[test]
    fn opening_into_an_untouched_blank_tab_reuses_it() {
        let mut s = State::default();
        load(&mut s, "/tmp/hello.rs", "fn main() {}\n");
        assert_eq!(s.docs.len(), 1, "should reuse the lone blank tab");
        assert_eq!(s.active_doc().title(), "hello.rs");
        assert_eq!(s.active_doc().language(), "Rust");
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn the_fingerprint_of_a_loaded_file_is_kept() {
        let mut s = State::default();
        let m = meta(7, 3);
        load_with_meta(&mut s, "/t/a.txt", "abc", m);
        assert_eq!(s.active_doc().disk_meta(), Some(&m));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn dropping_many_files_reuses_the_blank_once_then_appends() {
        // Each dropped file comes as its own `FileLoaded` (#42). The first one uses
        // the blank tab and every other one gets a new tab, so N files give N tabs.
        // The last one is active, and each tab has the text of its file.
        let mut s = State::default();
        let files = [
            ("/tmp/a.rs", "fn a() {}\n"),
            ("/tmp/b.txt", "bee\n"),
            ("/tmp/c.md", "# cee\n"),
        ];
        for (path, content) in files {
            load(&mut s, path, content);
        }
        assert_eq!(s.docs.len(), files.len(), "one tab per dropped file");
        assert_eq!(s.active, files.len() - 1, "focus follows the last drop");
        for (i, (_, content)) in files.iter().enumerate() {
            assert_eq!(s.docs[i].content(), content.replace("\r\n", "\n"));
        }
        assert_eq!(s.active_doc().title(), "c.md");
    }

    #[test]
    fn a_file_that_is_open_is_not_opened_again() {
        // Regression (#209): it got a second tab, which knew nothing of the first.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        update(&mut s, Message::Edited("mine".into()));
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        load(&mut s, "/t/b.txt", "bee");
        let before = s.docs.clone();
        let a = || PathBuf::from("/t/a.txt");
        let read_twice = file_loaded(a(), "before the change", Some(meta(1, 3)));
        // Another program changes the file. What was read before says nothing about that.
        let (id, changed) = (s.docs[0].id, meta(2, 15));
        let meta = Ok(changed);
        update(&mut s, disk_changed(id, meta));
        for message in [Message::OpenPathChosen(a()), read_twice] {
            update(&mut s, Message::TabSelected(1));
            let fx = update(&mut s, message);
            assert_eq!(s.docs.len(), 2, "the file has got a second tab");
            assert_eq!(s.active, 0, "its tab is the active one");
            assert_eq!(fx, [], "nothing is read");
            let status = s.active_doc().disk_status;
            assert_eq!(status, DiskStatus::Modified(changed), "the change is known");
        }
        // The text, the unsaved edits and the encoding are as they were, and so are the
        // undo steps.
        for (before, now) in before.iter().zip(&s.docs) {
            assert_eq!(before.content(), now.content());
            assert_eq!(before.encoding, now.encoding);
        }
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "old");

        let c = PathBuf::from("/t/c.txt");
        let fx = update(&mut s, Message::OpenPathChosen(c.clone()));
        let read = Effect::ReadFile(FileToRead::opening(c));
        assert_eq!(fx, vec![read], "this one is not open");
        assert_eq!(s.active, 0, "it has no tab before it is read");
    }

    #[test]
    fn opening_a_file_whose_tab_waits_to_close_keeps_the_tab() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/b.txt", "b");
        close_tab(&mut s, 0);
        update(&mut s, Message::TabCloseSave(id));

        update(&mut s, Message::OpenPathChosen("/t/a.txt".into()));
        assert_eq!(s.active_doc().id, id);
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.docs.len(), 2, "the file was asked for, so it stays");
        assert!(!s.active_doc().dirty());

        // The answer is forgotten: the next save does not close the tab either.
        update(&mut s, Message::Edited("more".into()));
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.docs.len(), 2);
    }

    #[test]
    fn a_file_that_a_tab_is_being_saved_to_is_that_tabs() {
        // Regression (#517): it got a second tab, and the tab that was going to close went.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("mine".into()));
        close_tab(&mut s, 0);
        update(&mut s, Message::TabCloseSave(id));
        save_as(&mut s, id, "/t/t.txt");

        assert_eq!(
            update(&mut s, Message::OpenPathChosen("/t/t.txt".into())),
            []
        );
        assert!(s.pending_close.is_empty() && s.docs.len() == 1);
        // The file that the tab is leaving is not its file any more.
        let fx = update(&mut s, Message::OpenPathChosen("/t/a.txt".into()));
        assert!(matches!(fx.as_slice(), [Effect::ReadFile(_)]), "{fx:?}");
        load(&mut s, "/t/a.txt", "a");
        assert_eq!(s.docs.len(), 2);
    }

    #[test]
    fn a_click_on_a_tab_and_another_file_do_not_keep_a_tab_that_waits_to_close() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/b.txt", "b");
        close_tab(&mut s, 0);
        update(&mut s, Message::TabCloseSave(id));

        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::OpenPathChosen("/t/b.txt".into()));
        update(&mut s, Message::OpenPathChosen("/t/c.txt".into()));
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().title(), "b.txt");
    }

    #[test]
    fn a_file_that_is_opened_while_the_app_waits_to_close_keeps_it_open() {
        // Regression (#516): the app closed as soon as the save was done.
        let quits = |s: &State| {
            let counted = s.unsaved();
            [Message::QuitSaveAll, Message::QuitDiscardAll { counted }]
        };
        let file = |path: &str| Message::OpenPathChosen(path.into());
        for way in 0..2 {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "a");
            update(&mut s, Message::Edited("mine".into()));
            let writes = update(&mut s, Message::SaveRequested);
            let quit = quits(&s)[way].clone();
            assert!(!has_quit(&update(&mut s, quit)), "it waits for the save");

            // Without a file, it closes.
            assert!(has_quit(&update(&mut s.clone(), write_done(&writes))));
            // The save can end before the new file is read. Its own file needs no reading.
            for path in ["/t/b.txt", "/t/a.txt"] {
                let mut s = s.clone();
                update(&mut s, file(path));
                assert!(!has_quit(&update(&mut s, write_done(&writes))), "{path}");
                assert!(s.docs.iter().all(|d| !d.dirty()));
                // The next Ctrl+Q closes the app as always.
                assert!(has_quit(&update(&mut s, Message::QuitRequested)));
            }
            // A large file opens when the user agrees, and was asked for before that.
            load(&mut s, "/t/large.txt", "large");
            assert!(!has_quit(&update(&mut s, write_done(&writes))));
        }
    }

    #[test]
    fn rapid_repeated_loads_never_panic_and_keep_appending() {
        // Hundreds of files dropped at once (#42): nothing panics, no tab is
        // missing, and only the first file uses the blank tab.
        let mut s = State::default();
        for i in 0..500 {
            load(&mut s, &format!("/tmp/f{i}.txt"), &format!("line {i}\n"));
        }
        assert_eq!(s.docs.len(), 500);
        assert_eq!(s.active, 499);
    }

    #[test]
    fn opening_after_edit_adds_a_tab() {
        let mut s = State::default();
        update(&mut s, Message::Edited("dirty".into()));
        load(&mut s, "/tmp/a.txt", "x");
        assert_eq!(s.docs.len(), 2, "dirty blank must not be reused");
        assert_eq!(s.active, 1);
    }

    #[test]
    fn a_file_does_not_open_in_a_blank_tab_that_is_being_saved() {
        // Otherwise the tab would get the path of the blank file in the end.
        let mut s = State::default();
        let blank = s.active_doc().id;
        let save = save_as(&mut s, blank, "/t/blank.txt");
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, write_done(&save));
        let titles: Vec<_> = s.docs.iter().map(Document::title).collect();
        assert_eq!(titles, ["blank.txt", "a.txt"]);
    }

    #[test]
    fn a_save_of_the_blank_tab_does_not_reach_the_file_that_took_its_place() {
        let mut s = State::default();
        let blank = s.active_doc().id;
        update(&mut s, Message::SaveRequested);
        load(&mut s, "/tmp/a.txt", "a");
        assert_eq!(
            save_as(&mut s, blank, "/tmp/note.txt"),
            [],
            "nothing is written"
        );
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().title(), "a.txt");

        // If the empty text is being written when the file comes, the blank tab stays.
        let mut s = State::default();
        let blank = s.active_doc().id;
        let save = save_as(&mut s, blank, "/tmp/note.txt");
        load(&mut s, "/tmp/a.txt", "a");
        update(&mut s, write_done(&save));
        let tabs: Vec<_> = (s.docs.iter())
            .map(|d| (d.title().into_owned(), d.content()))
            .collect();
        assert_eq!(tabs, [("note.txt".into(), ""), ("a.txt".into(), "a")]);
    }

    #[test]
    fn a_file_takes_the_place_of_a_blank_tab_only_if_that_is_alone() {
        let mut s = State::default();
        update(&mut s, Message::NewTab);
        load(&mut s, "/t/a.txt", "a");
        assert_eq!(s.docs.len(), 3);
    }

    #[test]
    fn a_file_that_is_read_again_during_its_save_is_unsaved_even_if_its_tab_is_not_active() {
        // The file gets the text of the save, and the tab has another one by then.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let id = s.active_doc().id;
        type_and_save(&mut s, "mine");
        load(&mut s, "/t/b.txt", "b");
        loaded_again(&mut s, id, false);
        assert!(s.is_unsaved(id));
    }

    #[test]
    fn a_blank_tab_whose_encoding_was_picked_does_not_count_as_untouched() {
        // The other tests of `is_pristine_blank` use a tab that nobody has touched.
        // There all three of its conditions hold, so an `||` in place of the `&&`
        // would not fail. Picking an encoding is the only way to make a tab unsaved
        // while it is still empty and untitled. Here one condition fails, and no
        // file may take over this tab.
        let mut s = State::default();
        assert!(
            s.active_doc().is_pristine_blank(),
            "a new tab counts as untouched"
        );

        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        assert!(
            s.active_doc().dirty(),
            "picking an encoding marks the tab unsaved"
        );
        assert!(
            s.active_doc().content().is_empty(),
            "…while the buffer stays empty"
        );
        assert!(
            !s.active_doc().is_pristine_blank(),
            "a blank tab that the user has changed must not be used for the file"
        );

        // So opening a file adds a tab, and the picked encoding is not lost.
        load(&mut s, "/tmp/opened.txt", "hello");
        assert_eq!(s.docs.len(), 2, "the touched blank tab is kept");
    }

    #[test]
    fn a_loaded_file_keeps_its_detected_encoding_and_counts_as_saved() {
        let mut s = State::default();
        update(
            &mut s,
            Message::FileLoaded {
                path: PathBuf::from("/t/legacy.txt"),
                content: "café".to_string(),
                encoding: enc("Windows-1252"),
                lossy: false,
                disk: None,
            },
        );
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(!s.active_doc().dirty(), "a freshly loaded file is clean");
    }

    #[test]
    fn reopen_as_on_a_titled_tab_reads_the_file_again() {
        // "Reopen as…" reads the file again and decodes it strictly, to correct a
        // wrongly detected encoding. The text only changes when `FileReloaded`
        // comes. Until then the tab stays clean and keeps its encoding.
        let mut s = State::default();
        load(&mut s, "/t/mojibake.txt", "text"); // clean, has a path
        let id = s.active_doc().id;
        let fx = update(&mut s, Message::ReopenAs("Windows-1252".into()));
        assert_eq!(
            fx,
            vec![Effect::ReadFile(FileToRead {
                path: PathBuf::from("/t/mojibake.txt"),
                tab: Some(id),
                decode: Decode::Strict(enc("Windows-1252")),
            })],
            "a titled tab re-reads its bytes to re-decode"
        );
        assert_eq!(s.active_doc().encoding, FileEncoding::default());
        assert!(
            !s.active_doc().dirty(),
            "the buffer is untouched until FileReloaded"
        );
    }

    #[test]
    fn reopen_as_on_an_untitled_tab_does_nothing() {
        // There is no file to read again, so nothing happens: the text and its
        // encoding stay as they are.
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into())); // untitled
        let fx = update(&mut s, Message::ReopenAs("Windows-1252".into()));
        assert!(fx.is_empty(), "no path means no reopen");
        assert_eq!(s.active_doc().encoding, FileEncoding::default());
    }

    #[test]
    fn reopen_as_ignores_an_unknown_label() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "plain");
        let fx = update(&mut s, Message::ReopenAs("Not An Encoding".into()));
        assert!(fx.is_empty(), "an unknown label does nothing");
    }

    #[test]
    fn a_reload_announces_the_new_text_before_anything_else() {
        // The shell builds the tab's buffer again only when it is told to (#258). The
        // same text is announced too, so that the caret goes to the start as after any
        // reload. A tab that is not there has no buffer.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let id = s.active_doc().id;
        update(&mut s, Message::NewTab);
        for text in ["b", "b"] {
            let fx = update(&mut s, file_reloaded(id, text, None));
            assert_eq!(fx.first(), Some(&Effect::TextReplaced { id }), "{fx:?}");
            let again = fx[1..]
                .iter()
                .any(|e| matches!(e, Effect::TextReplaced { .. }));
            assert!(!again, "{fx:?}");
        }
        let fx = update(&mut s, file_reloaded(TabId::MAX, "c", None));
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::TextReplaced { .. })),
            "{fx:?}"
        );
    }

    #[test]
    fn a_reloaded_file_replaces_the_text_and_its_line_ending() {
        let mut s = State::default();
        load(&mut s, "/t/win.txt", "a\nb"); // starts LF
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        update(&mut s, Message::Edited("a\nb\nc".into()));
        let id = s.active_doc().id;
        update(
            &mut s,
            Message::FileReloaded {
                id,
                content: "x\r\ny\r\nz".to_string(), // now CRLF
                encoding: enc("Windows-1252"),
                lossy: false,
                disk: None,
            },
        );
        assert_eq!(s.active_doc().content(), "x\ny\nz"); // kept with LF
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf); // detected again
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(!s.active_doc().dirty(), "a reloaded text counts as saved");
        assert_eq!(
            s.active_doc().title(),
            "win.txt",
            "the path (and so the title) survives a reload"
        );
        assert_eq!(s.active_doc().language(), "Python", "the user's choice");
        // The edit from before belongs to a text that is gone. Taking it back in the new
        // one would remove something else.
        assert_eq!(update(&mut s, Message::Undo), []);
        assert_eq!(s.active_doc().content(), "x\ny\nz");
    }

    /// The messages that the effects show as errors.
    fn errors(fx: &[Effect]) -> Vec<&str> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::ShowError { message, .. } => Some(message.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_file_with_unreadable_bytes_says_so_when_it_is_read() {
        let mut s = State::default();
        let fx = load_lossy(&mut s, "/t/old.txt");
        assert_eq!(
            errors(&fx),
            [
                "Parts of \u{201c}old.txt\u{201d} could not be read and show as \u{FFFD}. If the \
                 encoding is wrong, close this message and choose another one under \
                 \u{201c}Reopen as\u{2026}\u{201d}."
            ]
        );
        // The message names the file that was read, also if another tab is active.
        let id = s.active_doc().id;
        assert!(errors(&load(&mut s, "/t/fine.txt", "fine")).is_empty());
        let fx = loaded_again(&mut s, id, true);
        assert_eq!(errors(&fx).len(), 1);
        assert!(errors(&fx)[0].starts_with("Parts of \u{201c}old.txt\u{201d} could not be read "));
        assert!(errors(&loaded_again(&mut s, id, false)).is_empty());
    }

    const LICENCES: &str = "Licences\nof others\n";

    fn open_licences(s: &mut State) -> Vec<Effect> {
        update(s, Message::LicencesOpened(LICENCES.into()))
    }

    #[test]
    fn the_licences_open_in_an_unchanged_tab_and_close_the_about_panel() {
        let mut s = State::default();
        update(&mut s, Message::AboutOpened);
        let effects = open_licences(&mut s);
        assert!(!s.about_open());
        assert_eq!(
            s.docs.len(),
            1,
            "the untouched blank tab gives up its place"
        );
        assert_eq!(effects, []);
        let doc = s.active_doc();
        assert_eq!(doc.title(), "THIRD-PARTY-LICENSES.txt");
        assert_eq!(doc.content(), LICENCES);
        assert_eq!(doc.path, None, "there is no file to save over");
        assert!(!doc.dirty());
        assert_eq!(update(&mut s, Message::Undo), [], "nothing to undo");
        close_tab(&mut s, 0);
        assert_eq!(
            s.active_doc().title(),
            "Untitled",
            "closed without a question"
        );
    }

    #[test]
    fn the_licences_keep_crlf_apart_from_the_text() {
        let mut s = State::default();
        update(&mut s, Message::LicencesOpened("a\r\nb\r\n".into()));
        assert_eq!(s.active_doc().content(), "a\nb\n");
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf);
    }

    #[test]
    fn the_licences_that_are_open_are_shown_again_and_not_opened_twice() {
        let mut s = State::default();
        update(&mut s, Message::Edited("mine".into()));
        open_licences(&mut s);
        assert_eq!(s.docs.len(), 2, "a tab with text in it stays");
        update(&mut s, Message::Edited("changed".into()));
        update(&mut s, Message::TabSelected(0));
        open_licences(&mut s);
        assert_eq!(s.docs.len(), 2);
        assert_eq!(s.active, 1);
        assert_eq!(s.active_doc().content(), "changed", "what was typed stays");
    }

    #[test]
    fn licences_saved_as_a_file_are_a_file_like_any_other() {
        let mut s = State::default();
        open_licences(&mut s);
        let id = s.active_doc().id;
        let fx = save_as(&mut s, id, "/tmp/mine.txt");
        update(&mut s, write_done(&fx));
        assert_eq!(s.active_doc().title(), "mine.txt");
        open_licences(&mut s);
        assert_eq!(
            s.docs.len(),
            2,
            "the app's own text again, in a tab of its own"
        );
        assert_eq!(s.active_doc().title(), "THIRD-PARTY-LICENSES.txt");
    }

    #[test]
    fn asking_for_the_licences_calls_off_quitting_and_closing_their_tab() {
        let mut s = State::default();
        open_licences(&mut s);
        let id = s.active_doc().id;
        s.pending_close.push(id);
        s.pending_quit = Some(vec![id]);
        open_licences(&mut s);
        assert_eq!(s.pending_quit, None);
        assert!(s.pending_close.is_empty());

        let mut s = State {
            pending_quit: Some(vec![]),
            ..State::default()
        };
        let effects = open_licences(&mut s);
        assert!(!effects.contains(&Effect::Quit), "{effects:?}");
        assert_eq!(s.pending_quit, None);
    }
}
