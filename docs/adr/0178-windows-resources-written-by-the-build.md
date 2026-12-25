# ADR-0178: The build writes the Windows exe's icon and version details itself

Status: accepted
Date: 2026-12-24
Issue: #193
Governs: crates/iced/build.rs, crates/iced/windows_resource.rs

## Context

Windows takes an app's icon, name and version from the exe file. Ours had none, so Explorer showed a
blank icon and Task Manager only the file name. The linker embeds them from a `.res` file. The
resource compiler of the Windows SDK makes such a file from a script, and there are crates for it
too.

## Decision

`build.rs` writes the `.res` file itself.

## Consequences

- No new dependency, which would have served a single system (ADR-0096), and no tool that has to be
  found on the build machine.
- We have to know the format. It is short and has not changed since Windows NT.
- A test compares the file with what `llvm-rc` makes of the same input. It runs on every system, and
  the Windows package check reads the icon and the version back from the finished exe.
