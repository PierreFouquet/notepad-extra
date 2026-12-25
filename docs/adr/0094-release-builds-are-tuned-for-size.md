# ADR-0094: Release builds use thin LTO, one codegen unit and no symbols

Status: accepted
Date: 2026-07-11
Issue: #100
Governs: Cargo.toml

## Context

With Rust's default settings the released program was large and still held its debug symbols. The
toolkit, the highlighter and its language data all add to it. Size is the first thing that
distribution reviewers and AppImage users notice.

## Decision

Release builds use `lto = "thin"`, `codegen-units = 1` and `strip = "symbols"`.

## Consequences

- The program for x86-64 Linux went from 20,859,320 to 14,585,384 bytes, 30 % less.
- A release build takes longer, because it is compiled as one unit.
- Panics still unwind (ADR-0076).
