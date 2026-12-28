# First full review of the text operations in their own file

- **Issue:** #616
- **Reviewed:** `6a75bfa5` against `86870062`, the part that this one builds on
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Data guardian, New
  contributor
- **Skipped:** the user personas, because nothing changes for users
- **Not tried:** the running app, a measurement, and the lint, the coverage and the tests of the shell,
  which had passed before the last changes to the docs

No findings. A script compared each function, type and test before and after, with its comments. The code
only moves, and all 595 unit tests of the core are still there and pass.

The reviewer broke `run` in 6 ways, one at a time, and at least two tests noticed each one.
