# Saving, closing, opening and changes from outside, each part on its own

- **Issue:** #616
- **Reviewed:** `ae092e5e` against `1962a7aa` (`main`), by four reviewers side by side, one for each part
- **Ran, for each part:** Architect, Tester, Simplifier, Plain-language editor, Data guardian
- **Skipped:** the user personas, because nothing changes for users
- **Not tried:** the running app, the tests of the shell, clippy, coverage, Windows and macOS

No blocker and no major finding, 13 minor ones. All four reviewers read each function next to its old arm of
`apply`, and the code only moves.

| How bad | Part | Finding | What was done |
| --- | --- | --- | --- |
| minor | Saving | ADR-0044 and ADR-0250 did not name `saving.rs` under `Governs` | Fixed in `3122d34f` |
| minor | Saving | Its first lines said that the list of the saves is kept in this file, but it is in `State` | Fixed in `3122d34f` |
| minor | Saving | The comment of a test helper spoke of two tests, and five use it | Fixed in `3122d34f` |
| minor | Closing | Its first lines said that a tab waits for every save. It waits for its own, or for none | Fixed in `efee4c85` |
| minor | Opening | A test about the place that a file takes was still in `app.rs` | Fixed in `4f341a7c` |
| minor | `app.rs` | Four runs with fixed random steps repeated the same eight lines | Fixed in `4f341a7c`: they share `check_the_same_rows`, which has a test since `f1929a92` |
| minor | `app.rs` | Only `opening.rs` calls `go_to_tab`, so by the rule of ADR-0280 it belongs there | Left. The same decision names this function as one that stays in `app.rs` |
| minor | Opening | ADR-0277 did not name `opening.rs` under `Governs`. This is older than the split | Fixed in `4f341a7c` |
| minor | Changes from outside | Its first lines did not say that saving reports changes too | Fixed in `93b9012c` |
| minor | Changes from outside | Saving sent a message for that, and not a call to the function of the group (ADR-0280) | Fixed in `93b9012c` |
| minor | Changes from outside | A test about a loaded file belongs with opening | Fixed in `93b9012c` |
| minor | The test helpers | One had the name of a function of the app | Fixed in `93b9012c` |
| minor | The test helpers | The first lines of their file did not cover what has moved in | Fixed in `93b9012c` |

The reviewers broke the code in 103 ways, one at a time and with one random case. A test noticed 93 of them. The
other ten are older than the split, because the code and the tests there are the same on `main`:

- For seven there is a test now, in `b8312468` (four), `1df5c7e8`, `253358df` and `ba53e4e2`. `253358df` also has
  a test for a break that only a run with random steps noticed.
- In one, a save gives its question before it starts the next write. Nothing says that the order matters, so
  there is no test.
- Two are a wish: a file gets a tab while it is being read, and the app or that tab waits to close. Today both
  go on closing, and no text says whether that is meant.
