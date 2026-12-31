//! When a file is large enough to ask before it opens (#102), and why. When the app asks,
//! and how a line is counted for each limit: ADR-0298 and ADR-0315.

/// A file with this many lines or more is large. Each line needs some memory, and an edit
/// moves what the app keeps about the lines behind it.
const LARGE_FILE_LINES: usize = 500_000;
/// The same limit for the size of the decoded text, for files with fewer but longer lines.
const LARGE_FILE_BYTES: usize = 32 * 1024 * 1024;
/// The same limit for a single line, in bytes. The editor lays out a line as a whole after
/// each edit in it.
const LARGE_FILE_LINE_BYTES: usize = 500_000;
/// Lines of more bytes than this are counted together, because all of those on screen are laid
/// out at once and each needs many times its size in memory (ADR-0314, ADR-0315).
const LONG_LINE_BYTES: usize = 100_000;
/// The limit for the size of all these lines together.
const LARGE_FILE_LONG_LINES_BYTES: usize = 4 * 1024 * 1024;

/// What is large about a file, in words that follow its name: the number of lines with
/// the size, or only the size, or one or many very long lines. `None` if the file is below all
/// the limits and opens at once.
///
/// `content` is the decoded text, whose line endings need not be unified yet.
pub fn why_large(content: &str) -> Option<String> {
    let mut lines = 0usize;
    let mut longest = 0usize;
    let mut in_long_lines = 0usize;
    let mut count = |line: &str| {
        lines += 1;
        longest = longest.max(line.len());
        if line.len() > LONG_LINE_BYTES {
            in_long_lines += line.len();
        }
    };
    // `str::lines` leaves out the `\r` of a `\r\n`, but the editor ends a line at a lone
    // `\r` too (#148).
    if content.contains('\r') {
        for line in content.lines() {
            line.split('\r').for_each(&mut count);
        }
        // A lone `\r` at the very end finishes the last line, as a `\n` would. It does
        // not start another one, so take back the empty piece that `split` gave.
        if content.ends_with('\r') {
            lines -= 1;
        }
    } else {
        // Text without a `\r`, the usual case. One look at the whole text tells, and then
        // each line does not have to be searched again.
        content.lines().for_each(count);
    }

    // In MiB, like the limit `LARGE_FILE_BYTES`.
    let size = || format!("{:.1} MiB", content.len() as f64 / (1024.0 * 1024.0));
    if lines >= LARGE_FILE_LINES {
        Some(format!("has {lines} lines ({})", size()))
    } else if content.len() >= LARGE_FILE_BYTES {
        Some(format!("is {}", size()))
    } else if longest >= LARGE_FILE_LINE_BYTES {
        // "has 1 lines" would mislead.
        Some("has a very long line".to_string())
    } else if in_long_lines >= LARGE_FILE_LONG_LINES_BYTES {
        Some("has many very long lines".to_string())
    } else {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A text that is just large because of its number of lines, which are short.
    pub(crate) fn many_lines() -> String {
        "x\n".repeat(LARGE_FILE_LINES)
    }

    /// A single line of `letter`, just long enough to be large. It is quick to load.
    pub(crate) fn long_line(letter: &str) -> String {
        letter.repeat(LARGE_FILE_LINE_BYTES)
    }

    /// A text of `lines` lines, each `line_bytes` bytes long including its `\n`.
    fn lines_of(lines: usize, line_bytes: usize) -> String {
        format!("{}\n", "a".repeat(line_bytes - 1)).repeat(lines)
    }

    /// The number of lines in what `why_large` says about `text`.
    fn lines_told(text: &str) -> Option<usize> {
        let said = why_large(text)?;
        let number = said.strip_prefix("has ")?.split(' ').next()?;
        Some(number.parse().expect("a number of lines"))
    }

    #[test]
    fn a_file_just_under_every_limit_opens_without_asking() {
        // First a text that is below all of the limits: one line too few, almost the
        // full size, and no long line. Then each limit is reached on its own. So if one
        // is missing or compares the wrong way, its case fails.
        let under_lines = LARGE_FILE_LINES - 1;
        let line_bytes = (LARGE_FILE_BYTES - 1) / under_lines; // 67 → 33.5 MB in total
        let under = lines_of(under_lines, line_bytes);
        assert!(under.len() < LARGE_FILE_BYTES);
        assert_eq!(under.lines().count(), under_lines);
        assert_eq!(why_large(&under), None, "just under all of them: opens");

        // One line more reaches the limit for the lines.
        let one_more_line = format!("{under}z\n");
        assert!(one_more_line.len() < LARGE_FILE_BYTES);
        assert_eq!(
            why_large(&one_more_line).as_deref(),
            Some("has 500000 lines (31.9 MiB)")
        );

        // The missing bytes on the last line, which is still short, and as many lines
        // as before. This reaches the limit for the size.
        let pad = LARGE_FILE_BYTES - under.len();
        assert!(pad + line_bytes < LARGE_FILE_LINE_BYTES);
        let heavier = format!("{}{}\n", &under[..under.len() - 1], "b".repeat(pad));
        assert_eq!(heavier.len(), LARGE_FILE_BYTES);
        assert_eq!(heavier.lines().count(), under_lines);
        assert_eq!(why_large(&heavier).as_deref(), Some("is 32.0 MiB"));

        // One line as long as the limit for a single line, in place of the last 8,000
        // short ones. That is fewer lines and fewer bytes than `under`, so only this
        // limit can be reached.
        let stretched = format!(
            "{}{}\n",
            &under[..under.len() - 8_000 * line_bytes],
            "c".repeat(LARGE_FILE_LINE_BYTES)
        );
        assert!(stretched.len() < under.len());
        assert_eq!(stretched.lines().count(), under_lines - 7_999);
        assert_eq!(
            why_large(&stretched).as_deref(),
            Some("has a very long line")
        );
    }

    #[test]
    fn each_limit_is_reached_at_its_number_and_not_one_before() {
        // The numbers of the spec are written out here, so that a limit that moves by
        // one is noticed.
        let asks = |text: &str| why_large(text).is_some();
        assert!(!asks(&"x\n".repeat(499_999)));
        assert!(asks(&"x\n".repeat(500_000)));
        assert!(!asks(&"a".repeat(499_999)));
        assert!(asks(&"a".repeat(500_000)));
        // Bytes count and not letters, and a line ending is no part of its line.
        assert!(asks(&"é".repeat(250_000)));
        assert!(!asks(&format!("{}\r\n", "a".repeat(499_999))));

        // 167,000 short lines, filled up to one byte less than 32 MiB.
        let mut text = format!("{}a\n", "é".repeat(99)).repeat(167_000);
        text.push_str(&"b".repeat(32 * 1024 * 1024 - 1 - text.len()));
        assert!(!asks(&text));
        text.push('b');
        assert_eq!(why_large(&text).as_deref(), Some("is 32.0 MiB"));

        // Over all three, the number of lines and the size are enough.
        let all = format!("{}\n", "a".repeat(99)).repeat(500_000) + &"a".repeat(500_000);
        assert_eq!(
            why_large(&all).as_deref(),
            Some("has 500001 lines (48.2 MiB)")
        );
    }

    /// Only the lines of more than 100,000 bytes count here, and only without their line endings
    /// (ADR-0315).
    #[test]
    fn many_very_long_lines_are_a_reason_to_ask() {
        let asks = "has many very long lines";
        let long = format!("{}\r\n", "é".repeat(100_000));
        // 20 lines of 200,000 bytes, and one with what is missing to 4 MiB, 194,304 bytes.
        let text = |last: usize| long.repeat(20) + "short\n" + &"a".repeat(last);
        assert_eq!(why_large(&text(194_303)), None);
        assert_eq!(why_large(&text(194_304)).as_deref(), Some(asks));

        let lines_of = |bytes: usize| format!("{}\r", "a".repeat(bytes)).repeat(100);
        assert_eq!(why_large(&lines_of(100_000)), None);
        assert_eq!(why_large(&lines_of(100_001)).as_deref(), Some(asks));
        // One of 500,000 bytes is the simpler reason.
        let with_a_longer_one = lines_of(100_001) + &"a".repeat(500_000);
        let said = why_large(&with_a_longer_one);
        assert_eq!(said.as_deref(), Some("has a very long line"));
    }

    #[test]
    fn line_endings_count_the_lines_the_editor_shows() {
        // cosmic-text ends a line at `\n`, at `\r\n` and also at a lone `\r`. So the
        // same text has as many lines on screen with each of them, and has to give the
        // same number here (#148). Each case is right at the limit, so a count that is
        // off by one gives another result.
        for ending in ["\n", "\r\n", "\r"] {
            let line = format!("x{ending}");
            let ended = line.repeat(LARGE_FILE_LINES);
            assert_eq!(
                lines_told(&ended),
                Some(LARGE_FILE_LINES),
                "{ending:?}: a final line ending does not start another line"
            );
            let open = format!("{}x", line.repeat(LARGE_FILE_LINES - 1));
            assert_eq!(
                lines_told(&open),
                Some(LARGE_FILE_LINES),
                "{ending:?}: an unterminated last line counts"
            );
            assert_eq!(
                why_large(&line.repeat(LARGE_FILE_LINES - 1)),
                None,
                "{ending:?}: one line under the limit"
            );
        }
        // A lone `\r` right before a `\r\n` ends a line too: first "x", then an empty
        // line.
        let pair = "x\r\r\n";
        let pairs = pair.repeat(LARGE_FILE_LINES / 2);
        assert_eq!(lines_told(&pairs), Some(LARGE_FILE_LINES));
        assert_eq!(why_large(&pair.repeat(LARGE_FILE_LINES / 2 - 1)), None);
    }

    #[test]
    fn a_lone_cr_ends_a_long_line() {
        // Two lines on screen, each one byte short of the limit.
        let line = "c".repeat(LARGE_FILE_LINE_BYTES - 1);
        assert_eq!(why_large(&format!("{line}\r{line}")), None);
        // One line that reaches it, with a lone `\r` elsewhere in the file.
        for start in ["a\rb\n", "a\r"] {
            let text = format!("{start}{line}c");
            assert_eq!(why_large(&text).as_deref(), Some("has a very long line"));
        }
    }
}
