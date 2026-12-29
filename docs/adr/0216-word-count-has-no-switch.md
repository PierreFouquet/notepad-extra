# ADR-0216: The word count is always shown and has no switch

Status: accepted
Date: 2026-12-25
Issue: #55
Governs: crates/core/src/status.rs, crates/iced/src/status_bar.rs

## Context

#55 asked for a count of lines, words and characters that can be switched on and off, with the
choice remembered. The status bar already showed lines and characters all the time.

## Decision

The word count is always in the status bar, next to the other two, and has no switch.

The other choice was a switch that is remembered, as #55 says. The count costs almost nothing now and
takes little room, so a switch would only be one more thing to find and to look after.

## Consequences

- The toolbar and the preferences stay a little simpler.
- The words are counted whether anybody reads the number or not. At first that was done after every
  key press and every movement of the pointer, and it became the slowest thing in the app for large
  files (#126). The core now keeps the counts up to date with each edit (ADR-0122).
- In a narrow window the status bar wraps (ADR-0056).
