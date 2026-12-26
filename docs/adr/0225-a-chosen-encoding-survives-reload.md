# ADR-0225: A chosen encoding survives Reload, a recognised one is recognised again

Status: proposed
Date: 2026-12-26
Issue: #213, #287
Governs: crates/core/src/document.rs, crates/core/src/app.rs

## Context

When another program has changed an open file, `Reload` reads it again. It may be in a different
encoding by then, that is, its letters may be stored as other bytes (#287). So the app has to decide
again which encoding to read it in.

The encoding of a tab was either recognised by the app (ADR-0035) or chosen by the user, often
because the app was wrong. The bytes do not always show which one it is. A file that is kept in
ISO-8859-2 looks like UTF-8 while it holds only ASCII, the plain letters and signs that both store
in the same way.

## Decision

`Reload` recognises the encoding again, as when a file is opened. But if the user chose the encoding
of the file, it is read in that one. #287 asks for this rule. It narrows ADR-0139: until now, only
the user changed the encoding of a file.

Chosen means that the user reopened the file in it with "Reopen as…", or picked another encoding in
the list and saved the file in it. One that was picked but not saved does not count, because the
file does not have it (#213). The tab remembers the choice for as long as it is open, like a chosen
language (ADR-0065).

There is another rule, which does not have to remember who chose. The file keeps the encoding it had
until its bytes speak against it: it has a BOM, or has lost the one it had, or it is valid UTF-8
with a letter that is not ASCII, or some bytes are not valid in the old encoding. That rule also
reads most files right whose encoding the user chose and another program then changed. It guesses
less, so short texts stay right, and it is less code and faster. But if one old encoding turns into
another, for example Windows-1252 into Shift_JIS, it shows wrong letters, because in Windows-1252
every byte is valid. And one damaged byte is enough to make it guess again, even if the user chose
the encoding. #386 compares the two rules case by case and asks which one should hold.

## Consequences

- A file whose encoding was recognised is read as well as if it was opened again, and the next save
  keeps the encoding it has now.
- A file whose encoding was chosen shows wrong letters or `�` if the other program saved it in a
  different one. Two examples are a file that was converted to UTF-8 while an older program still
  writes the old encoding, and one that was converted to Windows-1252 and is now UTF-8. A save after
  that can damage the file (#386).
- `Reload` can change the encoding of a tab while the text looks right. A Windows-1252 file that
  holds only ASCII for a moment becomes UTF-8, and an `é` typed after that is saved as UTF-8. A
  Polish file in ISO-8859-2 that is cut to `mąka` becomes ISO-8859-4. That one has no `ź`, so a save
  with a `ź` is refused (ADR-0036).
- A short text may be guessed wrong, although the tab had it right before. The user can correct that
  with "Reopen as…", but only if the right encoding is in the list (#299).
- If a UTF-8 file ends in the middle of a letter, as a log can while it is being written, all of it
  is read as Windows-1252 (#387).
- `Reload` takes as long as opening the file. For a large one that is not UTF-8, finding out the
  encoding alone can take over a second (#377).
