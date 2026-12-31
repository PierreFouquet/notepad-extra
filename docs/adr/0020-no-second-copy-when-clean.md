# ADR-0020: A clean document keeps no second copy of its text

Status: superseded by ADR-0307
Date: 2026-10-25
Issue: #140
Governs: crates/core/src/document.rs

## Context

Whether a document is unsaved is an exact comparison with the saved text (ADR-0019), so the saved
text has to be somewhere. Until #140 every load and every save made a copy of it. While nothing has
been changed, that copy is the same as the text on screen: 12 MB more for a 12 MB file, and about 1
ms for each load and save.

## Decision

The saved text is kept apart only while the document differs from it. The first edit after a load or
a save puts the old text aside instead of throwing it away. An edit that brings the saved text back
drops it again.

## Consequences

- A document that was only opened or just saved holds its text once.
- Replacing and text operations make no copy, because they bring a whole new text and the old one can
  simply be kept.
- Typing, undo and redo change the text in place (ADR-0299). When one of them leaves a clean document, the
  text is copied first, about 1.2 ms at 12 MB. This happens once each time the saved state is left.
- The text put aside keeps its unused memory too. Converting from another encoding can reserve about
  three times what the text needs, so a load trims the text to its size first.
- A clean document can no longer prove by itself that it is clean. The tests keep the saved text
  themselves and compare against that.
