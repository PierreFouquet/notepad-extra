# Keyboard shortcuts

Status: accepted
Issue: #157, #39, #69, #97, #128, #260

Every key and combination that does something in the app. On a Mac, Cmd takes the place of Ctrl
except where the tables say otherwise.

## Contract

### Everywhere in the window

These work wherever the cursor is, in the text or in the find bar, and also while a menu or a list is
open. While the About panel is open, only Escape works; see [About and links](about-and-links.md).

| Action | Windows and Linux | Mac |
| --- | --- | --- |
| New tab | Ctrl+N | Cmd+N |
| Open | Ctrl+O | Cmd+O |
| Save | Ctrl+S | Cmd+S |
| Save As | Ctrl+Shift+S | Cmd+Shift+S |
| Close the tab | Ctrl+W | Cmd+W |
| Next tab, previous tab | Ctrl+Tab, Ctrl+Shift+Tab | Ctrl+Tab, Ctrl+Shift+Tab |
| Undo | Ctrl+Z | Cmd+Z |
| Redo | Ctrl+Shift+Z or Ctrl+Y | Cmd+Shift+Z or Cmd+Y |
| Find | Ctrl+F | Cmd+F |
| Replace | Ctrl+H | Cmd+H |
| Go to line | Ctrl+G | Cmd+G |
| Next match, previous match | F3, Shift+F3 | F3, Shift+F3 |
| Larger text | Ctrl+`=` or Ctrl+`+` | Cmd+`=` or Cmd+`+` |
| Smaller text | Ctrl+`-` or Ctrl+`_` | Cmd+`-` or Cmd+`_` |
| Normal text size | Ctrl+`0` | Cmd+`0` |
| Quit | Ctrl+Q | Cmd+Q |
| Close About, or else the find bar | Escape | Escape |

- Keys and clicks count in the order in which they come, even while the app is busy, and a click counts where
  it was made. So a letter typed right after Ctrl+Z is not what it takes back (ADR-0237), what is typed right
  after Ctrl+F goes into the search field, and Ctrl+X right after Ctrl+A cuts everything. The same goes for
  what is typed right after a click, such as the one on `About` or on a dropdown.
- While the app is busy, the second click of a double-click goes to what the first one was on, and not to
  what has come to that place. After a choice in an open list or menu it goes to what was behind that, and
  after the `×` of an entry in the menu of `▾ N more` to what is there then; see
  [tabs](tabs.md#known-problems).
- Closing the window or dropping a file onto it keeps its place in this order too, so the app asks about what
  was typed right before.
- A file opens as soon as it has been read. What is typed at that moment goes into its tab.
- Undo and Redo change the document, unless the cursor is in a field of the find bar (see
  [below](#in-the-find-bar)).
- Caps Lock makes no difference. Shift matters only for S, Z, F3 and Tab, and for a digit or a sign that a key
  types only with Shift. So on a French keyboard the normal size is Ctrl, Shift and the key marked 0. The
  `0` of the number pad needs Num Lock.
- A Latin letter counts wherever its key is, so on a French keyboard Undo is Ctrl and the key marked Z.
- On a keyboard whose letters are not Latin, a key counts as the letter or digit that an English
  keyboard has in its place. On a Russian one, Ctrl and the key for F open the find bar. Copy, cut,
  paste and select all follow the same rule. A sign that an English keyboard also has, such as `;` or
  `/`, counts as itself.
- A key pressed together with Ctrl, Cmd or Alt never types its character, neither in the text nor in
  the find bar, whether or not it is a shortcut (ADR-0227). There are two exceptions: Option on a Mac,
  and Ctrl and Alt together on Windows, which are AltGr there. They type, and are no shortcut of the
  table above. For A, C and X, see #375 below.
- Find, Replace and Go to line open the same bar, each with its own field ready for typing. The old text
  there is selected, so typing replaces it. Pressing one again never closes the bar.
- Text selected on one line is put into the search field when the bar opens. Ctrl+F and Ctrl+H do
  that too while it is open (see [find and replace](find-and-replace.md#the-find-bar)).
- F3 and Shift+F3 also work while the find bar is closed, with the last search text.
- Quit asks about unsaved edits first, like closing the window.
- Ctrl+W does what the `×` of the active tab does, so it asks about unsaved edits first. Ctrl+Tab goes
  through all tabs, also those behind `▾ N more`, from the last one to the first and back. With one tab
  it does nothing. Neither types anything (see [tabs](tabs.md#switching)).
- Escape closes one thing at a time, About before the find bar. With neither open, it does nothing.

### In the text

| Action | Windows and Linux | Mac |
| --- | --- | --- |
| Copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V | Cmd+C, Cmd+X, Cmd+V |
| Select all | Ctrl+A | Cmd+A |
| One character left or right | ← → | ← →, or Ctrl+B and Ctrl+F |
| One row up or down | ↑ ↓ | ↑ ↓ |
| One word left or right | Ctrl+← Ctrl+→ | Option+← Option+→ |
| Start or end of the row | Home, End | Home, End, Cmd+← and Cmd+→, or Ctrl+A and Ctrl+E |
| Start or end of the document | Ctrl+Home, Ctrl+End | Option+Home, Option+End |
| One page up or down | Page Up, Page Down | Page Up, Page Down |
| Delete before the caret | Backspace | Backspace, or Ctrl+H |
| Delete after the caret | Delete | Delete, or Ctrl+D |
| Delete the word before or after the caret | Ctrl+Backspace, Ctrl+Delete | Option+Backspace, Option+Delete |
| New line | Enter | Enter |
| Tab character, or indent the selected lines | Tab | Tab |
| Take one level away from the selected lines, or from the line of the caret | Shift+Tab | Shift+Tab |

- Shift with any key that moves the caret selects the text it moves over. After a double-click, it goes
  on from the end of the word.
- With text selected, an arrow key goes to that end of the selection and selects nothing more.
  Backspace and Delete remove the selection, and typing or pasting replaces it.
- Copying and cutting do nothing when nothing is selected.
- On Windows, Copy and Cut put `\r\n` on the clipboard for each line break, whatever line ending the
  file has. Linux and macOS get `\n`.
- Home and End mean the row on screen, so on a wrapped line they stop where the row does.
- Going left by words stops at the start of a word, going right at the end of one.
- Enter starts the new line at the left edge.
- Backspace and Delete remove one character. If a symbol is made of several characters, such as a flag,
  Delete removes all of it and Backspace only the last part.
- With Ctrl, or Option on macOS, they remove as far as the arrow key with the same key goes. With text
  selected, only the selection is removed.

### Tab and Shift+Tab

- Tab types a tab character. It is like a letter: it takes the place of text that is selected within one
  line, and it belongs to the same step for Undo as the letters around it.
- If the selection goes over several lines, Tab puts a tab in front of each of them, as in Notepad++. An
  empty line gets none.
- Shift+Tab takes one level away from the start of each selected line: a tab, or up to four spaces. If
  a tab comes right after fewer than four spaces, they are one level together. A line that starts with
  neither stays as it is.
- If the selection of several lines ends right at the start of a line, neither key changes that line.
- Afterwards the same lines are selected as a whole, so the key can be pressed again. The caret is at the
  same end of them as before.
- If nothing is selected, or only something within one line, Shift+Tab does the same to the line with the
  caret, wherever the caret is in it. The caret and the selection stay beside the same text (ADR-0261).
- Each press is one step for Undo, and one that changes nothing is none.
- A line is what the editor shows as one, also in a file with the line endings of the classic Mac OS.
- Tab does nothing in a field of the find bar, while the list of a dropdown is open, or together with
  Ctrl, Alt, Cmd or the Windows key. With the right-click menu or the list of `▾ N more` open, it closes
  that first.

### In the find bar

- Enter in the search field goes to the next match, in the replacement field it replaces one match,
  and in the line field it goes to that line.
- Copy, cut, paste, select all, the arrow keys, Home and End work inside each field.
- Undo and Redo change only the field with the cursor, and never the document, even with nothing left
  to take back. The one exception is [right after a replacement](find-and-replace.md#replacing): then
  they take back or bring back that replacement.
- One step in a field is the same as [in the text](undo-and-redo.md#what-one-step-is), and the cursor
  goes to the end of what changed. A search text that comes back is searched for at once.
- The steps start anew each time the bar opens, so a word that was filled in from the text stays.

### Known problems

- #279: on a Mac, Ctrl+A, Ctrl+E, Ctrl+B, Ctrl+F and Ctrl+D do nothing in the text.
- #217: on a Mac, the system may take Cmd+Q and Cmd+H before the app sees them.
- #375: on Windows, Ctrl and Alt pressed together with A, C or X select everything, copy or cut
  instead of typing a letter such as the Polish `ą`. The AltGr key itself types it.
- #378: with a layout that is not Latin on a keyboard that is not printed like an English one, the
  shortcuts are in the wrong places. With Arabic on a French keyboard, Ctrl and the key for A quit
  instead of selecting everything.
- #367: Ctrl+Q does nothing where the Q key types a sign, as on a Greek keyboard. On a few keyboards, such
  as the Armenian one, only the number pad has the signs for zooming.
- #678: on Linux with X11, Ctrl and the Arabic key for `لا` type the two letters.
- #682: on Windows, Enter right after an accent key loses the accent in the text, and does not search in the
  find bar. This is from reading the code and has not been tried.
- #300: how many spaces Shift+Tab takes for one level cannot be changed.
- #443: in some lines with Hebrew or Arabic, Home does not reach the start of the row, or End not its
  end. Ctrl+Home, Ctrl+End and the arrow keys do.

## Out of scope

- Shortcuts for wrapping, line numbers, the theme, About, the fonts, the language and the text
  operations.
- Reaching buttons, dropdowns, tabs and questions with the keyboard (#82, #242).
- Shift+Insert, Ctrl+Insert and Shift+Delete for the clipboard.
- Moving, copying or commenting out lines.
- Typing spaces for Tab.
- Changing the shortcuts, and a list of them inside the app.

## Acceptance

- The first table: `shortcuts::tests::letters_with_ctrl_or_cmd_send_their_commands`,
  `shortcuts::tests::shift_picks_the_second_command_of_a_key`,
  `shortcuts::tests::both_characters_of_each_zoom_key_work`,
  `shortcuts::tests::f3_and_escape_work_without_ctrl_or_cmd`,
  `shortcuts::tests::shortcuts_ignore_the_letter_case_of_the_key`,
  `shortcuts::tests::plain_keys_and_unused_shortcuts_are_left_alone`,
  `tests::on_event_leaves_keys_and_window_events_alone`,
  `keyboard::tests::a_shortcut_works_once_whatever_is_open`,
  `keyboard::tests::no_shortcut_does_anything_behind_the_about_panel`.
- Tabs: `shortcuts::tests::ctrl_tab_changes_tabs_and_uses_ctrl_on_a_mac_too`,
  `keyboard::tests::ctrl_w_closes_the_active_tab_as_its_close_button_does`,
  `keyboard::tests::ctrl_tab_goes_through_all_tabs_and_types_nothing`,
  `keyboard::tests::with_one_tab_ctrl_tab_changes_nothing`,
  `keyboard::tests::what_is_typed_right_after_ctrl_tab_or_ctrl_w_goes_into_the_tab_that_comes`.
- Deleting a word: `keyboard::tests::a_word_is_deleted_with_the_key_that_moves_by_words`.
- What was typed before it: `keyboard::tests::a_letter_typed_right_after_undo_is_not_what_it_takes_back`,
  `keyboard::tests::undo_and_redo_right_after_escape_are_for_the_text`,
  `keyboard::tests::keys_right_after_the_escape_that_closes_the_about_panel_are_not_lost`.
- What is typed after it: `keyboard::tests::a_busy_app_does_the_same_as_an_idle_one`,
  `keyboard::tests::what_is_typed_right_after_a_shortcut_goes_to_where_the_caret_is_then`,
  `keyboard::tests::what_is_typed_right_after_a_click_goes_to_where_the_caret_is_then`,
  `keyboard::tests::what_is_typed_right_after_a_choice_from_a_list_goes_into_the_text`,
  `keyboard::tests::what_is_typed_right_after_a_click_that_does_nothing_is_typed_at_once`,
  `keyboard::tests::what_is_typed_right_after_a_click_on_a_dropdown_goes_where_it_does_later`,
  `keyboard::tests::a_click_right_after_a_key_goes_to_the_place_that_the_key_has_left`,
  `keyboard::tests::a_click_or_a_drag_counts_where_it_was_made`,
  `keyboard::tests::ctrl_c_and_ctrl_x_take_what_the_keys_before_them_have_selected`,
  `keyboard::tests::closing_the_window_asks_about_what_was_typed_right_before`,
  `keyboard::tests::what_the_window_reports_keeps_its_place_between_the_keys`,
  `keyboard::tests::a_double_click_goes_to_what_was_there`,
  `keyboard::tests::a_click_right_after_another_one_goes_to_what_is_there_then`,
  `keyboard::tests::a_click_in_an_open_menu_keeps_its_place_and_its_turn`,
  `keyboard::tests::what_is_typed_right_after_paste_in_the_menu_comes_after_the_pasted_text`,
  `keyboard::tests::a_click_on_a_tab_is_none_on_the_one_that_the_pointer_goes_to`,
  `keyboard::tests::the_pointer_is_where_the_finger_is`,
  `keyboard::tests::an_open_menu_stays_on_the_screen_after_a_click_in_it_has_waited`,
  `keyboard::tests::what_comes_right_after_the_wheel_is_for_the_view_that_it_leaves`,
  `keyboard::tests::what_has_waited_moves_the_view_as_it_does_in_an_idle_app`,
  `keyboard::tests::typing_goes_where_it_should_after_a_double_click_on_find`,
  `keyboard::tests::an_input_method_stays_on_while_keys_wait`,
  `keyboard::tests::many_moves_behind_a_click_that_waits_cost_little`,
  `keyboard::tests::keys_that_wait_come_before_new_ones`,
  `keyboard::tests::a_shortcut_that_is_held_does_not_wait_for_each_step_to_be_drawn`.
- Other keyboards: `shortcuts::tests::a_letter_that_is_not_latin_counts_as_the_place_of_its_key`,
  `shortcuts::tests::a_latin_letter_or_a_sign_counts_wherever_its_key_is`,
  `shortcuts::tests::a_digit_or_sign_that_needs_shift_or_num_lock_counts_with_it`,
  `keyboard::tests::ctrl_and_0_on_the_number_pad_bring_the_normal_size_back`,
  `keyboard::tests::select_all_copy_and_paste_work_with_a_russian_keyboard`.
- Nothing is typed: `keyboard::tests::a_key_with_ctrl_cmd_or_alt_types_nothing_in_the_text`,
  `keyboard::tests::a_shortcut_types_nothing_into_a_field_of_the_find_bar`,
  `keyboard::tests::a_key_that_is_no_character_keeps_its_meaning_with_ctrl_or_cmd`,
  `keyboard::tests::which_keys_type_depends_on_the_system`,
  `shortcuts::tests::ctrl_and_alt_together_are_no_shortcut_on_windows`.
- Tab: `keyboard::tests::tab_types_a_tab_as_any_key_types_its_letter`,
  `keyboard::tests::tab_and_shift_tab_move_the_selected_lines_and_can_be_pressed_again`,
  `keyboard::tests::shift_tab_in_one_line_takes_a_level_from_that_line`,
  `keyboard::tests::tab_right_after_select_all_indents_all_lines`,
  `keyboard::tests::tab_does_nothing_to_the_text_when_it_is_not_for_the_text`,
  `keyboard::tests::tab_types_a_tab_while_a_question_is_shown`,
  `textops::tests::indenting_puts_a_tab_in_front_of_each_line_with_selected_text`,
  `textops::tests::unindenting_takes_one_level_from_the_start_of_each_line`,
  `textops::tests::unindenting_takes_back_indenting`,
  `textops::tests::unindenting_in_one_line_leaves_the_caret_and_the_selection_at_the_same_text`,
  `app::text_operations::tests::indenting_and_unindenting_keep_the_lines_selected_and_are_one_undo_step_each`,
  `app::text_operations::tests::unindenting_the_line_of_the_caret_is_one_undo_step`,
  `app::text_operations::tests::indenting_twice_is_two_steps_even_if_only_one_line_gets_a_tab`.
- No test: while an input method puts a word together, it gets Tab first, like every other key.
- Find bar: `find_bar::tests::pressing_ctrl_f_again_does_not_close_the_find_bar`,
  `find_bar::ui_tests::the_fields_of_the_find_bar_have_the_ids_that_the_shortcuts_focus`,
  `find_bar::ui_tests::each_find_field_has_its_own_id`,
  `find_bar::tests::opening_find_prefills_from_a_single_line_selection`.
- Undo and Redo in the find bar:
  `keyboard::tests::undo_and_redo_change_the_field_with_the_caret_and_nothing_else`,
  `keyboard::tests::the_undo_button_changes_the_document_while_the_caret_is_in_a_field`,
  `keyboard::tests::undo_in_a_field_puts_the_caret_behind_what_changed`,
  `keyboard::tests::an_undone_search_text_is_searched_for_like_a_typed_one`,
  `keyboard::tests::what_can_be_undone_in_a_field_starts_anew_when_the_bar_opens`,
  `keyboard::tests::undo_in_a_field_works_with_a_russian_keyboard`,
  `keyboard::tests::a_step_that_does_not_fit_the_field_does_nothing`.
- Escape and Quit: `tests::escape_closes_about_then_find_then_does_nothing`,
  `tests::closing_the_window_and_ctrl_q_go_through_the_check_for_unsaved_changes`.
- No test: F3 with the bar closed, and the second table, apart from the presses these tests use along the way.
- No test: Enter in the three fields of the find bar.
- No test: anything in the Mac column that differs from Cmd in place of Ctrl.
- Line breaks of what is copied: `clipboard_text::tests::copied_lines_end_as_windows_programs_expect_them`,
  in the right-click menu `context_menu::tests::context_cut_deletes_the_selection_while_copy_leaves_it`
  and by key `keyboard::tests::ctrl_c_and_ctrl_x_copy_the_line_breaks_of_the_system`. The last two
  expect `\r\n` only where they run on Windows. Nobody has pasted into a program on Windows.
- First contact: `evals/keyboard-shortcuts.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #222 | The shortcuts also work on a keyboard whose letters are not Latin, and a key pressed together with Ctrl, Cmd or, outside a Mac, Alt never types its character, whether or not it is a shortcut. On Windows, Ctrl and Alt together go on typing, because they are AltGr there | accepted |
| #225 | The same goes for the fields of the find bar, so zooming there no longer types the sign | accepted |
| #224 | With the caret in a field of the find bar, the shortcuts for Undo and Redo change that field and never the document, except [right after a replacement](find-and-replace.md#replacing). One step is the same there as in the text | accepted |
| #224 | What can be undone in a field of the find bar starts anew each time the bar opens | accepted |
| #224 | Every shortcut acts on what was typed before it, even while the app is busy. Until now, a letter typed right after Ctrl+Z could be taken back in place of the change before it | accepted |
| #311 | After a double-click, Shift and an arrow key change the selection by one letter, from the end of the word. Shift and Ctrl with an arrow key go by whole words | accepted |
| #223 | Tab types a tab character; with several lines selected Tab indents them and Shift+Tab takes one level away, as in Notepad++ | accepted |
| #223 | Shift+Tab with nothing selected, or with a selection within one line, takes one level away from the caret's line | accepted |
| #432 | What is typed right after a shortcut or a click goes to where the cursor is after it, even while the app is busy | accepted |
| #335 | On a busy computer, a quick drag starts at the letter on which the button was pressed, and a click counts on what was under the pointer when it was made | accepted |
| #527 | A letter typed right after scrolling brings the caret back into view, even while the app is busy | accepted |
| #526 | What is typed after a double-click on `Find` goes into the text, even if the app was busy at the double-click | accepted |
| #367 | A digit or a sign that a key types only with Shift counts in a shortcut while Shift is held, such as the `0` for Ctrl+`0` on a French keyboard. The `0` of the number pad counts with Num Lock on | accepted |
| #525 | `Paste` in the right-click menu reads the clipboard at once, as Ctrl+V does, so what is typed right after it comes after the pasted text | accepted |
| #260 | One part of the issue: the table of the shortcuts, and what turns a key press into a message, are in a file of their own, `crates/iced/src/shortcuts.rs`, not in `main.rs`. No key does anything else than before. The other parts of the issue are changes of their own | accepted |
| #248 | Ctrl+W (Cmd+W on a Mac) closes the active tab as its `×` does, so it asks first if there are unsaved changes. Ctrl+Tab goes to the next tab and Ctrl+Shift+Tab to the previous one, also on a Mac. Both go through all tabs, also those behind `▾ N more`, and from the last to the first and back | accepted |
| #358 | On Windows, Copy and Cut put `\r\n` on the clipboard for each line break, by key and in the right-click menu, whatever line ending the file has. Older programs then show the lines. Linux and macOS get `\n` as before | accepted |
