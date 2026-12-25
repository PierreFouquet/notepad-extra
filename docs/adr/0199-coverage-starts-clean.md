# ADR-0199: A coverage run starts without anything from earlier runs

Status: accepted
Date: 2026-10-10
Issue: #154, #142
Governs: scripts/coverage.sh

## Context

`cargo llvm-cov` adds to what it finds in its build folder, and that gave wrong numbers in two ways:

- The records of an earlier run count as well. A run with one random case straight after a full one
  passed on lines that only the full run had reached.
- The report covers every test program in the folder. After an update of Rust or of cargo-llvm-cov
  the old programs stay beside the new ones, and everything in them counts as never run. A fully
  tested file read 50 %.

cargo-llvm-cov can delete only the records, with `--profraw-only`. That saves building our crates
again, but it keeps the old programs. The script did so for a short time.

## Decision

`scripts/coverage.sh` always starts with `cargo llvm-cov clean --workspace`, which removes both.

## Consequences

- The result says what this run reached and nothing else.
- Every run builds the core and the syntax crate again. The builds of their dependencies are kept.
- The script works the same with every version of cargo-llvm-cov and does not look at which one it
  has.
