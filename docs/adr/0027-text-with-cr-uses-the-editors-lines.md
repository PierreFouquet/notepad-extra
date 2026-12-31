# ADR-0027: Text holding a `\r` is measured by the editor's own lines

Status: accepted
Date: 2026-10-10
Issue: #153
Governs: crates/core/src/document.rs, crates/iced/src/buffers.rs, crates/iced/src/text_editor.rs

## Context

The core breaks lines at `\n` only. The editor also ends a line at a single `\r`, and takes `\r\n`
and `\n\r` as one ending each. In text that holds a `\r`, the two mean different places by the same
line and column. Finding a word in such a file and then typing crashed the app, and a text operation
changed the wrong words.

Teaching the core the editor's rules would not have been enough, because the editor's lines depend
on how the text came about and not only on what it is. Pressing Enter at the start of a line that
follows a `\r` gives the editor three lines, but the same text read from a file gives two.

## Decision

When the text holds a `\r`, positions are converted by walking the lines the editor really has.
Without one, the core's index of line starts is exact and is used, as it is much faster. The
document keeps count of its `\r`s, so asking which case applies costs nothing.

## Consequences

- Positions are exact in every text, whatever was typed or pasted into it.
- Text with a `\r` is slower: about 2 ms at 200,000 lines after each edit. The editor walks its lines once
  then, and remembers where they start until the next edit (#704). Such text is rare.
- The status bar and Go to Line take their numbers from the editor's lines as well (ADR-0223).
- A single text for the core and the editor would make this unnecessary. ADR-0299 says why there are two.
