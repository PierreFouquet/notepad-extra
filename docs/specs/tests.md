# Tests

Status: accepted
Issue: #157, #25, #27, #70, #80, #98, #126, #142, #203, #673

What the project tests, and what a passing run guarantees. How to write and run the tests is in
[`docs/testing.md`](../testing.md), and what CI runs when is in [the spec for CI](ci.md).

## Contract

### Every test

- A test fails when the behaviour it is named after breaks. No test is marked `#[ignore]`.
- A bug fix comes with a test that fails before the fix and passes after it (ADR-0103).
- `cargo test` needs no window, no graphics card, no network and no fonts on the computer.
- The tests run on Linux, Windows and macOS, on both chips of each (ADR-0110).

### Kinds of tests

A change has every kind that applies to it (ADR-0103):

| Kind | What it checks | Where |
| --- | --- | --- |
| Unit | One behaviour, as a message sent to the core and the state and effects that follow | `mod tests` in each file of `crates/core/src` and `crates/syntax/src` |
| Property | A rule that holds for any input, on random input | the same places, `mod tests` in some files of `crates/iced/src`, and `crates/syntax/tests/every_line_ends.rs` |
| Stress | Extreme use: millions of lines, thousands of tabs, hostile search patterns | `crates/core/tests/stress.rs` |
| Edges and errors | Cancelled dialogs, missing files, input out of range, bytes that are no text | `mod tests` |
| Fuzz | Nothing that parses or decodes crashes, whatever it is given (ADR-0106, ADR-0107) | `crates/core/fuzz/fuzz_targets` |
| Shell | A message reaches the core, its effects are carried out, the editor holds the text | `mod tests` in the files of `crates/iced/src` |
| Interface | The real buttons and fields exist and do what they say (ADR-0108) | `mod ui_tests` in the files of `crates/iced/src` |
| Look | The sizes and gaps are the ones on the design list, no label is cut off, and rows and edges line up, apart from what the tests list with its issue (ADR-0292) | `crates/iced/src/look.rs` |
| Window | The editor's window appears, on X11 and on Wayland (ADR-0093) | `packaging/smoke-linux.sh binary` |

- These have a fuzz target: streams of messages to the core, edits, search and replace, preferences,
  brackets, encodings, and the helpers for line endings, file names and languages.
- The random messages that property tests draw from `arb_message` in `app.rs`, and those of the fuzz
  target `update_sequence`, are of every kind. A new kind that is missing in one of the two fails a test.
- Code that was made faster is tested against the version it replaced (ADR-0137).
- A fast path or a kept result has a test with a time limit that the slow version cannot meet
  (ADR-0158).

### Coverage

- At least 99 % of the lines of `notepad-core` and `notepad-syntax` are run by their tests, over
  both crates together and in every single file (ADR-0104).
- That also holds when each property test gets a single random case (ADR-0105).
- A file of these two crates that contains a function and is missing from the report fails the
  check.
- The numbers come from this run alone (ADR-0199).

### Scripts

- `scripts/os-floors.sh`, `scripts/restart-unstarted-jobs.sh`, `scripts/planning-docs.sh`,
  `scripts/license-audit.sh`, `scripts/packaging-deps.sh`, `scripts/no-c-code.sh`,
  `packaging/smoke-matrix.sh`, `packaging/smoke-all-linux.sh`, `packaging/try-again.sh` and
  `packaging/appimage/fetch.sh` have a `--self-test`. It runs offline and tries the script's
  decisions on recorded or made-up input.

## Out of scope

- Comparing pictures of the interface (ADR-0108). Colours, and whether something looks good, are looked
  at by a person, or in a first-contact check in `evals/`.
- A coverage limit for the shell, the scripts and the packages.
- Measuring speed. The tests notice when a slow way comes back, not when something gets a little
  slower.
- Installing and starting the packages on real systems. The spec for the packages covers it.

## Acceptance

- Coverage: `scripts/coverage.sh`, as it is and with `PROPTEST_CASES=1`.
- Stress: `hundreds_of_opened_files_get_a_tab_each`, `million_line_paste_round_trips`,
  `closing_thousands_of_unsaved_tabs_asks_for_each_and_leaves_one`,
  `catastrophic_regex_pattern_stays_linear`.
- Time limits: `status_and_dirty_on_a_200k_line_document_cost_nothing_per_message`,
  `undo_and_redo_between_unsaved_states_copy_nothing`,
  `typing_at_the_top_of_a_200k_line_document_diffs_at_memory_speed`,
  `undo_redo_on_a_large_document_does_not_rebuild_the_buffer`,
  `catastrophic_regex_pattern_stays_linear`.
- Every kind of message is among the random ones that the contract names:
  `the_random_message_stream_reaches_every_kind_of_message`,
  `the_fuzz_target_makes_every_kind_of_message`.
- No test: the fuzz target for messages gives up an input whose text grows too long, or could with
  the next replacement. The fuzzer has not found one by itself.
- No test: on macOS, `spawn_watch_reports_a_real_modification` and
  `a_write_through_a_symlink_target_still_reports_the_open_file` do not count a late report of an
  earlier write. When such a report comes is up to macOS. The same goes for the write to another file, which
  keeps macOS from merging two writes (#512). Without it, the first of the two tests fails nearly every time if
  it runs alone on a Mac, but hardly ever together with the others.
- The font of the window tests: `a_test_with_the_app_draws_in_the_bundled_font`,
  `a_test_with_only_an_editor_draws_in_the_bundled_font`.
- No test: a new test that makes its editor in another way can draw in a font of the computer. It fails only
  where that font is missing. How to look for one is in [`docs/testing.md`](../testing.md#the-shell).
- Against a fresh count, on random input: `incremental_splices_match_a_full_recount`,
  `cached_totals_match_a_recount_after_every_rewrite_path`.
- Interface: `clicking_new_opens_a_second_tab`, `find_button_reveals_the_find_bar`.
- Look: `the_sizes_and_gaps_in_the_code_are_the_ones_on_the_design_list`,
  `every_label_has_the_room_it_needs`, `what_is_in_one_row_has_the_same_middle`,
  `what_is_below_each_other_begins_at_the_same_edge`, `a_picture_can_be_made_and_is_not_empty`.
- No test: dropdowns, the space between two parts, and where a menu floats.
  [`docs/testing.md`](../testing.md#the-look-of-the-window) has an example.
- Window: `packaging/smoke-linux.sh binary target/debug/notepad-extra`.
- Scripts: `scripts/os-floors.sh --self-test`, `scripts/restart-unstarted-jobs.sh --self-test`,
  `scripts/planning-docs.sh --self-test`, `scripts/license-audit.sh --self-test`,
  `scripts/packaging-deps.sh --self-test`, `scripts/no-c-code.sh --self-test`,
  `packaging/smoke-matrix.sh --self-test`, `packaging/smoke-all-linux.sh --self-test`,
  `packaging/try-again.sh --self-test`, `packaging/appimage/fetch.sh --self-test`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #268 | The random streams of messages and the fuzz target `update_sequence` contain every kind of message, and a test notices when one is missing | accepted |
| #324 | The test for the end of the file watch waits until the watch has closed its channel, so a late report of an earlier write does not fail it | accepted |
| #267 | The tests that the issue names, and others of the same kind, fail when the thing in their name breaks, or go where another one shows the same. `a_convert_leaves_the_eol_untouched` is left to #215 | accepted |
| #267 | The app function that writes the settings gets the path as an argument, so that a test can run it. The app does the same as before | accepted |
| #406 | The tests that the issue names fail when the thing in their name breaks, get an honest name, or go where another one shows the same. So do older tests that nobody had tried like this before | accepted |
| #392 | The two tests that open a file which is not UTF-8 compare the exact text, or go where another one does that | accepted |
| #398 | The time limit for finding what a keystroke changed is a multiple of a plain comparison in the same test, so it does not fail on a busy machine | accepted |
| #364 | The fuzz target `update_sequence` gives up an input once its text is too long, so a text cannot grow until the run is stopped | accepted |
| #327 | On macOS, two tests of the file watch no longer pass because of a late report of what they wrote before the watch began | accepted |
| #315 | AGENTS.md §6 says that some checks need a newer bash than macOS has, and how to get one | accepted |
| #474 | The time limit for undo and redo in a large text is a part of the time that loading this text takes on the same machine, so it does not fail on a busy one | accepted |
| #484 | The random test about overwriting looks at which file is written and not only at which tab, so it no longer fails when the app is right | accepted |
| #491 | The test for a link that is changed during a save accepts the one error that Linux itself sometimes gives at that moment, so it does not fail by luck | accepted |
| #512 | macOS can merge the change that a test of the file watch makes with what the test wrote before the watch began. The test no longer fails when that happens | accepted |
| #504 | The window tests use only the fonts that the app brings, so they also pass on a computer without fonts | accepted |
| #570 | The time limit for a line of characters that no font has is a multiple of the time that the same line takes with one font on the same machine, so it does not fail on a slow one | accepted |
| #264 | The parts of the core that only tests used are gone, or live in the tests that compare with them. Tests and fuzz targets call what the app runs. `offset_at`, `line_col_of` and `goto_line_offset` in `find` stay (`AGENTS.md` §3), as the simple versions that the line index is compared with. The app does the same as before | accepted |
| #442 | The buttons, messages and window sizes that the issue names each have a test that fails when they break, with a real click where a button is meant. Older tests that have never been seen to fail are tried by breaking the app: one that notices nothing gets a real check or goes | accepted |
| #269 | The setup that the tests write out again and again, such as an opened file, a finished save or a click that goes back to the shell, has one helper of each kind at the top of the test module that uses it | accepted |
| #583 | The test that the app does not take its own save for a change by another program saves a text of another length, so that it notices this bug in every run | accepted |
| #593 | The test for the guess in a large file times the small and the large text in turns, so that a computer that gets busier in the middle does not make it fail | accepted |
| #260 | One part of the issue: the tests of the packages are in a file of their own, `crates/iced/src/packaging.rs`, not in `main.rs`. They check the same. The other parts of the issue come later | accepted |
| #632 | A test notices if the message of one setting changes another one too, and another test does the same for the language and the encoding of a tab. The app does the same as before | accepted |
| #636 | An ordinary test reaches the line for a failed save that nothing has asked for. Until now only random tests did (ADR-0105). The app does the same as before | accepted |
| #600 | A second random test of the shell, next to the one about other programs, saves new tabs through a file picker that is answered late, also after its tab is closed, with saves that fail while the app asks about overwriting. No file picker opens in it. With the fix of #558 taken out, it fails | accepted |
| #296 | The names of tests, the messages in their asserts and the output of `scripts/coverage.sh` are in clear words, so that a failed test or check can be understood without knowing the code. They check the same as before | accepted |
| #616 | The helpers that the tests of several parts of the window use are in a file of their own, `crates/iced/src/test_support.rs` (ADR-0280). The tests check the same as before. One is new and stays in `main.rs`: the parts of the window come in the order that `docs/design/app.md` gives, which no test held | accepted |
| #673 | A test compares the text sizes, gaps and paddings in `crates/iced/src` with the ones in `docs/design/app.md`, and fails if only one of the two has a value. For that, the list gets a table of the paddings, as they are today. The app looks the same as before | accepted |
| #673 | A test builds the window in different states and widths, with short and with long names, and fails if the label of a button does not have the room it needs or if edges do not line up. What is cut off today is named in the test with its issue, and the test also fails when that is fixed and still named (ADR-0292) | accepted |
| #673 | With `WRITE_PICTURES=<folder>`, a test writes a picture of each of these states in both themes, for reviewers. No test compares them (ADR-0108), and they are not committed. Without it, the test only checks that a picture can be made and is not empty (ADR-0292) | accepted |
| #696 | The speed test for a long line of jump hosts compares the shortest of five runs of each text, and no longer a single one, so that one pause of the machine does not make it fail. Its limit stays the same | accepted |
| #528 | The test that a save which swaps files waits for the disk also passes in a folder where a save does not swap, such as an encrypted home folder (eCryptfs). It then uses `/var/tmp`. If a save does not swap there either, it says that it sees nothing, as the other tests of this kind do. On GitHub it still has to see it | accepted |
| #142 | The random test about overwriting also runs with the same steps every time. Until now, a run with one random case could leave most of it out by luck, and then the coverage of `saving.rs` fell below its limit (ADR-0105) | accepted |
| #687 | `cargo mutants` checks whether the tests of the core and the syntax crate notice a mistake: it comes with settings, a lightly optimised build of its own, a section in `docs/testing.md`, and a step for the Tester, and it runs on our own computers, not in CI. All places are run once, and each that no test notices gets a test, or a line in the settings that says why it makes no difference, never if it only makes slow code that has a budget. Time limits that fail by luck or let slow code pass in that build are changed (ADR-0359) | accepted |
