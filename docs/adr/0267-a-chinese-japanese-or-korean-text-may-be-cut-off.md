# ADR-0267: A Chinese, Japanese or Korean text may end in the middle of a letter

Status: accepted
Date: 2026-12-26
Issue: #468
Governs: crates/core/src/encoding.rs

## Context

A log that another program is still writing can end in the middle of a letter. ADR-0248 allows that for
UTF-8. In `GBK`, `Shift_JIS`, `Big5`, `EUC-JP` and `EUC-KR` most letters have two bytes too, and there half
a letter at the end ruled out the right encoding. Every such log opened in a wrong one, mostly as Windows-1252,
with `·þÎñ` in the place of `服务`, and `Reload` kept that when the letter was complete (ADR-0247).

The `chardetng` crate can also guess without knowing that the file ends there. Then half a letter rules
out nothing. But the crate uses the end of the file to recognise other short texts. The maintainer agreed to
a second guess like that only if no other short file is recognised worse than before, and only if the first
guess is Windows-1252 and the last byte is not ASCII. We measured this with lines from the translations of
free programs, in 38 languages and in the old encodings of each. These two conditions are not enough: of
3.5 million texts that were not cut off, 3,420 were right before and wrong afterwards, such as `Più` and `«V»`.

## Decision

The second guess counts if all of this is true:

- The first guess is Windows-1252, and the last byte is not ASCII.
- In the second guess, all bytes are valid, and the file ends in the middle of a letter.
- The text looks like a jumble in Windows-1252. There, the bytes from C0 on are nearly all letters, and those
  from 80 to BF are nearly all signs. In a Chinese, Japanese or Korean text they stand side by side, as in
  `·þÎñ`. So we count the different pairs of a letter and a sign that are next to each other. There have to be
  ten. Four are enough if at least a third of the different bytes that are not ASCII are signs.

The cut letter becomes one `�`. In a large file, it does not count against the encoding that the first part
shows (ADR-0259), if the text looks like a jumble in Windows-1252. Whether all of the file would be taken for
Windows-1252 is not checked there, because that takes as long as a guess from the whole file.

## Consequences

- This is what the app read rightly in our measurement, before and after:

  | Files | Number | Read rightly before | Now |
  | --- | --- | --- | --- |
  | Whole ones, up to 4 KB, some with a row of signs at the end | 19,064,121 | 13,966,696 | the same |
  | Whole ones that we made up from alphabets, ornaments and character tables | 8,812,607 | 2,002,467 | 2,002,330 |
  | Whole ones of more than 1 MB, most with only signs in the first part | 1,449 | 1,117 | the same |
  | Cut off, up to 20 bytes | 878,798 | 0 | 207,686 (24 %) |
  | Cut off, 21 to 50 bytes | 1,067,706 | 0 | 512,894 (48 %) |
  | Cut off, 51 to 100 bytes | 264,637 | 0 | 229,050 (87 %) |
  | Cut off, 101 to 400 bytes | 52,152 | 0 | 49,785 (95 %) |
  | Cut off, several lines, up to 4 KB | 143,660 | 0 | 140,675 (98 %) |
  | Cut off, more than 1 MB, most with only signs in the first part | 163 | 0 | 137 (84 %) |
- No whole file of up to 1 MB with a real text is recognised worse. The 137 made-up ones that are have the alphabet of
  Swedish, Finnish or Dutch and the ornament `°º¤ø,¸¸,ø¤º°` in one line, three times the same, and then a line
  that ends in a letter like `ä`. The maintainer accepted that on 2026-12-27.
- Every part of the rule is needed. Without the pairs, `German (Bone, »ß«` would open as Korean. With four pairs
  and no share of signs, a line with all the letters of Spanish would open as Chinese. Without the ten, some long
  logs would be missed: in `EUC-KR`, `EUC-JP` and most of `GBK`, 31 of the 94 bytes that a letter can end with are
  signs, which is just under a third.
- 523 of the whole files with a real text and 288,717 of the made-up ones opened in a wrong encoding before and
  now open in another wrong one. The real ones nearly all have a row of signs at the end, such as `°·°·`, and the
  made-up ones have an alphabet, such as the Polish one. Before, they were Windows-1252 and were saved without a
  question and with the bytes they had. Now the app says that a part could not be read and asks first, and if they
  open in another encoding than `GBK`, the save is refused. "Reopen as…" with Windows-1252 brings the old state back.
- A small condition does not leave these files as they were. The best one that we tried asks for a quarter of
  signs also with ten pairs. It spares 38 % of them and costs 1 in 460 of the logs that are recognised.
- A few logs of more than 1 MB that say the same thing again and again were right before and are not now, because
  the first guess is not checked there: 80,000 lines `ﾌｧｲﾙ ﾋﾗｹﾏｾﾝ ｴﾗｰﾃﾞｽ` in `Shift_JIS` and then `ﾌｧｲ` without a line
  break, or 81,000 lines with the Thai message `ไม่พบผลลัพธ์` in windows-874 and then `ไ`. They open as `GBK`. They
  were right only by luck: with `ﾌｧｲﾙ`, or with a line break at the end, they did so before too.
- When the rest of the letter has been written, `Reload` shows the whole text, because it keeps the encoding.
- A log with only a few different letters often still opens in a wrong encoding, because a few pairs say too little.
  The length matters less. Of 239,463 real texts that were cut off, up to six lines each, this many are recognised:

  | Different letters and signs that are not ASCII | up to 4 | 5 to 9 | 10 to 19 | 20 and more |
  | --- | --- | --- | --- | --- |
  | Recognised | 18 % | 64 % | 89 % | 98 % |

  A log of 1,000 rows that all say the same has only a few. We made some with six messages in each encoding and cut
  them off in each letter: 28 of 45 are recognised in `GBK`, 37 of 46 in `Big5`, 64 of 77 in `Shift_JIS`, 33 of 66 in
  `EUC-KR` and 77 of 77 in `EUC-JP`. With all six messages in one log, all are.
- The others mostly open as Windows-1252, but also as ISO-8859-5, windows-1251 or `Shift_JIS`. `Reload` keeps that,
  unless the new bytes do not fit. Once the letter is complete, "Reopen as…" corrects it for `GBK` and `Shift_JIS`.
  The other three are not in the list (#299), so the file has to be closed and opened again.
- A text can also open in a wrong encoding if it ends after two of the four bytes that some letters have in
  GB 18030, because the second one is ASCII, or after two of the three that rare letters have in `EUC-JP`.
- The half letter counts as bytes that could not be read, so the app says so and asks before the first save
  (ADR-0224). In `Shift_JIS`, `Big5`, `EUC-JP` and `EUC-KR` that save is refused, because they do not have the
  `�` (ADR-0036). As Windows-1252, the file was saved with the bytes it had. The maintainer accepted this too.
