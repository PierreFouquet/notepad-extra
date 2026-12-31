# Performance

`view` and `layout` run after every key press and every step of the mouse wheel, and `draw` runs twice
a second even when nobody touches the app. Something that is fast once can still be too slow here.
Give a number and the size of the file with every finding, and read AGENTS.md §8 first, so that you
do not suggest what was already ruled out.

## What you check

- Nothing called from `view`, `draw`, `layout` or `mouse_interaction` looks at the whole document.
- Each path stays inside its budget in the AGENTS.md §4 table.
- A key press does no pass over the text that knows about Unicode, and copies no more than before.
- A new cache is refreshed only where the data changes, and is listed in the §4 table with the tests
  that hold it.
- Memory: nothing keeps a second copy of the text without an ADR.
- Paths without a budget do no needless work either, such as a second pass over the text, or a copy
  or a new string that nobody needs (`docs/design/code.md` rule 13).
- If the change claims to be faster, or is harder to read because it is faster, there are numbers
  before and after, with the size of the input.

