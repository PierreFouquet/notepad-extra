# ADR-0045: Folders are watched, not single files

Status: accepted
Date: 2026-07-19
Issue: #51
Governs: crates/iced/src/watch.rs, crates/iced/src/outside_changes.rs

## Context

The app has to notice when another program changes a file that is open in a tab. The obvious way is
to watch the file itself and to compare each event's path with the path that was opened. That misses
two common cases:

- Many programs save by writing a temporary file and renaming it over the old one. Events then carry
  the temporary name, and the file that was watched is gone.
- A file opened through a symbolic link, such as `CLAUDE.md -> AGENTS.md` (an example of something
  which may be symbolically linked), is written under the name of its target. The first version of
  this feature compared paths and never noticed such a change.

## Decision

The folder of each open file is watched, without its subfolders. Any event in a folder makes the app
check every open file in it again. Folders are compared in their canonical form, with links
resolved, so files opened through different spellings of a folder share one watch.

## Consequences

- Saves through a temporary file, deletions, renames and writes to a link's target are all noticed.
- If links lead to an open file, the folder of each of these links is watched as well (#277, #355).
  The file itself can be a link, or a folder on the way to it, such as `current` in
  `current/config.txt`. A file without links needs only its own folder. A link in the root folder,
  such as `/tmp` on macOS, does not count. It hardly ever changes, and on macOS a watch over the root
  folder hears of every change on the whole disk.
- The folder of an open file can be deleted and made again, or a link can be pointed somewhere else.
  So after each report the app looks again at where the reported files are: in which folders, and with
  which name behind the links. If that has changed, a new watch starts (#355, #414). Another file can
  have the same time and size, so the new watch reads all open files when it starts. In a debug build
  that took 23 ms for 200 files of 20 KB, and 0.24 s for 20 files of 8 MB. If a program makes the folder
  of one open file again and again, the others are read each time too, also from a network drive.
- A folder that was made again has the same name, but another number on the drive or another time at
  which it was made. On Windows only the time counts, because safe code cannot ask for the number. An
  event about the watched folder itself counts as one about its files, because there is no other if the
  folder was already empty.
- Some drives on Linux give the old number again and do not know when a folder was made, for example an
  ext4 with inodes of 128 bytes. So there a new watch also starts when the system says that a watched
  folder was deleted (#414).
- The system can report that watching has failed, as Windows does when a network share goes away, and the
  watch of that folder ends with it (#506). So a new watch starts, two seconds later, or one that fails
  right away would start again and again. The errors of the poller do not count: each is about one entry
  that it could not read, and it goes on.
- Nothing reports that a missing folder is there again. Nor does anything if a drive is mounted on a
  folder that stays without it, as a line in `/etc/fstab` can do it. So if a file is missing when a watch
  starts, the app looks for it every two seconds, on a thread of its own, and a new watch starts when it
  is back (#414). One such look takes about 35 µs. Files that were there are not looked at like this,
  because a network drive would then be asked about each of them for ever.
- The system reports that a drive is gone only when no program uses it any more. If a terminal is still
  in a folder on a memory stick that is pulled out, the app hears nothing, neither then nor when the
  stick is back (#521). Only a save notices it then (ADR-0271).
- Linux watches only folders that the app may list. The poller has to list them too. So in a folder that
  may only be entered, the app looks at the time and the size of the open files every two seconds, on the
  thread that looks for missing files (#522).
- By its manual, Linux does not report what another computer changes on a network drive (#523). The app does
  not make up for that before the file is saved.
- Looking up the folders takes about 20 µs per file on Linux. With 50 files in 50 folders, that is about
  a millisecond when a watch starts, and 20 µs for a report about one of them.
- If a folder further up is renamed, the system reports nothing about the watched folder, and the app
  does not notice before the file is saved, even if another folder takes its place (#385).
- A program can write hundreds of thousands of times a second in a watched folder. So the app only notes
  the folder of each event, and asks the disk for its real name once per report (#330).
- If too much happens at once, the system throws events away and says so, but not which. Then the app
  checks all open files (#402).
- A change to an unrelated file in the folder causes a check too. It ends quickly, because the time
  and the size of the open file are still the same (ADR-0044).
- One save sets off several events. They are collected until all watched folders have been quiet for
  300 ms, so the app checks once per save. If something keeps writing in one of them, such as a log
  file, the app checks after about two seconds all the same (#286). Waiting for each folder
  separately would not help an open file in the same folder as the log.
- A new watch also replaces the old one when a file is opened, closed or saved under a new name. What
  the old one had not reported yet is lost, so the new one first has all open files checked (#343). That
  costs one look at the time and the size of each.
- The watch starts and looks on threads of its own. iced has only as many as the processor has cores,
  and it also opens and saves files on them. So a drive that hangs does not hold up saving a file on
  another drive. The price: each new watch leaves one thread waiting until the drive answers (#343).
- A check in a busy folder can fall into the middle of a save. The rest of that save sets off more
  events, and they lead to another check. A file that the app itself is saving is only looked at when
  that save has ended (#334).
- If the busy file is open itself, it is read once and its change is announced. After that, a check
  only looks at its time and size for as long as it grows (ADR-0044, #309).
