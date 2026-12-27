# ADR-0264: A save swaps on FAT and exFAT too, and waits until the swap is on the disk

Status: accepted
Date: 2026-12-27
Issue: #407, #437, #528, #552, #571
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
- After the swap, a save waits for the disk again before it closes the old file, first for the folder of the
  file and each folder above it on the same drive, and then for the new file. It does so on every type of drive
  on which it swaps. On Windows it waits only for the new file (ADR-0262).

## Consequences

- To see what a disk holds after a power cut, every write of a save was recorded, and the disk was put
  together as it was after each of them. A disk may also write in another order, so other orders were tried
  too. All of this was done in a virtual machine with virtual drives, not with a real stick (#437).
- Without the waits, the disk still had the old text although the save was done at 14 of 59 moments on ext4,
  34 of 36 on btrfs and 4 of 40 on xfs. With them it had the new one each time, on every type: 1513 moments on
  ext2, ext4, btrfs, xfs, f2fs, bcachefs, FAT and exFAT.
- In the middle of a save, the file had the whole old or the whole new text at every moment on ext4, btrfs, xfs,
  f2fs, bcachefs and FAT. On exFAT and ext2 its name can be gone for a moment.
  - On exFAT that was so at 10 of 175 moments. The whole new text was in the `.tmp` file each time.
  - On ext2, which has no journal, it was so at 16 of 733. At half of these the `.tmp` name was gone too. The new
    text was still on the disk, but only a check of the drive (`e2fsck`) brought it back, in `lost+found`.
    Without the waits, ext2 had the old text at 32 of 150 moments after the save was done, and no file under
    its name at 30.
- The folder comes first because of FAT. The other way round, both names led to the new text between the two
  waits (6 of 91 moments). If the power goes then, and somebody later deletes the `.tmp` file and writes
  another one, the text of the file itself is lost. With the folder first there was no such moment on FAT. On
  ext2 both orders have one. It does no harm there if the drive is checked before it is used again.
- The price for that is on exFAT, where the name was gone at 5 of 71 moments instead of 2 of 62. On the other
  types the order made no difference.
- A save takes longer, in the background. On a laptop with an SSD and ext4 it took 2.2 ms instead of 1.3 ms
  for 1 KB, and 2.6 ms instead of 1.7 ms for 100 KB. For 12 MB, 35 instead of 34 ms, it hardly shows. The
  order of the two waits makes no difference there. On a virtual stick that writes 20 MB a second, the first of
  the two took 1 to 9 ms. A real stick or a hard disk takes longer.
- If the wait for a folder fails, the save still waits for the file. On FAT, only that writes down where the
  new text is, and the old text is free as soon as the save ends. When it was left out, the file could not be
  read at 116 of 262 moments after such a save, and with it at none of 259.
- If one of these waits fails, the save fails although the new text is in the file. The tab stays unsaved,
  and the next save asks first, as after any save that has failed (ADR-0271). If the tab is gone by then, the
  text comes back as a new one (ADR-0274).
- On FAT, exFAT, f2fs and bcachefs, the date on which a file was created becomes that of the save now, as
  ADR-0236 says for every swap. Before, it stayed. Windows shows this date in the properties of a file.
- Desktops mount FAT in a way that shows only `.bat`, `.com` and `.exe` files as executable (`showexec`). After
  a save, such a file is no longer that, because Linux goes by the `.tmp` name that it had at first, and does
  not say that it refuses the old permissions. It is executable again when the drive is plugged in again.
- The app looks at the time of the new file only after these waits. What another program writes meanwhile is
  not noticed if the size stays the same. That moment was very short before (#500).
- A folder that the user may not list cannot be waited for. The save counts as done then.
- A drive that belongs to root and that everybody may write to (`umask=000`) works too, because the save
  sets permissions only if they differ. If they may not be set, it writes into the old file as before. It
  also does that if somebody has mounted a FAT drive with the type `msdos`, which knows only short names,
  and the name of the new file is cut down to that of the old one. Desktops use the type `vfat`.
- A save is done only when the text is on the drive (ADR-0269), and a file without its name is not. So on
  Linux, a save of a new file waits for the file, then for its folder and for each folder above it, up to the
  top folder of its drive, on every type of drive (#552, #571).
- The folders above that are on another drive, so an error there says nothing about the text. When a save also
  waited for them, and the computer's own disk had become read-only after an error, each save to a stick said
  that it had failed, although the text was on the stick.
- The save compares the number of the drive between folders and not with that of the file, because on overlay
  drives a file can have another one than its folder. On btrfs, each subvolume has its own number, so the
  waits stop at its top folder. If a folder with a subvolume in it has just been moved, a power cut can bring it
  back to its old place, with the whole new text in it.
- Without the waits for the folders, a new file could be gone, or could not be read, although the save was done:
  on FAT if a folder above it was new or had to grow. On exFAT that was only seen if one had to grow. With them
  it was whole at every moment after the save, on FAT16, FAT32, exFAT and ext4.
- The wait for the folder of the file alone is not enough, and neither are waits for only the folders that the
  save has made. Another program, such as the file dialog, can have made a folder a moment before, and its name
  may not be on the drive yet.
- The same goes for a file that is there already, so a save that swaps waits for all folders above it too
  (#571). When a save that swaps waited only for the folder of the file, and a folder above it had just been
  made or moved, the text was gone or could not be read at 30 of 183 moments after the save, on FAT and exFAT.
  With all folders it was whole at each of 75. That costs about 0.1 ms on the laptop's SSD, eight folders deep,
  and on the slow virtual drive below a save took 340 ms instead of 296 ms, two folders deep.
- The waits cost little on the laptop's SSD with ext4. A first save of 1 KB took 0.99 ms instead of 0.94 ms,
  and 1.08 ms instead of 0.96 ms ten folders deeper. While other programs were writing to the same drive, a save
  deep down could take 15 ms. On a virtual FAT32 drive that was made slow, 20 ms for each flush, it took 192 ms
  instead of 136 ms, and 384 ms ten folders deeper: each folder above the file costs about one flush. A real
  stick or a hard disk was not measured.
- A save that writes into the old file waits for the folders too. On FAT and exFAT it does so if the name of the
  file has more than 234 letters, because the name of the new file is 21 letters longer, and in the two rare
  cases named above. When it waited only for the text, and a folder above the file had just been moved, a text
  with such a long name was gone or could not be read at 11 of 25 moments after the save. With the folders it
  was whole at each of 13.
- There, an error of a folder is not an error of the save. Many of the drives where a save writes into the old
  file are provided by a program. If the program answers each wait for a folder with an error, no save would
  work. How long the waits take on a network drive was not measured.
- On such a drive, the first save of a new file can report an error although the text is in it. The next save
  works. This was tried with a small drive of that kind.
- On Windows and macOS, a save waits for no folder. Nobody has tried whether that would help there.
