# ADR-0247: Reload keeps the encoding unless the bytes show a different one

Status: accepted
Date: 2026-12-26
Issue: #386, #287, #213
Governs: crates/core/src/encoding.rs, crates/core/src/app.rs, crates/core/src/app/outside_changes.rs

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

- The file starts with a BOM, or it had one and has none now. An empty file shows nothing, so it
  keeps its encoding and its BOM.
- It is UTF-8 and has a letter that is not ASCII, such as `é` or `日`.
- Some of its bytes are not valid in the encoding it had. If that is not UTF-8, half a letter at the end
  does not count. It is shown as one `�`. For UTF-8, ADR-0248 has the rule.

Then the encoding is recognised again, as when a file is opened. It does not matter who chose the old
one, so the tab does not remember that. An encoding that was only picked in the list and not saved does
not count, because the file does not have it (#213).

Like ADR-0225, this narrows ADR-0139, which says that only the user changes the encoding.

## Consequences

- A file that was converted to UTF-8 is read right, whoever did it. One that was converted from UTF-8 is
  recognised as when it is opened, so a short text can still be guessed wrong (#450). Otherwise short
  texts are not guessed again.
- A file that is empty for a moment keeps its encoding, and what is typed then is saved in it. One that holds
  only ASCII keeps it too, unless it has lost its BOM. Then it becomes UTF-8.
- `Reload` no longer has to guess the encoding of most files that are not UTF-8. For 12 MB in
  Windows-1252 that takes 0.02 seconds instead of about one second.
- Some files are read in a wrong encoding, because the bytes do not show it. "Reopen as…" corrects that
  if the right encoding is in the list (#299):
  - A file that goes from one old encoding to another, if its bytes are valid in the first one too. In
    Windows-1252 and the like, every byte is.
  - UTF-16 without a BOM. A file that has lost its BOM looks like UTF-8 or Windows-1252 with a zero byte
    beside each letter. And a file that never had one, but was reopened as UTF-16, can show Chinese
    letters if it is in ASCII or an old encoding now.
  - A few very short texts in `GBK` that are also valid UTF-8, such as the single letter `一`.
  - A file in `Shift_JIS` or `GBK` that is turned into Windows-1252 and ends in a letter like `é`, without a
    line break. The `é` looks like the first half of a letter, so `café` is shown as `caf�`.
- One damaged byte is enough for the encoding to be guessed, and the guess is mostly Windows-1252. "Reopen
  as…" does not help then, because it refuses the right encoding (ADR-0037):
  - A UTF-8 file with a damaged byte, such as a log into which an older program wrote one line. Every `ü`
    is shown as `Ã¼`. If the byte is put right, `Reload` finds UTF-8 again.
  - A file in `Shift_JIS` or `GBK` with a damaged byte. When the byte is right again, it stays
    Windows-1252, and "Reopen as…" corrects it.
- The bytes of a cut letter count as bytes that could not be read, so the next save asks first (ADR-0224).
  In UTF-8, UTF-16 and `GBK` it then writes the `�`. In `Shift_JIS` and the like it is refused, because they
  do not have that character (ADR-0036).
- An encoding that was guessed wrong when the file was opened is kept too. With ADR-0225 the next `Reload`
  could correct it. Two kinds of files are affected:
  - Some short Japanese texts (#450).
  - Logs in `Shift_JIS`, `GBK` and the like that are opened while their last letter is cut off, if they have only a
    few different letters (ADR-0267). They open in a wrong encoding, mostly as Windows-1252. Once the letter is
    complete, "Reopen as…" corrects that for these two. `Big5`, `EUC-JP` and `EUC-KR` are not in the list (#299),
    so the file has to be closed and opened again.
