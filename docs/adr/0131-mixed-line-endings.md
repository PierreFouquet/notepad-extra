# ADR-0131: A file with mixed line endings is saved with `\r\n` throughout, and the app says so

Status: accepted
Date: 2026-12-25
Issue: #29, #298
Governs: crates/core/src/text.rs

## Context

ADR-0021 keeps one line ending for each file. Some files have both `\r\n` and `\n`. #29 asks for
tests that such endings are written back as they were ("LF/CRLF/mixed EOL written verbatim").

The code does something else. One `\r\n` anywhere makes it treat the whole file as `\r\n`, and a
save then writes that everywhere. A file with a thousand `\n` and a single `\r\n` comes back with a
thousand and one `\r\n`, although only one word was changed. The first version of the app did the
same. The status bar shows `CRLF` for such a file, and nothing says that a save will change it.

## Decision

The whole file is saved with `\r\n`, and the app tells the user when a file has both kinds. Where it
says so is worked out in the spec. Today it says nothing (#298).

The other choice was to write each ending back as it was, as #29 says. The app would then have to
remember the ending of each line, even while lines are added, removed and joined.

## Consequences

- A small change to such a file changes many of its lines. In version control the whole file can look
  rewritten. The user knows it before saving, once #298 is done.
- The core keeps one line ending for each file (ADR-0021).
- Somebody who needs both kinds in one file cannot edit it with this app.
