# ADR-0282: Packages are built on machines named by their version

Status: accepted
Date: 2026-12-28
Issue: #564
Governs: .github/workflows/release.yml, .github/workflows/packaging.yml

## Context

GitHub moves names such as `windows-latest` and `macos-latest` to a newer system whenever it decides
to. A release would then come from another machine than the one before it, without any change of
ours. ADR-0191 named the Windows machines by their version and left macOS out, so the `.dmg` for
Apple's own chips was still built on `macos-latest`.

## Decision

This replaces ADR-0191. The workflows that build the packages, for a test or for a release, name
every build machine by its version:

| Package | Machines |
| --- | --- |
| `.deb`, `.rpm`, AppImage | `ubuntu-22.04`, `ubuntu-22.04-arm` (ADR-0086) |
| `.msi`, `.exe` | `windows-2025`, `windows-11-arm` |
| `.dmg` | `macos-26` for Apple's own chips, `macos-15-intel` for Intel |

The package tests on Windows run on the machines named for Windows too.

The tests of the code in `native-ci.yml` keep the `latest` names on purpose. Nothing that users
download comes from there, and they show early what a newer system changes.

## Consequences

- A newer machine is a separate change, which the package tests then check.
- Each of these machines has an end. GitHub announces it months ahead in actions/runner-images, and
  shortly before it, makes jobs fail for some hours to warn. We have to notice that ourselves.
- The weekly check of the supported systems does not watch GitHub's machines. The one date it knows
  is that of `ubuntu-22.04` (ADR-0081). #620 tracks the end of `macos-15-intel`, on 29 November 2027.
