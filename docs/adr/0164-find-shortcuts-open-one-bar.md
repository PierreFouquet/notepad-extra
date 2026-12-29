# ADR-0164: The find shortcuts open one shared bar and never close it

Status: accepted
Date: 2026-07-08
Issue: #39, #128
Governs: crates/iced/src/find_bar.rs, crates/iced/src/shortcuts.rs

## Context

Find, replace and go to line are three shortcuts, Ctrl+F, Ctrl+H and Ctrl+G, but one bar holds the
fields of all three. The Find button in the toolbar opens and closes that bar. If the shortcuts did
the same, a second Ctrl+F would close the bar while the user wants to search again. At first the
shortcuts only opened the bar and left the focus in the editor, so the user still had to click into
a field, which felt broken (#128).

## Decision

Each of the three opens the bar if it is closed and puts the focus into its own field, every time.
None of them closes it.

## Consequences

- Pressing a shortcut and typing always works, even from another field of the bar.
- The bar is closed with Escape, its button or the Find button.
- The Find button puts the focus into the search field too when it opens the bar.
- The focus finds a field by an id, and a wrong id fails silently. A test looks up each id in the
  real interface.
