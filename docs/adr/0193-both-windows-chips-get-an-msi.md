# ADR-0193: Windows on Arm gets its own .msi, built with WiX 3

Status: accepted
Date: 2026-12-24
Issue: #124
Governs: crates/iced/wix/main.wxs, packaging/build-windows.ps1, packaging/tool-versions.env, .github/workflows/packaging.yml

## Context

Up to version 0.6.0 there was an installer for x86-64 only. On Arm its build was allowed to fail,
because WiX 3 was thought not to support that chip. #124 listed the ways out: WiX 4 or 5, which
cargo-wix does not drive, another kind of installer such as MSIX, or no installer and only the
portable `.exe`.

The cause turned out to be smaller. WiX 3.14 can build packages for Arm. It was only not installed
on GitHub's Arm machines.

## Decision

Both chips get an `.msi` from the same definition and the same tool, cargo-wix with WiX 3.14.1. The
build downloads WiX itself (ADR-0085). A missing `.msi` fails the build.

## Consequences

- The package asks for Windows Installer 5.0, the least an Arm package needs. Every Windows since 7
  has it.
- WiX 3.14.1 is the last of the 3.x line. A newer WiX needs another tool than cargo-wix, or a
  cargo-wix that has moved on.
- WiX 3 gets no more fixes, also none for security. The maintainer decided on 28 December 2026 to
  stay with it until cargo-wix supports a newer one (#567).
- If you had installed the x86-64 `.msi` on an Arm machine, you can install the new one over it.
