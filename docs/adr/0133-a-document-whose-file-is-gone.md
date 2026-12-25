# ADR-0133: A document whose file is gone does not count as unsaved

Status: proposed
Date: 2026-07-19
Issue: #51
Governs: crates/core/src/app.rs, crates/core/src/document.rs

## Context

When the file of an open document is deleted or renamed by another program, the text on screen may
be the last copy of it. #51 says that the document then becomes "unsaved / source gone", and the
comments in the code use the same words.

The code only marks the tab and shows a bar with Save As and Keep in editor. The document counts as
unsaved only if the user has changed it. If they have not, closing the tab or quitting asks nothing,
and the text is gone.

## Decision

To be decided. Either what the code does today is what we want, and the title above is the decision.
Or such a document counts as unsaved, as #51 says, and the app asks before it closes.

## Consequences

- Today the bar is the only warning, and it is only seen in the tab that is in front.
- If the document counted as unsaved, someone who deleted a file on purpose would be asked once more
  when closing its tab.
