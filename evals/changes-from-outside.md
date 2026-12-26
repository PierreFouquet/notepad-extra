# Changes from outside

Spec: docs/specs/changes-from-outside.md

## Start

A small text file `notes.txt`, open in the app and also in another text editor, such as the one that
came with the system.

## Steps

1. Add a line in the other program and save it there. Look at the app.
2. Take over the new text.
3. Add a word in the app without saving. Then change and save the file in the other program again.
4. Keep the text you have in the app.
5. Change and save the file in the other program once more, and then save in the app.
6. Do not overwrite the file.
7. Close the file and choose to save it, but do not overwrite the version of the other program. Then
   try the same by quitting the app.
8. Delete or rename the file outside the app, and find out what happened to your text.

## Expected

1. Within a few seconds the app says that the file changed on disk. The text in the app is still the
   old one.
2. The text in the app is the one from the other program, and the message is gone.
3. The message now also says that there are unsaved edits. The added word is still there.
4. The message goes away, and the text stays as it was.
5. A question says that the file changed and asks whether to overwrite it.
6. The file still has the text of the other program, and the app still has yours.
7. Both times the question from step 5 comes before anything is written. The file and the app stay
   open, with your text, and the text of the other program is still in the file.
8. The app says that the file was deleted or moved and that the text is kept. It offers to save it
   somewhere else.
