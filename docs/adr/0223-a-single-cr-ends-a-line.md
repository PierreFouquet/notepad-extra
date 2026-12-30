# ADR-0223: A single `\r` ends a line everywhere

Status: accepted
Date: 2026-12-25
Issue: #155, #235
Governs: crates/core/src/textops.rs, crates/iced/src/buffers.rs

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
- The text operations go by the text alone. They see the lines that a file with this text has when it
  is opened: a line ends at `\n`, at `\r`, at `\r\n` and at `\n\r`, and each of these is one ending.
- When lines change places, their texts move and the endings stay where they are. A line that is
  removed takes its own ending with it. So no ending is converted.

The maintainer's answer was the first sentence. Two parts of the rest go further, and a user can
notice them:

- **The endings stay in place.** After sorting a log with progress lines, `done` can stand behind a
  `\r`: `done\n30%\r20%\r` becomes `20%\n30%\rdone\r`. If each line took its ending along, a last line
  without one would need a new one. Removing a blank line before `done` can do it too, because the
  blank line takes its `\n` with it: `50%\r   \ndone\n` becomes `50%\rdone\n`.
- **An empty line next to a `\r` can be missed.** If Enter is pressed right before or right after a
  `\r`, the editor shows an empty line there. But the text now holds `\n\r` or `\r\n`, which is one
  ending. So the operations do not see that line, and it is gone when the file is opened again.

## Consequences

- The numbers in the status bar, in `Go to line` and beside the text are always the same.
- In a text with both kinds, an operation on lines can leave an empty line between a `\r` and a `\n`.
  The two are then one ending, and the empty line is gone when the file is opened again. If they are
  `\r\n`, an `LF` file also counts as `CRLF` from then on, and the next save changes every line ending.
  This can happen without an operation too, but far less often (#357).
- A search with a regular expression ends lines at `\r` too (ADR-0134).
- One place still ends lines at `\n` only: the question before a large file is opened. It takes a file
  with only `\r` for one very long line. With every key the words of that line are counted again
  (ADR-0048), so the question says that typing can be slow (#391).
- A single text shared by the core and the editor would make this simpler (#161).
