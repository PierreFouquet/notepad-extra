# ADR-0276: The About panel of the portable .exe can save the licence texts

Status: proposed
Date: 2026-12-27
Issue: #204
Governs: none

## Context

The portable `.exe` is a single file, so `THIRD-PARTY-LICENSES.txt` cannot lie next to it, and the app
never uses the network (ADR-0001). The texts are about 740 KB, and 70 KB compressed with gzip.

The choices are:

- the About panel gets a button that opens the texts in a new tab,
- a command line option that writes them out, which a program without a console on Windows cannot do
  well (the app has no console, #185), and which nobody would find,
- a second file in the release, next to the `.exe`, which a user who passes on the program leaves
  behind.

## Decision

The file is built into the program, compressed, and the About panel gets a button, "Third-party
licences", that opens it in a new, unchanged tab. All builds get it, not only the portable one.

## Consequences

- The program grows by about 70 KB. Nothing is read or unpacked before the button is pressed.
- The unpacker is already in the program: `flate2` comes with syntect.
- The About panel gets a new element, so it needs a picture and the maintainer's yes first.
- The file that is built in has to be compressed, by a build step or a committed `.gz`.
