# ADR-0241: A save swaps in a new file on every type of drive, once it was tried there

Status: accepted
Date: 2026-12-26
Issue: #216, #407, #437
Governs: crates/core/src/io.rs

## Context

On Linux, a save compares the access list, the tags and the security label of the old file with those of
the new one, and writes into the old file if they differ (ADR-0235). It gets them from a list that Linux
keeps for each file. On some drives that list is not complete, and Linux does not say so. On a Windows
share, an NTFS disk or a USB stick with FAT, a file can have access rights or a hidden attribute from
Windows that the list leaves out. With one of the NTFS drivers (ntfs-3g) this was tried, and a swap lost
both.

A save could swap on every drive except those that are known to leave something out. But on a drive that
nobody thought of, it would then lose things without a word.

## Decision

The goal is that a save swaps in a new file on every type of drive. Each type is switched on once it was
tried there and nothing was lost. Until then, a save writes into the old file on it, as it did before #216.

On Linux, #216 switches on ext2, ext3, ext4, btrfs, xfs, tmpfs and overlayfs. The others are tried on a
real partition and a real memory stick (#437).

## Consequences

- On a drive that is not switched on yet, a full disk or a crash can still cut a file off (#407). That
  goes for Windows shares, NTFS disks, USB sticks with FAT or exFAT, NFS, ZFS and drives that a program
  provides instead of the system (FUSE), such as sshfs.
- On a drive that nobody thought of, nothing is lost that was not lost before.
- f2fs and bcachefs were tried for #407, but in a virtual machine with virtual sticks and not on real
  ones. The maintainer has yet to say whether that is enough to switch them on, and whether a save there
  may lose what the next point names (#437).
- A swap on f2fs loses more than ADR-0236 names, and Linux lists none of it: the project number, by which
  a drive can limit how much room a group of files takes, the hint how often a file will change
  (`system.advise`), and the mark that keeps a file at its place on the drive ("pinned"). The project
  number is also lost on ext4 and xfs, which are on since #216. On bcachefs it is not, because Linux lists
  it there and the save writes into the old file.
- The same trials showed what a swap loses on the others, without Linux saying so. ZFS hides access lists
  with its usual setting. A Windows share and `ntfs3`, a driver for NTFS, hide the note that says where a
  file was downloaded from. With Linux 6.12, a swap on the share even lost the old and the new text, but
  not with 7.3.8. sshfs hides access lists, tags and hard links. NFS hides the security label, and before
  version 4.2 the tags too.
- Where Linux does not show everything, the app has to ask for the rest by name, or to leave out the files
  that have more.
- On FAT and exFAT, a small stick is quickly full, but a swap loses the hidden and the system attribute. On
  exFAT the file also gets the letters with which its name was typed, such as `notes.txt` for `Notes.txt`.
  The maintainer has agreed to lose "hidden". If the rest is all right too, both types can go on the list,
  but FAT needs one more wait for the disk after the swap, for the file and for its folder. Without it, a
  stick that is pulled out right after a save can hold neither text.
