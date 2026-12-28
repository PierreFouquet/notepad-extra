# ADR-0160: Shortcuts come from one listener for the whole window

Status: accepted
Date: 2026-07-08
Issue: #39
Governs: crates/iced/src/shortcuts.rs

## Context

A shortcut should work wherever the focus is, even right after the start, before you have clicked
into the editor. The editor widget can react to keys, but only while it has the focus. iced can also
report every key press in the window to the app. That report does not take the key away from the
focused widget, so the editor would still type the `=` of Ctrl and `=`.

## Decision

One listener for the whole window turns key presses into actions. (Replaced by ADR-0237.) The shortcuts
with Ctrl or Cmd are in one table. The editor looks at that table for one reason only: to swallow such a
key without acting on it. (The last sentence is replaced by ADR-0227.)

## Consequences

- Each shortcut is defined and carried out in one place, and cannot run twice.
- A new shortcut is one row in the table. Nothing else is needed to keep its letter from
  being typed (ADR-0227).
- The editor's own keys, such as Ctrl+C, Ctrl+V, Ctrl+X and Ctrl+A, are not in the table and stay
  with the editor.
- The table says "command key", which iced reads as Cmd on a Mac and as Ctrl elsewhere.
