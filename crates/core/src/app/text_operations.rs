//! The text operations in the core (#54): sorting lines, changing case, indenting and
//! the rest. [`apply`](super::apply) hands their message to [`run`] here. What each one
//! does to a text is in [`crate::textops`].

use super::{Effect, State, rewrite};
use crate::history;

/// Run a text operation (#54) in the active document, as one undo step.
/// `selection` is what is selected in the editor, as bytes with the caret second. If both
/// are the same, that is the caret. What the operation changes then, and what is selected
/// afterwards, is up to [`crate::textops::apply_to`]. If it changes nothing, there is no
/// undo step and no effect.
pub(super) fn run(
    state: &mut State,
    op: crate::textops::TextOp,
    selection: (usize, usize),
) -> Vec<Effect> {
    let content = state.docs[state.active].content();
    let applied = crate::textops::apply_to(content, op, selection);
    if applied.content == *content {
        return vec![];
    }
    let edit = history::diff(content, &applied.content);
    rewrite(state, applied.content, edit, None, applied.selection)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::{Message, update};
    use super::*;

    /// Run `op` on the whole active document, without a selection.
    fn text_op(state: &mut State, op: crate::textops::TextOp) -> Vec<Effect> {
        update(
            state,
            Message::TextOperation {
                op,
                selection: (0, 0),
            },
        )
    }

    const SORT_ASC: crate::textops::TextOp = crate::textops::TextOp::SortLines {
        descending: false,
        case_insensitive: false,
    };

    #[test]
    fn text_operation_rewrites_the_whole_document_and_marks_it_dirty() {
        let mut s = State::default();
        update(&mut s, Message::Edited("banana\napple\ncherry".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/a.txt");
        assert!(!s.active_doc().dirty());

        let fx = text_op(&mut s, SORT_ASC);
        assert_eq!(s.active_doc().content(), "apple\nbanana\ncherry");
        assert!(s.active_doc().dirty());
        // The window title gets its dirty marker too.
        assert!(
            fx.contains(&Effect::SetTitle {
                title: "a.txt".into(),
                dirty: true,
            }),
            "{fx:?}"
        );
    }

    #[test]
    fn text_operation_is_a_single_undo_step_that_restores_exactly() {
        let mut s = State::default();
        update(&mut s, Message::Edited("banana\napple\ncherry".into()));
        text_op(&mut s, SORT_ASC);
        assert_eq!(s.active_doc().content(), "apple\nbanana\ncherry");
        // One undo brings back the text from before the sort.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "banana\napple\ncherry");
    }

    #[test]
    fn a_no_op_text_operation_records_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("apple\nbanana".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/a.txt");
        // The lines are already sorted, so nothing changes: no effect, and the tab
        // stays clean.
        let fx = text_op(&mut s, SORT_ASC);
        assert!(fx.is_empty());
        assert!(!s.active_doc().dirty());
        // There is no undo step for it either, so Undo takes back the edit before
        // it, and the text is empty.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "");
    }

    #[test]
    fn text_operation_on_a_selection_reveals_the_transformed_span() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello world".into()));
        // Only "world" (bytes 6..11) becomes upper case.
        let fx = update(
            &mut s,
            Message::TextOperation {
                op: crate::textops::TextOp::Uppercase,
                selection: (6, 11),
            },
        );
        assert_eq!(s.active_doc().content(), "hello WORLD");
        // The changed text is selected again.
        assert_eq!(reveal(&fx), Some((6, 11)));
    }

    #[test]
    fn indenting_and_unindenting_keep_the_lines_selected_and_are_one_undo_step_each() {
        // #223. The selection goes from inside the first line to the start of the last.
        use crate::textops::TextOp;
        let mut s = State::default();
        let texts = [
            "one\n\ntwo\nsix",
            "\tone\n\n\ttwo\nsix",
            "\t\tone\n\n\t\ttwo\nsix",
        ];
        update(&mut s, Message::Edited(texts[0].into()));
        let mut selection = (1, 9);
        let unindent = TextOp::Unindent { width: 4 };
        for (op, want, selected) in [
            (TextOp::Indent, texts[1], (0, 11)),
            (TextOp::Indent, texts[2], (0, 13)),
            (unindent, texts[1], (0, 11)),
        ] {
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want);
            selection = reveal(&fx).unwrap();
            assert_eq!(selection, selected);
        }
        for want in [texts[2], texts[1], texts[0]] {
            update(&mut s, Message::Undo);
            assert_eq!(s.active_doc().content(), want);
        }
        // Nothing to take away is no step, and the selection stays as it is.
        let selection = (1, 9);
        let op = unindent;
        assert_eq!(update(&mut s, Message::TextOperation { op, selection }), []);
        update(&mut s, Message::Redo);
        assert_eq!(s.active_doc().content(), texts[1]);
    }

    #[test]
    fn unindenting_the_line_of_the_caret_is_one_undo_step() {
        // #223
        let mut s = State::default();
        update(&mut s, Message::Edited("\ta\n\t\tb\n\tc".into()));
        let op = crate::textops::TextOp::Unindent { width: 4 };
        for (at, want, caret) in [(6, "\ta\n\tb\n\tc", 5), (5, "\ta\nb\n\tc", 4)] {
            let selection = (at, at);
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want);
            assert_eq!(reveal(&fx), Some((caret, caret)));
        }
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "\ta\n\tb\n\tc");
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "\ta\n\t\tb\n\tc");
    }

    /// Before #289 the second tab joined the first one's step, because it only adds text
    /// right behind it.
    #[test]
    fn indenting_twice_is_two_steps_even_if_only_one_line_gets_a_tab() {
        let mut s = State::default();
        update(&mut s, Message::Edited("\nfoo".into()));
        let op = crate::textops::TextOp::Indent;
        for selection in [(0, 4), (0, 5)] {
            update(&mut s, Message::TextOperation { op, selection });
        }
        assert_eq!(s.active_doc().content(), "\n\t\tfoo");
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "\n\tfoo");
    }

    #[test]
    fn a_text_operation_ends_a_line_at_a_single_cr() {
        // Regression (#235): only `\n` ended a line here, so a file from the classic
        // Mac OS was one line. When lines change places, the endings stay where they
        // are. A line that is removed takes its own ending with it (ADR-0223).
        use crate::textops::TextOp;
        let sort_desc_ci = TextOp::SortLines {
            descending: true,
            case_insensitive: true,
        };
        let mac = "b \ra\r\rb \rC";
        // The last line ends with a `\n`, which is not one more line (ADR-0146).
        let mixed = "b \na\r\r\nb \rC\n";
        let device = "up\n\rok\n\ron\n\rok\n\r";
        for (text, op, want) in [
            (mac, SORT_ASC, "\rC\ra\rb \rb "),
            (mac, sort_desc_ci, "C\rb \rb \ra\r"),
            (mac, TextOp::ReverseLines, "C\rb \r\ra\rb "),
            (mac, TextOp::RemoveDuplicateLines, "b \ra\r\rC"),
            (mac, TextOp::RemoveBlankLines, "b \ra\rb \rC"),
            (mac, TextOp::TrimTrailingWhitespace, "b\ra\r\rb\rC"),
            ("b\ra\r", SORT_ASC, "a\rb\r"),
            (mixed, SORT_ASC, "\nC\ra\r\nb \rb \n"),
            (mixed, sort_desc_ci, "C\nb \rb \r\na\r\n"),
            (mixed, TextOp::ReverseLines, "C\nb \r\r\na\rb \n"),
            (mixed, TextOp::RemoveDuplicateLines, "b \na\r\r\nC\n"),
            (mixed, TextOp::RemoveBlankLines, "b \na\rb \rC\n"),
            (mixed, TextOp::TrimTrailingWhitespace, "b\na\r\r\nb\rC\n"),
            // The last line goes. The one before it keeps its own ending, or has none if
            // the text had none (ADR-0146).
            ("a\r \n", TextOp::RemoveBlankLines, "a\r"),
            ("a\rb\na", TextOp::RemoveDuplicateLines, "a\rb"),
            // Some devices end their lines with `\n\r`. That is one ending.
            (device, SORT_ASC, "ok\n\rok\n\ron\n\rup\n\r"),
            (device, TextOp::RemoveDuplicateLines, "up\n\rok\n\ron\n\r"),
            (device, TextOp::RemoveBlankLines, device),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            text_op(&mut s, op);
            assert_eq!(s.active_doc().content(), want, "{op:?} on {text:?}");
            if want != text {
                update(&mut s, Message::Undo);
                assert_eq!(s.active_doc().content(), text);
            }
        }
    }

    #[test]
    fn removing_lines_leaves_the_endings_of_the_others_alone() {
        // A log in which a progress display wrote over its own line with `\r`. The first
        // version of #235 took away the last ending for each removed line, so `done`
        // stood behind a `\r`: `grep` did not find it, and a terminal wrote over it.
        use crate::textops::TextOp;
        let log = "Reading\n\n\nGet:1\n10%\r40%\r100%\ndone\n\nSetting up\nerror\n";
        for (op, want) in [
            (
                TextOp::RemoveBlankLines,
                "Reading\nGet:1\n10%\r40%\r100%\ndone\nSetting up\nerror\n",
            ),
            (
                TextOp::RemoveDuplicateLines,
                "Reading\n\nGet:1\n10%\r40%\r100%\ndone\nSetting up\nerror\n",
            ),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(log.into()));
            text_op(&mut s, op);
            assert_eq!(s.active_doc().content(), want, "{op:?}");
        }
    }

    #[test]
    fn a_line_removed_from_a_selection_takes_its_ending_with_it() {
        // Regression (#235): the selection stops at the end of a line, as after
        // Shift+End. The ending of that line stayed behind and took the place of the one
        // before it, so the progress was written over `connected`.
        use crate::textops::TextOp;
        for (op, text, want, selected) in [
            (
                TextOp::RemoveDuplicateLines,
                "retry\nconnected\nretry\r 10%\r100%\nsaved\n",
                "retry\nconnected\n 10%\r100%\nsaved\n",
                (0, 15),
            ),
            (
                TextOp::RemoveBlankLines,
                "Reading\nconnected\n   \r 10%\r100%\n",
                "Reading\nconnected\n 10%\r100%\n",
                (0, 17),
            ),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            let selection = (0, text.find('\r').unwrap());
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want, "{op:?}");
            assert_eq!(reveal(&fx), Some(selected), "{op:?}");
        }
    }

    #[test]
    fn a_text_operation_on_a_selection_ends_a_line_at_a_single_cr() {
        // Regression (#235): each of these selections grew to the whole text.
        use crate::textops::TextOp;
        let text = "c\rb\ra\r\nd\r\r \re";
        for (op, selection, want, selected) in [
            // Two whole lines, up to the start of the third.
            (SORT_ASC, (0, 4), "b\rc\ra\r\nd\r\r \re", (0, 4)),
            // From inside the second line to inside the fourth.
            (TextOp::ReverseLines, (3, 8), "c\rd\ra\r\nb\r\r \re", (2, 8)),
            // Only blank lines, so that nothing is left of them.
            (TextOp::RemoveBlankLines, (9, 12), "c\rb\ra\r\nd\re", (9, 9)),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want, "{op:?} on {selection:?}");
            assert_eq!(reveal(&fx), Some(selected), "{op:?} on {selection:?}");
        }
    }

    #[test]
    fn whole_document_text_operation_does_not_reveal_a_selection() {
        // Regression (#344): nothing is selected, and the caret stays in the second line,
        // behind its first letter. Without a reveal, the shell could only guess that.
        let mut s = State::default();
        update(&mut s, Message::Edited("bananas\napple\ncherry".into()));
        let selection = (9, 9);
        let op = crate::textops::TextOp::ReverseLines;
        let fx = update(&mut s, Message::TextOperation { op, selection });
        assert_eq!(s.active_doc().content(), "cherry\napple\nbananas");
        assert_eq!(reveal(&fx), Some((8, 8)));
    }
}
