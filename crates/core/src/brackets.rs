//! Which brackets belong together (#41), and which have no partner (#658).
//!
//! A closing bracket belongs to the nearest open one of its own kind before it. Those that
//! were opened in between and are still open then have no partner. Only `()`, `[]` and `{}`
//! count, in strings and comments too (ADR-0290).
//!
//! So whether a bracket has a partner can depend on the whole text. [`without_partner`]
//! goes through it once and lists those that have none. The document keeps that list, and
//! [`match_at`] needs it to find the partner of one bracket (ADR-0289).

/// A bracket next to the caret and its partner, as byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketMatch {
    /// The bracket next to the caret.
    pub here: usize,
    /// The bracket that belongs to it.
    pub partner: usize,
}

/// The byte offsets of all brackets in `text` that have no partner, in order. The list has
/// exactly the size it needs.
pub(crate) fn without_partner(text: &str) -> Vec<usize> {
    // The brackets that are still open, one list for each kind. This is a loop and not a
    // recursion, or deep nesting would overflow the stack.
    let mut open: [Vec<usize>; 3] = Default::default();
    let mut lone = Vec::new();
    // All brackets are ASCII, and no byte of a longer UTF-8 character looks like one.
    for (at, byte) in text.bytes().enumerate() {
        let Some((kind, opens)) = bracket(byte) else {
            continue;
        };
        if opens {
            open[kind].push(at);
        } else if let Some(partner) = open[kind].pop() {
            // Whatever was opened between the two can no longer be closed.
            for others in &mut open {
                while let Some(other) = others.pop_if(|other| *other > partner) {
                    lone.push(other);
                }
            }
        } else {
            lone.push(at);
        }
    }
    lone.extend(open.into_iter().flatten());
    // Long parts of it are in order already, and this sort makes use of that.
    lone.sort();
    lone.shrink_to_fit();
    lone
}

/// The bracket next to `caret` and its partner, or `None` if there is no bracket there or
/// one without a partner. `lone` is what [`without_partner`] gives for `text`.
///
/// The caret is *between* two characters, and both are looked at. If both are brackets,
/// only the one before the caret counts (ADR-0128).
///
/// Any `caret` is allowed: it is moved to a character boundary inside the text, so this
/// never panics.
pub(crate) fn match_at(text: &str, lone: &[usize], caret: usize) -> Option<BracketMatch> {
    let caret = crate::find::floor_boundary(text, caret);
    let bytes = text.as_bytes();
    let is_bracket = |at: &usize| bytes.get(*at).is_some_and(|&byte| bracket(byte).is_some());
    let before = caret.checked_sub(1).filter(is_bracket);
    let here = before.or_else(|| Some(caret).filter(is_bracket))?;
    let partner = partner_of(bytes, lone, here)?;
    Some(BracketMatch { here, partner })
}

/// The partner of the bracket at `here`: forwards for an opening bracket, backwards for a
/// closing one. `None` if it is in `lone`.
fn partner_of(bytes: &[u8], lone: &[usize], here: usize) -> Option<usize> {
    let (before, behind) = lone.split_at(lone.partition_point(|&at| at < here));
    if behind.first() == Some(&here) {
        return None;
    }
    let (_, opens) = bracket(bytes[here])?;
    if opens {
        balanced_at(bytes, here..bytes.len(), behind.iter())
    } else {
        balanced_at(bytes, (0..=here).rev(), before.iter().rev())
    }
}

/// The first of `places` where as many brackets have been closed as opened. Those in `lone`
/// do not count, and the others are always closed in the reverse order, so their kind does
/// not matter.
///
/// `lone` has the same order as `places`, and both are walked together. If each bracket was
/// looked up in the list, a text full of brackets would take about 30 times as long.
fn balanced_at<'a>(
    bytes: &[u8],
    mut places: impl Iterator<Item = usize>,
    lone: impl Iterator<Item = &'a usize>,
) -> Option<usize> {
    let mut lone = lone.peekable();
    let mut depth = 0isize;
    places.find(|at| {
        let Some((_, opens)) = bracket(bytes[*at]) else {
            return false;
        };
        if lone.next_if_eq(&at).is_some() {
            return false;
        }
        depth += if opens { 1 } else { -1 };
        depth == 0
    })
}

/// Whether the byte at `column` of `line` is the `)` behind the number of a list item, as in
/// `1) milk`. In front of the number there are only blanks and the signs that Markdown has
/// there, as in `> 1)`, `- 1)`, `## 1)` and `**1)**`.
pub fn is_list_number(line: &str, column: usize) -> bool {
    line.split_at_checked(column).is_some_and(|(before, rest)| {
        let signs = before.trim_end_matches(|c: char| c.is_ascii_digit());
        rest.starts_with(')')
            && signs.len() < before.len()
            && signs
                .trim_start_matches([' ', '\t', '>', '-', '+', '*', '_', '#'])
                .is_empty()
    })
}

/// Whether there is a bracket in `text`.
pub(crate) fn any_in(text: &str) -> bool {
    text.bytes().any(|byte| bracket(byte).is_some())
}

/// Which of the three kinds of bracket `byte` is, and whether it opens. `None` if it is
/// something else.
fn bracket(byte: u8) -> Option<(usize, bool)> {
    BRACKETS[usize::from(byte)].map(|(kind, opens)| (usize::from(kind), opens))
}

/// The answer of [`bracket`] for each byte. With a `match` instead, a pass over a text takes
/// two to three times as long.
static BRACKETS: [Option<(u8, bool)>; 256] = {
    let mut table = [None; 256];
    table[b'(' as usize] = Some((0, true));
    table[b')' as usize] = Some((0, false));
    table[b'[' as usize] = Some((1, true));
    table[b']' as usize] = Some((1, false));
    table[b'{' as usize] = Some((2, true));
    table[b'}' as usize] = Some((2, false));
    table
};

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The bracket and its partner for a caret at `caret`, or `None`.
    fn pair(text: &str, caret: usize) -> Option<(usize, usize)> {
        match_at(text, &without_partner(text), caret).map(|m| (m.here, m.partner))
    }

    /// All pairs in `text`, and the brackets without a partner: the rule of ADR-0290 word
    /// for word, with one list of open brackets that is searched for the nearest of a kind.
    fn reference(text: &str) -> (Vec<(usize, usize)>, Vec<usize>) {
        let (mut pairs, mut lone) = (Vec::new(), Vec::new());
        let mut open: Vec<(usize, char)> = Vec::new();
        for (at, ch) in text.char_indices() {
            let opener = match ch {
                '(' | '[' | '{' => {
                    open.push((at, ch));
                    continue;
                }
                ')' => '(',
                ']' => '[',
                '}' => '{',
                _ => continue,
            };
            match open.iter().rposition(|&(_, other)| other == opener) {
                Some(nearest) => {
                    pairs.push((open[nearest].0, at));
                    lone.extend(open.drain(nearest..).skip(1).map(|(other, _)| other));
                }
                None => lone.push(at),
            }
        }
        lone.extend(open.into_iter().map(|(other, _)| other));
        lone.sort();
        (pairs, lone)
    }

    /// Check `text` against [`reference`]: the list, and what is found from each bracket.
    fn check(text: &str) {
        let (pairs, lone) = reference(text);
        assert_eq!(without_partner(text), lone, "in {text:?}");
        // Right after a bracket, only that one counts.
        for at in lone {
            assert_eq!(pair(text, at + 1), None, "after byte {at} of {text:?}");
        }
        for (a, b) in pairs {
            assert_eq!(pair(text, a + 1), Some((a, b)), "in {text:?}");
            assert_eq!(pair(text, b + 1), Some((b, a)), "in {text:?}");
        }
    }

    #[test]
    fn caret_before_an_opener_matches_its_closer() {
        // `|()`: the caret is before '(', which belongs to the ')' at 1.
        assert_eq!(pair("()", 0), Some((0, 1)));
        assert_eq!(pair("[]", 0), Some((0, 1)));
        assert_eq!(pair("{}", 0), Some((0, 1)));
    }

    #[test]
    fn caret_after_a_closer_matches_its_opener() {
        // `()|`: before the caret is the ')' at 1, which belongs to the '(' at 0.
        assert_eq!(pair("()", 2), Some((1, 0)));
        // Going backwards works for ']' and '}' too.
        assert_eq!(pair("[]", 2), Some((1, 0)));
        assert_eq!(pair("{}", 2), Some((1, 0)));
    }

    #[test]
    fn caret_between_two_brackets_prefers_the_one_before_it() {
        // `(|)`: the '(' before the caret is taken, not the ')' after it.
        assert_eq!(pair("()", 1), Some((0, 1)));
    }

    #[test]
    fn nested_brackets_match_the_right_partner() {
        // `((()))`: the outer '(' at 0 belongs to the ')' at 5.
        assert_eq!(pair("((()))", 0), Some((0, 5)));
        // The inner '(' at 2 belongs to the ')' at 3.
        assert_eq!(pair("((()))", 3), Some((2, 3)));
        // Different kinds: the '{' at 0 belongs to the '}' at 5.
        assert_eq!(pair("{[()]}", 0), Some((0, 5)));
    }

    #[test]
    fn nested_brackets_match_the_right_partner_walking_backward() {
        // The test above starts at an *opening* bracket, so it only searches
        // forwards. The counter for going backwards needs a closing bracket with
        // other pairs in between. Without this test, that counter could count the
        // wrong way and all others would still pass.
        //
        // `((()))|`: the outer ')' at 5 skips two pairs and finds the '(' at 0.
        assert_eq!(pair("((()))", 6), Some((5, 0)));
        // `((()|))`: the inner ')' at 3 belongs to the '(' right before it.
        assert_eq!(pair("((()))", 4), Some((3, 2)));
        // Different kinds: the '}' at 5 skips "[()]" and finds the '{' at 0.
        assert_eq!(pair("{[()]}", 6), Some((5, 0)));
    }

    #[test]
    fn a_bracket_that_nothing_closes_or_opens_has_no_partner() {
        assert_eq!(pair("(", 0), None);
        assert_eq!(pair(")", 1), None);
        // `())`: nothing opens the last ')' at 2.
        assert_eq!(pair("())", 3), None);
        // `)|()`: the ')' before the caret counts, although the pair after it has a partner.
        assert_eq!(pair(")()", 1), None);
    }

    #[test]
    fn a_closing_bracket_of_another_kind_is_no_partner() {
        // `(]`: neither has a partner.
        assert_eq!(pair("(]", 0), None);
        assert_eq!(pair("(]", 2), None);
    }

    /// One missing bracket leaves one without a partner, and not those around it too
    /// (ADR-0290).
    #[test]
    fn a_closing_bracket_takes_the_nearest_open_one_of_its_kind() {
        // The '(' was never closed. The braces around it still belong together.
        assert_eq!(without_partner("{ foo( }"), [5]);
        assert_eq!(pair("{ foo( }", 0), Some((0, 7)));
        assert_eq!(pair("{ foo( }", 8), Some((7, 0)));
        // The same with a closing bracket too many.
        assert_eq!(without_partner("{ foo) }"), [5]);
        assert_eq!(pair("{ foo) }", 0), Some((0, 7)));
        assert_eq!(pair("{ foo) }", 8), Some((7, 0)));
        // `([)]`: the ')' takes the '(', and nothing is left for the ']'.
        assert_eq!(without_partner("([)]"), [1, 3]);
        // Of two open ones, the nearer is taken, and the first stays open.
        assert_eq!(without_partner("(()"), [0]);
        assert_eq!(pair("(()", 3), Some((2, 1)));
    }

    #[test]
    fn every_bracket_without_a_partner_is_listed_in_order() {
        assert!(without_partner("").is_empty());
        assert!(without_partner("no brackets, é").is_empty());
        assert!(without_partner("{[()]}").is_empty());
        // Closing ones, opening ones of several kinds, and one behind a letter of two bytes.
        let lone = without_partner("1) é) ( { [");
        assert_eq!(lone, [1, 5, 7, 9, 11]);
        // It has exactly the size it needs. A list that grew would have room for 8.
        assert_eq!(lone.capacity(), 5);
        // They come in the order of the text, although the '[' is found first here.
        assert_eq!(without_partner("{ ( [ ) ]"), [0, 4, 8]);
    }

    #[test]
    fn the_list_and_the_partners_match_the_reference() {
        for text in [
            "",
            "a",
            "()",
            "{ foo( }",
            "([)]",
            ")(",
            "{[(])}é()",
            "((]{)[}])",
        ] {
            check(text);
        }
    }

    #[test]
    fn only_the_bracket_behind_a_number_at_the_start_of_a_line_is_a_list_number() {
        for line in [
            "1) a", "12)", "  3) a", "\t> 4) a", "- 5) a", "## 6) a", "**7)** a", "_8) a_",
        ] {
            let at = line.find(')').unwrap();
            let found: Vec<usize> = (0..=line.len() + 1)
                .filter(|&column| is_list_number(line, column))
                .collect();
            assert_eq!(found, [at], "in {line:?}");
        }
        for line in [
            "a) b", ") b", "- ) b", "1 ) b", "a 1) b", "é 1) b", "1.) b", "1] b", "(1) b",
        ] {
            for column in 0..=line.len() {
                assert!(!is_list_number(line, column), "{column} in {line:?}");
            }
        }
        // Of two in one line, only the first starts an item.
        assert!(is_list_number("1) 2) a", 1));
        assert!(!is_list_number("1) 2) a", 4));
    }

    #[test]
    fn caret_touching_no_bracket_is_none() {
        assert_eq!(pair("abc", 1), None);
        assert_eq!(pair("", 0), None);
        // There is a bracket, but the caret is not next to it.
        assert_eq!(pair("a(b)c", 0), None);
    }

    #[test]
    fn multibyte_neighbours_do_not_break_offsets_or_matching() {
        // `é(x)`: 'é' is bytes 0..2, '(' is at 2 and ')' at 4.
        let text = "é(x)";
        // The caret is right after the '(' and finds the ')' at 4.
        assert_eq!(pair(text, 3), Some((2, 4)));
        // A character of several bytes in between must not change the counting.
        let spanned = "(é)";
        assert_eq!(pair(spanned, 0), Some((0, "(é".len())));
    }

    #[test]
    fn out_of_range_or_mid_glyph_caret_is_clamped_never_panics() {
        let text = "(é)"; // 'é' is bytes 1..3
        // A caret past the end goes to the end of the text, right after the ')'.
        assert_eq!(pair(text, 999).map(|(here, _)| here), Some("(é".len()));
        // A caret inside 'é' goes to its start (byte 1). The '(' at 0 is before it,
        // so this still finds a match and does not panic.
        assert_eq!(pair(text, 2), Some((0, "(é".len())));
    }

    proptest! {
        /// Every bracket of a random text, against the reference.
        #[test]
        fn random_brackets_match_the_reference(text in "[()\\[\\]{}aé\n]{0,40}") {
            check(&text);
        }

        /// `match_at` never panics, whatever the text and the caret are.
        #[test]
        fn never_panics_and_finds_only_brackets(text in ".{0,300}", caret in 0usize..400) {
            if let Some((here, partner)) = pair(&text, caret) {
                for at in [here, partner] {
                    prop_assert!(bracket(text.as_bytes()[at]).is_some(), "at {}", at);
                }
            }
        }
    }
}
