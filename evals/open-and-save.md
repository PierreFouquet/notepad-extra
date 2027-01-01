# Opening and saving files

Spec: docs/specs/open-and-save.md

## Start

A folder with two small text files, `one.txt` and `two.txt`. The app is open, next to a window that
shows the folder. `two.txt` and the text on the clipboard have Windows line endings. To make both:

- On Linux, in a terminal: `printf 'a\r\nb\r\n' > two.txt` and
  `printf 'x\r\ny' | xclip -selection clipboard`. Most systems do not come with `xclip`, so install
  it first.
- On macOS, in a terminal: `printf 'a\r\nb\r\n' > two.txt` and `printf 'x\r\ny' | pbcopy`
- On Windows, in PowerShell: `Set-Content two.txt a, b` and `Set-Clipboard x, y`

## Steps

1. Open `one.txt`.
2. Bring `two.txt` into the app without a file dialog, straight from the folder.
3. Add a line to `two.txt`, paste the text from the clipboard and save.
4. Keep a copy of `two.txt` under the name `three.txt`.
5. Write a few words in a new document, paste the text from the clipboard and save it as `four.txt`.
6. Go one folder up, and try to bring the folder itself into the app. Then open `one.txt` once more, and
   type a word.
7. Look at the four files in another program. To see the line endings of `two.txt` and `four.txt`,
   type `od -c two.txt` in the terminal, or `Format-Hex two.txt` in PowerShell.

## Expected

1. The text of the file is shown, and its name is on a tab and in the title of the window.
2. While the file is held over the window, the app says that it can be dropped. Then it opens in a
   new tab.
3. The dot after the name goes away. No question is asked.
4. The system's file dialog starts in the folder of `two.txt`, with that name filled in. Afterwards the
   tab is named `three.txt`.
5. The file dialog asks for a place, because the document has none. The tab then has the new name.
6. No tab opens. A message names the folder and says that it could not be read. It is still there after
   the other file and the typing, the line with the position and counts stays, and `×` closes it.
7. `one.txt` is as it was. `two.txt` and `three.txt` have the new line and the pasted text, and
   `four.txt` has the few words and the pasted text. Every line break in `two.txt` is one `\r` and a
   `\n` (`0D 0A` in PowerShell). In `four.txt` it is only a `\n` (`0A`).
