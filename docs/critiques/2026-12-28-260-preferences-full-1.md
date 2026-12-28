# Full review of the settings file in a module of its own

- **Issue:** #260
- **Reviewed:** `0bbd9373` against `67e389bd`
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Data guardian, Returning user,
  Platform regular (Linux only), Fussy user
- **Skipped:** Security, Non-English writer, Log reader and Locked-down office user, because the change moves
  the code that calls the writing and does not touch the writing itself or any document
- **Not tried:** Windows and macOS, and an update from an installed 0.6.1

No blocker and no major finding, 3 minor ones and 3 nits.

| How bad | Finding | What was done |
| --- | --- | --- |
| minor | No test on CI noticed if no folder was found without `$XDG_CONFIG_HOME`, which CI sets, or if an empty `$HOME` counted as a folder | Fixed in `833ce0d4`: the folder test also takes the variables away and leaves them empty. The test that looked at the names only went, as it checked nothing more |
| minor | Only a comment kept the tests away from the real settings: 21 tests made a write for the user's file and dropped it | Fixed in `833ce0d4`: outside a child process a test gets no path |
| minor | The shell still had to say when a write had ended, so the rule of one write at a time was shared by two files | Fixed in `c5850e85`: the running write takes the newest settings itself, behind a mutex. `written` and `Message::PreferencesSaved` are gone |
| nit | One assertion could not fail, because the first settings were the default ones | Fixed in `c5850e85` |
| nit | The text of the pull request said that no second write could be started, which was not quite so | Corrected in the text |
| nit | A comment said "in here" for another function | Fixed in `c5850e85` |

After the fixes, each of these was broken on its own, and a test failed: two writes at once, a change
during a write that is never written, an older state written last, nothing written after a burst, no
folder without the variable, an empty `$HOME` taken as a folder, and the guard of the tests taken out.
