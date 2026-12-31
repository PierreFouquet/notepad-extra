# ADR-0302: The editor says where it was right-clicked, and the shell draws the menu

Status: accepted
Date: 2026-12-31
Issue: #97, #670
Governs: crates/iced/src/text_editor.rs, crates/iced/src/main.rs, crates/iced/src/context_menu.rs

## Context

iced's editor ignores the right button, so the shell noticed the click itself (ADR-0161). iced's
widget for that does not say where the click was. The shell therefore got a message for every movement
of the pointer over the text. We thought that this cost nothing, because the shell did nothing with
it. But after any message iced builds the window again and asks for a frame, and it then took the text
for changed and painted all of it: 35 ms for each movement at 1920 × 1080.

Not taken:

- To make iced see that the text has not changed. The window would still be built again for each
  movement, and on a Mac it would still be painted.
- To add the place in the widget that hands out the keyboard, which follows the pointer anyway. It
  knows places in the window, but not where the editor is, so two parts would have to know that.
- A widget of our own around the editor. It would do nothing but pass everything else on.

## Decision

Our copy of the editor (ADR-0068) sends a message when it is right-clicked, with the place counted from
its top left corner. Nothing is sent while the pointer only moves. The shell still draws the menu, a
small card with Cut, Copy, Paste, and Select All.

This takes the place of ADR-0161.

## Consequences

- Moving the pointer over the text costs neither a message nor a frame.
- There is one change more to carry over when iced is updated. If iced's editor or its `mouse_area`
  ever tells where a right click was, ours can go.
- Cut and Paste take the same way as typing, so they can be undone.
- The card can reach past the editor. Close to the right or the bottom edge of the window it opens to
  the other side of the pointer, so that it is not cut off (#230).
