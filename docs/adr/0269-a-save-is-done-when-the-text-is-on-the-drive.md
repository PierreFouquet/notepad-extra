# ADR-0269: A save is done when the text is on the drive

Status: accepted
Date: 2026-12-26
Issue: #490, #502, #510
Governs: crates/core/src/io.rs

## Context

A save that writes into the old file (ADR-0236) was done once the system had taken the text. The system
puts it on the drive a little later. If a network drive is full, the server says so only then, and nobody
heard it. The tab counted as saved, but the file was cut off, and whoever closed the tab had lost the text.

A save that swaps in a new file already waited for the drive. Always waiting makes a save slower. The other
way is to stay fast and to miss such an error.

## Decision

A save is done only when the system says that the text is on the drive. This holds on every system, and
also for a save that writes into the old file. An error that comes before that is an error of the save.

If the system refuses to wait, because it cannot do that for this file, the save counts as done, for example
with a pipe. A whole drive can refuse too. Then the app counts every save there as done, although it could
not make sure that the text is on the drive. Otherwise it would show an error for every save there, also for
those that worked.

## Consequences

- If a network drive is full, the save fails and the tab stays unsaved. The file is cut off all the same.
- A save takes longer, in the background. On a laptop with an SSD, one that writes into the old file took
  about 2 ms instead of 0.4 ms for 100 KB, and 37 ms instead of 26 ms for 12 MB. A hard disk or a memory
  stick takes longer: one that writes 20 MB a second needs 0.6 s for 12 MB.
- The app closes only when every save has ended (ADR-0249). So whoever saves to a slow drive and closes the
  app at once waits for the drive too, and nothing says why the window stays (#452).
- Linux refuses to wait for pipes and `/proc`.
- On Windows, some network drives refuse. If one of them is full, a save can still look as if it had worked.
  There is no second way to wait on Windows. The file could be opened so that each write goes straight to the
  drive (`FILE_FLAG_WRITE_THROUGH`), but nobody has tried whether such a drive then says that it is full
  (#510).
- On a Mac, a full Windows share or WebDAV drive can still pass for a save that worked (#502). Rust's
  standard library only knows the strictest way to wait there (`F_FULLFSYNC`). Windows shares refuse it
  unless their server supports it, and so do WebDAV drives and the shared folders of virtual machines. They
  do not refuse the ordinary wait (`fsync`), but the standard library does not offer it on a Mac.
- A drive that a program provides (FUSE) may not know how to wait. Linux then says that all is well. If the
  program reports an error only when the file is closed, the save misses it, because Rust does not pass it on.
- A few things that are not files end in an error now, although they have taken the text: on a Mac
  `/dev/null`, and `/dev/stdout` if it is a pipe, and on Windows the console. Their answers can also come
  from a real failure. For example, Windows gives the same one when a server has lost the open file.
- The settings are written in the same way (ADR-0052). On a drive that refuses to wait, saving them failed
  before. Now it works, but if the computer stops at that moment, their file can be incomplete.
- What this says about Windows, macOS and FUSE comes from source code, documentation and what others report.
  It was not tried.
