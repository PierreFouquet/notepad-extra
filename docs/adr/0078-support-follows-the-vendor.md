# ADR-0078: A system release is supported as long as its vendor's standard support

Status: accepted
Date: 2026-10-10
Issue: #135
Governs: packaging/support-floors.toml, docs/supported-systems.md

## Context

The oldest supported release of each system used to be stated here and there, and part of it was out
of date. The README still named Windows 10 almost a year after Microsoft had dropped it, and the
installer checked nothing. The maintainer's words were "I don't want to support unsupported OSes"
and "as soon as an OS release goes end-of-life it is no longer supported by this application".

## Decision

A release of Windows, macOS or a Linux distribution is supported for exactly as long as its vendor's
standard support lasts. The oldest one that qualifies is the floor. ADR-0079 and ADR-0080 say what
counts as standard support, and ADR-0081 names the one exception.

## Consequences

- The floors move on the vendors' dates and not on ours. Each has a date to look at it again.
- Raising a floor is always a separate issue and a separate change.
- No package is offered for, and no test runs on, a release its vendor has dropped.
- The toolkit would run on much older systems: winit needs Windows 10, macOS 10.12 (11.0 on Apple
  silicon) and glibc 2.17. It never decides a floor.
- People on an older system stay on an older version of the app, which gets no fixes.
