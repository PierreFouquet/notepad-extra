# ADR-0091: The macOS app is signed ad hoc, not with a paid certificate

Status: accepted
Date: 2026-12-24
Issue: #188, #110
Governs: packaging/build-macos.sh, packaging/smoke-macos.sh

## Context

The app in v0.6.0 was not signed as a whole. On Apple silicon the linker signs the program file
alone, and macOS takes that for a broken signature. It called every downloaded copy "damaged", and
offered only to move it to the Trash.

A first start without any warning needs an Apple Developer ID and a check by Apple called
notarization. That costs money, and #110 had settled on "Ship unsigned for now".

## Decision

The build seals the whole app with an ad hoc signature, which names no developer.

## Consequences

- macOS still blocks the first start of each download, but now as an app from an unknown developer.
  The user can allow it under System Settings, Privacy & Security, Open Anyway. The README explains
  how.
- The package test verifies the signature on the app from the `.dmg`. It cannot go through that
  first dialog, which only a person can answer.
- Paying for a Developer ID is the maintainer's decision. Only that would remove the step.
