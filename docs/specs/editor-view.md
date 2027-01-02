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

### Tab characters

- A tab goes to the next multiple of four columns, also in the middle of a line. The text operations count
  the same four (ADR-0266).

### Scrolling

- The scrollbar on the right appears only when the text is taller than the view, the one at the
  bottom only when a line now on screen is wider than the view, or fills it so that there is no room for
  the caret behind it.
- Both lie in the empty edge around the text and cover no letters.
- Dragging the handle of a scrollbar moves the view and leaves the caret where it is. The pointer
  becomes a hand over the handle. While the app is busy, the view still goes only as far as the pointer:
  several movements that arrive together lead where the last one alone leads. Without wrapping, the handle at
  the bottom shows the last row as a whole.
- The handle gets shorter as the text gets longer, but never shorter than 24 pixels.
- With wrapping on, the rows of lines that were not on screen yet are estimated from their length (ADR-0297).
  So the handle can move a little while you scroll. In a text that changes from one script to another, such
  as English and then Japanese, the estimate can be off by a third.
- The mouse wheel moves the view by four rows for each step, except while a dropdown, the right-click
  menu, the list of tabs or the About panel is open. With Shift held, and with a wheel or touchpad that
  turns sideways, it moves the view sideways, as far for each step. A turn in both directions at once, as
  from a touchpad, counts only in the larger one. With Ctrl (Cmd on a Mac) it changes the text size instead;
  see [Zoom and fonts](zoom-and-fonts.md#zoom).
- A key that acts at the caret brings it back into view, sideways too. That goes for typing, for Delete,
  and for Ctrl+Home when the caret is already at the start. Copying does not move the view.
- What a command selects, such as a search result, comes into view in the same way, also if it was
  selected already. Without wrapping, a selection within one line is shown from end to end. If it is
  wider than the window, its end is shown, and as much of the rest as fits.
- A click with the left button or a drag in the text does not move it sideways.
- Turning on the line numbers, zooming, another font, or a narrower window does not push the caret or the
  selection out of view. If it was in view before, the view follows it sideways. If you had scrolled away
  from it, the view stays.
- With wrapping on, the caret at the end of a full row is in view, also behind a space. It is drawn no
  further right than just inside the edge, and so is the block of a selected line break there. The text
  does not move.
- When the text area gets lower, as when a message or a question appears above the text, and the end of
  the text was in view, it stays in view. So you can keep watching the end of a growing log. A caret (or
  the moving end of a selection) that was in view stays in view too, and that comes first. If the end was
  not in view, the view does not move.
- With wrapping on, the text moves sideways only for the caret in a word wider than the window. When the
  caret goes to a row that fits, all rows are shown from their start again.
- The view is never further to the right than the longest line on screen and the caret behind it need.
  So when a long line goes out of sight and the lines still on screen all fit, they are shown from their
  start again.
- A row that is only partly visible is cut off at the edge of the text area. No part of the text is on
  the status bar or on the tabs.
- With every change the whole window is drawn again, so that nothing old stays on the screen (ADR-0072).
- Undo and redo show the place they changed, and `Replace` shows the next match. `All` and the text
  operations keep the view where it is, as long as the caret is on screen (ADR-0252).

### Line numbers

- `#` in the toolbar turns the line numbers on and off. They are on at first, for every tab, and the
  choice is remembered.
- They use the editor's font and size. The strip gets wider when the number needs another digit. In a font
  with wide digits, a long number can touch the text, but all of its digits are there.
- A wrapped line has one number, on its first row. An empty document shows `1`.
- The status bar and `Go to line:` use the same numbers. A single carriage return ends a line, as in
  files from the classic Mac OS (ADR-0223).
- The number of the line with the caret stands out from the others.
- No part of a number is outside the editor. The number of a row that is only partly visible is cut off
  at the edge.

### Current line

- The row with the caret has a faint band. On a wrapped line that is one row, not the whole line.
- The band is hidden while something is selected.

### Brackets

- In `Plain Text` no bracket is marked, and so not in a new tab either until it has another language
  (ADR-0289). All that follows is for the other languages.
- When the caret touches a bracket that has a partner, there is a faint box behind each of the two, but not
  while something is selected. Brackets are `(`, `)`, `[`, `]`, `{` and `}`. If there is one on each side
  of the caret, only the one before it counts, even if it has no partner. So in `(|()` the pair has no
  boxes.
- A closing bracket belongs to the nearest bracket of its own kind before it that is still open, however
  far away that is and however many pairs are in between (ADR-0290). Brackets that were opened between the
  two and are still open then have no partner. So in `{ foo( }` only the `(` has none, and in `([)]` the
  round ones belong together and neither of the square ones has a partner.
- Every bracket without a partner has a faint box behind it and a solid line under it for as long as it has
  none, wherever the caret is (ADR-0289). That goes for typed text and for opened files, and also while
  something is selected. The box has a different colour from those of a pair. If the bracket itself is
  selected, the selection covers the box, and the line is on top.
- The line is 2 px thick at the size the text starts with, and also when the text is smaller. From 18 pt on
  it is thicker, up to 14 px at 96 pt, so that it is as easy to see as the text.
- In Markdown, the `)` behind the number of a list item, as in `1) milk`, has no mark if it has no partner.
  That is a number at the start of a line, with nothing in front of it but blanks and the signs that Markdown
  has there, as in `> 1)`, `- 1)`, `## 1)` and `**1)**`. In all else it counts like any other bracket. So it is
  the partner of a `(` that is still open before it, as in a text that wraps inside brackets.
- The band of the current line does not show through the box of a bracket without a partner.
- Brackets inside strings and comments count like any other.

### Selection and caret

- Dragging selects text. A double-click selects the word under the pointer, also at the edge of the word,
  and puts the caret at its end. Between two words that touch, as in Chinese or Japanese, it selects both.
  A triple-click selects the line. On an empty line both select nothing.
- However it was made, a selection counts everywhere: for `Cut` and `Copy`, for typing over it, for
  the find bar, for `Sel` in the status bar and for `Text ops…`.
- A selected line break shows as a narrow block at the end of its line. So a selected empty line can be
  seen too.
- Shift and a click select from the caret to the pointer. Dragging goes on from there.
- A drag past an edge of the text scrolls on and keeps selecting, up, down and sideways, faster the
  further away the pointer is.
- Ctrl+Backspace and Ctrl+Delete, with Option on macOS, delete a word, as far as Ctrl and an arrow key
  go. With text selected, they delete only that.
- There is one selection at a time. Typing or pasting replaces it.
- It stays visible while the search field is in use.
- The caret blinks, half a second on and half a second off, while the cursor is in the text and the
  window is in front.
- What you type goes into the text, and no click is needed for that: not at the start, not after a
  click on a button, a dropdown or a tab, not after opening a file, and not while a question is shown.
  The exception is a field of the find bar while the cursor is in it; see
  [Find and replace](find-and-replace.md).
- A key that types two letters at once, such as `لا` on an Arabic keyboard, types both, in the text and in
  the fields of the find bar. While it is held down, each repeat types the same two letters. After a dead
  key such as `'`, a letter that is held down repeats alone.
- While the list of a dropdown is open, typing does not reach the text. The same goes for the About panel;
  see [About and links](about-and-links.md). What typing does with a menu open is under
  [Right-click menu](#right-click-menu).
- A click in the text puts the caret there. A click on a line number puts it at
  the left end of that row, and the view goes there if it was scrolled sideways.
- However far the text is scrolled sideways, clicking and dragging take the character under the pointer.
  An input method, with which you write Chinese or Japanese for example, opens its popup at the caret, or
  at the first selected row on screen if something is selected.
- In a line that runs from right to left, as in Hebrew or Arabic, the caret is at the right edge at the
  start of the line and to the left of the text at its end, also if a number stands there. In between it
  is where the next character begins: on the right of a Hebrew letter, on the left of a digit. The same
  goes for a Hebrew or Arabic word in an English line. At the end of a wrapped row it is behind the last
  character.
- Up and Down go to the row above or below. With none there, the caret stays where it is.
- Pressed one after the other, Up, Down, Page Up and Page Down keep their column over short lines. Once
  anything else has put the caret somewhere else, such as a click, typing or Find, they start from there.
- Each tab keeps its own caret, selection, and scroll position, also sideways (ADR-0041, ADR-0301).

### Right-click menu

- A right-click in the text opens a menu at the pointer: `Cut`, `Copy`, `Paste`, `Select All`. The
  caret and the selection stay as they are, and the text does not scroll.
- The menu begins at the pointer. Near the right or the bottom edge of the window it opens to the other
  side of the pointer, so that it is not cut off. In a window so low that the text area has no
  room for all of it, its entries scroll.
- `Cut` and `Copy` do nothing when nothing is selected. `Paste` does nothing when the clipboard
  holds no text.
- Cutting and pasting can be undone in one step each. A paste without a line break counts as typing,
  unless it replaces selected text. It belongs to the same step as the typing, or another such paste,
  right before or after it (ADR-0024).
- Every choice closes the menu. So does a click anywhere outside it, in the text or on a button, a tab
  or a bar. That click then does nothing else.
- A key closes the menu, and the list of `▾ N more` too, and then does what it always does. What you type
  goes into the text, or into the field of the find bar if the cursor is there. Shift, Ctrl, Alt or Cmd
  alone close nothing, and shortcuts and Escape do what they do without this (ADR-0332).

### Known problems

- #310: in a line that runs from right to left, the blue of a selection is drawn at the left edge and
  not at the text. So it does not cover the box of a selected bracket without a partner there.
- #453: without wrapping, the start of Hebrew and Arabic lines goes out of view when scrolling down
  brings a wider line into view. When making the window higher does that, the text can also jump back to
  the caret.
- #351: on a touch screen, a tap into the text may not put the caret there.
- #383: with wrapping on, the end of a Hebrew or Arabic word that is wider than the window is out of
  sight at the left edge, and the view cannot go there.
- #665: with wrapping on and the caret more than about two window widths into a very long word, the text
  is not drawn.
- #531: while the app is busy, a turn of the mouse wheel right after a key or a click is lost.
- #722: without wrapping, the end of a very long Hebrew or Arabic line, from about 12,000 letters on, can be out of
  view at the left edge, and the caret there from about 3,000 on. What is typed there is in the file all the same.
- #723: with wrapping on, in a line of 1 MB or more, the caret is drawn too far down, and a click goes to a
  row further down than the one under the pointer: half a row at 1 MB, and almost three at 3 MB.

## Out of scope

- Several selections or carets at once, and selecting a rectangle.
- Moving by a page with a click beside the handle of a scrollbar. That is a click in the text.
- Showing spaces, tabs and line ends, indentation guides, folding, and an overview of the document.
- A setting that turns off the current line or the bracket marks.

## Acceptance

- Wrapping: `app::settings::tests::word_wrap_is_off_by_default`,
  `app::settings::tests::toggle_word_wrap_flips_and_persists`,
  `app::settings::tests::word_wrap_survives_edits_and_tab_changes`,
  `toolbar::tests::wrap_toggle_flips_core_state_without_touching_the_buffer`,
  `text_editor::tests::without_wrapping_the_editor_does_not_get_narrower_and_wrapping_restores_its_width`.
- Only the lines on screen are laid out: `text_editor::tests::a_new_size_lays_out_only_what_is_on_screen`.
- Scrollbars: `geometry::tests::thumb_is_at_least_the_minimum_length`,
  `text_editor::tests::with_wrapping_the_scrollbar_counts_the_rows_that_were_never_on_screen`,
  `text_editor::tests::after_a_large_paste_the_scrollbar_counts_the_rows_that_are_not_on_screen`,
  `geometry::tests::thumb_sits_at_the_track_start_when_unscrolled`,
  `geometry::tests::thumb_travels_toward_the_end_as_offset_grows`,
  `geometry::tests::thumb_geometry_is_exact`,
  `geometry::tests::dragging_the_thumb_scrolls_to_where_scroll_thumb_would_put_it`,
  `text_editor::tests::vertical_extent_matches_the_per_line_walk_in_both_wrap_modes`,
  `text_editor::tests::the_bottom_scrollbar_does_not_cover_the_last_row`,
  `text_editor::tests::movements_on_the_scrollbar_that_arrive_together_are_not_added_up`,
  `text_editor::tests::dragging_the_scrollbar_to_the_bottom_shows_the_whole_last_row`.
- Selecting, deleting words and scrolling on:
  `text_editor::tests::shift_and_a_click_select_from_the_caret_to_the_pointer`,
  `keyboard::tests::a_word_is_deleted_with_the_key_that_moves_by_words`,
  `keyboard::tests::a_word_key_right_after_a_selecting_key_deletes_only_the_selection`,
  `text_editor::tests::a_drag_past_an_edge_scrolls_on_and_selects`,
  `text_editor::tests::the_wheel_scrolls_sideways_with_shift_or_if_it_is_a_sideways_one`,
  `keyboard::tests::shift_and_a_click_select_and_a_word_can_be_deleted`.
- The view follows the caret: `text_editor::tests::a_caret_that_has_moved_comes_into_view_sideways`,
  `text_editor::tests::the_caret_behind_a_line_that_just_fits_is_in_view`,
  `text_editor::tests::a_new_selection_comes_into_view_sideways`,
  `text_editor::tests::a_caret_that_was_in_view_stays_in_view_when_the_room_for_it_changes`,
  `text_editor::tests::the_caret_at_the_end_of_a_full_wrapped_row_is_inside_the_edge`,
  `text_editor::tests::the_end_of_the_text_stays_in_view_when_the_text_area_gets_lower`,
  `text_editor::tests::a_key_that_does_not_move_the_caret_brings_it_into_view_too`,
  `text_editor::tests::showing_the_caret_does_not_take_it_to_another_row`,
  `text_editor::tests::a_key_at_the_edge_of_a_wrapped_row_stays_there_and_shows_that_row`,
  `text_editor::tests::delete_shows_the_row_of_the_caret_in_a_long_paragraph`,
  `text_editor::tests::a_key_shows_the_caret_in_a_window_lower_than_a_row`,
  `text_editor::tests::a_key_shows_the_caret_when_the_lines_in_between_are_not_laid_out`,
  `text_editor::tests::a_key_shows_a_part_of_the_caret_where_whole_rows_do_not_fit`,
  `text_editor::tests::a_step_of_the_wheel_goes_four_rows_after_a_new_font_too`,
  `text_editor::tests::any_actions_between_two_frames_leave_a_view_that_can_show_the_caret`,
  `find_bar::tests::find_next_scrolls_back_to_the_only_match`,
  `text_editor::tests::with_wrapping_on_only_a_word_wider_than_the_window_moves_the_text`,
  `text_editor::tests::the_mouse_does_not_move_the_text_sideways`,
  `text_editor::tests::each_text_keeps_how_far_it_is_scrolled_sideways`.
- After the lines on screen were deleted:
  `text_editor::tests::scrolling_far_right_after_the_lines_on_screen_are_gone_shows_what_is_left`,
  `text_editor::tests::delete_in_a_window_without_room_for_text_shows_what_is_left_when_there_is_room`.
- Texts that crashed the app: `text_editor::tests::without_a_font::an_endless_syllable_is_laid_out`,
  `text_editor::tests::a_row_on_the_highest_level_of_direction_is_laid_out`,
  `text_editor::tests::mixed_direction_paragraph_lines_open_lay_out_draw_and_round_trip`.
- The view stays put: `text_editor::tests::rewrites_in_place_keep_the_scroll_position`,
  `tests::undo_then_redo_reveals_the_edit_site_not_the_top`.
- Tab characters: `text_editor::tests::a_tab_is_drawn_as_wide_as_the_text_operations_count_it`.
- The text stays inside: `text_editor::tests::a_row_of_text_is_cut_off_at_the_edge_of_the_text_area`,
  `text_editor::tests::a_letter_may_reach_a_pixel_over_the_left_edge`.
- Line numbers: `app::settings::tests::line_numbers_are_on_by_default`,
  `app::settings::tests::toggle_line_numbers_flips_and_persists`,
  `toolbar::tests::line_numbers_toggle_flips_core_state_and_the_view_still_builds`,
  `geometry::tests::gutter_is_zero_when_disabled`,
  `geometry::tests::gutter_grows_with_the_line_count_digits`,
  `geometry::tests::gutter_scales_with_font_size`,
  `text_editor::tests::line_numbers_are_drawn_in_their_colour_from_the_style`,
  `text_editor::tests::a_line_number_is_cut_off_at_the_edge_of_the_text_area`,
  `text_editor::tests::a_line_number_has_room_for_wide_digits`,
  `tests::the_status_bar_and_go_to_line_count_the_editors_lines_in_text_with_a_cr`.
- Brackets: `brackets::tests::caret_before_an_opener_matches_its_closer`,
  `brackets::tests::caret_after_a_closer_matches_its_opener`,
  `brackets::tests::caret_between_two_brackets_prefers_the_one_before_it`,
  `brackets::tests::nested_brackets_match_the_right_partner`,
  `brackets::tests::a_bracket_that_nothing_closes_or_opens_has_no_partner`,
  `brackets::tests::a_closing_bracket_of_another_kind_is_no_partner`,
  `brackets::tests::a_closing_bracket_takes_the_nearest_open_one_of_its_kind`,
  `brackets::tests::random_brackets_match_the_reference`,
  `tests::active_bracket_highlights_the_pair_next_to_the_caret`,
  `document::tests::the_pair_beside_the_caret_follows_loads_edits_and_undo`,
  `a_far_partner_is_looked_for_once`,
  `tests::active_bracket_is_none_beside_a_bracket_without_a_partner`,
  `tests::active_bracket_is_none_when_the_caret_touches_no_bracket`,
  `tests::active_bracket_is_none_while_something_is_selected`,
  `text_editor::tests::only_a_bracket_without_a_partner_has_a_line_under_it`.
- Brackets that keep their mark: `tests::a_bracket_without_a_partner_keeps_its_mark_while_you_type_on`,
  `tests::each_tab_shows_the_brackets_of_its_file_that_have_no_partner`,
  `tests::the_mark_of_a_bracket_in_text_with_a_cr_is_on_the_editors_line`,
  `document::tests::the_brackets_without_a_partner_follow_loads_edits_undo_and_redo`,
  `an_edit_with_no_bracket_or_whole_pairs_does_not_search_for_brackets`,
  `text_editor::tests::each_bracket_on_the_list_that_is_on_screen_is_marked`,
  `text_editor::tests::the_line_under_a_bracket_can_be_seen_on_a_selection_and_after_scrolling_sideways`.
  The contrast of the line and of the boxes: `theme::tests::the_box_and_the_line_of_a_bracket_can_be_seen`.
- No marks in Plain Text: `document::tests::brackets_are_marked_in_every_language_but_plain_text`,
  `tests::brackets_have_no_marks_in_plain_text`.
- How thick the line is: `text_editor::tests::only_a_bracket_without_a_partner_has_a_line_under_it`.
- List numbers in Markdown: `brackets::tests::only_the_bracket_behind_a_number_at_the_start_of_a_line_is_a_list_number`,
  `document::tests::list_numbers_are_spared_in_markdown_only`,
  `tests::a_list_number_in_markdown_has_no_mark`,
  `text_editor::tests::a_long_list_number_is_looked_at_once`.
- Scrolled sideways: `text_editor::tests::a_click_on_a_line_number_goes_to_the_start_of_the_row`,
  `text_editor::tests::dragging_after_scrolling_sideways_selects_what_is_drawn_under_the_pointer`,
  `text_editor::tests::the_input_method_opens_at_the_caret_after_scrolling_sideways`,
  `text_editor::tests::the_input_method_opens_at_the_first_selected_row_on_screen`,
  `text_editor::tests::the_pointer_is_a_hand_over_the_handle_of_the_bottom_scrollbar`.
- Text with single carriage returns: `text_editor::tests::offsets::conversions_index_the_text_after_any_edits`,
  `text_editor::tests::the_lines_are_walked_once_until_the_next_edit`.
- Where the caret is: `text_editor::tests::the_caret_at_the_start_of_a_line_is_at_the_edge_where_it_begins`,
  `text_editor::tests::the_caret_in_a_line_of_both_directions_is_where_the_next_character_begins`,
  `text_editor::tests::the_caret_moves_on_with_every_letter`,
  `text_editor::tests::the_caret_is_at_the_text_when_hebrew_letters_run_from_left_to_right`,
  `text_editor::tests::a_click_at_the_start_or_the_end_of_a_row_puts_the_caret_there`,
  `text_editor::tests::between_two_dropped_blanks_the_caret_is_behind_the_last_character`,
  `text_editor::tests::the_caret_has_a_place_in_every_text`,
  `text_editor::tests::the_theme_can_change_while_the_caret_is_out_of_sight`,
  `text_editor::tests::scrolling_up_and_down_does_not_move_the_text_sideways`,
  `text_editor::tests::a_key_right_after_the_wheel_brings_the_caret_into_view`,
  `text_editor::tests::the_caret_stays_in_view_when_the_text_around_it_changes`.
- Up and Down: `text_editor::tests::up_in_the_first_row_and_down_in_the_last_one_leave_the_caret_alone`,
  `text_editor::tests::down_starts_from_the_column_where_the_caret_was_put`,
  `text_editor::tests::a_key_goes_on_from_the_row_and_the_place_of_the_caret`,
  `text_editor::tests::a_key_goes_on_from_its_row_where_no_glyph_starts_or_ends`,
  `text_editor::tests::down_and_up_keep_the_place_in_a_word_that_runs_against_its_line`,
  `text_editor::tests::up_and_down_from_a_first_letter_of_several_glyphs_go_to_the_start`,
  `text_editor::tests::down_and_up_keep_the_place_beside_a_letter_of_several_glyphs`,
  `text_editor::tests::a_page_key_goes_to_the_first_or_the_last_row_and_keeps_the_column`,
  `text_editor::tests::a_page_key_with_nowhere_to_go_costs_no_more_than_an_arrow_key`.
- Selection: `text_editor::tests::selection_bounds_cover_what_is_selected_and_not_where_the_click_was`,
  `text_editor::tests::the_selected_rows_are_those_iced_would_draw`,
  `text_editor::tests::selected_rows::in_a_random_text`,
  `text_editor::tests::the_selected_rows_cost_nothing_with_everything_selected`,
  `ui_tests::a_text_operation_after_a_double_or_triple_click_changes_what_is_selected`,
  `tests::buffer_sync::the_buffer_always_holds_the_documents_text`.
- Caret and tabs: `tests::switching_tabs_restores_the_caret`,
  `tests::closing_the_active_tab_keeps_the_caret_of_the_tab_that_stays`.
- Typing goes into the text: `keyboard::tests::typing_goes_into_the_text_from_the_start`,
  `keyboard::tests::typing_goes_into_the_text_after_a_click_anywhere_else`,
  `keyboard::tests::typing_goes_into_another_document_as_soon_as_it_is_on_screen`,
  `keyboard::tests::typing_goes_into_the_text_once_the_about_panel_is_closed`,
  `keyboard::tests::typing_goes_into_the_text_once_the_find_bar_is_closed`,
  `keyboard::tests::escape_with_nothing_to_close_leaves_the_keyboard_with_the_text`,
  `keyboard::tests::the_caret_does_not_blink_after_opening_a_file_behind_another_window`,
  `keyboard::tests::what_comes_and_goes_around_the_text_does_not_reset_the_editor`.
- A key that types two letters: `keyboard::tests::a_key_that_types_two_letters_types_both`,
  `keyboard::tests::a_key_that_types_two_letters_types_both_in_a_field_of_the_find_bar`,
  `keyboard::tests::a_key_that_types_two_letters_types_the_same_while_it_is_held`,
  `keyboard::tests::a_key_that_types_two_letters_types_nothing_where_a_letter_does_not`,
  `keyboard::tests::a_control_character_is_not_one_of_the_letters_of_a_key`.
- Typing behind something that is open:
  `keyboard::tests::typing_does_not_reach_the_text_while_a_dropdown_is_open`.
- Right-click menu: `context_menu::tests::right_click_opens_the_menu_and_every_action_closes_it`,
  `context_menu::tests::cut_copy_and_paste_close_the_menu_after_they_did_something_too`,
  `context_menu::ui_tests::each_entry_sends_its_own_message`,
  `context_menu::ui_tests::a_right_click_opens_the_menu_at_the_pointer`,
  `keyboard::tests::a_right_click_right_after_closing_the_menu_opens_it_at_the_pointer`,
  `keyboard::tests::what_is_typed_after_a_right_click_is_not_lost`,
  `keyboard::tests::a_key_closes_a_menu_and_then_does_what_it_always_does`,
  `keyboard::tests::modifiers_shortcuts_and_f3_leave_a_menu_open`,
  `keyboard::tests::a_key_with_a_menu_open_goes_to_the_field_that_has_the_caret`,
  `context_menu::tests::context_select_all_selects_the_whole_buffer`,
  `context_menu::tests::context_paste_inserts_the_clipboard_through_the_core_edit_path`,
  `context_menu::tests::context_cut_deletes_the_selection_while_copy_leaves_it`,
  `ui_tests::a_click_beside_an_open_menu_only_closes_it`,
  `ui_tests::a_click_on_an_entry_of_an_open_menu_chooses_it`,
  `context_menu::ui_tests::the_right_click_menu_is_not_cut_off_at_the_edge_of_the_window`,
  `context_menu::ui_tests::the_right_click_menu_scrolls_in_a_low_window`.
- No test: dragging the scrollbar on the right, the wheel step, and when each scrollbar appears.
- No test: how a wrapped line is broken, and the number and the band on it.
- No test: that the letters are drawn where the selection and the caret are.
- The whole window is drawn again: `tests::every_message_but_a_new_window_size_redraws_the_whole_window`,
  `tests::several_messages_before_a_frame_still_redraw_the_whole_window`.
- No test: that no old line number stays on screen while the text is scrolled.
- No test: drawing the current line, and hiding it during a selection.
- Selected line breaks: `text_editor::tests::a_selected_line_break_shows_at_the_end_of_its_line`.
- Selecting with the mouse: `text::tests::a_word_is_found_from_its_start_to_its_end`,
  `text_editor::tests::a_double_click_selects_only_the_word_it_touches`,
  `text_editor::tests::a_double_click_on_an_empty_line_selects_nothing`.
- Moving the pointer over the text: `keyboard::tests::moving_the_pointer_over_the_text_asks_for_nothing`,
  `text_editor::tests::moving_the_pointer_walks_no_lines`.
- The blinking of the caret: `text_editor::tests::a_blink_of_the_caret_paints_only_the_caret`,
  `tests::a_blink_in_a_field_of_the_find_bar_paints_only_the_caret`,
  `text_editor::tests::with_empty_memory::a_blink_at_the_end_of_a_long_line_paints_the_letters_too`.
- Letters outside the painted part: `text_editor::tests::a_window_painted_in_small_parts_looks_the_same`,
  `text_editor::tests::letters_far_from_the_painted_part_cost_next_to_nothing`.
- What is painted on a Mac: `text_editor::tests::with_empty_memory::a_blink_paints_only_the_caret`,
  `text_editor::tests::with_empty_memory::any_frame_looks_as_if_all_of_it_was_painted`.
- No test: that the app on a Mac keeps the picture. The tests turn that on themselves, on every system.
- First contact: `evals/editor-view.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #220 | A word or line selected with a double- or triple-click counts as selected for the status bar and for `Text ops…` too | accepted |
| #228 | After scrolling sideways, clicks, dragging to select and the popup of an input method go by where the text is drawn. Where the parts of the editor are is worked out in one place | accepted |
| #229 | Without wrapping, the caret and a selection made by a command, such as a search result, come into view sideways too, also with line numbers on. A click or a drag in the text no longer moves it sideways | accepted |
| #229 | With wrapping on, the text moves sideways only for the caret in a word wider than the window, and all rows are shown from their start again when the caret goes to a row that fits | accepted |
| #283 | A line number, or a part of it, is never drawn outside the editor. The number of a row that is only partly visible is cut off at the edge, and no old number stays behind below the last line | accepted |
| #381 | The app no longer crashes when the caret is at the start of a Hebrew or Arabic line that begins with a number, or, with wrapping on, of a line with one space or tab before a word wider than the window. Nor does it when the theme or the language changes while the caret is out of sight above. It finds the place of the caret itself, and in a line that runs from right to left the caret is drawn at the text | accepted |
| #221 | The text has the keyboard from the start, and gets it back after a click on a button, a dropdown or a tab, after opening a file, and after closing About or the find bar. A question that appears does not take it away | accepted |
| #363 | No bracket is marked while something is selected, so a mark no longer looks like part of the selection beside it | accepted |
| #284 | A key that acts at the caret brings the caret into view, also when the caret stays where it is, as with Ctrl+Home at the start of the text. `Next` does the same with a match that is still selected | accepted |
| #365 | Delete brings the caret back into view after you have scrolled away from it, sideways or up and down | accepted |
| #285 | The scrollbar at the bottom no longer covers the last row of the text. It lies in the empty edge below the text, like the one on the right in the edge beside it | accepted |
| #318 | After scrolling sideways, a click on a line number puts the caret at the start of the row, and the view goes there | accepted |
| #322 | A double or triple click on an empty line selects nothing, so a paste after it works and Copy keeps what is in the clipboard | accepted |
| #307 | A double-click at the edge of a word selects only that word. The caret goes to its end, as it does after dragging over the word | accepted |
| #427 | A line number is shown in full with fonts whose digits are wide, also at the largest text size | accepted |
| #411 | The text of a row that is only partly visible is cut off at the edge of the text area, and no part of it is on the status bar or on the tabs | accepted |
| #470 | A tab is drawn four columns wide, as wide as `Tabs → Spaces` and `Spaces → Tabs` count it (ADR-0266) | accepted |
| #412 | The whole window is also drawn again when several messages come in between two frames, as with a step of the mouse wheel or while typing fast (ADR-0072) | accepted |
| #374 | A selected line break shows as a narrow block at the end of its line, so a selected empty line looks selected too | accepted |
| #230 | Near the right or the bottom edge of the window, the right-click menu opens to the other side of the pointer, so that it is not cut off | accepted |
| #499 | After Home and Ctrl+End, Down leaves the caret at the end of the text. It no longer jumps to the start of the last line. In lines with Hebrew or Arabic words, Up and Down no longer go one letter too far | accepted |
| #260 | One part of the issue: the editor buffers, one for each tab, are in a file of their own, `crates/iced/src/buffers.rs`, together with how a position in the editor is turned into a place in the text and back. `main.rs` no longer does that. The app does the same as before. The other parts of the issue come later | accepted |
| #251 | A bracket without a partner also gets a solid line under it, in the colour for danger, so that colour is not the only sign. Brackets that match look as before | accepted |
| #658 | Every bracket without a partner keeps its red box and the line under it for as long as it has none, wherever the caret is, and also while something is selected (ADR-0289). The boxes of a pair still show only beside the caret and only while nothing is selected. A closing bracket belongs to the nearest open one of its own kind, so one missing bracket gives one mark and not three (ADR-0290). In `Plain Text` no bracket is marked any more, not even a pair | accepted |
| #666 | The boxes behind brackets are a little paler, those of a pair and those without a partner, so that a bracket in a faint colour is easier to read, as in a comment. It may still have less contrast than selected code needs (ADR-0289) | accepted |
| #667 | In Markdown, the `)` behind the number of a list item, as in `1) milk`, has no mark if it has no partner. All other brackets in Markdown are marked as before (ADR-0289) | accepted |
| #668 | The line under a bracket without a partner gets thicker with the text: a seventh of its size, in whole pixels and at least 2 px. At the size the text starts with it is 2 px, as before | accepted |
| #368 | A key that types two letters at once, such as `لا` on an Arabic keyboard, types both, in the text and in the fields of the find bar | accepted |
| #139 | Changing the size of the window, or turning `Wrap` on or off, lays out only the lines on screen. So it takes only a few milliseconds in a very long document too (ADR-0296) | accepted |
| #461 | With wrapping on, the scrollbar estimates the rows of lines that were not on screen yet from their length. So it is about right as soon as a file is open, and its handle no longer jumps after a change to many lines (ADR-0297) | accepted |
| #325 | With much text selected, the app no longer goes through all selected lines after every message, such as a key or a step of the mouse. It looks only at the rows on screen, and the picture stays the same. If the selection starts above the view, an input method opens its popup at the first selected row on screen, and no longer at a place outside the text area | accepted |
| #670 | Moving the pointer over the text no longer paints anything. The right-click menu still opens at the pointer (ADR-0302) | accepted |
| #420 | A blink of the caret paints only the caret again, in the text and in the fields of the find bar. For a Mac, that is #707 | accepted |
| #707 | On a Mac, a blink of the caret paints only the caret again, as on the other systems. After a key or any other message the whole window is still painted, on every system (ADR-0309) | accepted |
| #708 | Letters far outside the part of the window that is painted are left out. So with a very long line and no wrapping, a blink of the caret, a key, or a step of scrolling no longer waits until all letters of the line are painted. The picture stays the same (ADR-0309) | accepted |
| #290 | Without wrapping, each tab keeps its own sideways position. Scrolling one tab sideways no longer scrolls the others (ADR-0301) | accepted |
| #702 | Pasting, cutting, or undoing text whose brackets all have their partner in it no longer searches the whole text for brackets without one. The partner of the bracket beside the caret is looked for only when the caret or the text has changed. The marks are the same (ADR-0312, ADR-0316) | accepted |
| #704 | In text with single carriage returns, the editor remembers where its lines start until the next edit. So moving the caret there no longer goes through all lines. Every position stays the same (ADR-0027) | accepted |
| #719 | A text with one endlessly long syllable of an Indic script no longer crashes the app | accepted |
| #720 | With wrapping on, a text with 125 direction signs, one inside the other, no longer crashes the app | accepted |
| #348 | Turning on the line numbers, zooming, another font, or a narrower window no longer pushes the caret or the selection out of view. If it was in view before, the view follows it sideways. If you had scrolled away from it, the view stays | accepted |
| #382 | With wrapping on, the caret at the end of a full row is always in view, also behind a space. It is drawn no further right than just inside the edge, and the block of a selected line break there too. The text does not move | accepted |
| #532 | While the app is busy, dragging the handle of the scrollbar on the right no longer scrolls further than the pointer went. Several moves in one go lead to the same line as the last one alone | accepted |
| #715 | Without wrapping, dragging the scrollbar on the right all the way down always shows the last row as a whole | accepted |
| #724 | When a message or a question above the text makes the text area lower, and the end of the text was in view, it stays in view. So you can keep watching the end of a growing log. If the end was not in view, the view does not move | accepted |
| #249 | Shift+click selects from the caret to the pointer. Ctrl+Backspace and Ctrl+Delete (Option on macOS) delete a word, as far as Ctrl+arrow goes, or only the selection if there is one. A drag past an edge of the text scrolls on and keeps selecting. The wheel with Shift, and a sideways wheel, scroll sideways | accepted |
| #557 | Up, Down, Page Up and Page Down start from the column where the caret is after a click, a drag, typing, pasting, deleting, or a command such as Find, Go to Line or Undo, and no longer go back to an older column. Pressed one after the other, they still keep their column over short lines | accepted |
| #312 | While the right-click menu or the list of `▾ N more` is open, a key closes it and then does what it always does, so what you type is no longer lost. It goes into the text, or into the field of the find bar if the cursor is there. Shift, Ctrl, Alt or Cmd alone close nothing, shortcuts and Escape do what they do today, and the list of a dropdown stays as it is (ADR-0332) | accepted |
| #676 | On Linux, holding down a key that types two letters, such as `لا` on an Arabic keyboard, repeats the same two letters as the first press. The repeats are no longer the single character `ﻻ`, which a search for `لا` does not find | accepted |
| #677 | After a word from an input method, such as Chinese, Japanese or Korean, the caret starts blinking anew, as after a key. So it is no longer dark for up to half a second | accepted |
