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

## Expected

1. The lines are in the order of the alphabet, with the empty one first.
2. Four lines are left: `apple`, `cherry`, `fig` and `pear`.
3. The line is `FIG`, and all others are unchanged.
4. `cherry` comes before `apple`. `FIG` and `pear` are where they were, even if you selected the two
   lines up to the start of the third.
5. Each operation is taken back in one step, and at the end the text is the one from the start.
6. The second time nothing changes.
