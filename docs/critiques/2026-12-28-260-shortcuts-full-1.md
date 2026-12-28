# Full review of the shortcuts and the colours in modules of their own

- **Issue:** #260
- **Reviewed:** `a52eb10f` against `83756a2a`
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance
- **Skipped:** the personas for editing and for the interface, because the moved code is the same line by line
- **Not tried:** Windows and macOS, and the running app

No blocker and no major finding, 1 minor one and 4 nits.

| How bad | Finding | What was done |
| --- | --- | --- |
| minor | Two conditions of the table could be taken out without a test noticing on Linux: that Ctrl or Cmd is needed (Alt+S would have saved), and that AltGr is no shortcut on Windows. Both gaps are older than this change | Fixed in `50550532` |
| nit | The comment on `on_key` left out that Ctrl+F, H and G do something else in a field of the find bar | Fixed in `50550532` |
| nit | `LIGHT` and `DARK` meant two things in `theme.rs` | Fixed in `50550532` |
| nit | A comment in a test named the wrong function | Fixed in `50550532` |
| nit | No test noticed a wrong colour for the boxes around brackets. Older than this change | Fixed in `50550532` |

The old and the new `on_key` gave the same message for 101 million combinations of key, typed character,
place, modifiers and focus. 38 mistakes were tried in the table and the colours. Six went unnoticed. Four
of them are above. The other two are the colour for warnings and the name of the theme, which nobody can see.
