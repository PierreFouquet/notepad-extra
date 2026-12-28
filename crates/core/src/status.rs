//! What the status bar shows (#37): line and column of the caret, how much is
//! selected, how long the document is, its line endings and its encoding.
//!
//! All the counting is done here, from the [`Document`] and the caret and selection
//! (ADR-0004). The shell only turns its cursor into byte offsets and draws the
//! [`StatusBar`] it gets back.
//!
//! If the text holds a `\r`, only the editor knows its lines. The shell then puts the
//! editor's numbers in place of the line, the column and the number of lines (ADR-0223).
//!
//! Columns and lengths are counted in **characters**, not bytes, so an emoji is one
//! column (ADR-0126).

use crate::document::Document;
use crate::find;

/// Everything the status bar shows for one document, caret and selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusBar {
    /// Line of the caret, counted from 1.
    pub line: usize,
    /// Column of the caret, counted from 1 in characters.
    pub column: usize,
    /// Number of selected characters, `0` without a selection.
    pub selection: usize,
    /// Number of characters in the document.
    pub chars: usize,
    /// Number of words in the document (#55), found by the Unicode rules (UAX #29,
    /// ADR-0022): each Chinese character is a word, and `don't` is one word.
    pub words: usize,
    /// Number of lines. A line break at the end starts one more, empty line, as in
    /// [`find::line_count`].
    pub lines: usize,
    /// Line endings: `"LF"` or `"CRLF"`.
    pub eol: &'static str,
    /// Encoding of the document, such as `"UTF-8"` or `"Windows-1252"`, from
    /// [`crate::FileEncoding::label`]. An encoding that was guessed and is not in
    /// the list is shown by its official name (#50).
    pub encoding: String,
    /// Language, such as `"Rust"` or `"Plain Text"`.
    pub language: &'static str,
}

/// The [`StatusBar`] for `doc`, with the caret at byte `caret` and the bytes between the
/// two ends of `selection` selected. The caret can be anywhere, because a triple-click
/// selects the line around it (#220).
///
/// Any offsets are allowed: they are moved to a character boundary inside the text,
/// so this never panics. If both ends of the selection are the same, it is empty and
/// gives `selection: 0`.
///
/// It costs O(caret's line + selection) (#126).
pub fn status(doc: &Document, caret: usize, selection: Option<(usize, usize)>) -> StatusBar {
    // The shell calls this after almost every message, so nothing here may go through
    // the whole document (#126): the totals and the line starts are kept ready in
    // `doc`. Only the caret's line and the selection are read.
    let text = doc.content();
    let (line, column) = char_position(doc, caret);
    StatusBar {
        line: line + 1,
        column: column + 1,
        selection: selection.map_or(0, |(a, b)| char_span(text, a, b)),
        chars: doc.char_count(),
        words: doc.word_count(),
        lines: doc.line_count(),
        eol: doc.eol.label(),
        encoding: doc.encoding.label().to_string(),
        language: doc.language(),
    }
}

/// The line and the column of byte `offset`, both counted from 0. The column is in
/// characters, while [`Document::line_col_of`] gives it in bytes. The line comes
/// from the document's line index, and only the caret's own line is read (#126).
fn char_position(doc: &Document, offset: usize) -> (usize, usize) {
    let text = doc.content();
    let offset = find::floor_boundary(text, offset);
    let (line, _) = doc.line_col_of(offset);
    let column = text[doc.line_start(line)..offset].chars().count();
    (line, column)
}

/// Number of characters between the bytes `a` and `b`, in either order. Both are
/// moved to a character boundary first.
fn char_span(text: &str, a: usize, b: usize) -> usize {
    let lo = find::floor_boundary(text, a.min(b));
    let hi = find::floor_boundary(text, a.max(b));
    text[lo..hi].chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileEncoding;
    use crate::text::EndOfLine;
    use proptest::prelude::*;

    /// A document with this text, `\n` line endings and plain text as its language.
    fn doc(content: &str) -> Document {
        doc_with(content, EndOfLine::Lf, "Plain Text")
    }

    fn doc_with(content: &str, eol: EndOfLine, language: &'static str) -> Document {
        let mut d = Document::blank(1);
        d.load(
            content.to_string(),
            eol,
            FileEncoding::default(),
            false,
            None,
        );
        d.detected_lang = language;
        d
    }

    #[test]
    fn empty_document_starts_at_line_one_column_one() {
        let s = status(&doc(""), 0, None);
        assert_eq!(s.line, 1);
        assert_eq!(s.column, 1);
        assert_eq!(s.selection, 0);
        assert_eq!(s.chars, 0);
        assert_eq!(s.lines, 1);
    }

    #[test]
    fn caret_reports_one_based_line_and_column() {
        let text = "one\ntwo\nthree";
        // Byte 6 is after "tw" in "two", so line 2, column 3.
        let s = status(&doc(text), 6, None);
        assert_eq!((s.line, s.column), (2, 3));
        // Start of line 2.
        assert_eq!(status(&doc(text), 4, None).line, 2);
        assert_eq!(status(&doc(text), 4, None).column, 1);
    }

    #[test]
    fn column_counts_characters_not_bytes() {
        // "😀" has four bytes. The caret right after it is in column 2, not 5.
        let text = "😀x";
        let after_emoji = "😀".len(); // 4
        let s = status(&doc(text), after_emoji, None);
        assert_eq!(s.column, 2);
        // At the end of "😀x" it is in column 3.
        assert_eq!(status(&doc(text), text.len(), None).column, 3);
    }

    #[test]
    fn selection_length_counts_characters_and_is_order_independent() {
        let text = "héllo"; // 5 characters, 6 bytes: 'é' has two
        let end = text.len();
        assert_eq!(status(&doc(text), end, Some((0, end))).selection, 5);
        // The other way round it is just as long.
        assert_eq!(status(&doc(text), 0, Some((end, 0))).selection, 5);
        // An empty selection counts nothing.
        assert_eq!(status(&doc(text), 3, Some((3, 3))).selection, 0);
        // No selection at all.
        assert_eq!(status(&doc(text), 3, None).selection, 0);
    }

    #[test]
    fn a_selection_around_the_caret_counts_in_full() {
        // After a triple-click on "wörter" the caret is inside the line (#220).
        let text = "zwölf\nwörter\nhier";
        let line = (7, 14);
        assert_eq!(&text[line.0..line.1], "wörter");
        let s = status(&doc(text), 8, Some(line));
        assert_eq!(s.selection, 6);
        assert_eq!((s.line, s.column), (2, 2));
    }

    #[test]
    fn document_length_and_line_count() {
        let text = "a\nbb\nccc"; // 8 chars, 3 lines
        let s = status(&doc(text), 0, None);
        assert_eq!(s.chars, 8);
        assert_eq!(s.lines, 3);
    }

    #[test]
    fn word_count_is_unicode_aware() {
        // Words with spaces and line breaks between them.
        assert_eq!(status(&doc("hello world"), 0, None).words, 2);
        assert_eq!(status(&doc("one\ntwo\nthree"), 0, None).words, 3);
        // Punctuation ends a word, which splitting at spaces would not do. An
        // apostrophe inside a word does not.
        assert_eq!(status(&doc("a,b,c"), 0, None).words, 3);
        assert_eq!(status(&doc("don't stop"), 0, None).words, 2);
        // Punctuation and spaces on their own are not words.
        assert_eq!(status(&doc("  ...  "), 0, None).words, 0);
        assert_eq!(status(&doc(""), 0, None).words, 0);
        // Each Chinese character is a word, although there are no spaces.
        assert_eq!(status(&doc("你好"), 0, None).words, 2);
    }

    #[test]
    fn trailing_newline_counts_a_final_empty_line() {
        let text = "a\n";
        let s = status(&doc(text), text.len(), None);
        assert_eq!(s.lines, 2);
        assert_eq!(s.line, 2); // the caret is on the empty last line
        assert_eq!(s.column, 1);
    }

    #[test]
    fn eol_encoding_and_language_pass_through() {
        let s = status(&doc_with("x", EndOfLine::Crlf, "Rust"), 0, None);
        assert_eq!(s.eol, "CRLF");
        assert_eq!(s.language, "Rust");
        assert_eq!(s.encoding, "UTF-8");

        // A chosen language counts before the one that was found.
        let mut d = doc_with("x", EndOfLine::Lf, "Rust");
        d.manual_lang = Some("Python");
        d.encoding = FileEncoding::from_label("Windows-1252").unwrap();
        let s = status(&d, 0, None);
        assert_eq!(s.eol, "LF");
        assert_eq!(s.language, "Python");
        assert_eq!(s.encoding, "Windows-1252");
    }

    #[test]
    fn out_of_range_and_mid_char_offsets_are_clamped_never_panic() {
        let text = "abé"; // 'é' is bytes 2..4
        // A caret far past the end goes to the end of the text.
        let s = status(&doc(text), 999, Some((999, 1000)));
        assert_eq!(s.column, 4); // after 3 characters
        assert_eq!(s.selection, 0); // both ends are in the same place
        // Inside 'é' the caret goes to its start: column 3, and no panic.
        assert_eq!(status(&doc(text), 3, None).column, 3);
        // Inside 'é' the end of a selection goes to its start too.
        assert_eq!(status(&doc(text), 3, Some((0, 3))).selection, 2);
    }

    proptest! {
        /// `status` never panics, whatever the text and the offsets, and its
        /// numbers fit together: the caret's line exists, and no more is selected
        /// than there is.
        #[test]
        fn the_status_bar_counts_no_more_than_the_text_has(
            text in ".{0,300}",
            caret in 0usize..400,
            selection in proptest::option::of((0usize..400, 0usize..400)),
        ) {
            let d = doc(&text);
            let s = status(&d, caret, selection);
            prop_assert!(s.line >= 1);
            prop_assert!(s.column >= 1);
            prop_assert_eq!(s.chars, text.chars().count());
            prop_assert_eq!(s.lines, find::line_count(&text));
            prop_assert!(s.line <= s.lines);
            prop_assert!(s.selection <= s.chars);
            // Every word has at least one character and words do not overlap, so
            // there are never more words than characters.
            prop_assert!(s.words <= s.chars);
            prop_assert_eq!(s.eol, "LF");
            prop_assert_eq!(s.encoding, "UTF-8");
        }
    }
}
