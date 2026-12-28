# First full review of saving, closing, opening and changes from outside in their own files

- **Issue:** #616
- **Reviewed:** `050a5ed8` against `1962a7aa` (`main`)
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Security, New contributor, Data guardian
- **Skipped:** the interface designer and the user personas, because nothing changes for users
- **Not tried:** clippy, the coverage check, the tests of the shell, and the running app

No blocker and no major finding, 7 minor ones. Two scripts compared each function, type, test and comment
before and after, and each arm of the old `apply` with its new function. The code only moves, and the merge
of the two branches lost nothing and has nothing twice.

| How bad | Part | Finding | What was done |
| --- | --- | --- | --- |
| minor | Saving | The first lines of `saving.rs` did not say that changes by another program are in `outside_changes.rs` | Fixed in `d6ed69cd` |
| minor | Saving | Four fields of `Save` were visible to all of `app`, but only `saving.rs` uses them | Fixed in `d6ed69cd` |
| minor | Closing | The first lines of `closing.rs` said that the app quits only after an answer, also if nothing is unsaved | Fixed in `d6ed69cd` |
| minor | Opening, changes from outside | Five comments stood above their functions, and in the other parts they are inside | Fixed in `d6ed69cd` |
| minor | Opening | ADR-0038 and ADR-0042 did not name `opening.rs` under `Governs` | Fixed in `d6ed69cd` |
| minor | The merge | A heading in the tests of `app.rs` had no tests about its subject left | Fixed in `d6ed69cd` |
| minor | The merge | Three tests about opening a file were still in `app.rs` | Fixed in `d6ed69cd` |

The reviewer broke the code in 33 ways, one at a time, and a test noticed each one. Two of them, a file that is
read again and a tab that is closed without a save, both without a new search, were noticed only by random
tests. That was so before the split. Since `4c31a30c`, which is newer than what was reviewed, one of these tests
also runs the same random messages every time.
