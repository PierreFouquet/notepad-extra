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

A log `chinese.log` in GBK. It ends in the middle of a letter too:

- On Linux or macOS: `printf '2026-12-26 \267\376\316\361\322\321\306\364\266\257\n2026-12-26 \264\355\316\363\241' > chinese.log`
- On Windows, in PowerShell:
  `[IO.File]::WriteAllBytes("$pwd\chinese.log", [byte[]](50, 48, 50, 54, 45, 49, 50, 45, 50, 54, 32, 183, 254, 206, 241, 210, 209, 198, 244, 182, 175, 10, 50, 48, 50, 54, 45, 49, 50, 45, 50, 54, 32, 180, 237, 206, 243, 161))`

A file `broken.txt`, which says it is UTF-8 and has one byte that UTF-8 does not allow:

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
8. Add a word and do not save it. Tell the app again that the file is Windows-1252, but do not
   lose the word you added.
9. Tell the app once more, and give up the word this time.
10. Make a new file with the price `5¥` in it, and save it in the encoding Shift_JIS.
11. Open `hello.txt`, add a word and save. Close the file and open it again.
12. Open `server.log`.
13. Open `broken.txt` and find out whether the whole file could be read.
14. Save it, and then use `Save As` with the same file. Let the file picker replace the file if it asks.
    Decide against it each time the app itself asks.
15. Save it again, and this time go through with it. Then save it once more.
16. Open `chinese.log` and find out which encoding it has.
17. Let the program write the rest of the letter, and load the file again when the app offers it:
    - On Linux or macOS: `printf '\243\n' >> chinese.log`
    - On Windows, in PowerShell: `$f = [IO.File]::Open("$pwd\chinese.log", "Append"); $f.Write([byte[]](163, 10), 0, 2); $f.Close()`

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
12. It shows `Größe gepr` and one replacement character `�`. A message says that parts of the file could
    not be read. Once it is closed, the status bar shows UTF-8.
13. The text shows `�` between the two words. A message names the file and says that parts of it could
    not be read.
14. The app asks both times before it writes, and says that something would be lost. The file on the
    disk is not changed.
15. The file is saved after the answer. The next save asks nothing.
16. It shows `2026-12-26 服务已启动`, and below that `2026-12-26 错误` with one replacement character `�`. A message
    says that parts of the file could not be read. Once it is closed, the status bar shows GBK.
17. The replacement character is now the full stop `。`, and no message says that something could not be read.
