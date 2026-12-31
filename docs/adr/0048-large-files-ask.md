# ADR-0048: Very large files ask before they open

Status: superseded by ADR-0298
Date: 2026-07-18
Issue: #102, #126, #148, #210
Governs: crates/iced/src/large_file.rs, crates/iced/src/main.rs, crates/iced/src/opening.rs, crates/iced/src/questions.rs

## Context

The editor lays out every line of a file when it opens it, and again at the first update. Measured
in a release build with lines of 60 bytes:

| Lines | Size | Time | Memory |
| --- | --- | --- | --- |
| 20,000 | 1.2 MB | 0.67 s + 0.45 s | 750 MB |
| 50,000 | 3 MB | 1.7 s + 1.3 s | 1.9 GB |
| 200,000 | 12 MB | 6.5 s + 4.6 s | 7.5 GB |

That is about 56 µs and 37 KB for each line. Afterwards scrolling and editing are cheap, except in a
very long line, which is laid out again with every change: about 245 µs for each typed character at
a million characters, against 4 µs in a normal line.

The real cure is to lay out only what is visible, which iced and cosmic-text do not offer. A reduced
mode without highlighting and a separate viewer for large files were the other ideas.

## Decision

The app asks before it opens a file of 50,000 lines or more, of 8 MiB or more, or with a line of 500
KB or more. The question says which of these it was and what opening will cost.

## Consequences

- You never wait for a large file, or run out of memory, without having agreed to it. The wait
  itself is as long as before.
- 50,000 lines is where the pause reaches seconds and the memory about 2 GB. The first limit was
  200,000 lines, chosen before memory was measured. The limit on size catches files with fewer but
  longer lines. 8 MiB lies between the 3 MB of 50,000 short lines and the 12 MB measured at 200,000
  lines.
- Several large files at once wait in a queue, and the question says how many are left. Each answer
  belongs to the file it was shown for, so that a second click during a long load does not open a
  file you were never asked about. ADR-0273 sees to that.
- Lines are counted as the editor shows them, so a lone `\r` ends one. The longest line is measured
  as the core sees it, which breaks only at `\n`, because the core counts the words of the whole
  touched line at every keystroke. The question says so when that is the reason.
- The text is not kept while the question is open. A yes reads the file again, and the tab gets what
  is in the file then. At 12 MB, reading, decoding and hashing it takes about 4 ms, against 11 s to
  lay it out.
- The file is read on the spot. In the background, its tab could be edited, saved or closed between
  the yes and the load, and nothing would show that the yes was heard. The price is that the window
  does not react while a slow drive delivers the file. If a network drive is lost while the question
  waits, a yes hangs the window until the system gives up, and no other tab can be saved until then.
- After a yes, only a normal file is read. The output of a command can be read only once, and reading
  a pipe again can hang the window for good, so the app shows an error instead (#366).
- After a yes nobody is asked again, even if the file has grown since the question came up.
