# ADR-0032: The size of a compiled search pattern is capped

Status: accepted
Date: 2026-07-05
Issue: #33
Governs: crates/core/src/find.rs

## Context

The search engine of ADR-0030 never hangs while it searches. It first turns the pattern into a
program, though, and a short pattern can ask for an enormous one: `a{100000}{100000}` repeats a
repeat. Building that would eat memory before the search even starts.

## Decision

A compiled pattern may take at most 1 MiB. The `regex` crate enforces the limit while it builds the
pattern. The crate's own default is 10 MiB.

## Consequences

- A pattern that is too large is shown as an invalid one, like a typing mistake. Nothing else
  happens.
- This is the second half of the guard against hostile patterns. The first is ADR-0030.
- 1 MiB is far more than a realistic search needs. If a real pattern ever hits it, the number can be
  raised without giving anything else up.
