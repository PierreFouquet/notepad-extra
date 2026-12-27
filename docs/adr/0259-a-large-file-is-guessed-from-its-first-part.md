# ADR-0259: The encoding of a large file is guessed from its first part

Status: accepted
Date: 2026-12-26
Issue: #377
Governs: crates/core/src/encoding.rs

## Context

If a file has no BOM and is not UTF-8, the `chardetng` crate guesses its encoding (ADR-0248). From the
first byte that is not ASCII on, it tries every encoding it knows on every byte. That takes about
0.1 seconds for each MB, so 1 second for a file of 12 MB in Windows-1252, and the window does not react
meanwhile. Reading the same bytes in a known encoding takes 0.01 seconds.

A word that is only ASCII says nothing about the encoding, and the other words settle it long before the
end of a large file. We compared the guess from a first part with the one from the whole file, for four
groups of files:

- 121 published ones that are not UTF-8: dictionaries, word lists and data files from Debian, LibreOffice
  and Chromium
- 146 dictionaries that we put back from UTF-8 into the old encodings
- 1134 made from the translations of free programs, in all 24 encodings that the crate can guess apart
  from UTF-8 and ISO-2022-JP: plain text, logs, and long lines with one word that is not ASCII
- 1102 with one sign, such as `©` or `°`, before the first letter: in each of 30,000 lines, or once in a line of
  1 MB, as in a dump of a database

| Words that are not only ASCII | 12 MB in Windows-1252 | Published | Put back | Texts | A sign first |
| --- | --- | --- | --- | --- | --- |
| the whole file | 0.97 s | | | | |
| 256 KB | 0.04 s | 11 | 4 | 0 | 5 |
| 512 KB | 0.06 s | 10 | 2 | 0 | 1 |
| 1 MB | 0.10 s | 2 | 0 | 0 | 0 |

The last four columns say how many files were guessed differently. Hungarian needs the most. Up to 512 KB, a
published list of Hungarian words (`hu_HU.dic` in Debian's myspell-hu 0.99.4, ISO-8859-2) would open as
Windows-1252, with `õ` for every `ő`. The published ones include eight copies of it. With 1 MB it opens
rightly, and so do all the others that did before. The two that differ are a list of Slovenian words, which is
recognised only now, and a binary file.

The maintainer agreed to guess from the first part only, knowing that the guess can rarely come out
differently.

## Decision

- The guess is made from the first words that hold other bytes than ASCII, until they have 1 MB together. A
  word ends at a space, a line break or a quote. In the encodings that can be guessed here, no letter goes on
  after one of these.
- A word does not end at a comma or a full stop. The crate looks at those that follow Hebrew letters, to tell
  windows-1255 from ISO-8859-8.
- The words are put together, and the crate gets them in one piece, because each call costs it extra time. With
  a call for each word, some files took up to 1.7 times as long as before.
- If the file has bytes further down that are not valid in the guessed encoding, the guess is made again from
  twice as much, and so on up to the whole file. Half a letter at the very end mostly does not count (ADR-0267).

## Consequences

- A file of 12 MB is read about nine times faster: in Windows-1252 in 0.10 seconds instead of 0.97, in `GBK` in
  0.16 instead of 1.60. One of 5 MB is read about four times faster, and one of up to 1 MB takes as
  long as before, or less.
- A file with less than 1 MB of such words is recognised as before, unless it has an escape character, as a
  log with colours does. After one, the crate also looks at the ASCII that follows, and the words that are
  left out are missing there. That matters only if the file has hardly anything but one or two signs.
- The text is still read as a whole and in one encoding, and a save of the unchanged text gives back the
  same bytes. Bytes that cannot be read do not become more.
- The guess can still be wrong where the whole file would have shown the right one, if 1 MB of words with only
  a sign in them comes before the first letter. A table without spaces is like that, because a whole row is
  one word there. We made 551 with a sign in each of 42,000 rows and the letters after them, and 307 were
  guessed wrong only because of this. "Reopen as…" corrects it, if the right encoding is in the list (#299).
- A file without any space, line break or quote is one single word, so reading it takes as long as before.
- If a byte near the end does not fit, reading can take as long as before, or up to a fifth longer, because the
  guess is made several times. 12 MB of Russian take 0.42 seconds then instead of 0.35. A damaged UTF-8 file is
  the most common one (#462): its first part is valid UTF-8, which does not fit the rest.
- If the only letter that is not ASCII is at the end of 12 MB, reading takes about 8 ms longer than before,
  because the words have to be found.
- With lines instead of words, one sign in a long line would count with the whole line. In 389 of the 551
  dumps, that alone would have decided the encoding.
- Pieces from all over the file would also show letters that come late. That is more to explain, and if the
  rows of a table repeat in step with the pieces, only some of them are seen.
