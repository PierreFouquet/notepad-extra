# ADR-0077: A dead Wayland display is ignored in favour of X11

Status: accepted
Date: 2026-12-24
Issue: #192
Governs: crates/iced/src/display.rs

## Context

winit uses Wayland whenever `WAYLAND_DISPLAY` is set. If nothing answers there, it fails and does
not try X11. The variable can outlive the display it names: a user's systemd and D-Bus sessions keep
the environment of an earlier login and hand it to whatever they start. With such a leftover, the
app did not open in a working X11 desktop (Cinnamon on LMDE 7), while GTK and Qt programs fall back
to X11.

## Decision

At startup, if an X11 display is named as well, the app checks whether something answers at the
Wayland display. If nothing does, the app starts itself again without the variable and with the same
files to open.

It starts again because it cannot switch in any other way. Changing the environment of a running
process is `unsafe`, which this crate forbids, and iced does not pass on winit's own setting to
choose X11.

## Consequences

- A session with a live Wayland display is not affected.
- It cannot go round in circles, because the second start no longer has the variable.
- Without X11 there is nothing to fall back to, and the start fails with winit's own message
  (ADR-0075).
- If winit one day falls back to X11 itself, this can go.
