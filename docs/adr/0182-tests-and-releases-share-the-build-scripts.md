# ADR-0182: Tests and releases build the packages with the same scripts

Status: accepted
Date: 2026-07-12
Issue: #44, #45, #145
Governs: packaging, .github/workflows/packaging.yml, .github/workflows/release.yml

## Context

`packaging.yml` builds the packages to test them, and `release.yml` builds them to publish them. If
each had its own commands, the packages that were tested would not be the ones that users get.

## Decision

Both workflows call the same scripts: `packaging/build-linux.sh`, `packaging/build-macos.sh` and
`packaging/build-windows.ps1`. The workflows hold no build commands of their own. The Windows script
came last, on 2026-12-24. Until then its commands were written out in both.

## Consequences

- What ships is built the way it was tested. It is not the same file, because the release builds
  again.
- A developer can build every package of their own system with one command.
- The machines and the rule about a failed AppImage (ADR-0090) are still written in both workflows
  and have to be kept alike.
