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
7. Delete or rename the file outside the app, and find out what happened to your text.

## Expected

1. Within a few seconds the app says that the file changed on disk. The text in the app is still the
   old one.
2. The text in the app is the one from the other program, and the message is gone.
3. The message now also says that there are unsaved edits. Both words are there.
4. The message goes away, and the text stays as it was.
5. A question says that the file changed and asks whether to overwrite it.
6. The file still has the text of the other program, and the app still has yours.
7. The app says that the file was deleted or moved and that the text is kept. It offers to save it
   somewhere else.
