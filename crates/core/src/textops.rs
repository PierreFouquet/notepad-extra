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
//! ([`TextOp::is_line_op`]) grows the selection to whole lines first. The others
//! change just what is selected (ADR-0029).
//!
//! ## Line endings
//!
//! A load turns every `\r\n` into `\n` (see [`crate::text::EndOfLine`]), so the
//! operations on lines split at `\n` only, apart from indenting (`LINE_ENDS`). A
//! pasted `\r\n` keeps its `\r` (ADR-0021). One `\n` at the very end belongs to the
//! last line and does not start another one (ADR-0146). So sorting `"b\na\n"` gives
//! `"a\nb\n"`.

use crate::find::floor_boundary;
use unicode_segmentation::UnicodeSegmentation;

/// How many spaces make a tab when the shell converts one into the other, and a level
/// of indentation. It is to become a preference (#300, ADR-0148).
pub const DEFAULT_TAB_WIDTH: usize = 4;

/// Where [`TextOp::Indent`] and [`TextOp::Unindent`] end a line. In text with a `\r`,
/// the editor ends its lines there too (ADR-0027).
const LINE_ENDS: [char; 2] = ['\n', '\r'];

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
    Unindent { width: usize },
}

/// What [`apply_to`] returns: the new text, and the range that was changed, so that
/// the shell can select it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The whole document with the change in it.
    pub content: String,
    /// The bytes `[start, end)` that the changed part takes up now.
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
            } => map_lines(text, |lines| {
                sort_lines(lines, descending, case_insensitive)
            }),
            TextOp::ReverseLines => map_lines(text, |mut lines| {
                lines.reverse();
                lines
            }),
            TextOp::RemoveDuplicateLines => map_lines(text, remove_duplicate_lines),
            TextOp::RemoveBlankLines => map_lines(text, |lines| {
                lines.into_iter().filter(|l| !l.trim().is_empty()).collect()
            }),
            TextOp::Uppercase => text.to_uppercase(),
            TextOp::Lowercase => text.to_lowercase(),
            TextOp::TitleCase => title_case(text),
            TextOp::ToggleCase => toggle_case(text),
            TextOp::TrimTrailingWhitespace => map_lines(text, |lines| {
                lines
                    .into_iter()
                    .map(|l| l.trim_end_matches([' ', '\t']))
                    .collect()
            }),
            TextOp::TabsToSpaces { width } => text.replace('\t', &" ".repeat(width)),
            TextOp::SpacesToTabs { width } => spaces_to_tabs(text, width),
            TextOp::Indent => {
                let mut out = String::with_capacity(text.len());
                for line in text.split_inclusive(LINE_ENDS) {
                    if !line.starts_with(LINE_ENDS) {
                        out.push('\t');
                    }
                    out.push_str(line);
                }
                out
            }
            TextOp::Unindent { width } => {
                let mut out = String::with_capacity(text.len());
                for line in text.split_inclusive(LINE_ENDS) {
                    out.push_str(&line[first_level(line, width)..]);
                }
                out
            }
        }
    }
}

/// Run `op` on the part of `content` that `selection` stands for: that range of
/// bytes, or the whole document for `None` and for an empty range.
///
/// Any range is allowed, also one that is reversed or too long, or that ends inside
/// a character. For an operation on lines it grows to whole lines first.
pub fn apply_to(content: &str, op: TextOp, selection: Option<(usize, usize)>) -> Applied {
    let (start, end) = region(content, op, selection);
    let transformed = op.apply(&content[start..end]);
    let mut new_content = String::with_capacity(content.len() - (end - start) + transformed.len());
    new_content.push_str(&content[..start]);
    new_content.push_str(&transformed);
    let new_end = new_content.len();
    new_content.push_str(&content[end..]);
    Applied {
        content: new_content,
        selection: (start, new_end),
    }
}

/// The bytes `[start, end)` an operation changes: the selection, or the whole document
/// without one. For an operation on lines, all lines the selection touches. Only
/// [`TextOp::Indent`] and [`TextOp::Unindent`] leave out a last line in which nothing is
/// selected, and end a line at a `\r` too. The others do not yet (#227, #235).
fn region(content: &str, op: TextOp, selection: Option<(usize, usize)>) -> (usize, usize) {
    let (a, b) = match selection {
        Some((x, y)) => {
            let lo = floor_boundary(content, x.min(y));
            let hi = floor_boundary(content, x.max(y));
            if lo < hi {
                (lo, hi)
            } else {
                (0, content.len()) // an empty selection means everything
            }
        }
        None => (0, content.len()),
    };
    if matches!(op, TextOp::Indent | TextOp::Unindent { .. }) {
        let start = content[..a].rfind(LINE_ENDS).map_or(0, |i| i + 1);
        let end = if content[..b].ends_with(LINE_ENDS) {
            b
        } else {
            content[b..]
                .find(LINE_ENDS)
                .map_or(content.len(), |i| b + i)
        };
        (start, end)
    } else if op.is_line_op() {
        let start = content[..a].rfind('\n').map_or(0, |i| i + 1);
        let end = content[b..].find('\n').map_or(content.len(), |i| b + i);
        (start, end)
    } else {
        (a, b)
    }
}

/// Split `text` into lines, change them with `f`, and join them again. One `\n` at
/// the very end is kept aside (ADR-0146), so `f` never sees the empty line that
/// `split('\n')` would add for it.
fn map_lines<'a, F>(text: &'a str, f: F) -> String
where
    F: FnOnce(Vec<&'a str>) -> Vec<&'a str>,
{
    let (body, trailing) = match text.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (text, ""),
    };
    let lines = f(body.split('\n').collect());
    // Reserve the exact size (ADR-0136). `lines.join` would do that too, but
    // without room for the last `\n`, and adding that would copy a large document
    // once more.
    let total: usize = lines.iter().map(|l| l.len()).sum::<usize>()
        + lines.len().saturating_sub(1)
        + trailing.len();
    let mut out = String::with_capacity(total);
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    out.push_str(trailing);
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

/// Remove every line that is the same as an earlier one. The others keep their
/// order.
fn remove_duplicate_lines(lines: Vec<&str>) -> Vec<&str> {
    // With room for all lines from the start, the set never has to grow (#126).
    let mut seen = std::collections::HashSet::with_capacity(lines.len());
    lines.into_iter().filter(|l| seen.insert(*l)).collect()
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
/// [`TextOp::Unindent`] says.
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
        apply_to(text, op, None).content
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
    fn map_lines_output_is_sized_exactly() {
        // The new text gets its final size at once and never has to grow, with or
        // without a `\n` at the end.
        for text in ["b\na\nc", "b\na\nc\n", "", "\n", "single"] {
            let out = map_lines(text, |mut lines| {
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
        // A width of zero changes nothing.
        assert_eq!(whole(TextOp::SpacesToTabs { width: 0 }, "   x"), "   x");
    }

    #[test]
    fn indenting_puts_a_tab_in_front_of_each_line_with_selected_text() {
        for (text, selection, want, selected) in [
            // From inside one line to inside another, in either direction.
            ("one\ntwo\nsix", (1, 5), "\tone\n\ttwo\nsix", (0, 9)),
            ("one\ntwo\nsix", (5, 1), "\tone\n\ttwo\nsix", (0, 9)),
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
            let applied = apply_to(text, TextOp::Indent, Some(selection));
            assert_eq!(applied.content, want, "{text:?} {selection:?}");
            assert_eq!(applied.selection, selected, "{text:?} {selection:?}");
        }
    }

    #[test]
    fn unindenting_takes_one_level_from_the_start_of_each_line() {
        let unindented = |text: &str| whole(TextOp::Unindent { width: 4 }, text);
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
        assert_eq!(whole(TextOp::Unindent { width: 2 }, "   a\n\tb"), " a\nb");
        // Two spaces are selected, but the whole level goes.
        let applied = apply_to("a\n    b\nc", TextOp::Unindent { width: 4 }, Some((0, 4)));
        assert_eq!(applied.content, "a\nb\nc");
        assert_eq!(applied.selection, (0, 3));
    }

    #[test]
    fn selection_scopes_the_op_and_line_ops_widen_to_whole_lines() {
        let text = "zebra\napple\nmango\n";
        // Only the "pp" in "apple" is selected (bytes 6..8). An operation on lines
        // takes the whole line, and sorting one line changes nothing. Without
        // growing, it would have sorted the two letters.
        let applied = apply_to(text, ASC, Some((6, 8)));
        assert_eq!(applied.content, text);

        // From inside line 1 to inside line 2: those two are sorted, and line 3
        // stays.
        let applied = apply_to(text, ASC, Some((2, 8)));
        assert_eq!(applied.content, "apple\nzebra\nmango\n");
    }

    #[test]
    fn character_op_touches_exactly_the_selection() {
        let text = "hello world";
        // Only "world" is selected.
        let applied = apply_to(text, TextOp::Uppercase, Some((6, 11)));
        assert_eq!(applied.content, "hello WORLD");
        // The returned range covers the changed part.
        assert_eq!(applied.selection, (6, 11));
    }

    #[test]
    fn reversed_and_out_of_range_selection_never_panics() {
        let text = "abé"; // 'é' is bytes 2..4
        // A reversed selection that ends far outside the text is fine.
        let applied = apply_to(text, TextOp::Uppercase, Some((999, 0)));
        assert_eq!(applied.content, "ABÉ");
        // An offset inside a character is moved, and does not panic.
        let _ = apply_to(text, TextOp::Uppercase, Some((3, 3)));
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
        fn sort_is_a_permutation_and_idempotent(text in "[a-c\n]{0,40}") {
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
        fn dedupe_is_idempotent_subset(text in "[a-c\n]{0,40}") {
            let once = whole(TextOp::RemoveDuplicateLines, &text);
            prop_assert_eq!(whole(TextOp::RemoveDuplicateLines, &once), once.clone());
            // Take off one `\n` at the end first, as `map_lines` does, or it counts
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

        /// Joining lines gives the same as `join` with a `\n` at the end.
        #[test]
        fn map_lines_matches_join(text in "[a-c\n]{0,40}") {
            fn sorted(mut lines: Vec<&str>) -> Vec<&str> {
                lines.sort_unstable();
                lines
            }
            prop_assert_eq!(map_lines(&text, sorted), reference::map_lines(&text, sorted));
        }

        /// Shift+Tab takes back what Tab did, on the lines that are selected after it.
        /// Outside the selected lines nothing changes.
        #[test]
        fn unindenting_takes_back_indenting(
            text in "[ a\t\n\r]{0,30}",
            a in 0usize..32,
            b in 0usize..32,
        ) {
            let indented = apply_to(&text, TextOp::Indent, Some((a, b)));
            let (start, end) = indented.selection;
            let lines = &indented.content[start..end];
            prop_assert!(lines.split(LINE_ENDS).all(|line| line.is_empty() || line.starts_with('\t')));
            let after = &indented.content[end..];
            prop_assert!(text.starts_with(&indented.content[..start]) && text.ends_with(after));
            let op = TextOp::Unindent { width: 4 };
            let back = apply_to(&indented.content, op, Some(indented.selection));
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
            let applied = apply_to(&text, TextOp::Uppercase, Some((a, b)));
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
