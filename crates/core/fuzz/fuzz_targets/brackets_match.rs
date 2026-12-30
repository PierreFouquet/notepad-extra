#![no_main]
//! Fuzz bracket matching (#41). Whatever the text and the caret offset, a document must
//! never panic when it is asked about its brackets, and what it says must be right:
//!
//! * `here` and `partner` are inside the text, on UTF-8 character boundaries;
//! * both are brackets, and together they form a pair;
//! * matching back from the partner gives `here` again;
//! * a bracket is in a pair or on the list of those without a partner, and never both (#658).

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use notepad_core::{BracketMatch, Message, State, update};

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

    // In Plain Text, brackets are not marked (ADR-0289).
    let mut state = State::default();
    update(&mut state, Message::SetLanguage(Some("Rust".into())));
    update(&mut state, Message::Edited(text));
    let doc = state.active_doc();
    let text = doc.content();

    let lone = doc.lone_brackets();
    assert!(lone.is_sorted_by(|a, b| a < b), "{lone:?} is not in order");
    for &at in lone {
        bracket_at(text, at);
    }
    for (at, _) in text.match_indices(['(', ')', '[', ']', '{', '}']) {
        let has_partner = doc.bracket_pair(at + 1).is_some();
        assert_ne!(has_partner, lone.contains(&at), "the bracket at {at}");
    }

    let Some(BracketMatch { here, partner }) = doc.bracket_pair(caret) else {
        return;
    };
    let (one, other) = (bracket_at(text, here), bracket_at(text, partner));
    // One opens and the other is its own closing bracket, in either order.
    assert!(
        pairs(one, other) || pairs(other, one),
        "{one:?} and {other:?} are not a matching pair"
    );
    // Matching back from just past the partner returns to `here`.
    let back = BracketMatch {
        here: partner,
        partner: here,
    };
    assert_eq!(doc.bracket_pair(partner + 1), Some(back));
});
