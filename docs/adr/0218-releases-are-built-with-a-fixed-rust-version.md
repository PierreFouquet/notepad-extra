# ADR-0218: Releases are built with a fixed Rust version

Status: accepted
Date: 2026-12-25
Issue: #110
Governs: .github/workflows/release.yml

## Context

#110 plans a release that anybody can build again and get the same program. It asks for "`--locked`,
pinned toolchain, built from vendored crates". The release workflow uses `--locked`, but it installs
the newest stable Rust, as every other workflow does (ADR-0206).

## Decision

A release is built with one exact Rust version that is written down in the repository, as #110 says.
The other workflows stay on the newest one (ADR-0206).

`release.yml` does not do this yet. It comes with the rest of #110.

## Consequences

- One of the reasons why the same source, built later, gives another program is gone.
- Somebody has to raise the version from time to time.
- A release can be built with an older Rust than the one CI tested the code with. So the fixed version
  is raised, and the tests run with it, before a release and not after it.
