# Full review of the check for large files in a module of its own

- **Issue:** #260
- **Reviewed:** `28f5f643` against `ad8e03aa`
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance
- **Skipped:** the personas for files and for the interface, because no file is read or written in
  another way and the words on the screen are the same
- **Not tried:** Windows and macOS, and the built app on a screen

No blocker and no major finding, 1 minor one and 3 nits.

| How bad | Finding | What was done |
| --- | --- | --- |
| minor | A type with two steps, `measure` and `reason`, where one function does the whole job. The limits for the lines and the size were compared in both | Fixed in `22bf6f41`: `why_large` gives the words, or `None` |
| nit | `pub(crate)` where the other modules of the shell write `pub` | Fixed in `22bf6f41` |
| nit | The tests still spoke of "the scan", a name that is gone | Fixed in `22bf6f41` |
| nit | The text of the pull request said that the tests that need no window had moved. Those that stayed need none either | Corrected in the text |

The whole question was compared, old against new: for all 1,398,101 texts of up to 10 characters from
`a`, `é`, `\r` and `\n` with small limits, and for 3,000 random texts around the real ones. There was no
difference. 24 mistakes were tried, and a test failed for 23 of them. The other one, a shell that cuts
off spaces and line ends before it measures, is nothing that anybody would add by accident.
