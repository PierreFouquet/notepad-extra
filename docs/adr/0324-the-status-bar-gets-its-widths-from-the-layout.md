# ADR-0324: The status bar learns from the layout whether it fits in one row

Status: accepted
Date: 2027-01-01
Issue: #244
Governs: crates/iced/src/status_bar.rs, crates/iced/src/ends.rs

## Context

The status bar has one part at each end, or two rows if the window is too narrow. It guessed the
widths from the number of letters, as ADR-0056 decided. The guess was too small, so the dropdowns
were cut off before the second row came. Working the widths out before the layout would repeat how
iced sizes its texts and dropdowns, and `view` would measure every entry of the encoding lists on
every message. A wrapping row of iced cannot keep the second part at the far end.

## Decision

A small widget of our own lays out both parts and then puts them in one row or in two. The status
bar guesses no width. This replaces what ADR-0056 says about the status bar.

## Consequences

- The second row comes exactly when it is needed, in every font.
- The widget has to hand events, drawing and menus on to both parts.
