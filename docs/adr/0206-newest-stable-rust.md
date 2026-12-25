# ADR-0206: The project builds on the newest stable Rust and promises no older one

Status: accepted
Date: 2026-10-10
Issue: #146, #171
Governs: .github/workflows/native-ci.yml, AGENTS.md

## Context

CI installs the newest stable Rust on every run. A check on an older one can pass and still fail in
CI. The change that brought `AGENTS.md` (#132) needed another commit for something only the newer
clippy complains about, and coverage counts differently from one compiler to the next.

Dependencies raise the version they need as well. notify 9 needs Rust 1.91, and rfd 0.18 needs 1.92.

## Decision

The newest stable Rust is the one that counts, in CI and on a developer's machine. No manifest
states an oldest version that works.

## Consequences

- `rustup update stable` comes before the checks. A pass on an older version proves nothing.
- A new Rust release can turn CI red without a change of ours, for example through a new clippy
  warning.
- Updating a dependency never waits for an old compiler.
- Fuzzing is the exception: it needs a nightly Rust.
- Releases are built with the newest stable Rust as well, so building the same source later can give
  another program. #110 asks for a fixed version for releases. That is open.
