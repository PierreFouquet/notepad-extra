# Vendored widget: `src/text_editor.rs`

`src/text_editor.rs` is a changed copy (a fork) of iced's `text_editor` widget. The app needs things
that iced's own widget does not have and gives no access to. This file says where the copy came
from, what was changed in it and why, and how to move it to a newer iced.

## Where it came from

- **Widget:** `text_editor` from the crate `iced_widget`, which iced offers as
  `iced::widget::text_editor`.
- **Vendored from:** iced **0.14**. The copy was first taken from `iced_widget` 0.14.0, and the
  workspace now uses 0.14.2. `iced_core` and `iced_graphics` are pinned to `=0.14.0` in
  `Cargo.toml`, so that the copy uses the same types as iced itself.
- **Licence:** MIT, and the copy keeps it. The licence asks that its text and the copyright notice
  stay with the code (#77), so they are at the top of `src/text_editor.rs`. The list of everything we
  have taken over from others is in `THIRD-PARTY.md`, in the root of the repository.

The widget lays out its text with cosmic-text. That crate is a patched copy too, with
fixes that are in no release yet (ADR-0263): see
[`vendor/cosmic-text/VENDORED.md`](../../vendor/cosmic-text/VENDORED.md).

## Why we need a copy

iced 0.14's own `text_editor` lacks the following, and none of it can be added from outside the
widget. ADR-0068 has the decision and what it costs.

1. **A scrollbar, and a way to ask how far the text is scrolled (#34).**
2. **Line numbers, a band on the caret's line and highlighted brackets (#41).** They have to be
   measured and drawn inside the widget's `layout` and `draw`.
3. **A selection that stays visible without focus (#33).**

Syntax highlighting (#32) needs no change. It uses iced's own `highlight_with`.

## What was changed

Our changes are marked in the source with a comment that holds the number of the issue and nothing
else:

```rust
// NOTEPAD-EXTRA(#NN)
```

`rg 'NOTEPAD-EXTRA'` lists them. The table below says for each issue what was changed and why. Where
there was a choice, it names the ADR. An ordinary comment under a marker only says what breaks if
that line is changed.

`scripts/editor-marks.sh` compares the copy with iced's own file, from the `iced_widget` release
that `Cargo.lock` names, after `rustfmt` with our settings. Every block of lines that differs needs
a marker inside it, so put the marker directly above what you change. A marker beside the block,
with an unchanged line in between, does not count. Where lines of iced's are left out, the marker
goes where they were. CI runs the script.

A marker holds until the next one, or until the end of its block, so a change for another issue
inside a block gets a marker of its own, and where the first issue goes on after it, repeat that
one. The script asks for only one marker in each block, so it does not see if one of these is
missing.

Tests in `text_editor.rs` fail if a marker looks any different, if an important change or an issue
loses its marker, or if a marker's issue has no row here.

| Area | Issue | What is changed, where and why |
| --- | --- | --- |
| Two methods left out | #25 | iced's methods `highlight()` and `class()` are compiled only with the private cfgs `notepad_extra_upstream_highlighter` and `notepad_extra_upstream_advanced`, which nothing ever sets. iced uses its Cargo features `highlighter` and `advanced` there. Both names are declared in `Cargo.toml`, under `[lints.rust] check-cfg`. We need neither method, because we highlight with our own `SyntectHighlighter` and style with the `style` closure, and `iced_highlighter` is not linked. Why private cfgs: ADR-0069. |
| Selection visible without focus | #33 | `draw` paints a `Selection::Range` with or without focus. iced draws the selection only inside `if let Some(focus)`, so every match of a search vanished as soon as the find field had the focus. The caret is still drawn only with focus, and only in the visible half of its blinking. |
| Scrollbars, scroll position, scrolling sideways | #34 | **Scroll position:** `trait ScrollOffset`, with its `impl` for `iced_graphics::text::Editor`, reads it from the cosmic-text buffer, because iced's trait `text::editor::Editor` does not offer it. The `Widget` impl and the `From` impl for `Element` therefore ask for `Renderer::Editor: ScrollOffset`. **Scrollbars:** `struct BarGeometry`, `fn horizontal_bar`, `fn vertical_bar` and `enum ThumbDrag`. Both bars are drawn near the end of `draw`. `update` handles the dragging of a thumb before the editor sees the event. `mouse_interaction` shows a hand over a thumb. iced draws no scrollbars, so nothing showed that a document goes on. **Scrolling sideways** (ADR-0175): the `State` fields `horizontal_offset` and `thumb_drag`. Without wrapping, `layout` gives the editor the width of its text. What is drawn and clicked is shifted by as much of `horizontal_offset` as the lines on screen need (#228). How the view follows the caret is in the row of #229. |
| Line numbers, the caret's line, matching brackets | #41 | iced has none of the three. New are `struct BracketHighlight`; `fn inset_left` and `fn faint`; the fields `line_numbers`, `active_line` and `bracket`, which `highlight_with` passes on; the builder methods `line_numbers()`, `active_line()` and `bracket_match()`, and the private `gutter_width()`; `ScrollOffset::visible_line_tops` and `ScrollOffset::glyph_bounds`. `draw` paints the caret's line and the brackets behind the text, and the line numbers last. The strip with the line numbers takes its width from the text. `layout` leaves it out of the width for the lines, and everything else goes by `EditorGeometry` (#228). |
| Maths in the core | #79 | `use notepad_core::geometry`: the width of the line numbers, the limit in `fn inset_left`, and the size and place of the thumb in `horizontal_bar` and `vertical_bar` (`geometry::scroll_thumb`) come from the core, where the coverage gate applies. So does the way back from a dragged thumb to the scroll position (`geometry::scroll_offset`). The widget only turns them into a `Rectangle`. Why: ADR-0070. |
| Speed in large documents | #126 | **`Content::text()`** borrows the editor once, works out the exact size and allocates once. iced's version uses `lines()` and `line()`, which must return a copy of each line, because the borrow of the `RefCell` cannot leave the method. With 200,000 lines that was 200,000 short-lived `String`s and as many borrows on every keystroke. **Scrollbars:** `struct VerticalExtent` and `ScrollOffset::vertical_extent` give the height of the text and the scroll position together, in O(1) without wrapping and in one pass over the lines with it. `scroll_top()` and `content_height()` only pass one of the two on (ADR-0176). `draw` calls it once per frame. `update` calls it only for a press over the widget and for movements while a thumb is held, `mouse_interaction` only while the pointer is over the widget. **Width without wrapping:** in `layout` the width only grows, because with each new width cosmic-text lays out every line again. `ScrollOffset::visible_runs_include_rtl` finds the one case in which the width is taken back (ADR-0071). |
| `move_to` without a selection | #137 | `Content::move_to` without a selection first drops the one the editor has. iced's version only moves the caret and keeps the other end of the selection. After an undo, redo or replace (ADR-0252) and after go-to-line, something was then selected that nobody had selected, and the next paste replaced it. The editor has no call for dropping a selection, so `Action::Move(Motion::Left)` does it. |
| Positions in text with a `\r` | #153 | `Content::offset_of` and `Content::position_of` convert between byte offsets in `text()` and cursor positions by walking the lines the editor really has. The shell uses them for text holding a `\r`. cosmic-text breaks lines there too, and where depends on the earlier edits, so the core's index of lines, which knows only `\n`, cannot place a cursor (ADR-0027). The free `fn separator` holds iced's rule for what follows a line. `text()`, both conversions and `Content::line_starts` (#658) use it, so that the offsets fit the text the core holds. |
| Where the selection starts and ends | #220 | `Content::selection_bounds` says it, whether single characters or whole lines are selected. `Content::cursor` gives only the caret and the other end, and after a triple-click both are the clicked place, so the shell took the selection for an empty one. The editor knows better, but `iced_graphics` offers only the selected text and the rectangles to draw. `perform` and `move_to` therefore note whether whole lines are selected, in the field `selects_lines`. |
| One place that knows where everything is | #228 | `struct EditorGeometry` and `fn geometry` say where the line numbers, the text and the horizontal scrollbar are, and from which point the editor counts its positions (`text_origin`, with the scrolling sideways taken off). `draw`, `update`, `follow_caret`, `mouse_interaction`, `input_method` and `Update::from_event` go by it, because if two of them disagree, a click lands on the wrong character. `input_method` gets `text_origin` in place of iced's `layout`, and `from_event` in place of `padding`. The vertical scrollbar is worked out apart, in `fn vertical_bar`, because with wrapping that takes a pass over all lines (#126). |
| The view follows the caret sideways | #229 | iced leaves this to cosmic-text, which does not do it here, because it gets the full width of the text (ADR-0175). `fn follow_caret`, which the `RedrawRequested` arm of `update` calls, compares the caret with the one in the `State` field `last_caret`. If it is another, the view goes to it. Of a new selection it shows both ends, or the caret and as much of the rest as fits. The arms for a click and a drag empty the field, so that the text does not move under the pointer. `fn geometry` leaves `CARET_MARGIN` free behind a line that does not fit. Without that, the caret at its end would be outside the text area. `ScrollOffset::visible_width` says how wide the lines on screen are. iced's `min_bounds()` would not do: it leaves out the caret behind a line that just fits, and with wrapping on it counts the space that cosmic-text lets hang over the edge at the end of a full row. With wrapping on, `follow_caret` also asks it about the caret's row alone: if that row fits, the text goes back to its start. Otherwise it would move while you type as soon as a wider word is on screen, and stay cut off on the left after the caret was in such a word. |
| A key shows the caret, whether it moves or not | #284 | `Content::show_caret` asks the next frame to show the caret or the selection. The widget calls it for every key press that sends an `Action::Move`, `Select` or `Edit`, and the shell when a command selects something. Without it, cosmic-text goes up or down to the caret only after it has moved, and `follow_caret` does the same sideways (#229). So Ctrl+Home at the start of the text and Delete (#365) left the view where it was. cosmic-text has no call for this. `layout` therefore counts the rows to the caret (`ScrollOffset::rows_to_caret`) and scrolls by as many. But a line that is not laid out counts as one row, and a new theme, language or font takes the layout from every line that is not on screen. So it does this twice: the first time brings the caret's line on screen, where it is laid out, and the second time its row. Laying out the lines on the way could take many seconds. Our copy of cosmic-text skips them, but only on a way longer than the view is high (`vendor/cosmic-text/VENDORED.md`). Therefore the way up starts one view further down, and the way down goes one view too far and then back up. Do not move the caret away and back instead. iced's `move_to` forgets on which of two rows the caret is, and cosmic-text then takes one at the start of a wrapped row to be at the start of the paragraph. |
| The bottom scrollbar beside the text | #285 | `fn horizontal_bar` puts the bar into the padding at the bottom, as `vertical_bar` does on the right, and no longer over the last row of the text. It still covers the lowest 2 px of the text area, where the row has only the gap to the next one. Taking the bar's height off the text instead would lay out the whole document again each time the bar comes or goes. |
| A click on a line number | #318 | Before `Update::from_event`, `update` sets `horizontal_offset` to 0 if the left button goes down to the left of the text and line numbers are on. The click then counts from the start of the row, and the view goes there. Otherwise it would count from where the text is drawn (#228), and the caret would go to the first column on screen. It happens before the click is sent, so a small movement of the hand right after it selects nothing. |
| A double-click selects one word | #307 | `Content::perform` answers `Action::SelectWord` itself. It selects the text of the word under the caret, with the caret at its end (`notepad_core::text::word_at`). cosmic-text goes from the last word that starts before the caret to the first that ends after it. A click on the left half of a first letter puts the caret before that letter, so the word before it was selected too. cosmic-text 0.19 still has this rule. It also goes on by whole words until nothing is selected any more, so Shift with an arrow key seemed to do nothing at first (#311). Where no word is, the same text is selected as by cosmic-text. |
| A double-click on an empty line | #322 | `Content::perform` leaves out `Action::SelectWord` and `Action::SelectLine` on an empty line. cosmic-text keeps an empty selection there, for which `Content::selection()` gives an empty text and not `None`. Ctrl+C then emptied the clipboard, and the next Backspace only dropped the selection. |
| Line numbers stay inside the editor | #283 | `draw` puts the line numbers and the thin line beside them into a layer of the size of their strip (`start_layer`), and gives `fill_text` the whole row as the clip rectangle. iced's software renderer does not cut off a text at that rectangle. To decide whether to cut a text off at the edge of the layer, it only checks whether the rectangle reaches beyond the layer. With the strip as the clip rectangle, as before, that was never so, and the number of a row that is only partly visible was drawn over the status bar or the tabs. `docs/native-rendering.md` has the details. |
| Selected line breaks can be seen | #374 | `ScrollOffset::selected_line_breaks` gives a block for each selected line break on screen, at the end of the last row of its line, and `draw` paints it like the rest of the selection. iced leaves out every row of which no character is selected, so a selected empty line looked as if it were not selected. The block is 0.6 of the text size wide, the same estimate as for a digit in the line numbers. |
| The text stays inside the editor | #411 | `draw` gives `fill_editor` a clip rectangle that is a hundredth of a pixel less high than the text area. iced's software renderer cuts off the text only if the editor is larger than that rectangle. With wrapping on, both had the same size, and so they had without it as long as every line fitted. A row that is only partly visible was then drawn on over the status bar or the tabs. The hair is taken off the height and not off the width, because the letters at the right edge must stay whole. At the left edge a letter can reach a little over it, so there the rectangle begins a pixel before the text area, but only while the text is not scrolled sideways. `docs/native-rendering.md` has the details. |
| Room for a number in a wide font | #427 | `draw` gives the text of a line number twice the width that it should need. The strip is made for digits 0.6 em wide. In DejaVu Sans they are 0.64, and iced breaks a text that is wider than its bounds, although `draw` asks for no wrapping. At 72 pt the last of five digits was then on a second row that nobody sees. Such a number now ends right at the text. Do not make the width infinite: iced would then take every number as changed in every frame and draw them all again with each blink of the caret. |
| A line under a bracket without a partner | #251 | The colour of its box was the only sign, so `draw` paints a solid line in the theme's colour for danger along the bottom of that box. Like the box, it is cut off at the edge of the text area. A theme without a palette gets a red. The entry for #658 says which brackets get it. |
| A bracket without a partner keeps its box and its line | #658 | Both were drawn only beside the caret (ADR-0289). `bracket` now holds only a pair, and the app hands over all brackets without a partner, with the builder method `lone_brackets()` and `struct LoneBrackets`: their byte offsets, and where each line of the editor starts. The new field is passed on by `highlight_with`. `ScrollOffset::lone_brackets` finds those on screen, and goes through the glyphs of a row once and only if its line has one. `draw` paints the boxes behind the text, together with those of the pair. Those without a partner lie on the plain background, so that the band of the caret's line does not show through. The red lines come after the selection, which has a solid colour and would cover them, and before the caret, or iced would draw them all again with each blink. `draw` also puts the whole editor into a layer of its own (`start_layer`), because the caret in the find bar comes before the editor and would have the same effect. `Content::line_starts` gives the starts of the lines in text with a `\r`, where the core has others. |
| How strong the boxes behind brackets are | #666 | `BRACKET_BOX` is the strength of their colour, for a pair and for a bracket without a partner, in a theme with a palette. It was 0.30, which made a bracket in a comment hard to read (ADR-0289). The test for contrast in `theme.rs` uses the value too, so it is `pub`. |
| List numbers in Markdown | #667 | In Markdown, the `)` in `1) milk` is no mistake (ADR-0289). `LoneBrackets` has a field `spare_list_numbers` for it, and `ScrollOffset::lone_brackets` then leaves out the first such bracket of a line if `notepad_core::is_list_number` says so. It asks once for each row on screen. |
| A thicker line under a bracket in a larger text | #668 | The line was always 2 px thick, so it was hard to see in a large text. In `draw` it is a seventh of the size of the text, in whole pixels and at least 2. |
| Colour of the line numbers | #239 | `Style` has a new field `line_number`, the colour in which `draw` paints all numbers but the one of the caret's line. Half-transparent text, as `fn faint` makes it, was too hard to read there. The app sets the colour in `theme::editor`. It is the same as for `placeholder`, but that field is for another text. |
| Where the caret is | #381 | `ScrollOffset::caret_or_selection` takes the place of iced's `selection()` in the whole widget. iced's panics when the caret is before the first character of its first row. That is so before a space or a tab that cosmic-text drops because the line wraps there, and in a line that runs from right to left and begins with a number, because the last digit comes first in the row. It also panics when the caret's line is not laid out, and a new theme, language or font does that to every line above the view. And in a line that runs from right to left it counts from the wrong edge (#310). Ours gives `None` for a caret in a line that is not on screen, and still asks iced for a selection and for a caret in a line that runs from left to right throughout. In any other line it finds the row by the characters in it, and `fn caret_x` finds the place in the row. That is where the next character begins, or at the start and the end of the line the edge of the row. cosmic-text's own `cursor_position` would not do: it puts the caret to the left of a number at the start of a Hebrew line, and has no place for it at the end of an English line whose last word is Hebrew. `visible_line_tops` returns an iterator, so that finding the caret needs no list. In a line that runs from right to left the caret moves with the right edge of the text when a wider line comes into view. The arms for the wheel and the vertical scrollbar set the `State` field `scrolled`, so that `follow_caret` does not take that for a move. As of 2026-12-26, iced's main branch (`1778a675`) returns `None` for a line that is not laid out, and still panics in the other two cases. |
| The licence at the top | #77 | iced's file has no licence text of its own, and its licence asks that the text stays with a copy (see above). |
| The copy's new place | #34 | It moved here with the scrollbars. The imports name `iced_core` instead of `crate::core`, the default `Theme` and `Renderer` are `iced`'s, and the note about the copy follows iced's own text at the top. Our own `fn text_editor()` takes the place of `iced::widget::text_editor`. iced's method `State::is_focused()` is left out, because nothing here calls it; the one of the trait `Focusable` is there. The field `key_binding` has an `#[allow(clippy::type_complexity)]`, because our clippy job would reject its type. |
| Our tests | #78 | The module `tests` at the end of the file. iced's file has none. |

## Moving to a newer iced

1. Raise `iced`, `iced_core` and `iced_graphics` in `Cargo.toml` together. Keep the last two pinned
   to the exact versions that iced uses, so that the copy shares iced's types.
2. Take the new `text_editor.rs` from the `iced_widget` release that belongs to it.
3. Make the changes of every row of the table again, with their `// NOTEPAD-EXTRA(#NN)` markers.
   Leave out what iced now does itself. For `highlight()` and `class()`, take the new code and
   replace only `#[cfg(feature = "highlighter")]` by `#[cfg(notepad_extra_upstream_highlighter)]`,
   and `#[cfg(feature = "advanced")]` by `#[cfg(notepad_extra_upstream_advanced)]`.
4. Correct the version under "Vendored from" above. Run `bash scripts/editor-marks.sh` and the
   widget's tests (`cargo test -p notepad-iced text_editor`), and check that the window opens
   (`packaging/smoke-linux.sh`, see `AGENTS.md` §6).
5. Look for a change that you forgot. The script cannot see one, because that place is then as in
   iced's file. So count the markers of each issue in the old copy and in the new one, and explain
   every number that went down:

   ```bash
   grep -oE 'NOTEPAD-EXTRA\(#[0-9]+\)$' crates/iced/src/text_editor.rs | sort | uniq -c
   ```

If iced can be made to offer something itself, such as the scroll position, that is better than a
change of ours. Once iced has it, delete our code for it and its marker (ADR-0068).
