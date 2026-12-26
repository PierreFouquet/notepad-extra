# ADR-0236: A save writes a new file and swaps it in, unless that loses something

Status: accepted
Date: 2026-12-26
Issue: #216
Governs: crates/core/src/io.rs

## Context

A save emptied the file and then filled it. If the disk was full, or if the app or the computer
stopped in between, the old text was gone and the new one was incomplete.

Writing a new file and renaming it to the name of the old one avoids that, because renaming is one
step. But then it is another file, with its own owner and permissions, and it would take the place of
a link instead of the file behind it. The other way is to keep a copy of the old file until the write
is done. That loses nothing, but after a crash the file itself is still cut off, and the user has to
find the copy.

## Decision

A save writes a new file beside the old one, waits until it is on the disk, and then renames it to
the old name. The new file gets the permissions of the old one. A symbolic link stays, and the file
behind it is replaced. If the system refuses to follow the link, as it does in `/tmp` with one from
another user, the save fails as before.

Where that would lose something, the save writes into the old file as before:

- The file has a second name (a hard link), or it is a device or a pipe.
- The new file would have another owner or another group.
- No new file can be made in the folder, mostly because the user may not write there. Or it cannot
  take the old one's place, because something is mounted on that file or because files in the folder
  may not be renamed.
- The system is Windows or macOS. Access rights, tags and the like would be lost there, and Rust's
  standard library does not show them. On Windows it does not show hard links and owners either.

A file that the user may not write to is not replaced. If the disk has no room for the new file, or
if the swap fails for any other reason than the ones above, the save fails and the old file stays.

## Consequences

- On Linux, an ordinary file always holds the whole old text or the whole new one. After a crash, a
  file such as `notes.txt.525d152d2504878b.tmp` can be left beside it, with all of the new text or a
  part of it. The app does not remove it.
- In the cases above, so always on Windows and macOS (#397), a save can still leave a cut-off file.
- A save needs room for the old and the new text at the same time.
- On Linux, the standard library does not show access lists, tags and security labels either.
  ADR-0235 says how a save notices them. Without it, a save removes them from the file, and on a
  drive that Windows uses as well it also removes the access rights and the hidden attribute.
- Waiting for the disk costs little. On ext4, a save of 100 KB takes 4 ms as before, and one of 12 MB
  takes 13 ms instead of 7. It runs in the background.
- A program that keeps the old file open, such as `tail -f`, goes on reading the old text.
- Preferences are written in the same way (ADR-0052), but always, on every system.
