# Find and replace

Status: accepted
Issue: #157, #33, #97, #126, #128, #153, #165

Finding text in the active tab, replacing it, and going to a line by its number.

## Contract

### The find bar

- `Find` opens the bar with the cursor in the `Find` field, and closes it again.
- Ctrl+F opens it at `Find`, Ctrl+H at `Replace with`, and Ctrl+G at `Go to line:`. If the bar is
  already open, they move the cursor to that field.
- The text that is already in that field is selected, so that typing replaces it. The `Find` button does
  the same when it opens the bar.
- `×` closes the bar. So does Escape, unless the About panel is open, which then closes first.
- If text within one line is selected when the bar opens, it is filled into `Find`. A selection over
  several lines is not. The same happens when the bar is open and Ctrl+F or Ctrl+H is pressed in the
  text, unless the search or `Replace` has selected what is selected there, also after a look at another
  tab. What the user then selects, with a double-click, by dragging or with the keys, is taken over, also
  if it is the same match. Ctrl+Z in the `Find` field brings the old search text back.
- Opening the bar does not move the caret.
- After a click on a button, a dropdown or the scrollbar, typing still goes into the field that had the
  cursor, and the cursor is at the end of it. So the next letter does not replace the selected match. A
  click in the text, closing the bar and another document give the keyboard to the text. A right-click
  does not.
- After a click on a field, or a tap with a finger, what is typed goes only into that field.
- A key that changes the text of a field while the button is still down there ends the selecting with the
  pointer, as letting go of the button does.
- The search text, the replacement and the options are the same for all tabs, and are kept until the
  app ends, even while the bar is closed.

### Finding

- Typing in `Find` selects the first match in the text and scrolls to it.
- `Next`, Enter in `Find`, and F3 go to the next match. `Prev` and Shift+F3 go to the previous one.
  Both start at the caret, or at the end of the selection for `Next` and at its start for `Prev`.
  A match is never taken in part: with the caret inside one, `Next` goes to the match after it.
  With a single match, they scroll back to it.
- After the last match comes the first, and before the first the last.
- F3 and Shift+F3 also work while the bar is closed, with the last search text.
- The bar shows where you are: `3 / 10` when a match is selected, `10 matches` when none is,
  `No matches`, or nothing when `Find` is empty (ADR-0033).
- The count follows the text while it is edited, undone or changed by a text operation, and follows
  the tab when another one is selected.
- The selected match can be seen while the cursor is in the find bar.

### Options

- Without options, a search ignores capitals, also finds parts of words, and takes every character
  literally.
- With `Aa`, `Cat` does not find `cat`.
- With `W`, only whole words are found.
- With `.*`, the search text is a regular expression. `^` and `$` stand for the start and the end of
  a line, and `.` stands for any character but those that end one. A line ends at `\n`, at `\r` and
  at `\r\n` (ADR-0223). Where a `\n\r` is one line ending, an empty match between its two characters
  is left out, so `^$` finds no empty line there (ADR-0134).
- With `\1`, which is off at first, a regular expression also knows references to earlier groups,
  such as `\1`, and looking around: `(?=…)`, `(?!…)`, `(?<=…)` and `(?<!…)` (ADR-0031). Switching
  `\1` on also switches `.*` on, and switching `.*` off switches `\1` off. With it on, each key in
  the text searches the whole text again.
- With `\1`, a search that takes too long stops. It shows `⚠ The search takes too long` in place of
  the count, and nothing is found or replaced (ADR-0355).
- Each option can be combined with the others, and a change searches again at once.
- A regular expression that is not valid shows `⚠` and the reason in place of the count. Nothing is
  found or replaced, and the text stays.
- Without `\1`, no regular expression can make the app hang: the time grows only with the length
  of the text (ADR-0030). An expression that is too large, above 1 MiB in its prepared form, is an error
  (ADR-0032).

### Replacing

- `Replace`, or Enter in `Replace with`, replaces the selected match and selects the next one. If no
  match is selected, it replaces the one at the caret, or else the next one, and with text selected the
  first that starts in or after it. Of two matches that touch at the caret, it takes the one before.
  So right after Undo of a `Replace` it takes the one that has just come back, unless an earlier
  replacement has made a match that overlaps it.
- After `Replace`, the next match is the first one behind the new text, also one that touches it.
  After the last one comes the first.
- With `.*`, a match can be empty: `$` finds the end of a line, and no letters. An empty match right
  behind the new text is not taken as the next one, as `All` does not take it either.
- `All` replaces every match in the tab. Text that the replacement brings in is not searched again.
- `All` leaves the caret and the selection where they are in the text. But if only a match, or a part
  of one, was selected, nothing is selected afterwards, and the caret is behind what took its place.
  After a double-click or a triple-click, the caret goes to the end of what is selected.
- Each `Replace`, and each `All`, is one step for Undo. Right after it, Ctrl+Z takes it back and Redo
  brings it back, also while the cursor is in a field of the find bar. After several replacements in a
  row, each Ctrl+Z takes back one. Once all of them are taken back, Ctrl+Z goes on with what was typed
  in the field. After that, Redo in a field is only for that field too, and the replacements come back
  with the `Redo` button, or with Ctrl+Y in the text.
- "Right after" ends when a field, the text or the tab changes, or when the bar is opened anew. From then
  on, Ctrl+Z in a field is only for what was typed there (see
  [keyboard shortcuts](keyboard-shortcuts.md#in-the-find-bar)). The `Undo` button still takes back the
  replacement, and so does Ctrl+Z after Escape or a click in the text. Going to the next match or saving
  does not end it.
- With `.*`, with or without `\1`, `$1` or `${name}` in the replacement stands for a group of the search text. Without it,
  `$` is an ordinary character.
- Without a match, nothing changes and the tab does not become unsaved. The same is true when the
  replacement equals the match.

### Going to a line

- `Go`, or Enter in the field, puts the caret at the start of that line and scrolls to it. The first
  line is 1. The numbers are always those beside the text (ADR-0223).
- 0 goes to the first line, a number beyond the end to the last.
- Anything that is not a number is ignored.
- The bar stays open.

### Known problems

- #241: the message for an invalid regular expression covers several lines and shows `(?:`
  and `)` around the search text, which the user did not type.
- #244: in a narrow window, `Go` and `×` are cut off, and the count can break into two lines.
- #245: one match reads `1 matches`.
- #714: the bar still says `2 / 9` after the caret has moved away from the match.
- #717: with `.*` on, a search such as `a(.*b)?` takes seconds in a very long line, after each key.
- #64: with `\1` on, the limit on the steps of one look (ADR-0355) is low for some ordinary searches
  that find nothing for a long stretch. `(\w+)\s+\1` in an English text without a doubled word stops
  from about 350 KB on, and `(?<!lazy )dog`, if every `dog` is a lazy one, from about 1 MB on, both
  within a tenth of a second.
- #679: a mark that is typed onto a letter in the middle of a field, such as an Arabic vowel sign, moves the
  caret one letter too far.
- With Enter pressed right before or right after a `\r`, the editor shows an empty line. But the text
  now holds `\n\r` or `\r\n`, which is one ending (ADR-0223). So with `.*`, `^$` does not find that
  line, and `^` does not find its start.

## Out of scope

- Finding in several files: #52.
- Marking all matches at once, searching only in the selection, and a list of earlier searches.

## Acceptance

- The bar: `find_bar::tests::toggling_find_opens_and_closes_the_bar`,
  `find_bar::ui_tests::find_button_reveals_the_find_bar`, `find_bar::tests::pressing_ctrl_f_again_does_not_close_the_find_bar`,
  `find_bar::ui_tests::the_fields_of_the_find_bar_have_the_ids_that_the_shortcuts_focus`,
  `keyboard::tests::a_shortcut_selects_the_text_that_is_in_its_field`,
  `keyboard::tests::a_find_shortcut_right_after_escape_opens_the_bar_again`,
  `find_bar::tests::a_key_for_a_field_opens_the_bar_if_that_has_just_been_closed`,
  `tests::escape_closes_about_then_find_then_does_nothing`,
  `find_bar::tests::opening_find_prefills_from_a_single_line_selection`,
  `find_bar::tests::opening_find_takes_over_a_double_clicked_word`,
  `find_bar::tests::opening_find_ignores_a_multiline_selection`,
  `keyboard::tests::ctrl_f_and_ctrl_h_take_over_newly_selected_text_while_the_bar_is_open`,
  `find_bar::tests::ctrl_f_and_ctrl_h_take_over_a_double_click_on_the_match_and_not_the_match_alone`,
  `app::find_bar::tests::opening_the_bar_with_an_earlier_query_does_not_move_the_caret`,
  `app::find_bar::tests::taking_the_query_from_a_selection_counts_its_matches_and_does_not_move_the_caret`,
  `app::find_bar::tests::closing_the_bar_drops_the_highlight`.
- Who gets what is typed: `keyboard::tests::a_field_of_the_find_bar_keeps_the_keyboard`,
  `keyboard::tests::a_field_of_the_find_bar_keeps_the_keyboard_until_a_click_in_the_text`,
  `keyboard::tests::another_document_takes_the_keyboard_from_the_find_bar`,
  `keyboard::tests::the_first_save_of_a_document_leaves_the_keyboard_in_the_find_bar`,
  `keyboard::tests::the_find_bar_opened_right_after_a_new_tab_has_the_keyboard`,
  `keyboard::tests::typing_goes_into_the_text_once_the_find_bar_is_closed`.
- A tap on a field: `keyboard::tests::a_tap_on_a_field_takes_the_keyboard_from_the_text`.
- A key while the button is down in a field:
  `keyboard::tests::a_key_that_changes_a_field_ends_the_drag_there`,
  `keyboard::tests::a_word_taken_over_during_a_drag_in_the_field_ends_it`,
  `keyboard::tests::a_drag_in_a_field_ends_with_a_key_also_after_a_press_somewhere_else`,
  `keyboard::tests::a_key_that_ends_a_drag_in_a_field_clicks_nothing`,
  `keyboard::tests::a_key_that_changes_nothing_leaves_a_drag_in_a_field_alone`,
  `keyboard::tests::a_drag_in_the_text_goes_on_after_a_letter`,
  `keyboard::tests::a_click_counts_when_the_button_is_let_go_and_not_at_a_letter_before_that`,
  `keyboard::tests::a_key_during_a_drag_in_a_field_is_like_one_after_it`.
- Backreferences and looking around: `app::find_bar::tests::backreferences_and_regex_are_switched_together`,
  `app::find_bar::tests::backreferences_and_looking_around_find_what_they_describe`,
  `app::find_bar::tests::replacing_with_backreferences_expands_the_groups`,
  `app::find_bar::tests::without_the_option_a_backreference_is_still_an_error`,
  `find::tests::both_engines_agree_on_line_endings_and_empty_matches`,
  `find::tests::both_engines_agree_without_backreferences`,
  `find::tests::a_replacement_is_read_alike_with_and_without_backreferences`,
  `find_bar::ui_tests::the_button_for_backreferences_finds_a_doubled_word`.
- A search that takes too long: `find_bar::ui_tests::a_search_that_takes_too_long_says_so`,
  `stress::a_search_with_backreferences_that_backtracks_for_ever_stops`,
  `stress::a_search_with_backreferences_for_very_many_slow_matches_stops`.
- Finding: `app::find_bar::tests::incremental_find_reveals_first_match_and_counts`,
  `find_bar::tests::find_query_selects_the_match_in_the_editor`,
  `find_bar::tests::find_next_scrolls_back_to_the_only_match`,
  `app::find_bar::tests::find_next_and_prev_cycle_with_wraparound`,
  `app::find_bar::tests::a_search_starts_at_the_selection_or_the_caret`,
  `app::find_bar::tests::a_search_never_takes_a_part_of_a_match`,
  `app::find_bar::tests::replace_goes_on_at_the_top`,
  `app::find_bar::tests::replace_takes_the_empty_match_that_is_shown`,
  `keyboard::tests::next_and_replace_start_at_the_caret`,
  `tests::find_and_text_operations_go_by_what_was_selected_with_clicks`,
  `app::find_bar::tests::find_next_gets_past_empty_matches_and_goes_on_at_the_top`,
  `find_bar::tests::next_and_prev_get_past_a_match_inside_a_two_byte_ending`,
  `find_bar::tests::prev_finds_the_match_before_the_caret_if_it_is_not_selected_any_more`,
  `app::find_bar::tests::no_match_clears_current_and_navigation_is_empty`,
  `app::find_bar::tests::clearing_the_query_clears_the_count_and_the_error`, `find::tests::empty_pattern_is_a_named_error`,
  `app::find_bar::tests::an_edit_counts_the_matches_again_while_the_bar_is_open`,
  `app::tests::the_find_bar_is_right_after_any_message`,
  `app::find_bar::tests::taking_out_the_last_cr_searches_the_whole_text`,
  `app::find_bar::tests::switching_tabs_makes_find_search_the_new_document`,
  `app::find_bar::tests::a_new_document_makes_find_search_its_text`,
  `app::find_bar::tests::a_reload_and_a_closed_tab_make_find_search_the_text_that_is_there_then`,
  `shortcuts::tests::f3_and_escape_work_without_ctrl_or_cmd`,
  `tests::finding_in_text_with_a_cr_selects_the_match_and_typing_replaces_it`.
- Options: `find::tests::case_insensitive_is_the_default`,
  `find::tests::whole_word_only_matches_bounded_words`,
  `find::tests::literal_mode_escapes_metacharacters`, `find::tests::regex_anchors_are_per_line`,
  `find::tests::a_single_cr_ends_a_line_in_a_regex`,
  `find::tests::an_lf_cr_is_one_line_ending_in_a_regex`,
  `find::tests::a_match_that_is_not_empty_stays_inside_an_lf_cr`,
  `find::tests::replace_next_passes_over_the_middle_of_an_lf_cr`,
  `find::tests::matches_around_line_endings_match_the_reference`,
  `app::find_bar::tests::a_regex_finds_no_empty_line_inside_an_lf_cr`,
  `app::find_bar::tests::a_regex_finds_each_empty_line_of_an_opened_file_with_lf_cr`,
  `stress::a_long_run_of_lf_cr_is_read_only_once`,
  `app::find_bar::tests::case_sensitivity_toggle_changes_match_count`,
  `app::find_bar::tests::whole_word_toggle_restricts_matches`,
  `app::find_bar::tests::regex_toggle_enables_pattern_matching`,
  `app::find_bar::tests::a_changed_search_option_selects_the_first_match`,
  `find_bar::tests::toggling_a_search_option_reaches_the_core`.
- Errors and limits: `app::find_bar::tests::invalid_regex_shows_an_error_without_panicking`,
  `find_bar::ui_tests::the_find_bar_says_what_is_wrong_with_a_regular_expression`,
  `find::tests::huge_pattern_hits_the_size_limit_gracefully`,
  `stress::catastrophic_regex_pattern_stays_linear`.
- Replacing: `app::find_bar::tests::replace_next_replaces_moves_on_and_marks_the_tab_unsaved`,
  `find::tests::replace_next_wraps_to_the_top`,
  `app::find_bar::tests::replacing_the_only_match_reveals_the_replacement`,
  `app::find_bar::tests::replace_all_replaces_everything_in_one_undo_step`,
  `app::find_bar::tests::a_replacement_joins_neither_the_typing_around_it_nor_another_replacement`,
  `app::find_bar::tests::regex_replace_all_expands_capture_groups`,
  `find::tests::literal_replace_does_not_expand_dollar`,
  `app::find_bar::tests::replace_next_with_no_match_does_nothing`,
  `app::find_bar::tests::replace_all_with_no_match_does_nothing`,
  `app::find_bar::tests::replace_gets_past_an_empty_match`,
  `app::find_bar::tests::replace_goes_on_at_the_top_from_an_empty_match_at_the_end`,
  `app::find_bar::tests::replace_finds_a_match_that_is_not_empty_behind_an_empty_one`,
  `app::find_bar::tests::replace_gets_past_an_empty_match_after_undo`,
  `app::find_bar::tests::replace_on_each_match_is_replace_all`,
  `app::find_bar::tests::replace_goes_on_right_behind_the_new_text`,
  `app::find_bar::tests::replace_passes_over_an_empty_match_behind_any_match`,
  `app::find_bar::tests::replace_after_undo_takes_the_match_that_came_back`,
  `app::find_bar::tests::replace_undo_replace_is_replace`,
  `find::tests::replace_next_leaves_out_only_the_start_that_the_replacement_shares`,
  `app::find_bar::tests::replacing_text_with_itself_shows_it_but_changes_nothing`,
  `find_bar::tests::replace_one_rewrites_the_buffer_and_reselects`, `find_bar::tests::replace_all_rewrites_every_match`,
  `stress::replace_all_in_a_huge_document_is_undone_in_one_step`,
  `keyboard::tests::undo_and_redo_right_after_a_replacement_are_for_the_replacement`,
  `keyboard::tests::undo_does_not_go_on_from_one_replacement_to_an_older_one`,
  `keyboard::tests::after_a_change_undo_in_a_field_is_no_longer_for_the_replacement`,
  `keyboard::tests::undo_right_after_the_next_match_or_a_save_is_still_for_the_replacement`,
  `keyboard::tests::undo_after_a_replacement_without_a_match_leaves_the_typing_before_it_alone`,
  `keyboard::tests::undo_right_after_a_replacement_leaves_the_typing_before_it_alone`,
  `keyboard::tests::escape_and_a_click_in_the_text_give_undo_to_the_text`,
  `document::tests::an_undo_step_keeps_its_number`.
- The caret and the selection after `All`:
  `find_bar::tests::replacing_all_leaves_nothing_selected_of_the_match_that_was`,
  `find_bar::tests::replacing_all_keeps_the_same_text_selected`,
  `find_bar::tests::replacing_all_leaves_the_caret_at_its_end_of_a_clicked_selection`,
  `tests::a_selection_that_begins_or_ends_inside_a_two_byte_ending_covers_it`,
  `app::find_bar::tests::replace_all_reveals_the_selection_where_it_is_afterwards`,
  `find::tests::replace_all_moves_the_selection_along`,
  `find::tests::replace_all_moves_a_place_as_the_text_around_it`,
  `text_editor::tests::rewrites_in_place_keep_the_scroll_position`.
- Going to a line: `app::find_bar::tests::go_to_line_reveals_a_clamped_caret_without_opening_the_bar`,
  `find::tests::goto_line_clamps_both_ends`, `find_bar::tests::go_to_line_moves_the_editor_cursor`,
  `tests::the_status_bar_and_go_to_line_count_the_editors_lines_in_text_with_a_cr`,
  `find_bar::tests::go_to_line_scrolls_back_to_the_line_of_the_caret`,
  `tests::line_numbers_follow_the_editor_where_the_text_alone_does_not_tell`,
  `find_bar::tests::non_numeric_go_to_input_is_ignored`.
- The buttons, and Enter in each field: `ui_tests::each_button_and_list_sends_the_message_for_its_command`,
  `find_bar::ui_tests::enter_in_a_field_does_what_the_field_is_for`.
- No test: F3 with the bar closed searches for the last search text.
- No test: that `Replace` does not build a new text. It counts the matches in the whole text anyway, so the
  time does not show it.
- No test: the wording of the count, and the selected match being drawn while the cursor is in the
  find bar.
- First contact: `evals/find-and-replace.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #224 | Ctrl+Z right after `Replace` or `All` takes the replacement back, also with the cursor in a field of the find bar | accepted |
| #224 | "Right after" lasts until a field, the text or the tab changes, or the bar is opened anew. After several replacements in a row, each Ctrl+Z takes back one, and Redo brings them back. One Ctrl+Z more goes on with what was typed in the field, and from then on Redo there is for the field | accepted |
| #281 | After `All`, a match that was selected is no longer selected, and nothing else is selected in its place | accepted |
| #331 | `All` keeps a selection that was made with a double-click or a triple-click | accepted |
| #616 | Find, replace and go to line in the core are in a file of their own, `crates/core/src/app/find_bar.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code, and a new one holds that a changed search option selects the first match | accepted |
| #282 | When Ctrl+F, Ctrl+H, Ctrl+G or the `Find` button moves the cursor into a field, the text there is selected, so that typing replaces it | accepted |
| #231 | `Next`, `Prev` and `Replace` start at the caret or at what is selected, and not at the top of the text | accepted |
| #231 | Ctrl+F takes over newly selected text also while the bar is open | accepted |
| #379 | In a regular expression, `^` and `$` also see the end of a line at a single carriage return, and `.` stops there. In `\r\n`, `$` matches before the two and not between them | accepted |
| #508 | Ctrl+H takes over newly selected text while the bar is open, as Ctrl+F does | accepted |
| #497 | After `Replace` replaced an empty match, as `$` finds it, an empty match right behind the inserted text is passed over, as `Next` does with an empty match that is selected | accepted |
| #514 | `Replace` always goes on right behind the new text, and always passes over an empty match there, as `All` and the count do | accepted |
| #520 | `Replace` hands over the exact place it changed, without comparing the texts, so that after Undo the caret is behind the match that came back, also between equal letters | accepted |
| #541 | After a look at another tab, Ctrl+F and Ctrl+H still leave the search text alone if what is selected is the match that the search found | accepted |
| #547 | After `Replace` of the last match, Ctrl+F and Ctrl+H leave the search text alone, although the new text is selected | accepted |
| #530 | With the button still down after a double-click in a field, a key that changes the text there no longer makes the app close at the next move of the pointer. Such a key ends the selecting with the pointer, as letting go of the button does | accepted |
| #544 | After a tap on a field with a finger, what is typed goes only into that field and not into the text too | accepted |
| #605 | In a file with old Mac line endings, `Go` scrolls back to the line also if the caret is already in it, as it does with other line endings | accepted |
| #616 | What the app does with the bar for find, replace and go to line is in a file of its own, `crates/iced/src/find_bar.rs`, with its tests (ADR-0280). The app does the same as before. The tests move with the code. Three are new and two check more, because no test noticed if a key for a field did nothing right after the bar was closed, if the text after the last `Replace` counted as selected by the user, if a button or Enter in a field did something else, or if the bar did not say what is wrong with a regular expression | accepted |
| #475 | In a regular expression, an empty match between the `\n` and the `\r` of a `\n\r` that is one line ending is left out, by `Next`, `Prev`, the count, `Replace` and `All`. So `^$` finds no empty line there | accepted |
| #535 | `Replace` changes the text in place and no longer builds a new one. The result, the undo step, and the selected match are the same (ADR-0307) | accepted |
| #701 | While the find bar is open, a key in the text counts the matches only in the lines it touched, unless `.*` is on. The number is the same as before, and typing in a very long text no longer waits for a search of all of it (ADR-0305) | accepted |
| #701 | While the find bar is open and `.*` is on, a key in the text counts the matches only in the lines it touched, if the search surely stays within one line, as `\d+` and `^#` do. Any other, such as `\s+` or `[^x]`, still searches the whole text (ADR-0305) | accepted |
| #64 | The find bar has a button `\1` right of `.*`, off at first. Switching it on also switches `.*` on, and the search then knows backreferences such as `\1` and looking around such as `(?=…)` and `(?<!…)`. Switching `.*` off switches `\1` off too. With it on, each key in the text searches the whole text again, and a search that takes too long stops, shows `⚠ The search takes too long` in place of the count, and changes nothing. With it off, search works as before (ADR-0031, ADR-0355) | accepted |
