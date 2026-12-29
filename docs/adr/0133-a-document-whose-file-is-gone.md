# ADR-0133: A document whose file is gone counts as unsaved

Status: accepted
Date: 2026-12-25
Issue: #51, #208
Governs: crates/core/src/app.rs, crates/core/src/app/outside_changes.rs, crates/core/src/document.rs, crates/iced/src/main.rs, crates/iced/src/outside_changes.rs

## Context

When the file of an open document is deleted or renamed by another program, the text on screen may
be the last copy of it. #51 says that the document then becomes "unsaved / source gone".

The code only marks the tab and shows a bar with Save As and Keep in editor. The document counts as
unsaved only if the user has changed it. If they have not, closing the tab or quitting asks nothing,
and the text is gone.

## Decision

A document counts as unsaved for as long as its file is gone, as #51 says. The app asks before its tab
is closed and before it quits. The code does not do this yet (#208).

## Consequences

- Text that is in no other place is not lost without a question.
- If you deleted the file on purpose, you are asked once more when you close its tab.
- The exact comparison with the saved text stays as it is (ADR-0019). A missing file is a second
  reason to count as unsaved.
- Until #208 is done, the bar with `Save As…` and `Keep in editor` is the only warning, and it is only
  seen in the tab that is in front.
