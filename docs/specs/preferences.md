# Preferences

Status: accepted
Issue: #157, #38, #61, #96, #260, #262

The app remembers a few settings from one start to the next. There is no settings window and no
button to save them: a setting is changed where it is used, and kept from then on.

## Contract

### What is remembered

- The size of the text, wrapping, line numbers, the editor font, the interface font and the theme.
- The first start uses 14, no wrapping, line numbers on, `DejaVu Sans Mono` for both fonts, and the
  light theme.
- A setting is saved each time it is changed. Starting the app and editing text do not write the
  file.
- The settings are the same for every tab. They never change a document.

### The file

- They are kept in one file for each user of the computer:

  | System | File |
  | --- | --- |
  | Windows | `%APPDATA%\notepad-extra\preferences.json` |
  | macOS | `~/Library/Application Support/notepad-extra/preferences.json` |
  | Linux | `$XDG_CONFIG_HOME/notepad-extra/preferences.json`, or `~/.config/notepad-extra/preferences.json` if that variable is not set |

- A folder named `data` beside the app makes it portable (ADR-0357): the file is then
  `data/preferences.json`, and the user's settings folder is neither read nor written. Beside the
  app means next to the `.exe` or the program, next to the `.AppImage` file, and on a Mac next to
  `Notepad Extra.app`. The app never makes that folder. If it cannot write there, or the folder is
  gone while it runs, the setting is not saved.
- The folder and the file are made at the first change. Until then there is none.
- The file is plain text with one setting to a line, and can be edited by hand while the app is
  closed. It is read once, at the start.
- Deleting it brings back the settings of the first start.
- If it is a symbolic link, the link stays and the file behind it is saved. If no new file can take
  that file's place, for example because the file or its folder is read-only, the setting is not saved
  (ADR-0236).

### Closing while they are written

- Closing the app waits, without a time limit, until the newest settings are written (ADR-0345). After
  1 second, a card under the tabs says `Saving the settings. The app closes when it is done.` After
  10 seconds of waiting, it has the red button `Quit anyway`, which closes the app at once. While
  files are being saved too, the card names the files; see [unsaved changes](unsaved-changes.md).
- If the write fails, the app closes without a message.

### When something is wrong

- A missing file or a missing setting is no error. What is missing starts at its first value
  (ADR-0050).
- A size outside 6 to 96 becomes the nearest allowed one, if it is a whole number from 0 to 65,535.
  Any other number counts as damage, see below. An empty font name becomes `DejaVu Sans Mono`.
- Settings the app does not know are ignored, so a file from a newer version loads. They are gone
  after the next change.
- If the file is damaged, or one setting holds the wrong kind of value, all settings start at their
  first values. The next change writes a good file over it.
- A crash or power cut while saving leaves the old file or the new one, never half of one
  (ADR-0052). Only on a drive that cannot be waited for can a power cut leave a part of the new one
  (ADR-0269). After a crash, or if the app is closed while it saves, a file like
  `preferences.json.525d152d2504878b.tmp` can be left beside it. It can be deleted (ADR-0236). The app
  waits for the write before it closes, so that takes `Quit anyway` or ending it from outside.
- When many changes come quickly, such as several zoom steps, the last state is the one that is
  kept.
- If the settings cannot be saved, the app says nothing and goes on working (ADR-0051). They last
  until it is closed.

## Out of scope

- A settings window.
- The size and position of the window.
- The tabs that were open (#81), and recently opened files.
- What was searched for, and the search options.
- The language and encoding chosen for a file.
- Sharing settings between computers, and noticing changes to the file while the app runs. With two
  windows open, the last change is the one that is kept.

## Acceptance

- What is remembered: `prefs::tests::the_file_of_the_first_start_is_exactly_this`,
  `prefs::tests::every_changed_setting_is_saved_and_loaded`,
  `prefs::tests::a_setting_is_saved_even_if_it_stays_as_it_is`,
  `app::tests::a_message_changes_at_most_one_setting`,
  `prefs::tests::round_trips_through_json`, `prefs::tests::json_round_trips_any_prefs`,
  `app::settings::tests::apply_preferences_restores_zoom_and_wrap`,
  `app::settings::tests::apply_preferences_restores_theme`,
  `tests::boot_with_no_files_keeps_the_single_untitled_tab`,
  `tests::preferences_persist_across_a_simulated_restart`,
  `keyboard::tests::the_window_goes_by_the_right_settings`.
- The file: `prefs_file::tests::the_settings_file_is_in_the_folder_that_this_system_has_for_them`,
  `prefs_file::tests::a_missing_config_loads_defaults_like_first_run`,
  `io::tests::atomic_write_then_read_roundtrip_and_creates_dirs`.
- The folder `data`: `prefs_file::tests::a_folder_data_beside_the_app_holds_the_settings`,
  `prefs_file::tests::beside_the_app_is_where_the_user_sees_it`,
  `prefs_file::tests::a_portable_app_never_makes_its_folder`.
- Damaged or incomplete files: `prefs::tests::missing_fields_fall_back_per_field`,
  `prefs::tests::corrupt_input_recovers_to_defaults`,
  `prefs::tests::wrong_typed_field_recovers_to_defaults`,
  `prefs::tests::unknown_fields_are_ignored_forward_compat`,
  `prefs::tests::each_missing_field_gets_its_first_value`,
  `prefs::tests::nothing_gets_into_the_state_as_the_file_has_it`,
  `prefs::tests::parsing_arbitrary_text_never_panics`,
  `app::settings::tests::apply_preferences_clamps_out_of_range_font_size`,
  `prefs_file::tests::a_corrupt_config_loads_defaults_without_panicking`.
- Saving safely: `io::tests::atomic_write_overwrites_and_leaves_no_temp`,
  `io::tests::replacing::a_save_that_ends_halfway_leaves_the_old_file_whole` (only on Linux),
  `io::tests::atomic_write_replaces_the_old_file_and_never_writes_into_it`,
  `io::tests::atomic_write_keeps_a_link_and_replaces_the_file_behind_it`,
  `io::tests::atomic_write_replaces_a_read_only_file_that_is_no_link`,
  `io::tests::atomic_write_fails_for_a_link_that_leads_to_no_file_it_may_write` (all three not on
  Windows), `io::tests::replacing_on_windows::a_link_to_the_settings_stays` (only on Windows),
  `prefs_file::tests::settings_changed_during_a_write_wait_for_it_and_the_newest_are_saved`,
  `prefs_file::tests::changes_during_a_write_are_written_next_and_only_the_newest`,
  `prefs_file::tests::a_write_replaces_the_old_file_and_always_ends`,
  `tests::the_shell_writes_the_users_settings_one_at_a_time`.
- Closing while they are written: `waiting::tests::closing_waits_until_the_newest_settings_are_written`,
  `waiting::tests::a_write_that_fails_does_not_keep_the_app_open`,
  `waiting::tests::the_end_of_an_older_write_does_not_count_while_another_runs`,
  `app::closing::tests::quitting_waits_for_the_settings_to_be_written`,
  `app::closing::tests::what_is_typed_while_the_settings_are_written_is_asked_about`,
  `app::closing::tests::save_all_asks_its_question_while_the_settings_are_written`,
  `prefs_file::tests::without_a_thread_nothing_is_written_and_nothing_waits`.
- No test: the app goes on working when the settings cannot be saved.
- No test: a link of another user in `/tmp`, which needs a second user and a setting of the system.
- First contact: `evals/preferences.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #262 | The core keeps the settings in one place: a new one needs its field, its first value and the message that changes it. The app and the file do not change | accepted |
| #260 | One part of the issue: where the settings file is, and that only one write of it runs at a time, are in a file of their own, `crates/iced/src/prefs_file.rs`, not in `main.rs`. The app and the file do not change. The other parts of the issue come later | accepted |
| #616 | The messages that change a setting are handled in a file of their own in the core, `crates/core/src/app/settings.rs`, with their tests (ADR-0280). What is saved, and which values are valid, stays in `crates/core/src/prefs.rs`. The app does the same as before. No new test: the tests move with the code | accepted |
| #423 | A `preferences.json` that is a symbolic link stays a link with a change of a setting, and the file behind it is saved | accepted |
| #603 | Closing the app waits, without a time limit, until the newest settings are written. After 1 second, a card under the tabs says `Saving the settings. The app closes when it is done.` After 10 seconds of waiting, it has a red button `Quit anyway`, which closes the app at once. If the write fails, the app closes without a message. While files are being saved too, the card names the files (ADR-0345) | accepted |
| #24 | If there is a folder named `data` beside the app, the settings are read from and saved to `data/preferences.json`, and the user's settings folder is neither read nor written. Beside the app means next to the `.exe` or the program, next to the `.AppImage` file, and on a Mac next to `Notepad Extra.app`. The app never makes that folder itself, and if it cannot write there, the setting is not saved, as today (ADR-0357) | accepted |
