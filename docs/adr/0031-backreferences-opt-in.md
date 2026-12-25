# ADR-0031: Backreferences and lookaround come only as an opt-in

Status: accepted
Date: 2026-07-05
Issue: #64
Governs: crates/core/src/find.rs

## Context

The search engine of ADR-0030 cannot do backreferences or lookaround. An engine that can,
`fancy-regex`, backtracks, and so brings back the patterns that freeze the app.

## Decision

If they are added, it is as a separate search option that is off by default. The normal search keeps
its engine and its guarantee.

## Consequences

- Somebody who never touches the option can never hang the app with a pattern.
- The optional engine needs a limit on its own work, and tests that show the limit holds. A search
  that reaches the limit ends in an error, which the find bar shows.
- `fancy-regex` is already part of the app, as the engine behind highlighting (ADR-0062), so it
  would add no new crate.
- Not built yet. #64 tracks it.
