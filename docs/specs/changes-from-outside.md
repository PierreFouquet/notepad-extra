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
  So a change right before that, or while the file was being loaded, is announced too. After `Reload` and
  `Reopen as…`, it looks at that file.
- If the folder of an open file is missing, the app looks for it every two seconds. It also looks for a
  file whose drive is gone, even if the folder stays, but not if another program was still using the
  drive (#521). Once the file is there again, changes to it are noticed as before (ADR-0045).
- If so much happens at once that the system loses file events, the app looks at all open files.
- If the system reports that watching has failed, as Windows does when a network share goes away, the app
  starts a new watch two seconds later and looks at all open files.
- Where the system refuses to watch a folder, or cannot watch at all, the app looks at the files
  every two seconds instead (ADR-0046).
- On Linux, the system refuses to watch a folder that may be entered but not listed. There the app looks
  at the time and the size of each open file every two seconds.
- The window does not wait while the app looks at the files, even if a drive answers slowly. Nor do
  other files wait that are opened, saved or looked at meanwhile.
- A log that grows all the time costs little. Once its change is announced, it is not read again for each
  new line.
- A file counts as changed when its time or size differs and its content differs too (ADR-0044). A
  file that was only touched, or written again with the same content, is not announced. On Linux, some
  system files such as `/proc/meminfo` have a new content each time they are read. That is mostly not
  announced, because their time and size stay the same.
- A save made by the app itself is not announced in the tab that was saved. If another tab has the
  same file, the save is a change from outside for that one (ADR-0221).
- A file that is open through a symbolic link is announced when the file behind the link changes, even
  if that is in another folder. The same goes for a file whose path leads through a link to a folder.
  If the link is pointed somewhere else, the file it now leads to counts, even if it has the same time
  and size (ADR-0045).
- The app never changes the text in the tab without being told to (ADR-0043).

### Announcing

- The announcement is shown under the tabs while the tab it belongs to is active. For another tab it
  appears when that tab is selected.
- It is not shown while the tab itself is being saved, while the app asks about overwriting a file, or
  while a tab or the app waits for a save before it closes. It comes back afterwards, but not for what
  the tab has saved itself.
- While a tab is being saved, nothing is announced for it. The app looks at its file once the save has
  ended or failed.
- If the watch saw a file as gone, the app looks at it once more, in the background, before it says so. So a
  save that has made the file again since then is not followed by "deleted or moved".
- A changed file, with nothing unsaved in the tab: `“name” changed on disk.` with `Reload` and
  `Keep mine`.
- A changed file, with unsaved edits in the tab:
  `“name” changed on disk, and you have unsaved edits.` with `Keep mine`, `Reload` and `Save As…`.
- A file that is deleted or renamed: `“name” was deleted or moved on disk. Your text is kept here.` with
  `Save As…` and `Keep in editor`. A folder in the place of the file, or a file that the app cannot even
  look at, has the same message.
- A file that is there but cannot be read: `“name” is there but cannot be read. Your text is kept here.`
  with the same two buttons.
- A file that a failed save has left with only a part of the text: the words and the one button that
  [opening and saving](open-and-save.md) names, in place of the announcements above.
- If the file gets its old content back, the announcement goes away.
- If several tabs have the file, each of them shows the announcement and is answered on its own.

### Answering

- Every button is for the file that the announcement names, even if another tab becomes active before
  the app has acted on it or has read the file. If the tab with that file is closed before that, nothing
  happens. Nor does anything if it was saved under another name, except that `Save As…` still asks for one.
- No button does anything until the announcement has been on the screen for half a second. That time begins
  again when it says something else, but not when the file changes once more (ADR-0273). It is the same for
  the question about overwriting.
- `Keep mine` and `Keep in editor` do nothing if the file was deleted, or came back, just before the app
  acts on them. Nor does `Keep in editor` if the message says something else by then. The new announcement
  stays.
- `Reload` replaces the text with the file from the disk. Unsaved edits and the undo history are
  gone, and the caret is at the start. A language chosen by hand stays.
- `Reload` keeps the [encoding](encodings.md) of the file, whoever chose it, unless the bytes show a
  different one (ADR-0247). Then it is recognised again, as when a file is opened. An empty file shows
  nothing, so it keeps its encoding and its BOM. The bytes show a different one if the file
  - starts with a mark (a BOM), or had one and has none now;
  - is UTF-8 and has a letter that is not ASCII, such as `é` or `日`. Its last letter may be cut off
    after that, as in a log that is still being written (ADR-0248);
  - has bytes that are not valid in the encoding it had. If that is not UTF-8, half a letter at the end does
    not count. It is shown as one `�`.
- If the file has bytes that could not be read, also if it is only half a letter at the end, a message says
  so, and the next save asks first; see [encodings](encodings.md).
- Sometimes the bytes do not show it, for example if another program turns the file from one old encoding
  (any but UTF-8 and UTF-16) into another. Then the letters are wrong, and nothing says so. `Reopen as…`
  corrects that if the list has the right encoding (#299). ADR-0247 names all the cases.
- One damaged byte is enough for the encoding to be guessed, mostly as `Windows-1252`. The letters are wrong
  then, and `Reopen as…` refuses the right encoding until the byte is right again (ADR-0037, ADR-0247).
- An encoding that was picked in the list but not saved is gone after `Reload`, like the unsaved
  edits.
- If the file is very large, `Reload` asks first; see [large files](large-files.md). While the
  question is shown, the announcement is hidden. It comes back after `Cancel`, or if the file cannot
  be loaded after a yes. If another large file is asked about first, the announcement stays until it
  is this one's turn.
- `Keep mine` and `Keep in editor` leave the text alone and remove the announcement.
- `Keep mine` holds until the text is saved or the file is loaded again. Until then no further change to
  the file is announced, not even that it was deleted. The tab counts as unsaved, and `Save` asks before
  it overwrites the file (ADR-0250). If the file gets its old content back, the tab is as it was before
  the change, and the next change is announced.
- A tab whose file is gone counts as unsaved, so closing it or quitting asks first; see
  [unsaved changes](unsaved-changes.md).
- After `Keep in editor`, the next `Save` writes without asking, unless the file is there but cannot be
  read, or parts of it could not be read when it was opened; see [encodings](encodings.md).
- `Keep in editor` holds until the file is there again, whatever else happens in its folder. If the
  file then cannot be read, or has a content the tab does not know, that is announced. If it is
  deleted again, that is announced too.
- For a file that is there but cannot be read, `Keep in editor` holds until the file can be read again or
  is gone, whatever its time and size do. `Save` still asks before it writes over it. If the app cannot even
  look at the file, for example because the drive no longer answers, it holds until that changes.
- `Save As…` shows the file picker, so that both versions are kept. It starts in the folder of the file. The
  name is filled in only if the file is missing (ADR-0293).

### Saving over a change

- `Save`, while a change is announced or after `Keep mine`, asks first:
  `“name” changed on disk. Overwrite it?` with `Save As…`, `Overwrite` and `Cancel`. `Save` in the
  question about closing a tab and `Save all` when quitting ask the same.
- If another open tab has a different file with the same name, the question also names the folder, with
  its whole path: `“notes.txt” in /home/me/x changed on disk. Overwrite it?` This holds for each form of
  the question.
- While another tab is still saving to the file, the question says `Another tab is saving “name”. Overwrite
  it?`, because nothing has changed on the disk yet. Once that save has ended, it says that the file changed.
  That goes for a save that failed too, because it can leave the file cut off.
- If the tab already knows that the file has changed, or that parts of it could not be read, the question says
  that and not that another tab is saving. The other save can fail, and then `Overwrite` writes over what is in
  the file now.
- Right before it writes, the app looks at the time and the size of the file once more (ADR-0271). If
  another program has changed, moved or deleted it, and the user was not asked about that yet, nothing is
  written, and the app asks the same question. So it does not matter whether the change was announced. A
  folder that was moved is not made again before the user has answered.
- The app's own saves are no reason to ask, not even on a drive that rounds the time of a file. Nor is a
  file that was only touched.
- Only what another program writes in the moment after the last look can still be lost. That is about
  0.1 ms. Where the text goes straight into the old file, it is the whole time of the save; see [opening and
  saving](open-and-save.md).
- If the time of the file is another one, the app reads the file before it writes, and looks again after
  that. If the file was touched again each time, the save fails after the third time, with `Error: Failed to
  save file: another program keeps changing it`.
- If parts of the file could not be read, the question says that as well; see
  [encodings](encodings.md).
- The question goes away when the file is read again, and then it counts as cancelled. It also goes
  away when a save of the tab to the file of the question is done, and then closing or quitting goes on.
  What was typed since that save began stays unsaved. The question stays while another tab is about to
  write over that file.
- When an earlier save to another file is done, such as a `Save As…`, the question stays until it is
  answered (#629). It still goes if a newer save of the tab was started after the question came up.
- Such a question goes after any save that leaves the app not waiting for the answer, also one that
  was held back or has failed (#611).
- The question has the name of the file that it is about. `Overwrite` writes the tab's text to that file,
  also if the tab goes to another one by then. After that the tab belongs to the file of the question.
- Each answer is about the tab of the question, even if another one is active. `Overwrite` writes its
  text, and `Save As…` shows the file picker for it. If the tab has no file any more, `Overwrite` asks for
  a place; see [unsaved changes](unsaved-changes.md).
- `Overwrite` is about the file as it was when the question came up. If another program has changed it
  again since then, or has only touched it, the app asks again. So `Overwrite` does nothing for a file that
  changes faster than the user can answer, such as a log that gets a line each second. `Save As…` with the
  same name overwrites such a file.
- That also holds for a file that is not the tab's (#628). The app only reports an error then if the tab
  was closed or loaded again meanwhile. If the app has not looked at such a file yet when `Overwrite` is
  chosen, it asks again.
- If the tab was closed with `Don’t Save` during the save, was loaded again meanwhile, or has gone to
  another file, nobody can be asked. The file is left alone then, a message says so, and neither the tab
  closes nor the app quits. In the first two cases the text that the user had saved comes back as a new
  unsaved tab; see [opening and saving](open-and-save.md).
- `Cancel` writes nothing, and the announcement is shown again.
- The question goes away if the file is loaded again instead, or if its tab is closed. When quitting,
  the app then goes on with the next file; see [unsaved changes](unsaved-changes.md).
- A tab that was going to close, or the app if it was going to quit, does so once the file is
  written, under its own name or a new one. `Cancel`, or closing the file picker without a choice,
  calls that off.
- When quitting, the files are asked about one after the other. If the user saves another changed file
  while the question is shown, the app asks about that file first. The first question then comes back,
  because the window shows one at a time (ADR-0275); see [unsaved changes](unsaved-changes.md).
- Saving under a new name asks nothing more.

### Known problems

- #323: text that is typed while `Reload` reads the file, or saved to the same file while `Reload`
  or `Reopen as…` reads it, is replaced by the older text from the disk, and nothing says so.
- #385: if a folder above the one of an open file is renamed, nothing is announced, and the app only
  notices it when the tab is saved. On Windows that is also so for the folder of the file itself.
- #521: if a drive is taken away while another program is still using it, for example a terminal in one of
  its folders, nothing is announced, neither then nor when the drive is back. The app only notices a change
  when the tab is saved.
- #523: on Linux, what another computer changes on a network drive may not be announced. The app notices it
  when the tab is saved, but Linux can remember the time and the size of such a file for up to a minute. A
  change that is newer than that can be overwritten without asking. A look at the opened file would find it.
  All of that is known from the manual and the code. Nobody has tried it yet.
- #424: if a drive no longer answers, the window can stand still when a file from it is opened or loaded
  again, or when such a file was only touched or is gone. Once the app knows that such a file has changed,
  opening any file can do the same. If any file is then opened or closed, or if the folder of one is
  deleted or made again, changes to files on other drives are not announced either until the drive answers.
  Only `Save` notices them. If the drive only gives up after a while, that takes several
  times as long, because the app asks it nine times about a file that is three folders deep.
- #505: on a drive that only knows the time to the second or to two seconds, such as FAT, a change is
  never noticed if it keeps the size of the file and comes within that time after the version that the
  app has read or saved. `Save` then overwrites it without asking. On other drives the same goes for a
  few milliseconds.
- #513: if a link is pointed at another file with the same time and size, the app can miss that. It
  happens if a tab is opened or closed within the next two seconds, or if the file is just being checked
  or saved. `Save` then overwrites the other file without asking.
- #465: if two tabs have one file through hard links in two folders, what one of them saves is
  not announced in the other. `Save` there asks, but if both save at the same time, one text is lost.
- #218: the question about overwriting stays when another tab is selected. For a file that was
  deleted it also says that it changed. It also stays when the file gets its old content back. If
  parts of the file could not be read, the app asks about overwriting it even after `Keep in
  editor`.
- #684: if the save of another tab to the file fails, the question can say that the file changed, although
  nothing was written.
- #250: nothing marks a tab whose file changed until that tab is selected.
- #462: if one byte that does not fit gets into a UTF-8 file, `Reload` shows wrong letters, and
  `Reopen as…` refuses `UTF-8`.
- #724: the announcement moves the text down. If the end of the text was in view, its last three rows are out of
  view then, for example in a log that keeps growing.

## Out of scope

- Loading a change without asking, even as a setting.
- Comparing or merging the two versions: #53.

## Acceptance

- Noticing: `watch::tests::spawn_watch_reports_a_real_modification`,
  `watch::tests::a_save_is_reported_once_and_soon`,
  `watch::tests::a_change_is_reported_while_a_folder_is_never_quiet`,
  `watch::tests::a_sibling_change_maps_back_to_the_open_file_in_that_dir`,
  `watch::tests::a_write_through_a_symlink_target_still_reports_the_open_file`,
  `watch::tests::a_link_is_reported_once_for_events_in_its_own_and_its_targets_folder`,
  `watch::tests::a_directory_refused_at_the_native_watch_limit_is_polled_instead`,
  `watch::tests::a_change_is_found_by_polling_when_the_native_watcher_cannot_start`,
  `watch::tests::every_directory_is_polled_when_the_native_watcher_cannot_start`,
  `outside_changes::tests::the_watched_files_are_those_of_the_open_titled_tabs`,
  `outside_changes::tests::the_app_listens_to_the_watch_as_soon_as_a_file_is_open`.
- The look at all open files: `outside_changes::tests::a_change_right_before_a_new_watch_is_announced`,
  `outside_changes::tests::a_change_while_the_file_is_loaded_is_announced`,
  `outside_changes::tests::a_change_that_keeps_the_size_is_announced_even_if_the_file_is_just_being_loaded`,
  `io::tests::a_file_is_read_with_its_own_time_although_another_takes_its_place_all_the_time`,
  `io::tests::the_size_of_a_file_is_the_one_from_before_the_read`,
  `outside_changes::tests::save_as_onto_a_link_is_announced_for_the_file_behind_it`,
  `outside_changes::tests::every_changed_file_is_announced`,
  `outside_changes::tests::a_change_that_keeps_the_size_is_announced`.
- The watch goes on after that look: `outside_changes::tests::a_watch_goes_on_after_its_first_look`.
- A folder that is deleted and made again:
  `outside_changes::tests::a_folder_that_was_deleted_and_made_again_is_watched_again`,
  `watch::tests::a_watch_ends_when_its_folder_was_made_again`,
  `watch::tests::a_watch_ends_when_its_folder_is_deleted`,
  `watch::tests::nobody_looks_for_a_missing_folder_after_the_watch`,
  `watch::tests::a_polled_watch_ends_when_its_folder_is_deleted`,
  `watch::tests::a_watch_ends_when_a_missing_folder_is_back`,
  `watch::tests::a_watch_ends_when_a_folder_went_away_before_it_began`,
  `watch::tests::a_folder_that_was_made_again_is_another_one`,
  `watch::tests::two_folders_made_at_the_same_moment_are_not_the_same`.
- A drive that was away and is back: `watch::tests::a_watch_ends_when_a_missing_file_is_back_without_an_event`,
  `watch::tests::a_watch_ends_when_the_file_behind_a_link_is_back_without_an_event`,
  `outside_changes::tests::a_file_on_a_drive_that_is_back_is_not_overwritten_after_keep_in_editor`.
- A folder with very many events a second:
  `watch::tests::a_folder_is_looked_up_for_the_report_and_not_for_each_event`.
- Lost file events: `watch::tests::lost_events_lead_to_a_report_of_every_file`.
- A folder that may not be listed: `watch::tests::a_file_in_a_folder_that_may_not_be_listed_is_looked_at`,
  `watch::tests::a_change_is_reported_in_a_folder_with_the_mode_311`,
  `outside_changes::tests::a_change_in_a_folder_that_may_not_be_listed_is_announced`.
- A watch that failed: `watch::tests::a_watch_ends_when_the_system_says_that_it_failed`. No test with a
  real network share.
- Links on the way to a file: `outside_changes::tests::the_file_that_a_link_leads_to_later_is_watched`,
  `watch::tests::a_file_behind_links_also_has_the_folder_of_each_link`,
  `watch::tests::a_file_without_links_has_one_folder`,
  `watch::tests::a_link_in_the_root_folder_does_not_count`,
  `watch::tests::links_in_a_circle_come_to_an_end`.
- A slow drive does not stop the window when a change is reported:
  `outside_changes::tests::a_report_does_not_make_the_window_wait_for_the_drive`.
- A slow drive holds up neither the window nor other files while a file is read:
  `outside_changes::tests::a_file_that_cannot_be_read_yet_does_not_hold_up_the_others`,
  `outside_changes::tests::a_file_that_is_being_read_is_looked_at_again_only_after_that`,
  `outside_changes::tests::a_read_that_never_ends_is_no_obstacle_for_the_next_file_of_the_tab`.
- What is not announced: `app::outside_changes::tests::our_own_write_is_not_seen_as_an_external_change`,
  `app::outside_changes::tests::a_touch_with_no_content_change_does_not_prompt`,
  `outside_changes::tests::a_file_is_not_read_again_until_it_changes_again`,
  `outside_changes::tests::a_growing_file_is_read_once_and_not_for_each_new_line`,
  `outside_changes::tests::a_kept_file_that_has_its_old_size_again_is_read_only_once`,
  `app::outside_changes::tests::a_file_is_read_again_only_if_something_new_can_be_in_it`,
  `outside_changes::tests::a_check_reports_the_size_of_the_text_it_has_read`,
  `outside_changes::tests::our_own_save_is_not_mistaken_for_an_external_change`,
  `saving::tests::a_check_after_our_own_save_finds_nothing_new`,
  `outside_changes::tests::a_new_watch_does_not_announce_our_own_save`,
  `outside_changes::tests::a_file_that_is_deleted_while_it_is_read_is_announced`,
  `outside_changes::tests::a_new_watch_does_not_repeat_what_was_answered`,
  `outside_changes::tests::a_new_watch_announces_nothing_for_a_pipe_or_a_system_file_that_stays_the_same`.
- The text stays: `app::outside_changes::tests::what_the_watch_finds_never_changes_the_text`,
  `app::outside_changes::tests::external_change_while_clean_marks_modified_without_touching_the_buffer`,
  `app::outside_changes::tests::external_change_while_dirty_preserves_unsaved_edits`,
  `app::outside_changes::tests::a_deleted_file_is_marked_gone_and_keeps_the_buffer`.
- The announcement: `outside_changes::tests::a_disk_change_marks_a_clean_tab_as_changed`,
  `outside_changes::tests::a_deleted_file_marks_the_tab_gone_and_keeps_the_text`,
  `tests::dialogs_writes_and_the_watcher_answer_for_their_own_tab`,
  `outside_changes::tests::reload_is_not_offered_while_quitting_waits_for_a_write`,
  `outside_changes::tests::reload_is_not_offered_while_another_tab_waits_for_its_write_to_close`,
  `outside_changes::tests::reload_is_not_offered_while_the_tab_is_being_saved`,
  `outside_changes::tests::the_file_is_looked_at_after_a_save_and_not_during_it`,
  `outside_changes::tests::what_another_program_writes_during_a_save_is_announced_after_it`,
  `outside_changes::tests::a_check_that_ends_after_a_save_does_not_announce_it`,
  `app::closing::tests::closing_waits_for_a_save_until_it_is_done_or_called_off`.
- Two tabs with one file: `outside_changes::tests::every_tab_with_the_file_is_told_about_a_change`,
  `app::saving::tests::what_one_tab_saves_has_changed_on_disk_for_another_with_the_same_file`.
- The announcement goes away: `outside_changes::tests::a_file_moved_away_and_back_is_no_longer_announced`,
  `outside_changes::tests::an_announcement_goes_away_only_when_the_file_has_its_old_content_back`,
  `outside_changes::tests::a_change_during_a_reload_stays_announced`,
  `outside_changes::tests::a_slow_check_does_not_take_back_a_newer_announcement`,
  `outside_changes::tests::a_slow_check_does_not_announce_a_change_that_is_gone_again`,
  `outside_changes::tests::an_announcement_stays_if_the_file_is_gone_before_the_check_ends`,
  `outside_changes::tests::a_save_that_makes_a_missing_file_again_is_not_followed_by_gone`.
- Answers: `app::outside_changes::tests::reload_from_disk_emits_a_reload_then_replaces_the_buffer`,
  `app::opening::tests::a_reload_announces_the_new_text_before_anything_else`,
  `tests::buffer_sync::every_tabs_buffer_holds_its_documents_text`,
  `tests::a_reload_puts_the_caret_at_the_start`,
  `tests::a_reload_that_lands_after_a_tab_switch_rebuilds_the_reloaded_tabs_buffer`,
  `tests::a_reload_for_a_tab_closed_meanwhile_touches_no_buffer`,
  `opening::tests::a_file_that_arrives_after_its_tab_was_saved_under_another_name_is_ignored`,
  `questions::ui_tests::cancelling_the_reload_of_a_large_file_keeps_the_text_and_the_announcement`,
  `questions::ui_tests::the_question_about_another_tab_warns_about_its_edits_and_hides_no_announcement`,
  `questions::ui_tests::load_anyway_for_a_deleted_file_shows_the_error_and_the_announcement`,
  `app::outside_changes::tests::the_newest_report_is_remembered_whatever_was_answered`,
  `app::outside_changes::tests::after_keep_mine_nothing_is_announced_but_a_save_asks`,
  `app::outside_changes::tests::keep_mine_ends_when_the_file_and_the_text_are_the_same_again`,
  `app::outside_changes::tests::a_text_that_was_kept_is_unsaved`,
  `app::outside_changes::tests::keep_in_editor_remembers_that_the_file_is_gone`,
  `app::outside_changes::tests::keep_in_editor_is_about_what_was_seen_of_the_file`,
  `outside_changes::tests::keep_in_editor_ends_when_the_file_is_there_again`,
  `outside_changes::tests::a_slow_check_does_not_bring_a_deleted_file_back`,
  `outside_changes::tests::a_file_that_is_back_only_while_it_is_read_stays_gone`,
  `outside_changes::tests::a_file_that_is_back_is_announced_although_the_drive_fails_after_that`,
  `outside_changes::tests::a_folder_that_takes_the_place_of_the_file_is_announced`,
  `outside_changes::tests::a_file_that_cannot_be_looked_at_is_announced`,
  `outside_changes::tests::a_file_that_is_back_is_announced_although_it_goes_on_changing`,
  `outside_changes::tests::a_file_that_can_be_read_again_is_announced`,
  `outside_changes::ui_tests::disk_changed_bar_keep_mine_button_dismisses_it`,
  `outside_changes::ui_tests::deleted_file_bar_keep_in_editor_button_dismisses_it`,
  `outside_changes::ui_tests::disk_changed_bar_reload_button_loads_the_file_again`,
  `outside_changes::ui_tests::disk_changed_bar_buttons_answer_for_the_file_that_the_bar_names`,
  `outside_changes::ui_tests::the_recommended_answer_is_the_first_in_the_disk_changed_bar`,
  `outside_changes::tests::reload_is_for_the_file_that_the_bar_names`,
  `outside_changes::tests::keep_mine_is_for_the_file_that_the_bar_names`,
  `outside_changes::tests::keep_mine_is_for_what_the_bar_said`,
  `outside_changes::tests::save_as_in_the_bar_is_for_the_file_that_the_bar_names`,
  `app::outside_changes::tests::answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing`.
- Half a second before an answer: most of the tests are in the spec for [unsaved changes](unsaved-changes.md).
  `pause::tests::a_question_that_said_something_else_in_between_has_a_new_pause`,
  `pause::tests::a_question_that_says_the_same_as_before_has_no_new_pause`.
- The encoding after `Reload`: `app::outside_changes::tests::a_reload_recognises_the_encoding_again_if_the_bytes_show_a_different_one`,
  `app::outside_changes::tests::a_reload_does_not_use_an_encoding_that_was_not_saved`,
  `app::outside_changes::tests::a_reload_keeps_the_encoding_if_the_bytes_show_no_other`,
  `app::outside_changes::tests::a_reload_cannot_see_every_new_encoding`,
  `app::outside_changes::tests::one_byte_that_does_not_fit_makes_a_reload_guess`,
  `app::outside_changes::tests::a_growing_log_ends_up_right_wherever_it_was_cut_off`,
  `app::outside_changes::tests::a_growing_log_in_an_old_encoding_keeps_it_wherever_it_was_cut_off`,
  `encoding::tests::owned_and_borrowed_decoders_agree`,
  `stress::a_reload_that_keeps_the_encoding_does_not_guess_it`,
  `opening::tests::a_file_saved_in_another_encoding_by_another_program_survives_reload_and_save`,
  `opening::tests::a_reload_after_an_encoding_was_chosen_but_not_saved_shows_the_file`,
  `opening::tests::a_reload_keeps_the_encoding_the_file_was_reopened_in`.
- The user and another program change one file, in random orders:
  `tests::no_content_of_another_program_is_lost_in_any_order`.
- Saving over a change: `app::saving::tests::a_save_asks_before_it_overwrites_a_changed_file`,
  `app::saving::tests::save_as_to_a_new_path_ignores_what_is_known_about_the_old_file`,
  `questions::tests::saving_over_a_changed_file_shows_the_overwrite_bar_and_cancel_closes_it`,
  `questions::tests::loading_a_tab_again_withdraws_the_question_about_overwriting_its_file`,
  `questions::ui_tests::overwrite_bar_cancel_button_abandons_the_write`,
  `questions::ui_tests::overwrite_bar_overwrite_button_writes_the_file`,
  `questions::ui_tests::overwrite_bar_save_as_button_is_about_the_file_it_names`,
  `questions::ui_tests::save_as_is_the_first_answer_in_the_overwrite_bar`,
  `questions::tests::save_as_in_the_overwrite_question_is_about_the_file_it_names`,
  `questions::tests::save_as_in_the_toolbar_takes_the_place_of_the_question_about_its_tab`,
  `questions::tests::saving_another_changed_file_does_not_cancel_the_first_question`,
  `questions::tests::an_answer_to_a_question_that_is_gone_does_nothing`,
  `questions::tests::the_overwrite_question_goes_away_with_its_tab_and_quitting_goes_on`,
  `app::saving::tests::a_changed_file_is_never_overwritten_without_an_answer`,
  `app::outside_changes::tests::answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing`.
- The look right before a save: `saving::tests::a_save_asks_about_a_change_that_the_watch_has_not_reported`,
  `saving::tests::a_file_that_the_user_has_kept_in_the_editor_is_written_without_a_question`,
  `saving::tests::a_save_through_another_name_of_the_file_is_not_lost`,
  `app::saving::tests::a_save_expects_the_file_that_the_user_knows`,
  `app::saving::tests::a_save_over_a_file_that_nobody_has_reported_asks_first`,
  `app::saving::tests::a_save_that_was_held_back_writes_nothing_that_was_never_saved`,
  `app::saving::tests::a_save_that_no_tab_can_ask_about_leaves_the_file_and_says_so`,
  `app::saving::tests::two_saves_that_find_another_file_ask_once`,
  `io::tests::a_save_leaves_a_file_alone_that_is_not_the_expected_one`,
  `io::tests::replacing::a_change_while_a_save_waits_for_the_disk_is_noticed`, on Windows
  `io::tests::replacing_on_windows::a_change_while_a_save_waits_for_the_drive_is_noticed` and
  `io::tests::replacing_on_windows::a_change_between_two_tries_to_swap_is_noticed`,
  `io::tests::a_change_while_a_save_reads_the_file_is_noticed`,
  `io::tests::replacing::a_pipe_is_written_to_and_stays`.
- The app's own saves: `saving::tests::the_apps_own_saves_are_no_reason_to_ask`,
  `questions::tests::a_tab_asks_once_about_the_save_of_another_tab`,
  `app::saving::tests::a_save_that_has_waited_expects_what_the_one_before_has_written`,
  `io::tests::a_save_reads_the_file_only_if_a_look_shows_something_else`.
- `Overwrite` is about one version of the file:
  `questions::tests::overwrite_is_about_the_file_as_it_was_when_the_question_came_up`,
  `questions::tests::a_question_that_waits_is_about_the_file_as_it_was_when_it_came_up`,
  `questions::tests::save_all_asks_again_if_the_file_changes_while_its_question_is_open`,
  `questions::tests::a_save_of_another_file_does_not_touch_an_open_question`.
- A question that goes away:
  `questions::tests::reading_a_file_again_takes_back_the_question_about_overwriting_it`,
  `questions::tests::reading_another_file_again_leaves_the_overwrite_question`,
  `questions::tests::a_refused_reopen_leaves_the_overwrite_question`,
  `questions::tests::a_finished_save_takes_back_the_question_of_a_second_save`,
  `questions::tests::a_finished_save_as_takes_back_the_question_about_the_old_file`,
  `questions::tests::the_question_to_overwrite_stays_when_a_save_as_to_another_file_ends`,
  `saving::tests::a_save_that_is_held_back_takes_back_the_question_that_nobody_waits_for`,
  `questions::tests::a_close_or_quit_goes_on_when_a_finished_save_takes_back_its_question`,
  `questions::tests::the_question_about_reopening_stays_when_a_save_to_the_file_the_tab_leaves_ends`.
- Saving over a change when closing or quitting: see [unsaved changes](unsaved-changes.md).
- Arabic and Hebrew names: `look::an_arabic_or_hebrew_name_turns_no_sentence_and_no_tab_around`,
  `text::tests::a_name_that_is_not_ascii_is_kept_to_itself`,
  `app::saving::tests::a_message_keeps_the_direction_of_a_file_name_to_itself`.
- Two files with the same name:
  `questions::tests::the_overwrite_question_names_the_folder_if_two_open_files_have_the_same_name`,
  `questions::tests::every_form_of_the_overwrite_question_can_name_the_folder`.
- The question: `questions::tests::one_question_names_both_reasons_not_to_overwrite_a_file`,
  `questions::tests::the_bar_speaks_of_the_file_that_overwrite_writes`,
  `questions::tests::the_overwrite_bar_says_when_another_tab_is_just_saving_the_file`,
  `questions::tests::another_save_does_not_hide_what_overwrite_would_lose`,
  `app::saving::tests::another_tab_saves_a_file_until_its_save_has_ended`.
- Reading a file is no change: `watch::tests::reading_a_file_is_not_a_change`.
- A file that cannot be read:
  `outside_changes::ui_tests::a_file_that_cannot_be_read_is_announced_once_however_it_grows`,
  `outside_changes::ui_tests::a_folder_in_the_place_of_the_file_is_not_a_file_that_cannot_be_read`,
  `outside_changes::ui_tests::keep_in_editor_does_not_answer_a_message_that_has_other_words_by_now`,
  `app::outside_changes::tests::keep_in_editor_holds_for_a_file_that_cannot_be_read_whatever_its_time_and_size`,
  `io::tests::a_folder_in_the_place_of_a_file_is_not_one_that_cannot_be_read`.
- No test: the wording of most announcements.
- No test: the look at all open files comes after the new watch has started, and not before. Otherwise a
  change between the two would be missed.
- No test: while the app looks at a file on a drive that hangs, files on other drives can still be opened
  and saved. The tests have no such drive.
- No test: while the app looks for a missing folder on a drive that takes a minute to say no, changes to
  files on other drives are announced.
- No test: the time of a file is taken before its bytes are read, and not after that. Otherwise a program
  that writes into the file during the read, and keeps the size, would be missed.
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
| #386 | `Reload` also keeps the encoding if a file in `Shift_JIS`, `GBK` or another old one, or in UTF-16 without a BOM, ends in the middle of a letter, as a log can. That letter is shown as one `�`. A damaged byte elsewhere in the file still makes `Reload` guess. The price: a `GBK` or `Shift_JIS` file that is turned into `Windows-1252` and ends in a letter like `é`, without a line break, shows `caf�` until `Reopen as…` corrects it, and its save is refused | accepted |
| #387 | A UTF-8 file that ends in the middle of a letter is still UTF-8 after `Reload`, with one `�` at the end, if an earlier letter is not ASCII (ADR-0248) | accepted |
| #386 | An empty file keeps its encoding and its BOM when it is reloaded | accepted |
| #286 | A change is reported after about two seconds at the latest, even if something keeps writing in a watched folder | accepted |
| #277 | A change to the file behind a symbolic link is reported even if that file is in another folder | accepted |
| #232 | The announcement also goes away when the file comes back with its old time and size | accepted |
| #278 | `Keep in editor` is remembered until the file is there again. Until then the announcement does not come back, and `Save` does not ask | accepted |
| #393 | `Reload`, `Keep mine` and `Keep in editor` are for the file that the announcement names, even if another tab has become active | accepted |
| #447 | `Save As…` in the announcement is for the file that the announcement names too, even if another tab has become active | accepted |
| #343 | Whenever a file is opened, closed or saved under a new name, the app looks once at all open files, so that a change is announced even if it happened right before that or while the file was being loaded | accepted |
| #414 | If the folder of an open file is deleted and made again, the app notices that, and changes to the file are announced again | accepted |
| #355 | If a link on the way to an open file is pointed somewhere else, the app notices that, and changes to the file it now leads to are announced | accepted |
| #402 | If the system loses file events, the app looks at all open files, so that no change by another program goes unnoticed | accepted |
| #330 | While a program writes into a watched folder without a pause, the app does not ask the disk about the folder for every write, so that a change is still announced within about two seconds | accepted |
| #309 | While a change is announced, the file is not read again only because it keeps growing | accepted |
| #309 | A file is read for one check at a time, so that one on a slow drive does not hold up other files | accepted |
| #329 | After `Keep mine`, no further change to the file is announced until the text is saved or the file is loaded again. `Save` still asks before it overwrites the file (ADR-0250) | accepted |
| #404 | After `Keep mine`, the tab counts as unsaved until it is saved (ADR-0250) | accepted |
| #431 | `Keep in editor` also holds for a file that is there but cannot be read, until its time or its size changes, and for one that the app cannot look at | accepted |
| #384 | A change is also announced if it keeps the size of the file and happens while the file is being opened or loaded again | accepted |
| #207 | `Save` in the question about closing a tab, and `Save all` when quitting, ask before they overwrite a file that another program has changed. `Save all` asks about one file after the other. Every answer, `Save As…` too, is about the file that the question names (ADR-0007) | accepted |
| #209 | If two tabs have the same file, both are told about changes. What one of them saves is a change from outside for the other (ADR-0221) | accepted |
| #334 | While a tab is being saved, it does not say that its file has changed, and does not offer `Reload`. If another program has changed the file during the save, the tab says so when the save is done | accepted |
| #214 | If parts of a file could not be read, the app asks before the first save over it. This also holds for closing and quitting (ADR-0224); see [encodings](encodings.md) | accepted |
| #214 | An open question about overwriting a file goes away by itself when the file is read again or an earlier save of it is done. This holds for a file that changed on disk and for one with parts that could not be read. Reading it again also calls off a close or a quit that waited for the answer | accepted |
| #211 | Right before each save, the app looks at the file's time and size once more, and asks if another program changed or moved it. Before, it relied on the last report, which could be a second old (ADR-0271) | accepted |
| #313 | The question about overwriting a file goes away with its tab, and quitting goes on | accepted |
| #305 | The app ignores an answer that comes within about half a second after a question or message with buttons appears (ADR-0273). So a double click on `Overwrite` no longer overwrites the next file, nor presses `Reload` in the announcement for another one | accepted |
| #305 | If the user saves another changed file while the app asks about overwriting one, the first question waits (ADR-0275). It no longer counts as cancelled | accepted |
| #258 | The core itself says when it puts another text into a tab that is open, so the shell no longer has to know which message does that. The app does the same as before | accepted |
| #616 | What the file watch reports, `Reload` and `Keep mine` are handled in a file of their own in the core, `crates/core/src/app/outside_changes.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code. One is new, because no test noticed if a report was not remembered, or if `Keep in editor` changed a tab whose file was there again | accepted |
| #616 | What the window does with the reports of the file watch, and the bar about a file that changed or is gone, are in a file of their own, `crates/iced/src/outside_changes.rs`, with their tests (ADR-0280). How the files are watched stays in `crates/iced/src/watch.rs`. The app does the same as before. The tests move with the code. One is new, because no test noticed if the app did not listen to the watch | accepted |
| #243 | The recommended answer comes first in two more questions, as the design list says. For a changed file with unsaved edits: `Keep mine`, `Reload`, `Save As…`. Before overwriting: `Save As…`, `Overwrite`, `Cancel` | accepted |
| #627 | The question before overwriting no longer says `since you opened it`, because the user may never have opened that file. It says `“name” changed on disk. Overwrite it?`, or `“name” changed on disk, and parts of it could not be read. Overwrite it?` | accepted |
| #627 | While another tab is still saving to the file, the question before overwriting says `Another tab is saving “name”. Overwrite it?`, because nothing has changed on the disk yet | accepted |
| #328 | A save that makes a missing file again is no longer announced as "deleted or moved" for a moment. If the watch saw a file as gone, the app looks at it once more, in the background, before it says so | accepted |
| #506 | If the system reports that watching has failed, as Windows does when a network share goes away, the app starts a new watch two seconds later and looks at all open files. Until now it dropped the report, and could miss every later change in that folder | accepted |
| #519 | A file that is there but cannot be read is announced as `“name” is there but cannot be read. Your text is kept here.`, with `Save As…` and `Keep in editor`. `Keep in editor` then holds until the file can be read again or is gone, whatever its time and size do. `Save` still asks before it writes over it. A folder in the place of the file, or a file the app cannot even look at, keeps the "deleted or moved" message | accepted |
| #522 | On Linux, changes to a file in a folder that may be entered but not listed are announced. The system refuses to watch such a folder, so the app looks at the time and the size of the file every two seconds | accepted |
| #587 | The question before `Reopen as…` or `Reload` throws away unsaved edits no longer goes away when an older save of the tab to another file ends. It goes only if the file that was written is the one that the tab has now | accepted |
| #629 | The question about overwriting stays when an earlier `Save As…` to another file is done, until it is answered. It still goes if a newer save of the tab was started after the question came up | accepted |
| #611 | A question about overwriting no longer stays open when there is nothing left to answer. It goes after any save that leaves the app not waiting for the answer, also one that was held back or has failed, and not only after one that wrote the file | accepted |
| #628 | If the file has changed again after `Overwrite`, the app asks again also when it is not the tab’s own file, and does not only report an error. It still only reports it if the tab was closed or loaded again meanwhile | accepted |
| #314 | If another open tab has a file with the same name, the question about overwriting also names the folder, with its whole path: `“notes.txt” in /home/me/x changed on disk. Overwrite it?` This holds for each form of the question. Which tab is on screen stays as it is (#218) | accepted |
| #319 | An Arabic or Hebrew file name no longer turns a sentence or a tab around. Wherever the app puts a file name or a path into its own words (questions, messages, tabs, the list of further tabs and the window title), the name keeps its direction to itself, with the characters U+2068 and U+2069 around it | accepted |
