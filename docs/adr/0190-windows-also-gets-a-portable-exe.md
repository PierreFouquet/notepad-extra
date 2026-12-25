# ADR-0190: Windows also gets a portable .exe

Status: accepted
Date: 2026-07-12
Issue: #45
Governs: .github/workflows/release.yml, packaging/smoke-windows.ps1

## Context

The build makes one program file, and the `.msi` is a wrapper around it. The file also runs without
being installed. When this was decided, the `.msi` for Windows on Arm was still allowed to fail
(ADR-0193), and a release should have something for that chip in any case.

## Decision

Every release has the bare `.exe` next to the `.msi`, for both chips. It is downloaded and run,
without an installation.

## Consequences

- People who cannot or do not want to install something can use the app.
- It is not a fully portable version: the preferences are still written to the user's own folder on
  that PC (#24).
- It has no entry in the Start menu, no upgrade, and no check of the Windows version (ADR-0188).
- As a single file it has no room for the text of the licence. Its About panel names the licence and
  links to it.
- It must need nothing that is not part of Windows (ADR-0074).
