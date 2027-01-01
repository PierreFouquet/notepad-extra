# Keyboard shortcuts

Spec: docs/specs/keyboard-shortcuts.md

## Start

The app has just been started and shows an empty document. Use only the keyboard, from the first letter
on. Use the shortcuts you know from other programs, because the app does not list its own.

## Steps

1. Type two lines of text. Select all of it, copy it, and paste it twice.
2. Take back the last change, and then do it again.
3. Go to the start of the document and select its first word.
4. Search for a word that is there more than once, and go to the next place. Delete the last letter of
   the search, and take that back as you did in step 2.
5. Make the text larger, and bring it back to its normal size.
6. Close the search, and type a letter.
7. Type a heading and three short lines under it, as for a list. Put wide space between two words with a
   single key. Then move all three lines to the right at once, further to the right, and back a little.
   Move only the last of them back to the left edge, with the caret at its end.
8. Save the document under a name.
9. Switch your keyboard to Russian, or to another language with letters of its own. Type a word,
   select it, search for it, close the search, and save.
10. Switch your keyboard back. Select everything, copy it, and paste it again and again, until the app
    needs a moment for it. Right after one more paste, start a search and type a word, without waiting.
11. Save, open a new tab, go back and forth between the two tabs, close the new one, and close the app.

## Expected

1. The text is there twice. The first paste replaced the selected text, and the second one starts right
   where the first one ends.
2. One copy goes away and comes back.
3. The caret jumps to the start, and only the first word is selected.
4. The search opens ready for typing, and the found word is selected in the text. The letter comes back
   into the search, and the text has not changed.
5. No letter or sign is added to the text or to the search by a shortcut.
6. The search is gone, and the letter is in the text. If the word you found was still selected, the
   letter takes its place.
7. Tab does all of it, and Shift+Tab moves the lines back. They stay selected, and the heading stays where
   it is. Shift+Tab also moves the single line back, and the caret is still at its end.
8. The app asks for a name, and the tab shows it afterwards.
9. The same shortcuts work, on the same keys as before.
10. The whole word is in the search, and no letter of it is in the text.
11. The tabs change and the new one closes. The app closes without asking, because everything is saved.
