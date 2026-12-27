# ADR-0112: cargo-audit is built from source

Status: accepted
Date: 2026-12-15
Issue: #173, #129
Governs: .github/actions/audit/action.yml

## Context

The other tools of the test jobs, cargo-llvm-cov and cargo-fuzz, come ready-made through
`taiki-e/install-action`. The audit job began that way too and failed before it checked anything.
That action had no recipe for cargo-audit in version 1, and what it used instead could not read the
tool's manifest. The job has built cargo-audit from its crates.io source since then.

Version 2 of the action does have a recipe, so the question came up again when CI moved to it.

## Decision

The audit keeps running `cargo install cargo-audit --locked`.

## Consequences

- The security check no longer depends on somebody else's install recipe, which is what broke it
  before.
- The first build takes longer. After that the build cache keeps the tool.
- The newest cargo-audit is used, because no version is named.
