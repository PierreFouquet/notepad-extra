//! Finding the bracket next to the caret and its partner (#41).
//!
//! [`match_at`] only needs the text and the byte offset of the caret (ADR-0004).
//! The shell calls it with the offset it also uses for [`crate::status()`] (#37),
//! and highlights what it returns.
//!
//! Only `()`, `[]` and `{}` count. They are matched by how deep they are nested and
//! by nothing else, so brackets in strings and comments count too (ADR-0127).

/// A bracket next to the caret and its partner, as byte offsets. `partner` is
/// `None` if the bracket has none, or if the one in its place is of another kind,
/// like the `]` in `([)]`. The shell highlights `here` in both cases, but in a
/// different style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketMatch {
    /// The bracket next to the caret.
    pub here: usize,
    /// The bracket that belongs to it, or `None`.
    pub partner: Option<usize>,
}

/// Find the bracket next to `caret` and its partner, or `None` if there is no
/// bracket there.
///
/// The caret is *between* two characters, and both are looked at. If both are
/// brackets, the one before the caret is taken (ADR-0128).
///
/// Any `caret` is allowed: it is moved to a character boundary inside the text, so
/// this never panics.
pub fn match_at(text: &str, caret: usize) -> Option<BracketMatch> {
    let caret = crate::find::floor_boundary(text, caret);

    // The character before the caret.
    if let Some(ch) = text[..caret].chars().next_back()
        && is_bracket(ch)
    {
        return Some(resolve(text, caret - ch.len_utf8(), ch));
    }
    // Otherwise the character after the caret.
    if let Some(ch) = text[caret..].chars().next()
        && is_bracket(ch)
    {
        return Some(resolve(text, caret, ch));
    }
    None
}

/// Find the partner of the bracket `ch` at byte `off`: forwards for an opening
/// bracket, backwards for a closing one. The search counts how deep it is nested
/// and ends where the depth is back at 0. The bracket there is the partner only if
/// it is of the right kind.
///
/// It is a loop and not a recursion, so deep nesting cannot overflow the stack. It
/// goes through bytes: all brackets are ASCII, and no byte of a longer UTF-8
/// character looks like one. It reads as far as the partner, or all the rest of the
/// text in that direction if there is none.
fn resolve(text: &str, off: usize, ch: char) -> BracketMatch {
    let bytes = text.as_bytes();
    let unmatched = BracketMatch {
        here: off,
        partner: None,
    };

    if let Some(want) = closing_of(ch) {
        // Opening bracket: go forwards to the one that closes it.
        let mut depth = 1i32;
        for (i, &b) in bytes.iter().enumerate().skip(off + 1) {
            if is_open(b) {
                depth += 1;
            } else if is_close(b) {
                depth -= 1;
                if depth == 0 {
                    return BracketMatch {
                        here: off,
                        partner: (b == want).then_some(i),
                    };
                }
            }
        }
        unmatched
    } else if let Some(want) = opening_of(ch) {
        // Closing bracket: go backwards to the one that opens it.
        let mut depth = 1i32;
        for i in (0..off).rev() {
            let b = bytes[i];
            if is_close(b) {
                depth += 1;
            } else if is_open(b) {
                depth -= 1;
                if depth == 0 {
                    return BracketMatch {
                        here: off,
                        partner: (b == want).then_some(i),
                    };
                }
            }
        }
        unmatched
    } else {
        unmatched
    }
}

/// Whether `ch` is one of the six brackets.
fn is_bracket(ch: char) -> bool {
    closing_of(ch).is_some() || opening_of(ch).is_some()
}

/// The bracket that closes `ch`, or `None` if `ch` does not open anything.
fn closing_of(ch: char) -> Option<u8> {
    match ch {
        '(' => Some(b')'),
        '[' => Some(b']'),
        '{' => Some(b'}'),
        _ => None,
    }
}

/// The bracket that opens for `ch`, or `None` if `ch` does not close anything.
fn opening_of(ch: char) -> Option<u8> {
    match ch {
        ')' => Some(b'('),
        ']' => Some(b'['),
        '}' => Some(b'{'),
        _ => None,
    }
}

fn is_open(b: u8) -> bool {
    matches!(b, b'(' | b'[' | b'{')
}

fn is_close(b: u8) -> bool {
    matches!(b, b')' | b']' | b'}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The bracket and its partner for a caret at `caret`, or `None`.
    fn pair(text: &str, caret: usize) -> Option<(usize, Option<usize>)> {
        match_at(text, caret).map(|m| (m.here, m.partner))
    }

    #[test]
    fn caret_before_an_opener_matches_its_closer() {
        // `|()`: the caret is before '(', which belongs to the ')' at 1.
        assert_eq!(pair("()", 0), Some((0, Some(1))));
        assert_eq!(pair("[]", 0), Some((0, Some(1))));
        assert_eq!(pair("{}", 0), Some((0, Some(1))));
    }

    #[test]
    fn caret_after_a_closer_matches_its_opener() {
        // `()|`: before the caret is the ')' at 1, which belongs to the '(' at 0.
        assert_eq!(pair("()", 2), Some((1, Some(0))));
        // Going backwards works for ']' and '}' too.
        assert_eq!(pair("[]", 2), Some((1, Some(0))));
        assert_eq!(pair("{}", 2), Some((1, Some(0))));
    }

    #[test]
    fn caret_between_two_brackets_prefers_the_one_before_it() {
        // `(|)`: the '(' before the caret is taken, not the ')' after it.
        assert_eq!(pair("()", 1), Some((0, Some(1))));
    }

    #[test]
    fn nested_brackets_match_the_right_partner() {
        // `((()))`: the outer '(' at 0 belongs to the ')' at 5.
        assert_eq!(pair("((()))", 0), Some((0, Some(5))));
        // The inner '(' at 2 belongs to the ')' at 3.
        assert_eq!(pair("((()))", 3), Some((2, Some(3))));
        // Different kinds: the '{' at 0 belongs to the '}' at 5.
        assert_eq!(pair("{[()]}", 0), Some((0, Some(5))));
    }

    #[test]
    fn nested_brackets_match_the_right_partner_walking_backward() {
        // The test above starts at an *opening* bracket, so it only searches
        // forwards. The counter for going backwards needs a closing bracket with
        // other pairs in between. Without this test, that counter could count the
        // wrong way and all others would still pass.
        //
        // `((()))|`: the outer ')' at 5 skips two pairs and finds the '(' at 0.
        assert_eq!(pair("((()))", 6), Some((5, Some(0))));
        // `((()|))`: the inner ')' at 3 belongs to the '(' right before it.
        assert_eq!(pair("((()))", 4), Some((3, Some(2))));
        // Different kinds: the '}' at 5 skips "[()]" and finds the '{' at 0.
        assert_eq!(pair("{[()]}", 6), Some((5, Some(0))));
    }

    #[test]
    fn unbalanced_openers_and_closers_report_no_partner() {
        assert_eq!(pair("(", 0), Some((0, None))); // nothing closes it
        assert_eq!(pair(")", 1), Some((0, None))); // nothing opens it, caret after it
        // `())`: nothing opens the last ')' at 2.
        assert_eq!(pair("())", 3), Some((2, None)));
    }

    #[test]
    fn wrong_kind_closer_is_treated_as_unmatched() {
        // `(]`: the ']' ends the nesting but is of the wrong kind.
        assert_eq!(pair("(]", 0), Some((0, None)));
        // `([)]`: the outer '(' ends at the ']', which is of the wrong kind.
        assert_eq!(pair("([)]", 0), Some((0, None)));
        // `(]|`: going backwards, the '(' is of the wrong kind.
        assert_eq!(pair("(]", 2), Some((1, None)));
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
        assert_eq!(pair(text, 3), Some((2, Some(4))));
        // A character of several bytes in between must not change the counting.
        let spanned = "(é)";
        assert_eq!(pair(spanned, 0), Some((0, Some("(é".len()))));
    }

    #[test]
    fn out_of_range_or_mid_glyph_caret_is_clamped_never_panics() {
        let text = "(é)"; // 'é' is bytes 1..3
        // A caret past the end goes to the end of the text, right after the ')'.
        assert_eq!(match_at(text, 999).map(|m| m.here), Some("(é".len()));
        // A caret inside 'é' goes to its start (byte 1). The '(' at 0 is before it,
        // so this still finds a match and does not panic.
        assert_eq!(pair(text, 2), Some((0, Some("(é".len()))));
    }

    #[test]
    fn resolve_reports_no_match_for_a_non_bracket() {
        // `match_at` only calls `resolve` with a bracket, so its last `else` is
        // never reached from there. Called with anything else, it must report no
        // partner. This test covers that line in every run (ADR-0105).
        let m = resolve("x", 0, 'x');
        assert_eq!((m.here, m.partner), (0, None));
    }

    proptest! {
        /// `match_at` never panics, and its offsets are always brackets that form a
        /// pair.
        #[test]
        fn never_panics_and_offsets_are_valid_brackets(
            text in ".{0,300}",
            caret in 0usize..400,
        ) {
            if let Some(m) = match_at(&text, caret) {
                let here = text[m.here..].chars().next().unwrap();
                prop_assert!(is_bracket(here), "`here` must be a bracket, got {here:?}");
                if let Some(p) = m.partner {
                    let partner = text[p..].chars().next().unwrap();
                    // One opens and the other closes, and both are of the same
                    // kind.
                    let ok = closing_of(here) == Some(partner as u8)
                        || closing_of(partner) == Some(here as u8);
                    prop_assert!(ok, "{here:?} and {partner:?} are not a pair");
                }
            }
        }

        /// It works both ways: if `partner` belongs to `here`, then a caret right
        /// after `partner` finds `here`.
        #[test]
        fn the_partner_of_a_bracket_leads_back_to_it(text in ".{0,300}", caret in 0usize..400) {
            if let Some(m) = match_at(&text, caret)
                && let Some(p) = m.partner
            {
                let back = match_at(&text, p + 1);
                prop_assert_eq!(
                    back,
                    Some(BracketMatch { here: p, partner: Some(m.here) })
                );
            }
        }
    }
}
