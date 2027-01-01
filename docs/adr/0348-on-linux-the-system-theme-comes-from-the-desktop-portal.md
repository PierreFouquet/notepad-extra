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
- Tried on Linux under X11 with a stand-in for the portal on a private session bus: the app starts
  dark or light as it says, and follows while it runs. With no portal it starts light. Wayland, a real
  desktop, Windows and a Mac have not been tried.
- `cargo audit` calls the releases of `zbus_names`, `zvariant` and `zvariant_derive` that come with
  this unmaintained. That is a warning, and no vulnerability. `zbus` is at least 5.19.3, as older
  releases have some.
- iced 0.14 forgets the system's theme when it opens the window, and learns it again from the portal's
  first answer. If that answer came before the window, the app would be light until the system
  changes. It did not in 30 starts.
- On a Mac, iced learns of no change while the app has its own light or dark theme. If the computer
  changes then, and `System` is chosen after it, the app can show the old theme until the next change.
  This is read from the code of iced and winit.
