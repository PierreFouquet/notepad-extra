# ADR-0087: Libraries opened at run time are listed by hand

Status: accepted
Date: 2026-07-12
Issue: #43, #131, #186
Governs: crates/iced/Cargo.toml, packaging/smoke-linux.sh

## Context

Packaging tools find out what a Linux program needs by looking at the libraries it is linked to. Our
program opens most of its libraries only while it runs: winit those for X11, Wayland and the
keyboard, and rfd `libdbus-1` for the file dialogs. No tool sees those. A missing one gives a
package that installs and an app that does not start.

## Decision

The `.deb` and the `.rpm` name these libraries in lists written by hand. The tools add the linked
ones.

## Consequences

- When a crate is added or updated, check whether it opens a library at run time. If it does, add
  the library to both lists, to the README's prerequisites and to the test.
- `libX11-xcb` was missing for two releases. Most desktops have it for other reasons, and the
  package test had brought it along itself. That is why the display servers now run outside the
  tested container (ADR-0093).
- That test finds only what a start needs. `libdbus-1` is opened with the first file dialog, so only
  `both_linux_packages_declare_every_library_opened_at_runtime` guards it.
- fontconfig is on the list for its configuration files, which cosmic-text reads.
- The AppImage has no such list. It counts on the desktop to have these libraries.
