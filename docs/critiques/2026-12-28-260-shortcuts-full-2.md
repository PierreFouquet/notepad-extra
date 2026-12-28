# Second full review of the shortcuts and the colours in modules of their own

- **Issue:** #260
- **Reviewed:** `4e694604` against `83756a2a`. It also took the place of the reviews by part
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance
- **Skipped:** the personas for editing and for the interface, because no message and no colour changes
- **Not tried:** Windows and macOS, and the running app

No blocker, no major and no minor finding, 3 nits.

| How bad | Finding | What was done |
| --- | --- | --- |
| nit | Comments said that `on_key` carries the shortcuts out. It gives a message, and the widget around the window sends it (ADR-0237) | Fixed in `345f899f` |
| nit | The comment on `Tokens::of` promised that its callers agree on which theme is on, but they pass it in | Fixed in `345f899f` |
| nit | Three places in the text of the pull request were not quite right. One said AltGr where the test holds Ctrl and Alt together | Corrected in the text |

Each fix of the first review was broken once more, and the right test failed each time. That the changed
test also holds on macOS and Windows was worked out from the code and not run there.
