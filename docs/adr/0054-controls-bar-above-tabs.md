# ADR-0054: The controls bar sits above the tabs, so a tab joins its editor

Status: accepted
Date: 2026-07-13
Issue: #70
Governs: crates/iced/src/main.rs, crates/iced/src/controls_bar.rs, crates/iced/src/tab_bar.rs, crates/iced/src/theme.rs

## Context

The new look wanted tabs as in Chrome: the active tab has the colour of the page below it, and the
two read as one sheet. That works only if nothing lies between them. The dropdowns for the editor
font, the interface font and the language needed a bar as well.

## Decision

The dropdowns are in a controls bar between the toolbar and the tabs. The tabs lie directly on the
editor.

## Consequences

- The bars and the editor have no gaps between them, and the active tab has the background colour of
  the editor.
- The editor has no border. A line along its top edge would cut the tab off from it.
- Questions and the find bar do come between tabs and editor, but only while they are open.
