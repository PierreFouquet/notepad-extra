//! No text may keep syntect busy for ever, or the app freezes when it opens it (#716, ADR-0319).

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use notepad_syntax::syntax_set;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use syntect::parsing::{
    ParseState, ScopeStackOp, SyntaxDefinition, SyntaxReference, SyntaxSet, SyntaxSetBuilder,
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
        in_time.map_err(|why| match why {
            RecvTimeoutError::Timeout => format!("{} gets stuck in {lines:?}", language.name),
            RecvTimeoutError::Disconnected => {
                format!("{} fails in {lines:?}, as it says above", language.name)
            }
        })?;
    }
    Ok(())
}

/// The language that `rules` describe.
fn language(rules: &str) -> SyntaxSet {
    let rules = SyntaxDefinition::load_from_str(rules, false, None).unwrap();
    let mut set = SyntaxSetBuilder::new();
    set.add(rules);
    set.build()
}

/// Whether the rule with the scope `the.letter` is reached in `line`.
fn finds_the_letter(state: &mut ParseState, line: &str, set: &SyntaxSet) -> bool {
    let changes = state.parse_line(line, set).unwrap();
    changes.iter().any(|(_, change)| {
        matches!(change, ScopeStackOp::Push(scope) if scope.to_string() == "the.letter")
    })
}

/// The known texts come first, and Scala before the others: there, the memory does not grow if the
/// limit is gone. A random text that gets stuck is not made shorter, because each try would take half a
/// minute and leave one more thread behind that never ends.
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
    let as_it_is = ProptestConfig {
        max_shrink_iters: 0,
        ..ProptestConfig::default()
    };
    proptest!(as_it_is, |(lines in vec(line, 1..4))| {
        let languages = syntax_set().syntaxes().iter().collect();
        prop_assert_eq!(goes_through(languages, &lines), Ok(()));
    });
}

/// Sublime Text takes 33 steps at one place, and the rules of the languages are written for it. With
/// fewer, some lines could lose their colours. The first step here jumps over the blank and counts too.
/// Without the blank, one step fewer would be left, because syntect takes one of its own at the start.
/// The second line goes on from where the first one stopped, so there one step is enough.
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
            let set = language(&rules);
            let mut state = ParseState::new(&set.syntaxes()[0]);
            let first = finds_the_letter(&mut state, " x", &set);
            assert_eq!(first, found, "{steps} x {step}");
            let second = finds_the_letter(&mut state, " x", &set);
            assert!(second, "{steps} x {step}, second line");
        }
    }
}

/// A `pop` does not count, because each one takes a level away.
#[test]
fn rules_may_leave_any_number_of_levels_at_one_place() {
    let levels = ["level"; 40].join(", ");
    let set = language(&format!(
        "name: Levels
scope: source.levels
contexts:
  main:
    - match: a
      push: [{levels}]
    - match: x
      scope: the.letter
  level:
    - match: (?=x)
      pop: true
"
    ));
    let mut state = ParseState::new(&set.syntaxes()[0]);
    assert!(finds_the_letter(&mut state, "ax", &set));
}

/// Without the rest of its line, syntect must still know that it is in a class, or all that follows could
/// lose its colours.
#[test]
fn the_next_line_goes_on_from_such_a_place() {
    let scala = syntax_set().find_syntax_by_name("Scala").unwrap();
    let in_a_class = |line: &str| {
        let text = ["class A {", line, "val x = 1", "}", "val y = 2"].map(str::to_owned);
        goes_through(vec![scala], &text).unwrap();
        let mut state = ParseState::new(scala);
        text.map(|line| state.parse_line(&line, syntax_set()).unwrap())
    };

    let changes = in_a_class("mail: me@- val y = 2");
    let last = changes[1].last().map(|(place, _)| *place);
    assert_eq!(last, Some("mail: me".len()), "{:?}", changes[1]);
    assert_eq!(changes[2..], in_a_class("")[2..]);
}
