//! No text may keep syntect busy for ever, or the app freezes when it opens it (#716, ADR-0319).

use std::sync::mpsc::channel;
use std::time::Duration;

use notepad_syntax::syntax_set;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use syntect::parsing::{
    ParseState, ScopeStackOp, SyntaxDefinition, SyntaxReference, SyntaxSetBuilder,
};

/// What the random lines are made of: signs that mean something in many languages.
const PIECES: &[&str] = &[
    " ", "\t", "a", "x", "1", "é", "(", ")", "[", "]", "{", "}", "<", ">", "/", "\\", "\"", "'",
    "`", "$", "#", "@", "!", "%", "^", "&", "*", "-", "=", "+", ";", ":", ",", ".", "?", "|", "~",
    "_", "//", "/*", "*/", "--", "\"\"\"", "'''", "<<", "=>", "->", "::", "${", "$(", "<%", "%>",
    "<?", "{{", "}}", "{%", "%}", "if", "for", "def", "end", "do", "class", "return", "var",
    "case", "of", "in", "begin",
];

/// Goes through `lines` in each language, in a thread of its own. If a language does not get to the
/// end within half a minute, this says which one. The thread then goes on until the tests are done.
fn goes_through(languages: Vec<&'static SyntaxReference>, lines: &[String]) -> Result<(), String> {
    let (done, next) = channel();
    let (to_do, text) = (languages.clone(), lines.to_vec());
    std::thread::spawn(move || {
        for language in to_do {
            let mut state = ParseState::new(language);
            for line in &text {
                let changes = state.parse_line(line, syntax_set());
                changes.expect("a line that parses");
            }
            if done.send(()).is_err() {
                return;
            }
        }
    });
    for language in languages {
        let in_time = next.recv_timeout(Duration::from_secs(30));
        in_time.map_err(|_| format!("{} gets stuck in {lines:?}", language.name))?;
    }
    Ok(())
}

/// The known texts come first, and Scala before the others: there, the memory does not grow if the
/// limit is gone.
#[test]
fn syntect_comes_to_an_end_in_every_line() {
    for (language, line) in [
        ("Scala", ":w@/"),
        ("Scala", "user:name@/path"),
        ("Scala", "mail: me@-"),
        ("Command Help", ""),
        (
            "Fish",
            r#""""$("""$("$("$(time e ("""$(- -($! =$( - =$(me t=$("""$(<"#,
        ),
    ] {
        let language = syntax_set().find_syntax_by_name(language).unwrap();
        goes_through(vec![language], &[line.to_owned()]).unwrap();
    }

    let line = vec(select(PIECES), 0..14).prop_map(|pieces| pieces.concat());
    proptest!(|(lines in vec(line, 1..4))| {
        let languages = syntax_set().syntaxes().iter().collect();
        prop_assert_eq!(goes_through(languages, &lines), Ok(()));
    });
}

/// Sublime Text takes 33 steps at one place, and the rules of the languages are written for it. With
/// fewer, some lines could lose their colours. The first step here jumps over the blank and counts too.
/// Without the blank, one step fewer would be left, because syntect takes one of its own at the start.
#[test]
fn rules_may_take_33_steps_at_one_place() {
    for step in ["push", "set"] {
        for (steps, found) in [(33, true), (34, false)] {
            let mut rules = "name: Steps\nscope: source.steps\ncontexts:\n".to_owned();
            for i in 0..steps {
                let here = if i == 0 {
                    "main".into()
                } else {
                    format!("c{i}")
                };
                let next = i + 1;
                rules += &format!("  {here}:\n    - match: (?=x)\n      {step}: c{next}\n");
            }
            rules += &format!("  c{steps}:\n    - match: x\n      scope: the.letter\n");
            let rules = SyntaxDefinition::load_from_str(&rules, false, None).unwrap();
            let mut set = SyntaxSetBuilder::new();
            set.add(rules);
            let set = set.build();
            let mut state = ParseState::new(&set.syntaxes()[0]);
            let changes = state.parse_line(" x", &set).unwrap();
            let has_the_letter = |(_, change): &(usize, ScopeStackOp)| matches!(change, ScopeStackOp::Push(scope) if scope.to_string() == "the.letter");
            assert_eq!(
                changes.iter().any(has_the_letter),
                found,
                "{steps} x {step}"
            );
        }
    }
}

/// Without the rest of its line, syntect must still know where it is, or all that follows could lose its
/// colours.
#[test]
fn behind_such_a_place_only_the_rest_of_the_line_has_one_colour() {
    let scala = syntax_set().find_syntax_by_name("Scala").unwrap();
    let line = "mail: me@- val y = 2";
    goes_through(vec![scala], &[line.to_owned()]).unwrap();
    let mut state = ParseState::new(scala);
    let mut changes = |line| state.parse_line(line, syntax_set()).unwrap();

    let stuck = changes(line);
    let last = stuck.last().map(|(place, _)| *place);
    assert_eq!(last, Some("mail: me".len()), "{stuck:?}");

    let next = changes("val x = 1");
    let mut usual = ParseState::new(scala);
    usual.parse_line("", syntax_set()).unwrap();
    assert_eq!(next, usual.parse_line("val x = 1", syntax_set()).unwrap());
}
