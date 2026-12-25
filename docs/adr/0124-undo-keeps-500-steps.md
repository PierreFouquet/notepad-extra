# ADR-0124: Undo keeps the last 500 steps

Status: accepted
Date: 2026-07-04
Issue: #30
Governs: crates/core/src/history.rs

## Context

In a long session the history grows with every edit. #25 and #30 ask that the memory the app needs
stays bounded while someone keeps editing.

## Decision

Each document keeps at most 500 undo steps. When there are more, the oldest is dropped.

## Consequences

- The number of steps in memory is bounded. Their size is not: a step holds the text it changed
  (ADR-0023), so a few very large pastes still take much memory.
- A run of typing is one step (ADR-0024), so 500 steps reach far back in ordinary writing.
- Someone who undoes everything in a long session does not get back to the start, and the saved
  state may be among the steps that are gone.
- Once the limit is reached, every new step drops one from the front. The steps are kept in a
  double-ended queue for that, where it costs nothing. In a plain list all 500 would move each time,
  which was five times slower (#126).
