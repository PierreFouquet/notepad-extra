# ADR-0213: Packages hold nothing that only tests need

Status: accepted
Date: 2026-07-06
Issue: #47, #17
Governs: crates/iced/Cargo.toml, packaging

## Context

The tests need crates of their own, such as `proptest` and `iced_test`, and files of their own. The
maintainer asked that none of it ends up in what users download, because it only wastes space.

## Decision

A package holds the program and what it needs to run and to be found: its icons, menu entry,
metadata, manual page and licence. Crates that only tests use are development dependencies, which
are never compiled into the program.

## Consequences

- Each package lists its files one by one. A new file has to be added there, or it is not shipped.
- Test crates are still in `Cargo.lock`. Distributions that copy all crates into their source
  package copy these too, unless they leave them out.
