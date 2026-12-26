# Status bar

Spec: docs/specs/status-bar.md

## Start

The app is open with an empty document.

## Steps

1. Type `The quick brown fox` and, on the next line, `jumps over it`.
2. Without counting, say how many words and how many lines there are.
3. Say in which line and column the caret is.
4. Select the word `quick` with a double-click, and say how many characters are selected. Then
   select it again by dragging over it.
5. Click somewhere in the text, so that nothing is selected.
6. Say in which encoding the file would be saved.
7. Drag a folder from the file manager into the window. Then get rid of the message.

## Expected

1. The numbers at the bottom change with every letter.
2. 7 words and 2 lines.
3. Line 2, column 14, if the caret was not moved.
4. 5 characters both times, shown only now.
5. The number of selected characters is gone. The other numbers are still there.
6. UTF-8.
7. A message at the bottom says what went wrong. It can be closed, and the numbers come back.
