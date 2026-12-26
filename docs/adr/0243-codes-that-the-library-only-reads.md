# ADR-0243: A save finds the codes that the library only reads

Status: proposed
Date: 2026-12-26
Issue: #425
Governs: crates/core/src/encoding.rs

## Context

`encoding_rs` follows the standard of web browsers (ADR-0141). There, many codes of `Shift_JIS`,
`EUC-JP`, `Big5` and `GBK` are read but never written, so a file that has one of them could not be
saved. The maintainer decided in #425 that whatever such a file can be read with can also be saved.

That leaves four things open: which code to write if several are read as the same character, what to do
with a text that needs more than GBK, what the status bar calls such a file, and what happens to a `�`.

GBK has no code for an emoji, for example. GB 18030 is GBK with more codes, which have four bytes, and
it has one for nearly every character. A file in it is recognised as `GBK`. The two differ in one point: `€` is
`80` in GBK and `A2 E3` in GB 18030, and `iconv` refuses each of these two codes in the other encoding.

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

- An unchanged character can get another code than it had, if two codes are read as the same. The text
  does not show which one it was. The app would have to remember the code of each such character through
  every edit.
- In `Big5`, ten characters that the library does not write have two codes. `iconv` reads only one of
  the two, and for four of the ten the app writes the other one. The higher code would be wrong for the
  other six.
- A program that knows GBK but not GB 18030 shows something else for a code of four bytes. A text that
  GBK has is written as before.
- Always writing GB 18030 would be simpler, but it would change every `€` in a GBK file. The other way
  round, a file in GB 18030 that has a `€` but no code of four bytes gets `80` for it, as before. The
  app cannot tell the two files apart by their text.
- Finding the codes takes 1 to 4 ms. Only a save that needs them or is refused does it, so they are not kept. A text
  that needs GB 18030 is encoded twice, because the app only finds that out on the way. All other saves
  take as long as before.
