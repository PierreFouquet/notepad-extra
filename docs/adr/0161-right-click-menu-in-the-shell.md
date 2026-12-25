# ADR-0161: The right-click menu is drawn by the shell, not by the editor

Status: accepted
Date: 2026-07-11
Issue: #97
Governs: crates/iced/src/main.rs

## Context

The old version got a right-click menu from the web view for free. iced's editor has none and
ignores the right button. Without one, nobody could cut, copy or paste with the mouse alone. #97
asked for at least a minimal menu drawn by the shell.

## Decision

The shell notices the right click itself and shows a small card with Cut, Copy, Paste and Select all
at the pointer. The forked editor (ADR-0068) is not changed for it.

## Consequences

- The fork has one difference less to carry over to a new iced.
- iced tells the shell where the pointer is only through a message for every movement over the
  editor. That message has to cost nothing, so it causes neither a repaint (ADR-0072) nor new
  readouts (ADR-0162).
- Cut and Paste take the same way as typing, so they can be undone.
- Close to the right or lower edge the card can reach past the editor. For a menu this small that
  was accepted.
- Opening the menu with a real mouse is not tested. What each entry does is.
