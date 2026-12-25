# ADR-0218: Releases are built with the newest stable Rust

Status: proposed
Date: 2026-07-12
Issue: #110
Governs: .github/workflows/release.yml

## Context

#110 plans a release that anybody can build again and get the same program. It asks for "`--locked`,
pinned toolchain, built from vendored crates". The release workflow uses `--locked`, but it installs
the newest stable Rust, as every other workflow does (ADR-0206).

## Decision

To be decided. Either what the workflow does today is what we want, and the title above is the
decision. Or a release names the version of Rust it is built with, as #110 says.

## Consequences

- Today the same source, built later, can give another program.
- A fixed version has to be raised by hand from time to time, and CI would test with another one than
  the release is built with.
