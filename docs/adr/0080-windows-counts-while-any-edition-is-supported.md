# ADR-0080: A Windows version counts while any edition is supported

Status: accepted
Date: 2026-10-10
Issue: #135
Governs: packaging/support-floors.toml, docs/supported-systems.md

## Context

Microsoft supports the Enterprise and Education editions of a Windows 11 version a year longer than
Home and Pro. The floor could follow Home and Pro, or the editions that last longest. When this was
decided, on 2026-10-10, the first would have made 24H2 the floor and 25H2 four days later. The
second made it 23H2.

## Decision

A Windows version is supported while any edition of it is still in standard support. LTSC is not
such an edition (ADR-0079).

## Consequences

- In practice the Enterprise and Education dates decide. Windows 11 24H2 is the floor although its
  Home and Pro support ended on 2026-10-13.
- The installer looks at the build number and does not tell editions apart.
- The floor is the lowest build among the supported versions. Build numbers do not follow release
  dates: 26H1 is 28000 and the later 26H2 is 26300.
