# ADR-0272: On Windows, a save fails if another program does not let go of the new file

Status: accepted
Date: 2026-12-27
Issue: #397
Governs: crates/core/src/io.rs

## Context

On Windows, a save writes a new file beside the old one, and Windows swaps the two (ADR-0262). If Windows
refuses that, the save writes the text into the old file, as it did before. ADR-0262 was accepted with that
rule also for the case that another program has just opened the new file, as some virus scanners do.

But the new file takes up room. On a drive that is nearly full, the text does not fit into the old file
then. That file was emptied for it, so the old text is gone too. This is the very fault that #397 is about.

The save could also ask how much room is left, and write into the old file if it is enough. That takes more
code, and another program can take the room in the meantime.

## Decision

If Windows refuses the swap, the save empties the new file before it writes into the old one. If another
program has the new file open and lets nobody write to it, the save tries again for a short time (ADR-0262).
If the file cannot be emptied then, the save fails. The old text stays in its file. The message names the
new file, because it may stay there too.

## Consequences

- The app shows an error where the old code has saved. The text is still in the tab, which stays unsaved, so
  the user can save again a little later, or somewhere else.
- Many programs let others write to a file that they have open, for example those made with Python. Then the
  save works, and nothing is lost. An empty file can stay beside the old one.
- A new file that stays has the whole new text in it. If the drive was nearly full, the next save fails too,
  because there is no room, until somebody deletes that file. That was so in a trial, and it is why the
  message names the file.
- If the file has changed, the app asks about that (ADR-0271), and no message names the new file. After any
  other error none does either. The save empties the new file then too. Only if the other program does not
  allow that, the new text stays there without a word, until somebody deletes the file.
- Nobody has tried how long a real virus scanner keeps a file open. If users often see this error, asking for
  the free room is worth another look.
