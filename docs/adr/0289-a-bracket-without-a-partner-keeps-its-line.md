# ADR-0289: Every bracket without a partner keeps its mark, wherever the caret is

Status: accepted
Date: 2026-12-30
Issue: #658
Governs: crates/core/src/brackets.rs, crates/core/src/document.rs, crates/iced/src/buffers.rs, crates/iced/src/text_editor.rs

## Context

A bracket without a partner has a faint red box behind it and a red line under it (#251). Both show only
beside the caret, so they go as soon as you type on, although the bracket is still open.

If every such bracket keeps its mark, those in strings, comments and plain text do too, because they
count like any other (ADR-0290). So `:(` and a list with `1)` are marked for good. We counted how often
that happens, in about 6,000 files of a Linux computer:

| Files | With at least one such bracket |
| --- | --- |
| Rust, Python, Markdown | 4 to 7 % |
| Plain text | 10 % |
| Shell scripts | 33 %, mostly the `)` in `case` |

Not taken:

- Only the bracket that was typed last. There is less to look at, but the line is gone after the next
  bracket, and after the file is opened again, although nothing has got better.
- Only opening brackets. That spares the lists and the shell scripts, but a `}` too many is a mistake
  just as a missing one is, and nobody could guess why it has no line.
- Only in code. A new document is plain text, so typing `(` there would still lose its mark.
- Only the line stays, and the box goes with the caret. There is less to look at. But then a pair has a
  box and a bracket without a partner has a line, as if the two marks had nothing to do with each other.
- Only the box, without a line. Without colours it looks just like the box of a pair, and colour must
  never be the only sign ([design list](../design/app.md#colours)).

## Decision

Every bracket without a partner has the red box and the line for as long as it has none. It does not
matter where the caret is, whether the bracket was typed or came with the file, or whether something is
selected.

The box is behind the text and behind the selection. So a bracket that is selected itself has the
background of the selection, and the line on top of it. With the box on top, some code would have a
contrast of less than 2 to 1 there, and selected code needs 3 to 1.

The boxes of a pair stay as they are: only beside the caret, and not while something is selected.

Each document keeps a list of its brackets without a partner. An edit that adds or removes a bracket
goes through the text once to make the list again. Any other edit only moves the places in it. Drawing
looks up the ones on screen and searches for nothing (ADR-0162).

## Consequences

- An open bracket can be found by scrolling through the file, also right after opening it.
- About one text file in ten, and one shell script in three, has a red mark although nothing is wrong
  with it. If that bothers people, a setting or leaving out strings and comments would be the next step.
- While you type `foo(a, b)`, the `(` is marked until you type the `)`.
- A bracket in a faint colour, as in a comment, has a contrast of only 2.1 to 2.4 to 1 on the box. That is
  about the same as on the box of a pair, but now it is so for as long as the bracket has no partner.
- Typing, pasting or deleting a bracket costs one pass over the text: 11 to 15 ms at 12 MB and 0.1 ms at
  100 KB. The budget for typing in AGENTS.md §4 does not allow that so far and gets this exception.
- With the caret beside a bracket without a partner, each message used to read the rest of the document,
  about 11 ms at 12 MB. The list already has the answer, so that cost is gone.
- The list needs 8 bytes for each bracket without a partner. A file of 12 MB with nothing but `(` would
  need 96 MB, as one with nothing but line breaks does for its line starts.
