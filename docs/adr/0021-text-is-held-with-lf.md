# ADR-0021: Text is held with `\n`; the file's own line ending returns on save

Status: accepted
Date: 2026-07-04
Issue: #29
Governs: crates/core/src/text.rs, crates/core/src/document.rs, crates/iced/src/main.rs, crates/iced/src/saving.rs

## Context

Files from Windows end their lines with `\r\n`, most others with `\n`. A file must not change from
one to the other because it was opened here. Search, undo, counting and positions would all have to
know both endings if the text were held as it is in the file.

## Decision

A load turns every `\r\n` into `\n` and remembers which ending the file had. The text in memory uses
`\n` only. A save puts the file's own ending back. A new document gets `\n`.

## Consequences

- A file whose lines all end in the same way is written back byte for byte.
- Loading, pasting and saving convert line endings. The rest of the core sees `\n`. A paste
  turns every `\r\n` into `\n` as a load does, before the editor gets the text.
- A `\r` on its own, as in files from the classic Mac OS, is not converted, neither in a file nor in
  pasted text. It stays in the text, and ADR-0027 and ADR-0223 say what follows from that.
- What happens to a file that mixes both endings is in ADR-0131.
- The line ending and the encoding are independent of each other. Changing the encoding leaves the
  line ending alone.
