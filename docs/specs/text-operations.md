# Text operations

Status: accepted
Issue: #157, #54, #137, #153, #165

Fourteen ready-made changes to text, such as sorting lines or changing capitals, in the list
`Text ops…`.

## Contract

### Using it

- The list has four groups. Their headings do nothing when they are chosen.
- Sort: `Sort Lines A→Z`, `Sort Lines Z→A`, `Sort Lines A→Z (ignore case)`,
  `Sort Lines Z→A (ignore case)`.
- Lines: `Reverse Lines`, `Remove Duplicate Lines`, `Remove Blank Lines`.
- Case: `UPPERCASE`, `lowercase`, `Title Case`, `tOGGLE cASE`.
- Whitespace: `Trim Trailing Whitespace`, `Tabs → Spaces`, `Spaces → Tabs`.
- Choosing an entry runs it at once on the active tab.

### What it changes

- With a selection, an operation changes the selection. Without one, it changes the whole text
  (ADR-0029).
- The operations on lines, which are those under Sort and Lines and `Trim Trailing Whitespace`,
  always work on whole lines. A line that is partly selected counts as selected. If the selection
  ends at the start of a line, as after Shift+Down, that line does not count.
- All others change exactly the selected characters.
- Afterwards the changed text is selected, and the caret is at the same end of it as before. After a
  double-click or a triple-click, it goes to the end.
- The line ending of the last line is only selected if it was before, or if that line is empty now and
  others are selected with it. So the next operation works on the same lines.
- If nothing was selected, nothing is selected afterwards. The caret stays in the line with the same
  number, at the same place in that line (ADR-0252). If the line is shorter now, the caret is at its
  end. If there are fewer lines now, the caret is in the last one.
- That place is counted in letters, as the arrow keys count them. So the caret is never inside an
  emoji, or between a letter and its accent.
- So after sorting or reversing lines, the caret can be beside other text. The same is true if lines
  above it are removed. All lines below them move up, but the caret keeps its line number. It is then
  beside text that was further down before.
- If the text before the caret gets longer or shorter in its line, as with `Tabs → Spaces`, the caret
  moves along with it. If spaces on both sides of the caret become one tab, the caret is in front of
  the tab.
- If nothing is left to select, as when `Remove Blank Lines` removes all selected lines, nothing is
  selected, and the next operation works on the whole text.
- Each operation is one step for Undo.
- An operation that finds nothing to change does not add a step and does not make the tab unsaved.
- The count in the find bar follows the changed text.

### Lines

- Sorting goes by the Unicode numbers of the characters, not by the rules of a language: `Z` comes before
  `a`, and `é` after `z`. With `(ignore case)`, `a` and `A` are the same (ADR-0147).
- `(ignore case)` only affects the order. The lines keep their capitals.
- If the text ends with a line ending, it still does afterwards. That last line ending does not
  count as an empty line.
- At the end of a text without a final line ending, an empty line that an operation leaves there counts as
  the line ending of the line before it (ADR-0146). So a second operation can leave that empty line out, and
  it does not come back to the top, as `Reverse Lines` run twice shows. A selection that reaches the end of
  such a text works the same way.
- A single carriage return ends a line too, as in files from the classic Mac OS. The lines are those
  that the editor shows when the file is opened (ADR-0223).
- No line ending is converted. When lines change places, the line endings stay where they are. A line
  that is removed takes its own line ending with it. If the last line has none and is removed, the
  line ending before it goes.
- `Remove Duplicate Lines` keeps the first of each and leaves the order as it was. Lines are the
  same only if every character is, including capitals and spaces.
- `Remove Blank Lines` removes lines that are empty or hold only whitespace.

### Case

- `Title Case` writes the first letter of each word as a capital and the others small: `don't stop`
  becomes `Don't Stop`.
- `tOGGLE cASE` swaps capital and small letters.
- All four work for the letters of every script that has capitals. The text can become longer: `ß`
  becomes `SS`.

### Whitespace

- `Trim Trailing Whitespace` removes spaces and tabs at the end of each line.
- `Tabs → Spaces` writes four spaces for each tab, wherever it is.
- `Spaces → Tabs` writes a tab for every four spaces in a row, wherever they are. One to three
  spaces that are left over stay.

### Known problems

- #300: the width of four cannot be changed, neither here nor for a tab on the screen (ADR-0266). It
  should be a preference (ADR-0148).
- #357: in a text with both kinds of line endings, an operation can put an empty line between a
  carriage return and a line break. That line is gone when the file is saved and opened again. An
  `LF` file then also counts as `CRLF`, so the next save changes every line ending.

## Out of scope

- Sorting `10` after `9`.
- Lining up text at tab stops, and joining or splitting lines.
- Indenting lines. That is done with [Tab and Shift+Tab](keyboard-shortcuts.md#tab-and-shifttab).

## Acceptance

- The list: `toolbar::tests::every_text_operation_in_the_list_does_what_it_says_and_headers_do_nothing`.
- What it changes: `textops::tests::selection_scopes_the_op_and_line_ops_widen_to_whole_lines`,
  `textops::tests::a_line_op_leaves_out_a_line_the_selection_ends_at_the_start_of`,
  `textops::tests::line_ops_change_exactly_the_lines_with_a_selected_character`,
  `textops::tests::an_empty_last_line_is_still_selected_for_the_next_operation`,
  `textops::tests::reversing_selected_lines_twice_brings_them_back`,
  `textops::tests::character_op_touches_exactly_the_selection`,
  `app::text_operations::tests::text_operation_rewrites_the_whole_document_and_marks_it_dirty`,
  `app::text_operations::tests::text_operation_on_a_selection_reveals_the_transformed_span`,
  `app::text_operations::tests::whole_document_text_operation_does_not_reveal_a_selection`,
  `app::text_operations::tests::text_operation_is_a_single_undo_step_that_restores_exactly`,
  `app::text_operations::tests::a_text_operation_that_changes_nothing_records_nothing`,
  `app::find_bar::tests::a_text_operation_clears_the_old_find_highlight`,
  `app::tests::a_change_of_the_text_reaches_the_editor_and_the_search`,
  `app::tests::the_find_bar_is_right_after_any_message`,
  `tests::a_text_operation_on_a_selection_in_text_with_a_cr_changes_the_selected_text`,
  `tests::a_text_operation_changes_only_the_word_or_line_that_was_clicked`,
  `tests::a_line_operation_keeps_whole_lines_selected_for_the_next_one`,
  `tests::a_word_selection_made_longer_with_the_keyboard_counts_in_full`,
  `tests::find_and_text_operations_go_by_what_was_selected_with_clicks`,
  `textops::tests::reversed_and_out_of_range_selection_never_panics`,
  `textops::tests::empty_document_is_left_empty`.
- The caret at its end of the selection:
  `textops::tests::a_selection_made_backwards_is_given_back_backwards`,
  `text_editor::tests::rewrites_in_place_keep_the_scroll_position`.
- The caret without a selection:
  `tests::a_text_operation_leaves_the_caret_in_the_line_with_the_same_number`,
  `textops::tests::without_a_selection_the_caret_keeps_its_line_number_and_place`,
  `textops::tests::the_caret_goes_to_its_place_in_any_text`,
  `text_editor::tests::rewrites_in_place_keep_the_scroll_position`.
- Lines: `textops::tests::sort_ascending_and_descending`,
  `textops::tests::sort_preserves_a_single_trailing_newline_like_coreutils`,
  `textops::tests::case_insensitive_sort_folds_case_but_keeps_original_casing`,
  `textops::tests::reverse_lines`,
  `textops::tests::remove_duplicate_lines_keeps_first_occurrence_and_order`,
  `textops::tests::remove_blank_lines_drops_empty_and_whitespace_only`,
  `textops::tests::removing_only_blank_lines_leaves_none_of_them_behind`,
  `textops::tests::removing_blank_lines_at_the_end_leaves_no_empty_line`,
  `textops::tests::removing_selected_blank_lines_matches_split_and_join`.
- Lines that end in a carriage return: `app::text_operations::tests::a_text_operation_ends_a_line_at_a_single_cr`,
  `app::text_operations::tests::a_text_operation_on_a_selection_ends_a_line_at_a_single_cr`,
  `app::text_operations::tests::removing_lines_leaves_the_endings_of_the_others_alone`,
  `app::text_operations::tests::a_line_removed_from_a_selection_takes_its_ending_with_it`,
  `textops::tests::a_line_ending_that_was_not_selected_is_not_selected_afterwards`,
  `textops::tests::a_cr_file_is_treated_like_an_lf_file`,
  `tests::a_line_operation_sees_the_lines_the_editor_shows`,
  `tests::buffer_sync::the_buffer_always_holds_the_documents_text`.
- Case: `textops::tests::case_conversions`, `textops::tests::title_case_uses_word_boundaries`,
  `textops::tests::toggle_case_handles_multi_char_mappings`.
- Whitespace: `textops::tests::trim_trailing_whitespace_per_line`,
  `textops::tests::tabs_and_spaces_round_trip_for_pure_indentation`,
  `textops::tests::spaces_to_tabs_leaves_a_short_remainder_as_spaces`.
- No test: `Tabs → Spaces` and `Spaces → Tabs` in the middle of a line.
- First contact: `evals/text-operations.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #227 | An operation on lines leaves out a line that the selection only touches at its start | accepted |
| #235 | A single carriage return ends a line for the operations too, and the line endings stay as they are | accepted |
| #344 | An operation on the whole text that keeps all lines leaves the caret at its place in its line, or at the end of the line if that is shorter now | accepted |
| #344 | After sorting, reversing or removing lines of the whole text, the caret is in the line with the same number as before | accepted |
| #339 | If only blank lines at the end of a text without a final line ending are selected, `Remove Blank Lines` leaves no empty line behind | accepted |
| #466 | After an operation on a selection, the caret is at the same end of it as before, so the view stays there | accepted |
| #340 | If an operation leaves an empty line at the end of what was selected, the next one works on that line too, except at the end of a text without a final line ending | accepted |
| #263 | What has to happen after a command changed the text is written down in one place for Undo, Redo, `Replace`, `All` and the text operations. The app does the same as before | accepted |
| #616 | The text operations in the core are in a file of their own, `crates/core/src/app/text_operations.rs`, with their tests (ADR-0280). The app does the same as before. No new test: the tests move with the code | accepted |
| #507 | At the end of a text without a final line ending, an empty line that an operation leaves there counts as the line ending of the line before it (ADR-0146). So a second operation cannot bring that empty line back to the top, and `Reverse Lines` or `Sort Lines` can drop it. A selection that reaches the end of such a text works the same way | accepted |
| #300 | The controls bar has a dropdown `Tab width:` after `Language:`, with `2`, `4` and `8`. It starts at 4, is remembered, and holds for every tab. It sets how many spaces `Tabs → Spaces` and `Spaces → Tabs` count for a tab, how wide a tab looks in the editor, and how many spaces Shift+Tab takes away for one level. Changing it changes no text | accepted |
