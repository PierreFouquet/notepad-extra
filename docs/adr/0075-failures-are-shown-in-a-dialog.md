# ADR-0075: A failed start or a crash is shown in a dialog

Status: accepted
Date: 2026-12-24
Issue: #187
Governs: crates/iced/src/failure.rs

## Context

iced and winit panic when the app cannot open a display, load a system library or create its window.
The message goes to stderr. An app started from a menu, an icon or an installer has no terminal, and
a Windows release has no console at all (ADR-0073). All the user sees is that nothing happens. The
same is true of a crash later on.

## Decision

The whole app runs inside one function that catches an error or a panic. It leaves the reason on
stderr, shows it in a native error dialog together with the address to report it, and ends with a
failing exit code. This is the exception to ADR-0007: such an app has no working window left to say
it in.

## Consequences

- A script sees the same exit code as without the dialog: 101 after a panic, as Rust itself gives.
- It works only because panics unwind (ADR-0076).
- Not everything is caught. A panic on another thread ends that thread and is only written to
  stderr. On macOS, a panic while the system itself asks for a redraw ends the app at once, and
  macOS shows its own dialog.
- The address is plain text and not a link, since the app never uses the network (ADR-0001).
- Which dialog Linux shows is ADR-0172.
