# ADR-0076: Panics unwind, also in a release

Status: accepted
Date: 2026-07-11
Issue: #100, #187
Governs: Cargo.toml, crates/iced/src/failure.rs

## Context

A Rust program can treat a panic in two ways. It can unwind, so that other code may catch the panic
and say something about it. Or it can abort, which ends the program on the spot. The question came
up when the settings for release builds were chosen (ADR-0094).

## Decision

`panic` stays at Rust's default, `unwind`, in every build.

## Consequences

- The dialog that reports a crash or a failed start (ADR-0075) depends on it: it catches the panic.
  With `abort` the user would see nothing.
- A panic inside a file dialog, which rfd runs on a thread of its own, does not take the app down on
  the spot.
- `RUST_BACKTRACE` stays useful.
