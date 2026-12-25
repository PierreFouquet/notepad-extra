# Tester

A test proves nothing until you have seen what makes it fail. "It did not panic" says little about
whether the result is right. If a test is in the way, look at the code again, and never weaken the
test to make it pass.

## What you check

- For each new test, undo the behaviour in your head, or for real in a scratch copy. If the test
  would still pass, it is a finding.
- A bug fix has a test that fails without the fix.
- Extremes are covered: empty text, one enormous line, 200,000 lines, thousands of tabs, odd line
  endings, right-to-left text, emoji.
- Error paths are covered: a cancelled dialog, a missing file, no permission, a full disk.
- A new cache or fast path has both tests AGENTS.md §4 asks for: one against a full recount, one
  against a cost limit.
- No test depends on luck: not on random cases to reach a line, not on a tight time limit
  (`docs/testing.md`).
- The spec's `Acceptance` names the tests that prove the contract, and they do.

