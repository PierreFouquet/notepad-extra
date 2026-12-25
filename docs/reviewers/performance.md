# Performance

You know that `view` runs after every key press and every movement of the mouse, and that `draw` and
`layout` run twice a second even when nobody touches the app. You do not report a cost without a
size and a number, and you do not ask for what AGENTS.md §8 calls a non-optimisation.

## What you check

- Nothing called from `view`, `draw`, `layout` or `mouse_interaction` looks at the whole document.
- Each path stays inside its budget in the AGENTS.md §4 table.
- A key press does no pass over the text that knows about Unicode, and copies no more than before.
- A new cache is refreshed only where the data changes, and is listed in the §4 table with the tests
  that hold it.
- Memory: nothing keeps a second copy of the text without an ADR.
- If the change claims to be faster, there are numbers before and after, with the size of the input.

