# The parts of the window, each on its own

- **Issue:** #616
- **Reviewed:** `c31b6f51` against `6f4121ee`, by four reviewers side by side: the tabs, the toolbar, the
  controls bar and the right-click menu; the find bar, the status bar, the About panel and the test helpers; the
  questions; opening, saving and changes from outside
- **Ran, for each part:** Architect, Tester, Simplifier, Plain-language editor. Performance by reading, except
  for the test helpers. Data guardian for the questions, opening, saving and changes from outside
- **Skipped:** the user personas, because nothing changes for users
- **Not tried:** the running app, clippy, coverage, Windows and macOS. Nothing was measured

No blocker and no major finding, 12 minor ones. Each reviewer compared every function and test with the old
`main.rs`, and the code only moves.

| How bad | Part | Finding | What was done |
| --- | --- | --- | --- |
| minor | Tabs, right-click menu | Only these two use `lifted`, and it was in `main.rs` (ADR-0280) | Fixed in `eb740129`: it is in `chrome.rs` |
| minor | Toolbar, controls bar | The same for the headings of a dropdown and for ADR-0168 | Fixed in `eb740129` |
| minor | Status bar | A comment named `view` for what `status_bar` does now | Fixed in `4313403f` |
| minor | Status bar | ADR-0162 did not name `status_bar.rs` under `Governs` | Fixed in `4313403f` |
| minor | The test helpers | Only tests in `main.rs` use `line_numbers` | Fixed in `4313403f`: it is there again |
| minor | Questions | The comments of two methods did not say what they do | Fixed in `64963f7b` |
| minor | Questions | Two comments sent the reader to `pickers` without the file, which is `saving.rs` now | Fixed in `64963f7b` |
| minor | Questions | The first lines did not say that `LoadCancelled` is in `main.rs`, and a test stood above its heading | Fixed in `64963f7b` |
| minor | Opening, saving | Seven of their tests were still in `main.rs` | Fixed in `bcb82cae` |
| minor | Saving | `write_document` could be used in the whole window only because of one test in another file | Fixed in `bcb82cae`: the test moved |
| minor | Changes from outside | ADR-0045 did not name this file under `Governs`. This is older than the split | Fixed in `bcb82cae` |
| minor | Opening, saving, changes from outside | The first lines said what is not in the file, but not where it is | Fixed in `bcb82cae` |

The reviewers broke the code in 154 ways, one at a time. A test noticed 115 of them. The other 39 are older than
the split, because the code and the tests there are the same on `main`:

- For 21 there is a test now, in `2bd7764a`, `b7de9d87`, `b14c47bc` and `b326bc20`. The two that matter most:
  `Don’t Save` could save, and `Save As` could write over the old file.
- 18 are left. Most are a matter of looks, change nothing for the user, or would need a test that depends on the
  fonts of the computer. Two would need a write that panics or a drive that hangs, and no test can make those
  yet. For two others, no order of steps was found in which they do harm.

One problem outside the change is #648: with long Chinese or Japanese names, the button for the further tabs can
be outside the window.
