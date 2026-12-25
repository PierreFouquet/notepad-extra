# ADR-0172: On Linux the app starts a dialog program itself

Status: accepted
Date: 2026-12-24
Issue: #187
Governs: crates/iced/src/failure.rs

## Context

ADR-0075 shows a failed start or a crash in a dialog. Windows and macOS offer one that a program can
call. Linux does not. rfd, the library that opens our file pickers (ADR-0008), shows a message there
by starting the program `zenity`, and gives up if it is missing. GNOME and Cinnamon bring `zenity`
along. A KDE desktop has `kdialog` instead, so there a failed start stayed as silent as before.

## Decision

On Linux the app starts the dialog program itself. It tries `zenity`, then `kdialog`, then
`notify-send`, until one has shown the message. Windows and macOS keep the dialog of rfd.

## Consequences

- `zenity` serves the desktops built on GTK (GNOME, Cinnamon, Xfce, MATE), and `kdialog` serves KDE.
- The notification comes last, because it holds less text and is easier to miss. Nearly every
  desktop can show one.
- With none of the three, the reason is only on stderr. Desktops started by systemd keep that in the
  user's journal.
- A program that cannot open its window ends in an error, and so does one that the user closes
  without its button. Only the time tells them apart: an error within one second counts as not
  shown, and the next program is tried.
