# ADR-0137: A faster rewrite is tested against the code it replaces

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src, crates/syntax/src/lib.rs

## Context

The performance work of #126 replaced simple functions with faster ones that are harder to read. The
result had to stay the same for every input, also for input nobody thought of. Examples written by
hand do not show that.

## Decision

The simple version moves into the test module, unchanged, with `reference` in its name. A property
test runs both on random input and compares the results.

## Consequences

- The tests say what the fast code has to do, in code that can be understood at a glance.
- Duplicate code stays in the tests on purpose. It is not tidied up, and it is not made faster.
- Random input reaches some branches of the old code only by luck, and the coverage limit counts
  them. Each needs an ordinary test as well (ADR-0105).
