# ADR-0235: The core uses the rustix crate to notice access lists and tags on Linux

Status: accepted
Date: 2026-12-26
Issue: #216, #498
Governs: crates/core/Cargo.toml, crates/core/src/io.rs

## Context

On Linux, a save swaps in a new file unless that would lose something (ADR-0236). Besides its owner
and its permissions, a file can have an access list (rights for single users and groups), tags (notes
that a file manager or another program has put on it) and a security label (used by SELinux). Linux
calls them extended attributes. A new file does not get them from the old one. It gets the ones that
its folder gives to every new file.

So a save could remove an access list, and a group that it had shut out could then read and write
the file. Rust's standard library does not show these attributes, and our code may not use
`unsafe`, so noticing them takes a crate. Without one, a save either loses them, or it always
writes into the old file, and then a full disk still cuts the file off.

## Decision

On Linux, `notepad-core` uses `rustix` to read the extended attributes of the old file and of the
new one that is to take its place. If they differ or cannot be read, the save writes into the old
file.

## Consequences

- No crate is new in the app. The crates for its windows already bring this version of `rustix` to
  Linux, with all the features that the core needs. It is pure Rust, and its licence fits
  (ADR-0096, ADR-0097). On Windows it is not part of the build, and on macOS only for ADR-0270. Only
  the lockfile of the fuzz crate gets longer, by four entries. When those crates move to `rustix` 2,
  the core has to follow.
- In a folder that gives an attribute to every new file, such as an access list or the compression
  of btrfs, both files have the same one, and the save swaps. That should also hold for the labels
  of SELinux, which was not tried. In the worst case, every save there writes into the old file as
  before, and a full disk can still cut it off.
- A file with a list or a tag of its own can still be cut off, for example one that is tagged in
  the file manager or carries the address it was downloaded from.
- ext4, for example, can encrypt single folders, and a file that is moved out of one stays encrypted.
  That is not among the extended attributes. So the core also asks `statx`, through `rustix` too, whether
  the two files are encrypted, and treats a difference like the others (#498).
- On some drives, Linux does not show all that a file has. ADR-0241 is about those.
- Reading the attributes of both files takes less than 0.03 ms.
