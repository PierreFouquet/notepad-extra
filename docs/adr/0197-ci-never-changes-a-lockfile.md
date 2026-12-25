# ADR-0197: CI tests with the committed lockfiles and never changes one

Status: accepted
Date: 2026-07-24
Issue: #129
Governs: .github/workflows/native-ci.yml, scripts/coverage.sh, crates/core/fuzz/Cargo.lock

## Context

Without `--locked`, cargo updates a `Cargo.lock` that no longer matches the manifests and carries
on. A PR that forgot the lockfile passed CI, and the checks ran on dependencies that nobody had
looked at.

`cargo fuzz` has no such option and passes none on to cargo. The fuzz crate is a workspace of its
own (ADR-0106), so the main lockfile does not cover it.

## Decision

Every cargo command in `native-ci.yml` that builds, checks or tests runs with `--locked`, and so do
those in `scripts/coverage.sh`.

The fuzz crate has a committed lockfile of its own. CI checks it with `cargo metadata --locked`
before `cargo fuzz build`, which would update it silently.

## Consequences

- A change of dependencies without its lockfile fails CI.
- `scripts/license-audit.sh` and `scripts/packaging-deps.sh` only list the crates, and ask cargo
  without `--locked`. The other jobs of the same run catch an outdated lockfile.
- The core and the syntax crate are dependencies of the fuzz crate. When their dependencies change,
  the fuzz lockfile is out of date too and has to be regenerated. `docs/testing.md` has the command.
