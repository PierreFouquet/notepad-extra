# ADR-0102: The manifests have no homepage field

Status: accepted
Date: 2026-12-15
Issue: #170
Governs: Cargo.toml, crates/core/Cargo.toml, crates/iced/Cargo.toml, crates/syntax/Cargo.toml

## Context

All three crates named the same address as `homepage` and as `repository`. Cargo 1.100 warns about
that on every build, once per crate, and a new warning would be lost among them.

Packaging tools read the field, so it was checked first what each does without it. cargo-deb and
cargo-generate-rpm take the address from `repository` instead. cargo-bundle reads it only for a
format we do not build, and cargo-wix only for commands we do not run.

## Decision

The crates have no `homepage`. Each one turns cargo's `redundant_homepage` warning into an error.

## Consequences

- The packages show the same address as before.
- A `homepage` that is added again and repeats `repository` stops the build. Only a real website of
  its own would be a reason to add one.
- The help link of the Windows installer is written in `crates/iced/wix/main.wxs`.
- Versions of cargo that do not know this warning say that `lints.cargo` is unused, and build
  anyway.
