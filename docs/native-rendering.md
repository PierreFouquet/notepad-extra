# Drawing in the shell

Read this before you change how something is drawn in `crates/iced`, above all in our copy of iced's
editor widget, `src/text_editor.rs`. Every rule here comes from a bug that took a long time to find.
What the app does is decided in `notepad-core`, and [`testing.md`](testing.md) says how that is tested.

## No graphics card

iced draws with `tiny-skia`, on the processor, and shows the result with `softbuffer` (ADR-0006). It is
built with `default-features = false` and only the features `tiny-skia`, `x11`, `wayland`,
`thread-pool` and `advanced`. Two things follow from that:

- Only the parts of the window that have changed are drawn again. Most of the traps below come from this.
- iced's `image` feature is off. The window icon is decoded with the `png` crate instead (`window_icon`
  in `main.rs`, ADR-0101). macOS ignores that icon and takes the one from the `.app` (#43).

## How the widget gets at the text's layout

`src/text_editor.rs` is a changed copy of iced's widget (ADR-0068). Our trait `ScrollOffset` reads what
iced does not offer from the cosmic-text buffer inside the editor:

| Method | Gives | Used for |
| --- | --- | --- |
| `vertical_extent` | the height of the whole text and how far it is scrolled, together | the vertical scrollbar |
| `scroll_top`, `content_height` | one of the two | tests |
| `line_height` | the height of a row | dragging the vertical scrollbar |
| `rows_to_caret` | how many rows the view has to go up or down to the caret | showing the caret after a key or a command (#284) |
| `coloured_lines` | the lines on screen, as iced's `highlight` counts them | colouring them and none below (#710) |
| `visible_line_tops` | each line on screen and where it starts | line numbers (#41), finding the caret (#381) |
| `glyph_bounds` | where a character is and how wide | the boxes behind a pair of brackets (#41), following a selection (#229) |
| `visible_width` | how much width the lines on screen need, or one row of them | how wide the text is laid out and painted without wrapping (#420), the bottom scrollbar, how far the text can be scrolled sideways, and whether the caret's row fits (#229) |
| `lone_brackets` | where the brackets without a partner are on screen, between a left and a right edge, but not list numbers in Markdown (#667) | the boxes behind them and the lines under them (#658) |
| `selected_line_breaks` | the block at the end of each line whose line break is selected | drawing the selection (#374) |
| `visible_runs_include_rtl` | whether right-to-left text is on screen | the editor's width without wrapping (ADR-0071) |
| `caret` | where the caret is, while nothing is selected | drawing it, the band on its line, following it, the popup of an input method (#381) |
| `selected_rows` | a rectangle for each selected row on screen | drawing the selection, the popup of an input method (#325) |

The scrollbars (#34), the line numbers, the band on the caret's line and the brackets (#41) are all
drawn in the widget's `draw`. `iced_core` and `iced_graphics` are pinned to the versions iced itself
uses, because the types would not match otherwise. Two of iced's methods, `highlight` and `class`, are
in the copy but never compiled (ADR-0069).

For syntax highlighting (#32), our highlighter in `highlight.rs` is passed to `highlight_with`, and
`highlighter` hands over the one of the tab (ADR-0301). Before each frame the widget lets it read on, so that
the colours after a jump become right (`ViewHighlighter::read_on`, ADR-0300), and those of long lines come
from their thread (ADR-0310). Those frames must not touch the editor. Whatever changes it, even in a way
that nobody sees, makes iced paint the whole text again. The languages come from `notepad-syntax`
(ADR-0063), which must stay free of oniguruma, a C library (ADR-0062). `scripts/no-c-code.sh` fails if it
comes back.

## What the core decides and what the widget draws

The core works out what to show, and the shell draws it (ADR-0004):

- **Brackets:** `Document::bracket_pair` finds the pair beside the caret, as byte offsets. The
  shell turns them into lines and columns after each message (`Readouts`) and hands them to the widget.
  The brackets without a partner can be many, so they stay byte offsets. The widget gets the document's
  list and where each line starts, and looks up the lines on screen when it draws (ADR-0289).
- **Line numbers and the caret's line:** these depend only on the layout, so the widget does them alone.
  The width of the strip comes from the core (`geometry::gutter_width`, ADR-0070).
- **Moving the caret:** find, replace and go-to-line send `Effect::RevealRange` with byte offsets. Use
  `Buffers` (`crates/iced/src/buffers.rs`), which knows where an offset is in the editor, and do not work
  out columns yourself. Text with a `\r` needs special care, and `Buffers` takes care of that (ADR-0027).

## Why something is not redrawn

iced compares each frame with the one before and draws only the rectangles that differ. If it gets such
a rectangle wrong, your drawing is right but does not show until the whole window is drawn again. A
drawing that is correct only after you resize the window has this problem.

1. **Do not use `Alignment::Right` with `fill_text`.** iced assumes that a text starts at its position
   and goes to the right. Text aligned to the right goes to the left, so iced redraws the wrong area.
   Work out the left edge yourself and use the default alignment. The line numbers do this, with 0.6 of
   the text size for each digit, the same estimate that `gutter_width` uses.

2. **Nothing outside the text area is redrawn after an edit.** What you draw inside it, such as the band
   and the brackets, is fine. The line numbers are outside it. Something similar left old strips on
   screen when the text was scrolled sideways (#34). The widget now gives the editor the full width of
   the text, so that iced redraws all of it.

3. **Do not use `buffer().layout_runs()` to find out where lines are.** It stops at the first line that
   has no layout yet. Walk through `buffer.lines` from `scroll.line` instead, and count
   `line.layout_opt().map_or(1, Vec::len)` rows for each line, as `scroll_top` does. You need
   `layout_runs()` only for the width of the rows on screen, as in `visible_width`, and for the exact
   place of a character, as in `glyph_bounds`. If it does not find the character, that character is off
   screen and there is nothing to draw.

4. **A text in one of iced's own widgets can change without being redrawn properly.** `pick_list`
   centres its text vertically, but iced redraws only from the middle down. So when the language was
   detected (#32), the top halves of the old letters stayed until the pointer moved over the dropdown.
   We cannot change iced's widget, so the shell redraws the whole window after every message except a
   resize. `Shell::update` counts up `repaint_nudge`, and `Shell::app_style` then changes the background
   colour by less than 1/255, which nobody sees (ADR-0072). Typing and scrolling on Wayland need this too.
   A change that sends no message, such as a button lighting up under the pointer, still depends on iced's
   rectangles.

5. **`fill_text` does not cut off a text at its clip rectangle.** iced redraws only what is inside that
   rectangle, but it draws the whole text, so the rest lands on what is next to it and can stay there
   (#283). What cuts it off is a layer, which is everything drawn between `start_layer(area)` and
   `end_layer()`, and only if the clip rectangle reaches beyond that area. So the line numbers are drawn
   in a layer of the size of their strip, and the clip rectangle of each is its whole row.

   Cutting off takes time. For each text that it cuts off, iced first fills a mask: a picture as large as
   the window that says which pixels may be drawn. When it draws the whole window, only the first and the
   last number need one. When it draws a part of it, so does each number that is only partly in that part.

   iced compares the rectangles of a layer by their place in a list. If one is missing, it draws all that
   come after it again. So a rectangle that comes and goes keeps its place: while the caret is hidden, it
   is drawn see-through (#420). iced's own text field leaves its caret out, so each field of the find bar
   is in a layer of its own. The editor has one too, so that nothing in the bars around it can move its
   rectangles. What those bars draw is therefore under it, even if it is drawn later.

   The text of the editor is cut off at the clip rectangle that `fill_editor` gets, but only if the
   editor is larger than that rectangle. That is not so when both have the size of the text area, although
   cosmic-text also lays out the rows that are only partly visible. So `draw` takes a hundredth of a pixel
   off the height of the rectangle (#411). This needs one mask for each redraw. The rectangle begins a
   pixel before the text area, or the first letters would be lighter at their left edge. Scrolled
   sideways it does not, because the letter before would then show there.

## Scrolling

- cosmic-text stores the scroll position as a line and the pixels within that line. If you use only the
  pixels, the scrollbar jumps back to the top at every new line. Add the height of all rows above
  `scroll.line`, as `scroll_top` does.
- `min_bounds().height` is not the height of the text. It counts only what is on screen. Use
  `content_height`.
- The editor scrolls up and down by whole lines (`Action::Scroll`), so dragging the scrollbar has to be
  turned into a number of lines.
- Scrolling sideways is ours. The renderer ignores the sideways position of cosmic-text, so each
  `Content` has its own `horizontal_offset` (ADR-0301). The view follows the caret only when the caret has moved, so that you can
  drag the scrollbar away from it (ADR-0175), or when a key or a command asks for it with
  `Content::show_caret` (#284). After a click or a drag it does not, or the text would move
  away under the pointer (#229).
- Do not draw or place a click by `horizontal_offset` itself. After a long line has gone out of sight, it
  can be more than the lines on screen need. The text is then drawn further to the right than it says.
  Use `text_origin` from `TextEditor::geometry` (#228).

## The strip with the line numbers

It is called `gutter` in the code, and takes its width from the left of the text. Everything that turns a
point on the screen into a place in the text must leave out the same width, or a click lands on the wrong
character:

- `layout` leaves it out of the width in which lines wrap. Otherwise the ends of wrapped lines are out of
  sight on the right.
- `TextEditor::geometry` leaves it out for drawing, clicks, dragging, the scrollbars, following the caret
  and the popup of an input method.

Both get the width from `TextEditor::gutter_width`.

## Colours inside the widget

`draw` works with any theme, so it knows only `theme.palette()`, not the `extended_palette()` of
`iced::Theme`. Take the colour of a matched or unmatched bracket from `success` and `danger` there, and
have another one ready for a theme without a palette. `theme.style(&self.class, status)` gives the
background, text, line numbers and selection. `faint(color, alpha)` makes a pale version of the text
colour, which fits light and dark themes. Do not use it for text, which would be too hard to read (#239).

## The light and the dark theme

The core holds the choice `Light`, `System` or `Dark` (#87). It is saved, and `System` is the default
(ADR-0349). The shell makes one `ThemeMode` of it (`Shell::mode`), with what the computer says for
`System`, and takes two things from that: the colours of the interface (`theme.rs`, ADR-0233), and the colours
for code. Those are InspiredGitHub in the light theme and Monokai Extended in the dark one, with a few
faint colours made stronger (ADR-0284).

With `System`, `Shell::theme` gives iced no theme. If it gave one, iced would set the window to light or
dark, and a Mac then no longer says when the system changes. `Shell::view` wraps the window in a
`themer` instead, so its widgets have our colours.

When the theme changes, the highlighter sees that its `Settings` are different, and the lines on screen get
their colours again. Before each frame the widget tells it with which line the view begins
(`ViewHighlighter::look_at`), so it does not start at the top (ADR-0300).

The button in the toolbar names the theme it switches to (ADR-0167). The built-in font has no 🌙, so the
button shows ☾.

## Panels instead of windows

Questions, the About panel, the find bar and the "drop to open" overlay are ordinary widgets inside the
window (ADR-0007). Only two things are windows of the system: the file dialogs (ADR-0008), and the error
dialog of an app that cannot start or has crashed (ADR-0075).

The column that holds everything must fill the window in both directions. Otherwise iced gives the editor
the width of the toolbar to wrap in, and long lines run out of the window (#34).

iced finds the state of a widget by its place among its neighbours. So whatever comes and goes needs a
place even while it is not shown: an empty `column` for the questions, an empty `Space` for the find
bar. Otherwise the editor moves up by one place and forgets that it has the keyboard (ADR-0332).

## Looking at a change without a display

The tests check what is there, not how it looks. To look at the app on a machine without a display:

```sh
Xvfb :99 -screen 0 1280x820x24 &
DISPLAY=:99 cargo run &
WID=$(DISPLAY=:99 xdotool search --name "Notepad Extra" | tail -1)
DISPLAY=:99 xdotool windowfocus "$WID"
DISPLAY=:99 xdotool type --window "$WID" 'fn main() {}'   # keys need --window
DISPLAY=:99 xdotool key --window "$WID" Return            # `type` sends no Enter
DISPLAY=:99 import -window root shot.png                  # a screenshot, with ImageMagick
```
