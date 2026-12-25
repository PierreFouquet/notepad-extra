# ADR-0214: Dependencies stay on their newest release

Status: accepted
Date: 2026-10-10
Issue: #131, #159, #171, #172
Governs: Cargo.lock, crates/core/fuzz/Cargo.lock

## Context

By October 2026 the lockfile was behind by 127 updates, and one direct dependency by two versions.
An old version also collects known security problems. In December three advisories against
`serde_json` turned the audit red, and the versions that fixed them were already out (#168).

## Decision

Every dependency is on the newest stable release that the other crates allow and that keeps the
project's rules: offline, pure Rust and a licence that fits. The lockfile is refreshed regularly,
and a new major version gets its own issue.

## Consequences

- For a new major version somebody reads the changelog and checks what reaches us. notify 9, for
  example, limits how many folders it watches on macOS (#171).
- Every refresh changes the lockfile of the fuzz crate and the generated lists in `packaging/` too.
- iced is raised on purpose and not by the way, because a new release often breaks code (ADR-0005).
- If the newest release has a bug that hits us, a patched copy is possible (ADR-0098).
