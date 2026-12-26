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
- Several files opened together get one tab each.
- Opening a file that is already open gives a second tab. The two tabs are separate: an edit in one
  does not show in the other.
- A tab shows the file name without its folder (ADR-0040), or `Untitled`.
- An unsaved tab shows ` •` after the name. The window title is the name of the active file, then
  ` — Notepad Extra`, with `• ` in front while that file is unsaved.

### Switching

- Clicking a tab switches to it.
- Each tab keeps its own text, caret, selection, scroll position and undo history (ADR-0041).
- Each tab keeps its own language, encoding and line ending.
- Zoom, line wrapping, line numbers, fonts and the theme are the same for all tabs.
- The find bar stays open. Its count follows the tab that is now active, and no match is selected
  until the next search.

### Closing

- Every tab has a `×`. It closes that tab, active or not.
- A tab without unsaved changes closes at once. One with unsaved changes asks first; see [unsaved
  changes](unsaved-changes.md).
- When the active tab closes, the tab on its right becomes active, or the last tab if there is none.
- When another tab closes, the active tab stays the same.
- When the last tab closes, an empty `Untitled` tab takes its place. The window stays open.

### More tabs than fit

- Tabs that do not fit are left out of the strip, and a button `▾ N more` appears, where N is the
  number of tabs left out (ADR-0055).
- The active tab is always on the strip. If it would not fit, the last tab before it goes into the
  menu instead.
- The button opens a menu with the tabs that are left out. Each entry shows the name, the ` •` if it
  is unsaved, and a `×`.
- Choosing an entry switches to that tab and closes the menu. A click anywhere outside the menu closes
  it too, and does nothing else. So a click on another tab does not switch to it yet.
- The `×` of an entry leaves the menu open, unless the app has to ask about unsaved changes.
- The menu scrolls when it has more entries than fit.

### Known problems

- #244: in a narrow window the `×` of the active tab can be cut off.
- #252: in the menu of `▾ N more`, the scroll bar covers the `×` of the entries.
- #144: two tabs with the same language share the state of the highlighting, so an open comment in
  one can colour the text of the other.
- #199: on Linux, a file whose name is not valid UTF-8 is shown as `Untitled`, and its language is
  not recognised.
- #290: without wrapping, scrolling one tab sideways scrolls the others too.
- #356: if all tabs fit again while the menu of `▾ N more` is open, the menu goes away. When they do not
  fit any more, it opens by itself.

## Out of scope

- Moving a tab by dragging it, pinning a tab, and two tabs side by side.
- Switching to a tab or closing one from the keyboard (#248).
- Opening the tabs of the last session again: #81.

## Acceptance

- Start, new and opened files: `app::tests::starts_with_one_blank_untitled_tab`,
  `tests::new_tab_adds_and_focuses_a_blank_buffer`, `ui_tests::clicking_new_opens_a_second_tab`,
  `app::tests::opening_into_pristine_blank_reuses_the_tab`,
  `app::tests::a_save_of_the_blank_tab_does_not_reach_the_file_that_took_its_place`,
  `app::tests::opening_after_edit_adds_a_tab`,
  `app::tests::dropping_many_files_reuses_the_blank_once_then_appends`,
  `app::tests::a_blank_tab_whose_encoding_was_picked_is_not_pristine`.
- Names: `document::tests::title_is_the_basename_or_untitled`,
  `app::tests::title_is_the_basename_not_the_full_path`,
  `tests::tab_names_borrow_clean_titles_and_allocate_only_the_dirty_marker`,
  `tests::title_keeps_dirty_marker_and_app_name_across_updates`.
- What a tab keeps: `tests::switching_tabs_swaps_the_editor_buffer`,
  `tests::switching_tabs_restores_the_caret`,
  `app::tests::language_override_is_per_tab_and_restored_on_switch`,
  `app::tests::switching_tabs_repoints_find_at_the_new_document`.
- Closing: `ui_tests::clicking_the_in_tab_close_glyph_closes_a_clean_tab`,
  `app::tests::closing_a_clean_tab_needs_no_confirmation`,
  `app::tests::closing_last_tab_leaves_a_fresh_blank`,
  `app::tests::closing_a_tab_before_active_keeps_focus_stable`,
  `app::tests::closing_a_tab_before_a_middle_active_shifts_focus_left`,
  `tests::closing_the_active_tab_keeps_the_survivor_caret`.
- Tabs that do not fit: `tests::tab_overflow_splits_inline_vs_dropdown_and_keeps_active_visible`,
  `ui_tests::a_click_on_an_entry_of_an_open_menu_chooses_it`,
  `ui_tests::a_click_beside_an_open_menu_only_closes_it`,
  `ui_tests::the_wheel_scrolls_a_long_list_of_tabs`,
  `ui_tests::closing_a_saved_tab_in_the_list_leaves_the_list_open`,
  `ui_tests::a_question_an_error_a_drag_or_a_resize_closes_an_open_menu`.
- Many tabs: `stress::hundreds_of_open_operations_stay_bounded`.
- No test: the tab on the right becomes active when the active tab in the middle closes.
- No test: the same file opened twice gives two tabs.
- First contact: `evals/tabs.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #350 | A name chosen for the empty tab no longer reaches a file that has taken its place | accepted |
