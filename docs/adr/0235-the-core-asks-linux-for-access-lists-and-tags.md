# ADR-0235: The core uses the rustix crate to notice access lists and tags on Linux

Status: proposed
Date: 2026-12-26
Issue: #216
Governs: crates/core/Cargo.toml, crates/core/src/io.rs

## Context

On Linux, a save swaps in a new file unless that would lose something (ADR-0236). Besides its owner
and its permissions, a file can have an access list, tags and a security label, which Linux calls
extended attributes. A new file does not get them from the old one. It gets the ones that its
folder gives to every new file.

So a save could remove an access list, and a group that it had shut out could then read and write
the file. Rust's standard library does not show these attributes, and our code may not use
`unsafe`, so noticing them takes a crate. Without one, a save either loses them, or it always
writes into the old file, and then a full disk still cuts the file off.

## Decision

On Linux, `notepad-core` uses `rustix` to read the extended attributes of the old file and of the
new one that is to take its place. If they differ or cannot be read, the save writes into the old
file.

It also does so on a Windows share (SMB), on an NTFS disk and on every FUSE file system, through
which some programs show those two. There, the access rights that a file has on Windows are missing
from the list.

## Consequences

- No crate is new in the app. The crates for its windows already bring this version of `rustix` to
  Linux, with all the features that the core needs. It is pure Rust, and its licence fits
  (ADR-0096, ADR-0097). On Windows and macOS it is not part of the build. Only the lockfile of the
  fuzz crate gets longer, by four entries. When those crates move to `rustix` 2, the core has to
  follow.
- Where every file has such an attribute, as with SELinux labels or a compressed folder on btrfs, a
  new file normally gets the same one. Ordinary files are therefore swapped there too. If the new
  one gets another, the save writes into the old file, which loses nothing.
- A file with a list or a tag of its own can still be cut off, for example one that is tagged in
  the file manager or carries the address it was downloaded from. The same goes for every file on
  SMB, NTFS and FUSE.
- Reading the attributes of both files takes less than 0.03 ms.
