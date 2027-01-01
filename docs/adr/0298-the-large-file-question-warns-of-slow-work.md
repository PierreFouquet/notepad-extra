# ADR-0298: Files of 500,000 lines or 32 MiB ask first, and the question warns that work may be slow

Status: accepted
Date: 2026-12-31
Issue: #162, #102, #126, #148, #210
Governs: crates/iced/src/large_file.rs, crates/iced/src/opening.rs, crates/iced/src/questions.rs

## Context

The app asked before it opened a file of 50,000 lines or more, of 8 MiB or more, or with a line of 500 KB or
more, because opening it took seconds and up to several GB of memory (ADR-0048). Since only the lines on screen
are laid out (ADR-0296), that is over. Measured in a release build on a fast computer, with lines of 65 bytes:

| Lines | Size | Memory | A key |
| --- | --- | --- | --- |
| 200,000 | 12 MB | 140 MB | 20 to 30 ms |
| 500,000 | 33 MB | 270 MB | 30 to 55 ms |
| 1,000,000 | 66 MB | 490 MB | 20 to 60 ms |
| 5,000,000 short ones | 39 MB | 1.5 GB | 90 to 100 ms |

The times are from the key to the changed window. With wrapping on, a key takes 45 to 60 ms at 500,000 lines. A
new line at the top takes longer: 55 ms at 500,000 lines, 90 ms at 1,000,000, and 0.4 s at 5,000,000.

In a line of 500 KB, a key takes 0.2 to 0.3 s, because the line is laid out as a whole.

The question also warned about files with a lone `\r` at the end of each line, which the core takes for one long
line. A key in such a file no longer costs more than in any other (#703, #704).

## Decision

The app asks before it opens a file of 500,000 lines or more, of 32 MiB or more, or with a line of 500,000 bytes
or more. The question says which of these it was, and then `Working in it may be slow.`

A line ends where it ends on the screen, so also at a lone `\r`. Such a file is no reason to ask by itself.

This takes the place of ADR-0048.

## Consequences

- Files that open in a moment open without a question. The limits are low enough that a file below them
  opens quickly on a slower computer too.
- The question no longer says how much memory a file needs. With ordinary lines, a file at the limits needs less than
  one of 20,000 lines did before. A line far above the limit still needs about 240 times its size, as before: 1.3 GB
  for 5 MB.
- Many lines just below the limit need much more: 1.3 GB with 10 lines of 499,000 bytes, and 4.4 GB with 60 of them, of
  which 29 were on screen. The app asks about such a file too (ADR-0315).
- A file of several million lines still holds up the window for some seconds while it opens.
- Several large files at once wait in a queue, and the question says how many are left. Each answer belongs to
  the file it was shown for (ADR-0273).
- The text of a normal file is not kept while the question is open. A yes reads the file again, and the tab gets
  what is in the file then.
- After a yes, the file is read on the spot. In the background, its tab could be edited, saved or closed between
  the yes and the load. The price is that the window does not react while a slow drive delivers the file. If a
  network drive is lost while the question waits, a yes hangs the window until the system gives up.
- After a yes, only a normal file is read. The output of a command can be read only once, and reading a pipe
  again can hang the window for good. So its text is kept while the question is open (ADR-0336).
- After a yes nobody is asked again, even if the file has grown since the question came up.
