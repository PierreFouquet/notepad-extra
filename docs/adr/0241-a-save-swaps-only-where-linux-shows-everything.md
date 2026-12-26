# ADR-0241: A save swaps in a new file only on drives where Linux shows all that a file has

Status: proposed
Date: 2026-12-26
Issue: #216, #407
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

A save swaps in a new file only on file systems where this was tried and the list was complete: ext2,
ext3, ext4, btrfs, xfs, tmpfs and overlayfs. On every other drive it writes into the old file, as it did
before #216.

## Consequences

- On every other drive, a full disk or a crash can still cut a file off (#407). That goes for Windows
  shares, NTFS disks, USB sticks with FAT, NFS, f2fs, ZFS and drives that a program provides instead of
  the system (FUSE), such as sshfs.
- On a drive that nobody thought of, nothing is lost that was not lost before.
- NFS and f2fs are only left out because nobody has tried them. ZFS can hold access lists from FreeBSD
  that Linux does not show.
- On a USB stick with FAT, a swap would lose nothing but the hidden attribute, and a small stick is
  quickly full. If that loss is all right, FAT can go on the list.
