# ADR-0247: Reload keeps the encoding unless the bytes show a different one

Status: accepted
Date: 2026-12-26
Issue: #386, #287
Governs: crates/core/src/encoding.rs, crates/core/src/app.rs

## Context

When another program has changed an open file, `Reload` reads it again. By then the file may be in a
different encoding, that is, its letters may be stored as other bytes (#287). The bytes do not always
say which one it is. A file kept in ISO-8859-2 looks like UTF-8 while it holds only plain letters and
signs (ASCII), which both store in the same way.

ADR-0225 let `Reload` recognise the encoding again unless the user had chosen it. If the user had, and
another program then saved the file in a different one, the tab showed wrong letters (#386). In all other
files the encoding was guessed again at every `Reload`, and a short text is easily guessed wrong,
although the tab had it right before.

## Decision

This replaces ADR-0225. `Reload` keeps the encoding that the file had when it was last loaded or saved,
unless the bytes show a different one:

- The file starts with a BOM, or it had one and has none now.
- It is UTF-8 and has a letter that is not ASCII, such as `é` or `日`.
- Some of its bytes are not valid in the encoding it had.

Then the encoding is recognised again, as when a file is opened. It does not matter who chose the old
one, so the tab does not remember that.

Like ADR-0225, this narrows ADR-0139, which says that only the user changes the encoding.

## Consequences

- A file that was converted to UTF-8 or from UTF-8 is read right, whoever did it. A file that holds only
  ASCII for a moment keeps its encoding, and short texts are not guessed again.
- `Reload` no longer has to guess the encoding of most files that are not UTF-8. For 12 MB in
  Windows-1252 that takes 0.02 seconds instead of about one second.
- Some files are read in a wrong encoding, because the bytes do not show it. "Reopen as…" corrects that
  if the right encoding is in the list (#299):
  - A file that goes from one old encoding to another, if its bytes are valid in the first one too. In
    Windows-1252 and the like, every byte is.
  - UTF-16 without a BOM. A file that has lost its BOM looks like UTF-8 or Windows-1252 with a zero byte
    beside each letter. And a file that never had one, but was reopened as UTF-16, shows Chinese letters
    if it holds only ASCII now.
  - A file in `Shift_JIS` or `GBK` with one damaged byte, or one that is read while its last letter is
    only half written. It is mostly taken for Windows-1252, and it stays that when the bytes are right
    again.
  - A few very short texts in `GBK` that are also valid UTF-8, such as the single letter `一`.
- An encoding that was guessed wrong when the file was opened is kept too, as for some Japanese texts
  (#450). With ADR-0225 the next `Reload` could correct it, once the text had grown.
