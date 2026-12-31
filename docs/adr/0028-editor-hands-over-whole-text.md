# ADR-0028: The editor hands the core its whole text, not deltas

Status: superseded by ADR-0299
Date: 2026-10-10
Issue: #126, #161
Governs: crates/iced/src/text_editor.rs, crates/iced/src/main.rs, crates/core/src/document.rs

## Context

The text exists twice: in the core's `Document`, which decides (ADR-0018), and in the buffer the
editor widget draws from. After each key press the core has to learn what changed. The widget could
report only the change, or both sides could share one buffer.

## Decision

The widget hands over the whole text after each edit, and the core finds the changed span by
comparing it with its own copy. Reporting only changes, or sharing one buffer, would be a real
improvement but a much larger piece of work. It is done as its own issue (#161), never as part of
something else.

## Consequences

- Every key press costs time that grows with the size of the file. It stays affordable because it is
  one copy and one comparison of bytes, and everything counted from the text is updated only around
  the change.
- The document is held in memory twice.
- The two copies can disagree about what a line is when the text holds a `\r` (ADR-0027).
- Changes that start in the core travel the other way as exact edits (ADR-0252).
- #161 weighs the two larger designs, and #147 the extra copy made when saving.
