# ADR-0217: The program and its download files are called notepad-extra

Status: accepted
Date: 2026-07-24
Issue: #46, #95, #123
Governs: crates/iced/Cargo.toml, packaging

## Context

The app lives in the crate `notepad-iced`, so cargo built a program of that name, while the menu
entry and the manual page expected `notepad-extra`. The AppImage was the odd one out among the
downloads: `Notepad_Extra-x86_64.AppImage`, a name that linuxdeploy takes from the menu entry. It
had no version, so you could not tell which one you had downloaded.

## Decision

The program is `notepad-extra` on every system, and so are the packages. The name of every download
file starts with `notepad-extra` and holds the version and the processor.

## Consequences

- The crate keeps the name `notepad-iced`. It is never shown to users.
- An AppImage has no package manager that could name its version, so the file name has to.
- What people see in menus and in the title bar is `Notepad Extra`, with a space.
