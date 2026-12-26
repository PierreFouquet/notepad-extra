# Keyboard shortcuts

Status: accepted
Issue: #157, #39, #69, #97, #128

Every key and combination that does something in the app. On a Mac, Cmd takes the place of Ctrl
except where the tables say otherwise.

## Contract

### Everywhere in the window

These work wherever the cursor is: in the text, in the find bar, or nowhere at all.

| Action | Windows and Linux | Mac |
| --- | --- | --- |
| New tab | Ctrl+N | Cmd+N |
| Open | Ctrl+O | Cmd+O |
| Save | Ctrl+S | Cmd+S |
| Save As | Ctrl+Shift+S | Cmd+Shift+S |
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

- Caps Lock makes no difference. Shift matters only for S, Z and F3.
- A shortcut in this table never types its letter into the text.
- Find, Replace and Go to line open the same bar, each with its own field ready for typing. Pressing
  one again never closes the bar.
- Text selected on one line is put into the search field when the bar opens.
- F3 and Shift+F3 also work while the find bar is closed, with the last search text.
- Quit asks about unsaved changes first, like closing the window.
- Escape closes one thing at a time, About before the find bar. With neither open, you have to click
  into the text again before you can type (#221).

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
| New line | Enter | Enter |

- Shift with any key that moves the caret selects the text it moves over.
- With text selected, an arrow key goes to that end of the selection and selects nothing more.
  Backspace and Delete remove the selection, and typing or pasting replaces it.
- Copying and cutting do nothing when nothing is selected.
- Home and End mean the row on screen, so on a wrapped line they stop where the row does.
- Going left by words stops at the start of a word, going right at the end of one.
- Enter starts the new line at the left edge.
- Backspace and Delete remove one character, even with Ctrl held. If a symbol is made of several
  characters, such as a flag, Delete removes all of it and Backspace only the last part.

### In the find bar

- Enter in the search field goes to the next match, in the replacement field it replaces one match,
  and in the line field it goes to that line.
- Copy, cut, paste, select all, the arrow keys, Home and End work inside each field.

### Known problems

- #279: on a Mac, Ctrl+A, Ctrl+E, Ctrl+B, Ctrl+F and Ctrl+D do nothing in the text.
- #217: on a Mac, the system may take Cmd+Q and Cmd+H before the app sees them.
- #225: zooming with Ctrl+= or Ctrl+- while the cursor is in the find bar also types the sign.
- #223: Tab types nothing in the text, so a tab can only be pasted.
- #222: with a keyboard layout that is not Latin, such as Russian, the shortcuts of the
  first table do nothing. Copy, cut, paste and select all do work there.
- #222: combinations that mean nothing can type their character. Ctrl+1 types `1` and Alt+F
  types `f`.
- #311: after a double-click, Shift with an arrow key goes on by whole words, so the selection stays
  as it is until the caret reaches the end of the word.
- #322: after a double-click or a triple-click on an empty line, Ctrl+C and Ctrl+X empty the
  clipboard, and the first Backspace does nothing.
- #358: on Windows, copied text has no Windows line endings, so an older program may show it all on
  one line.
- #224: Undo and Redo change the document even while the user types in the find bar.
- #282: Ctrl+F does not select the old search text, so what is typed is added to it.
- #284: Ctrl+Home does not scroll to the top when the caret is already there.
- #443: in some lines with Hebrew or Arabic, Home does not reach the start of the row, or End not its
  end. Ctrl+Home, Ctrl+End and the arrow keys do.

## Out of scope

- Closing a tab with Ctrl+W and changing tabs with Ctrl+Tab (#248).
- Shortcuts for wrapping, line numbers, the theme, About, the fonts, the language and the text
  operations.
- Reaching buttons, dropdowns, tabs and questions with the keyboard (#82, #242).
- Shift+Insert, Ctrl+Insert and Shift+Delete for the clipboard, and deleting a whole word in the
  text (#249).
- Moving, copying or commenting out lines, and indenting several lines at once.
- Changing the shortcuts, and a list of them inside the app.

## Acceptance

- The first table: `tests::command_char_accelerators_map_to_their_intents`,
  `tests::shift_variants_select_the_secondary_intent`,
  `tests::zoom_accelerators_cover_both_glyphs_of_each_key`,
  `tests::f3_and_escape_fire_without_the_command_modifier`,
  `tests::accelerators_ignore_the_letter_case_of_the_key`,
  `tests::plain_keys_and_unbound_accelerators_are_left_alone`,
  `tests::on_event_routes_key_presses_and_falls_back_to_window_events`.
- No letter is typed:
  `tests::editor_key_binding_suppresses_accelerator_insertion_only_while_focused`.
- Find bar: `tests::open_find_is_idempotent`,
  `ui_tests::find_bar_inputs_carry_the_ids_the_accelerators_focus`,
  `ui_tests::each_find_field_has_its_own_id`,
  `tests::opening_find_prefills_from_a_single_line_selection`.
- Escape and Quit: `tests::escape_dismisses_about_then_find_then_is_inert`,
  `tests::close_request_and_ctrl_q_route_to_the_quit_guard`.
- No test: F3 with the bar closed, and the second table, apart from the presses these tests use along the way.
- No test: Enter in the three fields of the find bar.
- No test: anything in the Mac column that differs from Cmd in place of Ctrl.
- First contact: `evals/keyboard-shortcuts.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
