# Zoom and fonts

Spec: docs/specs/zoom-and-fonts.md

## Start

The app is open with a saved file that has a few lines of text.

## Steps

1. Make the text much larger, so that it can be read from across the room.
2. Say how large it is now.
3. Bring the text back to its normal size in one go.
4. Show the text in another font.
5. Show the buttons and labels of the app in another font, without changing the text again.
6. Close the app and start it again.

## Expected

1. The text and the line numbers grow with each step. The buttons stay as they are.
2. The size is shown at the top of the window, in one outline with the buttons that change it, and has
   gone up with each step. The outline has no gaps, not even in its corners or while a button is
   pointed at or pressed, and the buttons in it touch each other.
3. The text and the shown size are as they were at the start, 14.
4. The text changes at once, and the name of the font is shown. Nothing is marked as unsaved because
   of it.
5. Buttons, tabs and the status bar change. The text does not.
6. Both fonts are still the ones that were chosen.
