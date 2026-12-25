# ADR-0143: The list offers nine encodings

Status: proposed
Date: 2026-07-13
Issue: #50, #103
Governs: crates/core/src/encoding.rs

## Context

`encoding_rs` knows all encodings of the WHATWG standard. Which of them the user can choose for
saving and reopening is a list of our own. The issue and the code do not agree on it:

- #103 asks for "at minimum" ISO-8859-1, Windows-1252, "the rest of the ISO-8859-* family" and
  UTF-16, and "ideally the broad set" of the standard.
- The code offers UTF-8, UTF-8 BOM, UTF-16 LE, UTF-16 BE, Windows-1252, ISO-8859-2, ISO-8859-15,
  Shift_JIS and GBK. No reason for this choice is recorded.

## Decision

Not decided yet. Today the list is short, and the detection can still name any encoding it knows.
The other choice is a longer list, as #103 says.

## Consequences

- A file in another encoding, such as a Cyrillic or Greek one, opens correctly when the detection
  recognises it. The status bar then shows its standard name, and saving keeps it.
- If the detection is wrong about such a file, the user cannot correct it, because the right
  encoding is not in the list.
- A longer list would need groups or a search to stay readable.
