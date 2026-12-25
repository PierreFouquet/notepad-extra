# ADR-0215: A release that drops a system is a minor version, not a patch

Status: accepted
Date: 2026-12-15
Issue: #180
Governs: Cargo.toml

## Context

The release after 0.5.0 no longer supported Windows 10 and macOS 14 (ADR-0078), so its number had to
be chosen: 0.5.1 or 0.6.0.

## Decision

When a release raises the oldest supported version of a system, the middle number of the version
goes up. The release became 0.6.0.

## Consequences

- Somebody who sees that only the last number has changed knows that the app still runs on their
  system.
- Raising a floor in `packaging/support-floors.toml` decides the kind of the next release.
