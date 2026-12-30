# ADR-0290: A closing bracket belongs to the nearest open one of its own kind

Status: accepted
Date: 2026-12-30
Issue: #658
Governs: crates/core/src/brackets.rs

## Context

The partner of a bracket was found by counting how deep it is nested, without looking at the kind
(ADR-0127). In `{ foo( }` the `}` then belongs to the `(`. That is the wrong kind, so both count as
brackets without a partner, and nothing is left for the `{`. One missing `)` leaves three brackets
without a partner.

As long as only the bracket beside the caret was marked, nobody saw more than one of them. Now that every
bracket without a partner keeps its mark (ADR-0289), three of them would turn red each time someone types
`foo(` inside a block. In finished Rust and Python code too, the old rule leaves one and a half
times to twice as many brackets without a partner as the new one.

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
- It works the same in every language. In Plain Text nobody sees it, because brackets have no marks there
  (ADR-0289).
- One closing bracket too many can leave several others without a partner, and not be marked itself.
  In `{ [ {} } ] }` the extra `}` in the middle closes the first `{`, and the `[`, the `]` and the last
  `}` are marked. The maintainer finds that good enough: something turns red.
- A single bracket in a string or a comment can still take the partner of another one. Two of them can
  also belong together across a correct pair of another kind. With a `:(` in a comment before a function
  and a `")"` in it, the `{` and the `}` of the function are marked, and the two round brackets are not.
- Which bracket is the partner can now depend on the whole text. So it cannot be found from one bracket
  alone, and the search uses the list that the document keeps (ADR-0289).
