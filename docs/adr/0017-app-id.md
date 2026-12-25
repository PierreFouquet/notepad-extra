# ADR-0017: The app id is io.github.PierreFouquet.NotepadExtra

Status: accepted
Date: 2026-07-03
Issue: #15, #95
Governs: crates/iced/src/main.rs, crates/iced/Cargo.toml, packaging/linux

## Context

An app id ties together a window, its menu entry, its icon and its package. The first one,
`com.notepad-extra`, was not valid: nobody here owns that domain, and D-Bus and AppStream do not
allow the hyphen. On macOS the id is also the bundle identifier, so to an existing install a new id
looks like a new app. It could be changed once, before any store or distribution had it.

## Decision

The id is `io.github.PierreFouquet.NotepadExtra`, the same everywhere: the desktop entry and its
icons, the AppStream metadata, the macOS bundle and the Linux window.

## Consequences

- It is not changed again.
- On Linux the window reports the id itself. Wayland desktops find the icon and group the windows by
  comparing it with the name of the desktop entry, and they ignore the icon a window sets. Without
  it, winit reports the program's name, and the app shows up as an unknown one.
- Flatpak requires the same id (#91).
- Windows and macOS take the app's identity from the program or the bundle, so the window sets
  nothing there.
