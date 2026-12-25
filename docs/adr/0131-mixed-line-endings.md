# ADR-0131: A file with mixed line endings is saved with `\r\n` throughout

Status: proposed
Date: 2026-07-04
Issue: #29
Governs: crates/core/src/text.rs

## Context

ADR-0021 keeps one line ending for each file. Some files have both `\r\n` and `\n`. #29 asks for
tests that such endings are written back as they were ("LF/CRLF/mixed EOL written verbatim").

The code does something else. One `\r\n` anywhere makes it treat the whole file as `\r\n`, and a
save then writes that everywhere. A file with a thousand `\n` and a single `\r\n` comes back with a
thousand and one `\r\n`, although only one word was changed. The first version of the app did the
same. The status bar shows `CRLF` for such a file, and nothing says that a save will change it.

## Decision

To be decided. Either what the code does today is what we want, and the title above is the decision.
Or a file with mixed endings has to come back as it was, as #29 says, and the code is wrong.

## Consequences

- Today a small change to such a file changes many of its lines. In version control the whole file
  can look rewritten.
- Writing mixed endings back as they were means remembering the ending of each line, also while
  lines are added, removed and joined.
- A third way is to keep one ending but tell the user when a file has both.
