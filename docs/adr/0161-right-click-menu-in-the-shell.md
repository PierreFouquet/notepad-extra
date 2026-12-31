# ADR-0161: The right-click menu is drawn by the shell, not by the editor

Status: superseded by ADR-0302
Date: 2026-07-11
Issue: #97
Governs: crates/iced/src/main.rs, crates/iced/src/context_menu.rs

## Context

In the old version, the web view brought a right-click menu with it. iced's editor has none and
ignores the right button. Without one, you could not cut, copy or paste with the mouse alone. #97
asked for at least a minimal menu drawn by the shell.

## Decision

The shell notices the right click itself and shows a small card with Cut, Copy, Paste and Select all
at the pointer. The forked editor (ADR-0068) is not changed for it.

## Consequences

- There is one change fewer to carry over when iced is updated.
- iced tells the shell where the pointer is only through a message for every movement over the
  editor. That message has to cost nothing, so it causes neither a repaint (ADR-0072) nor new
  readouts (ADR-0162).
- Cut and Paste take the same way as typing, so they can be undone.
- The card can reach past the editor. Close to the right or the bottom edge of the window it opens to
  the other side of the pointer, so that it is not cut off (#230).
- Opening the menu with a real mouse is not tested. What each entry does is.
