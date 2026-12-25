# ADR-0106: The fuzz crate is a workspace of its own

Status: accepted
Date: 2026-07-04
Issue: #27
Governs: crates/core/fuzz

## Context

The fuzz targets build only with nightly Rust and need the runtime of a sanitizer. The rest of the
project builds with stable Rust. In a shared workspace, a plain `cargo test` would try to build the
targets too, and fail.

## Decision

The fuzz crate declares a workspace of its own, so the main one does not know it.

## Consequences

- `cargo test` and `cargo clippy` at the root never touch it. CI and developers name its manifest to
  build or check it.
- A change to the core's interface can break the fuzz targets without the normal tests noticing.
  That is why AGENTS.md §6 has a separate check for them.
- Shared settings, such as the version number, do not reach it.
- It has a lock file of its own, which CI checks separately.
