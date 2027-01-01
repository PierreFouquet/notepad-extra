# Status bar

Status: accepted
Issue: #157, #37, #50, #55, #97, #126

The line at the bottom of the window. It says where the caret is, how long the text is, and how the
file is stored. An error is shown there too.

## Contract

### What it shows

- On the left, from left to right: `Ln 4, Col 25`, `Sel 5`, `79 chars`, `11 words`, `6 lines`.
- `Sel` shows only while something is selected (ADR-0059). The other values are always there
  (ADR-0216).
- On the right: the language, the line ending as `LF` or `CRLF`, the encoding, and `Reopen as…`.
- Everything is about the active tab, and changes at once when the user types, moves the caret,
  selects, undoes, searches or goes to another tab.
- In a window too narrow for one row, the right part moves to a second row (ADR-0056).

### How it counts

- Lines and columns start at 1. The lines are always those of the numbers beside the text, also where
  a line ends in a single carriage return, as in files from the classic Mac OS (ADR-0223).
- Columns, the selection and `chars` count characters, not bytes. `é` is one, and a tab is one. Some
  symbols that look like one character, such as a flag, are made of several and count as several.
- A line break counts as one character, even in a `CRLF` file (ADR-0021).
- `Sel` is the same number whichever way the selection was made.
- An empty document has `0 chars`, `0 words` and `1 lines`. Text that ends with a line break has an
  empty last line, which is counted.
- Words follow the Unicode rules (ADR-0022): `don't` is one word, `a,b,c` is three, punctuation on
  its own is none, and in Chinese or Japanese each ideograph is one.
- The counts are for the whole document, even while something is selected.

### What can be used there

- The encoding is a dropdown. Choosing another one converts the file at the next save and marks the
  document as unsaved.
- `Reopen as…` is a dropdown that reads the file again in another encoding. It does nothing in a tab
  that was never saved.
- The two are separate because one changes the file and the other only how it is read (ADR-0038).
  The rules for both are in the spec for encodings.
- The language and the line ending are only shown. The language is changed in the controls bar.

### Errors

- When something fails, such as opening or saving a file, `Error: …` takes the place of the whole
  bar, with `×` at the end.
- It stays until the user presses `×`, or types, deletes or pastes in the text, or a later open, save
  or reload works. Moving the caret, Undo and the text operations do not remove it.
- The `×` works when the message has been on the screen for half a second (ADR-0273).
- An error never changes a document.

### Known problems

- #245: one line reads `1 lines`, one word `1 words` and one character `1 chars`.

## Out of scope

- Hiding the counts, or choosing what the bar shows.
- Counting the words or lines of the selection.
- Changing the line ending.
- The size of the file, its path, or whether it can be written.

## Acceptance

- Nothing squeezed in any width: `status_bar::ui_tests::the_status_bar_squeezes_nothing_in_any_width`,
  `status_bar::ui_tests::the_status_bar_has_two_rows_in_a_narrow_window`.
- Position and counts: `status::tests::empty_document_starts_at_line_one_column_one`,
  `status::tests::caret_reports_one_based_line_and_column`,
  `status::tests::column_counts_characters_not_bytes`,
  `status::tests::selection_length_counts_characters_and_is_order_independent`,
  `status::tests::document_length_and_line_count`, `status::tests::word_count_is_unicode_aware`,
  `document::tests::a_sign_that_ends_a_word_does_so_between_any_two_neighbours`,
  `status::tests::trailing_newline_counts_a_final_empty_line`,
  `status::tests::a_selection_around_the_caret_counts_in_full`,
  `status_bar::tests::status_reports_the_caret_line_and_column`, `status_bar::tests::status_reports_the_selection_length`,
  `status_bar::ui_tests::the_status_bar_says_how_much_is_selected`,
  `status_bar::tests::a_double_clicked_word_and_a_triple_clicked_line_count_in_the_status_bar`.
- The lines beside the text:
  `tests::the_status_bar_and_go_to_line_count_the_editors_lines_in_text_with_a_cr`,
  `tests::line_numbers_follow_the_editor_where_the_text_alone_does_not_tell`,
  `tests::buffer_sync::the_buffer_always_holds_the_documents_text`.
- Always up to date: `tests::readouts_follow_caret_moves_edits_and_undo`,
  `tests::readouts_follow_a_tab_switch`, `tests::readouts_follow_a_find_reveal`,
  `tests::readouts_follow_language_and_encoding_changes`, `status_bar::tests::status_follows_go_to_line`.
- Fast in a large document: `status_and_dirty_on_a_200k_line_document_cost_nothing_per_message`,
  `an_edit_in_a_very_long_line_counts_only_the_words_around_it`.
- Language, line ending and encoding: `status::tests::eol_encoding_and_language_pass_through`,
  `status_bar::tests::status_reflects_language_eol_and_encoding_after_load`,
  `opening::tests::opening_utf16_le_bom_bytes_decodes_and_status_names_the_encoding`,
  `status_bar::tests::set_encoding_on_an_untitled_tab_converts_and_marks_dirty`.
- Errors: `opening::tests::a_failed_read_shows_an_error_without_touching_docs`,
  `status_bar::tests::a_real_edit_clears_the_error_banner_but_a_cursor_move_does_not`,
  `status_bar::tests::dismissing_the_error_restores_the_status_row_without_touching_the_doc`.
- After the start: `status_bar::ui_tests::the_status_bar_is_right_immediately_after_the_start`.
- Each value in its place: `status_bar::ui_tests::the_status_bar_shows_each_value_in_its_place`.
- In a narrow window: `status_bar::ui_tests::the_status_bar_has_two_rows_in_a_narrow_window`.
- Half a second before the `×` works: `pause::tests::no_button_does_anything_before_the_pause_is_over`,
  `pause::tests::an_error_in_the_place_of_another_one_has_a_new_pause`.
- No test: the order of the values in the row.
- First contact: `evals/status-bar.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #155 | In text with single carriage returns, the status bar and `Go to line:` count the lines that the editor shows | accepted |
| #305 | The app ignores an answer that comes within about half a second after a question or message with buttons appears (ADR-0273). That is so for the `×` of an error too | accepted |
| #616 | The row at the bottom of the window is in a file of its own, `crates/iced/src/status_bar.rs`, with its tests (ADR-0280). The app does the same as before. The tests move with the code. Three are new, because no test noticed if the row did not wrap in a narrow window (ADR-0056), if it did not show how much is selected, or if it showed one value in the place of another | accepted |
| #703 | An edit in a very long line counts only the words around it again, and no longer the whole line. The number of words is the same (ADR-0306) | accepted |
