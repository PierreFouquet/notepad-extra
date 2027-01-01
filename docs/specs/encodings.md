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
  an earlier letter is not ASCII, such as `ü` or `日`. The cut letter is shown as one `�` and counts as
  bytes that cannot be read. If there is no earlier one, the encoding is guessed, and `Reload` finds the
  right one once the letter is complete.
- If a byte that is not valid UTF-8 is anywhere else, the encoding is guessed too (#462).
- A text in `GBK`, `Shift_JIS`, `Big5`, `EUC-JP` or `EUC-KR` that ends in the middle of a letter is recognised as
  well, unless it has only a few different letters (ADR-0267). With 20 or more different ones nearly every text is
  recognised, with fewer than five only one in five. A log that says the same thing again and again has few,
  however long it is.
- If such a text is not recognised, it opens in a wrong encoding, mostly `Windows-1252`, and `Reload` keeps that
  when the letter is complete. `Reopen as…` corrects it then for `GBK` and `Shift_JIS`. The other three are not in
  the list (#299), so the tab has to be closed and the file opened again.
- The cut letter is shown as one `�` and counts as [bytes that cannot be read](#bytes-that-cannot-be-read). So the
  app says so and asks before the first save. In all of these encodings but `GBK`, that save is then refused, and
  the message does not say that the `�` is the reason. If you have changed nothing, `Reload` helps, once the letter
  is complete. It drops your own changes, and Undo does not bring them back. To keep them, delete the `�` and save
  again. Or keep the `�` too, in a file with another name: choose `UTF-8` in the list first, and then `Save As…`.
- In a large file the guess is made from the first part, so that the file opens faster: from 1 MB of words,
  not counting those that hold only ASCII. If the rest of the file does not fit, more of it is looked at, up
  to the whole file (ADR-0259).
- When you open a file, its encoding is worked out in the background, and the window stays usable meanwhile.
  After `Open anyway` or `Load anyway` the app first tries the encoding that it found before it asked, and
  guesses again only if that does not fit.
- Every file opens, even a binary one (ADR-0034). Bytes that mean nothing in the encoding are shown
  as `�`.
- An empty file is UTF-8 when it is opened.
- The status bar shows the encoding of the active tab. Each tab has its own.
- The list there offers `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`, `Windows-1252`,
  `ISO-8859-2`, `ISO-8859-15`, `Shift_JIS` and `GBK`. A file recognised as another encoding shows
  that one's name. A UTF-16 file without a BOM that was reopened shows `UTF-16LE` or `UTF-16BE`.

### Bytes that cannot be read

- When a file with such bytes is read, a message says so in place of the status bar, for example
  `Error: Parts of “notes.txt” could not be read and show as �. If the encoding is wrong, close this
  message and choose another one under “Reopen as…”.` This also holds for `Reload`.
- A save would write the `�` into the file, and the bytes would be lost. So the first save asks:
  `Parts of “notes.txt” could not be read. Overwrite it and lose them?` with `Save As…`,
  `Overwrite` and `Cancel` (ADR-0224). `Save` in the question about closing a tab and `Save all` when
  quitting ask the same.
- If another program has changed the file as well, there is still one question, and it names both:
  `“notes.txt” changed on disk, and parts of it could not be read. Overwrite it?`
- The bytes are in the file and not in the text. So the app asks even if nothing was edited, and also
  after every `�` was removed, after Undo and after `Keep mine`.
- After the save, the file holds what the tab holds, and the next save does not ask.
- `Reopen as…` in an encoding that fits ends it too, and so does a `Reload` that can read everything.
- An open question goes away when the file is read again or an earlier save of it is done; see
  [changes from outside](changes-from-outside.md).
- `Save As`, from the toolbar or from the question, does not ask under another name, because the bytes
  stay in the old file. If the user picks the same file, the app asks as for `Save`, also when the file
  was picked by another path, for example through a link. It does not notice a second name that is not a
  link, for example a hard link or a folder that is mounted twice, and then the bytes are lost without
  a question.
- In a narrow window, the answers of the question move to a second line, and a long message leaves room
  for its `×`, so that nothing is cut off ([layout](../design/app.md#layout)).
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
- Characters that the encoding would replace with others count too. `Shift_JIS`, for example, would
  turn `¥` into `\`, `‾` into `~` and the minus sign `−` into `－`.
- UTF-8 and UTF-16 have every character, so a save in one of them is never refused for this reason.
- `GBK`, `Shift_JIS`, `EUC-JP` and `Big5` have every character that a file in them can be read with. So
  such a file can be saved again whatever is in it (ADR-0243). Only a `�` that stands for bytes that could
  not be read is refused in the last three and in `EUC-KR`, because they do not have that character. The app
  still asks first whether to overwrite the file.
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
- If the tab has [unsaved edits](unsaved-changes.md), it asks first:
  `“name” has unsaved edits. Loading it again will lose them.` with `Load anyway`, in red, and
  `Cancel`. There is no `Save`, because that could write wrongly read letters into the file.
- The question comes after the file has been read, so on a slow drive it takes that long to appear. It can
  be answered after half a second, so a double click in the list does not answer it (ADR-0273).
- `Load anyway` reads the file once more and replaces the text of the tab that the question names,
  even if another tab is selected. The window does not react until the file is read (ADR-0298).
  `Cancel` changes nothing.
- If the reopening is refused, it does not ask, because nothing is lost.
- If the file is very large, it asks too; see [large files](large-files.md). That question also says
  that unsaved edits will be lost, so there is only one.
- The question about unsaved edits goes away in the same cases as the one about a large file, and
  also when the tab has none any more, because Undo has taken them back. The file is not read again
  then. If the app is asking about something else already, it comes first (ADR-0275).
- Afterwards the tab is not unsaved, and its undo history is empty.
- In an `Untitled` tab it does nothing.
- `Reload`, after another program changed the file, keeps the encoding unless the bytes show a different
  one (ADR-0247); see [changes from outside](changes-from-outside.md).

### Known problems

- #323: if the tab is saved to the same file while `Reopen as…` reads it, the text that was just
  saved is replaced by the older text from the disk, and nothing says so. `Load anyway` while the tab is
  still being saved can read a file that is only half written. The tab then counts as unsaved, but the
  next save writes that half.
- #450: a short Japanese text in `Shift_JIS`, such as `これは日本語です。`, can open as `windows-1251`, with
  Cyrillic letters. `Reopen as…` with `Shift_JIS` shows it as it should be.
- #462: a UTF-8 file in which one byte does not fit opens in a wrong encoding, mostly `Windows-1252`, where
  every `ü` becomes `Ã¼`. `Reopen as…` refuses `UTF-8` for it.
- A large file can open in a wrong encoding if the letters that show the right one come late, for example
  after 1 MB of a table that has only a `°` in each row (ADR-0259). `Reopen as…` corrects it if the right one
  is in the list (#299).
- #451: a file in GB 18030 that has a `€`, but no character that only GB 18030 has, is saved with the `80`
  of GBK in the place of its `A2 E3`. `iconv` and Python cannot read that as GB 18030.
- #458: for 13 characters of `Big5` and 280 of `EUC-JP`, a save writes a code that `iconv` and Python refuse,
  even if they could read the file before, and the app does not say so. `嘅`, the Cantonese word for "of",
  is one of them, and so are `№` and the names `鄧` and `煜`. The app itself reads the file as before.
- #240: the message about bytes that could not be read goes away when the next file is opened. If
  several files are opened together, only the last one can show it. The question before the save comes
  all the same.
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
  `opening::tests::opening_utf16_le_bom_bytes_decodes_and_status_names_the_encoding`.
- Guessing from the first part:
  `encoding::tests::a_text_is_recognised_in_every_encoding_and_a_long_one_too`,
  `encoding::tests::a_sign_before_the_letters_does_not_decide_the_encoding`,
  `encoding::tests::a_guess_that_does_not_fit_the_rest_of_the_file_is_not_taken`,
  `encoding::tests::a_guess_that_does_not_fit_is_made_again_from_twice_as_much`,
  `encoding::tests::owned_and_borrowed_decoders_agree`,
  `stress::the_guess_for_a_large_file_looks_only_at_its_first_part`.
- In the background, and not twice: `opening::tests::opening_a_file_does_not_hold_up_the_window`,
  `opening::tests::a_file_is_read_only_after_the_window_has_gone_on`,
  `opening::tests::a_yes_does_not_guess_the_encoding_of_the_file_again`.
- Ending in the middle of a letter: `encoding::tests::a_text_that_is_cut_off_in_a_letter_is_recognised`,
  `encoding::tests::a_large_log_that_is_cut_off_is_recognised_by_its_first_part`,
  `encoding::tests::a_text_that_only_looks_cut_off_in_a_letter_keeps_its_encoding`,
  `encoding::tests::a_jumble_has_ten_pairs_of_a_letter_and_a_sign_or_four_and_many_signs`,
  `app::outside_changes::tests::a_log_that_is_opened_in_the_middle_of_a_letter_is_right_after_a_reload`.
- Every file opens: `encoding::tests::decode_never_panics`,
  `opening::tests::dropping_a_binary_file_opens_it`,
  `opening::tests::opening_non_utf8_bytes_opens_lossily_without_error`.
- Bytes that cannot be read: `encoding::tests::a_decode_says_whether_it_replaced_something`,
  `encoding::tests::a_lossy_decode_is_one_that_a_strict_decode_refuses`,
  `app::opening::tests::a_file_with_unreadable_bytes_says_so_when_it_is_read`,
  `app::saving::tests::saving_over_unreadable_bytes_asks_first_and_only_once`,
  `app::closing::tests::closing_and_quitting_ask_before_they_save_over_unreadable_bytes`,
  `app::saving::tests::only_a_save_or_reading_the_file_again_ends_the_asking`,
  `app::saving::tests::save_as_asks_about_unreadable_bytes_only_for_the_same_file`,
  `app::saving::tests::a_save_that_has_waited_asks_before_bytes_that_could_not_be_read_are_lost`,
  `saving::tests::save_as_onto_the_same_file_by_another_path_asks_too`,
  `saving::tests::save_as_compares_only_with_the_file_of_its_own_tab`,
  `saving::tests::save_as_gives_a_file_that_could_be_read_the_name_that_was_picked`,
  `app::saving::tests::a_changed_file_is_never_overwritten_without_an_answer`,
  `questions::tests::a_file_with_unreadable_bytes_says_so_and_asks_before_a_save`,
  `questions::tests::a_large_file_with_unreadable_bytes_says_so_once_it_is_open`,
  `questions::tests::one_question_names_both_reasons_not_to_overwrite_a_file`,
  `questions::tests::the_overwrite_question_says_what_is_true_of_its_own_file_and_not_of_the_active_tab`,
  `questions::ui_tests::a_narrow_window_shows_every_answer_of_the_overwrite_question`,
  `status_bar::ui_tests::a_long_error_leaves_room_for_its_close_button`,
  `opening::tests::a_reload_can_find_bytes_that_the_tab_could_not_have_before`. For an open question that goes
  away, see [changes from outside](changes-from-outside.md).
- The list: `encoding::tests::options_match_table`.
- Saving: `app::language_and_encoding::tests::set_encoding_on_a_clean_titled_tab_converts_and_marks_it_unsaved`,
  `app::language_and_encoding::tests::set_encoding_on_a_dirty_tab_converts_and_the_next_save_uses_it`,
  `app::language_and_encoding::tests::set_encoding_on_an_untitled_buffer_converts`,
  `app::language_and_encoding::tests::convert_then_save_clears_the_dirty_marker`,
  `app::language_and_encoding::tests::a_convert_leaves_the_eol_untouched`,
  `encoding::tests::utf_8_is_saved_with_a_bom_only_if_that_was_chosen`,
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
  `encoding::tests::utf_8_and_utf_16_can_save_emoji_kanji_and_accents`,
  `encoding::tests::a_save_that_would_change_a_character_is_refused`,
  `encoding::tests::a_save_reads_back_as_the_same_text_or_is_refused`,
  `encoding::tests::a_save_whose_bytes_look_like_a_bom_is_not_refused`,
  `encoding::tests::an_encoding_with_one_byte_for_each_character_changes_none`.
- Reading again: `app::opening::tests::reopen_as_on_a_titled_tab_reads_the_file_again`,
  `app::opening::tests::reopen_as_on_an_untitled_tab_does_nothing`,
  `opening::tests::reloading_bytes_redecodes_the_active_tab_under_the_chosen_encoding`,
  `opening::tests::reloading_bytes_invalid_in_the_chosen_encoding_is_blocked`,
  `questions::tests::reading_an_open_file_again_asks_first_if_it_is_large`,
  `encoding::tests::each_way_to_decode_deals_with_bytes_that_do_not_fit`,
  `encoding::tests::decode_strict_accepts_valid_bytes_and_strips_bom`,
  `encoding::tests::decode_strict_blocks_invalid_utf8`,
  `encoding::tests::a_replacement_character_in_the_file_does_not_count_as_malformed`,
  `encoding::tests::decode_strict_blocks_odd_length_utf16`,
  `encoding::tests::every_byte_can_be_read_as_windows_1252`,
  `encoding::tests::utf16_reopened_without_a_bom_saves_without_adding_one`.
- Unsaved edits: `questions::tests::reopening_asks_before_it_loses_unsaved_changes`,
  `questions::tests::the_question_before_reopening_goes_away_with_the_unsaved_changes`,
  `questions::tests::reopening_asks_about_an_encoding_that_was_picked_and_not_saved`,
  `questions::tests::a_refused_reopening_does_not_ask_and_keeps_the_changes`,
  `questions::tests::reopening_a_large_file_with_unsaved_changes_asks_once`,
  `questions::tests::the_question_about_unsaved_changes_comes_before_those_about_large_files`,
  `questions::ui_tests::the_question_before_reopening_says_what_is_lost_and_its_buttons_answer`,
  `questions::ui_tests::a_double_click_in_the_list_of_reopen_as_does_not_answer_the_question`.
- Half a second before an answer: the tests are in the spec for [unsaved changes](unsaved-changes.md).
- `Reload`: the tests are in the spec for changes from outside.
- A refused save says so in the window and leaves the file as it was:
  `saving::ui_tests::a_save_that_the_encoding_refuses_says_so_in_the_window`.
- No test: a file recognised as an encoding outside the list shows that one's name.
- No test: once a new file is picked, `Save As` does not wait for the drive of the old one. A test would
  need a drive that does not answer.
- No test: a save in an encoding with one byte for each character does not decode the bytes again. That
  only saves time, about 10 ms at 12 MB.
- No test: a save puts its bytes together in blocks of 4 KB. That only saves time too: without the blocks, a
  text of 10 MB in `Shift_JIS` with a character in each line that the library does not write takes 4.3 s
  instead of 0.2 s.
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
| #425 | If a character has several codes, a save writes the one that the library writes, or else the lowest, even if `iconv` cannot read that one. A text in `GBK` with a character that GBK lacks is written as GB 18030, without a warning. The status bar still says `GBK` then. The reasons are in ADR-0243 | accepted |
| #386 | `Reload` keeps the encoding of the file, whoever chose it, unless the bytes show a different one: a new or missing BOM, UTF-8 with a letter that is not ASCII, or bytes that are not valid in the old one. This replaces the row of #287 (ADR-0247) | accepted |
| #387 | A UTF-8 file that ends in the middle of a letter still opens as UTF-8, with one `�` at the end, if an earlier letter is not ASCII (ADR-0248) | accepted |
| #214 | The app remembers that a file held bytes it could not read, says so, and asks before the first save, because saving would write `�` into the file. It uses the existing question card (ADR-0224). `Reopen as…` no longer counts a `�` that is really in the file as unreadable | accepted |
| #214 | If another program has changed the file as well, there is one question, and it names both reasons | accepted |
| #214 | The app goes on asking until the file is saved, or read again without such bytes. Undo, `Keep mine` and removing every `�` do not end it | accepted |
| #214 | `Save As` onto the same file asks too before bytes that could not be read are lost (ADR-0224) | accepted |
| #338 | The question about unsaved changes before `Reopen as…` goes away when the tab has none any more, for example because Undo has taken them back. The tab stays open | accepted |
| #338 | The encoding that was picked in `Reopen as…` is then dropped, and the file is not read again | accepted |
| #377 | For a large file that is not UTF-8, the encoding is guessed from its first part only, so that it opens faster (ADR-0259) | accepted |
| #305 | The app ignores an answer that comes within about half a second after a question or message with buttons appears (ADR-0273). So a double click on an entry of `Reopen as…` no longer answers the question that it brings up | accepted |
| #468 | A log in `Shift_JIS`, `GBK` or the like that ends in the middle of a letter opens in the right encoding, with one `�` at the end, unless it has only a few different letters. No other file of up to 1 MB with a real text is recognised worse than before. A few larger logs that repeat one message are (ADR-0267). The app says that a part could not be read, and asks before it saves the log. `Shift_JIS`, `Big5`, `EUC-JP` and `EUC-KR` refuse that save | accepted |
| #616 | What the core does when a language or an encoding is picked for a tab is in a file of its own, `crates/core/src/app/language_and_encoding.rs`, with its tests (ADR-0280). The app does the same as before. No new test: the tests move with the code | accepted |
| #705 | When a file is opened, its encoding is worked out in the background, so the window does not freeze meanwhile. After the question about a large file it is not guessed again. The result is the same. `Reload` and `Reopen as…` still read the file while the window waits, or what is typed meanwhile would be lost | accepted |
| #299 | The list in the status bar and `Reopen as…` offer every encoding that the app can save, under headings by region that cannot be picked: Unicode (`UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`), Western European (`Windows-1252`, `ISO-8859-15`, `ISO-8859-14`, `Mac Roman`), Central European (`Windows-1250`, `ISO-8859-2`, `ISO-8859-3`, `ISO-8859-16`), Baltic and Nordic (`Windows-1257`, `ISO-8859-4`, `ISO-8859-10`, `ISO-8859-13`), Cyrillic (`Windows-1251`, `ISO-8859-5`, `KOI8-R`, `KOI8-U`, `IBM866`, `Mac Cyrillic`), Greek (`Windows-1253`, `ISO-8859-7`), Turkish (`Windows-1254`), Hebrew (`Windows-1255`, `ISO-8859-8`), Arabic (`Windows-1256`, `ISO-8859-6`), Thai and Vietnamese (`Windows-874`, `Windows-1258`), Chinese (`GBK`, `GB 18030`, `Big5`), Japanese (`Shift_JIS`, `EUC-JP`, `ISO-2022-JP`), and Korean (`EUC-KR`). The status bar shows these names. `x-user-defined` and `ISO-8859-8-I`, which reads the same bytes as `ISO-8859-8`, are left out, and a save in `ISO-2022-JP` of a half-width `ｱ` is refused like any other missing character | proposed |
