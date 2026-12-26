# ADR-0045: Folders are watched, not single files

Status: accepted
Date: 2026-07-19
Issue: #51
Governs: crates/iced/src/watch.rs

## Context

The app has to notice when another program changes a file that is open in a tab. The obvious way is
to watch the file itself and to compare each event's path with the path that was opened. That misses
two common cases:

- Many programs save by writing a temporary file and renaming it over the old one. Events then carry
  the temporary name, and the file that was watched is gone.
- A file opened through a symbolic link, such as `CLAUDE.md -> AGENTS.md`, is written under the name
  of its target. The first version of this feature compared paths and never noticed such a change.

## Decision

The folder of each open file is watched, without its subfolders. Any event in a folder makes the app
check every open file in it again. Folders are compared in their canonical form, with links
resolved, so files opened through different spellings of a folder share one watch.

## Consequences

- Saves through a temporary file, deletions, renames and writes to a link's target are all noticed.
- If an open file is a link to a file in another folder, that folder is watched as well (#277). The
  app looks up where the link leads when it starts to watch. If the link is later pointed at a file in
  a third folder, the app notices that, but not what happens to the new file until a file is opened,
  closed or saved under a new name (#355).
- A change to an unrelated file in the folder causes a check too. It ends quickly, because the time
  and the size of the open file are still the same (ADR-0044).
- One save sets off several events. They are collected until all watched folders have been quiet for
  300 ms, so the app checks once per save. If something keeps writing in one of them, such as a log
  file, the app checks after about two seconds all the same (#286). Waiting for each folder
  separately would not help an open file in the same folder as the log.
- When a file is opened, closed or saved under a new name, a new watch replaces the old one. What the
  old one had not reported yet is lost, so the new one first has all open files checked (#343). That
  costs one look at the time and the size of each.
- The watch starts and looks on threads of its own. iced has only as many as the processor has cores,
  and it also opens and saves files on them. So a drive that hangs does not hold up saving a file on
  another drive. The price: each new watch leaves one thread waiting until the drive answers (#343).
- A check in a busy folder can fall into the middle of a save. The rest of that save sets off more
  events, and they lead to another check. A file that the app itself is saving is only looked at when
  that save has ended (#334).
- If the busy file is open itself, each check reads all of it, because its time and size have changed
  (ADR-0044, #309). That takes about 25 ms of processor time for 8 MB.
