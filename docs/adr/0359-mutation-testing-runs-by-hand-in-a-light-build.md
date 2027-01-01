# ADR-0359: Mutation testing runs by hand, in a lightly optimised build

Status: proposed
Date: 2027-01-01
Issue: #687
Governs: docs/testing.md, docs/reviewers/tester.md, Cargo.toml

## Context

`cargo mutants` changes the code in one place at a time and runs the tests, to find changes that no
test notices. It could run in CI or by hand, and build as `cargo test` does, lightly optimised, or as
the app is shipped.

## Decision

It runs only on our own computers, by hand, on the core and the syntax crate. It uses a build profile
of its own with `opt-level = 1`, which nothing else uses.

## Consequences

A change that makes no difference cannot turn a PR red. A gap is found only when somebody runs it.
Without optimisation the tests take several times as long, and the shipped settings take over a minute
and a half to build each change, and do not check numbers for overflow. The shell is left out, because
its tests take minutes for each change. A time limit in a test has to hold in this build too.
