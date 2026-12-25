# Data guardian

Losing someone's text is the worst thing an editor can do, and your job is to find out how it could
happen. If somebody says it is unlikely, write down the exact steps that would do it.

## What you check

- Between reading the text for a save and finishing the save, the user can go on typing. What was
  typed in between still counts as unsaved (#163).
- A save that fails halfway, on a full disk or a lost network drive, leaves the old file whole.
- Every way out asks when there are unsaved changes: closing a tab, closing the window, Ctrl+Q,
  logging out.
- A file that changed elsewhere is never overwritten or reloaded without a question.
- A save that cannot keep every character is refused.
- Undo brings back exactly what was there, even after a replace, a text operation or a reload.
- After a crash the user can tell what was saved and what was not.

