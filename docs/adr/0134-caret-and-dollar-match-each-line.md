# ADR-0134: In a search, ^ and $ match at every line

Status: accepted
Date: 2026-07-05
Issue: #33
Governs: crates/core/src/find.rs

## Context

In a regular expression `^` means the start and `$` the end, but of what is a setting. By default
the `regex` crate means the whole text. A search for `^#` would then find a heading only if it is
the very first thing in the file.

## Decision

`^` and `$` stand for the start and the end of each line. That is what people expect of an editor.

## Consequences

- There is no switch for it in the find bar. To search for the start or end of the whole text, write
  `\A` or `\z`.
- Only `\n` counts as the end of a line, and text is held that way (ADR-0021).
