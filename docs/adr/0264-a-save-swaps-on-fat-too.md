# ADR-0264: A save swaps on FAT and exFAT too, and waits until the swap is on the disk

Status: accepted
Date: 2026-12-27
Issue: #407, #437, #528
Governs: crates/core/src/io.rs

## Context

Memory sticks mostly have FAT or exFAT, and a small one is quickly full. A save there still wrote into the
old file, so a full stick cut it off (ADR-0241). On a virtual stick a swap was right when the stick was
full, but it lost two attributes that a file can have from Windows: "hidden" and "system". Linux does not
show either of them to the app.

A power cut, or a stick that is pulled out, was a second problem. A save waited until the new text was on
the disk, but not for the swap itself, which Linux writes down a moment later. So right after the app had
said that a file is saved, the disk could still have the old text (#528).

On FAT it was worse. A swap makes the old text free as soon as nobody has the old file open any more, and
FAT does that before it writes down where the new text is. In 34 of 82 moments at which the stick was
pulled out during or after a save, the file could not be read at all. In a folder with many files, the
drive could also still hold the name of the new file beside the old name, and both led to the same text.
Whoever deletes such a `.tmp` file frees the text of the file itself, and the next file that is written
takes its place.

## Decision

- A save also swaps in a new file on FAT and exFAT. There it may lose "hidden" and "system", and on exFAT
  the file gets the letters with which its name was typed, such as `notes.txt` for `Notes.txt`.
- After the swap, a save waits for the disk again before it closes the old file, first for the new file and
  then for its folder. It does so on every type of drive on which it swaps.

## Consequences

- To see what a disk holds after a power cut, every write of a save was recorded, and the disk was put
  together as it was after each of them, in a folder with 200 other files. Without the waits, the disk still
  had the old text although the save was done at 14 of 59 moments on ext4, 34 of 36 on btrfs and 4 of 40 on
  xfs. With them it had the new one each time, on these three (139 moments) and on f2fs, bcachefs, FAT and
  exFAT (150).
- With the waits, a file held the whole old or the whole new text at every moment, also in the middle of a
  save: 91 on FAT, 27 on exFAT and 364 on the others. All of this was tried in a virtual machine with
  virtual drives, not with a real stick (#437).
- Between the two waits there is a moment at which both names lead to the new text on FAT (6 of the 91).
  When the save is done, only one is left. After a cut in that moment, the text of the file is lost if
  somebody deletes the `.tmp` file and then writes another one. The other order has no such moment on FAT,
  but on exFAT the old name was gone at 2 of 28 moments, and the text was only in the `.tmp` file. A drive
  that does not write in the given order can also do that with the order that was chosen (2 of 62 moments
  on exFAT).
- A save takes longer, in the background. On a laptop with an SSD and ext4 it took 2.2 ms instead of 1.3 ms
  for 1 KB, and 2.6 ms instead of 1.7 ms for 100 KB. For 12 MB, 35 instead of 34 ms, it hardly shows. The
  first of the two waits took 1 to 9 ms on a virtual stick that writes 20 MB a second. A real stick or a
  hard disk takes longer.
- If one of the two waits fails, the save fails although the new text is in the file. The tab stays unsaved,
  and the next save asks first, as after any save that has failed (ADR-0271). If the tab is gone by then, the
  text comes back as a new one (ADR-0249).
- On FAT, exFAT, f2fs and bcachefs, the date on which a file was created becomes that of the save now, as
  ADR-0236 says for every swap. Before, it stayed. Windows shows this date in the properties of a file.
- Desktops mount FAT in a way that shows only `.bat`, `.com` and `.exe` files as executable (`showexec`). After
  a save, such a file is no longer that, because Linux goes by the `.tmp` name that it had at first, and does
  not say that it refuses the old permissions. It is executable again when the drive is plugged in again.
- A folder that the user may not list cannot be waited for. The save counts as done then.
- A drive that belongs to root and that everybody may write to (`umask=000`) works too, because the save
  sets permissions only if they differ. If they may not be set, it writes into the old file as before. It
  also does that if somebody has mounted a FAT drive with the type `msdos`, which knows only short names,
  and the name of the new file is cut down to that of the old one. Desktops use the type `vfat`.
