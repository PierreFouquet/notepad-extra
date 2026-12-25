# Close review of the app specs

- **Issue:** #157
- **Reviewed:** the 19 specs about the app at `c5e3f43`, by a reviewer who had not seen the earlier
  rounds
- **Ran:** Tester, Data guardian, Architect
- **Skipped:** Plain-language editor as a persona, but the reviewer reported wording as well

Every line under `Contract` was held against the code, and doubtful ones were tried in the app or with
a temporary test. All 417 tests named under `Acceptance` were read. Nothing could be tried on a Mac or
on Windows.

## Findings

Fixed in `b854894`. All seven new issues were seen in the running app before they were opened.

| How bad | Finding | What was done |
| --- | --- | --- |
| major | `Reload` reads a file in the old encoding, and the next save can then damage it | #287, and the spec says so |
| major | A save as `Shift_JIS` changes three characters and says nothing | #288, and the spec says so |
| major | One Undo can take back a replacement and the typing before it | #289, and both specs say so |
| major | The right-click menu and the list of tabs stay open after a click on a button | #291, and three specs say so |
| major | Scrolling one tab sideways scrolls all the others | #290, and both specs say so |
| major | 12 tests were named as proof although they prove nothing, or only a part | Replaced, or listed as "No test" with #267 |
| minor | A click that closes a dropdown also reaches what is under it | #292, and the spec says so |
| minor | A click on the text of the About panel closes it | #293, and the spec says so |
| minor | Exit code, error output and the two exceptions for a crash were wrong or left out | Corrected |
| minor | Counting lines in large files, odd sizes in the preferences, empty lines when sorting, the BOM, a font that comes back, Delete and Backspace on a flag, the first letter typed over a selection | Corrected |
| minor | `themes.md` did not name three open issues, and others were missing in five more specs | Added |
| minor | Four open issues were called "out of scope" without their number | The numbers are there now |
| minor | Phrases that nobody says, such as "typing goes nowhere" or "without a word" | Rewritten |
| minor | Four texts in the app are hard to understand | Added to #245, because this change touches no code |

## Wishes

For the maintainer to decide:

- `CMakeLists.txt` opens as `Plain Text`, because `.txt` is tried before the whole name.
- On Linux, `~/.config` is also used when `$XDG_CONFIG_HOME` holds a relative path. The spec could say
  so.
