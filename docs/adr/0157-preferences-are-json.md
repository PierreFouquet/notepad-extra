# ADR-0157: Preferences are stored as JSON

Status: accepted
Date: 2026-07-05
Issue: #38
Governs: crates/core/Cargo.toml, crates/core/src/prefs.rs

## Context

The preferences needed a format on disk. TOML had been suggested in #25. JSON support was in the
lock file already.

## Decision

The file is JSON, read and written with `serde` and `serde_json`.

## Consequences

- The file can be read and changed by hand. JSON has no comments, though, so the file cannot say
  what a setting means.
- No crate was added for it (ADR-0096).
- The file stays on this computer, so preferences are not shared between computers.
- A file damaged by hand is expected and does no harm (ADR-0050).
