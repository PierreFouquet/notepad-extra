# Second full review of the settings file in a module of its own

- **Issue:** #260, only its part "Preferences on disk"
- **Reviewed:** `6ac4e7d3` against `67e389bd`, also in place of the reviews by part
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Data guardian, Fussy user
- **Skipped:** Platform regular, because only Linux was at hand and nothing on the screen changes; Returning
  user, because the format of the file and its reading are the same; Security, Non-English writer, Log reader
  and Locked-down office user, because the writing itself and the documents are not touched
- **Not tried:** Windows and macOS (only read), a panic during a write, the checks of `AGENTS.md` §6 other
  than the tests of the settings

No blocker, no major, 1 minor finding and 4 nits. The record of the first round is true.

| How bad | Finding | What was done |
| --- | --- | --- |
| minor | Taking the waiting settings and saying that no write runs have to happen under one lock. Nothing said so, and no test noticed when the two were split. A test that sees it depends on the number of processors | Fixed in `68933b79`: it is one method on the locked value, with the reason in its comment. No test added |
| nit | The comment of a test named a message that is gone | Fixed in `68933b79` |
| nit | `Queue` held one state, and ADR-0052 says that changes are not queued | Renamed to `Writes` in `68933b79` |
| nit | The text of the pull request said that every child process of the tests has folders of its own. Only those that start the app do | Corrected |
| nit | The text did not say that a consequence in ADR-0052 has new words | Added |

The reviewer broke the change in 20 ways, and tests noticed 18. One of the other two is the first finding, the
other cannot happen as the code is written. In the real app with a slow disk, the writes ran one at a time and
not on the thread that draws.

Outside this change, both older: no test notices if the app does not read the settings file at the start, and
settings that are changed right before the app closes can be lost on a slow disk.
