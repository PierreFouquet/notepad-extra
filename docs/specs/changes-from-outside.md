# Changes from outside

Status: accepted
Issue: #157, #51, #127, #143, #171, #175

Another program can change, move or delete a file that is open here. The app says so and leaves the
decision to the user.

## Contract

### Noticing

- Every open file that has a place on the disk is watched for as long as its tab is open. The app
  watches the folders of the files (ADR-0045).
- A change is noticed about a third of a second after the other program stops writing. If something
  keeps writing in the folder of an open file, such as a log, the app does not wait for it to stop. It
  then takes about two seconds.
- Whenever a file is opened, closed or saved under a new name, the app looks once at all open files.
  So a change right before that, or while the file was being loaded, is announced too.
- If the folder of an open file is missing, the app looks for it every two seconds. Once it is there
  again, changes to the file are noticed as before (ADR-0045).
- If so much happens at once that the system loses file events, the app looks at all open files.
- Where the system refuses to watch a folder, or cannot watch at all, the app looks at the files
  every two seconds instead (ADR-0046).
- The window does not wait while the app looks at the files, even if a drive answers slowly.
- A file counts as changed when its time or size differs and its content differs too (ADR-0044). A
  file that was only touched, or written again with the same content, is not announced. On Linux, some
  system files such as `/proc/meminfo` have a new content each time they are read. So they are
  announced as soon as they are opened.
- A save made by the app itself is not announced.
- A file that is open through a symbolic link is announced when the file behind the link changes, even
  if that is in another folder. The same goes for a file whose path leads through a link to a folder.
  If the link is pointed somewhere else, the file it now leads to counts (ADR-0045).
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

- `Reload`, `Keep mine` and `Keep in editor` are for the file that the announcement names, even if
  another tab becomes active before the app has acted on them or has read the file.
- `Reload` replaces the text with the file from the disk. Unsaved edits and the undo history are
  gone, and the caret is at the start. A language chosen by hand stays. The file is read in the
  encoding the tab has; it is not recognised again.
- `Keep mine` and `Keep in editor` leave the text alone and remove the announcement. The same change
  is not announced again, and the next `Save` writes without asking. A later, different change is
  announced again.
- `Keep in editor` holds until the file is there again, whatever else happens in its folder. If the
  file then cannot be read, or has a content the tab does not know, that is announced. If it is
  deleted again, that is announced too.
- `Save As…` shows the file picker, so that both versions are kept.

### Saving over a change

- `Save`, while a change is announced, asks first:
  `“name” changed on disk since you opened it. Overwrite it?` with `Overwrite`, `Save As…` and
  `Cancel`.
- `Overwrite` writes the text of the tab the question names.
- `Cancel` writes nothing, and the announcement is shown again.
- Saving under a new name asks nothing more.

### Known problems

- #328: while something keeps writing in the folder, or if another file is opened or closed during the
  save, the app now and then announces its own save, and the next `Save` can ask whether to overwrite.
  The announcement goes away when the save is done, or on a slow drive with the next change in the
  folder. If the file was gone and the save makes it again, the app can say for a moment that it was
  deleted.
- #329: after `Keep mine` on a log that is still being written, the announcement comes back about two
  seconds later, each time.
- #384: a change that keeps the size of the file is never noticed if it happens while the app is
  opening or loading the file. `Save` then overwrites it without asking.
- #385: if a folder above the one of an open file is renamed, the app does not notice. On Windows that is
  also so for the folder of the file itself. `Save` makes the old folder again and writes a second copy
  there.
- #424: if a drive no longer answers, the window can stand still when a file from it is opened or loaded
  again, or when such a file was only touched or is gone. If any file is then opened or closed, or if
  the folder of one is deleted or made again, changes to files on other drives are not noticed either
  until the drive answers, and `Save` overwrites them without asking.
- #209: if a file that is open already is opened a second time and changes while it is being loaded, the
  new tab is not told, and its `Save` overwrites the change without asking.
- #431: if the file cannot be read, or the app cannot find out whether it is there, `Keep in editor`
  holds only until the next change in its folder, or until any file is opened, closed or saved under a
  new name.
- #447: `Save As…` in the announcement saves the tab that is active when the app acts on it. That
  can be another one than the announcement names.
- #211: a change is noticed a moment late, and a `Save` in that moment overwrites it without asking.
- #207: `Save` in the question about closing a tab, and `Save all` when quitting, overwrite
  a changed file without this question.
- #218: the question about overwriting stays when another tab is selected or when its own
  tab is closed, and its `Save As…` then saves the tab that is active, not the one it names.
  It also stays when the file gets its old content back.
- #250: nothing marks a tab whose file changed until that tab is selected.
- #208: a tab whose file was deleted is not unsaved, so it closes without asking, although its text
  exists nowhere else. It should count as unsaved (ADR-0133).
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
  `watch::tests::a_save_is_reported_once_and_soon`,
  `watch::tests::a_change_is_reported_while_a_folder_is_never_quiet`,
  `watch::tests::a_sibling_change_maps_back_to_the_open_file_in_that_dir`,
  `watch::tests::a_write_through_a_symlink_target_still_surfaces_the_open_file`,
  `watch::tests::a_link_is_reported_once_for_events_in_its_own_and_its_targets_folder`,
  `watch::tests::a_directory_refused_at_the_native_watch_limit_is_polled_instead`,
  `watch::tests::a_change_surfaces_by_polling_when_the_native_watcher_cannot_start`,
  `watch::tests::every_directory_is_polled_when_the_native_watcher_cannot_start`,
  `tests::the_watch_set_tracks_open_titled_tabs`.
- The look at all open files: `tests::a_change_right_before_a_new_watch_is_announced`,
  `tests::a_change_while_the_file_is_loaded_is_announced`,
  `tests::save_as_onto_a_link_is_announced_for_the_file_behind_it`,
  `tests::every_changed_file_is_announced`,
  `tests::a_change_that_keeps_the_size_is_announced`.
- The watch goes on after that look: `tests::a_watch_goes_on_after_its_first_look`.
- A folder that is deleted and made again:
  `tests::a_folder_that_was_deleted_and_made_again_is_watched_again`,
  `watch::tests::a_watch_ends_when_its_folder_was_made_again`,
  `watch::tests::a_polled_watch_ends_when_its_folder_is_deleted`,
  `watch::tests::a_watch_ends_when_a_missing_folder_is_back`,
  `watch::tests::a_watch_ends_when_a_folder_went_away_before_it_began`,
  `watch::tests::a_folder_that_was_made_again_is_another_one`,
  `watch::tests::two_folders_made_at_the_same_moment_are_not_the_same`.
- A folder with very many events a second:
  `watch::tests::a_folder_is_looked_up_for_the_report_and_not_for_each_event`.
- Lost file events: `watch::tests::lost_events_lead_to_a_report_of_every_file`.
- Links on the way to a file: `tests::the_file_that_a_link_leads_to_later_is_watched`,
  `watch::tests::a_file_behind_links_also_has_the_folder_of_each_link`,
  `watch::tests::a_file_without_links_has_one_folder`,
  `watch::tests::a_link_in_the_root_folder_does_not_count`,
  `watch::tests::links_in_a_circle_come_to_an_end`.
- The same file in two tabs: `tests::both_tabs_of_a_file_are_told_about_a_change`.
- A slow drive does not stop the window when a change is reported:
  `tests::a_report_does_not_make_the_window_wait_for_the_drive`,
  `tests::a_report_does_not_make_the_window_wait_for_a_changed_file`.
- What is not announced: `app::tests::our_own_write_is_not_seen_as_an_external_change`,
  `app::tests::a_touch_with_no_content_change_does_not_prompt`,
  `tests::a_file_is_not_read_again_until_it_changes_again`,
  `tests::our_own_save_is_not_mistaken_for_an_external_change`,
  `tests::a_new_watch_does_not_announce_our_own_save`,
  `tests::a_new_watch_does_not_repeat_what_was_answered`,
  `tests::a_new_watch_announces_nothing_for_a_pipe_or_a_system_file_that_stays_the_same`.
- The text stays: `app::tests::watch_verdicts_never_touch_the_buffer`,
  `app::tests::external_change_while_clean_marks_modified_without_touching_the_buffer`,
  `app::tests::external_change_while_dirty_preserves_unsaved_edits`,
  `app::tests::a_deleted_file_is_marked_gone_and_keeps_the_buffer`.
- The announcement: `tests::a_disk_change_arms_the_reload_bar_for_a_clean_tab`,
  `tests::a_deleted_file_marks_the_tab_gone_and_keeps_the_text`.
- The announcement goes away: `tests::a_file_moved_away_and_back_is_no_longer_announced`,
  `tests::an_announcement_goes_away_only_when_the_file_has_its_old_content_back`,
  `tests::a_change_during_a_reload_stays_announced`,
  `tests::a_slow_check_does_not_take_back_a_newer_announcement`,
  `tests::an_announcement_stays_if_the_file_is_gone_before_the_check_ends`,
  `tests::our_own_save_is_not_announced_beyond_the_next_check`,
  `tests::a_save_after_the_look_ends_the_message_that_the_file_is_gone`.
- Answers: `app::tests::reload_from_disk_emits_a_reload_then_replaces_the_buffer`,
  `tests::a_reload_that_lands_after_a_tab_switch_rebuilds_the_reloaded_tabs_buffer`,
  `tests::a_reload_for_a_tab_closed_meanwhile_touches_no_buffer`,
  `app::tests::keep_mine_adopts_the_disk_baseline_and_stops_re_prompting`,
  `app::tests::keep_in_editor_remembers_that_the_file_is_gone`,
  `tests::keep_in_editor_ends_when_the_file_is_there_again`,
  `tests::a_slow_check_does_not_bring_a_deleted_file_back`,
  `tests::a_file_that_is_back_but_cannot_be_read_is_announced`,
  `tests::a_file_that_cannot_be_looked_at_is_announced`,
  `tests::a_file_that_is_back_is_announced_although_it_goes_on_changing`,
  `ui_tests::disk_changed_bar_keep_mine_button_dismisses_it`,
  `ui_tests::deleted_file_bar_keep_in_editor_button_dismisses_it`,
  `ui_tests::disk_changed_bar_buttons_answer_for_the_file_that_the_bar_names`,
  `tests::reload_is_for_the_file_that_the_bar_names`,
  `tests::keep_mine_is_for_the_file_that_the_bar_names`,
  `app::tests::answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing`.
- Saving over a change: `app::tests::stale_save_guard_prompts_before_overwriting_a_changed_file`,
  `app::tests::save_as_to_a_new_path_ignores_a_stale_status`,
  `tests::saving_over_a_changed_file_raises_then_cancels_the_overwrite_bar`,
  `ui_tests::overwrite_bar_cancel_button_abandons_the_write`,
  `app::tests::answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing`.
- No test: the wording of the announcements and of the question.
- No test: `Overwrite` writes the file (#267).
- No test: the look at all open files comes after the new watch has started, and not before. Otherwise a
  change between the two would be missed.
- No test: while the app looks at a file on a drive that hangs, files on other drives can still be opened
  and saved. The tests have no such drive.
- No test: while the app looks for a missing folder on a drive that takes a minute to say no, changes to
  files on other drives are announced.
- No test: the time of a changed file is taken before it is read. Otherwise a change during the read that
  keeps the size would be missed.
- First contact: `evals/changes-from-outside.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #286 | A change is reported after about two seconds at the latest, even if something keeps writing in a watched folder | accepted |
| #277 | A change to the file behind a symbolic link is reported even if that file is in another folder | accepted |
| #232 | The announcement also goes away when the file comes back with its old time and size | accepted |
| #278 | `Keep in editor` is remembered until the file is there again. Until then the announcement does not come back, and `Save` does not ask | accepted |
| #393 | `Reload`, `Keep mine` and `Keep in editor` are for the file that the announcement names, even if another tab has become active | accepted |
| #343 | Whenever a file is opened, closed or saved under a new name, the app looks once at all open files, so that a change is announced even if it happened right before that or while the file was being loaded | accepted |
| #414 | If the folder of an open file is deleted and made again, the app notices that, and changes to the file are announced again | accepted |
| #355 | If a link on the way to an open file is pointed somewhere else, the app notices that, and changes to the file it now leads to are announced | accepted |
| #402 | If the system loses file events, the app looks at all open files, so that no change by another program goes unnoticed | accepted |
| #330 | While a program writes into a watched folder without a pause, the app does not ask the disk about the folder for every write, so that a change is still announced within about two seconds | accepted |
| #309 | While a change is announced, the file is not read again only because it keeps growing | accepted |
