//! Small functions on strings that the core and the shell share. No files, no
//! window.

use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

/// A file's line ending. In memory the text uses `\n` only (see
/// [`EndOfLine::to_lf`]), and a save puts the file's own ending back (see
/// [`EndOfLine::join`]). Why: ADR-0021.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EndOfLine {
    /// Unix `\n`.
    #[default]
    Lf,
    /// Windows `\r\n`.
    Crlf,
}

impl EndOfLine {
    /// Tell the line ending: `CRLF` if the text contains any `\r\n`, otherwise
    /// `LF`. What that means for a file with both: ADR-0131.
    pub fn detect(content: &str) -> Self {
        if content.contains("\r\n") {
            EndOfLine::Crlf
        } else {
            EndOfLine::Lf
        }
    }

    /// Tell the line ending and turn the text into `\n` only, in one step. It takes
    /// the text by value, so nothing is copied (ADR-0123):
    ///
    /// * a text without `\r\n` is returned as it is, in the same memory;
    /// * in any other text, each `\r\n` is shortened to `\n` in place. A lone `\r`
    ///   stays. Taking out ASCII bytes cannot break UTF-8, so the check on the way
    ///   back to a `String` always passes.
    ///
    /// The result is the same as `(detect(&content), to_lf(&content))`.
    pub fn normalize(content: String) -> (Self, String) {
        if !content.contains("\r\n") {
            return (EndOfLine::Lf, content);
        }
        let mut bytes = content.into_bytes();
        // `prev` is the last byte that was kept. For a `\r` followed by a `\n`,
        // turn the kept `\r` into `\n` and drop the other one. That is the same as
        // deleting the `\r`, in one pass and without a second buffer.
        bytes.dedup_by(|next, prev| {
            if *prev == b'\r' && *next == b'\n' {
                *prev = b'\n';
                true
            } else {
                false
            }
        });
        let text = String::from_utf8(bytes).expect("removing ASCII bytes keeps UTF-8 valid");
        (EndOfLine::Crlf, text)
    }

    /// Turn every `\r\n` into `\n`, as the text is held in memory. Like
    /// [`EndOfLine::normalize`], but it only borrows the text and so copies it
    /// once.
    pub fn to_lf(content: &str) -> String {
        Self::normalize(content.to_owned()).1
    }

    /// Put this ending back into a text with `\n`, to write it to a file. `Lf`
    /// returns the borrowed `text`, and only `Crlf` builds a new one (ADR-0123).
    pub fn join(self, text: &str) -> Cow<'_, str> {
        match self {
            EndOfLine::Lf => Cow::Borrowed(text),
            EndOfLine::Crlf => Cow::Owned(text.replace('\n', "\r\n")),
        }
    }

    /// The name shown in the status bar (#37).
    pub fn label(self) -> &'static str {
        match self {
            EndOfLine::Lf => "LF",
            EndOfLine::Crlf => "CRLF",
        }
    }
}

/// The last part of a path. It splits at both `/` and `\`, so a Windows path on
/// Linux also gives the bare file name, and the other way round.
pub fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The extension of a file name without its dot, or `None` for a name without one
/// and for dotfiles such as `.bashrc`.
pub fn extension_of(path: &str) -> Option<&str> {
    let name = basename(path);
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => Some(&name[i + 1..]),
        _ => None,
    }
}

/// What a double-click at `at` in `line` selects, as its start and its end, all counted in
/// bytes. That is the word there, also right before or right behind it, or both words if
/// there is nothing between them, as in Chinese. Where no word is, it goes from the start of
/// the word before to the end of the word after, or to the ends of the line. What a word is:
/// ADR-0022.
pub fn word_at(line: &str, at: usize) -> (usize, usize) {
    let (mut before, mut touched) = (0, None);
    for (start, word) in line.unicode_word_indices() {
        let end = start + word.len();
        if end < at {
            before = start;
        } else if start <= at {
            touched = Some((touched.map_or(start, |(first, _)| first), end));
        } else {
            return touched.unwrap_or((before, end));
        }
    }
    touched.unwrap_or((before, line.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The simple versions that the faster ones are compared with (ADR-0137).
    mod reference {
        pub fn to_lf(content: &str) -> String {
            content.replace("\r\n", "\n")
        }

        pub fn join(crlf: bool, text: &str) -> String {
            if crlf {
                text.replace('\n', "\r\n")
            } else {
                text.to_string()
            }
        }
    }

    /// The places in the text are those between two characters, so a word is touched at
    /// both of its ends and everywhere in between (#307). Where no word is, the two beside it
    /// are selected.
    #[test]
    fn a_word_is_found_from_its_start_to_its_end() {
        for (line, at, selected) in [
            ("The wörter, don't", 0, "The"),
            ("The wörter, don't", 3, "The"),
            ("The wörter, don't", 4, "wörter"),
            ("The wörter, don't", 7, "wörter"),
            ("The wörter, don't", 11, "wörter"),
            ("The wörter, don't", 13, "don't"),
            ("The wörter, don't", 16, "don't"),
            ("The wörter, don't", 18, "don't"),
            ("你好", 0, "你"),
            ("你好", 3, "你好"),
            ("你好", 6, "好"),
            // No word is there.
            ("The wörter, don't", 12, "wörter, don't"),
            ("one ++ two ++ three", 5, "one ++ two"),
            ("one ++ two ++ three", 12, "two ++ three"),
            ("++ one ++", 1, "++ one"),
            ("++ one ++", 8, "one ++"),
            (" ++ ", 2, " ++ "),
            ("", 0, ""),
        ] {
            let (start, end) = word_at(line, at);
            assert_eq!(&line[start..end], selected, "{line:?} at {at}");
        }
    }

    #[test]
    fn detect_prefers_crlf_when_present() {
        assert_eq!(EndOfLine::detect("a\r\nb"), EndOfLine::Crlf);
        assert_eq!(EndOfLine::detect("a\nb"), EndOfLine::Lf);
        assert_eq!(EndOfLine::detect(""), EndOfLine::Lf);
        // A lone \r (old Mac) is not CRLF.
        assert_eq!(EndOfLine::detect("a\rb"), EndOfLine::Lf);
    }

    #[test]
    fn crlf_round_trips_through_lf_and_join() {
        let original = "line1\r\nline2\r\n";
        let eol = EndOfLine::detect(original);
        let canonical = EndOfLine::to_lf(original);
        assert_eq!(canonical, "line1\nline2\n");
        assert_eq!(eol.join(&canonical), original);
    }

    #[test]
    fn lf_join_is_identity() {
        assert_eq!(EndOfLine::Lf.join("a\nb\n"), "a\nb\n");
    }

    #[test]
    fn join_borrows_for_lf_and_owns_for_crlf() {
        // Saving a text with `\n` copies nothing: the same borrow comes back
        // (#126). Only `\r\n` needs a new text.
        let text = "a\nb\n";
        let lf = EndOfLine::Lf.join(text);
        assert!(
            matches!(lf, Cow::Borrowed(b) if std::ptr::eq(b, text)),
            "LF join must borrow the input itself, got {lf:?}"
        );
        let crlf = EndOfLine::Crlf.join(text);
        assert!(
            matches!(&crlf, Cow::Owned(s) if s == "a\r\nb\r\n"),
            "CRLF join must produce new text, got {crlf:?}"
        );
    }

    #[test]
    fn normalize_returns_an_lf_buffer_untouched_without_copying() {
        // Most files have no `\r\n`. Then loading must give back the same memory,
        // with the same pointer and capacity, and not a copy (#126).
        let mut input = String::with_capacity(64);
        input.push_str("one\ntwo\rthree\n"); // a lone \r is not CRLF and stays
        let (ptr, cap) = (input.as_ptr(), input.capacity());
        let (eol, out) = EndOfLine::normalize(input);
        assert_eq!(eol, EndOfLine::Lf);
        assert_eq!(out, "one\ntwo\rthree\n");
        assert_eq!(out.as_ptr(), ptr, "LF text must not be copied");
        assert_eq!(out.capacity(), cap, "LF text must keep its allocation");
    }

    #[test]
    fn normalize_compacts_crlf_in_place() {
        // `\r\n` is found and shortened in the same buffer, so the pointer stays
        // the same.
        let input = String::from("a\r\nb\r\n\r\nc\r\r\nd\r");
        let ptr = input.as_ptr();
        let (eol, out) = EndOfLine::normalize(input);
        assert_eq!(eol, EndOfLine::Crlf);
        // Each `\r\n` becomes `\n`. The extra `\r` before a `\r\n` and the lone one
        // at the end stay, as with `replace("\r\n", "\n")`.
        assert_eq!(out, "a\nb\n\nc\r\nd\r");
        assert_eq!(out.as_ptr(), ptr, "CRLF text is compacted in place");
        // Characters of several bytes next to a `\r\n` are not touched.
        let (_, out) = EndOfLine::normalize("é\r\n😀\r\n".to_string());
        assert_eq!(out, "é\n😀\n");
    }

    #[test]
    fn basename_handles_both_separators() {
        assert_eq!(basename("/home/p/notes.txt"), "notes.txt");
        assert_eq!(basename(r"C:\Users\p\notes.txt"), "notes.txt");
        assert_eq!(basename("bare.txt"), "bare.txt");
        assert_eq!(basename("/trailing/dir/"), "");
    }

    #[test]
    fn extension_rules() {
        assert_eq!(extension_of("a/b/main.rs"), Some("rs"));
        assert_eq!(extension_of("archive.tar.gz"), Some("gz"));
        assert_eq!(extension_of("Dockerfile"), None);
        assert_eq!(extension_of(".bashrc"), None);
        assert_eq!(extension_of("ends.with.dot."), None);
    }

    #[test]
    fn eol_label_strings() {
        assert_eq!(EndOfLine::Lf.label(), "LF");
        assert_eq!(EndOfLine::Crlf.label(), "CRLF");
    }

    proptest! {
        /// `normalize` gives the same as `detect` and `to_lf`, and as the old
        /// `replace`, for any text: with a lone `\r`, with characters of several
        /// bytes, and with `\r\r\n`, which becomes `\r\n` because the result is not
        /// searched again.
        #[test]
        fn normalize_matches_detect_then_to_lf(s in "[a-c\r\né😀]{0,60}") {
            let (eol, out) = EndOfLine::normalize(s.clone());
            prop_assert_eq!(eol, EndOfLine::detect(&s));
            prop_assert_eq!(&out, &EndOfLine::to_lf(&s));
            prop_assert_eq!(&out, &reference::to_lf(&s));
        }

        /// `join` gives the same text as the simple version, for both endings.
        #[test]
        fn join_matches_the_reference(s in "[a-c\n\ré]{0,60}") {
            for (eol, crlf) in [(EndOfLine::Lf, false), (EndOfLine::Crlf, true)] {
                let expected = reference::join(crlf, &s);
                prop_assert_eq!(eol.join(&s), expected);
            }
        }
    }
}
