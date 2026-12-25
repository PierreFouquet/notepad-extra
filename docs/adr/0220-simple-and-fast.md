# ADR-0220: Write the simplest code that does the whole job, and make it fast

Status: accepted
Date: 2026-12-25
Issue: #303
Governs: AGENTS.md, docs/design/code.md, docs/reviewers/performance.md, docs/specs/planning-docs.md

## Context

The rules had speed budgets, but only for the paths in the table of `AGENTS.md` §4, and a design
standard (ADR-0120). Nothing said that speed also matters on the other paths, or that the simplest
solution wins.

The maintainer decided: "Keep code simple to achieve the result. And ensure it's efficient. The point
of Rust is that it's fast, so ensuring performance is a must." They were then told the two rules in
the second paragraph of the decision, and agreed to them.

## Decision

Write the simplest code that does the whole job, and make it fast: it does no work that is not
needed. This holds everywhere, even where `AGENTS.md` §4 sets no budget.

Where the two conflict, the budget comes first, and then the simplest way to meet it. A faster way
that is harder to read has to show with numbers that it is worth it.

The performance reviewer looks at every change to Rust code or to a dependency.

## Consequences

- "It is simple" is no excuse for reading or copying the whole document where a part of it would do
  and the code stays as easy to read.
- Costs that an ADR or `AGENTS.md` §4 already accepts stay accepted.
- Changes to the interface or to a dependency take a little longer to review than before.
