# Opening and saving files

Status: accepted
Issue: #157, #29, #31, #42, #51, #69, #92, #97, #102

How files are opened and saved. The app changes nothing in them that the user did not change.

## Contract

### Opening

- `Open`, or Ctrl+O, shows the system's own file picker (ADR-0008). It lists every kind of file, and
  one file is chosen at a time.
- Files dragged onto the window open when they are dropped, one tab for each file. While they are held
  over the window, it says `Drop files to open`.
- A file that is already open is not opened again. The app goes to its tab; see [tabs](tabs.md).
- Files dropped together are read independently, so the order of their tabs can differ.
- Files named on the command line open at the start; see [starting and
  crashing](starting-and-crashing.md).
- Every readable file opens, whatever is in it; see [encodings](encodings.md).
- A very large file asks first; see [large files](large-files.md).
- The language is chosen from the file name (ADR-0064), and for a few SSH files from the folder too
  (ADR-0288); see [highlighting](highlighting.md).
- A file that is missing, cannot be read or is a folder opens no tab.
- Closing the file picker without a choice changes nothing.

### Saving

- `Save`, or Ctrl+S, writes the active tab to its file, even when nothing was changed.
- The file gets the text that is on the screen. The app holds each text twice, once to work with and once
  to draw it. Right before a save it compares the two, and if they ever differ, the one on the screen
  counts. It does the same before a tab or the app closes (ADR-0299).
- An `Untitled` tab has no file, so `Save` shows the system's file picker first.
- From the moment a file picker is asked for, for `Open`, `Save` or `Save As`, until a file is picked or
  it is cancelled, nothing that is typed or pasted reaches the text or the find bar. The app's
  shortcuts still work, and so do Copy and Select All.
- A click into the text ends that wait, so you can type again even if the system's file picker has
  crashed and never answers. A click elsewhere, such as on the toolbar, the find bar or a tab, does not.
  If the file picker does answer later, the file is opened or saved as always.
- `Save As`, or Ctrl+Shift+S, always shows the file picker. Afterwards the tab belongs to the new
  file: its name, and the language that goes with its name and folder.
- The file picker of `Save As` starts in the folder of the file, with the name of the file filled in. The
  folder is left out if it is gone, if it may not be opened, or if its drive does not answer within a
  second. A folder or a name that is not valid UTF-8 is left out too. For an `Untitled` tab the system
  chooses the folder and the name.
- If `Save` would ask before it overwrites the file, `Save As` leaves the name out. Whoever is asked, and
  chooses `Save As…`, wants to keep that file, so Enter must not pick it (ADR-0293). A file that is missing
  cannot be overwritten, so its name is filled in. But after `Keep mine` the app does not take note that the
  file is gone (ADR-0250), and the name stays out. If the app has not heard of a change, as can happen on a
  network drive, the name is filled in, and only the system asks before it replaces the file.
- A language that was chosen by hand stays (ADR-0065).
- Closing the file picker without a choice changes nothing, and the tab stays unsaved.
- Folders in the chosen path that do not exist are created.
- If the file was changed by another program, `Save` asks before it overwrites it, even if the change came
  right before; see [changes from outside](changes-from-outside.md). It also asks if parts of the file could
  not be read, and so does `Save As` onto the same file; see [encodings](encodings.md).
- On Linux, the old text stays in the file until all of the new one is on the disk (ADR-0236). That goes
  for drives with ext2, ext3, ext4, btrfs, xfs, f2fs, bcachefs, FAT, exFAT, tmpfs or overlayfs (ADR-0241,
  ADR-0264). So if the disk is full, or the app or the computer stops in the middle of a save, the old text
  is still there. The new text goes into a second file first, so the disk needs room for both. On a full
  one, even a save that makes the file shorter fails, and so does one in the top folder of a drive with
  FAT12 or FAT16 if its 512 places for names are used up. A long name takes several of them.
- After a crash, that second file can be left beside the first, under a name like
  `notes.txt.525d152d2504878b.tmp`. It can hold the last changes, which are nowhere else, so look into
  it before you delete it. On exFAT and ext2, it can happen that only this second file is left, with all of
  the new text. On ext2, have the drive checked first (`e2fsck`). Without that, whoever deletes the second
  file can destroy the first one too, and if both are gone, the check puts the new text into the folder
  `lost+found` (ADR-0264).
- After such a save, another program that still has the file open goes on with the old one, and what it
  writes there is lost, for example more lines of a log. If the file itself, and not its folder, is
  shared with a container such as Docker's, the container keeps the old text until it is started again
  (ADR-0236).
- A save keeps the owner, the permissions, the access list (rights for single users and groups), the
  tags (notes that a file manager or another program has put on the file) and the security label (used
  by SELinux). A file that was moved out of an encrypted folder stays encrypted. If the file was opened
  through a symbolic link, the link stays, and the file behind it is saved. On Linux, the date on which the
  file was created becomes that of the save if a new file takes its place (ADR-0236).
- On Linux, the text goes straight into the old file if a new one would lose something or may not be
  made. Then a full disk or a crash can still leave it incomplete. That is so if the file has a second
  name (a hard link), if a new one would get another owner, group, access list, tag or label or would
  not be encrypted like the old one (ADR-0235), if the user may not write in the folder, and on drives
  such as a Windows share (ADR-0241, #407).
- On a drive with FAT or exFAT, a save on Linux loses the hidden and the system attribute that a file can
  have from Windows. On exFAT the file also gets the letters with which its name was typed, for example on
  the command line: `notes.txt` for `Notes.txt`. On FAT, a `.bat`, `.com` or `.exe` file that Linux shows as
  executable is no longer that after a save, until the drive is plugged in again (ADR-0264).
- On Windows too, the old text stays in the file until all of the new one is on the drive. Then Windows
  swaps the two files (ADR-0262). That goes for drives with NTFS, the usual file system of Windows, that
  are in the computer or plugged into it. They need room for both texts, as on Linux.
- Such a save keeps the access rights, the time at which the file was created, whether it is hidden, and
  its extra streams, for example the note that it was downloaded. The file then belongs to the user who
  saved it. If it was opened through a symbolic link, the link stays.
- A crash on Windows can leave the second file there too. In the moment of the swap there is no file
  under the name. If the crash comes right then, both texts are beside it: the new one in a file like
  `notes.txt.525d152d2504878b.tmp`, the old one in `notes.txt.525d152d2504878b.old`. Another program that
  opens the file in that moment does not find it, or hears that it is in use.
- Some programs open every new file for a moment, such as a virus scanner. On Windows, a save waits for them,
  but for no more than two seconds. If one still has the new file open after that and lets nobody write to
  it, the save fails, and the old text stays in the file. The message names the new file, because it may
  stay there with the new text (ADR-0272). If one keeps the old file open right after a swap, that stays
  beside the file, as `notes.txt.525d152d2504878b.old`. The save has worked then.
- On Windows, the text goes straight into the old file if a swap is not known to be safe. Then a full disk
  or a crash can still leave it incomplete. That is so on network drives and on drives without NTFS, such
  as a USB stick with FAT, if the file has a second name (a hard link), is compressed or encrypted, or is
  open in another program, if the user may not delete it or a new one beside it, and if no new file can be
  made in the folder (ADR-0262).
- A save is done only when the text is on the drive, so a network drive that is full gives an error too. Its
  file can be cut off then, but the text is still in the tab, which stays unsaved. The system cannot wait
  for everything, for example not for a pipe or for some network drives. There, a save is done once the
  system has taken the text, and the app cannot make sure that it is on the drive (ADR-0269).
- On Linux and Windows, a save also waits until the new file is in the place of the old one on the drive. So if
  the power is cut right after a save, the file has the new text and not the old one (ADR-0264, ADR-0262). On
  Windows it cannot wait while another program has the new file open and lets nobody write to it.
- On Linux, a save also waits until the name of the file is on the drive, and the name of each folder above it
  there. So a file on a stick with FAT or exFAT is not gone if the stick is pulled out right after the save, even
  if the file is new, or if a folder above it was made or moved a moment before. When a save has to write into
  the old file, an error of a folder does not count (ADR-0264).
- After a save the tab is no longer unsaved, and Undo still works. What was changed while the file
  was being written is unsaved then; see [unsaved changes](unsaved-changes.md).
- Only one save of a file runs at a time, also if two tabs have the file by the same path. A save that
  comes while the file is being written waits. If several wait in one tab, only the last one is done,
  with the text as it was at that `Save` (ADR-0249). If nothing was changed since the save that is just
  running, nothing more is done.
- What was saved gets to the file even if the tab is closed with `Don’t Save`, loaded again or saved
  under another name in the meantime. Only if another program has changed the file by then, it is left
  alone; see [changes from outside](changes-from-outside.md).
- If two tabs have the file by the same path, the second one asks before it overwrites what the first
  one has saved or is just saving (ADR-0221).
- `Save As` does not wait for a save to the old file. The tab belongs to the new file, whichever of
  the two ends last.
- While a drive is slow or hangs, the user can go on working, and files on other drives are saved as
  usual.

### Line endings

- A file with at least one Windows line ending counts as `CRLF`, any other as `LF`. The status bar
  shows which. Line endings are read from the start of the text, and `\n\r`, a line feed and then a
  carriage return, is one ending too. So a file that ends every line with `\n\r` counts as `LF`, also if
  it has empty lines, and is saved as it was.
- Saving gives every line that ending (ADR-0021). A file that mixed the two is therefore written
  entirely as `CRLF` (ADR-0131).
- Text that is pasted with Windows line endings takes on the ending of the file.
- A new file gets `LF` and UTF-8 on every system.
- A UTF-8 file with one kind of line ending that is opened and saved without an edit is the same,
  byte for byte.
- A lone carriage return, the line ending of the classic Mac OS, is kept where it is, also in pasted
  text.

### When it goes wrong

- A failed read or save takes the place of the status bar, as `Error: ` and what went wrong, for
  example `Error: Failed to read file: …` or `Error: Failed to save file: …`.
- The message goes away with its `×`, with the next typing in the text, or with the next file that is
  opened, or saved without a problem. Moving the caret does not remove it.
- When a save fails, the text stays in the tab. The tab is unsaved until a save or `Reload` works, also
  if nothing was changed before or Undo brings the older text back, because the file can be empty or
  cut off now. If another save of the same file was waiting, that one is done now. One of the same tab
  is dropped if parts of the file could not be read: nobody was asked about losing them for it, so the
  next `Save` asks (ADR-0224).
- If a tab was closed with `Don’t Save`, or its file was loaded again, while a save was running, and that save
  does not work, the text comes back as a new tab. It does not matter if another program has changed the file,
  the disk is full, or the thread that writes breaks off or cannot start.
  The new tab is unsaved and `Untitled`, so `Save` asks for a place first. It has the encoding and the line
  ending of the save, but not the language. It comes after the other tabs and is not selected, and the app
  does not quit then. Nothing comes back if the tab has meanwhile gone to another file with this text or a newer
  one (ADR-0274).
- If the file was loaded again and the tab was saved after that, only the text of the later save can come back.
  The older one is gone if its save does not work.
- If the tab is still open and was not loaded again, nothing comes back, also if the user has undone the saved
  text in the meantime and typed something else.
- If a save to the tab's own file fails after the app has started to write into the old file, the tab
  says `The disk is full, so “a.txt” was only partly saved. Save it somewhere else, or your changes will
  be lost.` For another error, the first words are what went wrong. The only button is `Save As…`, with
  no `Reload`, and this stays until the tab is saved (#503). The next `Save` to the same file asks first.
- If a failed save has left something else in the file in another way, the app says that the file has
  changed, and the next save asks first, because the app cannot tell whose text that is; see
  [changes from outside](changes-from-outside.md).
- When one of several files cannot be read, the others still open.

### Errors

- An error has a card of its own under the tabs, above any question, and the status bar stays
  (ADR-0346). It begins with the name of the file, as in `“missing.txt”: Failed to read file: …`,
  unless its sentence begins with a quoted name.
- It goes with its `×`, or when the same file, by its path, is then opened or saved without a problem.
  Typing does not close it, and neither does another file. The `×` works when the message has been on
  the screen for half a second (ADR-0273).
- With several errors, the card shows the oldest, and `×` shows the next. The same error is not kept
  twice.
- An error never changes a document.

### Known problems

- #664: on Linux with Wayland, dropping files on the window does nothing.
- #680: on Linux without a desktop portal, a file that is picked in a folder whose name is not valid UTF-8 is
  not saved, or it is saved as `(null)` in another folder.
- #681: on Linux without a desktop portal, `Save As` starts in the wrong place if the name of the file begins
  like an address, such as `Re: notes.txt`.
- #357: in an `LF` file, a lone carriage return that ends up right before a line break is saved as a
  Windows line ending, for example when it is pasted at the end of a line.
- #370: a line ending of the classic Mac OS that is cut or copied and pasted again becomes a `\n`.
- #298: nothing tells the user that a file has both kinds of line ending and that a save changes
  one of them. It should (ADR-0131).
- #397: on macOS, a save empties the file and then fills it. If the disk is full or the app is ended in
  the middle of it, the file can be left incomplete (ADR-0236). On Windows, that can still happen where a
  save does not swap (ADR-0262).
- #437: on Linux, the same can happen on types of drives that nobody has tried yet, such as most of those
  that a program provides instead of the system (FUSE). It can also happen on Windows shares, NTFS disks,
  NFS, ZFS and sshfs. A swap was tried on these and lost something, so they stay as they are (ADR-0241).
- #510: on Windows, a save to a network drive that is full can still look as if it had worked, if the drive
  refuses to wait. The tab counts as saved, but the file on the drive is cut off. There is no second way to
  wait there (ADR-0269).
- #397: on Windows, a power cut right after a save can damage an extra stream of the file, such as the note that
  it was downloaded, but not the text (ADR-0262).
- #465: if two tabs have one file under different names, for example through a hard link, neither knows
  that the other is saving it; see [unsaved changes](unsaved-changes.md).
- #424: if a file is on a drive that hangs, the window can stand still; see [changes from
  outside](changes-from-outside.md).
- #452: nothing says that a tab or the app waits for a save before it closes.

## Out of scope

- Changing the line ending of a file.
- Choosing several files at once in the file picker, or limiting it to a kind of file.
- A list of recent files, saving automatically, and opening the last session again (#81).
- Printing (ADR-0015).
- On macOS, opening a file by a double click in the Finder or by dropping it on the app's icon.

## Acceptance

- Opening: `app::opening::tests::open_requested_only_asks_the_shell_for_a_path`,
  `opening::tests::cancelling_the_open_dialog_leaves_everything_untouched`,
  `tests::on_window_event_maps_each_drag_phase`, `opening::tests::the_drop_overlay_tracks_the_drag_phases`,
  `opening::tests::dropping_files_opens_a_tab_each`, `opening::tests::forty_files_dropped_one_after_the_other_all_open`,
  `opening::tests::opening_a_file_does_not_hold_up_the_window`,
  `opening::tests::a_file_is_read_only_after_the_window_has_gone_on`,
  `opening::tests::dropping_a_binary_file_opens_it`.
- What cannot be opened: `io::tests::read_file_bytes_still_errors_on_io_failure`,
  `opening::tests::dropping_a_directory_is_skipped_not_opened`,
  `opening::tests::a_failed_read_shows_an_error_without_touching_docs`.
- Typing before the file picker is there:
  `keyboard::tests::nothing_is_typed_while_a_file_is_being_picked`,
  `keyboard::tests::letters_right_after_save_wait_for_every_file_picker`.
- A file picker that never answers: `keyboard::tests::a_click_into_the_text_ends_the_wait_for_a_file_picker`,
  `keyboard::tests::a_late_answer_does_not_end_the_wait_for_a_later_file_picker`.
- Saving: `app::saving::tests::save_without_path_asks_for_one_then_writes`,
  `saving::tests::a_save_writes_what_the_editor_shows`,
  `saving::tests::closing_asks_about_what_only_the_editor_shows`,
  `saving::tests::a_save_before_closing_asks_about_text_that_came_during_it`,
  `saving::tests::opening_a_file_keeps_a_new_tab_in_which_only_the_editor_shows_text`,
  `saving::tests::opening_the_licences_keeps_a_new_tab_in_which_only_the_editor_shows_text`,
  `saving::tests::closing_the_tab_that_quitting_waits_for_asks_about_what_only_the_editor_shows`,
  `saving::tests::discard_all_asks_about_a_tab_that_only_the_editor_shows_as_changed`,
  `saving::tests::giving_up_the_tab_that_quitting_waits_for_asks_about_what_only_the_editor_shows`,
  `app::saving::tests::save_as_asks_for_a_path_for_the_named_tab_even_when_titled`,
  `saving::tests::the_save_dialog_starts_at_the_file_of_the_tab_it_is_for`,
  `saving::tests::the_save_dialog_does_not_name_a_file_that_the_user_may_want_to_keep`,
  `app::saving::tests::the_target_of_a_save_is_the_file_it_writes_and_says_if_the_user_may_want_to_keep_it`,
  `app::saving::tests::a_file_that_is_missing_is_not_there_to_be_kept`,
  `saving::tests::the_save_dialog_names_a_file_that_is_gone_but_not_its_folder_if_that_is_gone_too`,
  `saving::tests::the_save_dialog_does_not_start_in_a_folder_that_may_not_be_opened`,
  `saving::tests::a_name_that_is_not_unicode_stays_out_of_the_save_dialog` and
  `saving::tests::a_folder_that_is_not_unicode_stays_out_of_the_save_dialog` (all three not on Windows),
  `saving::tests::a_drive_that_does_not_answer_does_not_hold_up_the_save_dialog`,
  `app::saving::tests::file_saved_clears_dirty_and_updates_language`,
  `app::language_and_encoding::tests::manual_override_survives_edits_and_save_as`,
  `app::saving::tests::a_save_of_an_unchanged_file_writes_without_asking`,
  `io::tests::write_file_bytes_roundtrips_and_creates_dirs`,
  `io::tests::saving_over_a_file_leaves_only_the_new_text`.
- The old text or the new one:
  `io::tests::replacing::a_save_that_ends_halfway_leaves_the_old_file_whole`,
  `io::tests::replacing::a_save_that_cannot_open_a_file_fails_and_leaves_a_whole_text`,
  `io::tests::replacing::a_save_that_swaps_leaves_the_old_file_alone`,
  `io::tests::replacing::two_saves_at_once_do_not_mix`,
  `io::tests::replacing::a_save_looks_again_if_a_link_is_changed_meanwhile`,
  `io::tests::replacing::a_save_ends_if_it_finds_another_file_each_time_it_looks`.
- The time that the tab remembers: `io::tests::a_save_gives_back_what_is_in_the_file_after_it`,
  `io::tests::a_save_into_a_file_gives_its_time_from_before_the_wait_for_the_drive` (not on Windows),
  `io::tests::replacing::a_save_that_swaps_gives_the_time_of_the_new_file_from_before_the_swap`
  and `saving::tests::a_save_remembers_the_time_of_what_it_wrote_and_not_of_the_file_now_at_its_path` (both
  only on Linux), `outside_changes::tests::our_own_save_is_not_mistaken_for_an_external_change`.
- What a save keeps:
  `io::tests::replacing::a_new_file_with_the_old_permissions_takes_the_place_of_the_old_one`,
  `io::tests::replacing::a_link_stays_and_the_file_behind_it_is_replaced`,
  `io::tests::replacing::a_file_with_two_names_keeps_both`,
  `io::tests::replacing::a_file_of_another_owner_or_group_keeps_it`,
  `io::tests::replacing::a_file_with_an_access_list_or_a_tag_keeps_it`,
  `io::tests::replacing::a_file_with_a_tag_that_may_not_be_read_keeps_it`,
  `io::tests::replacing::a_file_is_replaced_only_if_a_new_one_gets_the_same_access_list`,
  `io::tests::replacing::only_the_mark_for_encryption_makes_a_file_encrypted`,
  `io::tests::replacing::a_file_is_written_into_where_linux_may_not_show_all_it_has`,
  `io::tests::replacing::a_file_is_saved_where_no_other_can_be_made_beside_it`,
  `io::tests::replacing::a_file_in_a_folder_without_the_right_to_write_is_saved`,
  `io::tests::replacing::a_file_in_a_folder_that_may_not_be_listed_is_replaced`,
  `io::tests::replacing::a_read_only_file_is_not_replaced`,
  `io::tests::replacing::a_pipe_is_written_to_and_stays`.
- On Windows:
  `io::tests::replacing_on_windows::a_new_file_takes_over_what_belongs_to_the_old_one`,
  `io::tests::replacing_on_windows::a_link_stays_and_the_file_behind_it_is_replaced`,
  `io::tests::replacing_on_windows::until_the_swap_both_texts_are_whole`,
  `io::tests::replacing_on_windows::if_a_swap_stops_halfway_the_old_file_gets_its_name_back`,
  `io::tests::replacing_on_windows::a_save_to_an_extra_stream_leaves_the_file_itself_alone`,
  `io::tests::replacing_on_windows::a_file_with_two_names_keeps_both`,
  `io::tests::replacing_on_windows::a_program_that_has_the_file_open_sees_the_new_text`,
  `io::tests::replacing_on_windows::a_file_with_an_unusual_attribute_keeps_it`,
  `io::tests::replacing_on_windows::a_file_is_not_replaced_if_a_new_one_gets_other_attributes`,
  `io::tests::replacing_on_windows::a_save_marks_the_file_for_backup_programs`,
  `io::tests::replacing_on_windows::a_file_is_saved_where_no_other_can_be_made_beside_it`,
  `io::tests::replacing_on_windows::a_file_in_a_folder_where_none_can_be_added_is_saved`,
  `io::tests::replacing_on_windows::nothing_is_left_behind_where_nobody_may_delete_files`,
  `io::tests::replacing_on_windows::a_file_is_saved_where_only_a_new_one_may_not_be_deleted`,
  `io::tests::replacing_on_windows::a_file_that_the_user_may_only_read_is_not_replaced`,
  `io::tests::replacing_on_windows::a_file_on_a_network_drive_is_not_replaced`,
  `io::tests::replacing_on_windows::only_an_ntfs_drive_in_or_at_the_computer_is_known_to_be_safe`,
  `io::tests::replacing_on_windows::a_program_that_looks_at_every_new_file_only_delays_the_save`,
  `io::tests::replacing_on_windows::the_old_text_stays_unless_the_new_file_can_be_emptied`,
  `io::tests::replacing_on_windows::a_new_file_that_stays_is_empty_after_any_error`,
  `io::tests::a_change_is_tried_again_only_while_another_program_has_the_file_open`,
  `io::tests::replacing_on_windows::a_read_only_file_is_not_replaced`,
  `io::tests::replacing_on_windows::a_file_whose_name_is_not_unicode_is_saved`.
- Waiting for the drive: `io::tests::replacing::a_save_that_does_not_swap_waits_for_the_disk`,
  `io::tests::replacing::a_save_that_swaps_waits_for_the_disk`,
  `io::tests::replacing::a_new_file_waits_for_the_file_and_then_for_each_folder_above_it`,
  `io::tests::replacing::a_new_file_behind_a_link_waits_for_the_folder_of_the_file`,
  `io::tests::replacing::a_new_file_in_a_folder_that_may_not_be_listed_is_saved`,
  `io::tests::replacing::a_save_into_an_old_file_waits_for_the_folders_too_but_not_for_their_answer`,
  `io::tests::replacing::a_save_through_a_link_waits_for_the_folders_of_the_file`,
  `io::tests::replacing::a_save_waits_for_no_folder_of_another_drive`,
  `io::tests::replacing::the_number_of_the_file_does_not_decide_which_folders_are_waited_for`,
  `io::tests::replacing::an_error_of_any_wait_of_a_new_file_is_an_error_of_the_save`,
  `io::tests::replacing::a_save_waits_for_the_text_and_then_for_the_swap`, on Windows
  `io::tests::replacing_on_windows::a_save_waits_for_the_text_and_then_for_the_swap` and
  `io::tests::replacing_on_windows::a_save_works_although_a_program_opens_the_file_right_after_the_swap`,
  `io::tests::replacing::an_error_of_any_wait_is_an_error_of_the_save_and_leaves_a_whole_text`,
  `io::tests::replacing::an_error_that_comes_while_waiting_is_an_error_of_the_save`,
  `io::tests::replacing::a_save_to_a_full_drive_fails`,
  `io::tests::a_save_fails_unless_the_system_only_cannot_wait`,
  `io::tests::the_ordinary_wait_decides_only_if_the_strict_one_is_refused`, on macOS
  `io::tests::the_ordinary_wait_asks_the_system`, and for what cannot be waited for also the tests above with
  `/proc` and a pipe.
- One save at a time: `app::saving::tests::a_second_save_waits_and_then_only_the_newest_text_is_written`,
  `app::saving::tests::a_save_is_not_taken_for_an_older_one_with_another_text`,
  `app::saving::tests::what_was_saved_to_the_old_file_gets_there_after_save_as`,
  `app::saving::tests::after_save_as_the_tab_belongs_to_the_new_file_whichever_save_ends_last`,
  `app::saving::tests::two_tabs_with_one_file_never_write_it_at_once`,
  `app::saving::tests::what_was_saved_gets_to_the_file_even_if_the_tab_is_loaded_again`,
  `app::saving::tests::a_save_that_has_waited_expects_what_the_one_before_has_written`,
  `app::saving::tests::a_save_that_has_waited_is_tried_even_if_the_one_before_fails`,
  `app::saving::tests::overwrite_is_for_the_new_file_while_save_as_is_on_its_way`,
  `questions::tests::overwrite_asked_while_save_as_is_running_is_about_the_new_file`,
  `questions::tests::overwrite_after_only_the_apps_own_saves_asks_once_for_a_tab_with_a_file`,
  `questions::tests::a_question_about_the_old_file_makes_way_for_one_about_the_new_file`,
  `questions::tests::a_click_on_the_question_about_another_file_of_the_tab_does_nothing`,
  `app::saving::tests::the_question_names_the_path_of_the_file_that_was_picked`,
  `app::saving::tests::the_question_has_the_name_of_its_file_and_overwrite_writes_there`,
  `app::saving::tests::overwrite_writes_the_file_of_the_question_while_a_save_as_elsewhere_runs`,
  `questions::tests::the_bar_speaks_of_the_file_that_overwrite_writes`,
  `app::saving::tests::overwrite_of_another_file_is_about_the_look_of_its_question`,
  `app::saving::tests::overwrite_counts_only_once_against_another_tab`,
  `questions::tests::overwrite_writes_the_file_of_the_question_and_not_the_one_the_tab_has`,
  `questions::tests::overwrite_asks_again_about_another_file_that_has_changed_since_the_question`,
  `questions::tests::overwrite_asks_again_about_another_file_that_the_app_has_not_looked_at`,
  `app::saving::tests::overwrite_without_a_look_at_another_file_asks_again`,
  `app::saving::tests::one_overwrite_is_enough_while_the_first_save_as_of_a_tab_runs`,
  `pause::tests::what_takes_the_place_of_a_question_has_a_pause_of_its_own`,
  `app::opening::tests::a_file_does_not_open_in_a_blank_tab_that_is_being_saved`,
  `app::opening::tests::a_file_that_is_read_again_during_its_save_is_unsaved_even_if_its_tab_is_not_active`,
  `app::saving::tests::a_write_that_nothing_has_asked_for_does_nothing`,
  `app::closing::tests::a_tab_closes_and_the_app_quits_only_while_the_files_hold_the_text`,
  `app::closing::tests::no_text_is_lost_in_the_same_random_saves_as_every_time`,
  `saving::tests::a_save_that_waits_for_another_is_written_even_if_that_one_fails`,
  `saving::tests::a_drive_that_hangs_holds_up_neither_the_window_nor_other_files`.
- The same bytes: `app::tests::load_then_save_round_trips_bytes`,
  `encoding::tests::valid_utf8_round_trips_byte_identically`.
- Line endings: `text::tests::a_text_with_any_crlf_counts_as_crlf`,
  `text::tests::crlf_round_trips_through_lf_and_join`, `text::tests::joining_with_lf_changes_nothing`,
  `text::tests::line_endings_are_read_from_the_start`,
  `app::opening::tests::a_file_with_lf_cr_and_an_empty_line_is_saved_as_it_was`,
  `app::saving::tests::crlf_document_is_written_back_with_crlf`,
  `saving::tests::text_pasted_with_windows_line_endings_is_saved_with_the_files_own`,
  `tests::a_paste_with_windows_line_endings_over_a_selection_is_one_step`,
  `saving::tests::a_document_is_written_with_its_line_ending_and_encoding`,
  `status_bar::tests::status_reflects_language_eol_and_encoding_after_load`.
- Messages: `errors::tests::an_error_names_its_file_and_stays_while_other_files_open_and_the_user_types`,
  `errors::tests::errors_are_shown_one_after_the_other_the_oldest_first`,
  `errors::tests::an_error_goes_when_its_own_file_opens_or_is_saved`,
  `errors::tests::a_sentence_that_begins_with_a_name_gets_none_before_it`,
  `errors::tests::the_name_in_front_keeps_its_direction_to_itself`,
  `errors::tests::a_long_error_leaves_room_for_its_close_button`,
  `pause::tests::an_error_in_the_place_of_another_one_has_a_new_pause`,
  `io::tests::write_file_bytes_reports_an_error_when_the_write_itself_fails`.
- Keys: `shortcuts::tests::letters_with_ctrl_or_cmd_send_their_commands`,
  `shortcuts::tests::shift_picks_the_second_command_of_a_key`.
- A failed save: `app::saving::tests::after_a_save_that_failed_no_text_counts_as_saved`,
  `app::saving::tests::a_failed_save_that_nothing_has_asked_for_changes_nothing`,
  `saving::tests::a_write_that_panics_has_failed`,
  `io::tests::a_save_into_an_old_file_that_fails_says_that_only_a_part_is_there`,
  `app::saving::tests::a_tab_says_that_its_file_holds_a_part_of_the_text_until_it_is_saved`,
  `outside_changes::ui_tests::a_file_that_was_only_partly_saved_is_not_offered_to_reload`,
  `app::saving::tests::a_save_that_fails_drops_the_one_that_waits_for_unreadable_bytes`.
- A text that comes back:
  `app::saving::tests::a_saved_text_that_no_tab_has_any_more_comes_back_as_an_unsaved_tab`,
  `app::saving::tests::a_saved_text_comes_back_only_if_it_would_be_lost`,
  `app::saving::tests::a_saved_text_does_not_come_back_if_the_tab_has_gone_to_another_file_with_it`,
  `app::saving::tests::a_saved_text_comes_back_if_the_file_that_had_it_can_be_cut_off`,
  `app::saving::tests::of_two_saves_that_are_given_up_the_newer_text_comes_back`,
  `questions::tests::the_question_about_quitting_counts_a_text_that_comes_back`,
  `app::closing::tests::a_tab_closes_and_the_app_quits_only_while_the_files_hold_the_text`,
  `saving::tests::a_saved_text_whose_tab_is_closed_is_shown_in_a_new_tab`,
  `saving::tests::the_text_of_a_closed_tab_comes_back_if_its_save_breaks_off`.
- `Save` in the toolbar: `saving::ui_tests::save_in_the_toolbar_writes_the_file_and_leaves_the_caret`.
- A failed save shows its message:
  `saving::ui_tests::a_save_that_the_encoding_refuses_says_so_in_the_window`.
- No test: a save fails with a message if the system has no thread for it.
- No test: a save through a link of another user in `/tmp`, which needs a second user and a setting of
  the system.
- No test: a save in which the new file cannot get the old permissions, or one in which it cannot be
  swapped in, for example because something is mounted on the old one. The same goes for a file that can be written in a
  folder that is read-only.
- No test: the new file has the permissions of the old one from the start.
- No test: what a disk holds after a power cut or when a stick is pulled out. The tests check only what a
  save waits for, and in which order. The rest was tried by hand in a virtual machine: every write of a save
  was recorded, and the file was read as it was after each of them (ADR-0264). For Windows, a small disk was
  copied right after each save, and the file was read from the copy (ADR-0262).
- No test: something is already there under the name of the new file. The name is random, so a test
  cannot put anything there.
- No test: a save to a disk with no room for even an empty file, and one to a real drive that is full
  and on which a save does not swap (#407). The second was tried by hand with the app, on NFS and on a
  Windows share in a virtual machine (#490). On a Mac, only the function that saves was tried, on a WebDAV
  drive and a Windows share that the Mac served to itself (#502, ADR-0270). For a Mac, the tests check only
  when the second way to wait is asked for, and that the system answers it.
- No test: that a save swaps on each of the file systems named above, so nothing notices if one is taken off the
  list, or if a wrong one such as NTFS is put on it. Mounting such a drive takes root and a Linux with its
  driver, and Linux 7.3 no longer has the one for bcachefs. If the usual folder for tests is on another file
  system, the tests use `/dev/shm`. f2fs, bcachefs, FAT and exFAT were tried by hand, on virtual drives in a
  virtual machine and not on real ones (#437). To do that again, copy the program with the tests into a folder
  on such a drive, set `TMPDIR` to that folder, make `/dev/shm` read-only and run the tests of `io.rs` as an
  ordinary user. If a type is not on the list, more than 20 of them fail then. On bcachefs two fail in any case,
  because it allows longer names than they expect. On FAT and exFAT ten do, because these have no permissions,
  links, pipes or times before 1980.
- No test: a save on a FAT drive that belongs to root and to which everybody may write, or on one that is
  mounted with the type `msdos`, which has only short names (ADR-0264). Both were tried by hand in the
  virtual machine too.
- Only if the program with the tests is on a disk and not in memory, and waiting is not switched off, as some
  builds of packages do: a save really waits, with and without a swap, and an error that comes meanwhile is one
  of the save. Elsewhere the tests say that they see nothing. On GitHub they fail then.
- No test: a save of a file that was moved out of an encrypted folder leaves it encrypted (#498).
  Encrypted folders have to be switched on for the whole drive first, which takes root and a drive that a
  test may change. A test covers only how the app reads the mark from the answer of Linux, and clippy
  fails if the save does not ask for it any more. The save itself was tried by hand in a virtual machine,
  on ext4 and f2fs and through overlayfs.
- No test: on Windows, a save on a full disk, on a drive without NTFS and on one that a program provides, since
  a test may not make drives. Nor an app that is ended in the middle of a save. The tests for Windows need NTFS
  where the temporary files are.
- No test: on Windows, nobody else can read the new file while it is written.
- No test: on Windows, a save takes the time of a new file after it is closed, and that of the old file after
  the wait for the drive. On every system, the time is taken after the text was written, and not before.
- Only if the user may make symbolic links, as on GitHub's machines: on Windows a link stays, and a save
  through a link to an extra stream leaves the file itself alone. Only for an administrator, as there: a file
  on a network drive is not replaced. Elsewhere these tests say that they see nothing, or too little.
- Only if root runs the tests: a file of another owner keeps it. Only if an ordinary user runs them, as
  in CI: a read-only file is not replaced, a tag that may not be read stays, and a file in a folder that may
  not be listed is replaced.
- No test: the system's file pickers themselves.
- First contact: `evals/open-and-save.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #215 | Text pasted with Windows line endings gets the file's own ending on every line when it is saved | accepted |
| #163 | A save marks as saved only what it has written. What is changed while the file is being written, the text or the encoding, is unsaved when the save is done. If the tab was to close after the save, the app then asks again, as it already does when quitting | accepted |
| #353 | Only one save of a file runs at a time. A save that comes while the file is being written waits, and then only the newest text is written, or nothing if nothing has changed since. After `Save As` the tab belongs to the new file, whichever save ends last. While a save is running, a tab that was changed since it started counts as unsaved, and quitting waits for the save | accepted |
| #353 | The newest text in the row above is the one that was saved last: a save that waits writes the text as it was when the user saved, not what was typed later, and keeps a copy of it until then. The app closes only when every save has ended, and never cuts one off (ADR-0249) | accepted |
| #216 | On Linux, a full disk or a crash during a save leaves the old file whole. The save writes a new file beside it and then swaps it in, with the same permissions, and links stay. Where that would lose something, it writes into the file as before (ADR-0236) | accepted |
| #216 | On Linux, a save also keeps an access list, a tag or a security label that was given to the file itself. The core notices them through the `rustix` crate. If a new file would not get the same, a save writes into the old one as before (ADR-0235) | accepted |
| #216 | A save is to swap on every type of drive, each one once it was tried there. On Linux, this change starts with ext2, ext3, ext4, btrfs, xfs, tmpfs and overlayfs. On the others a save still writes into the file, and a full disk or a crash can cut it off: Windows shares, NTFS disks, USB sticks with FAT, NFS, f2fs, ZFS and drives that a program provides (FUSE). They follow with #407 and #437 (ADR-0241) | accepted |
| #407 | On Linux, a save also swaps on f2fs and bcachefs. ADR-0241 asks for a trial on real drives, but one on virtual sticks is enough here (#437). Besides what ADR-0236 names, a swap on f2fs loses the project number (for limits on room), as it does on ext4 and xfs, and also the hint how often the file will change and the mark "pinned". Windows shares, NTFS, NFS, ZFS and sshfs were tried too and stay as they are, because a swap lost something there (ADR-0241) | accepted |
| #490 | A save always waits until the text is on the drive, also where it writes into the old file, and on every system. So a full network drive no longer passes for a save that worked: the message shows, and the text stays in the tab as unsaved. What cannot be waited for, such as a pipe, is not an error (ADR-0269). Full Windows shares and WebDAV drives on a Mac follow with #502. On Windows, a full network drive that refuses to wait still passes for a save that worked (#510) | accepted |
| #498 | On Linux, a save does not take the encryption off a file that was moved out of an encrypted folder. A new file would not be encrypted there, so the save writes into the old one, as it does where a new file would lose something else (ADR-0236) | accepted |
| #397 | On Windows, a full disk or a crash during a save no longer cuts the file off, if it is on a drive with NTFS in or at the computer. The save writes a new file beside the old one, waits until it is on the drive, and lets Windows swap the two. The core does that with the crate `winsafe`. The new file keeps the access rights, the creation time, the hidden mark and the extra streams. Where a swap is not known to be safe, a save writes into the old file as before, for example if the file has a second name or another program has it open (ADR-0262). macOS stays as it is | accepted |
| #502 | On a Mac, a save to a Windows share or a WebDAV drive that is full fails too, and the text stays in the tab as unsaved. These drives refuse the strictest way to wait, so the save then asks for the ordinary one. This takes the `rustix` crate, which is new in the Mac version. On a drive that refuses both, a save still counts as done (ADR-0270) | accepted |
| #211 | Right before each save, the app looks at the file once more, and asks if another program changed or moved it (ADR-0271); see [changes from outside](changes-from-outside.md) | accepted |
| #211 | If a tab was closed with `Don’t Save` while a save was running, and that save does not work, for example because another program has changed the file or the disk is full, the text comes back as a new unsaved tab without a file (ADR-0274) | accepted |
| #211 | The same if the file was loaded again while the save was running. If the tab is also saved again in that time, only the later text can come back | accepted |
| #407 | On Linux, a save also swaps on FAT and exFAT. There it loses the hidden and the system attribute, and on exFAT the file gets the letters with which its name was typed (ADR-0264) | accepted |
| #528 | On Linux, a save that swaps in a new file then waits until the swap is on the disk too, in the file and in its folder. So a power cut right after a save no longer brings the old text back. This takes 1 to 9 ms longer, on every type of drive (ADR-0264) | accepted |
| #552 | On Linux, a save of a new file waits until its name is on the drive too, and the name of each folder above it. So a new file on a stick is no longer gone if the stick is pulled out right after the save (ADR-0264) | accepted |
| #571 | On Linux, every save waits for all folders above the file, as the first save of a new file does. So a text is no longer lost if a folder above the file was made or moved a moment before (ADR-0264) | accepted |
| #571 | These waits stop at the top folder of the drive that the file is on. So a save to a stick no longer says that it has failed because the computer's own disk has had an error (ADR-0264) | accepted |
| #608 | A save that has waited for another one looks at the file before it writes, also if the tab did not know the file yet, as right after `Save As` of a new file. It expects what the other one has written, and asks if another program has changed that. Only `Save As` itself does not look (ADR-0271). A save that waited for a `Save As` which failed does not look either, because nothing is known about the file | accepted |
| #500 | After a save, the tab remembers the time of the file that the save wrote, and not of the one that is at its path by then. So a version that another program writes right after it is noticed, if the clock for the times has moved on (ADR-0044) | accepted |
| #609 | The question about overwriting is about the file that the save is for, which is the new one while `Save As` is on its way. The app looks at that file when the question comes up, so `Overwrite` asks again if another program has changed it since (ADR-0271) | accepted |
| #538 | The question about overwriting names the file that it is about, and `Overwrite` writes to that file, also if the tab goes to another file by then. Until now it wrote where the tab was going at the moment of the answer | accepted |
| #616 | The save dialog, writing a file and what comes after it are in a file of their own, `crates/iced/src/saving.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code. One is new, because no test noticed if a failed `Save As…` took the question about the old file away | accepted |
| #616 | Opening a file is handled in a file of its own in the core, `crates/core/src/app/opening.rs`, with its tests: the file picker, a file that was read or read again, `Reopen as…` and the tab with the licences (ADR-0280). The app does the same as before. The tests move with the code. Two are new: a file takes the place of a blank tab only if that is alone, and a file that is read again during its save leaves its tab unsaved, also in the background | accepted |
| #616 | `Save`, `Save As`, what the shell reports about a write and the question about overwriting are handled in a file of their own in the core, `crates/core/src/app/saving.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code, and one is added: the helper that reports a write as done refuses if nothing asked for a write. Without it the coverage check, which holds for each file, fails for `app/test_support.rs` | accepted |
| #616 | How files get into the app in the window (the open dialog, the files named at the start and dropped files with the overlay), and how a file is read and taken into a tab, are in a file of their own, `crates/iced/src/opening.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code. One is new, because no test noticed if a file was read while the window waits | accepted |
| #295 | `Save As` starts in the folder of the file, with its name filled in. If the folder is gone, only the name is filled in, and if the name is not valid UTF-8, it stays empty. For an `Untitled` tab nothing changes | accepted |
| #295 | `Save As` also leaves the folder out if it may not be opened, if its name is not valid UTF-8, or if its drive does not answer within a second. If `Save` would ask before it overwrites the file, only the folder is filled in and the name stays empty (ADR-0293) | accepted |
| #147 | A save no longer copies the text. The app and the save share it until the next edit. The file gets the text of the moment you saved, as before (ADR-0307) | accepted |
| #147 | If a tab was closed with `Don’t Save` while a save was running, its text also comes back if the thread that writes breaks off or cannot start (ADR-0274) | accepted |
| #240 | An error gets a row of its own, a card under the tabs and above any question, and the status bar stays. The row begins with the name of the file, as in `“missing.txt”: Failed to read file: …`, and ends with a `×`. Opening or saving another file no longer removes it: it goes with `×`, or when the same file is then opened or saved without a problem. Typing does not close it. With several errors, the row shows the oldest, and `×` shows the next (ADR-0346) | accepted |
| #653 | Line endings are read from the start of the text, so `\n\r\n\r` is two `\n\r` and holds no `\r\n`. A file that ends every line with `\n\r` then opens as `LF`, also if it has empty lines, and a save keeps its endings as they are | accepted |
| #337 | After you ask for the window that picks a file (`Open`, `Save` or `Save As`), nothing you type or paste reaches the text or the find bar until you have picked a file or cancelled. So letters typed before that window appears no longer change the document. Shortcuts still work | accepted |
| #337 | A click into the text ends the wait for the file picker, so you can type again even if the system's file picker has crashed and never answers. If it does answer later, the file is still opened or saved as before | accepted |
| #396 | Opening, reloading or reopening a file reads it on a thread of its own, as saving does (#353). So a slow drive can no longer stop the shortcuts, such as Ctrl+N, on a computer with few processors, and files read together no longer wait for each other | accepted |
| #537 | If a save fails and parts of the file could not be read, a second save of the tab that waited for it is dropped, so it no longer writes over those parts without asking. The tab stays unsaved, and the next `Save` asks | accepted |
| #503 | If a save to the tab’s own file fails after the app has started to write into the old file, the tab says `The disk is full, so “a.txt” was only partly saved. Save it somewhere else, or your changes will be lost.` For another error, the first words are what went wrong. The only button is `Save As…`, with no `Reload`, and this stays until the tab is saved | accepted |
