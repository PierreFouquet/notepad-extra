# ADR-0225: A chosen encoding survives Reload, a recognised one is recognised again

Status: superseded by ADR-0247
Date: 2026-12-26
Issue: #213, #287
Governs: crates/core/src/document.rs, crates/core/src/app.rs, crates/core/src/app/outside_changes.rs

## Context

When another program has changed an open file, `Reload` reads it again. By then the file may be in a
different encoding, that is, its letters may be stored as other bytes (#287). The bytes do not always
say which one it is. A file kept in ISO-8859-2 looks like UTF-8 while it holds only plain letters and
signs (ASCII), which both store in the same way.

There are two ways to decide, and #386 compares them case by case:

1. Recognise the encoding again, unless the user chose it. The tab has to remember that.
2. Keep the old encoding until the bytes speak against it: a BOM came or went, the file is valid UTF-8
   with a letter that is not ASCII, or some bytes are not valid in the old encoding. The tab has to
   remember nothing, and more short and converted files are read right. But a file that goes from
   Windows-1252 to Shift_JIS shows wrong letters, and one damaged byte can overrule the user.

## Decision

The first, as #287 asks. This narrows ADR-0139: until now, only the user changed the encoding.

Chosen means that the user reopened the file in it with "Reopen as…", or picked another one in the
list and saved. A pick that was not saved does not count, because the file does not have that encoding
(#213). The tab remembers the choice for as long as it is open, like a chosen language (ADR-0065).

## Consequences

- If the user chose the encoding and another program saves the file in a different one, the tab can
  show wrong letters or `�`, and a save after that can damage the file (#386). An example is a file
  that was converted to UTF-8 while an older program still writes the old encoding.
- If not, `Reload` can change the encoding while the text looks right. A Windows-1252 file that holds
  only ASCII for a moment becomes UTF-8, and an `é` typed after that is saved as UTF-8. Or the new
  encoding lacks a letter, and the next save is refused (ADR-0036).
- A short text may be guessed wrong, although the tab had it right before. "Reopen as…" corrects that
  if the right encoding is in the list (#299).
- `Reload` now has the weak points of opening a file: a UTF-8 file that ends in the middle of a letter
  is read in the wrong encoding (#387), and a large file that is not UTF-8 can take over a second
  longer (#377).
