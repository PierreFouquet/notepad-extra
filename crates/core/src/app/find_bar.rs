//! The find bar in the core (#33): find, replace and go to line. [`State`] keeps what
//! the bar shows in [`FindState`], and [`apply`](super::apply) hands each of its messages
//! to one function here. The search itself is in [`crate::find`].

#[cfg(doc)]
use super::Message;
use super::{Effect, State, after_rewrite, rewrite};
use crate::find::{self, Match, Matcher, SearchError, SearchOptions};
use crate::history::{self, Edit};

/// Which search option a [`Message::FindOptionToggled`] switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindOption {
    /// Upper and lower case count as different (off by default).
    CaseSensitive,
    /// Match whole words only (see [`SearchOptions::whole_word`]).
    WholeWord,
    /// The query is a regular expression (by default it is plain text).
    Regex,
    /// The regular expression can use backreferences and look around
    /// (see [`SearchOptions::backreferences`]).
    Backreferences,
}

/// The state of the find bar (#33), for find, replace and go to line. There is one
/// for all tabs. While it is open, `current`, `count` and `ordinal` are about the
/// *active* document: its matches of `query` under `options`.
#[derive(Debug, Clone, Default)]
pub struct FindState {
    /// Whether the find bar is open. While it is closed, an edit or another tab does
    /// not count the matches again, so `count` and `ordinal` can be old. Find next
    /// and previous (F3) still search and count then.
    pub open: bool,
    /// The search pattern the user typed.
    pub query: String,
    /// The replacement text.
    pub replacement: String,
    /// The options for case, whole words and regex.
    pub options: SearchOptions,
    /// The highlighted match in the active document, if any.
    pub current: Option<Match>,
    /// Total matches of `query` in the active document.
    pub count: usize,
    /// The number of `current` among all matches, counted from 1, for the "3 of 10"
    /// in the bar. `0` if there is none.
    pub ordinal: usize,
    /// The error to show for an invalid regex. `None` if the pattern is valid or
    /// empty.
    pub error: Option<String>,
}

impl FindState {
    /// Sets together what the bar says about the matches.
    fn set_readout(&mut self, count: usize, current: Option<Match>, ordinal: usize) {
        self.count = count;
        self.current = current;
        self.ordinal = ordinal;
    }
}

/// [`Message::FindOpened`].
pub(super) fn open(state: &mut State) -> Vec<Effect> {
    state.find.open = true;
    // Count the matches, but leave the caret alone (ADR-0129).
    refresh_find(state, false);
    vec![]
}

/// [`Message::FindOpenedWith`].
pub(super) fn open_with(state: &mut State, query: String) -> Vec<Effect> {
    // The text that is selected on one line becomes the query (#97 item 1).
    // Count the matches, but leave the caret alone.
    state.find.open = true;
    state.find.query = query;
    state.find.current = None;
    refresh_find(state, false);
    vec![]
}

/// [`Message::FindClosed`].
pub(super) fn close(state: &mut State) -> Vec<Effect> {
    state.find.open = false;
    state.find.current = None;
    vec![]
}

/// [`Message::FindQueryChanged`].
pub(super) fn set_query(state: &mut State, query: String) -> Vec<Effect> {
    state.find.query = query;
    refresh_find(state, true);
    reveal_match(state)
}

/// [`Message::ReplaceTextChanged`].
pub(super) fn set_replacement(state: &mut State, text: String) -> Vec<Effect> {
    state.find.replacement = text;
    vec![]
}

/// [`Message::FindOptionToggled`].
pub(super) fn toggle(state: &mut State, option: FindOption) -> Vec<Effect> {
    let options = &mut state.find.options;
    match option {
        FindOption::CaseSensitive => options.case_sensitive = !options.case_sensitive,
        FindOption::WholeWord => options.whole_word = !options.whole_word,
        // The one needs the other, so they are switched together (ADR-0355).
        FindOption::Regex => {
            options.regex = !options.regex;
            options.backreferences &= options.regex;
        }
        FindOption::Backreferences => {
            options.backreferences = !options.backreferences;
            options.regex |= options.backreferences;
        }
    }
    refresh_find(state, true);
    reveal_match(state)
}

/// [`Message::GoToLine`].
pub(super) fn go_to_line(state: &State, line: usize) -> Vec<Effect> {
    // `line` is counted from 1 and limited to the document, as in
    // `find::goto_line_offset`. The line index gives the answer without
    // going through the text (#126).
    let offset = state.docs[state.active].line_start(line.max(1) - 1);
    vec![Effect::RevealRange {
        start: offset,
        end: offset,
    }]
}

/// Compile the query. Returns `None` if it is empty or invalid, and keeps the error
/// of an invalid one in `find`. All find and replace messages use this, so they all
/// show a bad pattern in the same way and none of them panics.
fn compile_query(find: &mut FindState, text_len: usize) -> Option<Matcher> {
    match Matcher::for_text(&find.query, find.options, text_len) {
        Ok(matcher) => {
            find.error = None;
            Some(matcher)
        }
        Err(SearchError::EmptyPattern) => {
            find.error = None;
            None
        }
        Err(SearchError::InvalidRegex(msg)) => {
            find.error = Some(msg);
            None
        }
    }
}

/// Whether a search with backreferences has reached its limit. Then the bar says so in place
/// of the count, and nothing it has found counts (ADR-0355).
fn gave_up(find: &mut FindState, matcher: &Matcher) -> bool {
    let gave_up = matcher.gave_up();
    if gave_up {
        find.error = Some("The search takes too long".into());
        find.set_readout(0, None, 0);
    }
    gave_up
}

/// Count the matches in the active document again, after the query, an option or
/// the text changed. With `select_first`, the first match becomes the highlighted one
/// (for searching while the user types). Otherwise `current` stays as it is. The matches
/// are not counted while the bar is closed, so typing in a huge file costs nothing extra.
fn refresh_find(state: &mut State, select_first: bool) {
    if select_first {
        state.find.current = None;
    }
    if !state.find.open {
        return;
    }
    let len = state.docs[state.active].content().len();
    let Some(matcher) = compile_query(&mut state.find, len) else {
        state.find.set_readout(0, None, 0);
        return;
    };
    let content = state.docs[state.active].content();
    let current = if select_first {
        matcher.find_from(content, 0)
    } else {
        state.find.current
    };
    // Get both numbers in one pass over the text (#126), and not in one pass each.
    let (count, ordinal) = matcher.count_and_ordinal(content, current.map(|h| h.start));
    if !gave_up(&mut state.find, &matcher) {
        state.find.set_readout(count, current, ordinal);
    }
}

/// Select the highlighted match in the editor, if there is one.
fn reveal_match(state: &State) -> Vec<Effect> {
    let reveal = |hit: Match| Effect::RevealRange {
        start: hit.start,
        end: hit.end,
    };
    Vec::from_iter(state.find.current.map(reveal))
}

/// Another document has become active, or the text of the active one has changed:
/// remove the highlight, which could now point past the end of the text, and count
/// the matches again. They are only counted while the bar is open, so typing in a
/// huge file costs nothing extra.
pub(super) fn resync_find_after_doc_change(state: &mut State) {
    recount(state, None);
}

/// Like [`resync_find_after_doc_change`], after `edit` was made in the active document. If a
/// match cannot reach over a line break, only the lines that the edit touched are searched, as
/// they were before and as they are now (ADR-0305).
pub(super) fn recount_after(state: &mut State, edit: &Edit) {
    let doc = &state.docs[state.active];
    let has_cr = doc.has_cr() || edit.removed.contains('\r');
    let find = &mut state.find;
    let in_one_line = find.open && find::in_one_line(&find.query, find.options, has_cr);
    let Some(matcher) = in_one_line
        .then(|| compile_query(find, doc.content().len()))
        .flatten()
    else {
        return resync_find_after_doc_change(state);
    };
    let end = edit.at + edit.inserted.len();
    let (start, lines) = doc.lines_with(edit.at, end);
    let (before, behind) = (&lines[..edit.at - start], &lines[end - start..]);
    let old_lines = [before, &edit.removed, behind].concat();
    let count_in = |text: &str| matcher.matches(text).count();
    let count = state.find.count + count_in(lines) - count_in(&old_lines);
    state.find.set_readout(count, None, 0);
}

/// Make `highlight` the current match and, while the bar is open, count the matches
/// again.
pub(super) fn recount(state: &mut State, highlight: Option<Match>) {
    state.find.current = highlight;
    refresh_find(state, false);
}

/// Find Next and Find Previous. Goes from `selection` to the next match in that
/// direction, from the last one on to the first and the other way round. Updates the
/// count and reveals the new match, if there is one.
pub(super) fn navigate(state: &mut State, selection: (usize, usize), forward: bool) -> Vec<Effect> {
    let len = state.docs[state.active].content().len();
    let Some(matcher) = compile_query(&mut state.find, len) else {
        // Empty or invalid pattern: nothing to move to.
        state.find.set_readout(0, None, 0);
        return vec![];
    };
    let content = state.docs[state.active].content();
    let here = in_order(selection);
    // An empty match that is selected would be found again forever.
    let current = state.find.current.filter(|c| *c == here);
    // One pass for the match, its number and the count (#126). Each match goes with its
    // number.
    let (mut count, mut first, mut found) = (0, None, None);
    let mut last = None;
    for hit in matcher.matches(content) {
        count += 1;
        first.get_or_insert((hit, count));
        last = Some((hit, count));
        if forward {
            if found.is_none() && hit.start >= here.end && Some(hit) != current {
                found = last;
            }
        } else if hit.start < here.start {
            found = last;
        }
    }
    // Without one in that direction, go on at the other end.
    if gave_up(&mut state.find, &matcher) {
        return vec![];
    }
    let next = found.or(if forward { first } else { last });
    let ordinal = next.map_or(0, |(_, ordinal)| ordinal);
    let next = next.map(|(hit, _)| hit);
    state.find.set_readout(count, next, ordinal);
    reveal_match(state)
}

/// `selection` from its start to its end.
fn in_order((a, b): (usize, usize)) -> find::Match {
    find::Match {
        start: a.min(b),
        end: a.max(b),
    }
}

/// Replace the match at `selection`, or the next one, and then select the one after it.
/// This can be undone. A replacement that contains the query makes the text grow with
/// each press, but not endlessly in one call.
pub(super) fn replace_current(state: &mut State, selection: (usize, usize)) -> Vec<Effect> {
    let len = state.docs[state.active].content().len();
    let Some(matcher) = compile_query(&mut state.find, len) else {
        return vec![];
    };
    let replaced = {
        let content = state.docs[state.active].content();
        let here = in_order(selection);
        // A match that is selected is the one, also if `matches` does not have it, because
        // the new text has made a match that overlaps or touches it. At the caret, one that
        // ends there counts too, and comes first: after Undo the caret is behind the match
        // that came back (ADR-0025).
        let from = if state.find.current == Some(here) {
            Some(here.start)
        } else {
            let wanted = |m: &find::Match| {
                let at = if here.is_empty() { m.end } else { m.start };
                at >= here.start
            };
            let mut matches = matcher.matches(content).peekable();
            // Without one, the first in the text.
            let first = matches.peek().copied();
            matches.find(wanted).or(first).map(|m| m.start)
        };
        from.and_then(|from| matcher.replace_next(content, from, &state.find.replacement))
    };
    let Some(rep) = replaced else {
        gave_up(&mut state.find, &matcher);
        return vec![];
    };
    // The place of the match is known. A comparison of the texts could name another one
    // between equal letters, and Undo would put the caret there (#520).
    let edit = (rep.edit.removed != rep.edit.inserted).then_some(rep.edit);
    let doc = &mut state.docs[state.active];
    if let Some(edit) = &edit {
        doc.commit_rewrite(edit.clone());
    }
    let content = doc.content();
    // As in `replace_all`, an empty match right behind the new text does not count (#497,
    // #514). At the end of the text there is nothing behind it.
    let end = rep.range.end;
    let same = find::Match { start: end, end };
    let mut next = matcher.find_from(content, end);
    if next == Some(same) {
        let past = find::resume_after(content, same);
        next = matcher.find_from(content, past).filter(|m| m.start > end);
    }
    let next = next.or_else(|| matcher.find_from(content, 0));
    // Reveal the next match, or the new replacement if there is none.
    let reveal = next.unwrap_or(rep.range);
    recount(state, next);
    after_rewrite(state, edit, (reveal.start, reveal.end))
}

/// Replace every match, as one undo step. `replace_all` goes through the text once,
/// so it never replaces inside a replacement. `selection` is revealed where it is
/// afterwards, so the view stays where it was if the caret was on screen (#137). The
/// shell cannot work that out from the edit, which reaches from the first change to the
/// last (#281, #331).
pub(super) fn replace_all_matches(state: &mut State, mut selection: (usize, usize)) -> Vec<Effect> {
    let len = state.docs[state.active].content().len();
    let Some(matcher) = compile_query(&mut state.find, len) else {
        return vec![];
    };
    let (new_content, replaced) = {
        let content = state.docs[state.active].content();
        matcher.replace_all(content, &state.find.replacement, &mut selection)
    };
    if gave_up(&mut state.find, &matcher) || replaced == 0 {
        return vec![];
    }
    let edit = history::diff(state.docs[state.active].content(), &new_content);
    rewrite(state, edit, selection)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::{Message, update};
    use super::*;
    use proptest::prelude::*;

    /// Open the find bar and set `query`, returning the query change's effects.
    fn find_for(s: &mut State, query: &str) -> Vec<Effect> {
        update(s, Message::FindOpened);
        update(s, Message::FindQueryChanged(query.to_string()))
    }

    fn find_next(s: &mut State) -> Vec<Effect> {
        let selection = selected(s);
        update(s, Message::FindNext { selection })
    }

    fn find_prev(s: &mut State) -> Vec<Effect> {
        let selection = selected(s);
        update(s, Message::FindPrev { selection })
    }

    /// The find bar with the option on, over `text`.
    fn backtracking(text: &str, query: &str) -> State {
        let mut s = State::default();
        load(&mut s, "/tmp/back.txt", text);
        update(&mut s, Message::FindOpened);
        update(
            &mut s,
            Message::FindOptionToggled(FindOption::Backreferences),
        );
        update(&mut s, Message::FindQueryChanged(query.into()));
        s
    }

    #[test]
    fn backreferences_and_regex_are_switched_together() {
        let mut s = State::default();
        let mut toggle = |option| {
            update(&mut s, Message::FindOptionToggled(option));
            (s.find.options.regex, s.find.options.backreferences)
        };
        assert_eq!(toggle(FindOption::Backreferences), (true, true));
        assert_eq!(toggle(FindOption::Backreferences), (true, false));
        assert_eq!(toggle(FindOption::Backreferences), (true, true));
        assert_eq!(toggle(FindOption::Regex), (false, false));
    }

    #[test]
    fn backreferences_and_looking_around_find_what_they_describe() {
        let cases: [(&str, &str, &[&str]); 7] = [
            (
                "the the cat sat sat",
                r"\b(\w+)\s+\1\b",
                &["the the", "sat sat"],
            ),
            ("<a>x</a> <b>y</c>", r"<(\w+)>.*?</\1>", &["<a>x</a>"]),
            ("ab ac", r"a(?=b)", &["a"]),
            ("ab ac ad", r"a(?!b)\w", &["ac", "ad"]),
            ("$5 and 6", r"(?<=\$)\d", &["5"]),
            ("$5 and 6", r"(?<![$])\b\d", &["6"]),
            ("aa\r\nbb\rcc", r"(\w)\1$", &["aa", "bb", "cc"]),
        ];
        for (text, query, expected) in cases {
            let s = backtracking(text, query);
            assert_eq!(s.find.error, None, "{query}");
            let matcher = Matcher::new(query, s.find.options).expect("compiles");
            let found = matcher.matches(text).map(|m| &text[m.start..m.end]);
            assert_eq!(found.collect::<Vec<_>>(), expected, "{query}");
            assert_eq!(
                (s.find.ordinal, s.find.count),
                (1, expected.len()),
                "{query}"
            );
        }
    }

    #[test]
    fn replacing_with_backreferences_expands_the_groups() {
        let mut s = backtracking("the the cat sat sat.", r"\b(\w+) \1\b");
        update(&mut s, Message::ReplaceTextChanged("$1".into()));
        update(&mut s, Message::ReplaceNext { selection: (0, 7) });
        assert_eq!(s.active_doc().content(), "the cat sat sat.");
        assert_eq!((s.find.ordinal, s.find.count), (1, 1));
        update(&mut s, Message::Undo);
        // The selection stays on the same letters.
        let effects = update(&mut s, Message::ReplaceAll { selection: (8, 11) });
        assert_eq!(s.active_doc().content(), "the cat sat.");
        assert!(
            effects.contains(&Effect::RevealRange { start: 4, end: 7 }),
            "{effects:?}"
        );
    }

    #[test]
    fn without_the_option_a_backreference_is_still_an_error() {
        let mut s = backtracking("the the", r"(\w+) \1");
        assert_eq!(s.find.count, 1);
        update(
            &mut s,
            Message::FindOptionToggled(FindOption::Backreferences),
        );
        assert!(s.find.error.is_some());
        assert_eq!(s.find.count, 0);
    }

    #[test]
    fn incremental_find_reveals_first_match_and_counts() {
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar foo".into()));
        let fx = find_for(&mut s, "foo");
        assert_eq!(s.find.count, 2);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 3 }));
        assert_eq!(s.find.ordinal, 1);
        assert_eq!(reveal(&fx), Some((0, 3)));
    }

    #[test]
    fn find_next_and_prev_cycle_with_wraparound() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a.a.a".into())); // 'a' at 0, 2, 4
        find_for(&mut s, "a");
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 3 }));
        assert_eq!(s.find.ordinal, 2); // the "2" in "2 / 3"
        // Find Previous goes one match back.
        find_prev(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        // From the first match it goes on to the last one.
        find_prev(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 4, end: 5 }));
        assert_eq!(s.find.ordinal, 3); // the "3" in "3 / 3"
        // From the last match, Find Next goes on to the first one.
        let fx = find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        assert_eq!(reveal(&fx), Some((0, 1)));
    }

    #[test]
    fn a_search_starts_at_the_selection_or_the_caret() {
        // Regression (#231): without a current match all three started at the top.
        for (selection, next, prev, replaced) in [
            ((4, 7), 8, 0, "foo X foo foo"),
            ((7, 4), 8, 0, "foo X foo foo"),  // made backwards
            ((5, 6), 8, 4, "foo foo X foo"),  // a part of the second one
            ((7, 7), 8, 4, "foo X foo foo"),  // right behind the second one
            ((8, 8), 8, 4, "foo foo X foo"),  // right before the third one
            ((9, 9), 12, 8, "foo foo X foo"), // in the third one
            ((15, 15), 0, 12, "foo foo foo X"),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited("foo foo foo foo".into()));
            update(&mut s, Message::FindOpenedWith("foo".into()));
            update(&mut s, Message::ReplaceTextChanged("X".into()));
            let fx = update(&mut s, Message::FindPrev { selection });
            assert_eq!(reveal(&fx), Some((prev, prev + 3)), "{selection:?}");
            // That match is still the current one, but no longer selected.
            let fx = update(&mut s, Message::FindNext { selection });
            assert_eq!(reveal(&fx), Some((next, next + 3)), "{selection:?}");
            update(&mut s, Message::ReplaceNext { selection });
            assert_eq!(s.active_doc().content(), replaced, "{selection:?}");
        }

        // The current match right behind the caret is not selected, so it is the next one.
        let mut s = State::default();
        update(&mut s, Message::Edited("foo foo foo".into()));
        find_for(&mut s, "foo");
        let fx = update(&mut s, Message::FindNext { selection: (0, 0) });
        assert_eq!(reveal(&fx), Some((0, 3)));
    }

    #[test]
    fn replace_goes_on_at_the_top() {
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar".into()));
        update(&mut s, Message::FindOpenedWith("foo".into()));
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        update(&mut s, Message::ReplaceNext { selection: (7, 7) });
        assert_eq!(s.active_doc().content(), "X bar");
    }

    #[test]
    fn a_search_never_takes_a_part_of_a_match() {
        // Regression (#231): with the caret inside a match, `Next` selected the rest of
        // it, and `Replace` changed only that.
        for (text, query, selection, next, ordinal, replaced) in [
            (
                "id 12345 and 678",
                r"\d+",
                (5, 5),
                (13, 16),
                2,
                "id X and 678",
            ),
            (
                "id 12345 and 678",
                r"\d+",
                (5, 7),
                (13, 16),
                2,
                "id 12345 and X",
            ),
            ("aaaaa", "aa", (1, 1), (2, 4), 2, "Xaaa"),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            update(&mut s, Message::FindOpened);
            update(&mut s, Message::FindOptionToggled(FindOption::Regex));
            update(&mut s, Message::FindQueryChanged(query.into()));
            update(&mut s, Message::ReplaceTextChanged("X".into()));
            let fx = update(&mut s, Message::FindNext { selection });
            assert_eq!(reveal(&fx), Some(next), "{text:?} {selection:?}");
            assert_eq!(s.find.ordinal, ordinal, "{text:?} {selection:?}");
            update(&mut s, Message::ReplaceNext { selection });
            assert_eq!(s.active_doc().content(), replaced, "{selection:?}");
        }
    }

    #[test]
    fn replace_takes_the_empty_match_that_is_shown() {
        // Regression (#231): it took the match that ends there instead. The `b` that comes
        // in makes a match `bc`, and the end of the text behind it is shown.
        let mut s = regex_replace("xc", "x|bc|$", "b");
        replace_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 2 }));
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "bcX");
    }

    /// A tab with `text` and the find bar open on the regex `query`, with the first
    /// match selected.
    fn regex_replace(text: &str, query: &str, replacement: &str) -> State {
        let mut s = State::default();
        update(&mut s, Message::Edited(text.into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged(query.into()));
        update(&mut s, Message::ReplaceTextChanged(replacement.into()));
        s
    }

    #[test]
    fn replace_gets_past_an_empty_match() {
        // Regression (#497): the empty match right behind the new text was the next one.
        // Each list is the text after one press more; the last one is back at the top.
        for (text, query, replacement, presses) in [
            (
                "a\nb\nc",
                "$",
                ";",
                &["a;\nb\nc", "a;\nb;\nc", "a;\nb;\nc;", "a;;\nb;\nc;"][..],
            ),
            (
                "a\n\nb",
                "$",
                ";",
                &["a;\n\nb", "a;\n;\nb", "a;\n;\nb;"][..],
            ),
            (
                "a\r\nb\rc",
                "$",
                ";",
                &["a;\r\nb\rc", "a;\r\nb;\rc", "a;\r\nb;\rc;"][..],
            ),
            ("a\nb", "$", "\n", &["a\n\nb", "a\n\nb\n"][..]),
            ("a\nb", "^", "\n", &["\na\nb", "\na\n\nb"][..]),
            ("ab", "x*", "-", &["-ab", "-a-b", "-a-b-", "--a-b-"][..]),
            // A letter of more than one byte is passed over as a whole.
            ("éb", "x*", "-", &["-éb", "-é-b", "-é-b-"][..]),
        ] {
            let mut s = regex_replace(text, query, replacement);
            for want in presses {
                replace_next(&mut s);
                assert_eq!(s.active_doc().content(), *want, "{text:?} {query}");
            }
        }
    }

    #[test]
    fn replace_goes_on_at_the_top_from_an_empty_match_at_the_end() {
        // With an empty replacement the end of the text stays where the match was.
        let mut s = regex_replace("a\nb", "$", "");
        for want in [3, 1, 3] {
            replace_next(&mut s);
            assert_eq!(
                s.find.current,
                Some(Match {
                    start: want,
                    end: want
                })
            );
            assert_eq!(s.active_doc().content(), "a\nb");
        }

        // The end of the only line is the only match, so it is also the next one.
        let mut s = regex_replace("a", "$", ";");
        let fx = replace_next(&mut s);
        assert_eq!(reveal(&fx), Some((2, 2)));
        assert_eq!((s.find.ordinal, s.find.count), (1, 1));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a;;");
    }

    #[test]
    fn replace_finds_a_match_that_is_not_empty_behind_an_empty_one() {
        let mut s = regex_replace("a", "^|a", ";");
        replace_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 1, end: 2 }));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), ";;");
    }

    #[test]
    fn replace_goes_on_right_behind_the_new_text() {
        // Regression (#514): with an empty replacement the search went on a letter too late.
        let mut s = regex_replace("a  b\nsee  here", " ", "");
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a b\nsee  here");
        assert_eq!(reveal(&fx), Some((1, 2)));
        assert_eq!((s.find.ordinal, s.find.count), (1, 3));
    }

    #[test]
    fn replace_passes_over_an_empty_match_behind_any_match() {
        // Regression (#514): behind a match that was not empty it was taken.
        let mut s = regex_replace("xb", "x*", "X");
        replace_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 2 }));
        assert_eq!((s.find.ordinal, s.find.count), (2, 2));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "XbX");
    }

    #[test]
    fn replace_gets_past_an_empty_match_after_undo() {
        let mut s = regex_replace("a\nb", "$", ";");
        replace_next(&mut s);
        update(&mut s, Message::Undo);
        // The caret is where the change was taken back.
        update(&mut s, Message::ReplaceNext { selection: (1, 1) });
        assert_eq!(s.active_doc().content(), "a;\nb");
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a;\nb;");
    }

    #[test]
    fn replace_after_undo_takes_the_match_that_came_back() {
        // Regression (#520): between equal letters Undo put the caret behind the second
        // of them, and `Replace` took that one.
        for (text, query, replacement, at) in [
            ("a  b\nsee  here", " ", "", (1, 2)),
            // A comparison of the texts would find an `a` put in at the start.
            ("bbb", "b", "ab", (1, 2)),
        ] {
            let mut s = regex_replace(text, query, replacement);
            let first = update(&mut s, Message::ReplaceNext { selection: at });
            let (once, next) = (s.active_doc().content().to_string(), s.find.current);
            assert_eq!(reveal(&first), next.map(|m| (m.start, m.end)));
            let fx = update(&mut s, Message::Undo);
            assert_eq!(reveal(&fx), Some((at.1, at.1)), "{text:?}");
            update(
                &mut s,
                Message::ReplaceNext {
                    selection: (at.1, at.1),
                },
            );
            assert_eq!((s.active_doc().content(), s.find.current), (&*once, next));
        }
    }

    proptest! {
        /// Undo of the first `Replace`, and `Replace` again, is as if it was not undone
        /// (#520).
        #[test]
        fn replace_undo_replace_is_replace(
            text in "[abé \n\r]{0,12}",
            query in prop::sample::select(vec![
                "a", "b", " ", "é", "a+", "aa", "a*", "$", "\n", "(?s).+",
            ]),
            replacement in r"[abé \n\r]{0,3}|\$\{0\}[ab]?|[ab]\$0",
            nth in 0usize..12,
        ) {
            let mut s = regex_replace(&text, query, &replacement);
            let matcher = Matcher::new(query, s.find.options).expect("compiles");
            let matches: Vec<_> = matcher.matches(&text).collect();
            if let Some(m) = matches.get(nth % matches.len().max(1)) {
                s.find.current = Some(*m);
                update(&mut s, Message::ReplaceNext { selection: (m.start, m.end) });
                let once = (s.active_doc().content().to_string(), s.find.current);
                if once.0 != text {
                    let fx = update(&mut s, Message::Undo);
                    let (caret, _) = reveal(&fx).expect("Undo says where the caret goes");
                    prop_assert_eq!(caret, m.end);
                    update(&mut s, Message::ReplaceNext { selection: (caret, caret) });
                    prop_assert_eq!((s.active_doc().content(), s.find.current), (&*once.0, once.1));
                }
            }
        }
    }

    proptest! {
        /// Pressing `Replace` once for each match gives what `Replace All` gives (#497,
        /// #514), for searches that the new text neither makes nor breaks.
        #[test]
        fn replace_on_each_match_is_replace_all(
            text in "[abé \n\r]{0,12}",
            query in prop::sample::select(vec![
                "^", "$", "^$", r"\b", "a*", "a?", "a|$", "a|^", "a*$", "a", "ab|a",
            ]),
            replacement in "[x; \n\r]{0,3}",
        ) {
            // A `\n\r` can fall apart, or a new one appear, if the replacement brings in an
            // ending, or if the text has a `\r` that is not part of one.
            let mut text = text;
            let other_cr = text.replace("\n\r", "").contains('\r');
            if text.contains("\n\r") && (other_cr || replacement.contains(['\n', '\r'])) {
                text = text.replace('\r', "");
            }
            let mut all = regex_replace(&text, query, &replacement);
            let presses = all.find.count;
            update(&mut all, Message::ReplaceAll { selection: (0, 0) });
            let mut one = regex_replace(&text, query, &replacement);
            for _ in 0..presses {
                replace_next(&mut one);
            }
            prop_assert_eq!(one.active_doc().content(), all.active_doc().content());
        }
    }

    #[test]
    fn find_next_gets_past_empty_matches_and_goes_on_at_the_top() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aa".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged("a*".into()));
        assert_eq!(s.find.current, Some(Match { start: 0, end: 2 }));
        // `aa` is the only match: an empty one right behind a match does not count.
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 2 }));
        assert_eq!((s.find.ordinal, s.find.count), (1, 1));
        update(&mut s, Message::Edited("aab".into()));
        for want in [0, 3, 0] {
            find_next(&mut s);
            assert_eq!(s.find.current.expect("a match").start, want);
        }

        // An empty match that is not the last one is passed too (#231).
        update(&mut s, Message::Edited("a\nb\nc".into()));
        update(&mut s, Message::FindQueryChanged("^".into()));
        let starts = [(); 3].map(|()| {
            find_next(&mut s);
            s.find.current.expect("a match").start
        });
        assert_eq!(starts, [2, 4, 0]);
    }

    #[test]
    fn no_match_clears_current_and_navigation_is_empty() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        let fx = find_for(&mut s, "zzz");
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(reveal(&fx).is_none());
        assert!(s.find.error.is_none());
        // With a valid pattern that is not in the text, Find Next and Find Previous
        // find nothing and do not panic.
        assert!(reveal(&find_next(&mut s)).is_none());
        assert!(reveal(&find_prev(&mut s)).is_none());
        assert_eq!(s.find.current, None);
    }

    #[test]
    fn find_next_with_a_query_that_cannot_be_searched_for_leaves_no_count() {
        // The query changes while the bar is closed, so nothing has counted again.
        let mut s = State::default();
        update(&mut s, Message::Edited("a a".into()));
        find_for(&mut s, "a");
        update(&mut s, Message::FindClosed);
        update(&mut s, Message::FindQueryChanged(String::new()));
        assert_eq!(find_next(&mut s), []);
        assert_eq!((s.find.count, s.find.ordinal), (0, 0));
    }

    #[test]
    fn a_new_search_while_the_bar_is_closed_drops_the_old_highlight() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a b".into()));
        find_for(&mut s, "a");
        update(&mut s, Message::FindClosed);
        // Find Next highlights a match also while the bar is closed.
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        assert_eq!(update(&mut s, Message::FindQueryChanged("b".into())), []);
        update(&mut s, Message::FindOpened);
        assert_eq!((s.find.current, s.find.ordinal), (None, 0));
    }

    #[test]
    fn invalid_regex_shows_an_error_without_panicking() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        let fx = update(&mut s, Message::FindQueryChanged("(unclosed".into()));
        assert!(s.find.error.is_some());
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(reveal(&fx).is_none());
        // The other find messages must cope with the bad pattern too.
        assert!(find_next(&mut s).is_empty());
        assert!(replace_next(&mut s).is_empty());
        assert!(update(&mut s, Message::ReplaceAll { selection: (0, 0) }).is_empty());
        assert!(s.find.error.is_some());
        // The error goes away with the bad pattern.
        update(&mut s, Message::FindQueryChanged("(closed|l)".into()));
        assert_eq!(s.find.error, None);
        assert_eq!(s.find.count, 2);
    }

    #[test]
    fn clearing_the_query_clears_the_count_and_the_error() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aaa".into()));
        find_for(&mut s, "a");
        assert_eq!(s.find.count, 3);
        let fx = update(&mut s, Message::FindQueryChanged(String::new()));
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(reveal(&fx).is_none());
        // An error is part of it.
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged("(".into()));
        assert!(s.find.error.is_some());
        update(&mut s, Message::FindQueryChanged(String::new()));
        assert_eq!(s.find.error, None);
    }

    #[test]
    fn case_sensitivity_toggle_changes_match_count() {
        let mut s = State::default();
        update(&mut s, Message::Edited("Foo foo FOO".into()));
        find_for(&mut s, "foo");
        assert_eq!(s.find.count, 3); // case-insensitive by default
        update(
            &mut s,
            Message::FindOptionToggled(FindOption::CaseSensitive),
        );
        assert_eq!(s.find.count, 1); // only the exact "foo"
    }

    #[test]
    fn a_changed_search_option_selects_the_first_match() {
        let mut s = State::default();
        update(&mut s, Message::Edited("Foo foo".into()));
        find_for(&mut s, "foo");
        let toggle = Message::FindOptionToggled(FindOption::CaseSensitive);
        assert_eq!(reveal(&update(&mut s, toggle)), Some((4, 7)));
    }

    #[test]
    fn whole_word_toggle_restricts_matches() {
        let mut s = State::default();
        update(&mut s, Message::Edited("cat category cat".into()));
        find_for(&mut s, "cat");
        assert_eq!(s.find.count, 3); // substring also matches "category"
        update(&mut s, Message::FindOptionToggled(FindOption::WholeWord));
        assert_eq!(s.find.count, 2);
    }

    #[test]
    fn regex_toggle_enables_pattern_matching() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a1 b2 c3".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged(r"\d".into()));
        assert_eq!(s.find.count, 0); // literal "\d" is absent
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        assert_eq!(s.find.count, 3); // now matches the digits
    }

    #[test]
    fn replace_next_replaces_moves_on_and_marks_the_tab_unsaved() {
        let mut s = State::default();
        update(&mut s, Message::Edited("ab ab ab".into()));
        find_for(&mut s, "ab");
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "X ab ab");
        assert!(s.active_doc().dirty());
        assert_eq!(s.find.count, 2);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 4 }));
        assert_eq!(reveal(&fx), Some((2, 4)));
        // It goes on behind the replacement, also when that matches too.
        update(&mut s, Message::ReplaceTextChanged("cab".into()));
        replace_next(&mut s);
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "X cab cab");
    }

    #[test]
    fn a_regex_finds_no_empty_line_inside_an_lf_cr() {
        let mut s = State::default();
        update(&mut s, Message::Edited("one\n\rtwo\n\r".into()));
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        find_for(&mut s, "^$");
        // Only the last line is empty.
        assert_eq!((s.find.count, s.find.ordinal), (1, 1));
        assert_eq!(s.find.current, Some(Match { start: 10, end: 10 }));
        for fx in [find_next(&mut s), find_prev(&mut s)] {
            assert_eq!(reveal(&fx), Some((10, 10)));
        }
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        update(&mut s, Message::ReplaceNext { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "one\n\rtwo\n\rX");
        update(&mut s, Message::Undo);
        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "one\n\rtwo\n\rX");
    }

    #[test]
    fn a_regex_finds_each_empty_line_of_an_opened_file_with_lf_cr() {
        let mut s = State::default();
        load(&mut s, "/tmp/old.txt", "one\n\r\n\r\n\rtwo\n\r");
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        find_for(&mut s, "^$");
        // Two between the words, and the last line.
        assert_eq!(s.find.count, 3);
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "one\nX\nX\n\rtwo\n\rX");
    }

    #[test]
    fn replacing_the_only_match_reveals_the_replacement() {
        let mut s = State::default();
        // The file is freshly loaded and clean, so the replacement makes it
        // unsaved.
        load(&mut s, "/t/only.txt", "ab");
        assert!(!s.active_doc().dirty());
        find_for(&mut s, "ab");
        update(&mut s, Message::ReplaceTextChanged("XYZ".into()));
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "XYZ");
        assert!(
            s.active_doc().dirty(),
            "replacing marks a saved document unsaved"
        );
        assert_eq!(s.find.current, None); // nothing left to find
        assert_eq!(reveal(&fx), Some((0, 3))); // falls back to the replacement
    }

    #[test]
    fn replace_next_with_no_match_does_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/x.txt");
        find_for(&mut s, "zzz");
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "hello");
        assert!(
            !s.active_doc().dirty(),
            "a replace without a match must not mark the document unsaved"
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn replacing_text_with_itself_shows_it_but_changes_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/x.txt");
        assert!(!s.active_doc().dirty());
        find_for(&mut s, "a");
        update(&mut s, Message::ReplaceTextChanged("a".into())); // same text
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a");
        assert!(
            !s.active_doc().dirty(),
            "replacing text with itself must not mark the document unsaved"
        );
        assert!(reveal(&fx).is_some());
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::ApplyEdit { .. })),
            "no edit, so no undo step"
        );

        // Replace all does not change the text either, but the match was selected, and
        // afterwards nothing is (#281).
        let fx = update(&mut s, Message::ReplaceAll { selection: (0, 1) });
        assert!(!s.active_doc().dirty());
        assert_eq!(fx, [Effect::RevealRange { start: 1, end: 1 }]);
    }

    #[test]
    fn replace_all_replaces_everything_in_one_undo_step() {
        let mut s = State::default();
        update(&mut s, Message::Edited("ab ab ab".into()));
        find_for(&mut s, "ab");
        update(&mut s, Message::ReplaceTextChanged("Xab".into()));
        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "Xab Xab Xab");
        assert_eq!(s.find.count, 3);
        assert_eq!(s.find.current, None);
        assert!(s.active_doc().dirty());
        // One undo brings the whole original text back.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "ab ab ab");
    }

    #[test]
    fn replace_all_reveals_the_selection_where_it_is_afterwards() {
        // Regression (#281, #331): the shell had to work it out from the one edit, which
        // goes from the first match to the last.
        for (selection, want) in [
            ((3, 6), (2, 5)), // "one"
            ((6, 3), (5, 2)),
            ((9, 9), (7, 7)),
            ((0, 2), (1, 1)), // a match, so that nothing is selected afterwards
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited("ab one ab".into()));
            find_for(&mut s, "ab");
            update(&mut s, Message::ReplaceTextChanged("X".into()));
            let fx = update(&mut s, Message::ReplaceAll { selection });
            assert_eq!(s.active_doc().content(), "X one X");
            assert_eq!(reveal(&fx), Some(want), "{selection:?}");
        }
    }

    #[test]
    fn a_replacement_joins_neither_the_typing_around_it_nor_another_replacement() {
        // Regression (#289): each change here only adds text right behind the one
        // before it, as typing does. One Undo then took back all of them.
        for replace in [
            Message::ReplaceNext { selection: (0, 0) },
            Message::ReplaceAll { selection: (0, 0) },
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited("foo".into()));
            find_for(&mut s, "foo");
            update(&mut s, Message::ReplaceTextChanged("foobar".into()));
            update(&mut s, replace.clone());
            update(&mut s, replace.clone());
            update(&mut s, Message::Edited("foobarbar!".into()));
            update(&mut s, Message::Edited("foobarbar!?".into()));

            for want in ["foobarbar", "foobar", "foo", ""] {
                update(&mut s, Message::Undo);
                assert_eq!(s.active_doc().content(), want, "undoing {replace:?}");
            }
            for want in ["foo", "foobar", "foobarbar", "foobarbar!?"] {
                update(&mut s, Message::Redo);
                assert_eq!(s.active_doc().content(), want, "redoing {replace:?}");
            }
        }
    }

    #[test]
    fn regex_replace_all_expands_capture_groups() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a1 b2".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged(r"(\w)(\d)".into()));
        update(&mut s, Message::ReplaceTextChanged("$2$1".into()));
        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "1a 2b");
    }

    #[test]
    fn replace_all_with_no_match_does_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/x.txt");
        find_for(&mut s, "zzz");
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        let fx = update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "hello");
        assert!(
            !s.active_doc().dirty(),
            "Replace All without a match must not mark the document unsaved"
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn go_to_line_reveals_a_clamped_caret_without_opening_the_bar() {
        let mut s = State::default();
        update(&mut s, Message::Edited("one\ntwo\nthree".into()));
        assert_eq!(reveal(&update(&mut s, Message::GoToLine(2))), Some((4, 4)));
        assert_eq!(
            reveal(&update(&mut s, Message::GoToLine(999))),
            Some((8, 8))
        );
        assert_eq!(reveal(&update(&mut s, Message::GoToLine(0))), Some((0, 0)));
        assert!(!s.find.open, "go-to does not need the find bar");
    }

    #[test]
    fn an_edit_counts_the_matches_again_while_the_bar_is_open() {
        let mut s = State::default();
        update(&mut s, Message::Edited("foo".into()));
        find_for(&mut s, "foo");
        assert_eq!(s.find.count, 1);
        update(&mut s, Message::Edited("foo foo foo".into()));
        assert_eq!(s.find.count, 3);
        assert_eq!(s.find.current, None); // the old highlight is gone
    }

    #[test]
    fn a_range_from_the_tab_on_searches_the_whole_text() {
        // The `\n` is in this range, so the match reaches over the line break. Without the
        // `b`, its line has no match any more, but the text still has one.
        for query in [r"[\t-z]+", r"[\t-~]+"] {
            let mut s = State::default();
            update(&mut s, Message::FindOptionToggled(FindOption::Regex));
            update(&mut s, Message::Edited("a\nb".into()));
            find_for(&mut s, query);
            assert_eq!(s.find.count, 1, "{query}");
            update(&mut s, Message::Edited("a\n".into()));
            assert_eq!(s.find.count, 1, "{query}");
        }
    }

    /// The `\r` ends a line, so its line and the one behind it had a match each. Only the line
    /// that is left of them is touched, and that has one (ADR-0305).
    #[test]
    fn taking_out_the_last_cr_searches_the_whole_text() {
        for query in ["^", "$"] {
            let mut s = State::default();
            update(&mut s, Message::FindOptionToggled(FindOption::Regex));
            update(&mut s, Message::Edited("a\r\nb".into()));
            find_for(&mut s, query);
            assert_eq!(s.find.count, 2, "{query}");
            let (range, text) = (1..2, String::new());
            update(&mut s, Message::PartEdited { range, text });
            assert_eq!(s.active_doc().content(), "a\nb");
            assert_eq!(s.find.count, 2, "{query}");
        }
    }

    #[test]
    fn undo_and_redo_clear_the_old_find_highlight() {
        // Undo and redo change the text, so a match that was highlighted before
        // must not stay. It could lie past the end of the new text.
        let mut s = State::default();
        update(&mut s, Message::Edited("abcdef".into()));
        find_for(&mut s, "abc");
        assert_eq!(s.find.current, Some(Match { start: 0, end: 3 }));
        // Undo empties the text, and the highlighted match is gone with it.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "");
        assert_eq!(s.find.current, None);
        assert_eq!(s.find.count, 0);
        // Redo brings the text back. The matches are counted again, but none is
        // highlighted.
        update(&mut s, Message::Redo);
        assert_eq!(s.active_doc().content(), "abcdef");
        assert_eq!(s.find.current, None);
        assert_eq!(s.find.count, 1);
    }

    #[test]
    fn a_text_operation_clears_the_old_find_highlight() {
        // A text operation changes the text as undo and redo do, so it must remove the
        // highlight and count again in the same way (#165).
        use crate::textops::TextOp;
        let op = |op| Message::TextOperation {
            op,
            selection: (0, 0),
        };
        let mut s = State::default();
        update(&mut s, Message::Edited("Ⱥ{\nȺ{\n".into()));
        find_for(&mut s, "{");
        assert_eq!(s.find.current, Some(Match { start: 2, end: 3 }));
        assert_eq!((s.find.count, s.find.ordinal), (2, 1));
        // The lower case "ⱥ" has three bytes, "Ⱥ" has two. A highlight left at 2..3
        // would now start inside that character.
        update(&mut s, op(TextOp::Lowercase));
        assert_eq!(s.active_doc().content(), "ⱥ{\nⱥ{\n");
        assert_eq!(s.find.current, None);
        assert_eq!((s.find.count, s.find.ordinal), (2, 0));
        // Without the duplicate line there is one match less, and the count must
        // say so.
        update(&mut s, op(TextOp::RemoveDuplicateLines));
        assert_eq!(s.active_doc().content(), "ⱥ{\n");
        assert_eq!(s.find.count, 1);
    }

    #[test]
    fn find_messages_do_nothing_while_the_bar_is_closed() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aaa".into()));
        // The shell never sends these while the bar is closed. If it did, the core
        // must not search or reveal anything.
        let fx = update(&mut s, Message::FindQueryChanged("a".into()));
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(fx.is_empty());
        assert!(!s.find.open);
    }

    #[test]
    fn changing_replacement_text_alone_has_no_effect() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a b a".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged("a".into()));
        let fx = update(&mut s, Message::ReplaceTextChanged("x".into()));
        assert_eq!(s.find.replacement, "x");
        assert!(fx.is_empty());
    }

    #[test]
    fn closing_the_bar_drops_the_highlight() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aaa".into()));
        find_for(&mut s, "a");
        assert!(s.find.current.is_some());
        let fx = update(&mut s, Message::FindClosed);
        assert!(!s.find.open);
        assert!(s.find.current.is_none());
        assert!(fx.is_empty());
    }

    #[test]
    fn switching_tabs_makes_find_search_the_new_document() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "match match"); // reuses the blank tab → doc 0
        update(&mut s, Message::NewTab); // doc 1, empty, now active
        update(&mut s, Message::Edited("a match here".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged("match".into()));
        assert_eq!(s.find.count, 1); // in the active doc 1
        assert!(s.find.current.is_some());
        update(&mut s, Message::TabSelected(0)); // back to doc 0
        assert_eq!(s.find.count, 2);
        assert!(s.find.current.is_none(), "highlight resets on tab switch");
        // No match is highlighted after the switch (`current` is `None`), so Find
        // Next starts at the caret, which is at the top of doc 0.
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 5 }));
    }

    #[test]
    fn a_new_document_makes_find_search_its_text() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a match".into()));
        find_for(&mut s, "match");
        assert_eq!(s.find.count, 1);
        load(&mut s, "/t/a.txt", "match match");
        assert_eq!((s.find.current, s.find.count), (None, 2), "a file");
        find_next(&mut s);
        update(&mut s, Message::LicencesOpened("match\n".repeat(3)));
        assert_eq!((s.find.current, s.find.count), (None, 3), "the licences");
    }

    #[test]
    fn a_reload_and_a_closed_tab_make_find_search_the_text_that_is_there_then() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "match match");
        load(&mut s, "/t/b.txt", "match");
        let id = s.active_doc().id;
        find_for(&mut s, "match");
        update(&mut s, file_reloaded(id, "match\n".repeat(3), None));
        assert_eq!((s.find.current, s.find.count), (None, 3), "a reload");
        for close in [Message::TabClosed, Message::TabCloseDiscard] {
            let mut s = s.clone();
            find_next(&mut s);
            update(&mut s, close(id));
            assert_eq!((s.find.current, s.find.count), (None, 2), "a closed tab");
        }
    }

    #[test]
    fn opening_the_bar_with_an_earlier_query_does_not_move_the_caret() {
        // Opening the bar again with the query of the last search counts its
        // matches, but must not select the first one. The caret stays where it is
        // until Enter or Find Next (#97 item 2).
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar foo".into()));
        find_for(&mut s, "foo");
        assert_eq!(s.find.current, Some(Match { start: 0, end: 3 }));
        update(&mut s, Message::FindClosed);
        assert_eq!(s.find.query, "foo", "the query survives a close");
        assert!(s.find.current.is_none());
        // Open it again: the count is back, but nothing is revealed or selected.
        let fx = update(&mut s, Message::FindOpened);
        assert_eq!(s.find.count, 2);
        assert!(s.find.current.is_none(), "opening must not select a match");
        assert!(reveal(&fx).is_none(), "opening must not move the caret");
        // Nor a match that Find Next highlighted while the bar was closed.
        update(&mut s, Message::FindClosed);
        update(&mut s, Message::FindNext { selection: (0, 0) });
        assert_eq!(update(&mut s, Message::FindOpened), []);
    }

    #[test]
    fn taking_the_query_from_a_selection_counts_its_matches_and_does_not_move_the_caret() {
        // The text selected on one line becomes the query (#97 item 1). Its matches
        // are counted, but the caret stays where it is, as when the bar is opened
        // without one (item 2). The search starts with Enter or Find Next.
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar foo".into()));
        let fx = update(&mut s, Message::FindOpenedWith("foo".into()));
        assert!(s.find.open);
        assert_eq!(s.find.query, "foo");
        assert_eq!(s.find.count, 2);
        assert!(
            s.find.current.is_none(),
            "taking the query from the selection must not select a match"
        );
        assert!(
            reveal(&fx).is_none(),
            "taking the query from the selection must not move the caret"
        );
        // Find Next then goes on from the selected text.
        update(&mut s, Message::FindNext { selection: (0, 3) });
        assert_eq!(s.find.current, Some(Match { start: 8, end: 11 }));
        // Other text can become the query while the bar is open (#231).
        update(&mut s, Message::FindOpenedWith("bar".into()));
        assert_eq!((s.find.count, s.find.current), (1, None));
    }
}
