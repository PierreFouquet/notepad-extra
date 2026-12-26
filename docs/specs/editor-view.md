# Editor view

Status: accepted
Issue: #157, #33, #34, #41, #94, #97, #126, #137

What the user sees in the text area, and how the pointer works there: wrapping, scrollbars, line
numbers, the current line, brackets, selection, the caret and the right-click menu.

The keys are in [Keyboard shortcuts](keyboard-shortcuts.md).

## Contract

### Wrapping

- `Wrap` in the toolbar turns wrapping on and off. It is off at first, applies to every tab and is
  remembered.
- With wrapping on, a line that is too long continues on the next row, broken between words. A
  single word wider than the window is not broken; it runs on to the right.
- Wrapping never changes the text. The status bar shows the same line and column with it on or off.

### Scrolling

- The scrollbar on the right appears only when the text is taller than the view, the one at the
  bottom only when a line now on screen is wider than the view.
- Dragging the handle of a scrollbar moves the view and leaves the caret where it is. The pointer
  becomes a hand over the handle.
- The handle gets shorter as the text gets longer, but never shorter than 24 pixels.
- The mouse wheel moves the view by four rows for each step.
- Moving the caret or typing brings the caret back into view.
- Undo, redo, replacing and the text operations keep the view where it is, unless the place they
  changed is out of sight (ADR-0026).

### Line numbers

- `#` in the toolbar turns the line numbers on and off. They are on at first, for every tab, and the
  choice is remembered.
- They use the editor's font and size. The strip gets wider when the number needs another digit.
- A wrapped line has one number, on its first row. An empty document shows `1`.
- The number of the line with the caret stands out from the others.

### Current line

- The row with the caret has a faint band. On a wrapped line that is one row, not the whole line.
- The band is hidden while something is selected.

### Brackets

- When the caret touches `(`, `)`, `[`, `]`, `{` or `}`, that bracket and its partner are both
  marked. If there is one on each side of the caret, the one before it counts.
- Partners are found over any distance and over nested brackets.
- A bracket with no partner, or closed by the wrong kind as in `(]`, is marked in another colour, on
  its own.
- Brackets inside strings and comments count like any other.

### Selection and caret

- Dragging selects text. A double-click selects a word, a triple-click the line.
- There is one selection at a time. Typing or pasting replaces it.
- It stays visible while the search field is in use.
- The caret blinks, half a second on and half a second off, while the cursor is in the text and the
  window is in front.
- What you type goes into the text, and no click is needed for that: not at the start, not after a
  click on a button, a dropdown or a tab, not after opening a file, and not while a question is shown.
  The exception is a field of the find bar while the cursor is in it; see
  [Find and replace](find-and-replace.md).
- While the right-click menu, the list of tabs or the list of a dropdown is open, typing does not reach
  the text. The same goes for the About panel; see [About and links](about-and-links.md).
- A click in the text puts the caret there. A click on a line number puts it at
  the left end of that row.
- Each tab keeps its own caret, selection and scroll position (ADR-0041).

### Right-click menu

- A right-click in the text opens a menu at the pointer: `Cut`, `Copy`, `Paste`, `Select All`. The
  caret and the selection stay as they are, and the text does not scroll.
- `Cut` and `Copy` do nothing when nothing is selected. `Paste` does nothing when the clipboard
  holds no text.
- Cutting and pasting can be undone in one step each. A paste without a line break belongs to the same
  step as the typing right before or after it (ADR-0024).
- Every choice closes the menu. So does a click in the text, which then does nothing else.

### Known problems

- #228: after scrolling sideways, a click can put the caret into the wrong column.
- #139: without wrapping, changing the window's size is slow in a very long document, about half a
  second for each step at 200,000 lines.
- #155: in text with carriage returns that are not part of a `CRLF` ending, the line numbers count
  more lines than the status bar does.
- #220: a word or line selected by double- or triple-click can be copied, cut and typed
  over, but counts as nothing selected for the status bar and for `Text ops…`, which then changes
  the whole document.
- #229: without wrapping and with line numbers on, the caret can go out of sight at the
  right edge, by the width of the line numbers.
- #229: without wrapping, a search result beyond the right edge is selected, but the view does not
  move to it.
- #230: near the right or bottom edge of the window, part of the right-click menu is cut
  off.
- #290: without wrapping, scrolling one tab sideways scrolls the others too.
- #312: the right-click menu and the list of tabs stay open while you type, and what you type is lost.
- #351: on a touch screen, a tap into the text may not put the caret there.
- #368: a key that types two letters at once, such as `لا` on an Arabic keyboard, types only the first.
- #291: a click on the toolbar or the status bar does not close the right-click menu. A button that
  is clicked there does its work as usual.
- #283: line numbers can be drawn over the status bar and the tabs.
- #284: Ctrl+Home does not scroll to the top when the caret is already there.
- #285: the scrollbar at the bottom covers the last row of the text.

## Out of scope

- Several selections or carets at once, and selecting a rectangle.
- Extending the selection with Shift and a click (#249).
- Scrolling on when a drag leaves the text area (#249).
- Scrolling sideways with the mouse wheel. Dragging the bottom scrollbar or moving the caret does
  it.
- Moving by a page with a click beside the handle of a scrollbar. That is a click in the text.
- Showing spaces, tabs and line ends, indentation guides, folding, and an overview of the document.
- Turning off the current line or the bracket marks.

## Acceptance

- Wrapping: `app::tests::word_wrap_is_off_by_default`,
  `app::tests::toggle_word_wrap_flips_and_persists`,
  `app::tests::word_wrap_survives_edits_and_tab_changes`,
  `tests::wrap_toggle_flips_core_state_without_touching_the_buffer`,
  `text_editor::tests::no_wrap_layout_width_ratchets_and_wrapping_restores_the_viewport`.
- Scrollbars: `geometry::tests::thumb_is_at_least_the_minimum_length`,
  `geometry::tests::thumb_sits_at_the_track_start_when_unscrolled`,
  `geometry::tests::thumb_travels_toward_the_end_as_offset_grows`,
  `geometry::tests::thumb_geometry_is_exact`,
  `text_editor::tests::vertical_extent_matches_the_per_line_walk_in_both_wrap_modes`.
- The view stays put: `text_editor::tests::rewrites_in_place_keep_the_scroll_position`,
  `tests::undo_then_redo_reveals_the_edit_site_not_the_top`.
- Line numbers: `app::tests::line_numbers_are_on_by_default`,
  `app::tests::toggle_line_numbers_flips_and_persists`,
  `tests::line_numbers_toggle_flips_core_state_and_the_view_still_builds`,
  `geometry::tests::gutter_is_zero_when_disabled`,
  `geometry::tests::gutter_grows_with_the_line_count_digits`,
  `geometry::tests::gutter_scales_with_font_size`.
- Brackets: `brackets::tests::caret_before_an_opener_matches_its_closer`,
  `brackets::tests::caret_after_a_closer_matches_its_opener`,
  `brackets::tests::caret_between_two_brackets_prefers_the_one_before_it`,
  `brackets::tests::nested_brackets_match_the_right_partner`,
  `brackets::tests::unbalanced_openers_and_closers_report_no_partner`,
  `brackets::tests::wrong_kind_closer_is_treated_as_unmatched`,
  `tests::active_bracket_highlights_the_pair_next_to_the_caret`,
  `tests::active_bracket_marks_an_unbalanced_bracket_with_no_partner`,
  `tests::active_bracket_is_none_when_the_caret_touches_no_bracket`.
- Caret and tabs: `tests::switching_tabs_restores_the_caret`,
  `tests::closing_the_active_tab_keeps_the_survivor_caret`.
- Typing goes into the text: `keyboard::tests::typing_goes_into_the_text_from_the_start`,
  `keyboard::tests::typing_goes_into_the_text_after_a_click_anywhere_else`,
  `keyboard::tests::typing_goes_into_another_document_as_soon_as_it_is_on_screen`,
  `keyboard::tests::typing_goes_into_the_text_once_the_about_panel_is_closed`,
  `keyboard::tests::typing_goes_into_the_text_once_the_find_bar_is_closed`,
  `keyboard::tests::escape_with_nothing_to_close_leaves_the_keyboard_with_the_text`,
  `keyboard::tests::the_caret_does_not_blink_after_opening_a_file_behind_another_window`,
  `keyboard::tests::what_comes_and_goes_around_the_text_does_not_reset_the_editor`.
- Typing behind something that is open:
  `keyboard::tests::typing_does_not_reach_the_text_while_a_dropdown_is_open`,
  `keyboard::tests::typing_does_not_reach_the_text_while_a_menu_is_open`.
- Right-click menu: `tests::right_click_opens_the_menu_and_every_action_closes_it`,
  `tests::right_click_opens_the_menu_at_the_tracked_cursor`,
  `keyboard::tests::a_right_click_right_after_closing_the_menu_opens_it_at_the_pointer`,
  `tests::context_select_all_selects_the_whole_buffer`,
  `tests::context_paste_inserts_the_clipboard_through_the_core_edit_path`,
  `tests::context_cut_deletes_the_selection_while_copy_leaves_it`.
- No test: dragging a scrollbar, the wheel step, and when each scrollbar appears.
- No test: how a wrapped line is broken, and the number and the band on it.
- No test: drawing the current line, and hiding it during a selection.
- No test: selecting with the mouse, and the blinking of the caret.
- No test: a click elsewhere closes the right-click menu.
- First contact: `evals/editor-view.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #221 | The text has the keyboard from the start, and gets it back after a click on a button, a dropdown or a tab, after opening a file, and after closing About or the find bar. A question that appears does not take it away | accepted |
