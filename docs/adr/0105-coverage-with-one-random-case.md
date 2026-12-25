# ADR-0105: Coverage must hold with a single random case

Status: accepted
Date: 2026-10-10
Issue: #142, #126
Governs: scripts/coverage.sh, .github/workflows/native-ci.yml, docs/testing.md

## Context

A property test runs on random input. A line that only a lucky input reaches counts as covered in
one run and not in the next. The coverage job failed that way with `encoding.rs` at 97.83 % and
passed on the next run with the same code. With one random case, `app.rs` was at 99.01 %, a hair
above the limit of ADR-0104.

At first the check with one case was only described in the docs and left to be run by hand. Such a
line could have slipped back in.

## Decision

CI runs `scripts/coverage.sh` twice: once as usual, and once with `PROPTEST_CASES=1`. The second run
has to reach the same limits. In CI it has a fixed seed, `PROPTEST_RNG_SEED=1`.

## Consequences

- A line that only random input reaches needs an ordinary test as well. That includes the older
  version of a function that a property test compares the new one with.
- The fixed seed gives the same result on every machine and never fails by chance. A local run
  without it tries other inputs.
- With no random case at all the check may fail. `docs/testing.md` says how to read that result.
- The coverage job runs the suites twice.
