# Text operations

Spec: docs/specs/text-operations.md

## Start

A new document with these lines. The third is empty, and `pear` occurs twice.

```text
pear
apple

fig
pear
cherry
```

## Steps

1. Sort all lines in alphabetical order.
2. Remove the empty line and the double one.
3. Write only the word `fig` in capitals. Select it with a double-click.
4. Turn the order of the first two lines around, and leave the others alone.
5. Take everything back, step by step.
6. Remove double lines again, and then once more.
7. Open a file whose lines end as on an old Mac. To make one, type
   `printf 'pear\rfig\rapple' > mac.txt` in a terminal, or in PowerShell
   ``Set-Content -NoNewline mac.txt "pear`rfig`rapple"``. Go straight to line 2, sort all lines and
   save. Then look at the file with `od -c mac.txt`, or `Format-Hex mac.txt` in PowerShell.
8. Click into the middle of the first line, and write the whole text in capitals. Then turn the order
   of all lines around.
9. Go to the end of the text, start a new line and type two spaces into it. Select only these two
   spaces, and remove the empty lines.

## Expected

1. The lines are in the order of the alphabet, with the empty one first.
2. Four lines are left: `apple`, `cherry`, `fig` and `pear`.
3. The line is `FIG`, and all others are unchanged.
4. `cherry` comes before `apple`. `FIG` and `pear` are where they were, even if you selected the two
   lines up to the start of the third.
5. Each operation is taken back in one step, and at the end the text is the one from the start.
6. The second time nothing changes.
7. The app shows three lines, and the status bar agrees: `Ln 2, Col 1` and `3 lines`. The order is then
   `apple`, `fig`, `pear`. In the file there is still a single `\r` (`0D`) between them.
8. Both times the caret is still in the first line, after as many letters as before, and nothing is
   selected. After turning the lines around, that line is `PEAR`.
9. The new line is gone, and its line number too. The text ends as it did before.
