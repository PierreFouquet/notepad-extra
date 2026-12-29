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

Close the other editor and start the app.

## Steps

1. Open `sample.py`, and find out which language the app takes it for.
2. Open `sample.txt` as well.
3. Make the app colour `sample.txt` as Python.
4. Go back to `sample.py` and then to `sample.txt` again.
5. Let the app decide the language of `sample.txt` again.
6. In an empty new tab, type `<b>hello</b>` and have it coloured as HTML.
7. Open two long files in the same language, each with a few hundred lines. Go to the end of the first
   one, change to the second one and scroll down.

## Expected

1. The comment, the words `def` and `return`, the numbers and the text in quotes have different
   colours. The window says `Python`, and that the app worked this out itself.
2. The same text is in one colour. The window says `Plain Text`.
3. It gets the colours of step 1. The window no longer says that the app worked the language out. The
   text itself does not change, and nothing says it is unsaved.
4. Each tab still has its own language and colours.
5. The colours are gone, and the window says `Plain Text`.
6. The names of the tags, here `b`, get a colour, and the window says `HTML`.
7. Both files are coloured from top to bottom.
