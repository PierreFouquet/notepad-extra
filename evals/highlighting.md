# Highlighting

Spec: docs/specs/highlighting.md

## Start

Make a file `sample.py` with these lines, in any text editor, and a copy of it called `sample.txt`:

```text
# A comment
def add(first, second):
    return first + second

print(add(1, 2), "done")
```

Also make a folder called `.ssh` somewhere, with a file called `config` in it, and put a copy of that file
next to the folder. If the file manager does not allow a name with a dot in front, make the folder in a
terminal with `mkdir .ssh`. Both files hold these lines:

```text
Host example
  User anna
  Port 2222
```

Close the other editor and start the app.

## Steps

1. Open `sample.py`, and find out which language the app takes it for.
2. Open `sample.txt` as well.
3. Make the app colour `sample.txt` as Python.
4. Go back to `sample.py` and then to `sample.txt` again.
5. Let the app decide the language of `sample.txt` again.
6. In an empty new tab, type `<b>hello</b>` and have it coloured as HTML.
7. Open the file `config` in the folder `.ssh`, and then the copy. If the window for choosing a file does
   not show the folder, close the app and start it in a terminal with the file:
   `notepad-extra .ssh/config`.
8. Open two long files in the same language, each with a few hundred lines. Go to the end of the first
   one, change to the second one and scroll down.
9. Open a source file with a few thousand lines, and go to its end right away.
10. Open a minified file, such as a `.min.js`, or a log with a long JSON object in each line. Type a few letters
    in the middle of a long line.

## Expected

1. The comment, the words `def` and `return`, the numbers and the text in quotes have different
   colours. The window says `Python`, and that the app worked this out itself.
2. The same text is in one colour. The window says `Plain Text`.
3. It gets the colours of step 1. The window no longer says that the app worked the language out. The
   text itself does not change, and nothing says it is unsaved.
4. Each tab still has its own language and colours.
5. The colours are gone, and the window says `Plain Text`.
6. The names of the tags, here `b`, get a colour, and the window says `HTML`.
7. In the first one, the words `Host`, `User` and `Port` have a colour, and the window says `SSH Config`.
   The copy has one colour, and the window says `Plain Text`.
8. Both files are coloured from top to bottom.
9. The end is shown at once and has colours. Some of them may change a moment later. The app reacts to keys
   and the mouse all the time.
10. The text is there at once, and every letter that you type too. The colours can follow a moment later, and
    a very long line may have none.
