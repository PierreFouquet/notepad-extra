# ADR-0262: On Windows, a save lets the system swap the files, through the winsafe crate

Status: accepted
Date: 2026-12-26
Issue: #397
Governs: crates/core/Cargo.toml, crates/core/src/io.rs

## Context

On Linux, a save writes a new file and renames it to the name of the old one (ADR-0236). On Windows a
renamed file would lose the access rights, the creation time and the extra streams of the old one. A
stream is a second content under the same name. Windows keeps in one, for example, that a file was
downloaded. So a save on Windows still emptied the old file and then filled it, and a full disk or a
crash cut the text off.

Windows has a function for this, `ReplaceFileW`. It swaps the new file in and gives it what belonged to
the old one. But our own code allows no `unsafe`, and Rust's standard library does not offer this
function. The crates `tempfile`, `atomicwrites` and `atomic-write-file` only rename, and Microsoft's own
crates have the function only as `unsafe`.

## Decision

On Windows, `notepad-core` uses the crate `winsafe`, with its feature `kernel` and nothing else. No other
system gets it.

A save writes a new file beside the old one, waits until it is on the drive, and lets `ReplaceFileW` swap
the two. It always names a path for the old file. By Microsoft's description the old text would otherwise
be gone if the swap fails halfway. After a good swap, the save deletes the old file there. If Windows
stops after it has moved the old file away (error 1177), the save gives it its name back.

After the swap, the save opens the new file once more and waits until it is on the drive with all that has
changed about it, or a power cut right after the save could bring the old text back (ADR-0269). If that
fails, the save fails, although the new text is in the file, as on Linux (ADR-0264). Only a program that may
write to a file can wait for it. So if another program has just opened the file and lets nobody write to it,
the save tries again for a short time, and then it counts as done. The new text is in the file and on the
drive then, and the old one could only come back if the power goes right away.

A save swaps only where nothing is known to get lost. In all other cases it writes into the old file as
before:

- The drive does not have the file system NTFS, or it is not in or at this computer. Three things have to
  fit. The name has to be NTFS. A server can call its drive that too, and it can send any marks with it, so
  Windows has to say that the drive is not a network drive. And the drive has to be one that can keep a
  journal of all changes. A program that provides a drive, for example one made with Dokany, can also say
  NTFS, but by default its drive cannot keep a journal. That is not enough either, because ReFS can.
  Nobody has tried a drive from a program.
- The file has a second name (a hard link).
- Another program has the file open, whatever it does with it. After a swap it would go on with the old
  one.
- The user may not delete the file, as in some shared folders of offices. Windows does not swap it then,
  and the new file could not be deleted either, so every save would leave one behind. The same goes if the
  user may delete the old file, but not a new one in this folder. The save asks for that right before it
  writes the text into the new file.
- The file has any other mark than "hidden", "system", "changed since the last backup" and "not in the
  search index", for example because it is compressed or encrypted. A new file would only be encrypted for
  the user who saves, and the old one may let in others too. In a trial, two users could read a file, and
  after a swap only one could.
- A new file in this folder does not get the same marks as the old one. "Not in the search index" is one
  that a new file only has if its folder has it.
- The file's path is not valid Unicode, because `winsafe` takes paths as text.
- No new file can be made in the folder, or Windows refuses the swap. A name with 235 letters or more, for
  example, mostly leaves no room for the longer name of the new file. And Windows does not swap an extra
  stream of a file, such as `notes.txt:note`.

Backup programs take away the mark "changed since the last backup". Every new file has it, and writing into
a file sets it. So an old file without it is swapped too, and has it after that.

If the new file cannot be written or swapped in for any other reason, such as a full disk, the save fails
and the old file stays.

Some programs open every new file for a moment and let nobody rename or delete it meanwhile, such as some
virus scanners and programs that copy a folder to a cloud. So a save tries again for a while to swap, to
give a name back and to empty or delete a file, but for no more than two seconds in all. Before each try to
swap, it looks at the file once more, because another program can have changed it in the meantime (ADR-0271).
If the swap is still refused after that, the save empties the new file, because the text may need its room,
and writes into the old one. ADR-0272 says what happens if the new file cannot be emptied.

Another way was built and not taken. There the old file gets a second name (a hard link), Windows swaps
under that one, and a single rename puts the new file under the real name. So there always is a file under
the name. But by default Windows allows no second name for a file that a cloud keeps. Many people have their
documents in a OneDrive folder, and a save there would write into the old file as before. A crash can also
leave the second name behind. Every later save of that file would then write into the old one, without a word.
And the code is not shorter. What this way does while saves run was not measured.

### Added on 2026-12-27

The maintainer accepted this decision on 2026-12-26. Trials and reviews then added the following, which the
maintainer accepted a day later. The first point goes against what was decided at first, so it has a decision
of its own. With the others, a save writes into the old file in more cases, or swaps where it did not before.

- A save can fail because another program does not let go of the new file. Before, it was to write into the
  old file then (ADR-0272).
- A file is not swapped if the user may not delete it, or may not delete a new one beside it.
- The name NTFS is not enough. The drive also has to be one that can keep a journal of all changes.
- If another program is in the way, a save tries again, for no more than two seconds in all.
- A file without the mark "changed since the last backup" is swapped too.

## Consequences

- On an NTFS drive in the computer, a file always holds the whole old text or the whole new one, except in
  the cases above. In three trials on GitHub's machines with Windows, a program was ended in the middle of its
  saves. The old code damaged the file in 213 of 4,660 cases, the new one in none of 6,486. On a full disk
  the old text stayed.
- A save of a small file took 0.7 to 2.0 ms there, and 0.1 to 0.6 ms with the old code. Of 1,000 saves that
  nothing disturbed, all swapped. The save changed a little between the trials, but the swap itself did not.
  The wait after the swap came last, and took about 0.1 ms.
- In the third and the fifth trial, a program opened every new file for 20 ms and let nobody delete it
  meanwhile. All 800 saves worked, and nothing was left beside the file.
- In the fifth trial, a program never let go of the new file, on a disk with room for only one more copy. If
  it let others write to that file, the save took about a second and worked, and an empty file stayed beside
  the new text. If not, the save failed, the old text stayed, and the message named the new file (ADR-0272).
- If a program opens the old file right after the swap and keeps it open, the old text stays beside the file
  under a name such as `notes.txt.525d152d2504878b.old`. The save has worked, so the app does not mention it.
- Windows swaps in two steps: it renames the old file, then the new one. For that moment there is no file
  under the name. If the app or the computer stops right then, both texts are whole, but under names such as
  `notes.txt.525d152d2504878b.tmp` (new) and `notes.txt.525d152d2504878b.old` (old). That was so in 81 of
  the 6,486 cases, and both texts were whole each time. The app does not put that right at the next start.
  A crash at another moment of a save can leave one of the two behind.
- No real power cut was tried. In the seventh trial, a small NTFS disk in a file stood in for it. Right after a
  save, the whole disk was copied past NTFS, and Windows opened the copy as after a power cut. That was done
  160 times for each way to save, 120 times on x64 and 40 times on ARM:
  - With the wait after the swap, the file had the new text each time, as with the old code.
  - Without that wait, it had the old text in 156 cases, and the new one was beside it.
  - A text that was written and never flushed was missing each time, and one after which the whole drive was
    flushed was there each time. So this way of trying can see the fault.
  - It shows nothing about a real drive, which has a memory of its own and may lose what it has reported as
    written. It also shows only the moment right after a save.
- In an earlier trial, a small disk was taken away while saves ran. In 48 tries no file was damaged, and in
  2 of them there was no file under the name.
- How a save waits for the swap:
  - It flushes the new file. Microsoft says that this stores
    [every change to the metadata of a file](https://learn.microsoft.com/en-us/windows/win32/fileio/file-caching),
    but not whether its new name is one of them if another function has given it. The seventh trial showed
    that it is. A flush of the folder instead did the same.
  - `ReplaceFileW` has a flag for waiting, but Microsoft calls it
    ["not supported"](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew).
  - [`MoveFileEx`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) can wait
    until a file is moved on the drive, but the new file would then lose what belonged to the old one.
- If the power goes right after a save, an extra stream of the file can be damaged, for example the note that
  the file was downloaded. The text itself is whole. Windows copies the streams into the new file, and the
  save does not wait for them. The old code did not touch them.
  - In the seventh trial this was so in all 160 cases. The stream had 100,000 bytes. After the power cut it was
    there and not empty, but it did not hold the same as before. The trial did not record what it held instead.
  - A small stream, such as that note, was not tried. How long the danger lasts was not measured either. The
    copies were made up to 0.1 s after the save.
  - `winsafe` 0.0.29 cannot list the streams of a file, so the save does not know for which ones to wait.
- Another program that opens the file in the moment of the swap does not find it, and shortly before and
  after, it can hear that the file is in use. In a trial, a program read the file all the time while saves
  ran without a pause. Of its 63,310 looks, 2,113 found no file, and 5,274 were refused (error 32). With the
  old code neither happened, but 3,941 of 29,692 looks found an empty or cut-off text. Now 27 did, from
  saves that wrote into the old file because the reader had it open. A swap cannot do that, because the new
  text is whole before it gets the name.
- Our own watch looks at a file only after its folder has been quiet for a moment (ADR-0045), and not while
  its tab is being saved. If a second tab still finds it missing, the end of the swap makes it look again.
- The new file belongs to the user who saves. If the old one belonged to somebody else, that is lost,
  although the access rights stay. `ReplaceFileW` does not keep the owner, and `winsafe` with this feature
  cannot show it. The same goes for the extended attributes in which the Linux subsystem of Windows (WSL)
  keeps permissions, and by Microsoft's description for the settings that log each access. The number by
  which a shortcut finds a file that was moved (its object id) was lost in some of the trials.
- Windows can hand on extended attributes if the new file is made with the old one as its template. In the
  trials, the owner, the group and the permissions of WSL (`$LXUID`, `$LXGID`, `$LXMOD`) came through a swap
  that way. This change does not do it. It takes about 50 more lines, and others would come along too: of the
  two that `kernel32.dll` has, one did. Nobody has looked which ones a file of a user can have.
- Windows hides from most programs that a file is kept in a cloud, once it is on the computer. So a save
  can swap such a file, for example in a OneDrive folder. In a trial with a stand-in for such a folder, the
  file no longer had the hidden mark of the cloud after that. Nobody has tried a real one yet.
- Until the swap, the new file has the access rights that the folder gives it. While it is written nobody
  else can read it. But whoever may read files in this folder can open it in the moment between that and the
  swap, and can read what is left behind if the app stops in the middle of a save. That is so even if the
  file itself was for fewer people.
- A file that was moved into a folder where nobody may delete files can keep the rights that it had. If the
  user may delete this file but no new one, every save leaves an empty file behind. The app can only ask
  whether it may delete the new file once that is there. In the fifth trial, such a save worked on a nearly
  full disk. Without asking, it had lost the old text there, and the whole new one stayed in the second file.
- A save needs room for the old and the new text at the same time, as on Linux.
- If a virus scanner has the old file open when a save starts, this one save writes into it, and a crash can
  cut it off.
- `winsafe` 0.0.29 is pure Rust, brings no other crate, and its licence (MIT) fits. It is new in the
  lockfiles and in Gentoo's list of downloads, but in no Linux package. While its version starts with 0.0,
  cargo takes no newer one by itself, because each can change its functions. Raising it is a change of its
  own.
- Drives with ReFS, which include Microsoft's "Dev Drive", FAT and exFAT, and all network drives still
  save as before. Each can follow once it was tried (ADR-0241, #437).
- On macOS nothing changes.
