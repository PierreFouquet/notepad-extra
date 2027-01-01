//! The text as Copy and Cut put it on the clipboard.

use notepad_core::EndOfLine;

/// `text`, with each of its line breaks as `\r\n` if `windows` is true, and as it is
/// otherwise. Programs on Windows expect that of the clipboard (#358). The line ending of
/// the file plays no part. A paste turns the `\r\n` back (#215).
pub(crate) fn for_clipboard(text: String, windows: bool) -> String {
    if windows {
        EndOfLine::Crlf.join(&text).into_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_lines_end_as_windows_programs_expect_them() {
        let text = || "one\ntwo\n\né".to_string();
        assert_eq!(for_clipboard(text(), true), "one\r\ntwo\r\n\r\né");
        assert_eq!(for_clipboard(text(), false), "one\ntwo\n\né");
        assert_eq!(for_clipboard("one".into(), true), "one");
    }
}
