# Keyboard shortcuts

Spec: docs/specs/keyboard-shortcuts.md

## Start

The app has just been started and shows an empty document. Use only the keyboard, from the first letter
on. Use the shortcuts you know from other programs, because the app does not list its own.

## Steps

1. Type two lines of text. Select all of it, copy it, and paste it twice.
2. Take back the last change, and then do it again.
3. Go to the start of the document and select its first word.
4. Search for a word that is there more than once, and go to the next place.
5. Close the search, and type a letter.
6. Make the text larger, and bring it back to its normal size.
7. Save the document under a name.
8. Open a new tab, and close the app.

## Expected

1. The text is there twice. The first paste replaced the selected text, and the second one starts right
   where the first one ends.
2. One copy goes away and comes back.
3. The caret jumps to the start, and only the first word is selected.
4. The search opens ready for typing, and the found word is selected in the text.
5. The search is gone, and the letter is in the text. If the word you found was still selected, the
   letter takes its place.
6. No letter or sign is added to the text by a shortcut.
7. The app asks for a name, and the tab shows it afterwards.
8. The app closes without asking, because everything is saved.
