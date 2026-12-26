# ADR-0236: A save writes a new file and swaps it in, unless that loses something

Status: accepted
Date: 2026-12-26
Issue: #216, #490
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
behind it is replaced. If the system refuses to follow the link, as many do in `/tmp` with one from
another user, the save fails as before.

Where that would lose something, the save writes into the old file as before:

- The file has a second name (a hard link), or it is a device or a pipe.
- The new file would have another owner or another group.
- The new file would not get the same access list, tags or security label (ADR-0235), or this type of
  drive was not tried yet (ADR-0241).
- No new file can be made in the folder, because the user may not write there, because the drive is
  read-only except for this one file, or because the name of the new file would be too long. Or it
  cannot take the old one's place, because something is mounted on that file or because files in the
  folder may not be renamed.
- The system is Windows or macOS. Access rights, tags and the like would be lost there, and Rust's
  standard library does not show them. On Windows it does not show hard links and owners either.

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
- In the cases above, so always on Windows and macOS (#397), a save can still leave a cut-off file.
- A save needs room for the old and the new text at the same time. On a full disk, even one that
  makes the file shorter fails. The old text stays.
- Another program that has the file open keeps the old one. It goes on reading the old text, and what
  it writes after the save is lost, such as the next lines of `program >> notes.log`. A container into
  which the file itself is mounted also keeps the old text until it is started again. Neither the
  standard library nor `rustix` can tell a save about them.
- The date on which the file was created and the flags that `chattr` sets are lost, and so are the
  `trusted.*` attributes, which Linux shows only to root.
- Every save waits for the drive, in the background, also one that writes into the old file (#490).
  Otherwise nobody would hear that a network drive is full, because the server says so only when the text
  is on its way. The save then fails, and the tab stays unsaved, but the file is cut off all the same.
- Waiting takes time. On a laptop with an SSD, a save into the old file took about 2 ms instead of 0.4 ms
  for 100 KB, and 37 ms instead of 26 ms for 12 MB. A hard disk or a memory stick takes longer: one that
  writes 20 MB a second needs 0.6 s for 12 MB.
- Not everything can be waited for. If the system refuses to, the save counts as done. Linux refuses for
  pipes and `/proc`, and Windows on some network drives. On macOS, Rust's standard library only knows the
  strictest way to wait (`F_FULLFSYNC`). Windows shares refuse it unless their server supports it, and so do
  WebDAV drives and the shared folders of virtual machines. An ordinary `fsync` works there, but the
  standard library does not offer it. So on such a drive, a save on macOS can still miss that it is full.
  This is from the source code of macOS and from what others report about both systems, and was not tried.
- Preferences are written in the same way (ADR-0052), but always, on every system. They get the usual
  permissions of a new file, and if `preferences.json` is a link, the link is replaced (#423).
