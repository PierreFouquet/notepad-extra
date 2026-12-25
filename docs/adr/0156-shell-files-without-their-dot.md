# ADR-0156: bashrc without its dot is plain text

Status: accepted
Date: 2026-07-11
Issue: #97
Governs: crates/syntax/src/lib.rs

## Context

The language table of the first version listed `bashrc`, `zshrc` and `profile` as shell scripts,
without the dot these files really start with. The syntax set knows them only with the dot. A
comparison of the two versions (#97) asked whether the difference should be made up for.

## Decision

No. `.bashrc` and the others are recognised as shell scripts. `bashrc` is no name such a file has on
a disk, so it is treated like any other unknown name.

## Consequences

- A copy that was saved without the dot opens as plain text. The language can be picked by hand.
- One test holds each half of this, so neither changes by accident.
