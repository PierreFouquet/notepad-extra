# ADR-0186: The Windows builds are not signed

Status: accepted
Date: 2026-07-12
Issue: #110
Governs: crates/iced/wix/main.wxs, packaging/build-windows.ps1, README.md, .github/release-downloads.md

## Context

Windows warns about a program from the internet whose maker it does not know. Avoiding that takes a
certificate that has to be paid for. #110 asked whether to buy one for Windows and one for macOS,
the only thing in the plan for releases that costs money.

## Decision

The `.msi` and the `.exe` are released without a signature for now. ADR-0091 is the same decision
for macOS.

## Consequences

- Windows shows "Windows protected your PC" for each download. The user has to choose More info,
  then Run anyway. The README and the text under each release say so.
- Where Smart App Control is on, there is no such button. It blocks an unsigned app that Microsoft
  does not know.
- Buying a certificate is the maintainer's decision.
