# ADR-0107: The core does not depend on arbitrary

Status: accepted
Date: 2026-07-04
Issue: #27
Governs: crates/core/Cargo.toml, crates/core/fuzz/fuzz_targets

## Context

A fuzz target needs random messages and options, not only random bytes. The `arbitrary` crate makes
them. Its usual way is a line above each type that derives the code, but these types belong to the
core, so the core would have to depend on `arbitrary`.

## Decision

The fuzz targets build the core's types by hand from the random bytes. Only the fuzz crate depends
on `arbitrary`.

## Consequences

- The core keeps its short list of dependencies, and the shipped app carries nothing for the sake of
  fuzzing.
- A new message has to be added to `update_sequence.rs` by hand. The fuzz crate does not notice if
  that is forgotten, so a test in the core looks for every kind of message in its source:
  `the_fuzz_target_makes_every_kind_of_message`.
