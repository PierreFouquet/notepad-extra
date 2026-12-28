# ADR-0008: File pickers are native, through rfd and the desktop portal

Status: accepted
Date: 2026-07-04
Issue: #25, #43, #131
Governs: crates/iced/Cargo.toml, crates/iced/src/main.rs, crates/iced/src/opening.rs, crates/iced/src/saving.rs

## Context

Open and Save as need a file picker. The `rfd` crate shows the system's own on Windows and macOS. On
Linux it offers two ways: GTK, or the desktop portal, a service that the desktop provides. GTK would
have to be there when the app is built, and avoiding exactly that was a goal of the native rewrite.

## Decision

File pickers come from `rfd`. On Linux it is built with only its `xdg-portal` feature.

## Consequences

- Nothing in C is compiled or linked for the pickers.
- On Linux they need the portal service, a portal for the desktop in use, and the library libdbus-1,
  all at run time. The packages have to name them, because no tool finds them (ADR-0087). Without
  them rfd falls back to the program zenity.
- The portal has no message dialogs, so questions are asked in the window (ADR-0007).
- `rfd`'s `wayland` feature stays off. It only ties a picker to the app's window, which the app does
  not do.
- If a system without a portal ever matters, `rfd` can be built with GTK, at the price of that build
  dependency.
