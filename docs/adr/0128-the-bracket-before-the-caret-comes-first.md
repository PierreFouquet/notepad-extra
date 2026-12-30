# ADR-0128: The bracket before the caret is matched first

Status: accepted
Date: 2026-07-07
Issue: #41
Governs: crates/core/src/brackets.rs

## Context

The caret stands between two characters, and both can be brackets, as in `(|)`. Only one pair is
marked at a time. Editors usually take the one before the caret, as Vim does with `%`.

## Decision

The bracket before the caret is used. The one after it is used only if there is none before it.

## Consequences

- Right after typing a bracket that has a partner, the two have the boxes of a pair, whatever follows.
- With the caret directly before a bracket that follows another one, only the first one and its
  partner have these boxes. If the first one has no partner, no pair has them.
- This is only about the boxes of a pair. A bracket without a partner is marked wherever the caret is, and
  in Plain Text no bracket is marked (ADR-0289).
