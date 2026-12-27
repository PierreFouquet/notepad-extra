# ADR-0002: Everything is pure Rust, with no C dependency

Status: accepted
Date: 2026-07-03
Issue: #25, #17
Governs: Cargo.toml, crates/core/src/lib.rs, crates/iced/Cargo.toml, crates/syntax/Cargo.toml, scripts/no-c-code.sh

## Context

The app is meant to be in the official Debian and Fedora archives (#7, #8). Both build from source,
without a network, and account for every part. They want opposite things: Debian packages each crate
separately, Fedora wants copies of all crates inside the source package. The first version was a web
page in a native window (ADR-0209), with hundreds of crates and the system's web engine, and neither
archive could take it as it was.

Several libraries that would have been convenient are written in C or C++, or wrap such a library:
the default regex engine of syntect and the FLTK toolkit are two that came up.

## Decision

Every dependency is written in Rust. Nothing in the build compiles or links a C or C++ library. The
core also forbids `unsafe` code.

## Consequences

- syntect runs on `fancy-regex` instead of its default engine, and iced's own highlighter is not
  used because it would bring that engine back (ADR-0062).
- FLTK was not chosen as the toolkit, although it is smaller and more mature than iced (ADR-0005).
- Building needs Rust and no development packages for other libraries. CI checks that no crate compiles
  C code with `cc`, which `cmake` uses too (`scripts/no-c-code.sh`, #273). A build script that calls a
  compiler itself, or a crate with a finished library in it, is not noticed. It does not look at what
  is linked. On Linux, the libraries for windows and dialogs are opened when the app runs, so the
  packages list them by hand (ADR-0087).
- Rhai fits as the language for plugins (ADR-0010).
