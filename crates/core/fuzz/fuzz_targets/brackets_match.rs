#![no_main]
//! Fuzz bracket matching (#41). Whatever the text and the caret offset,
//! [`brackets::match_at`] must never panic, and what it returns must be right:
//!
//! * `here` and `partner` are inside the text, on UTF-8 character boundaries;
//! * both are brackets, and together they form a pair;
//! * matching back from the partner gives `here` again;
//! * a bracket has no partner exactly if it is in the list of those without one.

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use notepad_core::{BracketMatch, brackets};

#[derive(Debug)]
struct Input {
    text: String,
    caret: usize,
}

impl<'a> Arbitrary<'a> for Input {
    fn arbitrary(u: &mut Unstructured<'a>) -> arbitrary::Result<Self> {
        Ok(Input {
            text: String::arbitrary(u)?,
            caret: usize::arbitrary(u)?,
        })
    }
}

fn bracket_at(text: &str, off: usize) -> char {
    assert!(off < text.len());
    assert!(text.is_char_boundary(off));
    let ch = text[off..]
        .chars()
        .next()
        .expect("a character at the offset");
    assert!(
        matches!(ch, '(' | ')' | '[' | ']' | '{' | '}'),
        "reported offset {off} holds {ch:?}, not a bracket"
    );
    ch
}

fn pairs(open: char, close: char) -> bool {
    matches!((open, close), ('(', ')') | ('[', ']') | ('{', '}'))
}

fuzz_target!(|input: Input| {
    let Input { text, caret } = input;

    let lone = brackets::without_partner(&text);
    assert!(lone.is_sorted_by(|a, b| a < b), "{lone:?} is not in order");
    for &at in &lone {
        bracket_at(&text, at);
    }

    let Some(m) = brackets::match_at(&text, &lone, caret) else {
        return;
    };

    let here = bracket_at(&text, m.here);
    assert_eq!(m.partner.is_none(), lone.contains(&m.here));
    if let Some(p) = m.partner {
        let partner = bracket_at(&text, p);
        // One opens and the other is its own closing bracket, in either order.
        assert!(
            pairs(here, partner) || pairs(partner, here),
            "{here:?} and {partner:?} are not a matching pair"
        );
        // Matching back from just past the partner returns to `here`.
        assert_eq!(
            brackets::match_at(&text, &lone, p + 1),
            Some(BracketMatch {
                here: p,
                partner: Some(m.here),
            }),
        );
    }
});
