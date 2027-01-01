# Editor view

Spec: docs/specs/editor-view.md

## Start

Make a text file `view.txt` with one very long paragraph, longer than a line on the screen, and
below it at least 100 short lines. Open it in the app.

For steps 4 and 14, make a file `sum.py` with the line `total = (1 + (2 * 3))`.

For step 10, make another file `starts.txt`. Its lines are `first`, then a tab and a word longer than a
line on the screen, then `12. שלום עולם`, then `last`.

## Steps

1. Read the long paragraph to its end without changing the text.
2. Go to the last line of the file, and say which number it has.
3. Hide the line numbers, and bring them back.
4. Open `sum.py`. Find out which bracket closes the first one, without counting. Then go back to
   `view.txt`.
5. Select one word with the mouse, copy it, and paste it at the end of the same line, using only the
   mouse.
6. Change the wrapping and hide the line numbers. Close the app without saving, start it again and
   open `view.txt` again.
7. Turn wrapping off. Move the view to the right until you see the end of the long paragraph. Then turn
   the mouse wheel until only short lines are left, and select one word of a short line by dragging. Show
   the line numbers again, go back to the end of the long paragraph, and click on its line number.
8. Go back to the start of the file. Search for a word near the end of the long paragraph that is
   nowhere else in the file, then close the search.
9. Put the caret at the start of the long paragraph, and then at its end, using only the keyboard.
   Double-click the first letter of its last word. Go to the start of the file with the keyboard, turn the mouse wheel until
   you cannot see it any more, and press the same keys again.
10. Open `starts.txt` and turn wrapping on. Press End and then the right arrow key, so that the caret goes
    to the start of the next line. Type a letter there. Get to the Hebrew line in the same way, and walk
    through it with the left arrow key. Then go to the start of `view.txt`, turn the mouse wheel until you
    cannot see the caret any more, switch to the other theme, and scroll back up.
11. Make the text so large that only a few lines fit into the window. Turn the mouse wheel a few steps
    down and then up again, once with wrapping and once without.
12. Put an empty line between two of the short lines. Select that empty line and nothing else, using only
    the keyboard.
13. Click with the right button of the mouse in the bottom right corner of the text.
14. Open `sum.py` again. At its end, type `(` on a line of its own, and say whether the app found a partner for
    it, without going by colours. Type a few more words behind it, and say it again. Then close the
    bracket. Do the same at the end of `view.txt`.
15. Save a new file as `list.md` with a list of three things, numbered `1)`, `2)` and `3)`, and below it
    `[a link](somewhere` without its last bracket. Say what the app thinks is wrong. Then make the text as
    large as in step 11 and say it again.

16. Select from the middle of one short line to the middle of another one further down without dragging.
    Then drag from a short line past the bottom edge of the window, and wait. Take out the last word of a
    line with one key. Then see the end of the long paragraph without dragging the bar at the bottom or
    moving the caret.

## Expected

1. Either the view can be moved to the right, or the paragraph can be made to continue on the next
   row. It is clear how to do at least one of the two.
2. A bar on the right shows how far down the view is. The number beside the last line is the same as
   the number of lines in the status bar.
3. The numbers go away, the text moves to the left, and both come back.
4. With the caret beside the first bracket, that bracket and the last one are both marked. While
   something is selected, neither of them is.
5. The word is there a second time, right behind the end of the line, and the document is marked as
   unsaved.
6. Wrapping and line numbers are as you left them.
7. The bar at the bottom covers no text. The short lines are shown from their start, and exactly the
   letters you dragged over are selected. After the click on the number, you see the start of the
   paragraph, with the caret in front of its first letter.
8. You see the whole word, and it is marked.
9. The start of the paragraph comes into view, and then its end, with the caret behind the last
   character. The double-click marks the last word and no other, and the text does not move. Both times,
   the keys take you back to the start of the file.
10. The app stays open. In `starts.txt` you can see the caret all the time, and the letter appears where
    it was. In the Hebrew line the caret begins at the right edge of the window and goes to the left. In
    `view.txt` the caret is still at the start.
11. The line numbers move with the text. No text, no number, and no part of one, is on the status bar or
    on the tabs.
12. A narrow block shows that the empty line is selected.
13. A menu opens beside the pointer, and all of its entries can be read.
14. In `sum.py` the bracket has a line under it, which a bracket with a partner does not have. After the
    words, the line and the box behind the bracket are still there. When you close the bracket, the line
    goes. Both brackets then have a box in another colour, because the caret is beside one of them. In `view.txt`
    no bracket is ever marked, because it is plain text. So you cannot tell there.
15. Only the `(` of the link is marked, and no number of the list. In the large text, the line under the
    bracket is thicker and just as easy to see.
16. A click with Shift held selects up to the pointer. The drag scrolls on while you wait. Ctrl+Backspace,
    or Option+Backspace on a Mac, takes the whole word. Shift and the wheel move the view sideways.
