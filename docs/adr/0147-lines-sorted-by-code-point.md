# ADR-0147: Lines are sorted by the number of each character

Status: proposed
Date: 2026-07-19
Issue: #54
Governs: crates/core/src/textops.rs

## Context

Sorting needs an order for characters. The issue and the code do not agree on it:

- #54 asks for "Unicode-correct" sorting, "grapheme-aware via `unicode-segmentation`".
- The code compares lines by the numbers Unicode gives to their characters. It does not look at
  characters that belong together, nor at the order a language uses. No reason is recorded.

## Decision

Not settled. As built, it is the order of the numbers. "Ignore case" compares the lines in small
letters.

## Consequences

- Capitals come before small letters unless case is ignored, and `Ä` comes after `z` either way.
- `10` comes before `9`.
- The result is the same on every computer, whatever its language.
- Sorting the way a language does needs large tables, and so a new dependency.
  `unicode-segmentation` splits text and has no order.
