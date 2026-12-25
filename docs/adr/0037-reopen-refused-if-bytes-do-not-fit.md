# ADR-0037: Reopening in another encoding is refused if the bytes do not fit

Status: accepted
Date: 2026-07-13
Issue: #50, #103
Governs: crates/core/src/encoding.rs

## Context

When the detection guessed wrong (ADR-0035), the user reopens the file in the encoding they name.
That choice can be wrong too. Decoding anyway would fill the tab with replacement characters, and a
save afterwards would write them over the real text.

## Decision

If the bytes are not valid in the chosen encoding, the reopen fails with a message that names the
encoding and counts the sequences that do not fit. The tab keeps the text it had. It is the mirror
image of ADR-0036.

## Consequences

- A wrong choice costs nothing.
- UTF-8, UTF-16, Shift_JIS and GBK can refuse. In Windows-1252 and the like every byte stands for
  some character, so they always accept, and a wrong choice there shows as wrong letters.
- This differs from opening a file (ADR-0034) and from reloading one that changed on disk. Both must
  show the file whatever is in it, so they put in replacement characters.
