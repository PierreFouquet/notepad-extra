# ADR-0181: Packaging tools are compiled from source, not downloaded ready-made

Status: accepted
Date: 2026-07-12
Issue: #44, #45, #145
Governs: packaging/build-linux.sh, packaging/build-macos.sh, packaging/build-windows.ps1

## Context

`taiki-e/install-action` offers a ready-made cargo-deb. It needs glibc 2.39, and the Linux packages
are built on a machine with 2.35 on purpose (ADR-0086), so it did not start there. The action does
not know cargo-generate-rpm at all.

## Decision

The build scripts install the cargo add-ons with `cargo install --locked`, which compiles them on
the machine that uses them.

## Consequences

- They run on any machine that can build the app.
- The first build on a fresh machine takes longer.
- linuxdeploy, the AppImage runtime and WiX are not cargo add-ons. They are downloaded and checked
  against a checksum (ADR-0085).
