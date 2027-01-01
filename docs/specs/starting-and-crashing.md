# Starting and crashing

Status: accepted
Issue: #157, #38, #69, #92, #96, #183, #184, #185, #186, #187, #192

What happens between a double click and the window, and what the user is told if no window comes or
the app has to end.

## Contract

### Starting

- Started without a file, the app shows one empty `Untitled` tab.
- Started with files, it opens one tab for each file, in the order they were given, and the last one
  is active. They are read before the window appears (ADR-0047).
- A file that cannot be read is left out, and the others open. If none can be read, the app starts
  with an empty tab and shows the error.
- A large file on the command line asks before it opens; see [large files](large-files.md).
- On the command line, anything that starts with `-` is ignored, and no message says so. A file
  whose name starts with `-` can be given as `./-name`.
- Missing, damaged or older preferences never stop the start. If the file cannot be read, every
  setting starts at its default (ADR-0050).
- Starting the app again opens a second window.

### On Linux

- If the variable for Wayland points to a display that no longer answers, and there is an X11
  display, the app starts there, with the same files (ADR-0077).
- A Wayland display that answers is used.

### On Windows

- No terminal window opens beside the app (ADR-0073).
- The app does not need the Visual C++ runtime to be installed (ADR-0074).

### When it cannot start, or has to end

- The user sees a dialog with the title `Notepad Extra` (ADR-0075). It says
  `Notepad Extra has to close because of an error:`, then the reason, then where to report it:
  `https://github.com/PierreFouquet/notepad-extra/issues`.
- This holds for a start that fails and for a crash later on. There are two exceptions (ADR-0075):
  an error in a background task is only written to the error output and the app goes on, and on
  macOS some crashes while drawing show the system's own dialog.
- A reason that is longer than 10 lines or 1000 characters is shortened. The place in the program
  where it happened is still shown.
- On Windows and macOS the dialog is the system's own. On Linux it is shown with `zenity`, or
  `kdialog`, or as a notification, whichever works first.
- The dialog has two buttons, `Copy` and `Close` (ADR-0356). `Copy` copies `Notepad Extra` with
  its version, the system with its version and processor type, and the reason as the dialog shows
  it. A rolling Linux system has no version to name. The dialog then shows again and says
  `Copied. Paste it into your report before you close this message.` or `Could not copy.`
- Windows, macOS and an X11 desktop copy. On a Wayland desktop `Copy` says `Could not copy.`: a
  Wayland program can copy only while a window of its own has the focus, and the app has none then.
  On Linux the copied text can be gone once the dialog is closed.
- A notification has no button. Nothing is sent anywhere.
- The reason is also written to the error output, in full, for someone who started the app in a
  terminal. On a Linux system with none of the three programs, that is the only place.
- The exit code is 0 when the user closed the app. After a crash, and when no window can be opened,
  it is 101. A few failed starts give 1.
- When the user closes the app, no dialog appears.

### Known problems

- #240: when one of several files on the command line cannot be read and a later one can,
  the message about the first is gone before the window appears.
- #728: if the memory or the stack is full, the app ends without the dialog, and the reason is only in
  the error output.

## Out of scope

- Options on the command line, such as one that prints the version.
- Handing a file to a window that is already open.
- Keeping the open tabs and unsaved text for the next start, even after a crash: #81.
- Remembering the size and place of the window. It starts at 1024 by 768.
- On macOS, a file that is opened by a double click in the Finder.

## Acceptance

- Starting: `tests::starts_with_one_untitled_tab`,
  `tests::boot_with_no_files_keeps_the_single_untitled_tab`,
  `opening::tests::boot_opens_cli_files_one_tab_each_and_focuses_the_last`,
  `opening::tests::boot_skips_unreadable_cli_paths_and_shows_the_error`,
  `opening::tests::boot_with_only_bad_paths_still_starts_usable`,
  `opening::tests::arg_names_a_file_skips_what_a_launcher_adds`, `opening::tests::boot_ignores_arguments_that_a_launcher_adds`.
- Preferences: `prefs::tests::corrupt_input_recovers_to_defaults`,
  `prefs::tests::missing_fields_fall_back_per_field`,
  `prefs_file::tests::a_missing_config_loads_defaults_like_first_run`,
  `prefs_file::tests::a_corrupt_config_loads_defaults_without_panicking`.
- Wayland and X11: `display::tests::a_wayland_display_nobody_answers_at_is_dead_only_next_to_x11`,
  `display::tests::the_new_start_opens_the_same_files_without_the_variable`,
  `display::tests::a_live_or_absent_wayland_display_is_left_alone`.
- Windows: `packaging::the_windows_exe_carries_its_own_c_runtime`.
- Errors: `failure::tests::a_normal_exit_reports_nothing`,
  `failure::tests::an_error_return_is_reported_with_its_cause_and_fails`,
  `failure::tests::a_panic_is_reported_with_its_message_and_place_and_keeps_rusts_exit_code`,
  `failure::tests::the_dialog_names_the_reason_and_where_to_report_it`,
  `failure::tests::a_reason_too_long_for_a_dialog_is_cut_but_keeps_the_place`,
  `failure::tests::an_error_return_is_written_to_stderr_and_reported_even_if_that_is_closed`,
  `failure::tests::linux_asks_zenity_then_kdialog_then_a_notification`,
  `failure::tests::a_failing_zenity_is_followed_by_kdialog`,
  `failure::tests::dialog_programs_are_tried_until_one_shows_the_message`.
- `Copy`: `failure::tests::the_message_shows_again_after_copy_until_it_is_closed`,
  `failure::tests::the_report_names_the_app_the_system_and_the_reason`,
  `failure::tests::an_os_release_file_names_its_system`,
  `failure::tests::each_dialog_program_says_in_its_own_way_that_copy_was_chosen`,
  `failure::tests::after_copy_the_message_shows_again_and_says_how_it_went` (also shows that
  nothing is copied without a display),
  `windows_resource::tests::the_manifest_asks_for_the_common_controls_6`.
- No test: that the text reaches the clipboard. It needs a running desktop.
- The window appears on every supported system: `packaging/smoke-linux.sh`,
  `packaging/smoke-desktop.sh`, `packaging/smoke-windows.ps1`, `packaging/smoke-macos.sh`.
- No test: a second start opens a second window.
- No test: `packaging/smoke-linux.sh` empties the log before it takes the display away. Without that
  it fails only when the app starts slowly.
- First contact: `evals/starting-and-crashing.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #346 | The window check empties the log before it starts the app to take its display away, so it cannot take the window of the start before for this one | accepted |
| #728 | The spec names a case in which no dialog appears after a crash: when the memory or the stack is full | accepted |
| #711 | The message about a crash or a failed start has two buttons, `Copy` and `Close`. `Copy` copies the version of the app, the system with its version and processor type, and the reason as the message shows it. The message then shows again and says `Copied. Paste it into your report before you close this message.` or `Could not copy.` This needs no new library and no second process. A notification, which Linux shows only if neither `zenity` nor `kdialog` works, has no button. Nothing is sent anywhere (ADR-0356) | accepted |
