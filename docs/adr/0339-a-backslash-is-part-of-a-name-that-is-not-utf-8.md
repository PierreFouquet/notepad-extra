# ADR-0339: A `\` is part of a file name that is not UTF-8, except on Windows

Status: proposed
Date: 2027-01-01
Issue: #515
Governs: crates/core/src/text.rs, crates/core/src/document.rs

## Context

ADR-0040 splits a path at `/` and at `\` on every system. In Shift_JIS, Big5 and GBK, the second byte
of some letters is the byte of `\`. A file name in one of them was cut in the middle of a letter, and
the file could lose its language.

## Decision

This takes the place of ADR-0040. The title is the file name without its folder, in the tab and in the
window. A document without a file is called Untitled. The shell adds the mark for unsaved changes and
the name of the app.

`/` and `\` both separate folders. But on Linux and macOS, if the part of a path after its last `/` is
not valid UTF-8, a `\` in it is part of the name. That holds for the shown name and for the language.

## Consequences

- Names in Shift_JIS, Big5 and GBK are no longer cut off.
- A Windows path that is shown on Linux is text, so it still shows only its file name.
- Two files with the same name in different folders look the same.
