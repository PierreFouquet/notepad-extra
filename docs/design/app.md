# How the app looks and behaves

Status: accepted
Issue: #157

New features follow this list. If something they need is on it, they use it as it is and need no
question. If it is not, the feature's spec proposes it with a picture, and nothing is built until the
maintainer accepts both. The new element is then added here, and the next feature reuses it.

If something in the app breaks this list, open an issue for it, unless one already covers it
(ADR-0121).

## Principles

1. **Visible and in words.** Common actions are on screen with a text label. A symbol on its own needs
   an explanation the user can bring up. Nothing is reachable only through a hidden menu or a
   shortcut.
2. **Familiar.** The app behaves like Windows Notepad and Notepad++ where people have habits: the same
   shortcuts, words and places. A new idea needs a reason, and that reason is an ADR.

## Layout

From top to bottom:

| Part | Holds |
| --- | --- |
| Toolbar | File and edit actions on the left, view settings on the right |
| Controls bar | Editor font, interface font, language |
| Tabs | One per file. The active tab has the editor's colour, so the two look like one piece |
| Question bars | Only while the app needs an answer |
| Find bar | On the right, only while it is open |
| Editor | All the space that is left |
| Status bar | Position and counts on the left, language, line ending and encoding on the right |

- A bar that is too narrow for its contents wraps onto another row. Nothing is cut off, and nothing
  wraps while it would still fit.
- Tabs that do not fit go into the `▾ N more` menu. The active tab always stays in view.

## Colours

The values are in `crates/iced/src/theme.rs`, once per theme. Code uses the name, never a value of its
own. Everything is checked in both themes.

| Name | Used for |
| --- | --- |
| `accent`, `accent_hover`, `accent_fg` | What is switched on, active or focused, and the main button of a question; the text on it |
| `danger` | Only a button that can lose something, closing a tab, and a bracket without a partner. The text on such a button is `accent_fg` too |
| `app_bg`, `text`, `text_muted` | The editor's background; normal text; secondary text, such as the line numbers, and placeholders |
| `selection` | The background of selected text, in the editor and in text fields. A match of the search is selected text too. In the editor, a selected line break shows as a narrow block at the end of its line |
| `toolbar_bg`, `toolbar_border`, `divider` | Toolbar and controls bar; the line under them; the line between button groups |
| `btn_bg`, `btn_border`, `btn_hover`, `btn_active` | Solid buttons: normal, outline, pointed at, pressed. Dropdowns use the first two, and an `accent` outline while they are pointed at or open |
| `tabs_bg`, `tab_fg`, `tab_active_bg`, `tab_active_fg`, `tab_border` | Tabs. `tab_active_bg` always equals `app_bg` |
| `status_bg`, `status_fg`, `pill_bg` | Status bar; the background of a pill |
| `popup_bg`, `popup_border` | Cards and dropdown menus. `popup_border` is also the outline of a text field |
| `input_bg` | Text fields |
| `overlay` | The dimming behind a panel that covers the window |

- Text has a contrast of at least 4.5 to 1 against what is behind it, in both themes and in every
  state, including button text and selected text. Text of 22 px and up needs 3 to 1.
- Highlighted code has the colours of its own theme, with a few faint ones made stronger (ADR-0284).
  While it is selected it still needs 3 to 1. On the box behind a bracket it may have less (ADR-0289).
- Colour is never the only sign. Whatever it says is also said by a word, a filled shape or a
  position. Each bracket of a pair has a faint box in `accent` behind it, and a bracket without a partner
  has one in `danger`. Only their colours differ, so the second also has a solid line in `danger` under
  it. It keeps both wherever the caret is, and the line can be seen on a selection too. The line is a
  seventh of the size of the text thick, and at least 2 px. In Plain Text no bracket is marked, and in
  Markdown no list number such as `1)` (ADR-0289).

## Text sizes and spacing

| What | Size |
| --- | --- |
| Buttons, labels, tabs, status bar | 16 px |
| Dropdowns and their menus | 14 px |
| Pills | 11 px |
| The heading of a panel | 20 px |
| The message over the whole window | 22 px |
| The editor | The user's choice, 6 to 96 pt |

- All text except the editor's uses the interface font the user picked.
- Gaps are 2, 4, 6, 8 or 16 px: 6 between controls in a bar, 8 between the parts of a question, 16
  between readouts.
- Corners are 6 px on controls and 10 px on cards. Tabs are square, and so are the cells of a joined
  group where they touch each other.
- Bars, cards and menus have no soft shadow, because the software renderer smears it. A thin border
  sets them apart.

### Padding

Padding is the space between the edge of a part and what is inside it. These are the values of today:

| Part | Above and below | Left and right |
| --- | --- | --- |
| Buttons, dropdowns, tabs | 5 px | 10 px |
| The button `▾ N more` | 6 px | 10 px |
| Zoom buttons, inside an outline of 1 px | 4 px | 9 px |
| Text fields | 5 px | 5 px |
| The editor | 5 px | 5 px |
| Pills | 1 px | 9 px |
| Toolbar | 6 px | 8 px |
| Controls bar | 4 px | 8 px |
| Status bar | 4 px | 12 px |
| Questions, find bar | 10 px | 10 px |
| The right-click menu | 4 px | 4 px |
| The list of further tabs | 6 px | 6 px |
| About | 16 px | 16 px |
| The message over the whole window | 16 px | 28 px |

The find bar stands 8 px from the sides of the window, and the list of further tabs 4 px below the tabs
and 8 px from the right side.

## Elements

Each is a function in `theme.rs`. Styles are written there and nowhere else.

| Element | Code | Use it for |
| --- | --- | --- |
| Solid button | `btn` | A frequent action, such as New, Open or Next |
| Plain button | `ghost` | A less frequent action, an entry in a menu, Cancel, a link |
| Main button | `accent` | The recommended answer to a question. One per question |
| Red button | `danger` | An answer that loses something |
| Switch | `toggle` | Something that is on or off. It looks like a main button while on |
| Joined buttons | `segment`, `segment_group` | A few steps of one setting, such as zoom |
| Dropdown | `picker`, `picker_menu` | Choosing one of many. Also a list of actions, if its label says so. If the list has `Auto-detect`, `(detected)` stands behind the value until the user chooses one, as in `Rust (detected)`. The entries of the list do not have it |
| Text field | `input` | Typing. The outline turns `accent` while it is focused |
| Editor | `editor` | The text of the active file, with its line numbers |
| Tab | `tab_top`, `tab_body`, `tab_label`, `tab_close` | An open file, and nothing else |
| Window | `window` | What lies behind everything else |
| Message over the window | `drop_message` | Saying what happens if the files that are dragged over it are dropped |
| Card | `card` | Everything that floats or asks: find, questions, menus, About |
| Bar | `bar`, `status_bar` | A full-width strip, or a thin dividing line |
| Pill | `pill` | A short state that cannot be clicked |

### Accepted elements that are not built yet

These are part of the list once they are built.

- **Hover text** (#246): a short text in a card that appears below a button that shows only a symbol,
  while the pointer rests on it. It says in words what the button does, with its shortcut if it has one.
- **Switch with three places** (#472): one rounded outline with three pictures side by side, for one
  setting with three values. A filled round knob in `accent` lies behind the one that is on, so that
  its shape says so and not only its colour. Each place has its name as hover text.

## Questions and messages

- A question appears in the window, as a card under the tabs. Only the system's own file pickers open
  a separate window.
- It says what happened and names the file in curly quotes. Each answer says what it does.
- A file name keeps its direction to itself, in a sentence and in a tab, so an Arabic or Hebrew name
  turns nothing around it.
- The answers are in this order: the recommended one first, as the main button; then the one that
  loses something, in red; then the others, plain, with Cancel last.
- The window shows one question at a time. What the user has just asked for comes first, and a question
  that comes up by itself waits (ADR-0275).
- Nothing in it can be pressed until it has been on the screen for half a second, so that a double click
  does not answer it. It looks the same all the time (ADR-0273).
- Escape means Cancel.
- Elsewhere, Escape closes the topmost thing that is open: a menu, a panel, the find bar.
- An error takes the place of the status bar and stays until it is dismissed or the user goes on
  typing. It names the file and says what to do.

## Words

[How we write](../writing.md) applies here too.

- Sentence case: only the first word has a capital, plus names. `Save as`, `Select all`,
  `Remove duplicate lines`.
- Buttons start with a verb, or are the name of what they open or switch.
- The same action has the same words everywhere.
- A button has no trailing dots. A dropdown that runs an action instead of holding a value ends in
  `…`, such as `Reopen as…`.
- Words are written out. `Text operations…`, not `Text ops…`.
- The four letter-case operations show their own effect: `UPPERCASE`, `lowercase`, `Title Case`,
  `tOGGLE cASE`.
- Texts are whole sentences, not glued from pieces, so that they can be translated (#56).

| Say | Not |
| --- | --- |
| Save as | Save As, Save As… |
| Don't save, Don't save any | Discard, Discard all |
| Replace all | All |
| file | document, buffer |
| unsaved edits | unsaved changes |

## Keyboard

- Every action works from the keyboard. Cmd takes the place of Ctrl on a Mac.
- A shortcut is the one Notepad or Notepad++ uses.
- A shortcut works wherever the focus is, and never types its letter into the text.
- A shortcut is a second way to do something that is also on screen, never the only way.
