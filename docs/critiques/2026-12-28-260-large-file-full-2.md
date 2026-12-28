# Second full review of the check for large files in a module of its own

- **Issue:** #260
- **Reviewed:** `b9ac6fc6` against `ad8e03aa`. It also took the place of the reviews by part
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance
- **Skipped:** the personas for files and for the interface, because no file is read or written in
  another way and the question is the same word for word. New contributor, because the docs only
  follow the code
- **Not tried:** Windows and macOS, and the built app on a screen

No blocker and no major finding, 1 minor one and 1 nit, both about tests.

| How bad | Finding | What was done |
| --- | --- | --- |
| minor | No test held the words for a file with many lines or a big size that also has a line that is long on screen. Extra words there passed all 658 tests of the shell. The gap came with `22bf6f41` | Fixed in `cf0f9da0` |
| nit | Four mistakes that no test had noticed before either: a line or the size counted in letters, the `\r` of a `\r\n` counted with its line, and the size named before the lines when a file is over both limits | Fixed in `cf0f9da0` |

The question was compared about 20 million times, old against new: with all combinations of small limits,
and with the real ones from 2 below to 2 above. There was no difference. At 12 MB the measuring takes as
long as before, about 4.2 ms for 200,000 lines. Two other shapes were tried. One was a matter of taste,
and the other took twice as long for some files.
