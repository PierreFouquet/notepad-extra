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

- Right after typing a bracket, that bracket and its partner are marked, whatever follows it.
- With the caret directly before a bracket that follows another one, the pair of the first is marked
  and not that of the second.
