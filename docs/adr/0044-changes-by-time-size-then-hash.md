# ADR-0044: A changed file is recognised by time and size, then by a hash

Status: accepted
Date: 2026-07-19
Issue: #51
Governs: crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/core/src/app/outside_changes.rs, crates/core/src/document.rs, crates/iced/src/watch.rs, crates/iced/src/main.rs, crates/iced/src/outside_changes.rs, crates/iced/src/saving.rs

## Context

The system reports that something happened to a file, not whether its content is different. The
app's own saves are reported too, and some programs only set a new time. Reading every reported file
in full would be exact, but slow for large ones.

## Decision

Each load and save remembers the file's time, its size and a hash of its bytes. When a change is
reported, time and size are compared first. If both are the same, nothing happened. If one differs,
the file is read and hashed, and only a different content is announced.

## Consequences

- The app's own saves and files that were only touched raise no question. A touched file's new time
  is remembered, so it is not read again.
- The hash costs no extra read on load and save, because the bytes are already there.
- A program that writes different content of the same size and restores the old time is not noticed.
- While a change is announced, a report is compared with the announced version. So a file that no longer
  changes is not read again once the result is there. A file that was gone is read as soon as it is there
  again. So a file that gets its old time and size back is read too, and the announcement goes away if its
  content is the old one (#232). If the announced version had that same time and size, this is not noticed,
  and the app asks once too often.
- While the file is known to have changed, it is read only if its size is that of the loaded version.
  Otherwise it cannot have its old content back, and nothing else would be news. So a log that grows all
  the time is read once, and not again for each new line (#309).
- A report that a file is gone is not taken at its word. The file is read once more, in the background,
  because a save of the app may have made it again since the watch looked (#328).
- A file is read for one check at a time, on a thread of its own. If it is reported again meanwhile, it is
  looked at once more afterwards. So the reads do not pile up on a slow drive, and other files can be
  checked and saved while they last (#309).
- The time and the size come from the opened file, before its bytes are read. So a change during the read
  or after it has another time or size, and the next check reads the file again. Before, they were taken
  later, and a change in between that kept the size was never noticed (#384).
- After a save, the time comes from the file that was written: from the new file before it is swapped in, on
  Windows once it is closed, or else from the old one right after the text went into it, on Windows after the
  wait for the drive. Before, the app asked by the path once the save was done, and a version that another
  program had written by then was taken for its own (#500). Where the text went into the old file, what
  another program writes into it before the time is asked for still has that time, and no system says whose
  it is. If Windows or a network drive sets another time when the file is closed, the next check reads the
  file and finds what was saved. But if another tab then asks about overwriting that file and takes over the
  time from before, `Overwrite` asks once more.
- The clock for the times moves in steps: of two seconds on FAT, of one second on an ext4 with inodes of
  128 bytes, and of a few milliseconds on most others. A change that keeps the size and comes in the same
  step as the version that the app knows is not noticed (#505).
- After a file was loaded again, the app looks at it once more, because reports that came during the read
  were compared with the old text (#384).
- A file can change again while it is read. So an announcement goes away only if the file still has the
  time and the size from before the read. Otherwise the newer change has a check of its
  own, and until that is done the app goes on asking (#232). For the same reason, a file that the app
  knows to be gone does not count as there again if it is gone once more when the result arrives (#278).
- The hash is the one in Rust's standard library. It is not meant for security. Two contents with
  the same hash would at worst hide a change; they could not damage a file.
- Where the system gives no time for a file, only the size is compared first. A change that keeps
  the size is then not noticed.
