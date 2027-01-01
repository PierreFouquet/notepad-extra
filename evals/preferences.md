# Preferences

Spec: docs/specs/preferences.md

## Start

The app is open. Note the size of the text, the fonts, whether it is light or dark, and whether
there are line numbers.

## Steps

1. Change the size of the text and one of the fonts, turn the line numbers off, and change between
   light and dark.
2. Look for a way to save these settings.
3. Close the app and start it again.
4. Open any file, and make a second tab.
5. Put everything back as it was at the start.
6. Change the size of the text a few times and close the app at once. Start it again.
7. Close the app. Take it with you on a stick: put the program itself (the `.exe`, the `.AppImage`
   or `Notepad Extra.app`) there, and keep its settings there too, as the description of the app
   says. Start it, change a setting, close it and start it again.

## Expected

1. Each change shows at once.
2. There is none, and it is clear in step 3 that none is needed.
3. All four changes are still there.
4. They hold for every tab, and the file is not marked as unsaved.
5. Every setting can be put back where it was changed.
6. The last size is kept. Closing shows nothing, unless the drive is very slow. Then it says that it
   is saving the settings.
7. A folder `data` beside the app is enough. The change is still there, it is in `data` on the
   stick, and the settings on the computer are as before.
