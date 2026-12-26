# ADR-0139: A file keeps its encoding and its BOM when it is saved

Status: accepted
Date: 2026-07-13
Issue: #50, #103
Governs: crates/core/src/encoding.rs, crates/core/src/document.rs

## Context

When the app reads a file that is not UTF-8, it holds the text in its own form and has to choose one
again on saving. Always writing UTF-8 would convert files that other programs expect in their old
encoding, without the user asking for it.

## Decision

Each tab remembers the encoding its file was read in and whether the file had a BOM. Saving writes
both the same way. Only the user changes the encoding.

## Consequences

- A UTF-8 file that is opened and saved unchanged is the same, byte for byte.
- "Read in" means the last time the file was read. Only `Reload`, which the user clicks, can change
  the encoding without the user picking one (ADR-0225).
- UTF-16 that came without a BOM is saved without one, although UTF-16 chosen by hand has one
  (ADR-0142).
- Line endings are kept in the same spirit, but separately (ADR-0021).
- A character that the file's encoding cannot hold makes the save fail (ADR-0036).
