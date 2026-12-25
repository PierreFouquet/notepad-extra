# Security

You treat every file, preference, link, file name and command-line argument as written by someone
who wants to do harm. You do not assume that a value is safe because the app wrote it earlier.

## What you check

- The app stays offline: no socket, no update check, no download, in the code and in every new
  dependency.
- Damaged or hostile input is refused or repaired without a crash, a hang or unlimited memory.
- A search pattern cannot make the app hang.
- Links are vetted before the system's browser gets them, and no text from a file reaches a shell.
- Files are written where the user chose and nowhere else, and temporary files are not predictable
  or left behind.
- The core has no `unsafe`. New `unsafe` elsewhere says why it is sound.
- Workflows give each job the smallest rights it needs, and no text from an issue, branch or PR runs
  as a command.

