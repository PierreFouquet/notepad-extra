# First full review of the language and the encoding in their own file

- **Issue:** #616
- **Reviewed:** `96b2c16a` against `528cc6cb`, the part that this one builds on
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Data guardian, Security,
  New contributor
- **Skipped:** the user personas, because nothing changes for users
- **Not tried:** the tests of the shell, the fuzz check and the full coverage gate

No blocker and no major finding, 4 minor ones. A script compared each function, type and test before and
after, with its comments. The code only moves, but for two tests that use `assert!(matches!(…))` now
instead of a `match` with a `panic!`. Both still fail if a save uses the wrong encoding.

| How bad | Finding | What was done |
| --- | --- | --- |
| minor | The new file said that the language is chosen in the status bar. It is in the controls bar | Fixed in `4f7f2541` |
| minor | The message of a test blamed the line endings even if the encoding was wrong | Fixed in `4f7f2541` |
| minor | A comment said "tested below", but that test is in another file now | Fixed in `4f7f2541` |
| minor | ADR-0065 did not name the new file under `Governs` | It does since `4f7f2541` |

The reviewer broke the moved code in several ways, one at a time, and a test noticed each one.
