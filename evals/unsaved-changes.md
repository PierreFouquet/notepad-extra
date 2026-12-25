# Unsaved changes

Spec: docs/specs/unsaved-changes.md

## Start

One small text file, open in the app.

## Steps

1. Change the text, and find out from the window whether it is saved.
2. Take the change back.
3. Change the text again and close the file, but decide in the last moment to keep it open.
4. Close the file and keep the change.
5. Write something in a new document, and something in another new document.
6. Quit the app, but decide in the last moment to stay.
7. Quit the app without keeping the two new documents.

## Expected

1. A dot is next to the name on the tab and in the title of the window.
2. The dot is gone, because the text is the same as in the file.
3. A question names the file and says that it has unsaved changes. After cancelling, the tab and the
   change are still there.
4. The tab closes, and the file has the change when it is opened again.
5. Both tabs have the dot.
6. A question says that there are 2 unsaved documents. After cancelling, both are still there.
7. The app closes, and no file was written.
