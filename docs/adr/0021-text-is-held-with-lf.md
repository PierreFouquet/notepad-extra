# ADR-0021: Text is held with `\n`; the file's own line ending returns on save

Status: accepted
Date: 2026-07-04
Issue: #29
Governs: crates/core/src/text.rs, crates/core/src/document.rs

## Context

Files from Windows end their lines with `\r\n`, most others with `\n`. A file must not change from
one to the other because it was opened here. Search, undo, counting and positions would all have to
know both endings if the text were held as it is in the file.

## Decision

A load turns every `\r\n` into `\n` and remembers which ending the file had. The text in memory uses
`\n` only. A save puts the file's own ending back. A new document gets `\n`.

## Consequences

- A file whose lines all end in the same way is written back byte for byte.
- Only loading and saving know about line endings. The rest of the core sees `\n`.
- A `\r` on its own, as in files from the classic Mac OS, is not converted. It stays in the text,
  and pasted text can bring a `\r` too. ADR-0027 says what follows from that.
- A file that mixes both endings is the open question in ADR-0131.
- The line ending and the encoding are independent of each other. Changing the encoding leaves the
  line ending alone.
