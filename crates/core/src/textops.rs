//! The text operations (#54): sort, reverse and clean up lines, change
//! upper and lower case, remove spaces at the ends of lines, turn tabs into
//! spaces and back, and indent lines (#223).
//!
//! The shell gives the text and the selection to [`apply_to`], which works out both
//! the new text and what it applies to (ADR-0004). The shell then puts the change
//! into its editor (#137).
//!
//! ## What an operation applies to
//!
//! The selection, or the whole document without one. An operation on lines
//! ([`TextOp::is_line_op`]) grows the selection to whole lines first. If the
//! selection ends at the start of a line, that line is not one of them (#227). All
//! other operations change just what is selected (ADR-0029). [`TextOp::Unindent`] is
//! an exception: without a selection it changes the line of the caret (ADR-0261).
//!
//! ## Line endings
//!
//! A line ends at `\n`, `\r`, `\r\n` or `\n\r`, as in the editor. When lines change
//! places, the endings stay where they are. A line that is removed takes its own ending
//! with it (ADR-0223). An ending at the very end belongs to the last line and does not
//! start another one (ADR-0146). So sorting `"b\ra\n"` gives `"a\rb\n"`.

use crate::find::{floor_boundary, line_count};
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;

/// How many spaces make a tab when the shell converts one into the other, and a level
/// of indentation. It is to become a preference (#300, ADR-0148).
pub const DEFAULT_TAB_WIDTH: usize = 4;

/// One text operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOp {
    /// Sort the lines by the Unicode numbers of their characters (ADR-0147).
    /// `descending` sorts from last to first. `case_insensitive` ignores upper and
    /// lower case when comparing; the lines keep theirs.
    SortLines {
        descending: bool,
        case_insensitive: bool,
    },
    /// Turn the order of the lines around.
    ReverseLines,
    /// Remove every line that is the same as an earlier one. The others keep their
    /// order.
    RemoveDuplicateLines,
    /// Remove lines that are empty or hold only spaces and tabs.
    RemoveBlankLines,
    /// Turn everything into upper case.
    Uppercase,
    /// Turn everything into lower case.
    Lowercase,
    /// Start every word with a capital and write the rest in lower case. Words are
    /// found by the Unicode rules (ADR-0150), so `don't` becomes `Don't`.
    TitleCase,
    /// Turn upper case into lower case and the other way round (`aBc` becomes
    /// `AbC`).
    ToggleCase,
    /// Remove spaces and tabs at the end of every line.
    TrimTrailingWhitespace,
    /// Turn each tab into `width` spaces.
    TabsToSpaces { width: usize },
    /// Turn every `width` spaces in a row into one tab. What is left over stays
    /// spaces. This applies everywhere, not only at the start of a line (ADR-0149).
    SpacesToTabs { width: usize },
    /// Put a tab in front of every line that is not empty, for the Tab key (#223).
    Indent,
    /// Take one level away from the start of every line, for Shift+Tab (#223): a tab, or up
    /// to `width` spaces. A tab right behind fewer than `width` spaces goes with them.
    /// Without a selection, only the line of the caret changes (ADR-0261).
    Unindent { width: usize },
}

/// What [`apply_to`] returns: the new text, and what the shell selects in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The whole document with the change in it.
    pub content: String,
    /// The bytes that the changed part takes up now, without the ending of its last line
    /// if that was not selected before and the line is not empty. They go from the end to
    /// the start if the old selection did. Without a selection, both are where the caret
    /// goes. After [`TextOp::Unindent`] in a single line, they are at the same text as
    /// before.
    pub selection: (usize, usize),
}

impl TextOp {
    /// Whether the operation works on whole lines. For those, the selection grows to
    /// whole lines.
    pub fn is_line_op(self) -> bool {
        matches!(
            self,
            TextOp::SortLines { .. }
                | TextOp::ReverseLines
                | TextOp::RemoveDuplicateLines
                | TextOp::RemoveBlankLines
                | TextOp::TrimTrailingWhitespace
                | TextOp::Indent
                | TextOp::Unindent { .. }
        )
    }

    /// Change `text`, which is only the part the operation applies to. Never panics.
    pub fn apply(self, text: &str) -> String {
        match self {
            TextOp::SortLines {
                descending,
                case_insensitive,
            } => reorder_lines(text, |lines| {
                sort_lines(lines, descending, case_insensitive)
            }),
            TextOp::ReverseLines => reorder_lines(text, |mut lines| {
                lines.reverse();
                lines
            }),
            TextOp::RemoveDuplicateLines => {
                // With room for all lines from the start, the set does not have to grow
                // (#126). Only lines that end in a single `\r` are not counted.
                let mut seen = HashSet::with_capacity(line_count(text));
                filter_map_lines(text, |line| seen.insert(line).then_some(line))
            }
            TextOp::RemoveBlankLines => {
                filter_map_lines(text, |line| (!line.trim().is_empty()).then_some(line))
            }
            TextOp::Uppercase => text.to_uppercase(),
            TextOp::Lowercase => text.to_lowercase(),
            TextOp::TitleCase => title_case(text),
            TextOp::ToggleCase => toggle_case(text),
            TextOp::TrimTrailingWhitespace => {
                filter_map_lines(text, |line| Some(line.trim_end_matches([' ', '\t'])))
            }
            TextOp::TabsToSpaces { width } => text.replace('\t', &" ".repeat(width)),
            TextOp::SpacesToTabs { width } => spaces_to_tabs(text, width),
            TextOp::Indent => {
                let mut out = String::with_capacity(text.len());
                for (line, ending) in lines(text) {
                    if !line.is_empty() {
                        out.push('\t');
                    }
                    out.push_str(line);
                    out.push_str(ending);
                }
                out
            }
            TextOp::Unindent { width } => {
                filter_map_lines(text, |line| Some(&line[first_level(line, width)..]))
            }
        }
    }
}

/// Run `op` on the bytes of `content` that are selected, or on all of it if `selection`
/// is empty. It is then the caret.
///
/// Any range is allowed, also one that is reversed or too long, or that ends inside
/// a character. For an operation on lines it grows to whole lines first.
pub fn apply_to(content: &str, op: TextOp, selection: (usize, usize)) -> Applied {
    let lo = floor_boundary(content, selection.0.min(selection.1));
    let hi = floor_boundary(content, selection.0.max(selection.1));
    if let TextOp::Unindent { width } = op
        && !content[lo..hi].contains(['\n', '\r'])
    {
        let start = line_start(content, lo);
        let level = first_level(&content[start..], width);
        // An end inside the level goes to the start of the line.
        let moved = |end| {
            floor_boundary(content, end)
                .saturating_sub(level)
                .max(start)
        };
        return Applied {
            content: [&content[..start], &content[start + level..]].concat(),
            selection: (moved(selection.0), moved(selection.1)),
        };
    }
    if lo == hi {
        let new = op.apply(content);
        let caret = caret_after(op, content, &new, lo);
        return Applied {
            content: new,
            selection: (caret, caret),
        };
    }
    let (mut start, selected_end, end) = region(content, op, lo, hi);
    let mut transformed = op.apply(&content[start..end]);
    // No line is left, so the last ending would stay behind as a blank line. Only the
    // whole text keeps it (ADR-0146).
    if op == TextOp::RemoveBlankLines
        && transformed.trim().is_empty()
        && end - start < content.len()
    {
        if transformed.is_empty() {
            // The text ends here without an ending, so the one before would now leave an
            // empty line.
            start -= last_ending_len(&content[..start]);
        }
        transformed.clear();
    }
    let mut new_content = String::with_capacity(content.len() - (end - start) + transformed.len());
    new_content.push_str(&content[..start]);
    new_content.push_str(&transformed);
    let mut new_end = new_content.len();
    if selected_end < end {
        // The last line ending was not selected, so it is not selected afterwards. But on
        // an empty line, nothing else can be, and the next operation would leave it out.
        let rest = transformed.len() - last_ending_len(&transformed);
        if !transformed[..rest].ends_with(['\n', '\r']) {
            new_end = start + rest;
        }
    }
    new_content.push_str(&content[end..]);
    let backwards = selection.0 > selection.1;
    Applied {
        content: new_content,
        selection: if backwards {
            (new_end, start)
        } else {
            (start, new_end)
        },
    }
}

/// Where a caret at byte `caret` goes after `op` has turned the whole text `old` into
/// `new`: to the same place in the line with the same number (#344), or to the end of
/// that line if it is shorter. If there are fewer lines now, that is the last one.
fn caret_after(op: TextOp, old: &str, new: &str, caret: usize) -> usize {
    let start = line_start(old, caret);
    let before = &old[start..caret];
    // An empty text is one line too, but without an ending.
    let above = lines(&old[..start]).filter(|(_, ending)| !ending.is_empty());
    let lengths = lines(new).map(|(line, ending)| line.len() + ending.len());
    // If there are fewer lines now, the sum is the end of the text.
    let start = line_start(new, lengths.take(above.count()).sum());
    let rest = &new[start..];
    if op.is_line_op() {
        // The line can hold another text now, so count letters, as the arrow keys do. An
        // emoji can have several characters, and the caret must not land inside it.
        let (line, _) = lines(rest).next().unwrap_or_default();
        let place = line
            .grapheme_indices(true)
            .nth(before.graphemes(true).count());
        start + place.map_or(line.len(), |(at, _)| at)
    } else {
        let before = op.apply(before);
        // If spaces on both sides of the caret have become one tab, it goes in front.
        let spaces = before.trim_end_matches(' ').len();
        let joined = rest.as_bytes().get(spaces) == Some(&b'\t');
        start + if joined { spaces } else { before.len() }
    }
}

/// Where the line with byte `at` starts.
fn line_start(content: &str, at: usize) -> usize {
    // Two searches for one character each are far faster in a very long line than one
    // search for both.
    let start = content[..at].rfind('\n').map_or(0, |i| i + 1);
    content[start..at]
        .rfind('\r')
        .map_or(start, |i| start + i + 1)
}

/// The bytes an operation on the selected bytes from `a` to `b` changes, as `(start,
/// selected_end, end)`: just these, or for an operation on lines all lines with a
/// selected character. If the ending of the last one is not selected, it lies between
/// `selected_end` and `end`. The operation needs it, because a line that is removed
/// takes its ending with it (ADR-0223).
fn region(content: &str, op: TextOp, a: usize, b: usize) -> (usize, usize, usize) {
    if op.is_line_op() {
        let start = line_start(content, a);
        if content[..b].ends_with(['\n', '\r']) {
            return (start, b, b); // the next line has no selected character
        }
        let end = content[b..].find('\n').map_or(content.len(), |i| b + i);
        let end = content[b..end].find('\r').map_or(end, |i| b + i);
        (start, end, end + ending_len(&content[end..]))
    } else {
        (a, b, b)
    }
}

/// The length of the line ending that `text` starts with, or 0.
fn ending_len(text: &str) -> usize {
    if text.starts_with("\r\n") || text.starts_with("\n\r") {
        2
    } else {
        usize::from(text.starts_with(['\n', '\r']))
    }
}

/// The length of the line ending that `text` ends with, or 0.
fn last_ending_len(text: &str) -> usize {
    // To tell what is one ending, read all those at the end of the text from the first.
    let endings = text.trim_end_matches(['\n', '\r']).len();
    let last = lines(&text[endings..]).last();
    last.map_or(0, |(_, ending)| ending.len())
}

/// The lines of `text`, each with the ending behind it. They are the lines that the
/// editor shows for a file with this text (ADR-0223). After an ending at the very end
/// no line comes (ADR-0146), so only the last ending can be empty.
fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    // Searching for one character is far faster than for one of two.
    let has_cr = text.contains('\r');
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let found = if has_cr {
            text.find(['\n', '\r'])
        } else {
            text.find('\n')
        };
        let (line, after) = text.split_at(found.unwrap_or(text.len()));
        let (ending, after) = after.split_at(ending_len(after));
        rest = Some(after).filter(|after| !after.is_empty());
        Some((line, ending))
    })
}

/// Put the lines of `text` into the order that `f` gives them. The endings stay where
/// they are (ADR-0223).
fn reorder_lines<'a, F>(text: &'a str, f: F) -> String
where
    F: FnOnce(Vec<&'a str>) -> Vec<&'a str>,
{
    let (texts, endings): (Vec<_>, Vec<_>) = lines(text).unzip();
    let ordered = f(texts);
    let mut out = String::with_capacity(text.len()); // ADR-0136
    for (line, ending) in ordered.into_iter().zip(endings) {
        out.push_str(line);
        out.push_str(ending);
    }
    out
}

/// Put what `f` returns in place of each line, or take the line away with its ending
/// for `None`. The result ends with a line ending if `text` does, and only then
/// (ADR-0146). `f` must not make a line longer.
fn filter_map_lines<'a, F>(text: &'a str, mut f: F) -> String
where
    F: FnMut(&'a str) -> Option<&'a str>,
{
    let mut out = String::with_capacity(text.len()); // ADR-0136
    let (mut end_of_line, mut last_ending) = (0, "");
    for (line, ending) in lines(text) {
        if let Some(line) = f(line) {
            out.push_str(line);
            end_of_line = out.len();
            out.push_str(ending);
        }
        last_ending = ending;
    }
    if last_ending.is_empty() {
        out.truncate(end_of_line);
    } else if out.is_empty() {
        out.push_str(last_ending);
    }
    out
}

/// Sort `lines` by the Unicode numbers of their characters (ADR-0147), on request
/// without regard to upper and lower case, and on request from last to first. The
/// lines themselves do not change.
fn sort_lines(lines: Vec<&str>, descending: bool, case_insensitive: bool) -> Vec<&str> {
    let mut lines = lines;
    if case_insensitive {
        // Work out the lower case form once per line, not once per comparison.
        let mut keyed: Vec<(String, &str)> =
            lines.into_iter().map(|l| (l.to_lowercase(), l)).collect();
        keyed.sort_by(|(x, _), (y, _)| x.cmp(y));
        if descending {
            keyed.reverse();
        }
        keyed.into_iter().map(|(_, l)| l).collect()
    } else {
        lines.sort_unstable();
        if descending {
            lines.reverse();
        }
        lines
    }
}

/// Start every word with a capital and write the rest in lower case. Spaces and
/// punctuation stay as they are.
///
/// Everything goes into one text of the right size (ADR-0136). The rest of an ASCII
/// word is changed in place. Any other rest goes through `str::to_lowercase` as a
/// whole and not letter by letter: a Greek capital sigma becomes `ς` at the end of
/// a word and `σ` elsewhere.
fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_word_bounds() {
        // A word is never empty, so there always is a first character. An `if let`
        // would have a branch that no test can reach.
        let mut chars = word.chars();
        out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
        let rest = chars.as_str();
        if rest.is_ascii() {
            let at = out.len();
            out.push_str(rest);
            out[at..].make_ascii_lowercase();
        } else {
            out.push_str(&rest.to_lowercase());
        }
    }
    out
}

/// Turn upper case into lower case and the other way round. Characters without
/// case, such as digits, punctuation and most Chinese characters, stay. One
/// character can become several (`ß` becomes `SS`). They go straight into one text
/// (ADR-0136).
fn toggle_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_uppercase() {
            out.extend(c.to_lowercase());
        } else if c.is_lowercase() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Turn every `width` spaces in a row into a tab. What is left over stays spaces. A
/// `width` of `0` changes nothing. A row of spaces ends at any other character, so
/// also at the end of a line.
fn spaces_to_tabs(text: &str, width: usize) -> String {
    if width == 0 {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    for ch in text.chars() {
        if ch == ' ' {
            run += 1;
            if run == width {
                out.push('\t');
                run = 0;
            }
        } else {
            out.extend(std::iter::repeat_n(' ', run));
            run = 0;
            out.push(ch);
        }
    }
    out.extend(std::iter::repeat_n(' ', run));
    out
}

/// How many bytes the first level of indentation of `line` takes up, as
/// [`TextOp::Unindent`] says. Other lines can come after it.
fn first_level(line: &str, width: usize) -> usize {
    let spaces = line.bytes().take(width).take_while(|&b| b == b' ').count();
    let tab = spaces < width && line[spaces..].starts_with('\t');
    spaces + usize::from(tab)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Run an operation on all of `text`.
    fn whole(op: TextOp, text: &str) -> String {
        apply_to(text, op, (0, 0)).content
    }

    /// The simple versions that the faster ones are compared with (ADR-0137).
    mod reference {
        use unicode_segmentation::UnicodeSegmentation;

        pub fn title_case(text: &str) -> String {
            text.split_word_bounds()
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        Some(first) => {
                            first.to_uppercase().collect::<String>()
                                + &chars.as_str().to_lowercase()
                        }
                        None => String::new(),
                    }
                })
                .collect()
        }

        pub fn toggle_case(text: &str) -> String {
            text.chars()
                .flat_map(|c| {
                    if c.is_uppercase() {
                        c.to_lowercase().collect::<Vec<_>>()
                    } else if c.is_lowercase() {
                        c.to_uppercase().collect::<Vec<_>>()
                    } else {
                        vec![c]
                    }
                })
                .collect()
        }

        pub fn map_lines<'a, F>(text: &'a str, f: F) -> String
        where
            F: FnOnce(Vec<&'a str>) -> Vec<&'a str>,
        {
            let (body, trailing) = match text.strip_suffix('\n') {
                Some(body) => (body, "\n"),
                None => (text, ""),
            };
            let lines = f(body.split('\n').collect());
            let mut out = lines.join("\n");
            out.push_str(trailing);
            out
        }

        /// The bytes of the lines with a character in `lo..hi`. A `\n` is a character
        /// of the line it ends, and the last one is left out unless `lo..hi` has it.
        pub fn lines_of(text: &str, lo: usize, hi: usize) -> (usize, usize) {
            let mut at = 0;
            let mut lines = Vec::new();
            for line in text.split_inclusive('\n') {
                lines.push((at, at + line.len()));
                at += line.len();
            }
            lines.retain(|&(start, end)| start < hi && lo < end);
            let end = lines[lines.len() - 1].1;
            let without_ending = end - usize::from(text[..end].ends_with('\n'));
            (lines[0].0, if hi < end { without_ending } else { end })
        }
    }

    #[test]
    fn title_case_keeps_context_sensitive_lowercasing() {
        // `Σ` becomes `ς` at the end of a word and `σ` inside it. Only
        // `str::to_lowercase` on the whole rest of the word gets that right; letter
        // by letter, both would be `σ`.
        let text = "ΟΔΥΣΣΕΥΣ ΣΟΦΟΣ straße ÉCOLE";
        let got = whole(TextOp::TitleCase, text);
        assert_eq!(got, reference::title_case(text));
        assert_eq!(got, "Οδυσσευς Σοφος Straße École");
        // A word of one letter (`a`) has no rest. A letter whose upper case is two
        // characters (`ß`, `ŉ`) works too.
        assert_eq!(whole(TextOp::TitleCase, "a ß ŉ"), "A SS ʼN");
    }

    #[test]
    fn toggle_case_handles_multi_char_mappings() {
        // `ß` becomes `SS` and `İ` becomes `i̇`, both more than one character.
        // Digits and Chinese characters have no case and stay.
        assert_eq!(
            whole(TextOp::ToggleCase, "straße İ 42 日本"),
            "STRASSE i̇ 42 日本"
        );
    }

    #[test]
    fn the_output_of_line_operations_is_sized_up_front() {
        // The new text gets its final size at once and never has to grow, with or
        // without a `\n` at the end. If lines are left out, that is more than it needs.
        for text in ["b\na\nc", "b\na\nc\n", "", "\n", "single"] {
            let out = reorder_lines(text, |mut lines| {
                lines.reverse();
                lines
            });
            assert_eq!(
                out.capacity(),
                out.len(),
                "{text:?}: capacity should match the length exactly"
            );
            assert_eq!(
                out,
                reference::map_lines(text, |mut lines| {
                    lines.reverse();
                    lines
                })
            );
            assert_eq!(filter_map_lines(text, Some).capacity(), text.len());
        }
    }

    const ASC: TextOp = TextOp::SortLines {
        descending: false,
        case_insensitive: false,
    };
    const DESC: TextOp = TextOp::SortLines {
        descending: true,
        case_insensitive: false,
    };
    const ASC_CI: TextOp = TextOp::SortLines {
        descending: false,
        case_insensitive: true,
    };
    const DESC_CI: TextOp = TextOp::SortLines {
        descending: true,
        case_insensitive: true,
    };
    /// All operations.
    const OPS: [TextOp; 16] = [
        ASC,
        DESC,
        ASC_CI,
        DESC_CI,
        TextOp::ReverseLines,
        TextOp::RemoveDuplicateLines,
        TextOp::RemoveBlankLines,
        TextOp::Uppercase,
        TextOp::Lowercase,
        TextOp::TitleCase,
        TextOp::ToggleCase,
        TextOp::TrimTrailingWhitespace,
        TextOp::TabsToSpaces { width: 2 },
        TextOp::SpacesToTabs { width: 2 },
        TextOp::Indent,
        TextOp::Unindent { width: 2 },
    ];

    #[test]
    fn sort_ascending_and_descending() {
        assert_eq!(whole(ASC, "banana\napple\ncherry"), "apple\nbanana\ncherry");
        assert_eq!(
            whole(DESC, "banana\napple\ncherry"),
            "cherry\nbanana\napple"
        );
    }

    #[test]
    fn sort_preserves_a_single_trailing_newline_like_coreutils() {
        // The `\n` at the end belongs to the last line. It must not become an empty
        // first line.
        assert_eq!(whole(ASC, "b\na\n"), "a\nb\n");
        assert_eq!(whole(ASC, "b\na"), "a\nb");
    }

    #[test]
    fn case_insensitive_sort_folds_case_but_keeps_original_casing() {
        assert_eq!(
            whole(ASC_CI, "Banana\napple\nCherry"),
            "apple\nBanana\nCherry"
        );
        // With regard to case, capitals come first.
        assert_eq!(whole(ASC, "Banana\napple\nCherry"), "Banana\nCherry\napple");
        // From last to first, case is ignored in the same way.
        assert_eq!(
            whole(DESC_CI, "Banana\napple\nCherry"),
            "Cherry\nBanana\napple"
        );
    }

    #[test]
    fn reverse_lines() {
        assert_eq!(whole(TextOp::ReverseLines, "a\nb\nc"), "c\nb\na");
        assert_eq!(whole(TextOp::ReverseLines, "a\nb\nc\n"), "c\nb\na\n");
    }

    #[test]
    fn remove_duplicate_lines_keeps_first_occurrence_and_order() {
        assert_eq!(
            whole(TextOp::RemoveDuplicateLines, "a\nb\na\nc\nb"),
            "a\nb\nc"
        );
    }

    #[test]
    fn remove_blank_lines_drops_empty_and_whitespace_only() {
        assert_eq!(
            whole(TextOp::RemoveBlankLines, "a\n\nb\n   \n\t\nc"),
            "a\nb\nc"
        );
    }

    #[test]
    fn case_conversions() {
        assert_eq!(whole(TextOp::Uppercase, "Hello, World"), "HELLO, WORLD");
        assert_eq!(whole(TextOp::Lowercase, "Hello, World"), "hello, world");
        assert_eq!(whole(TextOp::ToggleCase, "Hello, World"), "hELLO, wORLD");
    }

    #[test]
    fn title_case_uses_word_boundaries() {
        assert_eq!(whole(TextOp::TitleCase, "hello world"), "Hello World");
        assert_eq!(whole(TextOp::TitleCase, "HELLO WORLD"), "Hello World");
        // The apostrophe is part of the word (UAX #29).
        assert_eq!(whole(TextOp::TitleCase, "don't stop"), "Don't Stop");
        // A hyphen ends a word, so both halves get a capital.
        assert_eq!(whole(TextOp::TitleCase, "well-known"), "Well-Known");
    }

    #[test]
    fn trim_trailing_whitespace_per_line() {
        assert_eq!(
            whole(TextOp::TrimTrailingWhitespace, "a  \nb\t\n  c \n"),
            "a\nb\n  c\n"
        );
        // Only spaces and tabs go, not a no-break space.
        assert_eq!(whole(TextOp::TrimTrailingWhitespace, "a\u{a0} "), "a\u{a0}");
        // Doing it twice changes nothing more.
        let once = whole(TextOp::TrimTrailingWhitespace, "a  \nb\t");
        assert_eq!(whole(TextOp::TrimTrailingWhitespace, &once), once);
    }

    #[test]
    fn tabs_and_spaces_round_trip_for_pure_indentation() {
        let w = DEFAULT_TAB_WIDTH;
        let spaced = whole(TextOp::TabsToSpaces { width: w }, "\tx\n\t\ty");
        assert_eq!(spaced, "    x\n        y");
        let tabbed = whole(TextOp::SpacesToTabs { width: w }, &spaced);
        assert_eq!(tabbed, "\tx\n\t\ty");
    }

    #[test]
    fn spaces_to_tabs_leaves_a_short_remainder_as_spaces() {
        // Five spaces with width 4 give one tab and one space.
        assert_eq!(whole(TextOp::SpacesToTabs { width: 4 }, "     x"), "\t x");
        // Also at the end of the text.
        assert_eq!(whole(TextOp::SpacesToTabs { width: 4 }, "x     "), "x\t ");
        // A width of zero changes nothing.
        assert_eq!(whole(TextOp::SpacesToTabs { width: 0 }, "   x"), "   x");
    }

    #[test]
    fn indenting_puts_a_tab_in_front_of_each_line_with_selected_text() {
        for (text, selection, want, selected) in [
            // From inside one line to inside another. The caret stays at its end (#466).
            ("one\ntwo\nsix", (1, 5), "\tone\n\ttwo\nsix", (0, 9)),
            ("one\ntwo\nsix", (5, 1), "\tone\n\ttwo\nsix", (9, 0)),
            // The selection ends right at the start of a line, which stays as it is.
            ("one\ntwo\nsix", (0, 8), "\tone\n\ttwo\nsix", (0, 10)),
            // An empty line gets nothing. One with only a space is not empty.
            ("one\n\n \nsix", (0, 6), "\tone\n\n\t \nsix", (0, 8)),
            // The lines above stay as they are too.
            ("one\ntwo\n  six", (6, 11), "one\n\ttwo\n\t  six", (4, 15)),
            // Every line ending that the editor knows ends a line (ADR-0027).
            (
                "a\rb\r\rc\r\n\r\nd",
                (2, 11),
                "a\r\tb\r\r\tc\r\n\r\n\td",
                (2, 14),
            ),
            ("a\rb\r\nc", (0, 2), "\ta\rb\r\nc", (0, 3)),
            ("a\rb\n\rc", (3, 4), "a\r\tb\n\rc", (2, 5)),
        ] {
            let applied = apply_to(text, TextOp::Indent, selection);
            assert_eq!(applied.content, want, "{text:?} {selection:?}");
            assert_eq!(applied.selection, selected, "{text:?} {selection:?}");
        }
    }

    #[test]
    fn unindenting_takes_one_level_from_the_start_of_each_line() {
        let unindented = |text: &str| TextOp::Unindent { width: 4 }.apply(text);
        for (line, want) in [
            ("\ta", "a"),
            ("\t\ta", "\ta"),
            ("\t  a", "  a"),
            ("    a", "a"),
            ("      a", "  a"),
            ("  a", "a"),
            // The tab is as wide as the spaces before it leave it, so this is one level.
            ("  \ta", "a"),
            ("   \t\ta", "\ta"),
            ("    \ta", "\ta"),
            // Nothing to take away, or nothing else in the line.
            ("a\tb  ", "a\tb  "),
            ("\u{a0}a", "\u{a0}a"),
            ("", ""),
            ("  ", ""),
        ] {
            assert_eq!(unindented(line), want);
            // The same in the middle of a text, with every kind of line ending.
            let lines = |line| format!("x\n{line}\r{line}\r\n{line}\n\r{line}\n");
            assert_eq!(unindented(&lines(line)), lines(want));
        }
        assert_eq!(TextOp::Unindent { width: 2 }.apply("   a\n\tb"), " a\nb");
        // Two spaces are selected, but the whole level goes.
        let applied = apply_to("a\n    b\nc", TextOp::Unindent { width: 4 }, (0, 4));
        assert_eq!(applied.content, "a\nb\nc");
        assert_eq!(applied.selection, (0, 3));
    }

    #[test]
    fn unindenting_in_one_line_leaves_the_caret_and_the_selection_at_the_same_text() {
        // `[` is where the selection begins and `|` the caret, on either side of it.
        let op = TextOp::Unindent { width: 4 };
        for (before, after) in [
            ("\ta\n\tb|c\n\td", "\ta\nb|c\n\td"),
            ("\t\tb|\n", "\tb|\n"),
            ("a\r    bc|\r  d", "a\rbc|\r  d"),
            ("  \tb|", "b|"),
            ("|\tb", "|b"),
            ("    \n|\tb", "    \n|b"),
            // The caret is inside what goes, or right behind it.
            ("a\n  |  b", "a\n|b"),
            ("a\n    |b", "a\n|b"),
            ("a\n    |", "a\n|"),
            // A selection within the line, made in either direction.
            ("\ta\n\tb[cd|e", "\ta\nb[cd|e"),
            ("\ta\n\tb|cd[e", "\ta\nb|cd[e"),
            ("  [  é|\nb", "[é|\nb"),
            ("[  |  é", "[|é"),
            // Nothing to take away.
            ("\ta\nb|c", "\ta\nb|c"),
            ("\ta\n|\n\tb", "\ta\n|\n\tb"),
            ("|", "|"),
        ] {
            let place = |marked: &str, mark: char, other: char| {
                marked
                    .find(mark)
                    .map(|at| marked[..at].replace(other, "").len())
            };
            let read = |marked: &str| {
                let caret = place(marked, '|', '[').unwrap();
                let content = marked.replace(['[', '|'], "");
                let selection = (place(marked, '[', '|').unwrap_or(caret), caret);
                Applied { content, selection }
            };
            let Applied { content, selection } = read(before);
            assert_eq!(apply_to(&content, op, selection), read(after), "{before:?}");
        }
    }

    #[test]
    fn selection_scopes_the_op_and_line_ops_widen_to_whole_lines() {
        let text = "zebra\napple\nmango\n";
        // Only the "pp" in "apple" is selected (bytes 6..8). An operation on lines
        // takes the whole line, and sorting one line changes nothing. Without
        // growing, it would have sorted the two letters.
        let applied = apply_to(text, ASC, (6, 8));
        assert_eq!(applied.content, text);

        // From inside line 1 to inside line 2: those two are sorted, and line 3
        // stays.
        let applied = apply_to(text, ASC, (2, 8));
        assert_eq!(applied.content, "apple\nzebra\nmango\n");
    }

    #[test]
    fn a_line_op_leaves_out_a_line_the_selection_ends_at_the_start_of() {
        // Regression (#227): whole lines are selected with the `\n` of the last one, so
        // the selection ends at the start of the next line, and that line changed too.
        let cases = [
            // Two whole lines, as Shift+Down twice selects them.
            ("z\nb\na", (0, 4), "b\nz\na", (0, 4)),
            // Only one `\n`, which belongs to the line before it.
            ("z\nb\na", (1, 2), "z\nb\na", (0, 2)),
            // Up to the start of an empty line, and past it, which selects it.
            ("z\nb\n\na", (0, 4), "b\nz\n\na", (0, 4)),
            ("z\nb\n\na", (0, 5), "\nb\nz\na", (0, 5)),
            // Up to the end of a text that ends with a `\n`.
            ("c\nz\nb\n", (2, 6), "c\nb\nz\n", (2, 6)),
            // Without the last `\n`, as a triple-click selects a line.
            ("z\nb\na", (0, 3), "b\nz\na", (0, 3)),
        ];
        for (text, selection, sorted, selected) in cases {
            let applied = apply_to(text, ASC, selection);
            assert_eq!(applied.content, sorted, "{text:?} {selection:?}");
            assert_eq!(applied.selection, selected, "{text:?} {selection:?}");
            assert_eq!(
                reference::lines_of(text, selection.0, selection.1),
                selected,
                "{text:?} {selection:?}"
            );
            // Doing it again works on the same lines, so nothing changes.
            assert_eq!(apply_to(&applied.content, ASC, selected), applied);
        }
    }

    #[test]
    fn removing_only_blank_lines_leaves_none_of_them_behind() {
        let remove = |text, selection| apply_to(text, TextOp::RemoveBlankLines, selection);
        // The two blank lines are selected, and the next line is not (#227).
        let applied = remove("a\n\n \nb", (2, 5));
        assert_eq!(applied.content, "a\nb");
        assert_eq!(applied.selection, (2, 2));
        assert_eq!(remove("\n\nb", (0, 2)).content, "b");
        assert_eq!(remove("a\n\n\n", (2, 4)).content, "a\n");
        // A text that ends with a `\n` still does afterwards (ADR-0146).
        assert_eq!(remove("\n \n", (0, 3)).content, "\n");
        assert_eq!(remove("\n \n", (0, 0)).content, "\n");
        // The last blank line is selected without its ending, as after Shift+End (#339).
        for (text, selection, want, caret) in
            [("a\n  \nb", (2, 4), "a\nb", 2), (" \nb", (0, 1), "b", 0)]
        {
            let applied = remove(text, selection);
            assert_eq!(applied.content, want);
            assert_eq!(applied.selection, (caret, caret));
        }
    }

    #[test]
    fn removing_blank_lines_at_the_end_leaves_no_empty_line() {
        // Regression (#339): the last line has no ending, and the one before it stayed.
        // So an empty line was still there.
        for (text, selection, want) in [
            ("a\n  ", (2, 4), "a"),
            ("a\n  ", (3, 4), "a"),
            ("a\n\n \n  ", (2, 7), "a"),
            // The blank line before them is not selected, so it stays.
            ("a\n\n  ", (3, 5), "a\n"),
            (" \n  ", (2, 4), " "),
            // An ending of two characters goes as a whole, and never more than one ending.
            ("a\r  ", (2, 4), "a"),
            ("a\r\n  ", (3, 5), "a"),
            ("a\r\n\r  ", (4, 6), "a\r\n"),
        ] {
            let applied = apply_to(text, TextOp::RemoveBlankLines, selection);
            assert_eq!(applied.content, want, "{text:?} {selection:?}");
            assert_eq!(applied.selection, (want.len(), want.len()), "{text:?}");
        }
    }

    #[test]
    fn a_line_ending_that_was_not_selected_is_not_selected_afterwards() {
        let reverse = |text, end| apply_to(text, TextOp::ReverseLines, (0, end));
        assert_eq!(reverse("a\rb\r\nc", 3).selection, (0, 3));
    }

    #[test]
    fn an_empty_last_line_is_still_selected_for_the_next_operation() {
        // Regression (#340): it was left out, so the second time changed nothing.
        for (text, selection, once) in [
            ("\nb\nc", (0, 2), "b\n\nc"),
            ("\r\nb\rc", (0, 3), "b\r\n\rc"),
            ("\n\nb\nc", (0, 3), "b\n\n\nc"),
        ] {
            let first = apply_to(text, TextOp::ReverseLines, selection);
            assert_eq!(first.content, once);
            let second = apply_to(once, TextOp::ReverseLines, first.selection);
            assert_eq!(second.content, text);
        }
        // If the empty line is all there is, nothing is selected.
        let trimmed = apply_to("  \nb", TextOp::TrimTrailingWhitespace, (0, 2));
        assert_eq!(trimmed.selection, (0, 0));
    }

    #[test]
    fn a_selection_made_backwards_is_given_back_backwards() {
        // Regression (#466): the caret went to the other end, and the view with it.
        for (op, want) in [(TextOp::Uppercase, (8, 2)), (TextOp::ReverseLines, (8, 0))] {
            let applied = apply_to("ab cd\nef\n", op, (8, 2));
            assert_eq!(applied.selection, want, "{op:?}");
        }
    }

    #[test]
    fn character_op_touches_exactly_the_selection() {
        let text = "hello world";
        // Only "world" is selected.
        let applied = apply_to(text, TextOp::Uppercase, (6, 11));
        assert_eq!(applied.content, "hello WORLD");
        // The returned range covers the changed part.
        assert_eq!(applied.selection, (6, 11));
    }

    #[test]
    fn reversed_and_out_of_range_selection_never_panics() {
        let text = "abé"; // 'é' is bytes 2..4
        // A reversed selection that ends far outside the text is fine.
        let applied = apply_to(text, TextOp::Uppercase, (999, 0));
        assert_eq!(applied.content, "ABÉ");
        // Nothing is selected between two equal offsets, so the whole text changes. An
        // offset inside a character is moved to its start, and does not panic.
        let applied = apply_to(text, TextOp::Uppercase, (3, 3));
        assert_eq!(applied.content, "ABÉ");
        let applied = apply_to(text, TextOp::Uppercase, (0, 3));
        assert_eq!(applied.content, "ABé");
    }

    #[test]
    fn without_a_selection_the_caret_keeps_its_line_number_and_place() {
        // The `|` is the caret.
        let trim = TextOp::TrimTrailingWhitespace;
        let to_tabs = TextOp::SpacesToTabs { width: 4 };
        for (op, before, after) in [
            // The place is not counted in bytes: "é" has two.
            (ASC, "d\né|c\nbbb\na", "a\nb|bb\nd\néc"),
            (TextOp::ReverseLines, "éa\nb|b", "bb\né|a"),
            (TextOp::ReverseLines, "a|b\ncd", "c|d\nab"),
            // A letter can have several characters, and the caret is never inside one.
            (
                TextOp::ReverseLines,
                "a|b\n\u{1f44d}\u{1f3fd}c",
                "\u{1f44d}\u{1f3fd}|c\nab",
            ),
            (ASC, "z|b\ne\u{301}t", "e\u{301}|t\nzb"),
            (
                TextOp::ReverseLines,
                "\u{1f44d}\u{1f3fd}|c\nab",
                "a|b\n\u{1f44d}\u{1f3fd}c",
            ),
            // The line is shorter now, so the caret goes to its end.
            (TextOp::ReverseLines, "a\r\nbc|d\re\nf", "f\r\ne|\rbcd\na"),
            // The text beside the caret has moved up, but the caret has not.
            (TextOp::RemoveDuplicateLines, "a\na\nb|c\nde", "a\nbc\nd|e"),
            // There are fewer lines now, so it goes to the last one.
            (TextOp::RemoveBlankLines, "a\n\n\nb|c", "a\nb|c"),
            (TextOp::RemoveBlankLines, "a\n\n\nb|c\n", "a\nbc\n|"),
            (trim, "a  \nb |c  \nd  ", "a\nb |c\nd"),
            (trim, "a  \rb  | \rd  ", "a\rb|\rd"),
            (trim, "a  \nb  \n|", "a\nb\n|"),
            // What is before the caret gets longer or shorter.
            (TextOp::Uppercase, "ŉ\nŉa|b\nŉ", "ʼN\nʼNA|B\nʼN"),
            (
                TextOp::TabsToSpaces { width: 4 },
                "\ta\n\tb|c",
                "    a\n    b|c",
            ),
            (to_tabs, "    a\n    b|c", "\ta\n\tb|c"),
            // The caret is between spaces, and some of them become one tab.
            (to_tabs, "  |  é", "|\té"),
            (to_tabs, "a     |   é", "a\t|\té"),
            (to_tabs, "     | é", "\t | é"),
        ] {
            let caret = before.find('|').unwrap();
            let applied = apply_to(&before.replace('|', ""), op, (caret, caret));
            let (caret, end) = applied.selection;
            assert_eq!(caret, end, "{op:?} on {before:?}");
            let mut text = applied.content;
            text.insert(caret, '|');
            assert_eq!(text, after, "{op:?} on {before:?}");
        }
    }

    #[test]
    fn empty_document_is_left_empty() {
        assert_eq!(whole(ASC, ""), "");
        assert_eq!(whole(TextOp::RemoveBlankLines, ""), "");
        assert_eq!(whole(TextOp::Uppercase, ""), "");
    }

    proptest! {
        /// Sorting keeps all lines and only changes their order. Doing it twice
        /// changes nothing more.
        #[test]
        fn sorting_keeps_every_line_and_doing_it_again_changes_nothing(text in "[a-c\n]{0,40}") {
            let sorted = whole(ASC, &text);
            let mut before: Vec<&str> = text.split('\n').collect();
            let mut after: Vec<&str> = sorted.split('\n').collect();
            before.sort_unstable();
            after.sort_unstable();
            prop_assert_eq!(before, after);
            prop_assert_eq!(whole(ASC, &sorted), sorted);
        }

        /// After removing duplicates no line is there twice, and doing it again
        /// changes nothing.
        #[test]
        fn removing_duplicate_lines_leaves_none_and_doing_it_again_changes_nothing(text in "[a-c\n]{0,40}") {
            let once = whole(TextOp::RemoveDuplicateLines, &text);
            prop_assert_eq!(whole(TextOp::RemoveDuplicateLines, &once), once.clone());
            // Take off one `\n` at the end first, as the operations do, or it counts
            // as an empty line. After that, no line may be the same as an earlier
            // one.
            let body = once.strip_suffix('\n').unwrap_or(&once);
            let mut seen = std::collections::HashSet::new();
            for l in body.split('\n') {
                prop_assert!(seen.insert(l), "duplicate line survived: {:?}", l);
            }
        }

        /// The operations on upper and lower case give the same as the simple
        /// versions for any text: ASCII or not, with a sigma at the end of a word,
        /// `ß`, combining accents, digits and punctuation.
        #[test]
        fn case_ops_match_their_reference_forms(
            text in "[a-zA-Z0-9 .'\\-ΣσςΟΔΥΕßİiı日本é\u{301}\n]{0,40}",
            any in ".{0,30}",
        ) {
            for t in [&text, &any] {
                prop_assert_eq!(title_case(t), reference::title_case(t));
                prop_assert_eq!(toggle_case(t), reference::toggle_case(t));
            }
        }

        /// In a text without a `\r`, an operation on lines gives what splitting at `\n`
        /// and joining with it gives.
        #[test]
        fn line_ops_match_split_and_join(text in "[ab \t\n]{0,40}") {
            type Lines = for<'a> fn(Vec<&'a str>) -> Vec<&'a str>;
            let ops: [(TextOp, Lines); 5] = [
                (ASC, |mut lines| {
                    lines.sort_unstable();
                    lines
                }),
                (TextOp::ReverseLines, |mut lines| {
                    lines.reverse();
                    lines
                }),
                (TextOp::RemoveDuplicateLines, |lines| {
                    let mut seen = HashSet::new();
                    lines.into_iter().filter(|line| seen.insert(*line)).collect()
                }),
                (TextOp::RemoveBlankLines, |lines| {
                    lines.into_iter().filter(|line| !line.trim().is_empty()).collect()
                }),
                (TextOp::TrimTrailingWhitespace, |lines| {
                    lines.into_iter().map(|line| line.trim_end_matches([' ', '\t'])).collect()
                }),
            ];
            for (op, f) in ops {
                prop_assert_eq!(op.apply(&text), reference::map_lines(&text, f), "{:?}", op);
            }
        }

        /// An operation on lines changes the lines with a selected character and no
        /// others (#227), and what it returns as the selection is those lines.
        #[test]
        fn line_ops_change_exactly_the_lines_with_a_selected_character(
            text in "[ab\n]{1,20}",
            a in 0usize..20,
            len in 1usize..20,
        ) {
            let lo = a.min(text.len() - 1);
            let hi = (lo + len).min(text.len());
            let (start, end) = reference::lines_of(&text, lo, hi);
            let applied = apply_to(&text, TextOp::ReverseLines, (lo, hi));
            let lines = whole(TextOp::ReverseLines, &text[start..end]);
            // The ending of an empty last line is selected, unless there is none (#340).
            let more = lines.ends_with('\n') && !text[..end].ends_with('\n') && end < text.len();
            let new_end = start + lines.len() + usize::from(more);
            prop_assert_eq!(applied.selection, (start, new_end));
            prop_assert_eq!(
                applied.content,
                [&text[..start], lines.as_str(), &text[end..]].concat()
            );
        }

        /// Two times `Reverse Lines` brings the text back (#340). The `c` is there so that
        /// the selection never goes to the end of the text.
        #[test]
        fn reversing_selected_lines_twice_brings_them_back(
            text in "[ab\n]{1,20}\nc",
            a in 0usize..20,
            len in 1usize..20,
        ) {
            let lo = a.min(text.len() - 3);
            let hi = (lo + len).min(text.len() - 2);
            let once = apply_to(&text, TextOp::ReverseLines, (lo, hi));
            let twice = apply_to(&once.content, TextOp::ReverseLines, once.selection);
            prop_assert_eq!(twice.content, text);
        }

        /// `Remove Blank Lines` on a selection gives what splitting at `\n`, leaving out
        /// the blank lines with a selected character, and joining gives (#339).
        #[test]
        fn removing_selected_blank_lines_matches_split_and_join(
            text in "[a \n]{1,20}",
            a in 0usize..20,
            len in 1usize..20,
        ) {
            let lo = a.min(text.len() - 1);
            let hi = (lo + len).min(text.len());
            let mut end = 0;
            let want = reference::map_lines(&text, |mut lines| {
                lines.retain(|line| {
                    let start = end;
                    end += line.len() + 1;
                    let selected = start < hi && lo < end;
                    !(selected && line.trim().is_empty())
                });
                lines
            });
            let applied = apply_to(&text, TextOp::RemoveBlankLines, (lo, hi));
            prop_assert_eq!(applied.content, want);
        }

        /// A file that ends its lines with `\r` gets from every operation what the same
        /// file with `\n` gets, on the whole text and on a selection (#235).
        #[test]
        fn a_cr_file_is_treated_like_an_lf_file(
            text in "[aB' \t\n]{0,24}",
            selection in prop_oneof![(0usize..26).prop_map(|at| (at, at)), (0usize..26, 0usize..26)],
        ) {
            for op in OPS {
                let mut want = apply_to(&text, op, selection);
                want.content = want.content.replace('\n', "\r");
                let got = apply_to(&text.replace('\n', "\r"), op, selection);
                prop_assert_eq!(got, want, "{:?}", op);
            }
        }

        /// Without a selection, the caret goes where a simple way to say it wants it.
        #[test]
        fn the_caret_goes_to_its_place_in_any_text(
            text in "[aŉΣȺ \t\n]{0,40}",
            caret in 0usize..90,
        ) {
            let before = &text[..floor_boundary(&text, caret)];
            for op in OPS {
                let applied = apply_to(&text, op, (caret, caret));
                let new = applied.content;
                let want = if op == (TextOp::Unindent { width: 2 }) {
                    // Only this line changes, and the caret stays beside the same text.
                    let start = before.rfind('\n').map_or(0, |i| i + 1);
                    before.len().saturating_sub(text.len() - new.len()).max(start)
                } else if op.is_line_op() {
                    let lines: Vec<_> = new.split_inclusive('\n').chain([""]).collect();
                    let last = new.matches('\n').count();
                    let line = before.matches('\n').count().min(last);
                    let column = before.rsplit('\n').next().unwrap().chars().count();
                    let start = lines[..line].concat();
                    let place = lines[line].trim_end_matches('\n').chars().take(column);
                    start.len() + place.collect::<String>().len()
                } else if op == (TextOp::SpacesToTabs { width: 2 }) {
                    // The last place that is not behind the caret, with two spaces for a tab.
                    let wide = |text: &str| text.replace('\t', "  ").len();
                    let mut places = (0..=new.len()).rev().filter(|&at| new.is_char_boundary(at));
                    places.find(|&at| wide(&new[..at]) <= wide(before)).unwrap()
                } else {
                    op.apply(before).len()
                };
                prop_assert_eq!(applied.selection, (want, want), "{:?} gives {:?}", op, new);
            }
        }

        /// Shift+Tab takes back what Tab did, on the lines that are selected after it.
        /// Outside the selected lines nothing changes.
        #[test]
        fn unindenting_takes_back_indenting(
            text in "[ a\t\n\r]{0,30}",
            a in 0usize..32,
            b in 0usize..32,
        ) {
            let (a, b) = (a.min(b), a.max(b).min(text.len()));
            prop_assume!(a < b);
            let indented = apply_to(&text, TextOp::Indent, (a, b));
            let (start, end) = indented.selection;
            let lines = &indented.content[start..end];
            prop_assert!(lines.split(['\n', '\r']).all(|line| line.is_empty() || line.starts_with('\t')));
            let after = &indented.content[end..];
            prop_assert!(text.starts_with(&indented.content[..start]) && text.ends_with(after));
            let op = TextOp::Unindent { width: 4 };
            let back = apply_to(&indented.content, op, indented.selection);
            prop_assert_eq!(back.content, text);
        }

        /// The text before and after the changed part stays the same, and no text
        /// or selection causes a panic.
        #[test]
        fn apply_to_preserves_surrounding_text(
            text in ".{0,60}",
            a in 0usize..70,
            b in 0usize..70,
        ) {
            let applied = apply_to(&text, TextOp::Uppercase, (a, b));
            let lo = floor_boundary(&text, a.min(b));
            let hi = floor_boundary(&text, a.max(b));
            // Only a real selection has text around it. An empty one means the
            // whole document.
            if lo < hi {
                prop_assert!(applied.content.starts_with(&text[..lo]));
                prop_assert!(applied.content.ends_with(&text[hi..]));
            }
        }
    }
}
