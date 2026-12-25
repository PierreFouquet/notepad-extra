# ADR-0086: Linux packages are built on the oldest supported glibc

Status: accepted
Date: 2026-10-10
Issue: #44, #135
Governs: .github/workflows/packaging.yml, .github/workflows/release.yml, packaging/build-linux.sh

## Context

A Linux program runs only where glibc, the system's C library, is at least as new as on the machine
that built it. A package built on GitHub's newest Linux machine would not start on older releases
that are still supported (ADR-0078).

## Decision

The `.deb`, `.rpm` and AppImage are built on the machine whose glibc is the lowest among the
supported releases. Today that is Ubuntu 22.04 with glibc 2.35.

## Consequences

- One build of each package runs on every supported distribution, and the AppImage on any other with
  that glibc or a newer one.
- The `.deb` asks for a low version of `libc6` without any setting, because cargo-deb reads it from
  the program.
- The build machine and the floor belong together. A test checks that both workflows use the machine
  the floors file names. ADR-0081 says when they move.
- Tools for the build must run on that old machine too (ADR-0181).
