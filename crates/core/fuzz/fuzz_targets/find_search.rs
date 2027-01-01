#![no_main]
//! Fuzz Find and Replace (#33): compile any regex and search any text (ADR-0103).
//! Whatever the pattern, the options, the text and the replacement:
//!
//! * compiling never panics (an invalid or empty pattern returns `Err`);
//! * every match lies inside the text, on UTF-8 character boundaries;
//! * finding, going to a line and replacing never panic or leave the text;
//! * the same holds with backreferences, where a search may also give up (ADR-0355).

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use notepad_core::find::{goto_line_offset, line_col_of, resume_after};
use notepad_core::{Match, Matcher, SearchOptions};

#[derive(Debug)]
struct Input {
    pattern: String,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    backreferences: bool,
    text: String,
    replacement: String,
    offset: usize,
}

// Plain booleans and not the core's `SearchOptions`, which cannot produce random
// values (ADR-0107).
impl<'a> Arbitrary<'a> for Input {
    fn arbitrary(u: &mut Unstructured<'a>) -> arbitrary::Result<Self> {
        Ok(Input {
            pattern: String::arbitrary(u)?,
            case_sensitive: bool::arbitrary(u)?,
            whole_word: bool::arbitrary(u)?,
            regex: bool::arbitrary(u)?,
            backreferences: bool::arbitrary(u)?,
            text: String::arbitrary(u)?,
            replacement: String::arbitrary(u)?,
            offset: usize::arbitrary(u)?,
        })
    }
}

fn check(text: &str, m: Match) {
    assert!(m.start <= m.end);
    assert!(m.end <= text.len());
    assert!(text.is_char_boundary(m.start));
    assert!(text.is_char_boundary(m.end));
}

fuzz_target!(|input: Input| {
    // Going to a line and working out a position accept any input.
    let off = goto_line_offset(&input.text, input.offset);
    assert!(off <= input.text.len());
    assert!(input.text.is_char_boundary(off));
    let _ = line_col_of(&input.text, input.offset); // any offset is allowed

    let options = SearchOptions {
        case_sensitive: input.case_sensitive,
        whole_word: input.whole_word,
        regex: input.regex,
        backreferences: input.backreferences,
    };
    // An empty or invalid pattern gives a normal `Err`, not a crash.
    let Ok(m) = Matcher::new(&input.pattern, options) else {
        return;
    };

    for hit in m.matches(&input.text) {
        check(&input.text, hit);
    }
    let _ = m.count_and_ordinal(&input.text, Some(input.offset));

    if let Some(first) = m.find_from(&input.text, input.offset) {
        check(&input.text, first);
        let _ = resume_after(&input.text, first);
        let _ = m.count_and_ordinal(&input.text, Some(first.start));
    }
    let mut selection = (off, input.offset);
    let (text, _) = m.replace_all(&input.text, &input.replacement, &mut selection);
    let (start, end) = (selection.0.min(selection.1), selection.0.max(selection.1));
    check(&text, Match { start, end });
    if let Some(rep) = m.replace_next(&input.text, off, &input.replacement) {
        let mut text = input.text.clone();
        rep.edit.apply(&mut text);
        check(&text, rep.range);
    }
});
