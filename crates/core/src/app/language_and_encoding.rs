//! The language and the encoding of a tab in the core (#32, #50): what the `Language:` picker in
//! the controls bar and the encoding picker in the status bar choose for the active document.
//! [`apply`](super::apply) hands each of their messages to one function here. "Reopen as…" reads
//! the file again and is not here.

#[cfg(doc)]
use super::Message;
use super::{Effect, State};
use crate::encoding::FileEncoding;

/// [`Message::SetLanguage`].
pub(super) fn set_language(state: &mut State, choice: Option<String>) -> Vec<Effect> {
    // The language the user picks for the *active* document. `None` goes back
    // to the detected one. `Some(name)` has to be a known language, and
    // `canonical` gives the same `&'static str` for it that detection does.
    // Only the label in the status bar and the highlighting depend on this, so
    // there is no effect to return. Each document keeps its own choice, so it
    // is still there after a tab switch.
    let doc = &mut state.docs[state.active];
    doc.manual_lang = match choice {
        None => None,
        // Ignore an unknown name, which the picker never sends. It must not
        // switch back to auto-detect.
        Some(name) => notepad_syntax::canonical(&name).or(doc.manual_lang),
    };
    vec![]
}

/// [`Message::SetEncoding`].
pub(super) fn set_encoding(state: &mut State, label: String) -> Vec<Effect> {
    // The picker in the status bar always *converts*. This sets the encoding
    // for the next save, and the tab counts as unsaved while its file has
    // another one. The save fails if the encoding has no way to write one of
    // the characters. The file is not read, and an unknown label is ignored, as
    // in `SetLanguage`.
    let Some(encoding) = FileEncoding::from_label(&label) else {
        return vec![];
    };
    let doc = &mut state.docs[state.active];
    // The file's own encoding may say more than its label, such as the code of `€` (#451).
    let own = doc.file_encoding();
    doc.encoding = if own.label() == label { own } else { encoding };
    doc.revision += 1;
    vec![]
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::{Message, update};
    use super::*;
    use crate::text::EndOfLine;

    #[test]
    fn picking_gbk_for_a_file_in_it_keeps_its_euro() {
        // #451: the list has one `GBK` for both codes of `€`.
        let read = crate::Decode::Strict(enc("GBK")).decode(b"5\xA2\xE3".to_vec());
        let (text, had, _) = read.unwrap();
        let mut s = State::default();
        load(&mut s, "/tmp/price.txt", &text);
        let doc = &mut s.docs[0];
        doc.load(text, EndOfLine::Lf, had, false, None);
        for label in ["GBK", "UTF-8", "GBK"] {
            update(&mut s, Message::SetEncoding(label.into()));
        }
        assert!(!s.active_doc().dirty(), "the file has this encoding");
        assert_eq!(s.active_doc().encoding, had);
    }

    #[test]
    fn set_language_overrides_detection_without_losing_it() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "fn main() {}\n");
        assert_eq!(s.active_doc().language(), "Rust"); // auto-detected

        let fx = update(&mut s, Message::SetLanguage(Some("Python".into())));
        assert!(fx.is_empty(), "language change has no side effect");
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "override takes precedence"
        );
        assert_eq!(
            s.active_doc().detected_lang,
            "Rust",
            "detection is preserved"
        );
    }

    #[test]
    fn the_language_and_the_encoding_leave_each_other_alone() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "fn main() {}\n");
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let doc = s.active_doc();
        assert_eq!((doc.language(), doc.detected_lang), ("Python", "Rust"));
        for choice in [Some("Markdown".into()), None] {
            update(&mut s, Message::SetLanguage(choice));
            assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        }
    }

    #[test]
    fn set_language_none_reverts_to_auto_detect() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        update(&mut s, Message::SetLanguage(None));
        assert_eq!(s.active_doc().language(), "Rust");
        assert_eq!(s.active_doc().manual_lang, None);
    }

    #[test]
    fn a_language_chosen_in_the_untouched_tab_is_dropped_when_a_file_takes_its_place() {
        let mut s = State::default();
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        load(&mut s, "/tmp/main.rs", "code");
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().language(), "Rust");
    }

    #[test]
    fn plain_text_override_disables_highlighting() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Plain Text".into())));
        assert_eq!(s.active_doc().language(), "Plain Text");
    }

    #[test]
    fn unknown_language_leaves_the_current_choice_untouched() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        // A name that does not exist (the picker never sends one) must not undo the
        // user's choice.
        update(
            &mut s,
            Message::SetLanguage(Some("Definitely Not A Lang".into())),
        );
        assert_eq!(s.active_doc().language(), "Python");
    }

    #[test]
    fn language_override_is_per_tab_and_restored_on_switch() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code"); // tab 0: Rust (reuses blank)
        update(&mut s, Message::NewTab); // tab 1: blank, now active
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        assert_eq!(s.active_doc().language(), "Python");

        update(&mut s, Message::TabSelected(0));
        assert_eq!(s.active_doc().language(), "Rust", "tab 0 is unaffected");
        update(&mut s, Message::TabSelected(1));
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "tab 1's choice is restored"
        );
    }

    #[test]
    fn manual_override_survives_edits_and_save_as() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Python".into())));

        update(&mut s, Message::Edited("edited".into()));
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "editing must not replace the chosen language"
        );

        let id = s.active_doc().id;
        saved(&mut s, id, "/tmp/notes.md");
        assert_eq!(
            s.active_doc().detected_lang,
            "Markdown",
            "re-detected on save"
        );
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "saving must not replace the chosen language"
        );
    }

    #[test]
    fn set_encoding_on_a_clean_titled_tab_converts_and_marks_it_unsaved() {
        // The picker always converts, even in a clean tab that has a file: it sets
        // the encoding for the next save and the tab becomes unsaved. The file is
        // not read again. A wrongly detected encoding is corrected with `ReopenAs`.
        let mut s = State::default();
        load(&mut s, "/t/mojibake.txt", "text"); // clean, has a path
        let fx = update(&mut s, Message::SetEncoding("Windows-1252".into()));
        assert_eq!(fx, [], "a convert never reads the file");
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(
            s.active_doc().dirty(),
            "changing the save encoding marks the tab dirty"
        );
    }

    #[test]
    fn set_encoding_on_a_dirty_tab_converts_and_the_next_save_uses_it() {
        let mut s = State::default();
        load(&mut s, "/t/doc.txt", "héllo");
        update(&mut s, Message::Edited("héllo!".into())); // now dirty
        let fx = update(&mut s, Message::SetEncoding("Windows-1252".into()));
        // Converting sets the encoding without opening the file again, and the tab
        // stays unsaved.
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(s.active_doc().dirty());
        assert_eq!(fx, [], "a convert never reopens");
        // The next save uses the new encoding.
        let save = update(&mut s, Message::SaveRequested);
        assert!(
            matches!(write_file(&save), Some(Effect::WriteFile { encoding, .. }) if *encoding == enc("Windows-1252")),
            "expected WriteFile with the new encoding, got {save:?}"
        );
    }

    #[test]
    fn set_encoding_on_an_untitled_buffer_converts() {
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into())); // untitled, dirty
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        // An untitled tab converts too. Only `ReopenAs` needs a file.
        assert_eq!(s.active_doc().encoding, enc("UTF-16 LE"));
        assert!(s.active_doc().dirty());
    }

    #[test]
    fn convert_then_save_clears_the_dirty_marker() {
        let mut s = State::default();
        load(&mut s, "/t/doc.txt", "content");
        update(&mut s, Message::Edited("content!".into())); // dirty
        update(&mut s, Message::SetEncoding("Windows-1252".into())); // convert
        let id = s.active_doc().id;
        assert!(s.active_doc().dirty());
        saved(&mut s, id, "/t/doc.txt");
        assert!(
            !s.active_doc().dirty(),
            "after the save, the new encoding counts as the saved one"
        );
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
    }

    #[test]
    fn a_convert_leaves_the_eol_untouched() {
        // The encoding and the line endings have nothing to do with each other.
        // Converting must not change the line endings that the file is saved with
        // (#29).
        let mut s = State::default();
        load(&mut s, "/t/crlf.txt", "a\r\nb\r\n");
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf);
        update(&mut s, Message::Edited("a\nb\nc".into())); // dirty, still CRLF source
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf, "EOL is unchanged");
        let save = update(&mut s, Message::SaveRequested);
        assert!(
            matches!(
                write_file(&save),
                Some(Effect::WriteFile { eol: EndOfLine::Crlf, encoding, .. }) if *encoding == enc("Windows-1252")
            ),
            "the save keeps CRLF and uses the new encoding: {save:?}"
        );
    }

    #[test]
    fn unknown_encoding_label_is_ignored() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "x");
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let fx = update(&mut s, Message::SetEncoding("Not An Encoding".into()));
        assert!(fx.is_empty(), "an unknown label does nothing");
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
    }
}
