# Encodings

Spec: docs/specs/encodings.md

## Start

A file `cafe.txt` that holds the word `café` in the older encoding Windows-1252. To make it:

- On Linux or macOS, in a terminal: `printf 'caf\351\n' > cafe.txt`
- On Windows, in PowerShell:
  `[IO.File]::WriteAllBytes("$pwd\cafe.txt", [byte[]](99, 97, 102, 233, 10))`

A file `hello.txt` with a Chinese greeting and an emoji, in an encoding that is common in China:

- On Linux or macOS: `printf '\304\343\272\303\224\071\374\066\n' > hello.txt`
- On Windows, in PowerShell:
  `[IO.File]::WriteAllBytes("$pwd\hello.txt", [byte[]](196, 227, 186, 195, 148, 57, 252, 54, 10))`

A log `server.log` in UTF-8, as it can be while a program is still writing it. It ends in the middle of
an `ü`:

- On Linux or macOS: `printf 'Gr\303\266\303\237e gepr\303' > server.log`
- On Windows, in PowerShell:
  `[IO.File]::WriteAllBytes("$pwd\server.log", [byte[]](71, 114, 195, 182, 195, 159, 101, 32, 103, 101, 112, 114, 195))`

## Steps

1. Open `cafe.txt` and find out which encoding it has.
2. Add the word `Zürich`, save, close the file and open it again.
3. Add the character `€` and then the Greek letter `Ω`, and try to save.
4. Change the encoding of the file to UTF-8 and save.
5. Close the file and open it again.
6. Tell the app that it recognised the encoding wrongly, and that the file is Windows-1252.
7. Go back to the right encoding.
8. Add a word and do not save it. Tell the app again that the file is Windows-1252, but do not
   lose the word you added.
9. Tell the app once more, and give up the word this time.
10. Make a new file with the price `5¥` in it, and save it in the encoding Shift_JIS.
11. Open `hello.txt`, add a word and save. Close the file and open it again.
12. Open `server.log`.

## Expected

1. The word is shown as `café`, and an encoding is named at the bottom of the window.
2. Both words are right, and the encoding is the same as before.
3. The file is not saved. A message says that one character cannot be written in this encoding.
4. The file is saved, and the dot after its name is gone.
5. All letters are right, and the encoding is UTF-8.
6. The accented letters turn into strange characters. The file on the disk is not changed.
7. All letters are right again.
8. A question says that the file has unsaved changes and that they will be lost. After cancelling,
   the word is still there, and all letters are right.
9. The word is gone, and the accented letters are strange characters again.
10. The file is not saved. A message says that one character cannot be written in this encoding.
11. The file is saved. It shows `你好😀` and the new word, and the encoding is the same as before.
12. It shows `Größe gepr` and one replacement character `�`, and the encoding is UTF-8.
