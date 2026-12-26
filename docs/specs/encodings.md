# Encodings

Status: accepted
Issue: #157, #50, #59, #103, #126

An encoding is the way letters are stored as bytes. The app recognises it when a file is opened,
keeps it when the file is saved, and never loses a letter by saving in one that does not have it.

## Contract

### Opening

- The encoding is recognised in this order (ADR-0248): a mark at the start of the file (a BOM) for
  UTF-8, UTF-16 LE or UTF-16 BE; then valid UTF-8; then a guess from the bytes. When nothing fits
  better, the guess is Windows-1252 (ADR-0144).
- A file that ends in the middle of a letter, as a log can while it is being written, is still UTF-8 if
  an earlier letter is not ASCII, such as `ü` or `日`. The cut letter is shown as one `�`. If there is no
  earlier one, the encoding is guessed, and `Reload` finds the right one once the letter is complete.
- If a byte that is not valid UTF-8 is anywhere else, the encoding is guessed too (#462).
- Every file opens, even a binary one (ADR-0034). Bytes that mean nothing in the encoding are shown
  as `�`.
- An empty file is UTF-8 when it is opened.
- The status bar shows the encoding of the active tab. Each tab has its own.
- The list there offers `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`, `Windows-1252`,
  `ISO-8859-2`, `ISO-8859-15`, `Shift_JIS` and `GBK`. A file recognised as another encoding shows
  that one's name. A UTF-16 file without a BOM that was reopened shows `UTF-16LE` or `UTF-16BE`.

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
- Characters that the encoding would replace with others count too. `Shift_JIS`, for example, would
  turn `¥` into `\`, `‾` into `~` and the minus sign `−` into `－`.
- UTF-8 and UTF-16 have every character, so a save in one of them is never refused for this reason.
- `GBK`, `Shift_JIS`, `EUC-JP` and `Big5` have every character that a file in them can be read with. So
  such a file can be saved again whatever is in it. Only a `�` is refused, because it may stand for bytes
  that could not be read (ADR-0243).
- If the text has a character that GBK itself lacks, such as `ö` or an emoji, a save in `GBK` writes
  GB 18030, which is GBK with more characters. The app does not say so, and the status bar still says
  `GBK`. This is also so if the character was just typed, or if the file had another encoding before. A
  program that only knows GBK cannot read these characters, nor a `€` in the same file.
- Characters that were not changed keep their bytes, unless the encoding has two codes for the same one. A
  code is the byte or the bytes that stand for one character. The text does not show which of the two the
  file had, so the save writes the one that ADR-0243 says. This is so for about 400 characters of
  `Shift_JIS`, 290 of `EUC-JP`, 100 of `Big5` and 20 of `GBK`. Not every program can read the code that is
  written then (#458).
- `€` is one of them: it is `80` in GBK and `A2 E3` in GB 18030. A save in `GBK` writes the second code only
  if it writes GB 18030.

### Reading the file again

- `Reopen as…` in the status bar is for a file that was recognised wrongly (ADR-0038). It reads the
  file from the disk again in the chosen encoding.
- It offers the same nine encodings.
- If the bytes are not valid in the chosen encoding, it is refused and the text stays (ADR-0037).
  The message says so, for example
  `Error: Cannot reopen as UTF-8: 1 byte sequence(s) not valid UTF-8`.
- `Windows-1252`, `ISO-8859-2` and `ISO-8859-15` have a meaning for every byte, so they are never
  refused.
- If the tab has [unsaved changes](unsaved-changes.md), it asks first:
  `“name” has unsaved changes. Loading it again will lose them.` with `Load anyway`, in red, and
  `Cancel`. There is no `Save`, because that could write wrongly read letters into the file.
- The question comes after the file has been read, so on a slow drive it takes that long to appear.
- `Load anyway` reads the file once more and replaces the text of the tab that the question names,
  even if another tab is selected. The window does not react until the file is read (ADR-0048).
  `Cancel` changes nothing.
- If the reopening is refused, it does not ask, because nothing is lost.
- If the file is very large, it asks too; see [large files](large-files.md). That question also says
  that unsaved edits will be lost, so there is only one.
- The question about unsaved changes goes away in the same cases as the one about a large file. If
  large files are waiting for an answer, it comes before them.
- Afterwards the tab is not unsaved, and its undo history is empty.
- In an `Untitled` tab it does nothing.
- `Reload`, after another program changed the file, keeps the encoding unless the bytes show a different
  one (ADR-0247); see [changes from outside](changes-from-outside.md).

### Known problems

- #323: if the tab is saved to the same file while `Reopen as…` reads it, the text that was just
  saved is replaced by the older text from the disk, and nothing says so. `Load anyway` while the tab is
  still being saved can read a file that is only half written. The tab then counts as saved, and the next
  save writes that half.
- #404: a text that was kept with `Keep mine` does not count as unsaved, so `Reopen as…` replaces it without
  asking.
- #305: in a window that is lower than about 520 px and only just wide enough for the question, a
  double click on an entry of `Reopen as…` also answers it, and the changes are lost.
- #338: after Undo has taken the changes back, the question before `Reopen as…` stays and still says
  that there are unsaved ones.
- #214: a file with a BOM that has invalid bytes shows them as `�`, and so does a UTF-8 file with the
  letter that is cut off at its end, or after `Reload` a file in UTF-16 without a BOM. Saving it writes the
  `�` in their place and says nothing.
- #450: a short Japanese text in `Shift_JIS`, such as `これは日本語です。`, can open as `windows-1251`, with
  Cyrillic letters. `Reopen as…` with `Shift_JIS` shows it as it should be.
- #468: a log in `Shift_JIS`, `GBK` or the like that is opened while its last letter is only half written
  opens as `Windows-1252`, and `Reload` keeps that when the letter is complete. `Reopen as…` corrects it then.
- #462: a UTF-8 file in which one byte does not fit opens in a wrong encoding, mostly `Windows-1252`, where
  every `ü` becomes `Ã¼`. `Reopen as…` refuses `UTF-8` for it.
- #451: a file in GB 18030 that has a `€`, but no character that only GB 18030 has, is saved with the `80`
  of GBK in the place of its `A2 E3`. `iconv` and Python cannot read that as GB 18030.
- #458: for 13 characters of `Big5` and 280 of `EUC-JP`, a save writes a code that `iconv` and Python refuse,
  even if they could read the file before, and the app does not say so. `嘅`, the Cantonese word for "of",
  is one of them, and so are `№` and the names `鄧` and `煜`. The app itself reads the file as before.
- #299: a file in an encoding that is not in the list cannot be corrected if it was recognised
  wrongly. The list is to get longer (ADR-0143). `ISO-2022-JP` is read with a half-width `ｱ` that it cannot
  save, so it needs a look before it goes in.

## Out of scope

- Showing the bytes of a file (ADR-0034).
- A setting for the encoding of new files.

## Acceptance

- Recognising: `encoding::tests::empty_bytes_decode_as_utf8`,
  `encoding::tests::plain_utf8_decodes_without_bom`,
  `encoding::tests::utf_8_that_ends_in_the_middle_of_a_letter_is_recognised`,
  `encoding::tests::a_text_in_another_encoding_that_looks_cut_off_is_not_utf_8`,
  `encoding::tests::utf8_bom_is_detected_and_stripped`,
  `encoding::tests::utf16_le_round_trips_with_bom`,
  `encoding::tests::utf16_be_round_trips_with_bom`,
  `tests::opening_utf16_le_bom_bytes_decodes_and_status_names_the_encoding`.
- Every file opens: `encoding::tests::arbitrary_binary_opens_without_error`,
  `encoding::tests::decode_never_panics`,
  `tests::opening_non_utf8_bytes_opens_lossily_without_error`.
- The list: `encoding::tests::options_match_table`.
- Saving: `app::tests::set_encoding_on_a_clean_titled_tab_converts_and_dirties`,
  `app::tests::set_encoding_on_a_dirty_tab_converts_and_threads_into_the_next_save`,
  `app::tests::set_encoding_on_an_untitled_buffer_converts`,
  `app::tests::convert_then_save_clears_the_dirty_marker`,
  `encoding::tests::utf8_bom_flag_controls_the_signature`,
  `encoding::tests::windows_1252_round_trips_via_forced_decode`,
  `encoding::tests::iso_8859_variants_round_trip`, `encoding::tests::shift_jis_and_gbk_round_trip`.
- What can be read can be saved: `encoding::tests::whatever_a_file_can_be_read_with_can_be_saved`,
  `encoding::tests::a_file_with_a_rare_character_is_saved_with_the_bytes_it_had`,
  `encoding::tests::a_save_writes_the_code_of_the_library_or_else_the_lowest`,
  `encoding::tests::a_text_with_more_than_gbk_has_is_written_as_gb_18030`,
  `encoding::tests::big5_has_codes_for_two_characters_at_once`.
- A refused save: `encoding::tests::lossy_legacy_save_is_blocked_with_a_named_error`,
  `encoding::tests::lossy_count_is_accurate`,
  `encoding::tests::a_missing_character_that_the_library_reports_as_another_one_is_counted`,
  `encoding::tests::unicode_targets_never_reject`,
  `encoding::tests::a_save_that_would_change_a_character_is_refused`,
  `encoding::tests::a_save_reads_back_as_the_same_text_or_is_refused`,
  `encoding::tests::a_save_whose_bytes_look_like_a_bom_is_not_refused`,
  `encoding::tests::an_encoding_with_one_byte_for_each_character_changes_none`.
- Reading again: `app::tests::reopen_as_on_a_titled_tab_re_reads_the_bytes`,
  `app::tests::reopen_as_on_an_untitled_buffer_is_a_no_op`,
  `tests::reloading_bytes_redecodes_the_active_tab_under_the_chosen_encoding`,
  `tests::reloading_bytes_invalid_in_the_chosen_encoding_is_blocked`,
  `tests::reading_an_open_file_again_asks_first_if_it_is_large`,
  `encoding::tests::each_way_to_decode_deals_with_bytes_that_do_not_fit`,
  `encoding::tests::decode_strict_accepts_valid_bytes_and_strips_bom`,
  `encoding::tests::decode_strict_blocks_invalid_utf8`,
  `encoding::tests::decode_strict_blocks_odd_length_utf16`,
  `encoding::tests::decode_strict_never_blocks_a_total_single_byte_code_page` (only for
  Windows-1252), `encoding::tests::utf16_reopened_without_a_bom_saves_without_adding_one`.
- Unsaved changes: `tests::reopening_asks_before_it_loses_unsaved_changes`,
  `tests::reopening_asks_about_an_encoding_that_was_picked_and_not_saved`,
  `tests::a_refused_reopening_does_not_ask_and_keeps_the_changes`,
  `tests::reopening_a_large_file_with_unsaved_changes_asks_once`,
  `tests::the_question_about_unsaved_changes_comes_before_those_about_large_files`,
  `ui_tests::the_question_before_reopening_says_what_is_lost_and_its_buttons_answer`,
  `ui_tests::a_double_click_in_the_list_of_reopen_as_does_not_answer_the_question`.
- `Reload`: the tests are in the spec for changes from outside.
- No test: a file recognised as an encoding outside the list shows that one's name.
- No test: a refused save leaves the file on the disk as it was, through the whole app.
- No test: a save in an encoding with one byte for each character does not decode the bytes again. That
  only saves time, about 10 ms at 12 MB.
- No test: a save puts its bytes together in blocks of 4 KB. That only saves time too: without the blocks, a
  text of 10 MB in `Shift_JIS` with a character in each line that the library does not write takes 4.3 s
  instead of 0.2 s.
- No test: choosing another encoding leaves the line endings as they are (#267).
- No test: `Load anyway` is red.
- First contact: `evals/encodings.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #236 | `Reopen as…` asks first if the file is very large | accepted |
| #213 | An encoding that was chosen but not saved does not change how `Reload` reads the file | accepted |
| #287 | `Reload` recognises the encoding again, as when a file is opened, unless the user chose it by hand | accepted |
| #212 | `Reopen as…` asks first if the tab has unsaved changes, like closing the tab does | accepted |
| #288 | A save is also refused if the encoding would put another character in the place of one it does not have, as `Shift_JIS` does with `¥`, `‾` and `−` | accepted |
| #425 | Whatever a file in `GBK`, `Shift_JIS`, `EUC-JP` or `Big5` can be read with can also be saved in it | accepted |
| #425 | If a character has several codes, a save writes the one that the library writes, or else the lowest, even if `iconv` cannot read that one. A text in `GBK` with a character that GBK lacks is written as GB 18030, without a warning. The status bar still says `GBK` then. A `�` is still refused. The reasons are in ADR-0243 | accepted |
| #386 | `Reload` keeps the encoding of the file, whoever chose it, unless the bytes show a different one: a new or missing BOM, UTF-8 with a letter that is not ASCII, or bytes that are not valid in the old one. This replaces the row of #287 (ADR-0247) | accepted |
| #387 | A UTF-8 file that ends in the middle of a letter still opens as UTF-8, with one `�` at the end, if an earlier letter is not ASCII (ADR-0248) | accepted |
