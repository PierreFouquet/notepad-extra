# ADR-0012: Every shipped build can run plugins

Status: accepted
Date: 2026-07-08
Issue: #6, #25
Governs: none

## Context

Running scripts adds Rhai and the crates it needs to the app, and each of them is more work for a
distribution to package (#17). A smaller build without scripts, for the distributions that find this
hard, was considered.

## Decision

There is no smaller build. Every package has the same features: `.deb`, `.rpm`, AppImage, Flatpak,
`.msi` and `.dmg`. The Cargo feature that switches scripts off may exist for development and CI, but
nothing built that way is given to users.

## Consequences

- A plugin that works for one user works for all of them, whatever their system.
- Rhai's crates become part of the packaging work for each distribution. Any that Debian does not
  have yet must be packaged there first.
- Not built yet. #6 tracks it.
