# ADR-0290: A closing bracket belongs to the nearest open one of its own kind

Status: proposed
Date: 2026-12-30
Issue: #658
Governs: crates/core/src/brackets.rs

## Context

The partner of a bracket was found by counting how deep it is nested, without looking at the kind
(ADR-0127). In `{ foo( }` the `}` then belongs to the `(`. That is the wrong kind, so both count as
brackets without a partner, and nothing is left for the `{`. One missing `)` makes three wrong brackets.

As long as only the bracket beside the caret was marked, nobody saw more than one of them. With a line
under every bracket without a partner (ADR-0289), three red lines would appear each time someone types
`foo(` inside a block. In finished code too, the old rule finds about twice as many as this one.

## Decision

A closing bracket belongs to the nearest open bracket of its own kind before it. Brackets that were
opened in between and are still open have no partner. If no bracket of its kind is open, the closing one
has none.

As before, only `()`, `[]` and `{}` count, and they count in strings, in comments and in plain text too.
The core does not know what a string is.

This takes the place of ADR-0127.

## Consequences

- In `{ foo( }` the two braces belong together, and only the `(` has no partner.
- `(]` stays as it was: neither has a partner. In `([)]` the round brackets now belong together, and the
  square ones have no partner. Before, none of the four had one.
- It works the same in every language and in plain text.
- A single bracket in a string or a comment can still take the partner of another one.
- The partner of a bracket now depends on what stands before it. So it cannot be found from that bracket
  alone, and the search uses the list that the document keeps (ADR-0289).
