# ADR-0074: The Windows exe carries its own C runtime

Status: accepted
Date: 2026-12-24
Issue: #184
Governs: .cargo/config.toml

## Context

By default a Rust program for Windows loads `VCRUNTIME140.dll`. That file belongs to the Visual C++
Redistributable, not to Windows. The installer of v0.6.0 neither brought it nor asked for it, so on
a PC without it the app ended with the error `0xC0000135` before `main` ran. No test noticed,
because GitHub's machines have Visual Studio, and the file with it.

## Decision

The C runtime is linked into the exe (`-C target-feature=+crt-static`) in every Windows build, for
x86-64 and for Arm.

## Consequences

- The exe needs only libraries that are part of Windows. The portable `.exe` works as a single file.
- The setting is in `.cargo/config.toml`, so it also applies to a build on a developer's PC. A
  `RUSTFLAGS` environment variable replaces it without a warning.
- A test fails on Windows when the setting is lost, and the package test takes the runtime away
  before it starts the app (ADR-0093).
