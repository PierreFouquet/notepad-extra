# Changes from outside

Spec: docs/specs/changes-from-outside.md

## Start

A small text file `notes.txt`, open in the app and also in another text editor, such as the one that
came with the system.

## Steps

1. Add a line in the other program and save it there. Look at the app.
2. Take over the new text.
3. Add a word in the app without saving. Then change and save the file in the other program again, wait
   until the app says so, and add another word without clicking into the text.
4. Keep the text you have in the app.
5. Change and save the file in the other program once more, and then save in the app.
6. Do not overwrite the file.
7. In the app, choose UTF-16 LE as the encoding of the file, and do not save.
8. Close the file in the other program. Now a program that uses the older encoding Windows-1252
   writes to it. For that, open a terminal in the folder of the file. On Linux or macOS, enter
   `printf 'caf\351\n' > notes.txt`. On Windows, in PowerShell, enter
   `[IO.File]::WriteAllBytes("$pwd\notes.txt", [byte[]](99, 97, 102, 233, 10))`. Take over the new
   text.
9. Choose UTF-8 as the encoding and save. Then let the older program write the file once more, with
   the same command as before, and take over the new text.
10. Delete or rename the file outside the app, and find out what happened to your text.

## Expected

1. Within a few seconds the app says that the file changed on disk. The text in the app is still the
   old one.
2. The text in the app is the one from the other program, and the message is gone.
3. The message now also says that there are unsaved edits. Both words are there.
4. The message goes away, and the text stays as it was.
5. A question says that the file changed and asks whether to overwrite it.
6. The file still has the text of the other program, and the app still has yours.
7. The app names the new encoding, and your text has not changed.
8. The text is `café`, with an `é` and no strange character. The app names the encoding that the file
   has now, and nothing is unsaved.
9. The text is `café` again, with an `é` and no strange character. The app names the older encoding.
10. The app says that the file was deleted or moved and that the text is kept. It offers to save it
    somewhere else.
