# ADR-0092: The .msi also replaces an install of the same version

Status: accepted
Date: 2026-12-24
Issue: #195
Governs: crates/iced/wix/main.wxs, packaging/smoke-windows.ps1

## Context

Windows Installer compares version numbers only. Two builds of the same version are two different
products to it. A test build of 0.6.0 installed over the released 0.6.0 left two entries called
Notepad Extra under Installed apps.

## Decision

The installer allows an upgrade from the same version (`AllowSameVersionUpgrades`).

## Consequences

- A test build replaces the release it is meant to fix, and the release replaces the test build.
- Setup is not told to overwrite files of an equal version by force. The fear was that it would skip
  the exe, but the package test shows that it does not.
- That test installs over the last release and over another build of the same version, and looks for
  exactly one entry and the new exe.
