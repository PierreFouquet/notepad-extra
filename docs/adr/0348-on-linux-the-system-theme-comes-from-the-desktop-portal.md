# ADR-0348: On Linux the system theme comes from the desktop portal

Status: accepted
Date: 2027-01-01
Issue: #87
Governs: crates/iced/Cargo.toml

## Context

The window library, winit, tells the app on Windows and on a Mac whether the system is light or dark,
and when that changes. On Linux it says nothing, on X11 and on Wayland. iced can ask the desktop
portal there, with its feature `linux-theme-detection`. The other ways were no `System` on Linux, or
code of our own that talks to the portal.

## Decision

We switch on iced's feature `linux-theme-detection`. It asks the desktop portal on the computer over
D-Bus, through the crates `mundy` and `zbus`, which are written in Rust. It uses no network.

## Consequences

- `System` works on Linux, also while the app runs.
- The build gets more crates, so the licence list, the dependency lists and the fuzz lockfile change.
- A start waits up to 200 ms for the portal to answer.
- Without a portal, or if it has no preference, the app is light.
- None of this has been tried yet.
