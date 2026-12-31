# ADR-0159: There is no menu bar

Status: accepted
Date: 2026-07-08
Issue: #39
Governs: crates/iced/src/main.rs, crates/iced/src/toolbar.rs

## Context

#39 asked for menus and shortcuts, with a native menu bar from the crate `muda` or one drawn by the
app. `muda` can put a menu bar into a Linux window only if GTK made that window. iced's windows come
from winit, so on Linux there would have been no menu bar at all. On Windows it would also have
needed `unsafe` code. iced has no menu bar widget, so we would have to build one from buttons and
floating lists.

## Decision

The app has no menu bar. Its actions are buttons and dropdowns in the toolbar, and the common ones
have a shortcut. Drawing a menu bar was planned at first and then dropped for the time being.

## Consequences

- No new dependency, no `unsafe` code, and the same interface on every system.
- On a Mac, the library that opens the window adds a small standard menu with Hide and Quit. Its
  Quit may skip the question about unsaved changes (#217).
- The toolbar has to hold everything, so it is wide and wraps in a small window (ADR-0056).
- If users miss a menu bar, #39 can be opened again. It would then be one drawn by the app. `MenuBar`
  from the crate `iced_aw` is the first thing to try, because iced has no menu bar of its own. Version
  0.14.1 still lacks two things that we need: it works with the mouse only, so not even Escape closes
  a menu, and a right-click beside an open menu does not close it (#292). With only its `menu`
  feature, it brings three new crates, which ADR-0096 allows only if they cannot be avoided.
