# Encodings

Spec: docs/specs/encodings.md

## Start

A file `cafe.txt` that holds the word `café` in the older encoding Windows-1252. To make it:

- On Linux or macOS, in a terminal: `printf 'caf\351\n' > cafe.txt`
- On Windows, in PowerShell:
  `[IO.File]::WriteAllBytes("$pwd\cafe.txt", [byte[]](99, 97, 102, 233, 10))`

A second file `broken.txt`, which says it is UTF-8 and has one byte that UTF-8 does not allow:

- On Linux or macOS: `printf '\357\273\277one \377 two\n' > broken.txt`
- On Windows, in PowerShell:
  `[IO.File]::WriteAllBytes("$pwd\broken.txt", [byte[]](239, 187, 191, 111, 110, 101, 32, 255, 32, 116, 119, 111, 10))`

## Steps

1. Open `cafe.txt` and find out which encoding it has.
2. Add the word `Zürich`, save, close the file and open it again.
3. Add the character `€` and then the Greek letter `Ω`, and try to save.
4. Change the encoding of the file to UTF-8 and save.
5. Close the file and open it again.
6. Tell the app that it recognised the encoding wrongly, and that the file is Windows-1252.
7. Go back to the right encoding.
8. Open `broken.txt` and find out whether the whole file could be read.
9. Save it, and then use `Save As` with the same file. Let the file picker replace the file if it asks.
   Decide against it each time the app itself asks.
10. Save it again, and this time go through with it. Then save it once more.

## Expected

1. The word is shown as `café`, and an encoding is named at the bottom of the window.
2. Both words are right, and the encoding is the same as before.
3. The file is not saved. A message says that one character cannot be written in this encoding.
4. The file is saved, and the dot after its name is gone.
5. All letters are right, and the encoding is UTF-8.
6. The accented letters turn into strange characters. The file on the disk is not changed.
7. All letters are right again.
8. The text shows `�` between the two words. A message names the file and says that parts of it could
   not be read.
9. The app asks both times before it writes, and says that something would be lost. The file on the
   disk is not changed.
10. The file is saved after the answer. The next save asks nothing.
