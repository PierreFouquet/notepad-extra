# ADR-0125: The old and the new text are compared in blocks, not byte by byte

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/history.rs

## Context

After an edit, the core compares the text it gets with the one it had, to find what changed (ADR-0023).
That was the whole text on every keystroke until #161, and it still is when a paste or a text operation
replaces everything (ADR-0299). On a large file this was 75 to 80 % of the core's work for a keystroke. The comparison went byte by byte. On 13 MB it took 6.9 ms for a change at the end and
11.4 ms for one at the start, while comparing two whole texts for equality takes 1.1 ms.

## Decision

The search for the first and the last difference compares blocks of 4 KiB, then blocks of 64 bytes
within the block that differs, and single bytes only at the end.

## Consequences

- Finding the change takes about 1 ms at 13 MB, wherever the change is. That is the speed of a plain
  comparison of the two texts.
- 4 KiB keeps the number of comparisons small, and leaves at most 4 KiB to look at again in the
  block that differs.
- The old byte by byte version stays in the tests, and the new one must agree with it on random
  texts and at every block border.
- If the core were told exactly what changed, it would not need this search at all. ADR-0299 says why it is not
  told.
