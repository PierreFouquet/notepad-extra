# ADR-0019: Whether a file is unsaved is an exact comparison, never a hash

Status: accepted
Date: 2026-10-10
Issue: #126, #140
Governs: crates/core/src/document.rs

## Context

A tab shows a dot while its text differs from what was last loaded or saved. Undoing a change, or
typing the old text back, removes the dot again. Comparing two whole texts on every frame would be
slow for a large file (#126). Keeping only a short fingerprint of the saved text, a hash, would look
like the cheap way out.

## Decision

The text is compared with the saved text byte for byte. The result is remembered and is worked out
again only when one of the two changes. A hash is not used, because two different texts can have the
same one. The app would then say "saved" about a file with unsaved changes.

## Consequences

- The dot is always right, and with it the question before closing a tab or quitting.
- Most comparisons end early: the lengths are compared first, then the character, word and line
  counts, and the bytes last. Both texts are read only after an edit that leaves all of these equal,
  and once when a save is done. That takes 1.8 ms at 12 MB.
- The saved text has to be kept, but only while it differs (ADR-0020).
