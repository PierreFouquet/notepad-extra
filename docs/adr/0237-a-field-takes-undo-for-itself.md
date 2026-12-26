# ADR-0237: A field of the find bar takes Undo and Redo for itself

Status: proposed
Date: 2026-12-26
Issue: #224
Governs: crates/iced/src/keyboard.rs, crates/iced/src/main.rs

## Context

One listener for the whole window carries out every shortcut, whoever has the keyboard (ADR-0160). For
Undo and Redo that is wrong: with the caret in the search field, Ctrl+Z changed the document. The
listener only hears of the key press and not of who has the keyboard, and iced's text field has no
undo of its own.

There is a shorter way that needs no exception to ADR-0160. On Ctrl+Z the shell can ask iced who has
the keyboard, and undo there when the answer comes. But the answer comes later, and other shortcuts
overtake it when the app is busy. We built it and pasted 20,000 lines, then pressed Ctrl+Z and Ctrl+S
0.2 seconds apart, without waiting for the app. The file was saved with the pasted lines in it, five times
out of five, and only then were they taken back. With the way below that never happened. Asking also
draws the window once more for each undo.

The widget around the whole window (ADR-0226) could also tell the shell each time the keyboard goes
somewhere else. But that is one more message for every such change, and one more thing that can be out
of date.

## Decision

Before anything else gets a key press with Ctrl, Cmd or Alt, the widget around the window looks who has
the keyboard, and asks the shell whether the key means something else there. In a field of the find bar
that is so for Undo and Redo. The widget then sends the message for that field and marks the key press
as used, and the listener leaves a used Undo or Redo alone. The keys are still only in the one table.

Each field keeps its steps in the same `History` as a document. So one step is what it is in the text
(ADR-0024), and there are at most 500 (ADR-0124). They start anew each time the bar opens. The shell
keeps them and not the core, because the text of the line field is in the shell too. In the core only
two of the three fields would find their place.

## Consequences

- This is an exception to ADR-0160: two places carry out Undo and Redo, but never both for the same key
  press. The buttons on the toolbar always change the document.
- After a replacement the caret is still in the field, so Ctrl+Z takes back what was typed there and
  not the replacement. The `Undo` button takes that back, or Ctrl+Z after Escape.
- Whatever changes a field while the bar is open has to go through its history. A step that does not
  fit the text in the field does nothing.
- A new text field that should have its own Undo has to be in `FindField`. Otherwise Ctrl+Z changes the
  document while the caret is in it.
- Behind the About panel, Undo in a field does nothing, like typing. The other shortcuts still work
  there (#226).
- Each key press with Ctrl, Cmd or Alt now costs one walk through the widgets on screen. Typing still
  costs none.
