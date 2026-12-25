# Trying the first-contact checks

- **Issue:** #157
- **Tried:** all 19 checks in `evals/`, in the built app 0.6.1 on Linux (X11, software renderer), by
  two testers who had not written them
- **Ran:** Beginner, Intermediate user, Advanced user, Fussy user, Log reader, Non-English writer,
  Prose writer, Accessibility user, Small or old machine
- **Not tried:** Windows, macOS, Wayland, a start from a desktop's own menu, and file dialogs other
  than `zenity`

Most steps worked as written. Where one did not, either the app has a problem or the check was hard
to follow.

## Findings

The checks are corrected in `7ab7971` and `b854894`.

| How bad | Finding | What was done |
| --- | --- | --- |
| major | A long line of zero bytes freezes the app: 40 KB take almost a minute | #294 |
| major | The font list offers `Iced-Icons`, which makes nearly every label disappear | #280 |
| major | After `All`, everything between the first and the last change is selected | #281 |
| minor | Ctrl+F does not select the old search text | #282 |
| minor | Line numbers are drawn over the status bar and the tabs | #283 |
| minor | Ctrl+Home does not scroll when the caret is already at the start | #284 |
| minor | The scrollbar at the bottom covers the last row | #285 |
| minor | `Save As` offers neither the name of the file nor its folder | #295 |
| minor | More places where typing does nothing until you click into the text, and more buttons that are cut off | Added to #221, #238, #244 and #252 |
| minor | Several checks could not be followed as written, or left open what to look for | Rewritten |

## Wishes

For the maintainer to decide:

- Undo and Redo look the same when there is nothing to undo, and grey buttons without a frame look
  switched off.
- The buttons of the find bar move when the number of matches changes, and the text jumps when the bar
  opens.
- The number of words in the selection.
- Typing in the open `Language:` list to find an entry.
- A click beside the handle of a scrollbar moves by a page.
- A sign that a large file is being opened.
- The question about a large file and the status bar count its lines differently by one.
- Comments in code are pale in the light theme, with a contrast of 2.9 to 1. The design list allows it.
