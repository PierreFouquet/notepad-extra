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
- A save made by the app itself is not announced in the tab that was saved. If another tab has the
  same file, the save is a change from outside for that one (ADR-0221).
- A file that is open through a symbolic link is announced when the file behind the link changes, if
  both are in the same folder (ADR-0045).
- The app never changes the text in the tab without being told to (ADR-0043).

### Announcing

- The announcement is shown under the tabs while the tab it belongs to is active. For another tab it
  appears when that tab is selected.
- It is not shown while the tab itself is being saved, while the app asks about overwriting a file, or
  while a tab or the app waits for a save before it closes. It comes back afterwards, but not for what
  the tab has saved itself.
- While a tab is being saved, the app does not look at its file. It does so once the save has ended or
  failed.
- A changed file, with nothing unsaved in the tab: `“name” changed on disk.` with `Reload` and
  `Keep mine`.
- A changed file, with unsaved edits in the tab:
  `“name” changed on disk, and you have unsaved edits.` with `Reload`, `Keep mine` and `Save As…`.
- A file that is deleted, renamed or no longer readable:
  `“name” was deleted or moved on disk. Your text is kept here.` with `Save As…` and
  `Keep in editor`.
- If the file gets its old content back, the announcement goes away.
- If several tabs have the file, each of them shows the announcement and is answered on its own.

### Answering

- `Reload` replaces the text with the file from the disk. Unsaved edits and the undo history are
  gone, and the caret is at the start. A language chosen by hand stays. The file is read in the
  encoding the tab has; it is not recognised again.
- `Reload` works on the tab it was pressed in, even if another tab is selected before the file is
  read.
- `Keep mine` and `Keep in editor` leave the text alone and remove the announcement. The same change
  is not announced again, and the next `Save` writes without asking. A later, different change is
  announced again.
- `Save As…` shows the file picker, so that both versions are kept.

### Saving over a change

- `Save`, while a change is announced, asks first:
  `“name” changed on disk since you opened it. Overwrite it?` with `Overwrite`, `Save As…` and
  `Cancel`. `Save` in the question about closing a tab and `Save all` when quitting ask the same.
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
- #465: if two tabs have one file through hard links in two folders, what one of them saves is
  not announced in the other, and `Save` there overwrites it without asking.
- #424: if an open file is on a network drive that no longer answers, the window stands still when
  that file is opened again, or a copy of it with the same time, when something changes in its
  folder while the tab is not being saved, or when a save to it has failed. It goes on when the
  system gives up on the drive.
- #218: the question about overwriting stays when another tab is selected or when its own
  tab is closed. For a file that was deleted it also says that it changed.
- #305: a double click on `Overwrite` while quitting also answers the question about the next file,
  which appears between the two clicks.
- #305, too: when the tab that is being closed is not the active one, a double click on `Overwrite`
  can press `Reload` in the announcement for the active tab. Its unsaved text is then gone.
- #319: an Arabic or Hebrew file name turns the whole question around.
- #314: if two open files have the same name, the question about overwriting does not say which one
  it is about.
- #250: nothing marks a tab whose file changed until that tab is selected.
- #208: a tab whose file was deleted is not unsaved, so it closes without asking, although its text
  exists nowhere else. It should count as unsaved (ADR-0133).
- #343: after `Save As` onto a link to a file that is open in another tab, that tab is not told, and
  `Save` there overwrites the file without asking.
- #213: after another encoding was chosen but not saved, `Reload` reads the file in the new
  encoding and not in the one it is written in.
- #287: if the other program saved the file in a different encoding, `Reload` shows `�` for the
  letters it cannot read, and the next save writes them into the file.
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
  `tests::a_check_reports_the_size_of_the_text_it_has_read`,
  `tests::our_own_save_is_not_mistaken_for_an_external_change`.
- The text stays: `app::tests::watch_verdicts_never_touch_the_buffer`,
  `app::tests::external_change_while_clean_marks_modified_without_touching_the_buffer`,
  `app::tests::external_change_while_dirty_preserves_unsaved_edits`,
  `app::tests::a_deleted_file_is_marked_gone_and_keeps_the_buffer`.
- The announcement: `tests::a_disk_change_arms_the_reload_bar_for_a_clean_tab`,
  `tests::a_deleted_file_marks_the_tab_gone_and_keeps_the_text`,
  `tests::reload_is_not_offered_while_quitting_waits_for_a_write`,
  `tests::reload_is_not_offered_while_another_tab_waits_for_its_write_to_close`,
  `tests::reload_is_not_offered_while_the_tab_is_being_saved`,
  `tests::the_file_is_looked_at_after_a_save_and_not_during_it`,
  `tests::what_another_program_writes_during_a_save_is_announced_after_it`,
  `tests::a_check_that_ends_after_a_save_does_not_announce_it`,
  `app::tests::closing_waits_for_a_save_until_it_is_done_or_called_off`.
- Two tabs with one file: `tests::every_tab_with_the_file_is_told_about_a_change`,
  `app::tests::what_one_tab_saves_has_changed_on_disk_for_another_with_the_same_file`.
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
- Saving over a change when closing or quitting: see [unsaved changes](unsaved-changes.md).
- No test: the wording of the announcements and of the question.
- No test: the announcement goes away when the file gets its old content back.
- No test: `Overwrite` writes the file (#267).
- First contact: `evals/changes-from-outside.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #207 | `Save` in the question about closing a tab, and `Save all` when quitting, ask before they overwrite a file that another program has changed. `Save all` asks about one file after the other. Every answer, `Save As…` too, is about the file that the question names (ADR-0007) | accepted |
| #209 | If two tabs have the same file, both are told about changes. What one of them saves is a change from outside for the other (ADR-0221) | accepted |
| #334 | While a tab is being saved, it does not say that its file has changed, and does not offer `Reload`. If another program has changed the file during the save, the tab says so when the save is done | accepted |
