//! The bar for find, replace and go to line (#33): how it is drawn, what its messages
//! do, and what can be undone in its fields (#224).
//!
//! Not here: the search and the replacing are in `notepad_core`. The keys that open the
//! bar are in `shortcuts.rs`, and who gets what is typed is in `keyboard.rs`. The `Find`
//! button is in the toolbar. Escape closes the bar in `main.rs`.

use super::{Chrome, Message, Shell, core, theme};
use iced::widget::{Space, TextInput, column, container, row, stack, text_input};
use iced::{Element, Fill, Length, Task};
use notepad_core::FindOption;

/// The field of the find bar that gets the caret when the bar is opened (#128).
/// `Ctrl+F`, `Ctrl+H` and `Ctrl+G` open the same bar and differ only in this
/// (ADR-0164).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FindField {
    /// The search pattern field (`Ctrl+F`, and the toolbar's **Find** button).
    Find,
    /// The replacement field (`Ctrl+H`).
    Replace,
    /// The go-to-line field (`Ctrl+G`).
    GoTo,
}

impl FindField {
    pub(super) const ALL: [FindField; 3] = [FindField::Find, FindField::Replace, FindField::GoTo];

    /// The widget id of this field. [`Shell::find_bar`] puts it on the `text_input`,
    /// and `dispatch` sets the focus with it. Both take it from here, so they cannot
    /// differ.
    pub(super) fn id(self) -> iced::advanced::widget::Id {
        iced::advanced::widget::Id::new(match self {
            FindField::Find => "find-query",
            FindField::Replace => "find-replacement",
            FindField::GoTo => "find-goto",
        })
    }
}

impl Shell {
    /// The current match, if it is still what is selected in the editor.
    fn selected_match(&self) -> Option<core::find::Match> {
        let current = self.core.find.current?;
        let doc = self.core.active_doc();
        self.buffers
            .is_selected(doc, current.start, current.end)
            .then_some(current)
    }

    /// Where a search starts (#231). A match that is still selected is given exactly, also
    /// if it begins or ends inside a `\r\n`, where the caret cannot be.
    fn search_from(&self) -> (usize, usize) {
        self.selected_match()
            .map_or_else(|| self.selection(), |m| (m.start, m.end))
    }

    /// The text that is selected in the editor, if it is within one line.
    fn selected_in_a_line(&self) -> Option<String> {
        self.active_editor()
            .selection()
            .filter(|sel| !sel.is_empty() && !sel.contains('\n'))
    }

    /// Open the find bar. If text within one line is selected, it becomes the search
    /// text (#97 item 1). A selection over several lines, or none, leaves the field as
    /// it is. Opening the bar never moves the caret in the editor (item 2, ADR-0129).
    /// What was typed into the fields before can no longer be undone (#224).
    fn open_find(&mut self) -> Task<Message> {
        self.field_history = Default::default();
        self.replaced = None;
        let msg = match self.selected_in_a_line() {
            Some(sel) => core::Message::FindOpenedWith(sel),
            None => core::Message::FindOpened,
        };
        self.apply_core(msg)
    }

    /// The text in a field of the find bar.
    pub(super) fn field_text(&self, field: FindField) -> &str {
        match field {
            FindField::Find => &self.core.find.query,
            FindField::Replace => &self.core.find.replacement,
            FindField::GoTo => &self.goto_input,
        }
    }

    /// Put `text` into a field of the find bar. A new search text is searched for.
    fn set_field(&mut self, field: FindField, text: String) -> Task<Message> {
        self.replaced = None;
        match field {
            FindField::Find => self.apply_core(core::Message::FindQueryChanged(text)),
            FindField::Replace => self.apply_core(core::Message::ReplaceTextChanged(text)),
            FindField::GoTo => {
                self.goto_input = text;
                Task::none()
            }
        }
    }

    /// The user has changed a field of the find bar to `text`. This can be undone there
    /// (#224).
    pub(super) fn typed_into(&mut self, field: FindField, text: String) -> Task<Message> {
        let old = self.field_text(field).to_owned();
        let history = &mut self.field_history[field as usize];
        if let Some(edit) = history.diff_as_typed(&old, 0..old.len(), &text) {
            history.record(edit);
        }
        self.set_field(field, text)
    }

    /// Replace one match or all, as `message` says, and add the step to
    /// [`Shell::replaced`].
    fn replace(&mut self, message: core::Message) -> Task<Message> {
        let one = matches!(message, core::Message::ReplaceNext { .. });
        let [before, _] = self.core.active_doc().next_steps();
        // `apply_core` clears `replaced`, because the new step is not in it yet.
        let row = self.replaced.clone();
        let task = self.apply_core(message);
        let doc = self.core.active_doc();
        // Without a match there is no new step.
        if let [Some(step), _] = doc.next_steps()
            && before != Some(step)
        {
            let first = row.map_or(step, |(_, steps)| *steps.start());
            self.replaced = Some((doc.id, first..=step));
            // After the last match, what `Replace` has put in stays selected. It is no
            // match, but the user has not selected it (#547).
            if one {
                self.search_selected.insert(doc.id);
            }
        }
        task
    }

    /// Whether the next undo and the next redo in the document are for a replacement in
    /// [`Shell::replaced`].
    pub(super) fn next_is_replacement(&self) -> [bool; 2] {
        let doc = self.core.active_doc();
        doc.next_steps().map(|next| match (&self.replaced, next) {
            (Some((tab, steps)), Some(step)) => *tab == doc.id && steps.contains(&step),
            _ => false,
        })
    }

    /// Undo or redo one step in a field of the find bar (#224). `step` says which. The
    /// caret goes behind what changed, as in the text (ADR-0025).
    pub(super) fn step_in(
        &mut self,
        field: FindField,
        step: fn(&mut core::History) -> Option<core::Edit>,
    ) -> Task<Message> {
        let Some(edit) = step(&mut self.field_history[field as usize]) else {
            return Task::none();
        };
        let mut text = self.field_text(field).to_owned();
        // A step that does not fit must not end the app.
        if text.get(edit.at..edit.at + edit.removed.len()) != Some(&edit.removed) {
            return Task::none();
        }
        edit.apply(&mut text);
        // The field counts what a reader would call characters, and not bytes.
        let caret = text_input::Value::new(&text[..edit.at + edit.inserted.len()]).len();
        Task::batch([
            self.set_field(field, text),
            iced::widget::operation::move_cursor_to(field.id(), caret),
        ])
    }

    /// The toolbar button opens the bar or closes it. When it opens the bar, the
    /// caret goes into the find field, as with Ctrl+F (#128, ADR-0164).
    pub(super) fn toggle_find(&mut self) -> Task<Message> {
        if self.core.find.open {
            self.apply_core(core::Message::FindClosed)
        } else {
            self.dispatch(Message::OpenFind(FindField::Find))
        }
    }

    /// Open the bar if it is not open yet (#39, ADR-0164), and set the focus in
    /// any case (#128). The focus comes *after* the opening, because the field
    /// has to be there first.
    pub(super) fn open_find_at(&mut self, field: FindField) -> Task<Message> {
        let open = if !self.core.find.open {
            self.open_find()
        } else if field != FindField::GoTo
            && let Some(text) = self.selected_in_a_line()
            // The text of a match must not replace a regular expression.
            && !self.search_selected.contains(&self.core.active_doc().id)
        {
            // A step of its own, so that Undo in the field brings the old text back.
            if let Some(edit) = core::diff(self.field_text(FindField::Find), &text) {
                self.field_history[FindField::Find as usize].record_alone(edit);
                self.replaced = None;
            }
            self.apply_core(core::Message::FindOpenedWith(text))
        } else {
            Task::none()
        };
        Task::batch([open, self.dispatch(Message::GoToField(field))])
    }

    /// Select the next match.
    pub(super) fn find_next(&mut self) -> Task<Message> {
        let selection = self.search_from();
        self.apply_core(core::Message::FindNext { selection })
    }

    /// Select the previous match.
    pub(super) fn find_prev(&mut self) -> Task<Message> {
        let selection = self.search_from();
        self.apply_core(core::Message::FindPrev { selection })
    }

    /// The core replaces the text. Its `ApplyEdit` makes the same change in the
    /// buffer (#137). After a single replace, its `RevealRange` then selects the
    /// next match, or the new text if there is none. After replacing all, it
    /// selects what was selected before (#281).
    pub(super) fn replace_one(&mut self) -> Task<Message> {
        let selection = self.search_from();
        self.replace(core::Message::ReplaceNext { selection })
    }

    /// Replace all matches. See [`Shell::replace_one`].
    pub(super) fn replace_all(&mut self) -> Task<Message> {
        let selection = self.selection();
        self.replace(core::Message::ReplaceAll { selection })
    }

    /// Go to the line that is typed in the field.
    pub(super) fn submit_go_to(&mut self) -> Task<Message> {
        match self.goto_input.trim().parse::<usize>() {
            Ok(line) => {
                // In text with a `\r`, only the buffer knows the lines. Otherwise the
                // core finds the line and says where the caret goes (ADR-0223).
                if self.buffers.go_to_line(self.core.active_doc(), line) {
                    Task::none()
                } else {
                    self.apply_core(core::Message::GoToLine(line))
                }
            }
            Err(_) => Task::none(), // not a number: do nothing
        }
    }

    /// The bar for find, replace and go to line, shown while `find.open`. Everything it
    /// shows comes from the core, except the text of the go-to-line field.
    pub(super) fn find_bar(&self) -> Element<'_, Message> {
        let find = &self.core.find;
        let chrome = self.chrome();
        let t = chrome.tokens;

        let readout = if let Some(err) = &find.error {
            format!("\u{26a0} {err}")
        } else if find.query.is_empty() {
            String::new()
        } else if find.count == 0 {
            "No matches".to_string()
        } else if find.ordinal > 0 && self.readouts.on_match {
            format!("{} / {}", find.ordinal, find.count)
        } else {
            format!("{} matches", find.count)
        };

        let find_row = row![
            field(
                chrome
                    .input("Find", &find.query)
                    .id(FindField::Find.id())
                    .on_input(Message::FindQueryChanged)
                    .on_submit(Message::FindNext)
                    .width(Length::Fixed(220.0))
            ),
            chrome
                .button("Prev", theme::btn(t))
                .on_press(Message::FindPrev),
            chrome
                .button("Next", theme::btn(t))
                .on_press(Message::FindNext),
            option_button(
                "Aa",
                find.options.case_sensitive,
                FindOption::CaseSensitive,
                chrome,
            ),
            option_button("W", find.options.whole_word, FindOption::WholeWord, chrome),
            option_button(".*", find.options.regex, FindOption::Regex, chrome),
            chrome.text(readout),
            chrome
                .button("\u{00d7}", theme::ghost(t))
                .on_press(Message::Core(core::Message::FindClosed)),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .wrap();

        let replace_row = row![
            field(
                chrome
                    .input("Replace with", &find.replacement)
                    .id(FindField::Replace.id())
                    .on_input(Message::ReplaceQueryChanged)
                    .on_submit(Message::ReplaceOne)
                    .width(Length::Fixed(220.0))
            ),
            chrome
                .button("Replace", theme::btn(t))
                .on_press(Message::ReplaceOne),
            chrome
                .button("All", theme::btn(t))
                .on_press(Message::ReplaceAll),
            row![
                chrome.text("Go to line:"),
                field(
                    chrome
                        .input("n", &self.goto_input)
                        .id(FindField::GoTo.id())
                        .on_input(Message::GoToInputChanged)
                        .on_submit(Message::GoToSubmit)
                        .width(Length::Fixed(70.0))
                ),
                chrome
                    .button("Go", theme::btn(t))
                    .on_press(Message::GoToSubmit),
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .wrap();

        // The bar is on the right, a few pixels from the edge (#70). It is part of the
        // layout and does not float over the editor (ADR-0165).
        container(
            container(column![find_row, replace_row].spacing(6))
                .padding(10)
                .style(theme::card(t)),
        )
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding([0, 8])
        .into()
    }
}

/// `input` in a layer of its own, so that a blink of its caret paints only the caret (#420,
/// `docs/native-rendering.md`, trap 5). A stack gives one to each of its parts but the lowest,
/// which is empty here.
///
/// Do not cut the layer to the size of the field with `clip(true)`. Its edge can lie between two
/// pixels, and after a click into the field some colour of the old border would stay there.
fn field(input: TextInput<'_, Message>) -> Element<'_, Message> {
    stack![input].push_under(Space::new()).into()
}

/// The button for a search option (#70), in the accent colour while the option is on
/// and plain while it is off.
fn option_button<'a>(
    label: &'a str,
    active: bool,
    option: FindOption,
    chrome: Chrome,
) -> iced::widget::Button<'a, Message> {
    chrome
        .button(label, theme::toggle(chrome.tokens, active))
        .on_press(Message::Core(core::Message::FindOptionToggled(option)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::tests::{App, opened};
    use crate::test_support::*;
    use crate::text_editor::{self, Cursor, Position};
    use iced::Point;

    #[test]
    fn a_key_for_a_field_opens_the_bar_if_that_has_just_been_closed() {
        // Escape closed the bar while the app was busy, and the key came right after (#432).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::GoToField(FindField::Replace));
        assert!(shell.core.find.open);
    }

    #[test]
    fn toggling_find_opens_and_closes_the_bar() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open);
        let _ = shell.update(Message::ToggleFind);
        assert!(shell.core.find.open);
        let _ = shell.update(Message::ToggleFind);
        assert!(!shell.core.find.open);
    }

    #[test]
    fn find_query_selects_the_match_in_the_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("foo".into()));
        assert_eq!(shell.core.find.count, 2);
        // The `RevealRange` effect has selected the first match in the widget.
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        // Find Next selects the second one.
        let _ = shell.update(Message::FindNext);
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        assert_eq!(shell.core.find.current.map(|m| m.start), Some(8));
    }

    /// The first line of the active tab that is on the screen. The caret moves there.
    fn first_line_in_view(app: &mut App) -> usize {
        let editor = app.shell.active_editor_mut();
        editor.perform(text_editor::Action::Click(Point::new(5.0, 5.0)));
        editor.cursor().position.line
    }

    /// `Next` scrolls back to a match that is still selected, if it is the only one (#284).
    #[test]
    fn find_next_scrolls_back_to_the_only_match() {
        let mut app = App::start();
        let text = format!("needle\n{}", "short\n".repeat(200));
        app.send(Message::Edit(paste(&text)));
        app.send(Message::ToggleFind);
        app.send(Message::FindQueryChanged("needle".into()));
        app.send(Message::Edit(text_editor::Action::Scroll { lines: 100 }));
        app.send(Message::FindNext);
        assert_eq!(first_line_in_view(&mut app), 0);
    }

    /// `Go` scrolls back to the line that the caret is in, whatever ends the lines (#605).
    #[test]
    fn go_to_line_scrolls_back_to_the_line_of_the_caret() {
        for ending in ["\n", "\r"] {
            let mut app = App::start();
            app.send(opened(
                "/tmp/lines.txt",
                &format!("short{ending}").repeat(200),
            ));
            app.send(Message::Edit(text_editor::Action::Scroll { lines: 100 }));
            app.send(Message::GoToInputChanged("1".into()));
            app.send(Message::GoToSubmit);
            assert_eq!(first_line_in_view(&mut app), 0, "{ending:?}");
        }
    }

    /// A field of the find bar makes the same steps as the text (#426).
    #[test]
    fn a_word_typed_in_a_field_before_the_same_letters_is_one_step() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let _ = shell.update(Message::FindQueryChanged("The cat sat.".into()));
        // The space of ` so` goes in front of the space that is there.
        for typed in ["The cat  sat.", "The cat s sat.", "The cat so sat."] {
            let _ = shell.update(Message::FindQueryChanged(typed.into()));
        }
        let _ = shell.update(Message::UndoIn(FindField::Find));
        assert_eq!(shell.core.find.query, "The cat sat.");
    }

    /// The caret cannot be inside a `\r\n`, so by the selection alone `Prev` found the same
    /// match there again and again (#231).
    #[test]
    fn next_and_prev_get_past_a_match_inside_a_two_byte_ending() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste_exactly("a\r\nb")));
        let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
            core::FindOption::Regex,
        )));
        let _ = shell.update(Message::FindQueryChanged("x*".into()));
        for (step, want) in [
            (Message::FindNext, [4, 0, 1, 2, 3]),
            (Message::FindPrev, [2, 1, 0, 4, 3]),
        ] {
            let starts = [(); 5].map(|()| {
                let _ = shell.update(step.clone());
                shell.core.find.current.expect("a match").start
            });
            assert_eq!(starts, want, "{step:?}");
        }
        // `Replace` takes the match exactly too: the empty one between `\r` and `\n`.
        while shell.core.find.current.expect("a match").start != 2 {
            let _ = shell.update(Message::FindNext);
        }
        let _ = shell.update(Message::ReplaceQueryChanged("X".into()));
        let _ = shell.update(Message::ReplaceOne);
        assert_eq!(shell.core.active_doc().content(), "a\rX\nb");
    }

    /// With the caret behind a match that is no longer selected, `Prev` finds that match.
    #[test]
    fn prev_finds_the_match_before_the_caret_if_it_is_not_selected_any_more() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        let _ = shell.update(Message::FindQueryChanged("foo".into()));
        let _ = shell.update(Message::FindNext);
        let _ = shell.update(Message::FindNext);
        assert_eq!(shell.selection(), (8, 11), "the second match");
        let right = text_editor::Action::Move(text_editor::Motion::Right);
        let _ = shell.update(Message::Edit(right));
        assert_eq!(shell.selection(), (11, 11));
        let _ = shell.update(Message::FindPrev);
        assert_eq!(shell.selection(), (8, 11));
    }

    #[test]
    fn go_to_line_moves_the_editor_cursor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let _ = shell.update(Message::GoToInputChanged("2".into()));
        let _ = shell.update(Message::GoToSubmit);
        let cursor = shell.active_editor().cursor();
        assert_eq!(cursor.position.line, 1); // 0-based → line 2
        assert_eq!(cursor.position.column, 0);
    }

    #[test]
    fn non_numeric_go_to_input_is_ignored() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("a\nb")));
        let _ = shell.update(Message::GoToInputChanged("not-a-number".into()));
        let _ = shell.update(Message::GoToSubmit); // must not panic
        assert_eq!(caret_of(shell.active_editor()), ((1, 1), None));
    }

    #[test]
    fn replace_one_rewrites_the_buffer_and_reselects() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("ab ab ab")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("ab".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("X".into()));
        let _ = shell.update(Message::ReplaceOne);
        assert_eq!(shell.core.active_doc().content(), "X ab ab");
        assert_eq!(shell.active_editor().text().trim_end(), "X ab ab");
        // The editor has the new text, and the next match is selected.
        assert_eq!(shell.active_editor().selection().as_deref(), Some("ab"));
    }

    #[test]
    fn replace_all_rewrites_every_match() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("ab ab ab")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("ab".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("X".into()));
        let _ = shell.update(Message::ReplaceAll);
        assert_eq!(shell.active_editor().text().trim_end(), "X X X");
        assert_eq!(shell.core.find.count, 0);
    }

    #[test]
    fn replacing_all_leaves_nothing_selected_of_the_match_that_was() {
        // Regression (#281): the search selects the first match. After replacing all, that
        // selection went on to the last change, or its first letters were still selected.
        for (text, query, replacement) in [
            ("pear\napple\n\nfig\npear\ncherry", "pear", "kiwi"),
            ("pear\napple\n\nfig\npear\ncherry", "pear", "fig"),
            // The letters that stay the same are not part of the edit.
            ("foo bar foo", "foo", "foobar"),
            ("one pear", "pear", "kiwi"),
        ] {
            let mut shell = shell_to_replace(text, query, replacement);
            assert_eq!(shell.active_editor().selection().as_deref(), Some(query));
            let _ = shell.update(Message::ReplaceAll);
            assert_eq!(
                shell.active_editor().text(),
                text.replace(query, replacement)
            );
            // The caret was behind the match, and is behind what took its place.
            let caret = (0, text.find(query).unwrap() + replacement.len());
            assert_eq!(caret_of(shell.active_editor()), (caret, None), "{text:?}");
        }
    }

    #[test]
    fn replacing_all_keeps_the_same_text_selected() {
        // Regression (#331): what was selected with a double or triple click was only
        // selected from the clicked place on, or not at all. And with a change above and
        // below it (#281), any selection was gone, and the view went to the last change.
        use text_editor::{Action::Select, Motion};
        let selections = [
            (vec![CLICK_SELECTIONS[0].clone()], "two"),
            (vec![CLICK_SELECTIONS[1].clone()], "foo one two three"),
            (
                vec![CLICK_SELECTIONS[0].clone(), Select(Motion::End)],
                "two three",
            ),
            (vec![Select(Motion::Right), Select(Motion::Right)], "wo"),
            (vec![Select(Motion::Home)], "foo one t"),
        ];
        for text in [
            "foo\nfoo one two three\nfoo",
            "foo\rfoo one two three\rfoo",
            "\nfoo one two three\n",
        ] {
            for replacement in ["x", "longer"] {
                for (actions, selected) in &selections {
                    let mut shell = shell_to_replace(text, "foo", replacement);
                    shell.active_editor_mut().move_to(Cursor {
                        position: Position { line: 1, column: 9 },
                        selection: None,
                    });
                    for action in actions {
                        let _ = shell.update(Message::Edit(action.clone()));
                    }
                    assert_eq!(
                        shell.active_editor().selection().as_deref(),
                        Some(*selected)
                    );
                    let _ = shell.update(Message::ReplaceAll);
                    assert_eq!(
                        shell.active_editor().selection(),
                        Some(selected.replace("foo", replacement)),
                        "{actions:?} in {text:?}"
                    );
                    // The caret stays at the end where it was.
                    let (caret, anchor) = caret_of(shell.active_editor());
                    let backwards = matches!(actions[..], [Select(Motion::Home)]);
                    assert_eq!(Some(caret) < anchor, backwards, "{actions:?}");
                }
            }
        }
    }

    #[test]
    fn replacing_all_leaves_the_caret_at_its_end_of_a_clicked_selection() {
        // After a triple click the caret is where the user clicked, which can be the start of
        // what is selected. That does not make the selection a backwards one.
        use text_editor::{Action, Motion};
        for (click, actions, caret, anchor) in [
            ((1, 0), vec![Action::SelectLine], (1, 13), (1, 0)),
            ((1, 0), vec![Action::SelectWord], (1, 3), (1, 0)),
            // Upwards from the end of the word, so the caret is at the start.
            (
                (2, 5),
                vec![Action::SelectWord, Action::Select(Motion::Up)],
                (1, 7),
                (2, 4),
            ),
        ] {
            let mut shell = shell_to_replace("foo\none two three\none two three\nfoo", "foo", "x");
            let (line, column) = click;
            shell.active_editor_mut().move_to(Cursor {
                position: Position { line, column },
                selection: None,
            });
            for action in &actions {
                let _ = shell.update(Message::Edit(action.clone()));
            }
            let selected = shell.active_editor().selection();
            let _ = shell.update(Message::ReplaceAll);
            assert_eq!(shell.active_editor().selection(), selected, "{actions:?}");
            assert_eq!(
                caret_of(shell.active_editor()),
                (caret, Some(anchor)),
                "{actions:?}"
            );
        }
    }

    #[test]
    fn toggling_a_search_option_reaches_the_core() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("Foo foo")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("foo".into()));
        assert_eq!(shell.core.find.count, 2); // case-insensitive
        let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
            FindOption::CaseSensitive,
        )));
        assert_eq!(shell.core.find.count, 1);
    }

    #[test]
    fn opening_find_prefills_from_a_single_line_selection() {
        // When the find bar opens, text selected within one line becomes the search
        // text (#97 item 1). The search then covers the whole document, not just the
        // selection. Nothing has been searched for before, so the "foo" in the field
        // can only come from the selection.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Home,
        )));
        for _ in 0..3 {
            let _ = shell.update(Message::Edit(text_editor::Action::Select(
                text_editor::Motion::Right,
            )));
        }
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        assert!(shell.core.find.query.is_empty(), "no query before opening");
        let _ = shell.update(Message::ToggleFind);
        assert!(shell.core.find.open);
        // The text in the field comes from the selection...
        assert_eq!(shell.core.find.query, "foo");
        // ...and every occurrence counts, not just the selected one.
        assert_eq!(shell.core.find.count, 2);
        // Opening the bar has selected no other match (item 2).
        assert!(shell.core.find.current.is_none());
    }

    #[test]
    fn opening_find_takes_over_a_double_clicked_word() {
        // Regression (#220): the search text was not the word.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        shell.active_editor_mut().move_to(Cursor {
            position: Position { line: 0, column: 5 },
            selection: None,
        });
        let _ = shell.update(Message::Edit(text_editor::Action::SelectWord));
        let _ = shell.update(Message::ToggleFind);
        assert_eq!(shell.core.find.query, "bar");
        assert_eq!(shell.core.find.count, 1);
    }

    /// A double-click on the match that is selected selects it once more. That is what the
    /// user wants to search for now, also instead of a regular expression (#231, #307).
    #[test]
    fn ctrl_f_and_ctrl_h_take_over_a_double_click_on_the_match_and_not_the_match_alone() {
        use text_editor::Action;
        let click = || Action::Click(iced::Point::ORIGIN);
        let open = |shell: &mut Shell, field| {
            let _ = shell.update(Message::OpenFind(field));
            shell.core.find.query.clone()
        };
        for (actions, query) in [
            (vec![], "d.g"),
            (vec![click(), Action::SelectWord], "dog"),
            (vec![Action::SelectWord, Action::Scroll { lines: 1 }], "dog"),
            // After the click somewhere else, the user selects the match again, by dragging.
            (vec![click()], "dog"),
        ] {
            // Ctrl+H goes by the same rule as Ctrl+F (#508).
            for field in [FindField::Find, FindField::Replace] {
                let mut shell = shell_to_replace("cat dog cow dug", "d.g", "");
                let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
                    FindOption::Regex,
                )));
                let on_the_match = shell.active_editor().cursor();
                for action in &actions {
                    let _ = shell.update(Message::Edit(action.clone()));
                }
                shell.active_editor_mut().move_to(on_the_match);
                let selected = shell.active_editor().selection();
                assert_eq!(selected.as_deref(), Some("dog"), "{actions:?}");
                assert_eq!(
                    open(&mut shell, field),
                    query,
                    "{field:?} after {actions:?}"
                );
            }
        }

        // It still is after another tab, whatever was clicked or searched for there.
        for (in_the_other_tab, query) in [
            (vec![], "d.g"),
            (vec![Message::Edit(Action::SelectWord)], "d.g"),
            (vec![Message::FindQueryChanged("c.w".into())], "c.w"),
        ] {
            for field in [FindField::Find, FindField::Replace] {
                let mut shell = shell_to_replace("cat dog cow dug", "d.g", "");
                let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
                    FindOption::Regex,
                )));
                let _ = shell.update(Message::FindNext);
                let _ = shell.update(Message::Core(core::Message::NewTab));
                for message in &in_the_other_tab {
                    let _ = shell.update(message.clone());
                }
                let _ = shell.update(Message::TabSelected(0));
                let selected = shell.active_editor().selection();
                assert_eq!(selected.as_deref(), Some("dug"));
                let _ = shell.update(Message::Edit(Action::Scroll { lines: 1 }));
                assert_eq!(
                    open(&mut shell, field),
                    query,
                    "{field:?} after {in_the_other_tab:?}"
                );
                // What is double-clicked now is taken over again.
                let _ = shell.update(Message::Edit(Action::SelectWord));
                let selected = shell.active_editor().selection();
                assert_eq!(Some(open(&mut shell, field)), selected);
            }
        }

        // A text operation and `All` keep something selected, but the user has not selected it.
        let unindent = || Message::TabKeyPressed { shift: true };
        let upper = || Message::SelectTextOp("UPPERCASE".into());
        for (message, query, still) in [
            (unindent(), "d.g", "dog"),
            (upper(), "d.g", "DOG"),
            (Message::ReplaceAll, "c.w", "dog"),
        ] {
            for by_the_user in [false, true] {
                let mut shell = shell_to_replace("\tcat dog cow dug", "d.g", "X");
                let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
                    FindOption::Regex,
                )));
                let _ = shell.update(Message::Core(core::Message::NewTab));
                let _ = shell.update(Message::FindQueryChanged(query.into()));
                let _ = shell.update(Message::TabSelected(0));
                if by_the_user {
                    let _ = shell.update(Message::Edit(Action::SelectWord));
                }
                let _ = shell.update(message.clone());
                let selected = shell.active_editor().selection();
                assert_eq!(selected.as_deref(), Some(still), "{message:?}");
                let want = if by_the_user { still } else { query };
                assert_eq!(open(&mut shell, FindField::Find), want, "{message:?}");
            }
        }

        // After the last match, the new text is selected (#547). The user has not selected it,
        // until they double-click it, also if they had double-clicked the match.
        for by_the_user in [false, true] {
            let mut shell = shell_to_replace("one cat two", "cat", "cow");
            if by_the_user {
                let _ = shell.update(Message::Edit(Action::SelectWord));
            }
            let _ = shell.update(Message::ReplaceOne);
            let selected = shell.active_editor().selection();
            assert_eq!(selected.as_deref(), Some("cow"));
            assert_eq!(open(&mut shell, FindField::Replace), "cat");
            let _ = shell.update(Message::Edit(Action::SelectWord));
            let taken = shell.active_editor().selection();
            assert_eq!(Some(open(&mut shell, FindField::Find)), taken);
        }

        // The next match is selected by the search again.
        let mut shell = shell_to_replace("cat dog cow dug", "d.g", "");
        let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
            FindOption::Regex,
        )));
        let _ = shell.update(Message::Edit(Action::SelectWord));
        let _ = shell.update(Message::FindNext);
        assert_eq!(open(&mut shell, FindField::Find), "d.g");
    }

    #[test]
    fn opening_find_ignores_a_multiline_selection() {
        // Only a selection *within one line* becomes the search text (#97 item 1). With
        // a selection over several lines, the field stays empty.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo")));
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert_eq!(
            shell.active_editor().selection().as_deref(),
            Some("one\ntwo")
        );
        let _ = shell.update(Message::ToggleFind);
        assert!(shell.core.find.open);
        assert!(
            shell.core.find.query.is_empty(),
            "a multi-line selection must not prefill"
        );
    }

    #[test]
    fn pressing_ctrl_f_again_does_not_close_the_find_bar() {
        // Ctrl+F opens the bar. Pressing it again must not close it, unlike the button
        // in the toolbar (`ToggleFind`).
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open);
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open);
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open, "a second open keeps the bar up");
        // The shortcut for another field does not close an open bar either. It only
        // moves the caret.
        let _ = shell.update(Message::OpenFind(FindField::Replace));
        assert!(shell.core.find.open, "Ctrl+H keeps the open bar up");
    }

    #[test]
    fn go_to_line_over_a_selection_leaves_a_bare_caret() {
        // Go to line sets only a caret (#137). The old anchor must not stay behind.
        // Otherwise the selection would run on to the new line, and the next key press
        // would replace all of it.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("abc\ndef\nghi")));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentStart,
        )));
        let _ = shell.update(Message::Edit(text_editor::Action::Select(
            text_editor::Motion::Right,
        )));
        assert_eq!(shell.active_editor().selection().as_deref(), Some("a"));
        let _ = shell.update(Message::GoToInputChanged("3".into()));
        let _ = shell.update(Message::GoToSubmit);
        assert_eq!(caret_of(shell.active_editor()), ((2, 0), None));
        let _ = shell.update(Message::Edit(paste("X")));
        assert_eq!(shell.active_editor().text(), "abc\ndef\nXghi");
        assert_eq!(shell.core.active_doc().content(), "abc\ndef\nXghi");
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::paste;
    use crate::test_support::ui::*;
    use crate::text_editor;
    use iced_test::simulator;
    use std::collections::HashSet;

    #[test]
    fn find_button_reveals_the_find_bar() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open, "find starts closed");

        let mut ui = simulator(shell.view());
        ui.click("Find").expect("the Find toolbar button");
        send(ui.into_messages(), &mut shell);
        assert!(shell.core.find.open, "Find opened the bar");

        // Build the view again. Now the find and replace bar is there.
        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Replace").is_ok(),
            "the find/replace bar should be visible once open"
        );
    }

    /// The three inputs of the find bar must have the ids that Ctrl+F, Ctrl+H and
    /// Ctrl+G set the focus with (#128). If an `.id(...)` is renamed or missing, there
    /// is no error anywhere. The shortcut opens the bar, and the caret just stays in
    /// the editor. So look for each id in the real view.
    #[test]
    fn the_fields_of_the_find_bar_have_the_ids_that_the_shortcuts_focus() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open, "Ctrl+F opened the bar");

        let mut ui = simulator(shell.view());
        for field in [FindField::Find, FindField::Replace, FindField::GoTo] {
            assert!(
                ui.find(iced_test::selector::id(field.id())).is_ok(),
                "no widget has the id of {field:?}, so its shortcut cannot focus it"
            );
        }
    }

    /// The three fields must have *different* ids. If two had the same one, the test
    /// above would still find both, but Ctrl+H or Ctrl+G would go to the wrong field.
    #[test]
    fn each_find_field_has_its_own_id() {
        let ids = [
            FindField::Find.id(),
            FindField::Replace.id(),
            FindField::GoTo.id(),
        ];
        let unique: HashSet<_> = ids.iter().cloned().collect();
        assert_eq!(unique.len(), ids.len(), "find-bar ids must be distinct");
    }

    /// Enter in a field does the same as the button for it.
    #[test]
    fn enter_in_a_field_does_what_the_field_is_for() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        for (field, message) in [
            (FindField::Find, "[FindNext]"),
            (FindField::Replace, "[ReplaceOne]"),
            (FindField::GoTo, "[GoToSubmit]"),
        ] {
            let mut ui = simulator(shell.view());
            let field = iced_test::selector::id(field.id());
            let place = ui.find(field).expect("the field").bounds().center();
            click_at(&mut ui, place);
            let _ = ui.tap_key(iced::keyboard::key::Named::Enter);
            assert_eq!(format!("{:?}", sent(ui)), message);
        }
    }

    /// #714. The number of the match stayed after the caret had left it.
    #[test]
    fn the_number_of_a_match_goes_when_the_match_is_no_longer_selected() {
        let shows = |shell: &Shell, readout: &str| simulator(shell.view()).find(readout).is_ok();
        let click = text_editor::Action::Click(iced::Point::new(5.0, 5.0));
        let arrow = text_editor::Action::Move(text_editor::Motion::Down);
        // The second text has a `\r`, so only the editor knows where its lines are.
        for text in ["ab x\nab\nab", "ab x\rab\rab"] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste(text)));
            let _ = shell.update(Message::OpenFind(FindField::Find));
            let _ = shell.update(Message::FindQueryChanged("ab".into()));
            let _ = shell.update(Message::GoToInputChanged("3".into()));
            let moves = [
                Message::Edit(click.clone()),
                Message::Edit(arrow.clone()),
                Message::GoToSubmit,
            ];
            for away in moves {
                // From wherever the caret is, on to the second match.
                for _ in 0..3 {
                    if !shows(&shell, "2 / 3") {
                        let _ = shell.update(Message::FindNext);
                    }
                }
                assert!(shows(&shell, "2 / 3"), "{text:?} before {away:?}");
                let _ = shell.update(away.clone());
                assert!(shows(&shell, "3 matches"), "{text:?} after {away:?}");
            }
        }
    }

    /// An empty match is selected if the caret is at it and nothing else is (#714).
    #[test]
    fn an_empty_match_has_its_number_while_the_caret_is_on_it() {
        let shows = |shell: &Shell, readout: &str| simulator(shell.view()).find(readout).is_ok();
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("a\nb")));
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
            FindOption::Regex,
        )));
        let _ = shell.update(Message::FindQueryChanged("$".into()));
        let _ = shell.update(Message::FindNext);
        assert!(
            shows(&shell, "2 / 2"),
            "the caret is at the end of the text"
        );
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Left,
        )));
        assert!(shows(&shell, "2 matches"));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Right,
        )));
        assert!(shows(&shell, "2 / 2"), "the caret is back on it");
        let _ = shell.update(Message::Edit(text_editor::Action::Select(
            text_editor::Motion::Left,
        )));
        assert!(shows(&shell, "2 matches"));
    }

    #[test]
    fn the_find_bar_says_what_is_wrong_with_a_regular_expression() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let _ = shell.update(Message::Core(core::Message::FindOptionToggled(
            FindOption::Regex,
        )));
        let _ = shell.update(Message::FindQueryChanged("(".into()));
        let error = shell.core.find.error.clone().expect("an error");
        let shown = format!("\u{26a0} {error}");
        assert!(simulator(shell.view()).find(shown.as_str()).is_ok());
    }
}
