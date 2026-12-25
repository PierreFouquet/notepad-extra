# ADR-0189: The .msi does not check Windows Server

Status: accepted
Date: 2026-10-10
Issue: #135
Governs: crates/iced/wix/main.wxs

## Context

The floors list the versions of Windows for PCs. Windows Server has versions, build numbers and
support dates of its own, and it is on no list here. The same `.msi` can be installed there, and
GitHub's x86-64 Windows machines, which test it, run Windows Server 2025.

## Decision

The installer's check applies to Windows for PCs only. On a server it installs without looking at
the build number.

## Consequences

- An old Windows Server gets the app without a warning, although nobody tests it there.
- Windows Server 2025 can stand in for the x86-64 Windows 11 that GitHub does not offer
  (`docs/supported-systems.md`).
