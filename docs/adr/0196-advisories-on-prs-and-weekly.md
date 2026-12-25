# ADR-0196: Dependencies are checked for known vulnerabilities on every PR and every week

Status: accepted
Date: 2026-07-24
Issue: #129
Governs: .github/workflows/audit.yml

## Context

CI checked the licences of the dependencies, but not whether one of them has a published
vulnerability. The people who package the app for Debian, Fedora and others run exactly that check,
and it would be late to hear of it from them.

A new advisory can also appear while `Cargo.lock` stays the same. A check that only runs on PRs can
stay green for months while the app is affected.

## Decision

`cargo audit` checks the committed `Cargo.lock` against the RustSec database on every PR, on every
push to `main` and every Monday.

## Consequences

- A new advisory fails the next PR, whatever that PR is about.
- An advisory we cannot fix from here needs an entry with a reason (ADR-0100). Without such entries
  the check would always be red, and nobody looks at a check that is always red.
- `cargo audit` skips crates that are not from crates.io. Our patched copies are therefore checked a
  second time, as the release they were made from (ADR-0098).
