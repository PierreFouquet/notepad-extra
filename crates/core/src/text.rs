//! Small functions on strings that the core and the shell share. No files, no
//! window.

use std::borrow::Cow;
use std::path::Path;

use unicode_segmentation::UnicodeSegmentation;

/// A file's line ending. In memory the text uses `\n` only (see
/// [`EndOfLine::normalize`]), and a save puts the file's own ending back (see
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
    /// Tell the line ending of a text and turn its `\r\n` into `\n`. A lone `\r`
    /// stays. The ending is `Crlf` if the text contains any `\r\n`, and `Lf`
    /// otherwise (what that means for a file with both: ADR-0131). Endings are read
    /// from the start, so `\n\r\n\r` is two `\n\r` and holds no `\r\n` (#653). It takes the text
    /// by value and never copies it (ADR-0123). A text without `\r\n` comes back as
    /// it is, in the same memory.
    pub fn normalize(content: String) -> (Self, String) {
        if !content.contains("\r\n") || !holds_crlf(content.as_bytes()) {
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

/// Whether `rest` has a `\r\n` that is a line ending, read from the start as the editor does:
/// `\n\r` is one ending too.
fn holds_crlf(mut rest: &[u8]) -> bool {
    loop {
        rest = match rest {
            [] => return false,
            [b'\r', b'\n', ..] => return true,
            [b'\n', b'\r', tail @ ..] | [_, tail @ ..] => tail,
        };
    }
}

/// The last part of a path. It splits at both `/` and `\`, so a Windows path on
/// Linux also gives the bare file name, and the other way round. A name that is not
/// UTF-8 has `\u{FFFD}` where it cannot be read, and only then is it a new string.
/// Except on Windows, a `\` in such a name is part of it (ADR-0339).
pub fn basename(path: &Path) -> Cow<'_, str> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let last = after_last(bytes, b'/');
    String::from_utf8_lossy(if keeps_backslashes(last) {
        last
    } else {
        after_last(last, b'\\')
    })
}

/// `path` for [`notepad_syntax::detect`], which takes every `\` for the end of a folder. The
/// ones that are part of the name (see [`basename`]) are replaced.
pub(crate) fn for_detection(path: &Path) -> Cow<'_, str> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let text = path.to_string_lossy();
    if !keeps_backslashes(after_last(bytes, b'/')) {
        return text;
    }
    let (folders, name) = text.split_at(text.rfind('/').map_or(0, |slash| slash + 1));
    Cow::Owned([folders, &name.replace('\\', "\u{FFFD}")].concat())
}

fn after_last(bytes: &[u8], separator: u8) -> &[u8] {
    let mut parts = bytes.rsplit(|&b| b == separator);
    parts.next().unwrap_or(bytes)
}

/// Whether a `\` in `name`, the part of a path after its last `/`, belongs to the name. In
/// some old encodings, its byte is a half of many letters (ADR-0339).
fn keeps_backslashes(name: &[u8]) -> bool {
    cfg!(not(windows)) && std::str::from_utf8(name).is_err()
}

/// `name`, a file name or a path, as it goes into a text of the app. It keeps the direction
/// of its letters to itself, so an Arabic or Hebrew name does not turn the text around
/// (#319). The marks for that, U+2068 and U+2069, are not seen. A name in ASCII needs none
/// and stays as it is.
pub fn isolated(name: Cow<'_, str>) -> Cow<'_, str> {
    if name.is_ascii() {
        name
    } else {
        Cow::Owned(format!("\u{2068}{name}\u{2069}"))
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
        /// Whether a `\r\n` is a line ending, with each `\r` and `\n` seen once: `open` is
        /// the one that may still pair with the next.
        pub fn holds_crlf(content: &str) -> bool {
            let mut open = None;
            content.chars().any(|c| {
                let pair = (open, c);
                open = (pair != (Some('\n'), '\r')).then_some(c);
                pair == (Some('\r'), '\n')
            })
        }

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
    fn a_text_with_any_crlf_counts_as_crlf() {
        let eol = |text: &str| EndOfLine::normalize(text.to_string()).0;
        assert_eq!(eol("a\r\nb"), EndOfLine::Crlf);
        assert_eq!(eol("a\nb\r\n"), EndOfLine::Crlf);
        assert_eq!(eol("a\nb"), EndOfLine::Lf);
        assert_eq!(eol(""), EndOfLine::Lf);
        // A lone \r (old Mac) is not CRLF.
        assert_eq!(eol("a\rb"), EndOfLine::Lf);
    }

    #[test]
    fn line_endings_are_read_from_the_start() {
        let eol = |text: &str| EndOfLine::normalize(text.to_string());
        // #653: two `\n\r`, and three. There is no `\r\n` in them.
        // The simple check (`reference::holds_crlf`) is run on the same texts, so this
        // test reaches it on every run, whatever the proptest seed (ADR-0105).
        for text in ["a\n\r\n\rb", "\n\r\n\r\n\r", "a\n\r\n"] {
            assert!(!reference::holds_crlf(text), "{text:?}");
            assert_eq!(eol(text), (EndOfLine::Lf, text.to_string()));
        }
        // One that is read as it is, before or after those, still counts.
        for text in ["\r\n\r", "a\n\r\r\nb", "\n\r\n\rx\r\n"] {
            assert!(reference::holds_crlf(text), "{text:?}");
            assert_eq!(eol(text).0, EndOfLine::Crlf, "{text:?}");
            assert_eq!(eol(text).1, reference::to_lf(text), "{text:?}");
        }
    }

    #[test]
    fn crlf_round_trips_through_lf_and_join() {
        let original = "line1\r\nline2\r\n";
        let (eol, canonical) = EndOfLine::normalize(original.to_string());
        assert_eq!(canonical, "line1\nline2\n");
        assert_eq!(eol.join(&canonical), original);
    }

    #[test]
    fn joining_with_lf_changes_nothing() {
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
        let name = |path: &'static str| basename(Path::new(path));
        assert_eq!(name("/home/p/notes.txt"), "notes.txt");
        assert_eq!(name(r"C:\Users\p\notes.txt"), "notes.txt");
        assert_eq!(name("bare.txt"), "bare.txt");
        assert_eq!(name("/trailing/dir/"), "");
    }

    #[test]
    fn a_name_that_is_not_ascii_is_kept_to_itself() {
        assert!(matches!(isolated("a.txt".into()), Cow::Borrowed("a.txt")));
        assert_eq!(isolated("שלום".into()), "\u{2068}שלום\u{2069}");
    }

    #[test]
    fn eol_label_strings() {
        assert_eq!(EndOfLine::Lf.label(), "LF");
        assert_eq!(EndOfLine::Crlf.label(), "CRLF");
    }

    proptest! {
        /// `normalize` gives the same as the simple version, for any text: with a lone
        /// `\r`, with characters of several bytes, and with `\r\r\n`, which becomes
        /// `\r\n` because the result is not searched again.
        #[test]
        fn normalize_matches_the_reference(s in "[a-c\r\né😀]{0,60}") {
            let (eol, out) = EndOfLine::normalize(s.clone());
            let crlf = reference::holds_crlf(&s);
            prop_assert_eq!(eol, if crlf { EndOfLine::Crlf } else { EndOfLine::Lf });
            let expected = if crlf { reference::to_lf(&s) } else { s };
            prop_assert_eq!(out, expected);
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
