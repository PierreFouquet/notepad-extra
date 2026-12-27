# Undo and redo

Spec: docs/specs/undo-and-redo.md

## Start

A text file with at least a hundred lines, just opened in the app. You can make one by copying a long
article into a new document. Save it, close it and open it again.

## Steps

1. Go to the end, type a short sentence, start a new line and type a second sentence.
2. Take back the second sentence only.
3. Bring it back.
4. Scroll to the top, delete one word there, scroll to the bottom, and take the deletion back.
5. Save the file, and then take back one more step.
6. Keep taking back until nothing changes any more.
7. Copy two lines that end as on an old Mac. To do so, type
   `printf 'one\rtwo' | xclip -selection clipboard` in a terminal, on a Mac `printf 'one\rtwo' | pbcopy`,
   or in PowerShell ``Set-Clipboard "one`rtwo"``. Go to the end of the text, type `abc`, paste, and type
   `xyz`. Then take back one step, and another one.
8. Click right behind a word in the middle of a line, type a space and another word, and take back one
   step.

## Expected

1. Both sentences are at the end of the text.
2. The whole second sentence is gone at once. The first one is still there, and so is the empty line
   after it.
3. The second sentence is there again.
4. The word is back, and the view has moved to it.
5. Undo still works after saving, and the dot after the name says that the text is no longer the
   saved one.
6. The text is as it was when the file was opened. Nothing else happens when there is nothing left
   to take back.
7. The pasted text takes up two lines. The first step takes back only `xyz`, and the second one only the
   pasted text, so that `abc` is still there.
8. The new word is gone, and so is its space. The line is as it was before.
