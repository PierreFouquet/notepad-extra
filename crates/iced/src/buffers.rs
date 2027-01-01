//! The editor buffers, one for each tab: a [`text_editor::Content`] stored by [`TabId`]
//! (#94, ADR-0041), with the highlighter for its text (ADR-0301). The shell speaks of
//! places in a document's text as byte offsets. Where that is in the editor is only known
//! here.
//!
//! The editor also ends a line at a `\r`, and the core does not (ADR-0027). So in text
//! with one, a place is found through the buffer's own lines.
//!
//! A buffer is changed in place when the core makes an edit, and the caret then goes
//! where the core says (#137, ADR-0252).

use crate::core::{self, TabId};
use crate::highlight::{Settings, SyntectHighlighter};
use crate::text_editor::{self, BracketHighlight, Cursor, LoneBrackets, Position};
use iced_core::text::Highlighter as _;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What the editor holds of one tab.
struct Buffer {
    content: text_editor::Content,
    highlighter: RefCell<SyntectHighlighter>,
}

impl Buffer {
    fn new(doc: &core::Document) -> Self {
        // The editor gives the highlighter the settings of each frame, so any theme will do.
        let settings = Settings {
            syntax: doc.language(),
            theme: Default::default(),
        };
        Self {
            content: text_editor::Content::with_text(doc.content()),
            highlighter: RefCell::new(SyntectHighlighter::new(&settings)),
        }
    }
}

/// The buffer of each tab. It also holds that tab's caret and scroll position.
///
/// A method that takes a document needs its buffer to hold the document's text, or the
/// text from just before the edit that is being made. [`Buffers::load`] does not: it is
/// there for a buffer that holds another text.
#[derive(Default)]
pub(crate) struct Buffers(HashMap<TabId, Buffer>);

impl Buffers {
    /// Give each of `docs` a buffer, and drop those of other tabs. A tab that has one
    /// keeps it, with its caret and scroll position. Returns whether anything was to be
    /// done: `false` means that each document had its buffer and there was no other.
    pub(crate) fn sync(&mut self, docs: &[core::Document]) -> bool {
        // The usual case (#126): as many buffers as documents, and every document has
        // one. The ids are unique, so nothing is missing and nothing is left over. That
        // is so for every message that opens or closes no tab. This runs for *every*
        // message to the core, even for each key press, so it must not build the
        // `HashSet` below.
        if self.0.len() == docs.len() && docs.iter().all(|d| self.0.contains_key(&d.id)) {
            return false;
        }
        let live: HashSet<TabId> = docs.iter().map(|d| d.id).collect();
        self.0.retain(|id, _| live.contains(id));
        for doc in docs {
            self.0.entry(doc.id).or_insert_with(|| Buffer::new(doc));
        }
        true
    }

    /// Make a new buffer for `doc`, whose text the core has replaced
    /// ([`core::Effect::TextReplaced`]). The caret is then at the start.
    pub(crate) fn load(&mut self, doc: &core::Document) {
        // The old buffer goes before the new one is made. A buffer is the largest thing in
        // the app, and two of a large file may not fit into memory.
        self.0.remove(&doc.id);
        self.0.insert(doc.id, Buffer::new(doc));
    }

    /// The buffer of tab `id`, to be drawn or asked about. There has to be one.
    pub(crate) fn get(&self, id: TabId) -> &text_editor::Content {
        &self.buffer(id).content
    }

    /// The same buffer, for what the user does in it.
    pub(crate) fn get_mut(&mut self, id: TabId) -> &mut text_editor::Content {
        let buffer = self.0.get_mut(&id);
        &mut buffer.expect("an open tab has an editor buffer").content
    }

    /// The highlighter for the text of tab `id`.
    pub(crate) fn highlighter(&self, id: TabId) -> &RefCell<SyntectHighlighter> {
        &self.buffer(id).highlighter
    }

    fn buffer(&self, id: TabId) -> &Buffer {
        self.0.get(&id).expect("an open tab has an editor buffer")
    }

    /// Do `action`, an edit of the user, in the buffer of `doc`. Returns the message with
    /// which the core makes it in the document too: the lines that the edit can have
    /// touched, with one more on each side, as they are now (ADR-0299).
    pub(crate) fn edit(
        &mut self,
        doc: &core::Document,
        action: text_editor::Action,
    ) -> core::Message {
        let content = self.get_mut(doc.id);
        let Cursor {
            position,
            selection,
        } = content.cursor();
        let other = selection.unwrap_or(position).line;
        // An edit changes the selected lines, and Backspace and Delete also the line before
        // and behind the caret. Whatever it does, the line break behind the last of them
        // stays as it is. So that one is left out, and the lines are found again from the end.
        let first = position.line.min(other).saturating_sub(1);
        let end = (position.line.max(other) + 2).min(content.line_count());
        let behind = content.line_count() - end;
        let at = |line, column| doc_offset(doc, content, Position { line, column });
        let range = at(first, 0)..at(end - 1, usize::MAX);
        content.perform(action);
        let text = content.text_of(first..content.line_count() - behind);
        core::Message::PartEdited { range, text }
    }

    /// Make the edit that the core has made to `doc` (undo, redo, replace, a text
    /// operation) in its buffer too (#137, ADR-0252). The caret is then at the end of
    /// what was inserted, until [`Buffers::reveal`] says where it goes.
    pub(crate) fn apply(&mut self, doc: &core::Document, edit: core::Edit) {
        let content = self.get_mut(doc.id);
        // The buffer still holds the text from before the edit. If that text has no
        // `\r`, its lines are those of the core's text. Then the line index finds the
        // start of the edit in O(log n), and the removed text itself tells where the end
        // is. The old text has no `\r` if neither the document now nor the removed text
        // has one. That costs a look at a flag and at the removed text, O(edit). With a
        // `\r`, both ends come from the buffer's own lines ([`cr_edit_span`], #153,
        // ADR-0027).
        let (start, removed_end, inserted) = if doc.has_cr() || edit.removed.contains('\r') {
            cr_edit_span(content, doc.content(), edit)
        } else {
            let (line, column) = doc.line_col_of(edit.at);
            let start = Position { line, column };
            (start, end_of(start, &edit.removed), edit.inserted)
        };
        splice_buffer(content, start, removed_end, inserted);
    }

    /// What is selected in `doc`, as byte offsets in its text with the caret second. If
    /// nothing is selected, both are the caret.
    pub(crate) fn selection(&self, doc: &core::Document) -> (usize, usize) {
        let editor = self.get(doc.id);
        let (caret, selection) = caret_and_selection(doc, editor);
        let (start, end) = selection.unwrap_or((caret, caret));
        // The caret can be in the middle of selected lines (#220), so ask the editor at which
        // end it is. After a triple click both ends are the clicked place, and the caret goes
        // to the end (#331).
        let Cursor {
            position: at,
            selection: anchor,
        } = editor.cursor();
        let backwards = anchor.is_some_and(|a| (at.line, at.column) < (a.line, a.column));
        if backwards {
            (end, start)
        } else {
            (start, end)
        }
    }

    /// Whether the caret is at byte `end` of `doc` and everything from `start` is
    /// selected, as [`Buffers::reveal`] leaves it.
    pub(crate) fn is_selected(&self, doc: &core::Document, start: usize, end: usize) -> bool {
        self.cursor_at(doc, start, end) == self.get(doc.id).cursor()
    }

    /// Put the caret at byte `end` of `doc`, select everything from `start`, and bring
    /// the caret into view. An offset inside a `\r\n` or `\n\r`, where the caret
    /// cannot be, moves so that the selection covers it (#153).
    pub(crate) fn reveal(&mut self, doc: &core::Document, start: usize, end: usize) {
        let cursor = self.cursor_at(doc, start, end);
        let content = self.get_mut(doc.id);
        content.move_to(cursor);
        content.show_caret();
    }

    /// Put the caret at the start of line `line`, counted from 1, and bring it into view,
    /// if only the buffer knows where the lines of `doc` are (ADR-0223). Otherwise do
    /// nothing and return `false`: then the core is to say where the line is.
    pub(crate) fn go_to_line(&mut self, doc: &core::Document, line: usize) -> bool {
        if !doc.has_cr() {
            return false;
        }
        let content = self.get_mut(doc.id);
        let line = line.clamp(1, content.line_count()) - 1;
        content.move_to(Cursor {
            position: Position { line, column: 0 },
            selection: None,
        });
        content.show_caret();
        true
    }

    /// What the status bar and the bracket highlight show for `doc`. [`Readouts`] says
    /// why this is kept and not asked for in every frame.
    ///
    /// This costs O(caret's line + selection). If the caret is beside a bracket with a
    /// partner, the way to the partner comes on top (ADR-0162). The places are found
    /// through the line index in O(log n) (#126), but if the text holds a `\r`, through the
    /// editor's lines (#153). Then only the editor knows its lines, so their numbers come
    /// from there (ADR-0223), and so does where they start (ADR-0027).
    pub(crate) fn readouts(
        &self,
        doc: &core::Document,
        found: Option<core::find::Match>,
    ) -> Readouts {
        let editor = self.get(doc.id);
        let (caret, selection) = caret_and_selection(doc, editor);
        let to_pos = |off: usize| editor_position(doc, editor, off, Round::Back);
        let status = if doc.has_cr() {
            let at = editor.cursor().position;
            let before_caret = &doc.content()[caret - at.column..caret];
            core::StatusBar {
                line: at.line + 1,
                column: before_caret.chars().count() + 1,
                lines: editor.line_count(),
                // Asked about byte 0, the core has no column to count. Its line can be
                // the whole text up to the caret.
                ..core::status(doc, 0, selection)
            }
        } else {
            core::status(doc, caret, selection)
        };
        let bracket = match selection {
            None => doc.bracket_pair(caret),
            Some(_) => None,
        };
        // The match is selected in either direction. An empty one is if the caret is at it
        // and nothing else is selected. One that ends inside a `\r\n`, where the caret
        // cannot be, is selected as `reveal` leaves it (#714).
        let on_match = found.is_some_and(|m| {
            selection == Some((m.start, m.end)) || self.is_selected(doc, m.start, m.end)
        });
        Readouts {
            status,
            on_match,
            bracket: bracket.map(|m| BracketHighlight {
                here: to_pos(m.here),
                partner: to_pos(m.partner),
            }),
            line_starts: doc.has_cr().then(|| editor.line_starts()),
        }
    }

    /// The caret at byte `end`, with everything from `start` selected.
    fn cursor_at(&self, doc: &core::Document, start: usize, end: usize) -> Cursor {
        let editor = self.get(doc.id);
        let round = |back| if back { Round::Back } else { Round::Forward };
        Cursor {
            position: editor_position(doc, editor, end, round(end < start)),
            selection: (start != end)
                .then(|| editor_position(doc, editor, start, round(start < end))),
        }
    }
}

/// What [`crate::Shell::view`] shows that depends on the text or the caret. It is
/// worked out **once after a message**, and `view` only reads it (#126, ADR-0162).
///
/// `view` runs after every batch of messages, also after one step of the wheel. So it must
/// not work this out itself: [`core::Document::bracket_pair`] walks from the caret to the
/// matching bracket, which can be at the other end of the document. (The caret blinks every
/// 500 ms. That only runs the `draw` of the widgets that are there, and not `view`.)
///
/// The caret only moves in `Shell::dispatch` and in what it calls, through
/// `Content::perform` or [`Buffers`]. The document, the active tab, the language and
/// the encoding only change through `apply_core`. So `Shell::update` works this out
/// again after every message that can change any of them, and not after the others
/// (see there).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Readouts {
    /// What the status bar shows for the active document (#37/#55).
    pub(crate) status: core::StatusBar,
    /// The bracket pair next to the caret (#41), in the widget's coordinates. `None` if
    /// [`core::Document::bracket_pair`] gives none, or if something is selected (#363).
    pub(crate) bracket: Option<BracketHighlight>,
    /// Whether the current match of the find bar is what is selected. Only then does the
    /// bar show its number (#714).
    pub(crate) on_match: bool,
    /// Where the editor's lines start in the text, if it holds a `\r`. Otherwise `None`: then the
    /// document has the same lines.
    line_starts: Option<Arc<[usize]>>,
}

impl Readouts {
    /// The brackets of `doc` that the editor marks as those without a partner (#658, ADR-0289).
    /// `doc` is the document that these readouts were made for.
    pub(crate) fn lone_brackets<'a>(&'a self, doc: &'a core::Document) -> LoneBrackets<'a> {
        LoneBrackets {
            offsets: doc.lone_brackets(),
            line_starts: self.line_starts.as_deref().unwrap_or(doc.line_starts()),
            spare_list_numbers: doc.spares_list_numbers(),
        }
    }
}

/// The (line, byte column) just after `text`, if `text` begins at `start`. Only for
/// text without a `\r`, where the core and the buffer have the same lines.
fn end_of(start: Position, text: &str) -> Position {
    match text.rfind('\n') {
        None => Position {
            line: start.line,
            column: start.column + text.len(),
        },
        Some(last) => Position {
            line: start.line + text.matches('\n').count(),
            column: text.len() - last - 1,
        },
    }
}

/// Where [`editor_position`] puts an offset between the two bytes of a line ending
/// (`\r\n`, `\n\r`), where the caret cannot be (#153).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Round {
    /// At the end of the line's text. This is for the start of a selection, which then
    /// still covers the offset.
    Back,
    /// At the start of the next line. This is for the end of a selection, or a caret.
    Forward,
}

/// The position in `editor` of byte `offset` of `doc`'s text, which is the text
/// `editor` holds. Without a `\r`, both have the same lines, and the line index finds
/// the place in O(log n) (#126). With a `\r`, only the buffer knows its own lines (#153,
/// ADR-0027). With the line index, the caret could land past the end of a line, and the next
/// key press would panic inside cosmic-text.
fn editor_position(
    doc: &core::Document,
    editor: &text_editor::Content,
    offset: usize,
    round: Round,
) -> Position {
    if !doc.has_cr() {
        let (line, column) = doc.line_col_of(offset);
        return Position { line, column };
    }
    match editor.position_of(offset) {
        (position, 0) => position,
        (position, _) if round == Round::Back => position,
        (position, _) => Position {
            line: position.line + 1,
            column: 0,
        },
    }
}

/// The byte offset in `doc`'s text of `position` in `editor`, which holds that text. It
/// is the reverse of [`editor_position`] and has the same two ways (#153).
fn doc_offset(doc: &core::Document, editor: &text_editor::Content, position: Position) -> usize {
    if doc.has_cr() {
        editor.offset_of(position)
    } else {
        doc.offset_at(position.line, position.column)
    }
}

/// Where the caret is, and what is selected if anything is, as byte offsets in `doc`'s
/// text, which `editor` holds. The selection goes from its start to its end. The caret
/// can be in the middle of it, for example after a triple-click (#220).
fn caret_and_selection(
    doc: &core::Document,
    editor: &text_editor::Content,
) -> (usize, Option<(usize, usize)>) {
    let offset = |position| doc_offset(doc, editor, position);
    let selection = editor
        .selection_bounds()
        .map(|(start, end)| (offset(start), offset(end)));
    (offset(editor.cursor().position), selection)
}

/// Where an edit goes in a buffer that still holds the text from before it, for text
/// with a `\r` (#153): the start, the end of the text to remove, and the text to
/// insert. Both positions come from the buffer's own lines
/// ([`text_editor::Content::position_of`]), because the core's line index does not know
/// the breaks at `\r`.
///
/// The core compares bytes, so an edit can begin or end between the two bytes of a
/// `\r\n` or `\n\r`, where the caret cannot be. Then the whole line ending is replaced,
/// and the byte of it that should stay is inserted again. That byte is read from
/// `text`, the core's text after the edit: before `edit.at` and after the inserted text
/// nothing has changed.
fn cr_edit_span(
    content: &text_editor::Content,
    text: &str,
    edit: core::Edit,
) -> (Position, Position, String) {
    let (start, back) = content.position_of(edit.at);
    let removed_to = edit.at + edit.removed.len();
    let (removed_end, ahead) = match content.position_of(removed_to) {
        (end, 0) => (end, 0),
        (end, _) => {
            let next = Position {
                line: end.line + 1,
                column: 0,
            };
            (next, content.offset_of(next) - removed_to)
        }
    };
    let inserted_to = edit.at + edit.inserted.len();
    let inserted = [
        &text[edit.at - back..edit.at],
        edit.inserted.as_str(),
        &text[inserted_to..inserted_to + ahead],
    ]
    .concat();
    (start, removed_end, inserted)
}

/// Replace the text from `start` to `removed_end` in the buffer with `inserted`
/// (ADR-0252). Both positions are those from before the edit. The caret is then at the
/// end of `inserted`, until the core's [`core::Effect::RevealRange`] says where it goes.
fn splice_buffer(
    content: &mut text_editor::Content,
    start: Position,
    removed_end: Position,
    inserted: String,
) {
    content.move_to(Cursor {
        position: removed_end,
        selection: (removed_end != start).then_some(start),
    });
    content.perform(text_editor::Action::Edit(if inserted.is_empty() {
        text_editor::Edit::Delete
    } else {
        text_editor::Edit::Paste(Arc::new(inserted))
    }));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::content_of;
    use proptest::test_runner::TestCaseError;
    use proptest::{prop_assert, prop_assert_eq};

    /// Check where `editor`, which holds the text of `doc`, has its caret and selection,
    /// against the text itself. `shown` names the step that led here. For the random test
    /// of the shell.
    pub(crate) fn check_places(
        doc: &core::Document,
        editor: &text_editor::Content,
        shown: &str,
    ) -> Result<(), TestCaseError> {
        let text = editor.text();
        let caret = editor.cursor().position;
        // The caret has to give an offset in the core's text that splits
        // its line just where the caret does, and that offset has to give
        // the same position again (#153).
        let offset = doc_offset(doc, editor, caret);
        let line = editor.line(caret.line).expect("the caret's line");
        prop_assert!(text.is_char_boundary(offset), "after {}", shown);
        prop_assert!(
            text[..offset].ends_with(&line.text[..caret.column]),
            "after {}",
            shown
        );
        prop_assert!(
            text[offset..].starts_with(&line.text[caret.column..]),
            "after {}",
            shown
        );
        prop_assert_eq!(
            editor_position(doc, editor, offset, Round::Forward),
            caret,
            "after {}",
            shown
        );
        // What counts as selected is the text that the editor would copy
        // (#220). It copies every line ending as `\n`, so with a `\r` in
        // the text, compare without the line endings.
        let breaks: &[char] = if doc.content().contains('\r') {
            &['\r', '\n']
        } else {
            &[]
        };
        let (_, selection) = caret_and_selection(doc, editor);
        let selected = selection.map_or("", |(start, end)| &text[start..end]);
        let no_breaks = |s: &str| s.replace(breaks, "");
        prop_assert_eq!(
            no_breaks(selected),
            no_breaks(&editor.selection().unwrap_or_default()),
            "after {}",
            shown
        );
        Ok(())
    }

    /// A buffer that holds `text`, with the caret at `line` and `column`.
    fn buffer_at(text: &str, (line, column): (usize, usize)) -> text_editor::Content {
        let mut content = content_of(text);
        content.move_to(Cursor {
            position: Position { line, column },
            selection: None,
        });
        content
    }

    fn core_edit(at: usize, removed: &str, inserted: &str) -> core::Edit {
        core::Edit {
            at,
            removed: removed.to_string(),
            inserted: inserted.to_string(),
        }
    }

    #[test]
    fn syncing_says_whether_anything_was_to_be_done() {
        // The shell drops the questions about closed tabs only then, and not for every
        // key press (#126).
        let mut state = core::State::default();
        let mut buffers = Buffers::default();
        assert!(buffers.sync(&state.docs), "the first buffer");
        assert!(!buffers.sync(&state.docs));
        let first = state.active_doc().id;
        let _ = core::update(&mut state, core::Message::NewTab);
        assert!(buffers.sync(&state.docs), "a new tab");
        assert!(!buffers.sync(&state.docs));
        let _ = core::update(&mut state, core::Message::TabClosed(first));
        assert!(buffers.sync(&state.docs), "a closed tab");
        assert!(!buffers.sync(&state.docs));
    }

    #[test]
    fn the_editor_buffers_are_put_right_whenever_they_do_not_match_the_documents() {
        // `sync` runs with every message to the core (#126). It does nothing when there
        // is already one buffer for each document, and only then. This test breaks that
        // in each possible way. In the app, a new tab leaves a buffer missing.
        let mut state = core::State::default();
        let first = state.active_doc().id;
        let _ = core::update(&mut state, core::Message::NewTab);
        let second = state.active_doc().id;
        let ids = |buffers: &Buffers| {
            let mut ids: Vec<TabId> = buffers.0.keys().copied().collect();
            ids.sort_unstable();
            ids
        };
        let with_text = |text| Buffer {
            content: content_of(text),
            ..Buffer::new(&state.docs[0])
        };
        let mut buffers = Buffers::default();
        buffers.sync(&state.docs);
        assert_eq!(ids(&buffers), vec![first, second]);

        // A buffer without a document is removed.
        buffers.0.insert(u64::MAX, with_text("ghost"));
        assert!(buffers.sync(&state.docs));
        assert_eq!(
            ids(&buffers),
            vec![first, second],
            "a buffer without a document is removed"
        );

        // A missing buffer is made again from the document's text.
        buffers.0.remove(&first);
        assert!(buffers.sync(&state.docs));
        assert_eq!(
            ids(&buffers),
            vec![first, second],
            "a missing buffer is made again"
        );

        // As many buffers as documents, but one belongs to no document and one is
        // missing. Comparing only the numbers would not notice that.
        buffers.0.remove(&first);
        buffers.0.insert(u64::MAX, with_text("stray"));
        assert!(buffers.sync(&state.docs));
        assert_eq!(
            ids(&buffers),
            vec![first, second],
            "a buffer of no document is noticed although the number is right"
        );
        assert_eq!(
            buffers.get(first).text().trim_end(),
            "",
            "the buffer has the text of the (blank) document, not of the extra buffer"
        );
    }

    #[test]
    fn splicing_an_edit_rewrites_exactly_its_span() {
        // Replace over several lines, delete over several lines, insert lines:
        // afterwards the buffer holds exactly the core's text.
        let cases = [
            ("abc\ndef\nghi", core_edit(1, "bc\nd", "X")),
            ("abc\ndef\nghi", core_edit(2, "c\ndef\ng", "")),
            ("abc\ndef", core_edit(3, "", "\nnew\nlines")),
            ("abc", core_edit(0, "abc", "x\ny")),
            ("", core_edit(0, "", "fresh")),
            ("tab\tsé\nש", core_edit(4, "sé", "SÉ")),
        ];
        for (text, edit) in cases {
            let mut expected = text.to_string();
            edit.apply(&mut expected);
            let mut content = content_of(text);
            let (line, column) = core::find::line_col_of(&expected, edit.at);
            let start = Position { line, column };
            let removed_end = end_of(start, &edit.removed);
            splice_buffer(&mut content, start, removed_end, edit.inserted.clone());
            assert_eq!(content.text(), expected, "{edit:?} on {text:?}");
        }
    }

    #[test]
    fn splicing_an_edit_into_text_with_a_cr_follows_the_buffers_own_lines() {
        // The editor ends a line at a lone `\r`, and takes `\r\n` and `\n\r` as one
        // line ending each. So the place of the edit has to come from the buffer's own
        // lines. The core can end an edit in the middle of such a pair, where the caret
        // cannot be. Then the whole line ending is replaced (#153).
        let cases = [
            // Lone CRs (a CR-only file): the edit is on the editor's line 2.
            ("one\rtwo\rthree", core_edit(8, "three", "3")),
            // Removes the `\n` of a `\r\n`, so it begins inside the line ending.
            ("one\r\ntwo", core_edit(4, "\n", " ")),
            // Removes the `\r` of a `\r\n`, so it ends inside the line ending.
            ("one\r\ntwo", core_edit(3, "\r", "")),
            // Inserts between the two bytes of a `\n\r`.
            ("a\n\rb", core_edit(2, "", "X")),
            // Begins inside one `\r\n` and ends inside the next.
            ("a\r\n\r\nb", core_edit(2, "\n\r", "")),
            (
                "mixed\r\nendings\nhere\rand\n\rthere",
                core_edit(15, "here\rand", "H"),
            ),
            ("x\ry\rz", core_edit(1, "\r", "\n\r\n")),
        ];
        for (text, edit) in cases {
            let mut expected = text.to_string();
            edit.apply(&mut expected);
            let mut content = content_of(text);
            let (start, removed_end, inserted) = cr_edit_span(&content, &expected, edit.clone());
            splice_buffer(&mut content, start, removed_end, inserted);
            assert_eq!(content.text(), expected, "{edit:?} on {text:?}");
        }

        // The buffer's lines depend on how the text was typed, and not only on the
        // text. Enter at the start of "b" leaves `\r` and `\n` as two line endings. So
        // offset 2 begins a line here. If the buffer were built from "a\r\nb", offset 2
        // would be inside one `\r\n`.
        let mut content = buffer_at("a\rb", (1, 0));
        content.perform(text_editor::Action::Edit(text_editor::Edit::Enter));
        assert_eq!(content.text(), "a\r\nb");
        assert_eq!(content.line_count(), 3);
        let (start, removed_end, inserted) = cr_edit_span(&content, "a\rb", core_edit(2, "\n", ""));
        assert_eq!(
            (start, removed_end, inserted.as_str()),
            (
                Position { line: 1, column: 0 },
                Position { line: 2, column: 0 },
                ""
            )
        );
        splice_buffer(&mut content, start, removed_end, inserted);
        assert_eq!(content.text(), "a\rb");
    }

    /// The lines that an edit touched, and one more on each side. That is all that the core
    /// gets and compares, however long the text is (ADR-0299).
    #[test]
    fn an_edit_hands_over_only_the_lines_around_it() {
        use text_editor::Edit;
        let place = |line, column| Position { line, column };
        let paste = |text: &str| Edit::Paste(Arc::new(text.into()));
        // Each line starts at twice its number.
        let all = "0\n1\n2\n3\n4\n5";
        for (caret, selection, edit, range, text) in [
            (place(3, 0), None, Edit::Backspace, 4..9, "23\n4"),
            (place(3, 1), None, Edit::Delete, 4..9, "2\n34"),
            (place(3, 1), None, Edit::Insert('x'), 4..9, "2\n3x\n4"),
            (place(3, 1), None, paste("x\ny"), 4..9, "2\n3x\ny\n4"),
            (place(1, 0), Some(place(3, 1)), Edit::Delete, 0..9, "0\n\n4"),
            (place(3, 1), Some(place(1, 0)), Edit::Delete, 0..9, "0\n\n4"),
            (place(0, 0), None, Edit::Enter, 0..3, "\n0\n1"),
            (place(5, 1), None, Edit::Enter, 8..11, "4\n5\n"),
        ] {
            let mut state = core::State::default();
            let _ = core::update(&mut state, core::Message::Edited(all.into()));
            let mut buffers = Buffers::default();
            buffers.sync(&state.docs);
            let doc = state.active_doc();
            buffers.get_mut(doc.id).move_to(Cursor {
                position: caret,
                selection,
            });
            let shown = format!("{edit:?} at {caret:?}");
            let sent = buffers.edit(doc, text_editor::Action::Edit(edit));
            let text = text.into();
            assert_eq!(sent, core::Message::PartEdited { range, text }, "{shown}");
        }
    }

    /// To list where the editor's lines start, all of them are gone through after each edit. So
    /// it is done only for text with a `\r` (ADR-0027).
    #[test]
    fn the_editors_lines_are_listed_only_for_text_with_a_cr() {
        for (text, listed) in [("a\n(", None), ("a\r(", Some(&[0, 2][..]))] {
            let mut state = core::State::default();
            let _ = core::update(&mut state, core::Message::SetLanguage(Some("Rust".into())));
            let _ = core::update(&mut state, core::Message::Edited(text.into()));
            let mut buffers = Buffers::default();
            buffers.sync(&state.docs);
            let readouts = buffers.readouts(state.active_doc(), state.find.current);
            assert_eq!(readouts.line_starts.as_deref(), listed, "{text:?}");
        }
    }
}
