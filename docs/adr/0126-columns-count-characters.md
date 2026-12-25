# ADR-0126: Columns and selections are counted in characters, not bytes

Status: accepted
Date: 2026-07-05
Issue: #37
Governs: crates/core/src/status.rs

## Context

The core and the editor give positions in bytes (ADR-0138). In UTF-8, `é` has two bytes and `😀` has
four. A status bar that showed bytes would count more characters than the user sees.

## Decision

The column, the length of the selection and the length of the document in the status bar are numbers
of characters. A character here is a Unicode code point.

## Consequences

- After `😀` at the start of a line the caret is in column 2, and selecting it counts 1.
- A letter built from several code points, such as an `e` followed by a separate accent, or a flag,
  still counts as more than one.
- Positions inside the code stay in bytes (ADR-0138). Only the caret's line and the selection are
  counted again for the status bar; the rest is known already (ADR-0122).
