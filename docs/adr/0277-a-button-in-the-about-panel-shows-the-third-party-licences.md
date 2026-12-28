# ADR-0277: A button in the About panel shows the third-party licences

Status: accepted
Date: 2026-12-27
Issue: #204
Governs: crates/core/src/app/opening.rs, crates/iced/build.rs, crates/iced/src/licences.rs

## Context

The portable `.exe` is a single file, so `THIRD-PARTY-LICENSES.txt` cannot lie next to it, and the
app never uses the network (ADR-0001). The text is about 840 KB, and less than 100 KB compressed.

The choices are:

- a button in the About panel that opens the text in a new tab,
- the portable program released as a `.zip` with both licence files, as the AppImage is released in a
  `.tar.gz` (ADR-0089). That is simple, but ADR-0190 wants a bare `.exe`.
- a command line option that writes the text out, which suits a program without a console badly (#185)
  and which nobody would find,
- a second file in the release, which a user who passes on the program leaves behind.

## Decision

The file is built into the program, compressed, and the About panel gets a button, "Third-party
licenses", next to "License". It opens the text in a new, unchanged tab, in all builds. The tab is
called `THIRD-PARTY-LICENSES.txt`, although no file belongs to it, as in the picture that the
maintainer accepted. That is the one exception to ADR-0040. The row of buttons wraps in a narrow
window.

## Consequences

- The program grows by about 100 KB (103,512 bytes on Linux, 96 KB of them the compressed text).
  Nothing is unpacked before the button is pressed.
- While the tab is open it costs what any file of this size costs: in a release build, the file of
  839 KB took 1.15 to 1.36 s to open, and the app's memory went from 30 to 307 MB.
- The unpacker is already in the program: `flate2` comes with syntect.
- A build step compresses the file, so no compressed copy of it is in the repository.
