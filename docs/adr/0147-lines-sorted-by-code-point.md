# ADR-0147: Lines are sorted by the Unicode numbers of their characters

Status: accepted
Date: 2026-12-25
Issue: #54
Governs: crates/core/src/textops.rs

## Context

Sorting needs an order for characters. The issue and the code do not agree on it:

- #54 asks for "Unicode-correct" sorting, "grapheme-aware via `unicode-segmentation`".
- The code compares lines by the numbers Unicode gives to their characters. It does not look at
  which characters belong together, or at the order a language uses. No reason for that is recorded.

## Decision

Lines are sorted by the Unicode numbers of their characters. "Ignore case" compares the lines as if
they were all in lower case.

The other choice was an order that treats characters that belong together as one, as #54 says. The
order of a language would be a third, but it needs large tables, and so a new dependency (ADR-0096).

## Consequences

- Unless case is ignored, all capital letters come before all lower-case ones. `Ä` comes after `z`
  either way.
- `10` comes before `9`.
- The result is the same on every computer, whatever its language.
