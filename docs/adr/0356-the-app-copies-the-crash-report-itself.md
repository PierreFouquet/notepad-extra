# ADR-0356: The app copies a crash report itself, and its message stays open

Status: accepted
Date: 2027-01-01
Issue: #711
Governs: crates/iced/src/failure.rs, crates/iced/windows_resource.rs

## Context

The message about a crash gets a button `Copy`. At that point the app may have no working window,
so iced cannot do the copying. On Linux a copied text belongs to the program that copied it, and can
be gone when that program ends. The tools that keep it, such as `wl-copy` and `xclip`, are often not
installed. A window of `zenity` with text to select has no button that copies.

## Decision

The app copies the text itself, with the code for the clipboard that iced brings along already. After
`Copy` the message stays open, and it says that the report has to be pasted before it is closed. Until
then the app is there and can hand out the text.

A crate of its own for this, `arboard`, and a second process that holds the text after the app has ended
were the other way. For a button that is hardly ever needed, that is too much.

## Consequences

- No new dependency, and no process stays behind.
- On Linux the copied text can be gone once the message is closed.
- Where the text cannot be copied without a window, `Copy` fails, and the message says so.
- That is so on Wayland, where a program can copy only while a window of its own has the focus.
  Through Xwayland, weston passes the text on and sway does not, and the app cannot tell which
  desktop does. So on a Wayland desktop it does not copy.
- `window_clipboard`, which iced uses, wants the handle of a display, so the app uses the crates below
  it: `clipboard_x11`, `clipboard-win` and `clipboard_macos`.
- Windows shows the labels `Copy` and `Close` only with common controls 6. `rfd` gets its feature for
  them, and the exe a manifest that asks for them. A build with another toolchain than Microsoft's
  has neither, shows `OK` and `Cancel`, and copies nothing.
