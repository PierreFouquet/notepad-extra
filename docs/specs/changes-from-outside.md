# Changes from outside

Status: accepted
Issue: #157, #51, #127, #143, #171, #175

Another program can change, move or delete a file that is open here. The app says so and leaves the
decision to the user.

## Contract

### Noticing

- Every open file that has a place on the disk is watched for as long as its tab is open. The app
  watches the folders of the files (ADR-0045).
- A change is noticed about a third of a second after the other program stops writing.
- Where the system refuses to watch a folder, or cannot watch at all, the app looks at the files
  every two seconds instead (ADR-0046).
- A file counts as changed when its time or size differs and its content differs too (ADR-0044). A
  file that was only touched, or written again with the same content, is not announced.
- A save made by the app itself is not announced.
- A file that is open through a symbolic link is announced when the file behind the link changes, if
  both are in the same folder (ADR-0045).
- The app never changes the text in the tab without being told to (ADR-0043).

### Announcing

- The announcement is shown under the tabs while the tab it belongs to is active. For another tab it
  appears when that tab is selected.
- A changed file, with nothing unsaved in the tab: `“name” changed on disk.` with `Reload` and
  `Keep mine`.
- A changed file, with unsaved edits in the tab:
  `“name” changed on disk, and you have unsaved edits.` with `Reload`, `Keep mine` and `Save As…`.
- A file that is deleted, renamed or no longer readable:
  `“name” was deleted or moved on disk. Your text is kept here.` with `Save As…` and
  `Keep in editor`.
- If the file gets its old content back, the announcement goes away.

### Answering

- `Reload` replaces the text with the file from the disk. Unsaved edits and the undo history are
  gone, and the caret is at the start. A language chosen by hand stays.
- `Reload` keeps the [encoding](encodings.md) of the file, whoever chose it, unless the bytes show a
  different one (ADR-0247). Then it is recognised again, as when a file is opened. The bytes show it
  if the file
  - starts with a mark (a BOM), or had one and has none now, as when it is empty;
  - is UTF-8 and has a letter that is not ASCII, such as `é` or `日`. Its last letter may be cut off
    after that, as in a log that is still being written (ADR-0248);
  - has bytes that are not valid in the encoding it had.
- Sometimes the bytes do not show it. Then the letters are wrong, and nothing says so. `Reopen as…`
  corrects that if the list has the right encoding (#299). It happens
  - if another program turns the file from one old encoding into another, and the bytes are also valid
    in the first one. In `Windows-1252`, `ISO-8859-2` and `ISO-8859-15` they always are;
  - if a file in UTF-16 has lost its BOM, or never had one and holds only ASCII now;
  - if the encoding was already guessed wrong when the file was opened.
- One byte that does not fit is enough for the encoding to be guessed, and the guess is mostly
  `Windows-1252`. The letters are wrong then, and `Reopen as…` refuses the right encoding (ADR-0037).
  It happens
  - if a UTF-8 file has a damaged byte, such as a log into which an older program wrote one line. Every
    `ü` is shown as `Ã¼`. If the byte is put right, the next `Reload` finds UTF-8 again;
  - if a file in `Shift_JIS` or `GBK` has a damaged byte, or is read while its last letter is only half
    written. When the bytes are right again, `Reload` keeps `Windows-1252`, and `Reopen as…` corrects it;
  - if a file in UTF-16 without a BOM ends in the middle of a letter. It stays wrong in the same way.
- An encoding that was picked in the list but not saved is gone after `Reload`, like the unsaved
  edits.
- `Reload` works on the tab it was pressed in, even if another tab is selected before the file is
  read. If that tab is closed or saved under another name before that, nothing happens.
- If the file is very large, `Reload` asks first; see [large files](large-files.md). While the
  question is shown, the announcement is hidden. It comes back after `Cancel`, or if the file cannot
  be loaded after a yes. If another large file is asked about first, the announcement stays until it
  is this one's turn.
- `Keep mine` and `Keep in editor` leave the text alone and remove the announcement. The same change
  is not announced again, and the next `Save` writes without asking. A later, different change is
  announced again.
- `Save As…` shows the file picker, so that both versions are kept.

### Saving over a change

- `Save`, while a change is announced, asks first:
  `“name” changed on disk since you opened it. Overwrite it?` with `Overwrite`, `Save As…` and
  `Cancel`.
- `Overwrite` writes the text of the tab the question names.
- `Cancel` writes nothing, and the announcement is shown again.
- The question goes away if the file is loaded again instead.
- Saving under a new name asks nothing more.

### Known problems

- #277: a file that is open through a link to another folder is not watched. A change is not
  announced, and `Save` overwrites it without asking.
- #286: while a program keeps writing in the folder of one open file, changes to the other open
  files are not announced either, and `Save` overwrites them without asking.
- #278: after `Keep in editor` the announcement comes back with the next change to any file in that
  folder, and `Save` asks again.
- #323: text that is typed while `Reload` reads the file, or saved to the same file while `Reload`
  or `Reopen as…` reads it, is replaced by the older text from the disk, and nothing says so.
- #232: the announcement stays when a file is moved away and back, or is put back with its old time
  and size.
- #211: a change is noticed a moment late, and a `Save` in that moment overwrites it without asking.
- #207: `Save` in the question about closing a tab, and `Save all` when quitting, overwrite
  a changed file without this question.
- #218: the question about overwriting stays when another tab is selected or when its own
  tab is closed, and its `Save As…` then saves the tab that is active, not the one it names.
- #250: nothing marks a tab whose file changed until that tab is selected.
- #208: a tab whose file was deleted is not unsaved, so it closes without asking, although its text
  exists nowhere else. It should count as unsaved (ADR-0133).
- #404: a text that was kept with `Keep mine` does not count as unsaved, so its tab closes without asking.
- #209: if the same file is open in two tabs, only one of them is told about a change.
- #462: if one byte that does not fit gets into a UTF-8 file, `Reload` shows wrong letters, and
  `Reopen as…` refuses `UTF-8`.
- #244: in a narrow window, `Save As…` and `Cancel` can be cut off.

## Out of scope

- Loading a change without asking, even as a setting.
- Comparing or merging the two versions: #53.

## Acceptance

- Noticing: `watch::tests::spawn_watch_reports_a_real_modification`,
  `watch::tests::a_sibling_change_maps_back_to_the_open_file_in_that_dir`,
  `watch::tests::a_write_through_a_symlink_target_still_surfaces_the_open_file`,
  `watch::tests::a_directory_refused_at_the_native_watch_limit_is_polled_instead`,
  `watch::tests::a_change_surfaces_by_polling_when_the_native_watcher_cannot_start`,
  `watch::tests::every_directory_is_polled_when_the_native_watcher_cannot_start`,
  `tests::the_watch_set_tracks_open_titled_tabs`.
- What is not announced: `app::tests::our_own_write_is_not_seen_as_an_external_change`,
  `app::tests::a_touch_with_no_content_change_does_not_prompt`,
  `tests::our_own_save_is_not_mistaken_for_an_external_change`.
- The text stays: `app::tests::watch_verdicts_never_touch_the_buffer`,
  `app::tests::external_change_while_clean_marks_modified_without_touching_the_buffer`,
  `app::tests::external_change_while_dirty_preserves_unsaved_edits`,
  `app::tests::a_deleted_file_is_marked_gone_and_keeps_the_buffer`.
- The announcement: `tests::a_disk_change_arms_the_reload_bar_for_a_clean_tab`,
  `tests::a_deleted_file_marks_the_tab_gone_and_keeps_the_text`.
- Answers: `app::tests::reload_from_disk_emits_a_reload_then_replaces_the_buffer`,
  `tests::a_reload_that_lands_after_a_tab_switch_rebuilds_the_reloaded_tabs_buffer`,
  `tests::a_reload_for_a_tab_closed_meanwhile_touches_no_buffer`,
  `tests::a_file_that_arrives_after_its_tab_was_saved_under_another_name_is_ignored`,
  `ui_tests::cancelling_the_reload_of_a_large_file_keeps_the_text_and_the_announcement`,
  `ui_tests::the_question_about_another_tab_warns_about_its_edits_and_hides_no_announcement`,
  `ui_tests::load_anyway_for_a_deleted_file_shows_the_error_and_the_announcement`,
  `app::tests::keep_mine_adopts_the_disk_baseline_and_stops_re_prompting`,
  `ui_tests::disk_changed_bar_keep_mine_button_dismisses_it`,
  `ui_tests::disk_changed_bar_reload_button_is_wired`.
- The encoding after `Reload`: `app::tests::a_reload_recognises_the_encoding_again_if_the_bytes_show_a_different_one`,
  `app::tests::a_reload_does_not_use_an_encoding_that_was_not_saved`,
  `app::tests::a_reload_keeps_the_encoding_if_the_bytes_show_no_other`,
  `app::tests::a_reload_cannot_see_every_new_encoding`,
  `app::tests::one_byte_that_does_not_fit_makes_a_reload_guess`,
  `app::tests::a_growing_log_ends_up_right_wherever_it_was_cut_off`,
  `encoding::tests::owned_and_borrowed_decoders_agree`,
  `encoding::tests::a_file_that_does_not_fit_its_old_encoding_is_read_as_when_it_is_opened`,
  `stress::a_reload_that_keeps_the_encoding_does_not_guess_it`,
  `tests::a_file_saved_in_another_encoding_by_another_program_survives_reload_and_save`,
  `tests::a_reload_after_an_encoding_was_chosen_but_not_saved_shows_the_file`,
  `tests::a_reload_keeps_the_encoding_the_file_was_reopened_in`.
- Saving over a change: `app::tests::stale_save_guard_prompts_before_overwriting_a_changed_file`,
  `app::tests::save_as_to_a_new_path_ignores_a_stale_status`,
  `tests::saving_over_a_changed_file_raises_then_cancels_the_overwrite_bar`,
  `tests::loading_a_tab_again_withdraws_the_question_about_overwriting_its_file`,
  `ui_tests::overwrite_bar_cancel_button_abandons_the_write`,
  `app::tests::answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing`.
- No test: the wording of the announcements and of the question.
- No test: the announcement goes away when the file gets its old content back.
- No test: `Overwrite` writes the file (#267).
- First contact: `evals/changes-from-outside.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #236 | `Reload` asks first if the file is very large | accepted |
| #210 | `Load anyway` reads the file again, so a change made while the question waited is not lost | accepted |
| #213 | `Reload` does not read the file in an encoding that was only chosen for the next save | accepted |
| #287 | `Reload` recognises the encoding again, as when a file is opened, unless the user chose it by hand | accepted |
| #386 | `Reload` keeps the encoding of the file, whoever chose it, unless the bytes show a different one. This replaces the row of #287 (ADR-0247) | accepted |
| #386 | `Reload` also keeps the encoding if a file in `Shift_JIS`, `GBK` or another old one, or in UTF-16 without a BOM, ends in the middle of a letter, as a log can. That letter is shown as one `�`. Without this row, such a file mostly becomes `Windows-1252` and stays that. A damaged byte elsewhere in the file still does this | proposed |
| #386 | An empty file keeps its encoding and its BOM when it is reloaded. Without this row, a file that had a BOM becomes UTF-8 without one when it is emptied | proposed |
| #387 | A UTF-8 file that ends in the middle of a letter is still UTF-8 after `Reload`, with one `�` at the end, if an earlier letter is not ASCII (ADR-0248) | accepted |
