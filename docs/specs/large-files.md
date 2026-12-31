# Large files

Status: accepted
Issue: #157, #80, #102, #126, #148, #260

A very large file takes long to open and needs a lot of memory. The app says so and asks first, so
that nobody sits in front of a frozen window and wonders why.

## Contract

### When it asks

- The app asks before it opens a file that has at least one of these (ADR-0048):
  - 50,000 lines or more;
  - 8 MiB of text or more, which is 8,388,608 bytes;
  - a single line of 500,000 bytes or more.
- A Windows line ending, a Unix one and that of the classic Mac OS each end one line. An empty line
  at the very end is not counted here, although the editor and the status bar do count it.
- It asks in the same way for a file that was picked, dropped or named on the command line, and for
  an open file that is read again with `Reload` or `Reopen as…`. If a file is opened that is already
  open, the app goes to its tab and does not ask; see [tabs](tabs.md).
- A file below all three limits opens without asking.
- A file that waits to be opened is not asked about again, even if it is opened by another path,
  such as a link. A question about loading an open file again does not count. A file that has changed
  in between and is opened by another path is asked about again.

### What it says

- The question names the file and the reason, and goes on
  `Opening it may take a while and, for the largest files, use several GB of memory.`
- The reason is one of these:
  - `“name” has 60000 lines (0.3 MiB).`
  - `“name” is 9.5 MiB.`
  - `“name” has a very long line.`
  - `“name” uses classic Mac OS (CR) line endings, so typing in it can be slow.` This one is also
    added to the first two with `and` when both are true.
- The answers are `Open anyway` and `Cancel`. They are beside the text if there is room, and below it
  if not.
- When an open file is read again, it says `Loading it again` instead of `Opening it`, and the first
  answer is `Load anyway`. If the tab has unsaved edits, it also says
  `Your unsaved edits will be lost.`, and that answer is red.
- While the question is shown there is no tab for a new file, and an open one keeps its text. The
  rest of the app can be used.

### Answering

- `Open anyway` opens the file like any other.
- `Load anyway` replaces the text of the tab that asked for it, even if another tab is selected.
- Both read the file when they are pressed (ADR-0048). If it changed while the question waited, the
  tab gets the new text. A change after it has loaded is noticed as usual. The question keeps the
  numbers it came with, and the app does not ask again if the file has grown.
- If the file was deleted by then or cannot be read, the error is shown and no tab opens. An open
  tab keeps its text. The same goes for `Reopen as…` if the file now has bytes that are not valid in
  the chosen encoding.
- `Cancel` opens nothing and changes nothing. After `Reload`, the app says again that the file
  changed.
- Several large files wait in a row, in the order in which they were opened. The question says
  `1 more large file is waiting.` or `N more large files are waiting.`, and the next one is asked about
  after each answer.
- If the app is asking about something else when a large file is opened or loaded again, the question about
  the file comes first, and the other one comes back after it (ADR-0275). So does a file that is opened
  again while it waits behind another question.
- An answer counts only for the file that was shown when it was given, and only when the question has been
  on the screen for half a second. So a second click while the first file loads does not answer for the
  next one (ADR-0273).
- The question about an open file goes away if its tab is closed or saved, or if its file is read
  once more.

### What to expect

- While a file is being prepared for the screen, the window does not react. After a yes, that starts
  with reading it. Measured, with lines of about 60 bytes:

| Lines | Size | Time | Memory |
| --- | --- | --- | --- |
| 20,000 | 1.2 MB | about 1 s | 750 MB more |
| 50,000 | 3 MB | about 3 s | 1.9 GB more |
| 200,000 | 12 MB | about 11 s | 7.5 GB more |

- A key takes about as long in a long file as in a short one. Only the text behind it has to move, which
  takes up to a few milliseconds at 200,000 lines (ADR-0299).
- In an open file, pasting, deleting or changing many lines at once takes a fraction of a second, and so
  does undoing it: about 0.1 s for 50,000 lines, and 0.4 s for 200,000. The right colours can come a little
  later ([highlighting](highlighting.md#colours)).
- A character that no font has, such as a rare Chinese one, is looked for in all fonts of the computer when
  it is laid out for the first time. That takes 3 to 5 ms with 678 fonts, so a line with thousands of
  different ones still takes some seconds. One long run of zero bytes can take that long too: 200 KB about
  7 seconds with 334 fonts that all lack them. After that both are fast, until a font is loaded, another one
  is picked, or there have been more than 10,000 different ones.
- A letter that the chosen font lacks and another one has, for example a Japanese one, is looked for in one font
  after the other when its word is laid out for the first time. After that the word is as fast as any other, until
  a font is loaded, another font or colour is picked, or there have been so many different words that the app
  starts over (ADR-0308).
- The same goes for a letter that a font draws as one with its accent, with a second mark on it that no font has.
  All fonts are tried for each new word with it, which takes about 2 ms with 576 fonts.
- A very long line is laid out as a whole after each key, so typing in it is slower than in other lines.

### Known problems

- #366: a very large text from a command or a pipe, as with `notepad-extra <(some command)`, cannot
  be opened. It can be read only once, and the app has done that before it asks. A yes shows an
  error.
- #323: `Load anyway` while the tab is still being saved to the same file can read a file that is
  only half written. The tab then counts as unsaved, but the next save writes that half.
- #139: without line wrapping, changing the size of the window is slow: about half a second for each
  step at 200,000 lines.
- #162: the time and memory that opening needs are being looked into.

## Out of scope

- Opening only a part of a file, or opening it without highlighting.
- Asking when a large text is pasted.
- Changing the limits.

## Acceptance

- When it asks: `questions::tests::opening_a_many_line_file_asks_before_loading`,
  `questions::tests::opening_a_many_megabyte_file_asks_before_loading`,
  `questions::tests::opening_one_enormous_line_asks_before_loading`,
  `large_file::tests::a_file_just_under_every_limit_opens_without_asking`,
  `large_file::tests::each_limit_is_reached_at_its_number_and_not_one_before`,
  `questions::tests::an_ordinary_file_opens_without_asking`,
  `large_file::tests::line_endings_count_the_lines_the_editor_shows`,
  `questions::tests::reading_an_open_file_again_asks_first_if_it_is_large`.
- What it says: `questions::tests::a_cr_only_file_reports_its_real_line_count`,
  `questions::tests::a_cr_joined_long_line_is_still_asked_about_and_says_why`,
  `questions::tests::a_cr_joined_file_over_the_size_limit_still_warns_about_the_long_line`,
  `large_file::tests::only_lone_crs_that_make_the_long_line_change_the_wording`,
  `questions::tests::the_prompt_says_how_many_more_large_files_are_waiting`,
  `questions::tests::the_prompt_fits_a_file_that_is_already_open`,
  `questions::ui_tests::the_question_about_another_tab_warns_about_its_edits_and_hides_no_announcement`.
- Answers: `questions::tests::confirming_a_large_open_loads_the_file_as_it_is_then`,
  `questions::tests::a_yes_to_a_file_that_cannot_be_loaded_any_more_changes_no_text`,
  `questions::tests::a_yes_never_reads_what_is_no_normal_file`,
  `questions::tests::cancelling_a_large_open_loads_nothing`,
  `questions::ui_tests::large_file_bar_open_anyway_button_loads_the_file`,
  `questions::ui_tests::large_file_bar_cancel_button_loads_nothing`,
  `questions::ui_tests::load_anyway_button_reloads_a_large_file`,
  `questions::ui_tests::load_anyway_for_a_deleted_file_shows_the_error_and_the_announcement`,
  `questions::tests::reading_an_open_file_again_asks_first_if_it_is_large`,
  `questions::ui_tests::cancelling_the_reload_of_a_large_file_keeps_the_text_and_the_announcement`,
  `questions::tests::saving_a_tab_withdraws_the_question_about_loading_it_again`,
  `opening::tests::a_file_that_arrives_after_its_tab_was_saved_under_another_name_is_ignored`,
  `questions::tests::a_question_about_loading_again_goes_when_its_tab_has_no_use_for_it`.
- Half a second before an answer: the tests are in the spec for [unsaved changes](unsaved-changes.md).
- Several files: `questions::tests::a_second_large_file_waits_behind_the_first_instead_of_replacing_it`,
  `questions::tests::opening_one_large_file_still_offers_the_next`,
  `questions::tests::an_answer_for_a_file_the_bar_no_longer_shows_is_ignored`,
  `questions::tests::a_large_file_that_is_opened_again_before_the_answer_is_asked_about_once`,
  `questions::tests::a_question_about_loading_again_does_not_stand_for_opening_the_file`,
  `questions::tests::a_waiting_file_that_measured_differently_is_not_looked_up`,
  `questions::tests::two_large_files_that_are_gone_are_still_two`,
  `questions::tests::a_file_that_the_user_opens_or_loads_is_asked_about_first`,
  `questions::ui_tests::large_file_bar_shows_the_file_its_buttons_answer_for`,
  `questions::ui_tests::large_file_bar_offers_the_next_queued_file_after_cancel`.
- Editing: `text_editor::tests::many_lines_go_in_and_out_at_once`,
  `text_editor::tests::the_word_before_many_flags_is_found_quickly`,
  `buffers::tests::an_edit_hands_over_only_the_lines_around_it`,
  `stress::typing_at_the_end_of_a_200k_line_document_reads_only_its_line`,
  `document::tests::the_first_letter_does_not_double_the_memory`. That the text and undo stay the same:
  `tests::buffer_sync::the_buffer_always_holds_the_documents_text`,
  `document::tests::incremental_splices_match_a_full_recount`,
  `tests::a_text_with_other_lines_than_the_editor_is_put_right`.
- Nothing is laid out in vain: `text_editor::tests::a_new_text_is_not_laid_out_before_it_has_a_size`,
  `text_editor::tests::a_text_opens_in_a_window_without_any_room`.
- Characters that no font has: `text_editor::tests::a_long_line_that_no_font_has_opens_quickly`,
  `text_editor::tests::characters_from_another_font_stay_in_their_place`,
  `text_editor::tests::without_a_font::a_line_of_words_that_no_font_has_opens_quickly`,
  `text_editor::tests::without_a_font::a_character_that_was_missing_once_is_drawn_where_a_font_has_it`,
  `text_editor::tests::without_a_font::a_character_is_found_when_its_font_is_picked`,
  `text_editor::tests::without_a_font::a_character_is_not_missing_because_of_its_neighbour`,
  `text_editor::tests::without_a_font::a_word_whose_parts_are_out_of_order_is_laid_out`,
  `text_editor::tests::without_a_font::what_is_remembered_changes_no_text`.
- Shaped words: `text_editor::tests::without_a_font::a_letter_that_only_the_last_font_has_is_looked_for_once`,
  `text_editor::tests::without_a_font::a_bracket_is_mirrored_even_if_it_was_shaped_the_other_way_before`,
  `text_editor::tests::without_a_font::the_memory_for_words_starts_over_when_it_is_full`, and the last one above.
- No test: how much of this is remembered at most, because only cosmic-text itself can see that.
- No test: a word of one character is not checked for neighbours, and nothing is looked up for a word that
  lacks nothing. Both only save time, up to a tenth.
- No test: that some more characters that nobody sees, such as U+200C, do not count as missing. It shows only
  with fonts that the app does not bring.
- No test: a large file on the command line asks when the window opens.
- No test: `Load anyway` is red when edits would be lost.
- No test: the measured times and the memory for opening.
- First contact: `evals/large-files.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #236 | Open, `Reload` and `Reopen as…` read a file in one way, so the question comes before all three | accepted |
| #210 | Only the path is kept while the question waits, and a yes reads the file as it is then | accepted |
| #469 | Pasting, deleting, changing and undoing many lines takes a fraction of a second: 50,000 pasted lines go in at once and not one by one | accepted |
| #321 | A double-click or Ctrl+Left in a long line of flag emoji no longer freezes the app | accepted |
| #294 | A long run of characters that no font has, such as a block of zero bytes, no longer takes four times as long when it is twice as long. 40 KB of them open in at most a few seconds, and not in minutes | accepted |
| #410 | A large file that is opened again while its question waits is not asked about again | accepted |
| #524 | The test for #321 allows 5 seconds instead of 1, so that it does not fail on a busy computer | accepted |
| #486 | All fonts are tried only once for each character that no font has. So a line of words with such characters, for example rare Chinese ones, no longer freezes the app for seconds | accepted |
| #305 | The app ignores an answer that comes within about half a second after a question or message with buttons appears (ADR-0273). So a double click on `Open anyway` or `Load anyway` no longer answers for the next file too | accepted |
| #305 | The question about a large file that was just opened or loaded again comes before one about something else, which waits until it is answered (ADR-0275) | accepted |
| #260 | One part of the issue: the limits for a large file, what counts as a line and how the reason is put into words are in a file of their own, `crates/iced/src/large_file.rs`, not in `main.rs`. When the app asks and what it says do not change. The other parts of the issue come later | accepted |
| #391 | The question about a large file with classic Mac OS line endings says `so typing in it can be slow` instead of `which are edited as one very long line`, because the app shows and counts its lines like those of any other file | accepted |
| #162 | Opening a file lays out only the lines on screen. A file of 200,000 lines then opens in a fraction of a second and no longer needs several GB of memory (ADR-0296) | accepted |
| #162 | A file with one very long line opens faster, because the line is no longer laid out once for nothing (ADR-0296) | accepted |
| #162 | The question about a large file says `Working in it may be slow.` It no longer says that opening takes a while and needs several GB. When the app asks does not change (ADR-0298) | proposed |
| #160 | The change in cosmic-text 0.19 that puts off the layout is not taken into our copy, because iced 0.14 cannot use it. Two small changes of our own do the same (ADR-0296) | accepted |
| #436 | A letter that the chosen font lacks is looked for in the other fonts once, and not each time it comes. So a Japanese text scrolls and takes keys quickly, also on a computer without the usual Japanese font (ADR-0308) | accepted |
| #161 | A survey compares three ways to get an edit from the editor to the core, with measurements. The text stays in both places (ADR-0299) | accepted |
| #161 | Right before a save, the app compares the text that it is about to write with the one in the editor. If they ever differ, the file gets what is on the screen (ADR-0299) | accepted |
| #161 | After a key, a paste, or any other edit, the editor hands over only the lines that the edit touched, and no longer the whole text. In a file of 200,000 lines, a key then takes about a tenth of the time. The text, the counts, the unsaved mark, and undo are the same as before (ADR-0299) | accepted |
