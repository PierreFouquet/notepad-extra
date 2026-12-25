# ADR-0184: Linux packages are also opened from the menu of real desktops

Status: accepted
Date: 2026-12-24
Issue: #190
Governs: packaging/smoke-desktop.sh, packaging/smoke-matrix.sh, .github/workflows/packaging.yml

## Context

Starting a package on a bare display server shows that it declares what it needs. A desktop adds
more: a window manager that decides where a window appears and whether it does, a settings service
that tells the toolkit the scale and the theme, and a menu that starts the app without a terminal.

## Decision

The popular desktops are started for real, each in a container, and the app is opened from its menu
entry the way a click does. On X11 these are Cinnamon, GNOME, KDE Plasma, LXQt, MATE and Xfce, on
Wayland Cinnamon, GNOME, KDE Plasma and Sway.

## Consequences

- The test also fails when the menu entry is hidden from some desktops.
- Most desktops run on the newest supported Debian. GNOME on X11 needs Debian 13, the last one that
  has it. The newest Fedora adds the newest GNOME and Plasma on Wayland.
- Only the installed package is tested this way, on x86-64. The AppImage has no menu entry.
