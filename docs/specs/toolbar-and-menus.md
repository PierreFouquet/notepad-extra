# Toolbar and menus

Status: accepted
Issue: #157, #39, #54, #70, #169, #259

Two bars at the top of the window: the toolbar with the commands, and below it the controls bar with
the fonts and the language. There is no menu bar.

## Contract

### Toolbar

- From left to right: `New`, `Open`, `Save`, `Save As`, `Undo`, `Redo`, `Find`, the dropdown
  `Text ops…`, `A−`, the size such as `14 pt`, `A+`, `Wrap`, `#`, `☾ Dark` or `☀ Light`, and
  `About`.
- `New` opens a tab, `Open` and `Save As` ask for a file, and `Save` saves the active tab.
- `Undo` and `Redo` can always be pressed. With nothing to undo or redo they do nothing.
- `Find` opens the find bar with the search field ready for typing, and closes it when it is open.
- `Wrap` turns wrapping on and off, `#` the line numbers. The button with the moon or the sun
  changes the theme.
- `Find`, `Wrap`, `#` and `About` look pressed while what they turn on is on.

### Text ops…

- `Text ops…` is a list of actions, and always shows its own name, never the last action.
- Its entries, under four headings:

  | Heading | Entries |
  | --- | --- |
  | `──  Sort  ──` | `Sort Lines A→Z`, `Sort Lines Z→A`, `Sort Lines A→Z (ignore case)`, `Sort Lines Z→A (ignore case)` |
  | `──  Lines  ──` | `Reverse Lines`, `Remove Duplicate Lines`, `Remove Blank Lines` |
  | `──  Case  ──` | `UPPERCASE`, `lowercase`, `Title Case`, `tOGGLE cASE` |
  | `──  Whitespace  ──` | `Trim Trailing Whitespace`, `Tabs → Spaces`, `Spaces → Tabs` |

- An action changes the selected text, or the whole document if nothing is selected (ADR-0029).
- Choosing a heading does nothing.

### Controls bar

- It holds three dropdowns, each with its name before it: `Editor font:`, `UI font:` and
  `Language:`.
- Each shows what is in use now. The language is that of the active tab, with `(detected)` behind it
  until the user chooses one.

### Other menus

- When the tabs do not fit, `▾ N more` at their end opens a list of the ones that are not shown
  (ADR-0055). Choosing one goes to it.
- A long list scrolls. This holds for the tabs and for every dropdown. An entry that is cut in half at an
  edge of the list stays inside it.
- Over a closed dropdown the mouse wheel does not change its choice. With Ctrl (Cmd on a Mac) it changes
  the text size, as everywhere else; see [Zoom and fonts](zoom-and-fonts.md#zoom).
- A right-click in the text opens a menu for cutting, copying, pasting and selecting all.
- A click anywhere outside an open dropdown, the right-click menu or the list of tabs closes it, with
  the left or the right button of the mouse. That click does nothing else, wherever it lands: no button
  is pressed, no tab is chosen, no dropdown opens, and the caret and the selection stay as they are.
- While one of the three is open, nothing beside it reacts to the pointer: no button lights up, and the
  wheel does not scroll the text.
- No part of the text is ever drawn over an open list.
- Typing closes the right-click menu and the list of tabs, and goes where it would go without them, see
  [Editor view](editor-view.md#right-click-menu). The list of a dropdown stays open and takes the keys.
- A question or an error that appears closes an open dropdown, the right-click menu and the list of tabs,
  so one click is enough to answer it. Dragging a file over the window closes them too, and resizing the
  window closes the right-click menu and the list of tabs.

### Narrow windows

- When the window is too narrow, both bars wrap onto more rows, so nothing is cut off (ADR-0056).
- The toolbar goes on in another row only when its buttons don't fit, as wide as they are drawn
  (ADR-0326).
- A dropdown in the controls bar stays on one row with its name.

## Out of scope

- A menu bar at the top of the window or the screen.
- Changing which buttons there are, or their order, and hiding the bars.
- Icons in place of words.
- Showing the shortcut of a button on the button.
- Using the toolbar and the menus with the keyboard alone (#82).

## Acceptance

- The order of the parts in the window: `ui_tests::the_parts_of_the_window_come_in_their_order`.
- Buttons: `ui_tests::each_button_and_list_sends_the_message_for_its_command`,
  `toolbar::ui_tests::clicking_new_opens_a_second_tab`,
  `find_bar::ui_tests::find_button_reveals_the_find_bar`, `about::ui_tests::clicking_about_opens_the_centred_modal`,
  `find_bar::tests::toggling_find_opens_and_closes_the_bar`, `tests::undo_with_nothing_to_undo_is_harmless`,
  `toolbar::tests::wrap_toggle_flips_core_state_without_touching_the_buffer`,
  `toolbar::tests::line_numbers_toggle_flips_core_state_and_the_view_still_builds`.
- Widths are measured: `toolbar::ui_tests::buttons_that_fit_stay_in_one_row`,
  `text_editor::tests::the_strip_of_the_line_numbers_has_room_for_the_digits_of_the_font`.
- Text ops…: `toolbar::tests::every_text_operation_in_the_list_does_what_it_says_and_headers_do_nothing`,
  `toolbar::ui_tests::picking_a_text_operation_sends_the_operation`.
- Controls bar: `controls_bar::tests::font_pickers_change_the_core_fonts_independently`,
  `controls_bar::tests::the_picker_says_whether_the_language_was_detected_or_chosen`, `controls_bar::tests::selecting_a_group_header_does_nothing`,
  `controls_bar::ui_tests::the_controls_bar_wraps_a_picker_instead_of_squeezing_it_off_the_edge`.
- An entry that is cut in half: `chrome::tests::an_entry_that_is_cut_in_half_stays_inside_the_list`.
- Every dropdown: `ui_tests::ctrl_and_the_wheel_only_change_the_text_size`,
  `ui_tests::a_click_opens_a_dropdown_and_the_wheel_scrolls_its_list`,
  `ui_tests::a_click_beside_an_open_dropdown_only_closes_it`,
  `ui_tests::the_wheel_does_not_scroll_the_text_beside_an_open_dropdown`,
  `ui_tests::a_right_click_on_a_dropdown_or_its_list_does_nothing`,
  `dropdown::tests::a_question_closes_an_open_dropdown`,
  `ui_tests::the_pointer_is_a_hand_over_an_open_list_and_an_arrow_beside_it`.
- The text stays below an open list: `text_editor::tests::a_row_of_text_is_cut_off_at_the_edge_of_the_text_area`.
- The list of tabs: `tab_bar::tests::tab_overflow_splits_inline_vs_dropdown_and_keeps_active_visible`.
- The right-click menu and the list of tabs: `ui_tests::a_click_beside_an_open_menu_only_closes_it`,
  `ui_tests::a_click_on_an_entry_of_an_open_menu_chooses_it`,
  `ui_tests::the_wheel_does_not_scroll_the_text_beside_an_open_menu`,
  `ui_tests::a_question_an_error_a_drag_or_a_resize_closes_an_open_menu`,
  `ui_tests::a_field_keeps_the_keyboard_when_a_menu_opens_and_closes`.
- No test: the toolbar goes on in more rows in a narrow window.
- No test: which buttons look pressed, that none lights up beside an open menu or dropdown, and what an
  open list looks like (ADR-0108).
- First contact: `evals/toolbar-and-menus.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #219 | Ctrl and the mouse wheel (Cmd on a Mac) over a closed dropdown changes nothing | accepted |
| #291 | A click anywhere outside the right-click menu or the list of tabs closes it, also on a button, a tab or a bar. That click does nothing else | accepted |
| #291 | While the right-click menu or the list of tabs is open, nothing beside it reacts to the pointer: no button lights up, and the wheel does not scroll the text. The menu also closes when a question or an error appears, when a file is dragged over the window, and when the window is resized | accepted |
| #292 | The click that closes a dropdown does nothing else, wherever it lands. It presses no button, chooses no tab and opens no other dropdown, and the caret and the selection stay as they are | accepted |
| #292 | A right-click beside an open dropdown closes it too, and does nothing else. While a dropdown is open, nothing beside it reacts to the pointer: no button lights up, and the wheel does not scroll the text | accepted |
| #418 | The last row of the text is not drawn over the open list of a dropdown. The fix for #411 does this too | accepted |
| #259 | A button, a list or a shortcut that only asks the core for something sends the core's own message, so the shell no longer names that command a second time. The app does the same as before | accepted |
| #616 | The toolbar, with the list `Text ops…` and the zoom buttons, is in a file of its own, `crates/iced/src/toolbar.rs`, with its tests (ADR-0280). The app does the same as before. The tests move with the code. One checks more, because no test noticed if `Save As` wrote over the old file | accepted |
| #616 | The controls bar, with the pickers for the fonts and the language, is in a file of its own, `crates/iced/src/controls_bar.rs`, with its tests (ADR-0280). The app does the same as before. No new test: the tests move with the code | accepted |
| #616 | The right-click menu of the text is in a file of its own, `crates/iced/src/context_menu.rs`, with its tests (ADR-0280). The app does the same as before. The tests move with the code. Two are new, because no test noticed if `Copy` cut the text, or if the menu stayed open after `Cut` or `Copy` had done something | accepted |
| #695 | ADR-0159 names what to try first if the app gets a menu bar after all: `MenuBar` from the crate `iced_aw`. It also says what version 0.14.1 lacks: it works with the mouse only, so not even Escape closes a menu, and a right-click beside an open menu does not close it. There is still no menu bar, and no crate is added. No test: only the text of a decision changes | accepted |
| #257 | Each entry of the dropdowns for the text operations, the language and the encoding holds its value beside the text it shows, and the core gets that value, not the text. A heading and "Auto-detect" are kinds of entry of their own, and each encoding has its name in one table. The app looks and does the same as before | accepted |
| #419 | When a question or an error appears, an open dropdown closes, as the right-click menu and the list of tabs do. The first click on an answer then answers it | accepted |
| #254 | The toolbar, the tabs and the line numbers use the measured width of their text instead of a guess, all through one function. The toolbar moves buttons to a second row only when they don't fit, and otherwise looks as today (ADR-0326) | accepted |
| #354 | In a scrolled dropdown list, an entry that is cut in half at the edge is no longer drawn over the closed dropdown or anything else outside the list. The fix is our own, in the copy of iced's painter in `vendor/iced_tiny_skia` (ADR-0309) | accepted |
| #246 | While the pointer rests for half a second on a button that shows only a symbol, a short text appears below it, or above it if there is no room. `#`: `Line numbers`. `Aa`: `Match case`. `W`: `Whole words`. `.*`: `Regular expression`. `A−`: `Smaller text (Ctrl+-)`. `A+`: `Larger text (Ctrl++)`. `×` of a tab: `Close tab`. `×` of the find bar: `Close (Esc)`. `×` of an error: `Close`. On a Mac it says Cmd for Ctrl. The text goes away when the pointer leaves or the button is pressed. Keys still reach the text while it shows | accepted |
| #247 | The toolbar has a dropdown `Edit…` between `Find` and the dropdown for the text operations, with `Cut`, `Copy`, `Paste` and `Select all`. Each does what it does in the right-click menu, and the keyboard is then back in the text. `Edit…` always shows its own name. The entry `Select All` of the right-click menu becomes `Select all`, so both have the same words | accepted |
