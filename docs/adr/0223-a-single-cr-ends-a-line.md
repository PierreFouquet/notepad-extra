# ADR-0223: A single `\r` ends a line everywhere

Status: accepted
Date: 2026-12-25
Issue: #155, #235
Governs: crates/core/src/textops.rs, crates/iced/src/main.rs

## Context

Files from the classic Mac OS end their lines with a single `\r`. The app keeps it (ADR-0021), and
the editor shows every such line on its own. But the core knew only `\n`. For a file with three lines
on the screen, the status bar said `1 lines`, `Go to line` could not reach the second one, and
sorting changed nothing.

The core could also have turned each `\r` into `\n` when a file is opened. But then a file that mixes
the two would come back changed from a save, and ADR-0021 rules that out.

## Decision

A single `\r` ends a line everywhere, as the editor already shows it: in the status bar, in
`Go to line` and in the text operations.

- If the text holds a `\r`, the status bar and `Go to line` use the lines that the editor has. The
  core cannot work them out, because they depend on how the text came about (ADR-0027). Without a
  `\r`, the core's index of line starts gives the same numbers and is used as before.
- The text operations go by the text alone. For them a line ends at `\n`, at `\r`, and at `\r\n`,
  which is one ending. When lines change places, their texts move and the endings stay where they
  are, so no ending is converted.

## Consequences

- The numbers in the status bar, in `Go to line` and beside the text are always the same.
- The operations and the screen can still disagree in two rare cases. If Enter is pressed right
  after a `\r`, the editor shows an empty line, but the text now holds `\r\n`, which is one ending.
  And in a file just opened, the editor takes `\n\r` as one ending, while the operations see two,
  with an empty line between them. Knowing `\n\r` too would mean reading every run of endings from
  its start.
- In a text with both kinds, an operation can put an empty line between a `\r` and a `\n`. The two
  are then one `\r\n`, and the empty line is gone when the file is opened again. The same happens
  without an operation (#357).
- In a search with a regular expression, `^` and `$` still know only `\n`.
- A single text shared by the core and the editor would make this simpler (#161).
