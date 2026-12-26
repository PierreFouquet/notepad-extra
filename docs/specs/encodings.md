# Encodings

Status: accepted
Issue: #157, #50, #59, #103, #126

An encoding is the way letters are stored as bytes. The app recognises it when a file is opened,
keeps it when the file is saved, and never loses a letter by saving in one that does not have it.

## Contract

### Opening

- The encoding is recognised in this order (ADR-0035): a mark at the start of the file (a BOM) for
  UTF-8, UTF-16 LE or UTF-16 BE; then valid UTF-8; then a guess from the bytes. When nothing fits
  better, the guess is Windows-1252 (ADR-0144).
- Every file opens, even a binary one (ADR-0034). Bytes that mean nothing in the encoding are shown
  as `�`.
- An empty file is UTF-8.
- The status bar shows the encoding of the active tab. Each tab has its own.
- The list there offers `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`, `Windows-1252`,
  `ISO-8859-2`, `ISO-8859-15`, `Shift_JIS` and `GBK`. A file recognised as another encoding shows
  that one's name. A UTF-16 file without a BOM that was reopened shows `UTF-16LE` or `UTF-16BE`.

### Bytes that cannot be read

- When a file with such bytes is read, a message says so in place of the status bar, for example
  `Error: Parts of “notes.txt” could not be read and show as �. If the encoding is wrong, close this
  message and choose another one under “Reopen as…”.` This also holds for `Reload`.
- A save would write the `�` into the file, and the bytes would be lost. So the first save asks:
  `Parts of “notes.txt” could not be read. Overwrite it and lose them?` with `Overwrite`,
  `Save As…` and `Cancel` (ADR-0224). `Save` in the question about closing a tab and `Save all` when
  quitting ask the same.
- If another program has changed the file as well, there is still one question, and it names both:
  `“notes.txt” changed on disk since you opened it, and parts of it could not be read. Overwrite
  it?`
- The bytes are in the file and not in the text. So the app asks even if nothing was edited, and also
  after every `�` was removed, after Undo and after `Keep mine`.
- After the save, the file holds what the tab holds, and the next save does not ask.
- `Reopen as…` in an encoding that fits ends it too, and so does a `Reload` that can read everything.
- An open question goes away when the file is read again or an earlier save of it is done; see
  [changes from outside](changes-from-outside.md).
- `Save As…` under another name does not ask, because the bytes stay in the old file. If the user picks
  the same file, the app asks as for `Save`, also when the file was picked by another path, for example
  through a link. Only a hard link, a second name of the same file, is not recognised.
- A `�` that is really in the file is an ordinary character. Nothing asks because of it.

### Saving in another encoding

- Choosing an encoding in the list changes how the file is saved next time. The text, the line
  ending and the file stay as they are until then, and the tab is unsaved.
- This also works in an `Untitled` tab.
- Unless another encoding is chosen, a file that had a BOM keeps it when it is saved, and one
  without does not get one.
- If the text has characters that the encoding does not have, the save is refused (ADR-0036). The
  file stays untouched, the tab stays unsaved, and the message names the encoding and how many
  characters it is about, for example
  `Error: Cannot save as Windows-1252: 2 character(s) not representable`.
- UTF-8 and UTF-16 have every character, so a save in one of them is never refused for this reason.

### Reading the file again

- `Reopen as…` in the status bar is for a file that was recognised wrongly (ADR-0038). It reads the
  file from the disk again in the chosen encoding.
- It offers the same nine encodings.
- If the bytes are not valid in the chosen encoding, it is refused and the text stays (ADR-0037).
  The message says so, for example
  `Error: Cannot reopen as UTF-8: 1 byte sequence(s) not valid UTF-8`.
- `Windows-1252`, `ISO-8859-2` and `ISO-8859-15` have a meaning for every byte, so they are never
  refused.
- Afterwards the tab is not unsaved, and its undo history is empty.
- In an `Untitled` tab it does nothing.

### Known problems

- #212: `Reopen as…` in a tab with unsaved edits throws them away without asking, and Undo does not
  bring them back.
- #240: the message about bytes that could not be read goes away when the next file is opened. If
  several files are opened together, only the last one can show it. The question before the save comes
  all the same.
- #299: a file in an encoding that is not in the list cannot be corrected if it was recognised
  wrongly. The list is to get longer (ADR-0143).
- #288: a save as `Shift_JIS` writes `¥` as `\`, `‾` as `~` and `−` as `－`, and says nothing.

## Out of scope

- Showing the bytes of a file (ADR-0034).
- A setting for the encoding of new files.

## Acceptance

- Recognising: `encoding::tests::empty_bytes_decode_as_utf8`,
  `encoding::tests::plain_utf8_decodes_without_bom`,
  `encoding::tests::utf8_bom_is_detected_and_stripped`,
  `encoding::tests::utf16_le_round_trips_with_bom`,
  `encoding::tests::utf16_be_round_trips_with_bom`,
  `tests::opening_utf16_le_bom_bytes_decodes_and_status_names_the_encoding`.
- Every file opens: `encoding::tests::arbitrary_binary_opens_without_error`,
  `encoding::tests::decode_never_panics`,
  `tests::opening_non_utf8_bytes_opens_lossily_without_error`.
- Bytes that cannot be read: `encoding::tests::a_decode_says_whether_it_replaced_something`,
  `encoding::tests::a_lossy_decode_is_one_that_a_strict_decode_refuses`,
  `app::tests::a_file_with_unreadable_bytes_says_so_when_it_is_read`,
  `app::tests::saving_over_unreadable_bytes_asks_first_and_only_once`,
  `app::tests::closing_and_quitting_ask_before_they_save_over_unreadable_bytes`,
  `app::tests::only_a_save_or_reading_the_file_again_ends_the_asking`,
  `app::tests::save_as_asks_about_unreadable_bytes_only_for_the_same_file`,
  `tests::save_as_onto_the_same_file_by_another_path_asks_too`,
  `tests::save_as_compares_only_with_the_file_of_its_own_tab`,
  `tests::save_as_gives_a_file_that_could_be_read_the_name_that_was_picked`,
  `app::tests::a_changed_file_is_never_overwritten_without_an_answer`,
  `tests::a_file_with_unreadable_bytes_says_so_and_asks_before_a_save`,
  `tests::a_large_file_with_unreadable_bytes_says_so_once_it_is_open`,
  `tests::one_question_names_both_reasons_not_to_overwrite_a_file`,
  `tests::the_overwrite_question_says_what_is_true_of_its_own_file_and_not_of_the_active_tab`,
  `tests::reading_a_file_again_takes_back_the_question_about_overwriting_it`,
  `tests::reading_another_file_again_leaves_the_overwrite_question`,
  `tests::a_refused_reopen_leaves_the_overwrite_question`,
  `tests::a_finished_save_takes_back_the_question_of_a_second_save`,
  `tests::a_finished_save_as_takes_back_the_question_about_the_old_file`,
  `tests::a_close_or_quit_goes_on_when_a_finished_save_takes_back_its_question`,
  `ui_tests::a_narrow_window_shows_every_answer_of_the_overwrite_question`,
  `ui_tests::a_long_error_leaves_room_for_its_close_button`,
  `tests::a_reload_can_find_bytes_that_the_tab_could_not_have_before`.
- The list: `encoding::tests::options_match_table`.
- Saving: `app::tests::set_encoding_on_a_clean_titled_tab_converts_and_dirties`,
  `app::tests::set_encoding_on_a_dirty_tab_converts_and_threads_into_the_next_save`,
  `app::tests::set_encoding_on_an_untitled_buffer_converts`,
  `app::tests::convert_then_save_clears_the_dirty_marker`,
  `encoding::tests::utf8_bom_flag_controls_the_signature`,
  `encoding::tests::windows_1252_round_trips_via_forced_decode`,
  `encoding::tests::iso_8859_variants_round_trip`, `encoding::tests::shift_jis_and_gbk_round_trip`.
- A refused save: `encoding::tests::lossy_legacy_save_is_blocked_with_a_named_error`,
  `encoding::tests::lossy_count_is_accurate`, `encoding::tests::unicode_targets_never_reject`.
- Reading again: `app::tests::reopen_as_on_a_titled_tab_re_reads_the_bytes`,
  `app::tests::reopen_as_on_an_untitled_buffer_is_a_no_op`,
  `tests::reloading_bytes_redecodes_the_active_tab_under_the_chosen_encoding`,
  `tests::reloading_bytes_invalid_in_the_chosen_encoding_is_blocked`,
  `encoding::tests::decode_strict_accepts_valid_bytes_and_strips_bom`,
  `encoding::tests::decode_strict_blocks_invalid_utf8`,
  `encoding::tests::a_replacement_character_in_the_file_does_not_count_as_malformed`,
  `encoding::tests::decode_strict_blocks_odd_length_utf16`,
  `encoding::tests::decode_strict_never_blocks_a_total_single_byte_code_page` (only for
  Windows-1252), `encoding::tests::utf16_reopened_without_a_bom_saves_without_adding_one`.
- No test: a file recognised as an encoding outside the list shows that one's name.
- No test: `Save As` to a new file does not wait for the drive of the old one. A test would need a drive
  that does not answer.
- No test: a refused save leaves the file on the disk as it was, through the whole app.
- No test: choosing another encoding leaves the line endings as they are (#267).
- First contact: `evals/encodings.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #214 | The app remembers that a file held bytes it could not read, says so, and asks before the first save, because saving would write `�` into the file. It uses the existing question card (ADR-0224). `Reopen as…` no longer counts a `�` that is really in the file as unreadable | accepted |
| #214 | What the user sees: the message takes the place of the status bar, as errors do, and a long one leaves room for its `×`. If another program has changed the file as well, one question names both reasons. In a narrow window, the answers of this question move to a second line | proposed |
| #214 | The app goes on asking until the file is saved or read again. Undo, `Keep mine` and removing every `�` do not end it | proposed |
| #214 | `Save As…` onto the same file asks too before bytes that could not be read are lost (ADR-0224) | accepted |
