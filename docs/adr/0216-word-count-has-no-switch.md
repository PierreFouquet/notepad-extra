# ADR-0216: The word count is always shown and has no switch

Status: proposed
Date: 2026-07-19
Issue: #55
Governs: crates/core/src/status.rs, crates/iced/src/main.rs

## Context

#55 asked for a count of lines, words and characters that can be switched on and off, with the
choice remembered. The status bar already showed lines and characters all the time.

## Decision

Not settled. As built, the word count is in the status bar next to the other two and is always
there. There is no switch and no preference for it. No reason for leaving them out is recorded.

## Consequences

- The toolbar and the preferences have one thing less.
- The words are counted whether anybody reads the number or not. At first that was done for every
  frame, and it became the slowest thing in the app for large files (#126). The core now keeps the
  counts up to date with each edit (ADR-0122).
- In a narrow window the status bar wraps (ADR-0056).
