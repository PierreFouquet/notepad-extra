//! Stress tests for the update core (ADR-0103).
//!
//! The core must stay correct and must not panic, whatever it is given: hundreds of
//! opened files, a paste of a million lines, thousands of tabs opened and closed,
//! and for find and replace (#33) regexes that are very slow in other engines, a
//! replace-all in a huge document and thousands of Find Next.

use notepad_core::find::{self, goto_line_offset};
use notepad_core::{
    Decode, Edit, Effect, FileEncoding, FindOption, Matcher, Message, SearchOptions, State, status,
    update,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// [`SearchOptions`] with the regex option on.
fn regex_opts() -> SearchOptions {
    SearchOptions {
        regex: true,
        ..SearchOptions::default()
    }
}

/// The file at `path` was read and holds `content`, as UTF-8 and without a byte that could
/// not be read. There is no fingerprint.
fn file_loaded(path: impl Into<PathBuf>, content: impl Into<String>) -> Message {
    Message::FileLoaded {
        path: path.into(),
        content: content.into(),
        encoding: FileEncoding::default(),
        lossy: false,
        disk: None,
    }
}

/// The message that the file of an [`Effect::WriteFile`] is written.
fn write_done(effect: Effect) -> Message {
    match effect {
        Effect::WriteFile {
            id,
            path,
            content,
            encoding,
            ..
        } => Message::FileSaved {
            id,
            path,
            disk: None,
            content,
            encoding,
        },
        other => panic!("expected WriteFile, got {other:?}"),
    }
}

#[test]
fn hundreds_of_opened_files_get_a_tab_each() {
    let mut s = State::default();
    for i in 0..500 {
        update(
            &mut s,
            file_loaded(
                format!("/tmp/file{i}.txt"),
                format!("contents of file {i}\n"),
            ),
        );
        assert!(!s.docs.is_empty());
        assert!(s.active < s.docs.len());
    }
    // The first file used the blank tab, the other 499 got their own.
    assert_eq!(s.docs.len(), 500);
    assert_eq!(s.active, 499);
}

#[test]
fn million_line_paste_round_trips() {
    let mut s = State::default();
    let huge: String = "x\n".repeat(1_000_000); // ~2 MB, 1M newlines
    update(&mut s, Message::Edited(huge.clone()));
    assert!(s.active_doc().dirty());

    let id = s.active_doc().id;
    let fx = update(
        &mut s,
        Message::SavePathChosen {
            id,
            path: PathBuf::from("/tmp/huge.txt"),
        },
    );
    match fx.first() {
        Some(Effect::WriteFile { content, .. }) => {
            assert_eq!(content.len(), huge.len());
            assert_eq!(content.matches('\n').count(), 1_000_000);
        }
        other => panic!("expected WriteFile, got {other:?}"),
    }
}

#[test]
fn million_line_paste_is_a_single_undo_step() {
    // The undo history keeps the whole paste as one edit, not one for each line. So
    // one undo must take it away and one redo must bring it back.
    let mut s = State::default();
    let huge: String = "x\n".repeat(1_000_000);
    update(&mut s, Message::Edited(huge.clone()));
    assert_eq!(s.active_doc().content().len(), huge.len());

    update(&mut s, Message::Undo);
    assert_eq!(
        s.active_doc().content(),
        "",
        "one undo removes the whole paste"
    );
    assert!(!s.active_doc().dirty());

    update(&mut s, Message::Redo);
    assert_eq!(s.active_doc().content(), huge, "one redo restores it");
    assert!(s.active_doc().dirty());
}

#[test]
fn huge_single_line_edit_then_undo() {
    // One line of 5 MB: change it, then undo, without a panic. The replacement does
    // not join the undo step of the paste, so there are two steps.
    let mut s = State::default();
    let base: String = "a".repeat(5_000_000);
    update(&mut s, Message::Edited(base.clone()));
    let mut edited = base.clone();
    edited.replace_range(0..1, "B"); // replaces the first character, does not insert one
    update(&mut s, Message::Edited(edited.clone()));
    assert_eq!(s.active_doc().content(), edited);

    update(&mut s, Message::Undo);
    assert_eq!(s.active_doc().content(), base);
    update(&mut s, Message::Undo);
    assert_eq!(s.active_doc().content(), "");
}

#[test]
fn edit_storm_then_full_undo_walks_back_consistently() {
    // Thousands of lines are added, each as its own undo step, and then all of them
    // are undone. The text must stay right and nothing may panic, although the
    // history only keeps a limited number of steps.
    let mut s = State::default();
    let mut content = String::new();
    for i in 0..3000 {
        content = format!("{content}line{i}\n");
        update(&mut s, Message::Edited(content.clone()));
        assert_eq!(s.active_doc().content(), content);
    }
    // Undo far more often than there are steps in the history. No step may panic.
    for _ in 0..4000 {
        update(&mut s, Message::Undo);
    }
    // The history keeps 500 steps (ADR-0124), so undo does not get back to the empty
    // text. A redo must still continue from the text that is left.
    let remaining = s.active_doc().content().to_string();
    assert!(remaining.ends_with("\nline2499\n"));
    update(&mut s, Message::Redo);
    assert_eq!(s.active_doc().content(), remaining + "line2500\n");
}

#[test]
fn closing_tabs_over_and_over_always_leaves_one() {
    let mut s = State::default();
    for _ in 0..1000 {
        update(&mut s, Message::NewTab);
    }
    // Close the first tab far more often than there are tabs. There must always be
    // at least one document, and `active` must stay inside the list.
    for _ in 0..5000 {
        let first = s.docs[0].id;
        update(&mut s, Message::TabClosed(first));
        assert!(!s.docs.is_empty());
        assert!(s.active < s.docs.len());
    }
    assert_eq!(s.docs.len(), 1);
}

#[test]
fn rapid_tab_switch_storm_stays_consistent() {
    // Open many different tabs, then jump between them tens of thousands of times.
    // `active` must stay in range, and each tab must keep the text it was loaded
    // with (#31).
    let mut s = State::default();
    for i in 0..200 {
        update(
            &mut s,
            file_loaded(format!("/tmp/tab{i}.txt"), format!("content {i}\n")),
        );
    }
    assert_eq!(s.docs.len(), 200);
    let mut idx = 0usize;
    for step in 0..50_000 {
        idx = (idx * 7 + step) % s.docs.len();
        update(&mut s, Message::TabSelected(idx));
        assert_eq!(s.active, idx);
        assert!(s.active < s.docs.len());
    }
    for (i, doc) in s.docs.iter().enumerate() {
        assert_eq!(doc.content(), format!("content {i}\n"));
    }
}

#[test]
fn closing_thousands_of_unsaved_tabs_asks_for_each_and_leaves_one() {
    // Every tab is unsaved, so each one must ask before it closes, and is then
    // closed with "Don't Save". Closing goes on long after the last tab, and that
    // must do no harm (#31).
    let mut s = State::default();
    for _ in 0..2000 {
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("dirty".into())); // the new tab is unsaved now
    }
    assert_eq!(s.docs.len(), 2001); // 2000 new + the original blank
    for _ in 0..5000 {
        let id = s.active_doc().id;
        let dirty = s.active_doc().dirty();
        let fx = update(&mut s, Message::TabClosed(id));
        if dirty {
            assert!(
                matches!(fx.first(), Some(Effect::ConfirmClose { .. })),
                "a dirty tab must ask before closing"
            );
            update(&mut s, Message::TabCloseDiscard(id));
        }
        assert!(!s.docs.is_empty());
        assert!(s.active < s.docs.len());
    }
    assert_eq!(s.docs.len(), 1);
}

#[test]
fn quitting_with_thousands_of_dirty_tabs_confirms_with_the_full_count() {
    // With thousands of unsaved tabs, quitting asks one question that counts all of
    // them, and not one for each tab. "Discard all" then quits in one step (#69).
    let mut s = State::default();
    for _ in 0..3000 {
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("dirty".into())); // the new tab is unsaved now
    }
    // 3000 new unsaved tabs and the first blank one, which is clean.
    assert_eq!(s.docs.len(), 3001);
    let fx = update(&mut s, Message::QuitRequested);
    assert_eq!(fx, [Effect::ConfirmQuit], "one question and nothing else");
    assert_eq!(s.docs.len(), 3001, "the prompt changes nothing");
    // The user discards everything: one `Quit` and nothing else.
    let counted = s.unsaved();
    assert_eq!(counted.len(), 3000);
    let discard_all = Message::QuitDiscardAll { counted };
    assert_eq!(update(&mut s, discard_all), vec![Effect::Quit]);
}

#[test]
fn save_all_quit_across_many_tabs_exits_exactly_once() {
    // "Save all" writes every unsaved tab, and the app quits after the very last
    // write, not earlier and not twice (#69).
    let n = 1000;
    let mut s = State::default();
    for i in 0..n {
        update(
            &mut s,
            file_loaded(format!("/tmp/q{i}.txt"), format!("base {i}\n")),
        );
        update(&mut s, Message::Edited(format!("edit {i}"))); // the active tab is unsaved now
    }
    assert_eq!(s.docs.len(), n);

    // One write for each unsaved tab, and no `Quit` yet.
    let fx = update(&mut s, Message::QuitSaveAll);
    assert_eq!(fx.len(), n);
    assert!(fx.iter().all(|e| matches!(e, Effect::WriteFile { .. })));
    assert!(!fx.iter().any(|e| matches!(e, Effect::Quit)));

    // All writes but the last are done. The app must not quit during that.
    let mut done: Vec<_> = fx.into_iter().map(write_done).collect();
    let last = done.pop().unwrap();
    for message in done {
        let step = update(&mut s, message);
        assert!(
            !step.iter().any(|e| matches!(e, Effect::Quit)),
            "must not exit while saves are still outstanding"
        );
    }
    // The last write empties the list, and there is one `Quit`.
    let last = update(&mut s, last);
    assert_eq!(
        last.iter().filter(|e| matches!(e, Effect::Quit)).count(),
        1,
        "the app quits once, when the last save is done"
    );
}

#[test]
fn many_large_tabs_keep_their_text_until_they_are_closed() {
    // Many large tabs, standing in for a test of the memory they use: open a few
    // hundred, check that every text is still whole, then close them all and check
    // that only one tab is left in the list (#31).
    let mut s = State::default();
    let big = "lorem ipsum dolor sit amet\n".repeat(2000); // ~54 KB per tab
    for i in 0..250 {
        update(&mut s, file_loaded(format!("/tmp/big{i}.txt"), big.clone()));
    }
    assert_eq!(s.docs.len(), 250);
    for doc in &s.docs {
        assert_eq!(doc.content().len(), big.len());
    }
    // Freshly loaded tabs are clean, so each one closes without a question.
    for _ in 0..250 {
        let first = s.docs[0].id;
        update(&mut s, Message::TabClosed(first));
        assert!(!s.docs.is_empty());
    }
    assert_eq!(s.docs.len(), 1);
    assert!(s.active_doc().content().is_empty(), "ends on a fresh blank");
}

// ---- Find, replace and go to line: extreme cases (#33) ----

#[test]
fn catastrophic_regex_pattern_stays_linear() {
    // `(a+)+$` is the best-known pattern that takes exponential time. An engine
    // that backtracks practically never finishes on a long run of 'a' that does not
    // end the line. The `regex` crate works without backtracking, and all of this takes
    // about 3 ms (debug build). A search that starts anew at each letter takes 15 s, and
    // an engine that gives up after some steps misses the match in the last text.
    let started = Instant::now();
    let m = Matcher::new(r"(a+)+$", regex_opts()).expect("compiles");
    let evil = format!("{}!", "a".repeat(100_000)); // the '!' defeats the `$`
    assert_eq!(m.matches(&evil).count(), 0);
    // Another well-known one.
    let m2 = Matcher::new(r"(x+x+)+y", regex_opts()).expect("compiles");
    let run = "x".repeat(100_000);
    assert_eq!(m2.matches(&run).count(), 0);
    assert_eq!(m2.matches(&format!("{run}y")).count(), 1);
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(2), "it took {elapsed:?}");
}

#[test]
fn a_long_run_of_lf_cr_is_read_only_once() {
    // Each `\n\r` has a place inside it that `^` matches, and whether it is left out
    // depends on where the run of `\n` and `\r` began. Looking there anew for each one
    // takes 1,600,000,000 steps. All are left out, so the start and the end stay.
    let started = Instant::now();
    let m = Matcher::new("^", regex_opts()).expect("compiles");
    let text = "\n\r".repeat(40_000);
    assert_eq!(m.count_and_ordinal(&text, None), (2, 0));
    let (out, n) = m.replace_all(&text, "x", &mut (0, 0));
    assert_eq!((n, out.len()), (2, text.len() + 2));
    let next = m.find_from(&text, 1).expect("the end");
    assert_eq!(next.start, text.len());
    // Between two `\r\n` nothing is left out, but each place is looked at too.
    let text = "\r\n".repeat(40_000);
    assert_eq!(m.count_and_ordinal(&text, None), (40_001, 0));
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(5), "it took {elapsed:?}");
}

#[test]
fn replace_all_in_a_huge_document_is_undone_in_one_step() {
    let mut s = State::default();
    let huge = "foo bar\n".repeat(500_000); // 4 MB, half a million matches
    update(&mut s, Message::Edited(huge));
    update(&mut s, Message::FindOpened);
    update(&mut s, Message::FindQueryChanged("foo".into()));
    assert_eq!(s.find.count, 500_000);
    update(&mut s, Message::ReplaceTextChanged("qux".into()));
    update(&mut s, Message::ReplaceAll { selection: (0, 0) });
    assert_eq!(s.find.count, 0);
    assert!(s.active_doc().content().starts_with("qux bar\n"));
    // The whole replace-all is one undo step.
    update(&mut s, Message::Undo);
    assert!(s.active_doc().content().starts_with("foo bar\n"));
}

#[test]
fn search_a_million_line_document() {
    let mut s = State::default();
    update(&mut s, Message::Edited("needle\n".repeat(1_000_000)));
    update(&mut s, Message::FindOpened);
    update(&mut s, Message::FindQueryChanged("needle".into()));
    assert_eq!(s.find.count, 1_000_000);
    update(&mut s, Message::FindNext { selection: (0, 6) });
    let hit = s.find.current.expect("a match");
    assert!(hit.end <= s.active_doc().content().len());
}

#[test]
fn find_in_a_single_enormous_line() {
    // One line of 2 MB without a newline: finds mistakes in how lines are handled
    // in large texts, and shows that go to line stays inside the text when there is
    // only one line.
    let line = "ab".repeat(1_000_000);
    let m = Matcher::new("ab", SearchOptions::default()).expect("compiles");
    assert_eq!(m.matches(&line).count(), 1_000_000);
    assert_eq!(goto_line_offset(&line, 5), 0);
    // The last match ends where the text ends.
    let last = m.matches(&line).last().expect("a match");
    assert_eq!(last.end, line.len());
}

#[test]
fn thousands_of_find_next_calls_stay_in_bounds() {
    let mut s = State::default();
    update(&mut s, Message::Edited("x.x.x.x.x".into()));
    update(&mut s, Message::FindOpened);
    update(&mut s, Message::FindQueryChanged("x".into()));
    let mut selection = (0, 0);
    for _ in 0..10_000 {
        update(&mut s, Message::FindNext { selection });
        let hit = s.find.current.expect("always on a match");
        selection = (hit.start, hit.end);
        assert!(hit.end <= s.active_doc().content().len());
    }
}

#[test]
fn go_to_line_never_leaves_the_buffer_on_a_huge_document() {
    let content = "line\n".repeat(200_000);
    // A number far past the end gives the start of the last line. The result is
    // always inside the text and at a character boundary.
    for line in [0, 1, 100_000, 200_000, 5_000_000] {
        let off = goto_line_offset(&content, line);
        assert!(off <= content.len());
        assert!(content.is_char_boundary(off));
    }
    // One known position: line 3 starts after two times "line\n".
    assert_eq!(goto_line_offset(&content, 3), 10);
    // `line_col_of` turns that offset back into line 2, column 0 (both counted from
    // 0).
    assert_eq!(find::line_col_of(&content, 10), (2, 0));
}

#[test]
fn status_on_a_huge_single_line_stays_correct() {
    // One line of a million characters. With the caret at its end, the column is
    // the length + 1, and with the whole line selected, every character is counted.
    let mut s = State::default();
    let huge = "x".repeat(1_000_000);
    update(&mut s, file_loaded("/tmp/big.txt", huge.clone()));
    let doc = s.active_doc();
    let end = doc.content().len();
    let st = status(doc, end, None);
    assert_eq!(st.line, 1);
    assert_eq!(st.column, 1_000_001);
    assert_eq!(st.chars, 1_000_000);
    assert_eq!(st.lines, 1);
    assert_eq!(st.selection, 0);
    // With the whole line selected, all million characters are counted.
    assert_eq!(status(doc, end, Some((0, end))).selection, 1_000_000);
}

#[test]
fn status_on_a_million_line_document_stays_correct() {
    // A million lines "a\n". After the last newline there is one more, empty line,
    // so the caret at the end of the text is in line 1,000,001, column 1.
    let mut s = State::default();
    let content = "a\n".repeat(1_000_000);
    update(&mut s, file_loaded("/tmp/lines.txt", content));
    let doc = s.active_doc();
    let st = status(doc, doc.content().len(), None);
    assert_eq!(st.lines, 1_000_001);
    assert_eq!(st.line, 1_000_001);
    assert_eq!(st.column, 1);
    assert_eq!(st.chars, 2_000_000);
}

#[test]
fn rapid_zoom_storm_leaves_editing_intact() {
    // Zoom (#35): tens of thousands of steps in, out and reset must not touch the text or
    // its undo history, because zooming is a setting of the app and not an edit.
    let mut s = State::default();
    update(&mut s, Message::Edited("hello".into()));
    let before = s.active_doc().content().to_string();

    for i in 0..50_000 {
        let msg = match i % 3 {
            0 => Message::ZoomIn,
            1 => Message::ZoomOut,
            _ => Message::ZoomReset,
        };
        // All that zooming does is to ask for the new size to be saved (#38). It
        // has no effect on a document.
        let fx = update(&mut s, msg);
        assert!(fx.iter().all(|e| matches!(e, Effect::SavePreferences(_))));
    }

    // The text, its unsaved state and the undo history are as they were.
    assert_eq!(s.active_doc().content(), before);
    assert!(s.active_doc().dirty());
    update(&mut s, Message::Undo);
    assert_eq!(s.active_doc().content(), "");
}

#[test]
fn zooming_far_past_a_limit_stops_at_the_limit() {
    // Go far past each end: the size must stop at the limit, and not jump back,
    // underflow or overflow.
    let mut s = State::default();
    for _ in 0..10_000 {
        update(&mut s, Message::ZoomIn);
    }
    assert_eq!(s.preferences().font_size, State::MAX_FONT_SIZE);
    for _ in 0..10_000 {
        update(&mut s, Message::ZoomOut);
    }
    assert_eq!(s.preferences().font_size, State::MIN_FONT_SIZE);
}

// ---- The remembered counts and the line index (#126) ----

/// A document of 200k lines, loaded with `FileLoaded` like a real file and then
/// made unsaved by one typed character, so that no shortcut for a clean document
/// applies.
fn two_hundred_thousand_lines() -> State {
    let mut s = State::default();
    let content = "lorem ipsum dolor sit amet\n".repeat(200_000);
    update(&mut s, file_loaded("/tmp/big.txt", content.clone()));
    update(&mut s, Message::Edited(format!("{content}x")));
    assert!(s.active_doc().dirty());
    s
}

#[test]
fn status_and_dirty_on_a_200k_line_document_cost_nothing_per_message() {
    // The shell asks for the status bar's numbers and the unsaved state after every
    // message. They must come from what the document remembers and from its line
    // index. Counting the words in each `status()` costs about 50 ms at this size in a
    // release build, and far more in a debug build. Counting the characters costs only
    // about 0.4 ms, so there are a hundred thousand calls: that takes 43 s.
    //
    // Comparing the text with the saved one in each `dirty()` would take 73 s. The two
    // texts have the same length and differ only in the last letter, because otherwise
    // the comparison would end early.
    //
    // As it is, all calls together take well under a second, even in a debug build, so the
    // limit is wide (ADR-0158).
    let mut s = two_hundred_thousand_lines();
    let text = s.active_doc().content().strip_suffix("t\nx").unwrap();
    let text = format!("{text}x\n");
    update(&mut s, Message::Edited(text));
    let doc = s.active_doc();
    let lines = doc.line_count();
    assert_eq!(lines, 200_001);

    let started = Instant::now();
    let mut checksum = 0usize;
    let mut unsaved = 0;
    for call in 0..100_000usize {
        // Move the caret through the whole document, so that the search in the line
        // index ends at many different places.
        let caret = doc.offset_at((call * 7919) % lines, call % 30);
        let st = status(doc, caret, None);
        checksum += st.chars + st.words + st.lines + st.line + st.column;
        unsaved += usize::from(std::hint::black_box(doc).dirty());
        // Looked at after each call, because all of them could take hours.
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "only {call} of 100_000 calls in 5 s: status() or dirty() reads the whole text again \
             (#126)"
        );
    }
    assert!(checksum > 0);
    assert_eq!(unsaved, 100_000);

    // The remembered numbers are the right ones.
    let text = doc.content();
    let st = status(doc, text.len(), None);
    assert_eq!(st.chars, text.chars().count());
    assert_eq!(st.words, 200_000 * 5); // five per line
    assert_eq!(st.lines, 200_001);
    assert_eq!((st.line, st.column), (200_001, 1)); // the empty line at the end
    // And the line index gives the same positions as the simple functions that go
    // through the text.
    for line in [0, 1, 99_999, 200_000, 999_999] {
        assert_eq!(doc.line_start(line), goto_line_offset(text, line + 1));
        assert_eq!(doc.offset_at(line, 7), find::offset_at(text, line, 7));
    }
    for offset in [0, 27, text.len() / 2, text.len(), usize::MAX] {
        assert_eq!(doc.line_col_of(offset), find::line_col_of(text, offset));
    }
}

#[test]
fn the_cr_flag_on_a_200k_line_document_costs_nothing_per_message() {
    // Before every conversion of a position, several times per message, the shell
    // reads `has_cr` to choose between the line index and a walk over the editor's
    // lines (#153). It is a remembered number, so a hundred thousand reads take
    // microseconds. Searching the text for a `\r` takes about 0.4 ms at this size,
    // and 37 s for all of them (measured).
    let mut s = two_hundred_thousand_lines();
    let started = Instant::now();
    let with_cr = (0..100_000)
        .filter(|_| std::hint::black_box(s.active_doc()).has_cr())
        .count();
    let elapsed = started.elapsed();
    assert_eq!(with_cr, 0);
    assert!(
        elapsed < Duration::from_secs(2),
        "100_000 has_cr() calls took {elapsed:?}: a scan of the document is back (#153)"
    );
    // A `\r` at the very end, far away from every line that was edited before, is
    // noticed.
    let content = format!("{}\r", s.active_doc().content());
    update(&mut s, Message::Edited(content));
    assert!(s.active_doc().has_cr());
}

#[test]
fn typing_into_a_200k_line_document_keeps_the_cached_totals_exact() {
    // For each typed character, the document must update its counts from the changed
    // part alone (#126), and they must stay right while the typing goes on in the
    // middle, where the start of every later line has to move. Characters and lines are
    // counted again after each step, which is cheap. The words are slow to count, so
    // they are only checked at the end.
    let mut s = two_hundred_thousand_lines();
    let mut caret = s.active_doc().line_start(100_000); // a byte offset
    let mut text = s.active_doc().content().to_string();
    for ch in "don't 你好 😀\n".chars().cycle().take(120) {
        text.insert(caret, ch);
        let (range, typed) = (caret..caret, ch.to_string());
        update(&mut s, Message::PartEdited { range, text: typed });
        caret += ch.len_utf8();
        let doc = s.active_doc();
        assert_eq!(doc.content(), text);
        assert_eq!(doc.char_count(), text.chars().count());
        assert_eq!(doc.line_count(), find::line_count(&text));
        assert_eq!(
            doc.line_start(100_001),
            find::goto_line_offset(&text, 100_002)
        );
    }
    let doc = s.active_doc();
    assert_eq!(
        doc.word_count(),
        unicode_segmentation::UnicodeSegmentation::unicode_words(text.as_str()).count()
    );
    // Undo all the typing: the counts are those of the loaded text again.
    for _ in 0..200 {
        update(&mut s, Message::Undo);
    }
    let doc = s.active_doc();
    assert!(!doc.dirty());
    assert_eq!(doc.line_count(), 200_001);
    assert_eq!(doc.word_count(), 200_000 * 5);
}

#[test]
fn typing_at_the_end_of_a_200k_line_document_reads_only_its_line() {
    // The shell hands over the lines around an edit (ADR-0299), and the core must not go
    // through the 5.4 MB before them. Already a copy of the text for each edit would take over
    // half a minute, even in a release build.
    let mut s = two_hundred_thousand_lines();
    let end = s.active_doc().content().len();
    let started = Instant::now();
    let mut line = "";
    for i in 0..100_001 {
        // Never back to the length of the saved text, or the two would be compared.
        let new = if i % 2 == 0 { "a" } else { "ab" };
        let range = end..end + line.len();
        let text = new.into();
        update(&mut s, Message::PartEdited { range, text });
        line = new;
        // Looked at after each edit, because all of them could take minutes.
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "{i} edits took {elapsed:?}: each one goes through the whole text"
        );
    }
    assert_eq!(&s.active_doc().content()[end..], "a");
}

#[test]
fn typing_with_the_find_bar_open_searches_only_the_touched_line() {
    // The number of matches in the find bar follows from the lines that an edit touches
    // (ADR-0305). A search of the whole text takes 19.6 ms at 12 MB in a release build, and
    // about 0.4 s in a debug build.
    for (query, regex) in [("lorem", false), (r"lor\w+", true)] {
        let mut s = two_hundred_thousand_lines();
        update(&mut s, Message::FindOpened);
        if regex {
            update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        }
        update(&mut s, Message::FindQueryChanged(query.into()));
        let keys = 50;
        // Undo takes back all of the typing at once, and Redo brings it back.
        let undo_and_redo = (0..keys).flat_map(|_| [(Message::Undo, 0), (Message::Redo, keys)]);
        // After each key comes Delete at the end of the text, which changes nothing.
        let typing = (1..=keys).flat_map(|key| {
            let end = 5_400_001 + (key - 1) * 6;
            let edits = [(end, "lorem "), (end + 6, "")];
            edits.map(|(end, text)| {
                let (range, text) = (end..end, text.into());
                (Message::PartEdited { range, text }, key)
            })
        });
        let started = Instant::now();
        for (step, (message, more)) in typing.chain(undo_and_redo).enumerate() {
            update(&mut s, message);
            assert_eq!(s.find.count, 200_000 + more, "{query}, step {step}");
            // Looked at after each step, because all of them could take a minute.
            let elapsed = started.elapsed();
            assert!(
                elapsed < Duration::from_secs(5),
                "{query}, {step} steps took {elapsed:?}: each one searches the whole text (#701)"
            );
        }
    }
}

#[test]
fn an_edit_in_a_very_long_line_counts_only_the_words_around_it() {
    // Undo and redo of one letter at the end of a single line of 5.4 MB. Only the word it
    // is in is counted again (ADR-0306). Counting all words of the line took 72 ms for each
    // key at 12 MB in a release build, and far more in a debug build.
    let mut s = State::default();
    let line = "lorem ipsum dolor sit amet ".repeat(200_000);
    update(&mut s, file_loaded("/tmp/line.txt", line.clone()));
    // Neither text is as long as the saved one, so the two are never compared with it. A
    // deletion does not join the typing before it, so it is a step of its own.
    update(&mut s, Message::Edited(format!("{line}xy")));
    update(&mut s, Message::Edited(format!("{line}x")));
    let started = Instant::now();
    for step in 0..1_000 {
        update(&mut s, Message::Undo);
        update(&mut s, Message::Redo);
        assert_eq!(s.active_doc().word_count(), 200_000 * 5 + 1);
        // Looked at after each step, because all of them could take many minutes.
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "{step} steps took {elapsed:?}: the words of the whole line are counted (#703)"
        );
    }
}

#[test]
fn undo_and_redo_between_unsaved_states_copy_nothing() {
    // Undo and redo change the text in place. When one of them leaves the saved
    // state, the old text is copied once, to be kept as the saved text (#140).
    // Between two unsaved states that copy exists already, and nothing may be
    // copied. A copy that is made and thrown away again would not change any
    // result, but it costs about 120 µs per step here (5.4 MB, debug build), and
    // the step itself only about 3 µs. The limit is a multiple of the time for one
    // copy on the same machine, taken before and after the steps, of which the
    // slower one counts (ADR-0158).
    let mut s = two_hundred_thousand_lines(); // the loaded text plus "x": unsaved
    let unsaved = s.active_doc().content().to_string();
    // A newline never joins the step of the typing before it, so this is a
    // separate undo step.
    update(&mut s, Message::Edited(format!("{unsaved}\n")));

    let time_a_clone = |s: &State| {
        let started = Instant::now();
        for _ in 0..100 {
            std::hint::black_box(s.active_doc().content().to_string());
        }
        started.elapsed() / 100
    };
    let clone_before = time_a_clone(&s);

    let steps = 10_000u32;
    let started = Instant::now();
    for _ in 0..steps / 2 {
        update(&mut s, Message::Undo);
        update(&mut s, Message::Redo);
    }
    let elapsed = started.elapsed();
    let clone = clone_before.max(time_a_clone(&s));
    assert!(
        elapsed < clone * steps / 4,
        "{steps} undo/redo steps between unsaved states took {elapsed:?}, against {clone:?} \
         for one clone of the text: a step copies the document (#140)"
    );

    // The steps really did go back and forth between the two edits.
    update(&mut s, Message::Undo);
    let doc = s.active_doc();
    assert_eq!(doc.content(), unsaved);
    assert!(doc.dirty());
}

#[test]
fn typing_at_the_top_of_a_200k_line_document_diffs_at_memory_speed() {
    // `diff` finds a change by comparing both texts from each end. They can be whole
    // documents, for example after a paste over everything. If the change is at the
    // very top, nothing is equal at the start, so the comparison from the end goes
    // through the whole document. Only that may be inside the timed part: no new
    // `String` and no moving of line starts (ADR-0158).
    //
    // With 5.4 MB in a debug build, that takes about 0.3 ms in blocks (ADR-0125), as
    // long as a plain comparison of the two texts. Byte by byte it takes 25 times as
    // long, and character by character 300 times. Other programs on the machine can
    // interrupt any of the rounds, so the fastest one of each kind counts. The limit of 5
    // times is made for a debug build, as CI runs it: in a release build a byte by byte
    // search is only about 5 times as slow, so it can pass there.
    let text = "lorem ipsum dolor sit amet\n".repeat(200_000);
    let next = format!("x{text}");
    let (mut diffing, mut comparing) = (Duration::MAX, Duration::MAX);
    for i in 0..100u32 {
        let started = Instant::now();
        let edit = if i % 2 == 0 {
            notepad_core::diff(&text, &next)
        } else {
            notepad_core::diff(&next, &text)
        }
        .expect("the buffers differ");
        diffing = diffing.min(started.elapsed());
        assert_eq!(edit.at, 0, "the change is the single char at the top");
        assert_eq!(edit.removed.len() + edit.inserted.len(), 1);

        let started = Instant::now();
        assert!(std::hint::black_box(&next)[1..] == text);
        comparing = comparing.min(started.elapsed());
    }
    assert!(
        diffing < comparing * 5,
        "a diff of the whole document took {diffing:?}, against {comparing:?} for a plain \
         comparison: `diff` is scanning byte by byte again (#126)"
    );
}

#[test]
fn typing_at_the_top_of_a_200k_line_document_records_single_char_edits() {
    // The same typing through the real `update()`, where each character arrives as
    // the whole new text. The text and all counts must be right afterwards (#126), and
    // each step must hold only the character that was typed.
    let mut s = two_hundred_thousand_lines();
    let baseline_chars = s.active_doc().char_count();
    for i in 0..200u8 {
        let text = s.active_doc().content();
        let mut next = String::with_capacity(text.len() + 1);
        next.push(char::from(b'a' + i % 26));
        next.push_str(text);
        update(&mut s, Message::Edited(next));
    }

    // Every edit has arrived, and the counts are right.
    let doc = s.active_doc();
    let typed: String = (0..200u8)
        .rev()
        .map(|i| char::from(b'a' + i % 26))
        .collect();
    assert!(doc.content().starts_with(&typed));
    assert_eq!(doc.char_count(), baseline_chars + 200);
    assert_eq!(doc.line_count(), 200_001);
    assert_eq!(
        doc.word_count(),
        200_000 * 5 + 1,
        "the letters joined the first word"
    );
    assert_eq!(doc.content().len(), 5_400_001 + 200);

    // Undo takes back one character at a time, the last one first.
    let id = doc.id;
    for typed in typed.chars() {
        let edit = Edit {
            at: 0,
            removed: typed.to_string(),
            inserted: String::new(),
        };
        let effects = update(&mut s, Message::Undo);
        assert!(effects.contains(&Effect::ApplyEdit { id, edit }));
    }
}

// ---- The encoding after Reload (#386) ----

#[test]
fn a_reload_that_keeps_the_encoding_does_not_guess_it() {
    // A guess that is thrown away would not change any result, but it takes 20 to 50
    // times as long as reading the text (228 KB, debug build, all of which the guess looks
    // at). The limit is a part of the time for the guess on the same machine (ADR-0247).
    let encoding = FileEncoding::from_label("Windows-1252").unwrap();
    let bytes = b"Die Pr\xfcfung l\xe4uft.\n".repeat(12_000);
    let time = |decode: Decode| {
        let bytes = bytes.clone();
        let started = Instant::now();
        let (_, read_as, _) = decode.decode(bytes).unwrap();
        assert_eq!(read_as, encoding);
        started.elapsed()
    };
    let guessed = time(Decode::Detect);
    // The fastest of three, so that a short pause of the machine does not count.
    let kept = [(); 3].map(|()| time(Decode::Keep(encoding)));
    let kept = kept.into_iter().min().unwrap();
    assert!(
        kept < guessed / 4,
        "keeping the encoding took {kept:?}, guessing it {guessed:?}: `Reload` guesses again (#386)"
    );
}

// ---- Guessing the encoding of a large file (#377) ----

#[test]
fn the_guess_for_a_large_file_looks_only_at_its_first_part() {
    // The guess takes 20 to 50 times as long as reading the text (debug build). It is made
    // from 1 MB, so for 8 MB it takes 5 to 7 times as long as for the 256 KB. Made from all of
    // them, it would take 18 times as long or more (ADR-0259).
    let encoding = FileEncoding::from_label("Windows-1252").unwrap();
    let time = |bytes: &[u8]| {
        let bytes = bytes.to_vec();
        let started = Instant::now();
        assert_eq!(Decode::Detect.decode(bytes).unwrap().1, encoding);
        started.elapsed()
    };
    // Some old files have `\r` as line ends.
    let small = b"Gr\xfc\xdfe f\xfcr \xc4nne.\r".repeat(16_000);
    let accents = small.repeat(32);
    // With one accent, there is never enough to stop, but words of ASCII are left out. Looking
    // for them takes about as long as the 256 KB, and guessing from them 8 to 11 times
    // as long.
    let ascii = [&b"caf\xe9\n"[..], &b"It is being checked\n".repeat(416_000)].concat();
    for (what, bytes, limit) in [("accents", accents, 12), ("ASCII", ascii, 3)] {
        // The two are timed in turns, and one turn of three within the limit is enough. So neither
        // a short pause nor other programs that start in the middle make this fail (#593).
        let turns = [(); 3].map(|()| (time(&small), time(&bytes)));
        assert!(
            turns.iter().any(|(small, large)| *large < limit * *small),
            "8 MB of {what} took {limit} times as long as 256 KB with accents, or longer, in each turn \
             (256 KB, 8 MB): {turns:?}. All of it is guessed from (#377)"
        );
    }
}

// ---- Bracket matching (#41) ----

/// Give the active tab the language Rust. In Plain Text, brackets are not marked (ADR-0289).
fn as_rust(mut s: State) -> State {
    update(&mut s, Message::SetLanguage(Some("Rust".into())));
    s
}

/// A tab with `text`, whose language is Rust.
fn rust_tab(text: String) -> State {
    let mut s = as_rust(State::default());
    update(&mut s, Message::Edited(text));
    s
}

/// The bracket pair beside `caret` in the active tab.
fn pair(s: &State, caret: usize) -> Option<(usize, usize)> {
    let pair = s.active_doc().bracket_pair(caret);
    pair.map(|m| (m.here, m.partner))
}

#[test]
fn deeply_nested_brackets_match_without_stack_overflow() {
    // 100k pairs inside each other. The search goes through them in a loop. If it
    // called itself for each one, the stack would overflow here.
    let n = 100_000;
    let s = rust_tab(format!("{}{}", "(".repeat(n), ")".repeat(n)));
    assert!(s.active_doc().lone_brackets().is_empty());
    // The outermost '(' belongs to the very last ')'.
    assert_eq!(pair(&s, 0), Some((0, 2 * n - 1)));
    // The innermost pair is in the middle.
    assert_eq!(pair(&s, n), Some((n - 1, n)));
}

#[test]
fn a_storm_of_brackets_without_a_partner_is_searched_once() {
    // 50,000 opening brackets of two kinds, and as many closing ones of the third. For
    // each closing one, all the open ones before it could be searched for its kind. That
    // would be 2,500,000,000 steps, and one pass takes about a millisecond.
    let n = 50_000;
    let text = format!("{}{}", "([".repeat(n / 2), "}".repeat(n));
    let started = Instant::now();
    let s = rust_tab(text);
    let elapsed = started.elapsed();
    let lone = s.active_doc().lone_brackets();
    assert!(lone.iter().copied().eq(0..2 * n), "none has a partner");
    assert!(elapsed < Duration::from_secs(5), "it took {elapsed:?}");
}

#[test]
fn a_bracket_is_looked_up_among_many_without_a_partner() {
    // The caret goes past 400,000 brackets, and all of them are on the list. Each is looked up
    // there. Going through the list would be 200,000 steps for each on average.
    let n = 400_000;
    let s = rust_tab("(".repeat(n));
    let started = Instant::now();
    for caret in 0..=n {
        assert_eq!(pair(&s, caret), None);
        // Looked at after each caret, because all of them could take minutes.
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "{caret} carets took {elapsed:?}"
        );
    }
}

#[test]
fn a_partner_is_found_behind_many_brackets_that_have_none() {
    // The shell looks for the partner after each message. The list is walked along with the
    // text, so in a debug build these brackets take about 2.4 times as long as letters. Looking
    // up each of them in the list takes 11 times as long.
    let n = 1_000_000;
    let time = |between: &str| {
        let s = rust_tab(format!("({})", between.repeat(n)));
        let (first, last) = (0, n + 1);
        let runs = (0..5).map(|_| {
            let started = Instant::now();
            for (here, partner) in [(first, last), (last, first)] {
                assert_eq!(pair(&s, here + 1), Some((here, partner)));
            }
            started.elapsed()
        });
        runs.min().unwrap()
    };
    let (letters, brackets) = (time("x"), time("["));
    assert!(
        brackets < letters * 5,
        "{brackets:?}, and {letters:?} for letters"
    );
}

#[test]
fn the_brackets_without_a_partner_cost_nothing_per_message() {
    // The shell asks after every message, and draws them in every frame. The document
    // remembers them (#658, ADR-0289). Going through this text takes about 1 ms in a
    // release build, so 100,000 times would take minutes, and so would looking for the
    // partner of the '(' at the top, which has none.
    let mut s = as_rust(two_hundred_thousand_lines());
    let text = format!("({}", s.active_doc().content());
    update(&mut s, Message::Edited(text));
    let doc = s.active_doc();
    let started = Instant::now();
    for call in 0..100_000 {
        let doc = std::hint::black_box(doc);
        assert_eq!(doc.lone_brackets(), [0]);
        assert_eq!(doc.bracket_pair(1), None);
        // Looked at after each call, because all of them could take hours.
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "{call} calls took {elapsed:?}"
        );
    }
}

#[test]
fn an_edit_with_no_bracket_or_whole_pairs_does_not_search_for_brackets() {
    // The list of brackets without a partner is made again only after an edit with one bracket
    // of a pair (#702, ADR-0312). Undo and redo at the very end take a few microseconds,
    // because nothing behind the edit has to move. Searching the text each time would take
    // over two minutes for all of them in a debug build. Each edit has a line break, so that it
    // is a step of its own.
    let mut s = as_rust(two_hundred_thousand_lines());
    let text = format!("{}(", s.active_doc().content());
    let lone = [text.len() - 1];
    for edit in ["\n", "f(a[0]) {}\n"] {
        update(&mut s, Message::Edited(text.clone()));
        update(&mut s, Message::Edited(format!("{text}{edit}")));
        let started = Instant::now();
        for step in 0..1_000 {
            update(&mut s, Message::Undo);
            update(&mut s, Message::Redo);
            assert_eq!(s.active_doc().lone_brackets(), lone);
            // Looked at after each step, because all of them could take many minutes.
            let elapsed = started.elapsed();
            assert!(
                elapsed < Duration::from_secs(5),
                "{step} steps with {edit:?} took {elapsed:?}"
            );
        }
    }
}

#[test]
fn a_far_partner_is_looked_for_once() {
    // The shell asks after every message, also after one that changes neither the caret nor the
    // text, such as a letter for the find bar. Each walk to the partner reads all 5.4 MB here,
    // which takes some milliseconds in a release build. For all calls it would be minutes (#702).
    let text = "lorem ipsum dolor sit amet\n".repeat(200_000);
    let s = rust_tab(format!("({text})"));
    let partner = text.len() + 1;
    let started = Instant::now();
    for call in 0..100_000 {
        assert_eq!(pair(std::hint::black_box(&s), 1), Some((0, partner)));
        // Looked at after each call, because all of them could take many minutes.
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "{call} calls took {elapsed:?}"
        );
    }
}

#[test]
fn a_bracket_beside_its_partner_is_found_without_reading_the_whole_line() {
    // The shell looks for the pair after every message, and only the way to the other
    // bracket may cost time (AGENTS.md §4). Here that is one character, in a line of a
    // million. Reading the whole line for each of the 10,000 places took two minutes.
    let text = "()".repeat(500_000);
    let places = (0..text.len()).step_by(97);
    let s = rust_tab(text);
    let started = Instant::now();
    for caret in places {
        // The bracket before the caret counts, or the first one at the very start.
        let here = caret.saturating_sub(1);
        let partner = here ^ 1; // "()" are at 0 and 1, at 2 and 3, …
        assert_eq!(pair(&s, caret), Some((here, partner)));
    }
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(2), "it took {elapsed:?}");
}

/// A tab with `text` and the find bar open, with backreferences, searching for `query`.
fn searching_with_backreferences(text: &str, query: &str) -> State {
    let mut s = State::default();
    update(&mut s, file_loaded("/tmp/slow.txt", text));
    update(&mut s, Message::FindOpened);
    update(
        &mut s,
        Message::FindOptionToggled(FindOption::Backreferences),
    );
    update(&mut s, Message::FindQueryChanged(query.into()));
    s
}

/// The bar says that the search took too long, shows no match, and neither `Next` nor a
/// replacement does anything.
fn assert_gave_up(s: &mut State, text: &str) {
    assert_eq!(s.find.error.as_deref(), Some("The search takes too long"));
    assert_eq!((s.find.count, s.find.ordinal, s.find.current), (0, 0, None));
    update(s, Message::ReplaceTextChanged("X".into()));
    let selection = (0, 0);
    for message in [
        Message::FindNext { selection },
        Message::FindPrev { selection },
        Message::ReplaceNext { selection },
        Message::ReplaceAll { selection },
    ] {
        assert_eq!(update(s, message.clone()), vec![], "{message:?}");
        assert_eq!(s.active_doc().content(), text, "{message:?}");
        assert!(s.find.error.is_some(), "{message:?}");
    }
}

#[test]
fn a_search_with_backreferences_that_backtracks_for_ever_stops() {
    // Each further `a` doubles the ways to read the line. With 60 of them, a search without
    // a limit on its steps does not end (ADR-0355).
    let text = format!("{}b", "a".repeat(60));
    let started = Instant::now();
    let mut s = searching_with_backreferences(&text, r"^(?:(a)\1|aa?)+$");
    assert_gave_up(&mut s, &text);
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(30), "it took {elapsed:?}");
}

#[test]
fn a_search_with_backreferences_for_very_many_slow_matches_stops() {
    // Every `!` is a match, and stays within the steps of one look. But the line before it
    // costs some ten milliseconds, so all of them take minutes (ADR-0355).
    let text = format!("{}!\n", "a".repeat(16)).repeat(2_000);
    let started = Instant::now();
    let mut s = searching_with_backreferences(&text, r"^(?:(a)\1|aa?)+$|!");
    assert_eq!(s.find.error.as_deref(), Some("The search takes too long"));
    assert_eq!(s.find.count, 0);
    update(&mut s, Message::ReplaceTextChanged("X".into()));
    let selection = (0, 0);
    update(&mut s, Message::ReplaceAll { selection });
    assert_eq!(s.active_doc().content(), text);
    // Two searches of two seconds each, with room for a slow computer.
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(30), "it took {elapsed:?}");
}
