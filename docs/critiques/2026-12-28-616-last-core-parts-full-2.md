# Second full review of saving, closing, opening and changes from outside in their own files

- **Issue:** #616
- **Reviewed:** `6d0cf069` against `1962a7aa` (`main`)
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Security, New contributor, Data guardian
- **Skipped:** the user personas, because nothing changes for users
- **Not tried:** the running app, coverage, the tests of the shell and clippy for it, Windows and macOS

No blocker, 1 major finding, 5 minor ones. The code only moves: a script and a reading of each new function next
to its old arm of `apply` agree. The major finding is about the text of the pull request, not about the code.

| How bad | Part | Finding | What was done |
| --- | --- | --- | --- |
| major | The pull request | Its text said that each part has reviews of its own, as ADR-0280 asks. But this review and the one before it looked at all four parts together | Each part also gets a review of its own, and the text says which reviews there were |
| minor | The pull request | Its text said that two random tests also run fixed steps. There are three | Corrected |
| minor | The first review | It suggested that two breaks are now noticed every time. With 60 rows of fixed steps they are not | Fixed in `0dcfcf4e` |
| minor | Closing, opening | No test but a random one noticed if the find bar did not search again after a file is read again, after a tab closes without a save, or after a tab without changes closes. This is older than the move | Fixed in `4d216dd8` with a test that notices each of the three |
| minor | Closing | The first lines of `closing.rs`, as the first review had them changed, were wrong about closing a tab without changes | Fixed in `0dcfcf4e` |
| minor | The random tests | If one of the three runs with fixed steps failed, it did not say after which steps | Fixed in `4d216dd8` |

The reviewer broke the code in 72 ways, one at a time and with one random case, so that no test noticed by
luck. A test noticed 69 of them. The other three are the missing searches above.
