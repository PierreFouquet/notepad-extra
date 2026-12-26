# ADR-0237: A field of the find bar takes Undo and Redo for itself

Status: proposed
Date: 2026-12-26
Issue: #224
Governs: crates/iced/src/keyboard.rs, crates/iced/src/main.rs

## Context

One listener for the whole window carries out every shortcut, whoever has the keyboard (ADR-0160). For
Undo and Redo that is wrong: with the caret in the search field, Ctrl+Z changed the document. The
listener cannot know better, because iced does not tell it who has the keyboard. And iced's text field
has no undo of its own.

The widget around the whole window (ADR-0226) could tell the shell each time the keyboard goes
somewhere else, and the shell could then decide what Undo means. But that is one more message for every
such change, and one more thing that can be out of date.

## Decision

Before anything else gets a key press with Ctrl, Cmd or Alt, the widget around the window looks who has
the keyboard, and asks the shell whether the key means something else there. In a field of the find bar
that is so for Undo and Redo. The widget then sends the message for that field and marks the key press
as used, and the listener leaves a used Undo or Redo alone. The keys are still only in the one table.

Each field keeps its steps in the same `History` as a document. So one step is what it is in the text
(ADR-0024), and there are at most 500 (ADR-0124). They start anew each time the bar opens.

## Consequences

- This is an exception to ADR-0160: two places carry out Undo and Redo, but never both for the same key
  press. The buttons on the toolbar are not concerned and always change the document.
- Whatever changes a field while the bar is open has to go through its history. A step says where in
  the text it was made, and does not fit another text.
- A new text field that should have its own Undo has to be in `FindField`. Otherwise Ctrl+Z changes the
  document while the caret is in it.
- Behind the About panel, Undo in a field does nothing, like typing. The other shortcuts still work
  there (#226).
- Each key press with Ctrl, Cmd or Alt now costs one walk through the widgets on screen. Typing still
  costs none.
