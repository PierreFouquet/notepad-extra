# ADR-0143: The list of encodings covers more than the nine it began with

Status: accepted
Date: 2026-12-25
Issue: #50, #103, #299
Governs: crates/core/src/encoding.rs

## Context

`encoding_rs` knows all encodings of the WHATWG standard. Which of them the user can choose for
saving and reopening is a list of our own. The issue and the code do not agree on it:

- #103 asks for "at minimum" ISO-8859-1, Windows-1252, "the rest of the ISO-8859-* family" and
  UTF-16, and "ideally the broad set" of the standard.
- The code offers UTF-8, UTF-8 BOM, UTF-16 LE, UTF-16 BE, Windows-1252, ISO-8859-2, ISO-8859-15,
  Shift_JIS and GBK. No reason for this choice is recorded.

## Decision

The list gets longer, as #103 says: at least the rest of the ISO-8859 family, and ideally the other
encodings of the standard. Which ones exactly, and how the list stays easy to read, is worked out in
the spec. Today it still has the nine (#299).

## Consequences

- If the detection is wrong about a Greek or Cyrillic file, for example, the user can correct it. With
  the nine, they cannot.
- A longer list needs groups or a search to stay readable.
- `encoding_rs` knows all of them already, so this needs no new dependency.
