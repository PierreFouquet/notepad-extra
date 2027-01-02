# Tabs

Status: accepted
Issue: #157, #31, #42, #70, #92, #94, #97

Several files are open at once in one window, each in its own tab. A tab remembers everything that
belongs to its file, so switching away and back changes nothing.

## Contract

### Opening and naming

- The app starts with one empty tab named `Untitled`.
- `New`, or Ctrl+N, adds an empty `Untitled` tab at the right end and switches to it.
- An opened file gets a tab at the right end, and the app switches to it.
- If the only tab is an untouched `Untitled` one, the opened file takes its place (ADR-0039).
  Untouched means: no file, no text and nothing unsaved. Text that was typed and deleted again
  counts as untouched. A changed encoding does not. If the file picker for saving the empty tab is
  still open then, the name chosen there does nothing.
- Several files opened together get one tab for each file.
- Opening a file that is already open goes to its tab (ADR-0221), whether the file is picked, dropped
  or named twice on the command line. The text, unsaved edits and undo steps stay. If another program
  has changed the file, the tab says so; see [changes from outside](changes-from-outside.md).
- If that tab was waiting for a save to close it, it stays open. A click on the tab does not count
  as opening the file.
- A tab that is being saved has the file that it is saved to, also if that file does not exist yet.
  Opening it goes to the tab. The file that the tab is leaving opens in a tab of its own, even if that
  `Save As` then fails.
- The app also finds the tab if the file is opened by another path: through a link to it or to its
  folder, with `..`, or with other capital letters on Windows and macOS. The tab keeps its name.
- All this holds for one window. Starting the app again opens a second one, which knows nothing of the
  first.
- `Save As` onto a file that is open in another tab, or that another tab is being saved to, writes
  nothing, also through a link. The app goes to that tab and shows
  `Error: “a.txt” is already open in another tab, so nothing was saved.` A close or quit that waited
  for the save is called off. To replace the file, close that tab first (ADR-0360).
- Two tabs can still have one file: if the file has hard links, if it is opened by another path after
  another program has changed it, or if it was opened again while a `Save As` that then failed was
  taking its tab elsewhere. An edit in one of the two does not show in the other. Both are told when
  the app notices that the file has changed.
- A tab shows the file name without its folder (ADR-0339), or `Untitled`. The tab of the licences
  is called `THIRD-PARTY-LICENSES.txt`, although it has no file
  ([About and links](about-and-links.md), ADR-0277).
- On Linux a name can hold bytes that are not valid UTF-8. The tab and the window show `�` where
  it cannot be read. Except on Windows, a `\` in such a name is part of it and does not end a folder,
  because in `Shift_JIS`, `Big5` and `GBK` its byte is a half of many letters.
- An unsaved tab shows ` •` after the name. The window title is the name of the active file, then
  ` — Notepad Extra`, with `• ` in front while that file is unsaved.

### Switching

- Clicking a tab switches to it. A click means that tab, also if another one closes before the app gets
  to it. If the tab itself is gone by then, nothing happens.
- Ctrl+Tab switches to the next tab and Ctrl+Shift+Tab to the previous one, with Ctrl on a Mac too. They
  go through all tabs, also those behind `▾ N more`, from the last one to the first and back.
- Each tab keeps its own text, caret, selection, undo history, and scroll position, also sideways
  (ADR-0041, ADR-0301).
- Each tab keeps its own language, encoding and line ending.
- Zoom, line wrapping, line numbers, fonts and the theme are the same for all tabs.
- The find bar stays open. Its count follows the tab that is now active, and no match is selected
  until the next search.

### Closing

- Ctrl+W (Cmd+W on a Mac) does what the `×` of the active tab does.
- Every tab has a `×`. It closes that tab, active or not. A busy app can get both clicks of a
  double-click on a `×` of the strip before it draws again. Only that tab closes then, and not the one
  that takes its place.
- After a click on a `×`, another click on a `×` less than 6 px away does nothing for 300 ms, on the
  strip and in the menu of `▾ N more`. So a double-click closes one tab. The 300 ms start when the next
  tab is on the screen, and an ignored click does not start them again. A `×` in another place works at
  once (ADR-0327).
- A tab without unsaved edits closes at once, or as soon as its file is written. One with unsaved
  edits asks first; see [unsaved changes](unsaved-changes.md).
- When the active tab closes, the tab on its right becomes active, or the last tab if there is none.
- When another tab closes, the active tab stays the same.
- When the last tab closes, an empty `Untitled` tab takes its place. The window stays open.

### More tabs than fit

- Tabs that do not fit are left out of the strip, and a button `▾ N more` appears, where N is the
  number of tabs left out (ADR-0055).
- Which tabs fit follows from the width of each name as it is drawn, in every script and font
  (ADR-0326).
- The active tab is always on the strip. If it would not fit after the tabs on its left, the tabs at
  the end of the strip go into the menu until it fits, so a wide active tab can take the room of
  several others.
- The button stands in the middle of the strip's height and stays on one line.
- The button opens a menu with the tabs that are left out. Each entry shows the name, the ` •` if it
  is unsaved, and a `×`.
- Choosing an entry switches to that tab and closes the menu. A click anywhere outside the menu closes
  it too, and does nothing else. So a click on another tab does not switch to it yet.
- The `×` of an entry leaves the menu open, unless the app has to ask about unsaved edits.
- When all tabs fit again, the menu closes, for example after a few were closed in it, or after a save
  has taken the ` •` off a name. It opens again only with the button.
- The menu scrolls when it has more entries than fit. The scroll bar has room of its own beside the
  entries.

### Known problems

- #690: with a very long file name, the `×` of the tab can be cut off.

## Out of scope

- Moving a tab by dragging it, pinning a tab, and two tabs side by side.
- Opening the tabs of the last session again: #81.

## Acceptance

- Start, new and opened files: `app::tests::starts_with_one_blank_untitled_tab`,
  `tests::new_tab_adds_and_focuses_a_blank_buffer`, `toolbar::ui_tests::clicking_new_opens_a_second_tab`,
  `app::opening::tests::opening_into_an_untouched_blank_tab_reuses_it`,
  `app::opening::tests::a_file_takes_the_place_of_a_blank_tab_only_if_that_is_alone`,
  `app::opening::tests::a_save_of_the_blank_tab_does_not_reach_the_file_that_took_its_place`,
  `app::opening::tests::opening_after_edit_adds_a_tab`,
  `app::opening::tests::dropping_many_files_reuses_the_blank_once_then_appends`,
  `app::opening::tests::a_blank_tab_whose_encoding_was_picked_does_not_count_as_untouched`.
- A file that is already open: `app::opening::tests::a_file_that_is_open_is_not_opened_again`,
  `app::tests::there_is_always_a_tab_and_the_active_one_exists`,
  `opening::tests::opening_a_file_that_is_open_goes_to_its_tab`,
  `opening::tests::opening_a_file_that_is_open_checks_it_on_the_disk`,
  `opening::tests::a_file_that_is_open_by_another_path_is_found_too`,
  `questions::tests::a_large_file_that_is_opened_twice_gets_one_tab`,
  `opening::tests::a_file_that_is_open_but_can_no_longer_be_read_goes_to_its_tab_too`,
  `opening::tests::boot_opens_a_file_that_is_named_twice_once`,
  `app::opening::tests::opening_a_file_whose_tab_waits_to_close_keeps_the_tab`,
  `app::opening::tests::a_click_on_a_tab_and_another_file_do_not_keep_a_tab_that_waits_to_close`,
  `app::opening::tests::a_file_that_a_tab_is_being_saved_to_is_that_tabs`,
  `opening::tests::opening_a_file_that_a_tab_is_being_saved_to_goes_to_that_tab`.
- `Save As` onto a file of another tab:
  `app::saving::tests::save_as_onto_the_file_of_another_tab_writes_nothing`,
  `saving::tests::save_as_onto_a_file_of_another_tab_goes_to_that_tab`.
- Names: `app::opening::tests::a_name_that_is_not_utf_8_is_not_cut_at_a_backslash` (not on Windows),
  `document::tests::title_is_the_basename_or_untitled`,
  `app::tests::title_is_the_basename_not_the_full_path`,
  `tab_bar::tests::the_name_of_a_saved_tab_is_not_copied_and_an_unsaved_one_gets_a_dot`,
  `tests::title_keeps_dirty_marker_and_app_name_across_updates`,
  `document::tests::a_name_that_is_not_utf_8_is_shown_with_a_replacement_character`,
  `app::tests::a_file_whose_name_is_not_utf_8_gets_its_language`.
- The window title: `tests::title_keeps_dirty_marker_and_app_name_across_updates`,
  `tests::starts_with_one_untitled_tab`, `tests::emptying_a_new_doc_again_clears_the_dirty_dot`,
  `opening::tests::boot_opens_cli_files_one_tab_each_and_focuses_the_last`.
- What a tab keeps: `tests::switching_tabs_swaps_the_editor_buffer`,
  `tests::switching_tabs_restores_the_caret`,
  `text_editor::tests::each_text_keeps_how_far_it_is_scrolled_sideways`,
  `app::language_and_encoding::tests::language_override_is_per_tab_and_restored_on_switch`,
  `app::find_bar::tests::switching_tabs_makes_find_search_the_new_document`.
- A click on a tab: `tab_bar::ui_tests::a_click_on_a_tab_picks_that_tab_even_if_one_closes_first`.
- Closing: `tab_bar::ui_tests::clicking_the_close_button_in_a_tab_closes_a_clean_tab`,
  `app::closing::tests::closing_a_clean_tab_needs_no_confirmation`,
  `app::closing::tests::closing_the_last_tab_leaves_a_new_blank_one`,
  `app::closing::tests::closing_a_tab_left_of_the_active_one_keeps_the_same_tab_active`,
  `tests::closing_the_active_tab_keeps_the_caret_of_the_tab_that_stays`,
  `app::closing::tests::a_second_close_of_the_same_tab_closes_nothing`,
  `keyboard::tests::ctrl_w_closes_the_active_tab_as_its_close_button_does`,
  `keyboard::tests::ctrl_tab_goes_through_all_tabs_and_types_nothing`,
  `keyboard::tests::a_double_click_on_the_close_button_of_a_tab_closes_one_tab`,
  `tab_bar::ui_tests::a_second_click_on_a_close_button_in_the_same_place_does_nothing_for_a_moment`,
  `tab_bar::ui_tests::the_same_holds_in_the_menu_of_the_other_tabs`.
- Tabs that do not fit: `tab_bar::tests::tab_overflow_splits_inline_vs_dropdown_and_keeps_active_visible`,
  `tab_bar::ui_tests::with_long_chinese_names_the_button_for_more_tabs_stays_in_the_window`,
  `tab_bar::ui_tests::a_wide_active_tab_takes_the_room_of_as_many_tabs_as_it_needs`,
  `tab_bar::tests::the_strip_keeps_the_active_tab_and_as_many_others_as_fit`,
  `tab_bar::ui_tests::the_button_for_more_tabs_is_in_line_with_the_tabs`,
  `tab_bar::ui_tests::the_scroll_bar_of_the_menu_covers_no_close_button`,
  `ui_tests::a_click_on_an_entry_of_an_open_menu_chooses_it`,
  `ui_tests::a_click_beside_an_open_menu_only_closes_it`,
  `tab_bar::ui_tests::the_wheel_scrolls_a_long_list_of_tabs`,
  `tab_bar::ui_tests::closing_a_saved_tab_in_the_list_leaves_the_list_open`,
  `tab_bar::ui_tests::a_list_that_is_no_longer_needed_does_not_come_back_by_itself`,
  `tab_bar::ui_tests::choosing_a_tab_in_the_list_closes_the_list`,
  `tab_bar::ui_tests::the_active_tab_is_on_the_strip_even_if_it_is_the_last_one`,
  `ui_tests::a_question_an_error_a_drag_or_a_resize_closes_an_open_menu`.
- Many tabs: `stress::hundreds_of_opened_files_get_a_tab_each`.
- A window of another size, and `▾ N more`:
  `tab_bar::ui_tests::the_tabs_follow_the_size_of_the_window_and_more_lists_the_others`.
- No test: the tab on the right becomes active when the active tab in the middle closes.
- No test: the system is asked for real paths only if a file has the same time and size as that of a
  tab, or if the file of a tab is known to have changed. Other capital letters are tested only on a disk
  that does not tell them apart.
- No test: the window of the running app follows the title after a change. The window check looks at
  the title only at the start, and `evals/unsaved-changes.md` looks at the `•`.
- First contact: `evals/tabs.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #350 | A name chosen for the empty tab no longer reaches a file that has taken its place | accepted |
| #209 | Opening a file that is already open goes to its tab. If two tabs still end up with one file, both are told about changes (ADR-0221) | accepted |
| #409 | Opening a file whose tab waits for a save to close it keeps the tab open | accepted |
| #199 | A file whose name is not valid UTF-8 is shown with its name and a replacement character, and gets its language | accepted |
| #529 | A click on the `×` of a tab names its document, so a double-click on the strip in a busy app no longer closes the next tab too | accepted |
| #595 | The window works out its title from the active tab itself, and the core no longer sends it. The title says the same as before | accepted |
| #616 | The row of tabs and the menu of those that do not fit are in a file of their own, `crates/iced/src/tab_bar.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code. Two are new and one checks more, because no test noticed if the active tab was not on the strip, if the menu stayed open after a choice, or if there was no room for the button that opens it | accepted |
| #356 | The menu of `▾ N more` closes when all tabs fit again, so it no longer opens by itself later | accepted |
| #252 | The button `▾ N more` stands in the middle of the tab strip's height and stays on one line. In its menu, the scroll bar has room of its own beside the entries and no longer covers their `×` | accepted |
| #542 | After a click on a `×`, another click on a `×` less than 6 px away does nothing for 300 ms, on the strip and in the menu of `▾ N more`. The 300 ms start when the next tab is on the screen, and an ignored click does not start them again. A `×` in another place works at once (ADR-0327) | accepted |
| #543 | A click on a tab names its document, as a click on its `×` does. So the right tab comes to the front also if another one closes in the same moment, and a tab that is gone by then is left alone | accepted |
| #648 | Which tabs fit follows from the measured width of each name, not from 9 px a letter. So with long Chinese or Japanese names, `▾ N more` and the `×` of the active tab stay inside the window (ADR-0326) | accepted |
| #515 | On Linux and macOS, if a file name is not valid UTF-8, a `\` in it is part of the name and no longer counts as the end of a folder. So Japanese and Chinese names in `Shift_JIS`, `Big5` or `GBK` are not cut off, and the file gets its language (ADR-0339, which takes the place of ADR-0040) | accepted |
| #422 | If the file picked in `Save As` is open in another tab, or another tab is being saved to it, nothing is written. The app goes to that tab and shows `Error: “a.txt” is already open in another tab, so nothing was saved.` A close or quit that waited for the save is called off | accepted |
| #517 | Opening a file that a tab is being saved to goes to that tab, also if the file does not exist yet, and a tab that was going to close stays open. The file that the tab is leaving opens in a tab of its own, even if that `Save As` then fails | accepted |
