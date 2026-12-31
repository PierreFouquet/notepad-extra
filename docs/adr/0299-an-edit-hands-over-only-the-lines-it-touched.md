# ADR-0299: The editor keeps its own text and hands over only the lines that an edit touched

Status: accepted
Date: 2026-12-31
Issue: #161
Governs: crates/iced/src/buffers.rs, crates/iced/src/text_editor.rs, crates/iced/src/main.rs, crates/iced/src/saving.rs, crates/core/src/document.rs

## Context

The text exists twice: in the core's `Document`, which decides (ADR-0018), and in the buffer the
editor widget draws from. After each key press the core has to learn what changed. Until #161 the widget
handed over the whole text and the core compared it with its own (ADR-0028). At 20,000 lines that took
1 to 4 ms, and at 200,000 lines 15 to 40 ms, more than painting the window.

`docs/research/shared-text.md` compares three ways, with the measurements.

Not taken:

- One text for both. cosmic-text can only draw from its own list of lines, so we would need an editor of
  our own, and the search needs the text in one piece. It would save 13 MB at 200,000 lines.
- To report the action, such as "Backspace here". The core would have to know every rule of cosmic-text,
  and one rule that differs would save a wrong text.

## Decision

The core and the editor each keep their own text.

After an edit, the widget hands over the lines that the edit can have touched, with one more line on each
side, as they were and as they are now. The core compares these and makes the change in its own text. Text
with a `\r` goes the same way. Only the editor knows its lines there (ADR-0027), so their place in the text
comes from its own list of them.

A difference between the two texts must not stay unnoticed. Tests and debug builds compare them after
every edit. The app compares the number of lines after every edit, unless the text holds a `\r`, and the
whole texts before every save. If they differ, the core takes the editor's text, because that is what the
user sees.

This takes the place of ADR-0028.

## Consequences

- A key then costs time for the touched lines, and for moving the text behind them. In a trial on a busy
  computer that was 0.23 ms instead of 3.7 ms at 20,000 lines, and 3.4 ms instead of 41 ms at 200,000.
- The document is still held in memory twice, and the two can still disagree about what a line is when
  the text holds a `\r` (ADR-0027).
- The next key no longer repairs a difference by itself. That is why the checks are part of the decision.
- A save takes a little longer, because it reads the editor's text once. So does closing a tab or the app, where
  the texts are compared in the same way.
- A bracket without its partner still makes the core go through the whole text (ADR-0312), and so do some
  searches while the find bar is open (ADR-0305).
- Enter in a row of empty lines counts as an edit in that place now. Before, it counted as one behind the last of
  them, and an undo put the caret there.
- Changes that start in the core travel the other way as exact edits (ADR-0252).
- One text for both is worth another look if iced or cosmic-text can draw from a text that it does not
  own.
