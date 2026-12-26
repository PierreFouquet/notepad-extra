# ADR-0225: A chosen encoding survives Reload, a recognised one is recognised again

Status: proposed
Date: 2026-12-26
Issue: #213, #287
Governs: crates/core/src/document.rs, crates/core/src/app.rs

## Context

When another program has changed an open file, `Reload` reads it again. The app has to know the
encoding for that, and the other program may have saved the file in a different one (#287).

A tab has its encoding from one of two places. Either the app recognised it (ADR-0035), or the user
chose it, often because the app had recognised it wrongly. The bytes do not say which. A file that
the user keeps in ISO-8859-2 looks like UTF-8 while it holds only ASCII, and so does UTF-16 without
a BOM.

## Decision

`Reload` recognises the encoding again, as when a file is opened. But if the user chose the encoding
of the file, it is read in that one.

Chosen means that the user reopened the file in it with "Reopen as…", or picked another encoding in
the list and saved the file in it. One that was picked but not saved does not count, because the
file does not have it (#213). The tab remembers the choice for as long as it is open, like a chosen
language (ADR-0065).

The other way was to remember nothing, and to keep the old encoding whenever the bytes are valid in
it. But in Windows-1252 every byte is valid. If the other program changed such a file to Shift_JIS,
the tab would show wrong letters, although opening the file shows the right ones.

## Consequences

- A file that the other program saved in a different encoding is read right, and the next save keeps
  that encoding.
- `Reload` can change the encoding of a tab without the user picking one. If a Windows-1252 file
  holds only ASCII for a moment, `Reload` makes it UTF-8. An `é` typed after that is saved as UTF-8,
  and a program that expects Windows-1252 shows `Ã©`.
- A short text may be guessed wrong, although the tab had it right before. The user corrects it with
  "Reopen as…", and from then on it stays.
- If a UTF-8 file ends in the middle of a letter, as a log can while it is being written, all of it
  is read as Windows-1252 (#387).
- Bytes that are not valid in a chosen encoding are shown as `�` (ADR-0037). That happens too when a
  file was converted to UTF-8 and an older program writes it in its old encoding again. Whether a
  choice should count for UTF-8 is open (#386).
- `Reload` takes as long as opening the file. For a large one that is not UTF-8, finding out the
  encoding alone can take over a second (#377).
