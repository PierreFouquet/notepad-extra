# Security

Assume that every file, preference, link, file name and command-line argument comes from someone who
wants to do harm. That includes values the app wrote itself, because anyone can change a file on the
disk.

## What you check

- The app stays offline: no socket, no update check, no download, in the code and in every new
  dependency.
- Damaged or hostile input is refused or repaired without a crash, a hang or unlimited memory.
- A search pattern cannot make the app hang.
- Links are vetted before the system's browser gets them, and no text from a file reaches a shell.
- Apart from the preferences, files are written only where the user chose. Temporary files have
  names nobody can guess, and none are left behind.
- The core has no `unsafe`. New `unsafe` elsewhere says why it is sound.
- Workflows give each job the smallest rights it needs, and no text from an issue, branch or PR runs
  as a command.

