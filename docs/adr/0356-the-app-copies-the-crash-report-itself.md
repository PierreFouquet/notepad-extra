# ADR-0356: The app copies a crash report itself, and on Linux a second process holds the copy

Status: proposed
Date: 2027-01-01
Issue: #711
Governs: crates/iced/src/failure.rs

## Context

The message about a crash gets a button `Copy`. At that point the app may have no working window,
so iced cannot do the copying. On Linux a copied text belongs to the program that copied it, and can
be gone when that program ends. The tools that keep it, such as `wl-copy` and `xclip`, are often not
installed. A window of `zenity` with text to select has no button that copies.

## Decision

The app copies the text itself with the crate `arboard`, which is pure Rust and needs no window. On
Linux it starts itself once more, hands that process the text, and ends as before. The second
process holds the text until something else is copied, and then ends. Windows and macOS keep a
copied text by themselves.

## Consequences

- A new dependency (ADR-0096), with its licence texts and distro lists.
- On Linux a process without a window can stay in the background until the next copy or the end of
  the session.
- The exit code of the app stays what ADR-0075 says, because the app does not wait for that process.
- On a Wayland desktop without the protocol for clipboard tools, such as GNOME, the copy goes
  through X11. Without X11 there, `Copy` fails and the message says so.
