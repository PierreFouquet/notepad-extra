# ADR-0307: A text is shared until it changes

Status: accepted
Date: 2026-12-31
Issue: #147, #535
Governs: crates/core/src/document.rs, crates/core/src/find.rs, crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/iced/src/saving.rs

## Context

Whether a document is unsaved is an exact comparison with the saved text (ADR-0019), so that text has to be
somewhere. A clean document kept no second copy of it, and the first edit moved the old text aside
(ADR-0020). That worked because every key brought a whole new text. Now an edit changes the text in place
(ADR-0299), so there is no old text to move.

A save made a copy as well, because an effect owns its data (ADR-0004). When it was done, that copy was
compared with the document, byte by byte.

## Decision

The document, the saved text, and a save on its way share one text (`Arc<String>`). It is copied when it is
about to change while somebody else still needs it. Every change is made in place, also `Replace`, `All`, and
the text operations.

This takes the place of ADR-0020.

## Consequences

- A document that was only opened or just saved holds its text once, as before.
- A save copies nothing in the core. If nothing was typed meanwhile, the end of a save compares nothing.
- The first edit after a load or a save copies the text once, about 1.2 ms at 12 MB. Typing during a save can
  cost one more copy.
- `Replace` no longer builds a new text. `All` and the text operations copy the changed part once more.
- A copy gets up to 64 KB of room for what is typed next. Otherwise the first letter would double its memory.
- A load trims the text to its size first, because converting from another encoding can reserve about three
  times what the text needs.
- A clean document cannot prove by itself that it is clean. The tests keep the saved text themselves.
