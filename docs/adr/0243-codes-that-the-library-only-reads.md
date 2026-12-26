# ADR-0243: A save finds the codes that the library only reads

Status: proposed
Date: 2026-12-26
Issue: #425
Governs: crates/core/src/encoding.rs

## Context

A code is the byte or the bytes that stand for one character. `encoding_rs`, the library that reads and
writes them, follows the standard of web browsers (ADR-0141). There, many codes of `Shift_JIS`,
`EUC-JP`, `Big5` and `GBK` are read but never written, so a file that has one of them could not be
saved. The maintainer decided in #425 that whatever such a file can be read with can also be saved.

That leaves four things open: which code to write if several are read as the same character, what to do
with a text that needs more than GBK, what the status bar calls such a file, and what happens to a `�`.

GBK has no code for an `ö` or an emoji, for example. GB 18030 is GBK with more codes, which have four
bytes, and it has one for nearly every character. A file in it is recognised as `GBK`. The two differ in
one point: `€` is `80` in GBK and `A2 E3` in GB 18030, and `iconv` refuses each of these two codes in
the other encoding.

## Decision

- If the library has a code for a character, the app writes that one, as before.
- Otherwise it tries all codes and takes the one that is read as this character, or the lowest if there
  are several. So the app needs no table of its own.
- If GBK lacks a character of the text, the whole text is written in GB 18030, with `A2 E3` for `€`.
- The status bar still says `GBK`.
- A `�` is still refused, although GB 18030 has a code for it. It may stand for bytes that could not be
  read, for example after `Reload` when the file was damaged, and the save would destroy them without a
  word. Once the app asks before that (#214), this exception can go.

## Consequences

- Until now the app refused to save an `ö` or an emoji in `GBK` and said so. Now it saves them, also when
  they were just typed or when a file in another encoding is converted. A program that only knows GBK
  cannot read them, nor the `€` in the same file, and the app does not say so. A text that GBK has is
  written as before.
- There is another way, which keeps that warning: `GB18030` becomes an encoding of its own. A file with a
  code of four bytes or `A2 E3` is recognised as `GB18030`, the status bar says so, and in `GBK` the app
  goes on refusing what GBK lacks. That would also solve #451 (below). But an emoji typed into a file in
  `GBK` would be refused as before, and the user could only choose `GB18030` once it is in the list
  (#299).
- An unchanged character can get another code than it had, if two codes are read as the same. The text
  does not show which one it was. The app would have to remember the code of each such character through
  every edit.
- For 13 characters of `Big5` and 280 of `EUC-JP`, the app writes a code that `iconv` and Python refuse,
  although they can read the other one, which the file may have had. Some of these characters are common:
  `嘅` is the Cantonese word for "of", and `№` and the names `鄧` and `煜` are among the 280. The library
  itself writes these codes, except for `瀞`, `覩`, `鍮` and `靝` in `Big5`. There the app takes the
  lowest, and the highest would be wrong for six others.
- This was so before, but only if the library had a code for all other characters of the text. It has none
  for `哋`, for example. So a file from Hong Kong with `嘅` and `哋` could not be saved, and it stayed whole.
  Now it is written without a word, and `iconv` and Python stop at the first `嘅`. The app still reads it,
  and so does every program that follows the same standard. #NNN is about writing the other code.
- Always writing GB 18030 would be simpler, but it would change every `€` in a GBK file. As it is, a file
  in GB 18030 that has a `€` but no code of four bytes gets `80` for it, as before (#451). The app cannot
  tell the two files apart by their text.
- Finding the codes takes 1 to 4 ms. Only a save that needs them or is refused does it, so they are not
  kept. A text that needs GB 18030 is encoded twice, because the app only finds that out on the way. All
  other saves take as long as before.
