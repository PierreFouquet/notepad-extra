# Starting and crashing

Spec: docs/specs/starting-and-crashing.md

## Start

The app is installed and not running. There are two small text files, `one.txt` and `two.txt`. A
terminal is open in their folder; on Windows, PowerShell. The program is `notepad-extra` on Linux,
`notepad-extra.exe` in the folder where it was installed on Windows, and
`/Applications/Notepad Extra.app/Contents/MacOS/notepad-extra` on macOS.

## Steps

1. Start the app the way you start any other program, and close it again.
2. Start it from the terminal with both files.
3. Close it, and start it with `one.txt` and the name of a file that does not exist. Do it once more
   with the two names the other way round.
4. Change the size of the text, and change between light and dark. Then close the app, find the
   folder `notepad-extra` with the settings, and put the word `broken` in place of all text in
   `preferences.json`. Then start the app. The folder is in `~/.config` on Linux, in
   `~/Library/Application Support` on macOS and in `%APPDATA%` on Windows.
5. While the app is open, start it a second time.
6. If at any time a message says that the app has to close: press `Copy`, paste into another
   program, and then press `Close`.

## Expected

1. One window appears, with an empty document. On Windows no terminal window comes with it.
2. Each file has its tab, in the order they were given, and the last one is shown.
3. `one.txt` is open. A message says that the other file could not be read, whichever of the two
   names came first.
4. The app starts as if it were new, with the first size and in light colours.
5. A second window appears, and the first one stays as it was.
6. The pasted text names the app and its version, your system and the reason. If it could not be
   copied, the message says so.
