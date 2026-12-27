# ADR-0248: Encoding is detected by BOM, then UTF-8, even if cut off, then a guess

Status: accepted
Date: 2026-12-26
Issue: #387, #59, #103
Governs: crates/core/src/encoding.rs

## Context

A text file does not say which encoding it is in, except when it starts with a BOM. Most files are
UTF-8, and those must come out of the app byte for byte as they went in. The rest has to be guessed
from the bytes, and a guess can be wrong.

ADR-0035 took a file for UTF-8 only if every byte is valid. But a letter that is not ASCII, such as `ü`,
has two to four bytes in UTF-8, and a log that another program is still writing can end in the middle of
one. Then the encoding of the whole file was guessed. The guess was mostly Windows-1252, and every `ü`
became `Ã¼` (#387).

## Decision

This replaces ADR-0035. The first rule that fits decides:

1. The file starts with a BOM for UTF-8, UTF-16 LE or UTF-16 BE: that encoding.
2. The bytes are valid UTF-8: UTF-8 without a BOM. The file may also end in the middle of a letter, if
   an earlier letter is not ASCII. The cut letter becomes one `�`.
3. Otherwise the `chardetng` crate guesses. ADR-0259 says from how much of the file, and ADR-0267 what happens
   if a text in `GBK` or the like ends in the middle of a letter.

The guess may be any encoding the crate knows. It can leave out ISO-2022-JP and UTF-8, because in a
web browser guessing those is harmful. We allow both: these are the user's own files, not web pages
that could run a script. So far this makes no difference, because rule 2 takes all such files first.

## Consequences

- UTF-8, the common case, is not left to a guess, with two exceptions:
  - The cut letter is the only one that is not ASCII. Then it proves nothing, because a file in
    Windows-1252 that ends in `é` looks the same. Once the letter is complete, the next `Reload` finds
    the right encoding (ADR-0247).
  - A byte that is not valid is anywhere else in the file.
- A file in another encoding is taken for UTF-8 only if every letter in it that is not ASCII looks like
  one in UTF-8.
- A save writes the `�` where the cut letter was. The app says so when it reads the file and asks before
  that save (ADR-0224).
- This takes no extra time. The check for valid UTF-8 says where it stopped and whether the file ended
  there.
- A wrong guess is possible, mostly for short files. The user corrects it by reopening the file in
  another encoding (ADR-0037, ADR-0038).
- UTF-16 without a BOM is not recognised.
- A file in ISO-2022-JP consists of ASCII bytes only, so rule 2 takes it. It opens as UTF-8, with
  its escape sequences as text.
- What happens when the guess has nothing to go on is ADR-0144.
