# ADR-0188: Only the .msi and the macOS app refuse an old system

Status: accepted
Date: 2026-10-10
Issue: #135
Governs: crates/iced/wix/main.wxs, crates/iced/Cargo.toml, docs/supported-systems.md

## Context

The floors (ADR-0078) say where the app is supported. Whether a package also refuses to run or
install below them is a separate question, and the answer depends on what each format offers. An
installer can check, and a macOS app can declare the oldest system it opens on. The portable `.exe`
is a bare program.

## Decision

The `.msi` refuses a client version of Windows below the floor and says why. The macOS app declares
the floor as `LSMinimumSystemVersion`, and macOS refuses to open it on anything older. The portable
`.exe` and the Linux packages have the same floors, but nothing enforces them there.

## Consequences

- On Linux the floors are what the packages are built for and tested on. An older or unlisted
  distribution may work if its glibc is new enough.
- Somebody who starts the portable `.exe` on an old Windows gets no explanation from us.
- Repairing, changing and removing an installed app always works, also when the floor has moved past
  that Windows. An upgrade is checked like a new install.
