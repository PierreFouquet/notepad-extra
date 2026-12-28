//! When a file is large enough to ask before it opens (#102), and why. When the app asks,
//! and how a line is counted for each limit: ADR-0048.

/// A file with this many lines or more is large. The editor shapes every line when it
/// loads a text, which costs time and memory for each.
const LARGE_FILE_LINES: usize = 50_000;
/// The same limit for the size of the decoded text. Longer lines cost more to shape, so
/// this catches files with fewer but longer lines.
const LARGE_FILE_BYTES: usize = 8 * 1024 * 1024;
/// The same limit for a single line, in bytes. One huge line opens fast, but every edit
/// then shapes it again, and `Document::splice` counts its words again.
const LARGE_FILE_LINE_BYTES: usize = 500_000;

/// What [`LargeFile::measure`] found in a text that is over one of the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LargeFile {
    /// The size of the decoded text.
    bytes: usize,
    /// The lines the editor will show.
    lines: usize,
    /// A line is over the limit, but only for the core: lone `\r`s join lines that are
    /// short in the editor (#148).
    cr_joined: bool,
}

impl LargeFile {
    /// Measure a decoded text, whose line endings need not be unified yet. `None` if the
    /// file is below all the limits of ADR-0048 and opens at once. It goes through the
    /// lines once and allocates nothing.
    pub(crate) fn measure(content: &str) -> Option<Self> {
        let mut lines = 0usize;
        // The longest line of the core, which ends lines only at `\n`, and of the
        // editor, which ends them at a lone `\r` too (#148). `str::lines` leaves out the
        // `\r` of a `\r\n`, so neither counts it.
        let mut longest = 0usize;
        let mut longest_shown = 0usize;
        if content.contains('\r') {
            for line in content.lines() {
                longest = longest.max(line.len());
                for shown in line.split('\r') {
                    lines += 1;
                    longest_shown = longest_shown.max(shown.len());
                }
            }
            // A lone `\r` at the very end finishes the last line, as a `\n` would. It
            // does not start another one, so take back the empty piece that `split` gave.
            if content.ends_with('\r') {
                lines -= 1;
            }
        } else {
            // Text without a `\r`, the usual case. One look at the whole text tells, and
            // then each line does not have to be searched again.
            for line in content.lines() {
                lines += 1;
                longest = longest.max(line.len());
            }
            longest_shown = longest;
        }
        let long_line = longest >= LARGE_FILE_LINE_BYTES;
        (lines >= LARGE_FILE_LINES || long_line || content.len() >= LARGE_FILE_BYTES).then_some(
            Self {
                bytes: content.len(),
                lines,
                cr_joined: long_line && longest_shown < LARGE_FILE_LINE_BYTES,
            },
        )
    }

    /// What is large about the file, in words that follow its name: the number of lines
    /// with the size, or only the size, or a very long line. If the line is long only
    /// because the line endings are lone `\r`s, that is said too, whichever limit the
    /// file is over (#148).
    pub(crate) fn reason(self) -> String {
        // In MiB, like the limit `LARGE_FILE_BYTES`.
        let size = format!("{:.1} MiB", self.bytes as f64 / (1024.0 * 1024.0));
        let scale = if self.lines >= LARGE_FILE_LINES {
            Some(format!("has {} lines ({size})", self.lines))
        } else if self.bytes >= LARGE_FILE_BYTES {
            Some(format!("is {size}"))
        } else {
            None
        };
        // On screen this is many short lines. Only the core has one long one.
        const CR: &str =
            "uses classic Mac OS (CR) line endings, which are edited as one very long line";
        match (scale, self.cr_joined) {
            (Some(scale), false) => scale,
            (Some(scale), true) => format!("{scale} and {CR}"),
            (None, true) => CR.to_string(),
            // "has 1 lines" would mislead.
            (None, false) => "has a very long line".to_string(),
        }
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

    /// What `measure` returns for `text` if it is large and has `lines` lines, none of
    /// them long only because of `\r`.
    fn scan(text: &str, lines: usize) -> LargeFile {
        LargeFile {
            bytes: text.len(),
            lines,
            cr_joined: false,
        }
    }

    #[test]
    fn a_file_just_under_every_threshold_is_not_gated() {
        // First a text that is below all three limits: one line too few, almost the
        // full size, and no long line. Then each limit is reached on its own. So if one
        // is missing or compares the wrong way, its case fails. (This only calls the
        // scan. Really shaping 50,000 lines in a debug build would take tens of
        // seconds.)
        let under_lines = LARGE_FILE_LINES - 1;
        let line_bytes = (LARGE_FILE_BYTES - 1) / under_lines; // 167 → 8.35 MB total
        let under = lines_of(under_lines, line_bytes);
        assert!(under.len() < LARGE_FILE_BYTES);
        assert_eq!(under.lines().count(), under_lines);
        assert_eq!(
            LargeFile::measure(&under),
            None,
            "just under all three: opens"
        );

        // One line more reaches the limit for the lines.
        let one_more_line = format!("{under}z\n");
        assert!(one_more_line.len() < LARGE_FILE_BYTES);
        assert_eq!(
            LargeFile::measure(&one_more_line),
            Some(scan(&one_more_line, LARGE_FILE_LINES))
        );

        // The missing bytes on the last line, which is still short, and as many lines
        // as before. This reaches the limit for the size.
        let pad = LARGE_FILE_BYTES - under.len();
        assert!(pad + line_bytes < LARGE_FILE_LINE_BYTES);
        let heavier = format!("{}{}\n", &under[..under.len() - 1], "b".repeat(pad));
        assert_eq!(heavier.len(), LARGE_FILE_BYTES);
        assert_eq!(heavier.lines().count(), under_lines);
        assert_eq!(
            LargeFile::measure(&heavier),
            Some(scan(&heavier, under_lines))
        );

        // One line as long as the limit for a single line, in place of the last 3,000
        // short ones. That is fewer lines and fewer bytes than `under`, so only this
        // limit can be reached.
        let stretched = format!(
            "{}{}\n",
            &under[..under.len() - 3_000 * line_bytes],
            "c".repeat(LARGE_FILE_LINE_BYTES)
        );
        assert!(stretched.len() < under.len());
        assert_eq!(stretched.lines().count(), under_lines - 2_999);
        assert_eq!(
            LargeFile::measure(&stretched),
            Some(scan(&stretched, under_lines - 2_999))
        );
    }

    #[test]
    fn each_limit_is_reached_at_its_number_and_not_one_before() {
        // The numbers of the spec are written out here, so that a limit that moves by
        // one is noticed.
        let asks = |text: &str| LargeFile::measure(text).is_some();
        assert!(!asks(&"x\n".repeat(49_999)));
        assert!(asks(&"x\n".repeat(50_000)));
        assert!(!asks(&"a".repeat(499_999)));
        assert!(asks(&"a".repeat(500_000)));

        // 40,000 short lines, filled up to one byte less than 8 MiB.
        let mut text = format!("{}\n", "a".repeat(199)).repeat(40_000);
        text.push_str(&"b".repeat(8 * 1024 * 1024 - 1 - text.len()));
        assert!(!asks(&text));
        text.push('b');
        assert!(asks(&text));
        let reason = LargeFile::measure(&text).map(LargeFile::reason);
        assert_eq!(reason.as_deref(), Some("is 8.0 MiB"));
    }

    #[test]
    fn line_endings_count_the_lines_the_editor_shows() {
        // cosmic-text ends a line at `\n`, at `\r\n` and also at a lone `\r`. So the
        // same text costs the same to shape with each of them, and has to give the same
        // number of lines (#148). Each case is right at the limit, so a count that is
        // off by one gives another result.
        for ending in ["\n", "\r\n", "\r"] {
            let line = format!("x{ending}");
            let ended = line.repeat(LARGE_FILE_LINES);
            assert_eq!(
                LargeFile::measure(&ended),
                Some(scan(&ended, LARGE_FILE_LINES)),
                "{ending:?}: a final line ending does not start another line"
            );
            let open = format!("{}x", line.repeat(LARGE_FILE_LINES - 1));
            assert_eq!(
                LargeFile::measure(&open),
                Some(scan(&open, LARGE_FILE_LINES)),
                "{ending:?}: an unterminated last line counts"
            );
            assert_eq!(
                LargeFile::measure(&line.repeat(LARGE_FILE_LINES - 1)),
                None,
                "{ending:?}: one line under the gate"
            );
        }
        // A lone `\r` right before a `\r\n` ends a line too: first "x", then an empty
        // line.
        let pair = "x\r\r\n";
        let pairs = pair.repeat(LARGE_FILE_LINES / 2);
        assert_eq!(
            LargeFile::measure(&pairs),
            Some(scan(&pairs, LARGE_FILE_LINES))
        );
        assert_eq!(
            LargeFile::measure(&pair.repeat(LARGE_FILE_LINES / 2 - 1)),
            None
        );
    }

    #[test]
    fn only_lone_crs_that_make_the_long_line_change_the_phrasing() {
        let half = "c".repeat(LARGE_FILE_LINE_BYTES / 2);
        // Two lines that are short on screen, but one long line for the core, because
        // of the lone `\r`.
        assert_eq!(
            LargeFile::measure(&format!("{half}\r{half}")),
            Some(LargeFile {
                bytes: LARGE_FILE_LINE_BYTES + 1,
                lines: 2,
                cr_joined: true,
            })
        );
        // A line that is long on screen as well stays "a very long line", even if there
        // are lone `\r`s elsewhere in the file.
        let long = "c".repeat(LARGE_FILE_LINE_BYTES);
        for (start, lines) in [("a\rb\n", 3), ("a\r", 2)] {
            let text = format!("{start}{long}");
            assert_eq!(LargeFile::measure(&text), Some(scan(&text, lines)));
        }
    }
}
