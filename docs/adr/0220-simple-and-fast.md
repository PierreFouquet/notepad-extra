# ADR-0220: Code is the simplest that does the job, and it is fast

Status: accepted
Date: 2026-12-25
Issue: #303
Governs: AGENTS.md, docs/design/code.md, docs/specs/planning-docs.md

## Context

The rules had speed budgets for the busiest paths (`AGENTS.md` §4) and a design standard (ADR-0120).
Nothing said that speed also matters on the paths without a budget, or that the simplest solution
wins.

The maintainer decided: "Keep code simple to achieve the result. And ensure it's efficient. The point
of Rust is that it's fast, so ensuring performance is a must."

## Decision

Code is the simplest that does the whole job, and it does no work it could leave out. This holds
everywhere, also where `AGENTS.md` §4 sets no budget. Where the two pull in different directions, the
code meets the budget first, and among the ways to do that the simplest is chosen.

The performance reviewer looks at every change to code.

## Consequences

- A fast path that makes the code harder to read needs numbers that show it is worth it.
- A simple solution is not good enough if it reads or copies the whole document where a part of it
  would do.
- Every review of code takes a little longer, because one more persona takes part.
