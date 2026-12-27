# ADR-0270: On a Mac, a save asks for the ordinary wait if the strict one is refused

Status: accepted
Date: 2026-12-26
Issue: #502
Governs: crates/core/Cargo.toml, crates/core/src/io.rs

## Context

A save is done when the text is on the drive (ADR-0269). On a Mac, Rust's standard library knows only the
strictest way to wait for that (`F_FULLFSYNC`), after which not even a power cut loses the text. Most
Windows shares and all WebDAV drives refuse it at once, and so do the shared folders of virtual machines
that use Apple's VirtioFS. The save then counted as done. If the drive was full, the error came when the
file was closed, and Rust drops it there.

macOS also has an ordinary wait (`fsync`), and these drives know it. It sends the text to the server and
gives back the error of a full drive. The standard library does not offer it on a Mac, and calling it
ourselves takes `unsafe`, which the core may not use. So it takes a crate. The file could also be opened so
that each write waits (`O_SYNC`), which needs none. But a WebDAV drive then waits only for its own copy on
the Mac.

## Decision

On a Mac, a save asks for the strict wait first. If the system refuses it, the save asks for the ordinary
one, and that answer counts. `notepad-core` uses `rustix` for this on macOS too, and not only on Linux
(ADR-0235).

If the system does not know the ordinary wait either, the save counts as done, as in ADR-0269.

## Consequences

- If a Windows share or a WebDAV drive is full, a save on a Mac fails, and the tab stays unsaved.
- `EINVAL` (invalid argument) is a refusal only after the strict wait. After the ordinary one it is an error
  of the save: a WebDAV drive gives it for some answers with which its server turns the text down, and a
  Windows share if its server only says that it failed.
- A Windows share gives the same answer if its server has taken the text but does not know how to put the
  file on its disk when asked. Then every save there ends in an error, although the text has arrived. The
  save cannot tell the two apart, and to miss a lost text would be worse. No report of such a server was
  found.
- After the strict wait, `EINVAL` can also mean that the open file was taken away from the app, for example
  after the connection to a Windows share was lost. The ordinary wait then gives a real error (`EIO`).
- After any other error, the save does not ask again. The second wait could succeed although the text is
  lost. A WebDAV drive, for example, tries to send a text only once.
- Disks with APFS, HFS+ or FAT and NFS drives know the strict wait, so nothing changes for them.
- On the others, a save should take about as long as before, because closing the file has always sent the
  text. That was not measured.
- `rustix` and `errno`, which it needs, are new in the Mac version. Both are pure Rust. `Cargo.lock` had them
  already, because of Linux. If the standard library asks for the ordinary wait itself one day, the Mac
  version needs neither.
- Saving to a full drive was tried on GitHub's Macs on 2026-12-27, with a text of 2 MB. The Macs served
  the drives to themselves: a small WebDAV server that answers that it is full, on macOS 15.8, 26.7 and
  27.0, and a Windows share from Samba on a full disk, on 26.7 only. Both drives refused the strict wait,
  and the ordinary one gave the error of a full drive (`ENOSPC`). Without it, both saves counted as done,
  although nothing of the text had arrived on the WebDAV drive, and less than half on the share. With it,
  both failed. With room on the drive, the whole text arrived.
- Not tried: a real NAS, a real Windows server, a drive that says it has more room than it has, and the app
  itself, because the trial called only the function that saves.
- What this says about other answers and other drives comes from the source code of Rust, of macOS and of
  its clients for Windows shares and WebDAV. SQLite and Go also ask for the ordinary wait on a Mac if the
  strict one is refused, and somebody [has measured](https://github.com/openai/tart/issues/1408) that
  Apple's VirtioFS refuses only the strict one.
