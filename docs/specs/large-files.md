# Large files

Status: accepted
Issue: #157, #80, #102, #126, #148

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
- It asks in the same way for a file that was picked, dropped or named on the command line.
- A file below all three limits opens without asking.

### What it says

- The question names the file and the reason, and goes on
  `Opening it may take a while and, for the largest files, use several GB of memory.`
- The reason is one of these:
  - `“name” has 60000 lines (0.3 MiB).`
  - `“name” is 9.5 MiB.`
  - `“name” has a very long line.`
  - `“name” uses classic Mac OS (CR) line endings, which are edited as one very long line.` This one
    is also added to the first two with `and` when both are true.
- The answers are `Open anyway` and `Cancel`.
- While the question is shown there is no tab for the file, and the rest of the app can be used.

### Answering

- `Open anyway` opens the file like any other.
- `Cancel` opens nothing and changes nothing.
- Several large files wait in a row. The question says `1 more large file is waiting.` or
  `N more large files are waiting.`, and the next one is asked about after each answer.
- An answer counts only for the file that was shown when it was given. A second, late click does not
  answer for the next file.

### What to expect

- While a file is being prepared for the screen, the window does not react. Measured, with lines of
  about 60 bytes:

| Lines | Size | Time | Memory |
| --- | --- | --- | --- |
| 20,000 | 1.2 MB | about 1 s | 750 MB more |
| 50,000 | 3 MB | about 3 s | 1.9 GB more |
| 200,000 | 12 MB | about 11 s | 7.5 GB more |

### Known problems

- #210: `Open anyway` opens the text the file had when the question came up. If the file changed in
  the meantime, saving can overwrite the newer content.
- #138: a jump far down in a file with highlighting, for example with Ctrl+End, can take very long:
  about 40 seconds at 200,000 lines of Rust.
- #139: without line wrapping, changing the size of the window is slow: about half a second for each
  step at 200,000 lines.
- #162: the time and memory that opening needs are being looked into.
- #294: a long line of characters that no font has, such as a block of zero bytes, freezes the app
  far below these limits: 40 KB of zeros take almost a minute.
- #321: a double-click in a long line of flag emoji freezes the app, also below these limits: 125 KB
  of them take several seconds.
- #391: the question says that a file with classic Mac OS line endings is `edited as one very long
  line`. The status bar, `Go to line:` and the text operations count its lines like those of any other
  file.

## Out of scope

- Opening only a part of a file, or opening it without highlighting.
- Asking when a file is read again with `Reload` or `Reopen as…` (#236), or when a large text is pasted.
- Changing the limits.

## Acceptance

- When it asks: `tests::opening_a_many_line_file_asks_before_loading`,
  `tests::opening_a_many_megabyte_file_asks_before_loading`,
  `tests::opening_one_enormous_line_asks_before_loading`,
  `tests::a_file_just_under_every_threshold_is_not_gated`,
  `tests::an_ordinary_file_opens_without_asking`,
  `tests::line_endings_count_the_lines_the_editor_shows`.
- What it says: `tests::a_cr_only_file_reports_its_real_line_count`,
  `tests::a_cr_joined_long_line_stays_gated_and_says_why`,
  `tests::a_cr_joined_file_over_the_size_gate_still_warns_about_the_long_line`,
  `tests::only_lone_crs_that_make_the_long_line_change_the_phrasing`,
  `tests::the_prompt_says_how_many_more_large_files_are_waiting`.
- Answers: `tests::confirming_a_large_open_loads_the_stashed_buffer`,
  `tests::cancelling_a_large_open_loads_nothing`,
  `ui_tests::large_file_bar_open_anyway_button_loads_the_file`,
  `ui_tests::large_file_bar_cancel_button_loads_nothing`.
- Several files: `tests::a_second_gated_file_waits_behind_the_first_instead_of_replacing_it`,
  `tests::opening_one_gated_file_still_offers_the_next`,
  `tests::an_answer_for_a_file_the_bar_no_longer_shows_is_ignored`,
  `ui_tests::large_file_bar_shows_the_file_its_buttons_answer_for`,
  `ui_tests::large_file_bar_offers_the_next_queued_file_after_cancel`.
- No test: a large file on the command line asks when the window opens.
- No test: the measured times and the memory for opening.
- First contact: `evals/large-files.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
