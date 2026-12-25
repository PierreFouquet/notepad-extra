# ADR-0187: The .msi reads the Windows build number from the registry

Status: accepted
Date: 2026-10-10
Issue: #135
Governs: crates/iced/wix/main.wxs

## Context

The installer has to refuse a Windows below the floor (ADR-0188). Windows Installer has two
properties for this, `VersionNT` and `WindowsBuild`. Their documentation ends at Windows 8.1, with
the values 603 and 9600. A program that does not declare a newer Windows is told that it runs on the
last one it declares. So neither property can express a floor of Windows 11.

## Decision

The installer reads the real build number from the registry, the value `CurrentBuildNumber` under
`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`, and compares it with the floor's build.

## Consequences

- If the value is missing, the comparison is false and Setup refuses, instead of installing on a
  system it knows nothing about.
- `CurrentBuild` in the same place is equal on today's Windows. It is not used, because older
  releases kept placeholder text in it.
- The number is written in exactly one place in the installer, so that a test can compare it with
  `packaging/support-floors.toml`.
