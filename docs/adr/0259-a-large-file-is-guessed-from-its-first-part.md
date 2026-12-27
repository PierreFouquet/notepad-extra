# ADR-0259: The encoding of a large file is guessed from its first part

Status: accepted
Date: 2026-12-26
Issue: #377
Governs: crates/core/src/encoding.rs

## Context

If a file has no BOM and is not UTF-8, the `chardetng` crate guesses its encoding (ADR-0248). From the
first byte that is not ASCII on, it tries every encoding it knows on every byte. That takes 0.11 seconds
for each MB, so 1.3 seconds for a file of 12 MB in Windows-1252, and the window does not react meanwhile.
Reading the same bytes in a known encoding takes 0.01 seconds.

Lines that are only ASCII change nothing about the guess. The other lines settle it long before the end of
a large file. We measured this with 1512 files of about 1 MB, made from the translations of free programs
in 38 languages and in all 24 encodings that the crate can guess, apart from UTF-8 and ISO-2022-JP. Some
were plain text, some were logs, and some had one word that is not ASCII in each long line. This is how
often the guess from a first part differs from the one from the whole file:

| Part, only lines that are not ASCII | Time | Other guess | Of these, only the whole file was guessed right |
| --- | --- | --- | --- |
| 16 KB | 2 ms | 23 | 17 |
| 64 KB | 7 ms | 8 | 5 |
| 128 KB | 14 ms | 3 | 1 |
| 256 KB | 28 ms | 1 | 0 |
| 512 KB | 56 ms | 2 | 1 |

One can also count only the bytes that are not ASCII. How many are needed depends on the language: after
4,096 of them the guess still differed for 10 files, most of them Greek, although a log in German with that
many is 250 KB long. The time depends on the length of the lines, so that is what we count.

The maintainer agreed to guess from the first part only, knowing that the guess can rarely come out
differently.

## Decision

- The guess is made from the first lines that hold other bytes than ASCII, until they have 256 KB
  together. The last one is read to its end, so no letter is cut in half.
- If the file has bytes further down that are not valid in the guessed encoding, the guess is made from
  the whole file, as before.

## Consequences

- A file of 12 MB in Windows-1252 is read in 0.04 seconds instead of 1.3.
- A file with less than 256 KB of such lines is recognised exactly as before.
- The text is still read as a whole and in one encoding, and a save of the unchanged text gives back the
  same bytes. Bytes that cannot be read do not become more.
- The guess can be wrong where the whole file would have shown the right one. That needs 256 KB of lines
  with hardly anything but one sign, such as `±` or `»`, and the letters after them. Of 551 files that we
  made like that, 285 were guessed wrong only because of this. "Reopen as…" corrects it, if the right
  encoding is in the list (#299).
- Three kinds of files take as long as before: one with a byte that does not fit, one without line breaks,
  and a UTF-8 file with a damaged byte (#462). In the last one, the first part is valid UTF-8, which does
  not fit the rest.
- If the only letter that is not ASCII is at the end of 12 MB, reading takes about 7 ms longer than before,
  because the lines have to be found.
- Pieces from all over the file would also show letters that come late. That is more to explain, and only
  such rare files would gain from it.
