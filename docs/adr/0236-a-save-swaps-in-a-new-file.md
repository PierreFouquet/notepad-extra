# ADR-0236: A save writes a new file and swaps it in, unless that loses something

Status: accepted
Date: 2026-12-26
Issue: #216, #397, #498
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
the old name. Since #528 it waits once more after that, until the new name is on the disk too (ADR-0264).
The new file gets the permissions of the old one. A symbolic link stays, and the file behind it is
replaced. If the system refuses to follow the link, as many do in `/tmp` with one from another user, the
save fails as before.

Where that would lose something, the save writes into the old file as before:

- The file has a second name (a hard link), or it is a device or a pipe.
- The new file would have another owner or another group.
- The new file would not get the same access list, tags or security label, or would not be encrypted like
  the old one (ADR-0235, #498), or this type of drive was not tried yet (ADR-0241).
- No new file can be made in the folder, because the user may not write there, because the drive is
  read-only except for this one file, or because the name of the new file would be too long. Or it
  cannot take the old one's place, because something is mounted on that file or because files in the
  folder may not be renamed.
- The system is macOS. Access rights, tags and the like would be lost there, and Rust's standard library
  does not show them. On Windows, a function of the system keeps most of them, and ADR-0262 says when a
  save uses it.

A file that the user may not write to is not replaced. If the new file cannot be made or swapped in for
any other reason, such as a disk that is full or fails, the save fails and the old file stays.

If another save or another program puts its own file there while a save looks at the old one, the save
looks again. That can go on for as long as the other one does not stop, so after 100 times the save
fails, and the file stays as it is.

## Consequences

- On Linux, a file always holds the whole old text or the whole new one, except in the cases above.
  After a crash, a file such as `notes.txt.525d152d2504878b.tmp` can be left beside it, with all of the
  new text or a part of it. The app does not remove it.
- Two more things leave such a file behind: closing the app while it writes a file or the settings, and
  a save in a folder where files may be added but not removed (`chattr +a`).
- In the cases above, so always on macOS (#397), a save can still leave a cut-off file.
- A save needs room for the old and the new text at the same time. On a full disk, even one that
  makes the file shorter fails. The old text stays.
- Another program that has the file open keeps the old one. It goes on reading the old text, and what
  it writes after the save is lost, such as the next lines of `program >> notes.log`. A container into
  which the file itself is mounted also keeps the old text until it is started again. Neither the
  standard library nor `rustix` can tell a save about them.
- The date on which the file was created and the flags that `chattr` sets are lost, and so are the
  `trusted.*` attributes, which Linux shows only to root. ADR-0241 says what else is lost on some types
  of drives.
- A save waits for the disk, in the background. On a virtual machine it took 0.3 ms longer for 100 KB
  and 5 to 10 ms longer for 12 MB, but a virtual disk can say that it is done before the real one is. A
  hard disk takes longer. Since #490, a save that writes into the old file waits too (ADR-0269).
- Preferences are written in the same way (ADR-0052), but always, on every system. They get the usual
  permissions of a new file. If `preferences.json` is a link, it stays, and the file behind it is replaced
  (#423). If no new file can take the place of that one, the settings are not saved, for example because the
  file or its folder is read-only, the folder is missing, the name is too long for the new file, something is
  mounted on the file, or the link leads to a folder, a pipe, a device or back to itself.
