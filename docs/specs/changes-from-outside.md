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
- It is not shown while the app asks about overwriting a file, or while a tab or the app waits for a
  save before it closes. It comes back afterwards.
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
  gone, and the caret is at the start. A language chosen by hand stays. The file is read in the
  encoding the tab has; it is not recognised again.
- `Reload` works on the tab it was pressed in, even if another tab is selected before the file is
  read.
- `Keep mine` and `Keep in editor` leave the text alone and remove the announcement. The same change
  is not announced again, and the next `Save` writes without asking, unless parts of the file could
  not be read; see [encodings](encodings.md). A later, different change is announced again.
- `Save As…` shows the file picker, so that both versions are kept.

### Saving over a change

- `Save`, while a change is announced, asks first:
  `“name” changed on disk since you opened it. Overwrite it?` with `Overwrite`, `Save As…` and
  `Cancel`. `Save` in the question about closing a tab and `Save all` when quitting ask the same.
- If parts of the file could not be read, the question says that as well; see
  [encodings](encodings.md).
- The question goes away when the file is read again, and then it counts as cancelled. It also goes
  away when a save of the file that was still running is done, and then closing or quitting goes on.
  What was typed since that save began stays unsaved.
- Each answer is about the tab the question names, even if another one is active. `Overwrite` writes
  its text, and `Save As…` shows the file picker for it.
- `Cancel` writes nothing, and the announcement is shown again.
- A tab that was going to close, or the app if it was going to quit, does so once the file is
  written, under its own name or a new one. `Cancel`, or closing the file picker without a choice,
  calls that off.
- There is one question about overwriting at a time. When quitting, the files are asked about one
  after the other. If the user saves another changed file while the question is shown, the question
  about that file takes its place, and the first one counts as cancelled.
- Saving under a new name asks nothing more.

### Known problems

- #277: a file that is open through a link to another folder is not watched. A change is not
  announced, and `Save` overwrites it without asking.
- #286: while a program keeps writing in the folder of one open file, changes to the other open
  files are not announced either, and `Save` overwrites them without asking.
- #278: after `Keep in editor` the announcement comes back with the next change to any file in that
  folder, and `Save` asks again.
- #232: the announcement stays when a file is moved away and back, or is put back with its old time
  and size.
- #211: a change is noticed a moment late, and a `Save` in that moment overwrites it without asking.
- #218: the question about overwriting stays when another tab is selected or when its own
  tab is closed. For a file that was deleted it also says that it changed. If parts of that file could
  not be read, the app asks about overwriting it even after `Keep in editor`.
- #305: a double click on `Overwrite` while quitting also answers the question about the next file,
  which appears between the two clicks.
- #305, too: when the tab that is being closed is not the active one, a double click on `Overwrite`
  can press `Reload` in the announcement for the active tab. Its unsaved text is then gone.
- #334: after an ordinary `Save`, `Reload` is offered until the file is written, because the app does
  not know which saves are running. Pressing it can put the other program's text into the tab. The tab
  then counts as unsaved, but the next `Save` overwrites the user's own text.
- #319: an Arabic or Hebrew file name turns the whole question around.
- #314: if two open files have the same name, the question about overwriting does not say which one
  it is about.
- #250: nothing marks a tab whose file changed until that tab is selected.
- #208: a tab whose file was deleted is not unsaved, so it closes without asking, although its text
  exists nowhere else. It should count as unsaved (ADR-0133).
- #209: if the same file is open in two tabs, only one of them is told about a change.
- #213: after another encoding was chosen but not saved, `Reload` reads the file in the new
  encoding and not in the one it is written in.
- #287: if the other program saved the file in a different encoding, `Reload` shows `�` for the
  letters it cannot read. A message says so, and the next save asks first.
- #244: in a narrow window, `Save As…` in the announcement can be cut off.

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
  `tests::a_deleted_file_marks_the_tab_gone_and_keeps_the_text`,
  `tests::reload_is_not_offered_while_quitting_waits_for_a_write`,
  `tests::reload_is_not_offered_while_another_tab_waits_for_its_write_to_close`,
  `app::tests::closing_waits_for_a_save_until_it_is_done_or_called_off`.
- Answers: `app::tests::reload_from_disk_emits_a_reload_then_replaces_the_buffer`,
  `tests::a_reload_that_lands_after_a_tab_switch_rebuilds_the_reloaded_tabs_buffer`,
  `tests::a_reload_for_a_tab_closed_meanwhile_touches_no_buffer`,
  `app::tests::keep_mine_adopts_the_disk_baseline_and_stops_re_prompting`,
  `ui_tests::disk_changed_bar_keep_mine_button_dismisses_it`,
  `ui_tests::disk_changed_bar_reload_button_is_wired`.
- Saving over a change: `app::tests::stale_save_guard_prompts_before_overwriting_a_changed_file`,
  `app::tests::save_as_to_a_new_path_ignores_a_stale_status`,
  `tests::saving_over_a_changed_file_raises_then_cancels_the_overwrite_bar`,
  `ui_tests::overwrite_bar_cancel_button_abandons_the_write`,
  `ui_tests::overwrite_bar_save_as_button_is_about_the_file_it_names`,
  `tests::save_as_in_the_overwrite_question_is_about_the_file_it_names`,
  `tests::save_as_in_the_toolbar_takes_the_place_of_the_question_about_its_tab`,
  `tests::a_question_about_another_file_cancels_the_overwrite_question_it_replaces`,
  `tests::an_answer_to_a_question_that_is_gone_does_nothing`,
  `app::tests::a_changed_file_is_never_overwritten_without_an_answer`,
  `app::tests::answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing`.
- A question that goes away:
  `tests::reading_a_file_again_takes_back_the_question_about_overwriting_it`,
  `tests::reading_another_file_again_leaves_the_overwrite_question`,
  `tests::a_refused_reopen_leaves_the_overwrite_question`,
  `tests::a_finished_save_takes_back_the_question_of_a_second_save`,
  `tests::a_finished_save_as_takes_back_the_question_about_the_old_file`,
  `tests::a_close_or_quit_goes_on_when_a_finished_save_takes_back_its_question`.
- Saving over a change when closing or quitting: see [unsaved changes](unsaved-changes.md).
- The question: `tests::one_question_names_both_reasons_not_to_overwrite_a_file`.
- No test: the wording of most announcements.
- No test: the announcement goes away when the file gets its old content back.
- No test: `Overwrite` writes the file (#267).
- First contact: `evals/changes-from-outside.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #207 | `Save` in the question about closing a tab, and `Save all` when quitting, ask before they overwrite a file that another program has changed. `Save all` asks about one file after the other. Every answer, `Save As…` too, is about the file that the question names (ADR-0007) | accepted |
| #214 | If parts of a file could not be read, the app asks before the first save over it. This also holds for closing and quitting (ADR-0224); see [encodings](encodings.md) | accepted |
| #214 | An open question about overwriting a file goes away by itself when the file is read again or an earlier save of it is done. This holds for a file that changed on disk and for one with parts that could not be read. Reading it again also calls off a close or a quit that waited for the answer | accepted |
