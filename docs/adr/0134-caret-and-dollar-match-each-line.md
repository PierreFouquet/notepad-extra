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
- A line ends where it does in the rest of the app (ADR-0223): at `\n`, at `\r` and at `\r\n`. The
  `regex` crate has no way to take `\n\r` as one ending, so it sees two there. The app leaves out an
  empty match between them.
