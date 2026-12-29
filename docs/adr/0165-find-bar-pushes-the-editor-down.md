# ADR-0165: The find bar pushes the editor down instead of covering it

Status: accepted
Date: 2026-07-17
Issue: #70
Governs: crates/iced/src/main.rs, crates/iced/src/find_bar.rs

## Context

With the new look the find bar became a card at the right edge of the window. Other cards, such as
the menus and the About panel, float above the editor.

## Decision

The find bar stays a part of the layout, between the tabs and the editor. Only its place moved from
the left to the right.

## Consequences

- The bar covers no text.
- The text moves down when the bar opens and up when it closes.
