# ADR-0055: Tabs that do not fit go into a menu

Status: accepted
Date: 2026-07-17
Issue: #70
Governs: crates/iced/src/main.rs, crates/iced/src/tab_bar.rs

## Context

With enough files open, the tabs are wider than the window. The strip could get a scrollbar, or the
tabs that do not fit could go somewhere else.

## Decision

The strip does not scroll. The tabs that do not fit are listed in a menu behind a button, `▾ N
more`, at its right end. The active tab always stays on the strip, in place of the last one that
fitted.

## Consequences

- The user always sees which file is active, and that there are more.
- The menu covers part of the editor instead of pushing it down. A very long list scrolls inside the
  menu.
- Which tabs fit has to be decided before anything is laid out, when no text can be measured. The
  widths are estimated, generously, so that the button appears before a tab would be cut off.
