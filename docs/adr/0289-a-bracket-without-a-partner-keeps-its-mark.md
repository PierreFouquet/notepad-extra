# ADR-0289: Every bracket without a partner keeps its mark, except in Plain Text

Status: accepted
Date: 2026-12-30
Issue: #658, #666, #667
Governs: crates/core/src/brackets.rs, crates/core/src/document.rs, crates/iced/src/buffers.rs, crates/iced/src/text_editor.rs

## Context

A bracket without a partner has a faint red box behind it and a red line under it (#251). Together they
are its mark. Before this decision it showed only beside the caret, so it went as soon as you typed on,
although the bracket was still open.

If every such bracket keeps its mark, those in strings, comments and plain text do too, because they
count like any other (ADR-0290). We counted how often that happens, in about 6,000 files of a Linux
computer:

| Files | With at least one such bracket |
| --- | --- |
| Rust, Python, Markdown | 4 to 7 % |
| Plain text | 10 % |
| Shell scripts | 33 %, mostly the `)` in `case` |

In plain text most of these are no mistake, as in `:(` or a numbered list with `1)`. The marks also look
random there. An earlier `(` takes the `)` of a list number, so in one list some numbers are red and
others are not.

Not taken:

- Only the bracket that was typed last. There is less to look at, but its mark is gone after the next
  bracket, and after the file is opened again, although the bracket is still open.
- Only opening brackets. That spares numbered lists and shell scripts, but a `}` too many is a mistake
  just as a missing one is, and nobody could guess why it has no mark.
- Plain Text like every other language. A `(` typed in a new tab would then keep its mark, but a letter
  or a shopping list would have red marks for good.
- Plain Text without the red marks, but with the boxes of a pair beside the caret, as before. The
  maintainer wants neither there.
- Markdown without marks, like Plain Text. A link such as `[text](address)` without its `)` is broken there,
  and the mark shows it.
- Not to count the `)` of a list number in Markdown as a bracket at all. Then `1)` could not take the partner
  of a `(` that somebody forgot to close. But a text that wraps inside brackets has such lines too, as in
  `(PR` and `175)` below it, and its `(` would be marked although nothing is wrong. We counted in about 10,900
  Markdown files on a Linux computer. Leaving out only the mark helps in 7 of them and harms in none. Not
  counting the bracket helps in the same 7, and depending on what counts as a list number, 5 to 14 others
  would have more marks than before.
- Only the line stays, and the box goes with the caret. There is less to look at. But then a pair has a
  box and a bracket without a partner has a line, as if the two had nothing to do with each other.
- Only the box, without a line. Without colours it looks just like the box of a pair, and colour must
  never be the only sign ([design list](../design/app.md#colours)).
- Giving the widget a line and a column for each bracket. That is simpler for the widget, but all of them
  would have to be worked out again after each message. It gets byte offsets and the starts of the lines,
  and looks up only what is on screen.

## Decision

Every bracket without a partner has the red box and the line for as long as it has none. The only
exceptions are Plain Text and list numbers in Markdown, both below. It does not
matter where the caret is, whether the bracket was typed or came with the file, or whether something is
selected.

In `Plain Text` no bracket is marked, not even a pair beside the caret. It does not matter whether the
app found that language or the user picked it. Every other language has the marks, Markdown too.

In Markdown, the `)` behind the number of a list item, as in `1) milk`, has no mark if it has no partner (#667).
It still counts as a bracket. So the list stays the same in every language, and drawing leaves out those on
screen that are list numbers.

The box is behind the text and behind the selection. So a bracket that is selected itself has the
background of the selection, and the line on top of it. With the box over the selection, some code would
have a contrast of only 2.2 to 1 there, and selected code needs 3 to 1.

In the line with the caret, the grey band behind the line does not show through this box, or code on it
would be harder to read there.

When a pair has its boxes does not change in the other languages: only beside the caret, and not while
something is selected. The grey band shows through them. Without it they would be fainter, and a pair has
no line that could make up for that.

Both kinds of box are a little paler than before: the strength of their colour is 0.20 and not 0.30
(#666). A bracket in a faint colour is easier to read on them. They still stand out from the editor by more
than 1.2 to 1, as a selection has to. At 0.15 the red one would not in the dark theme.
Code on a box may have less than the 3 to 1 that selected code needs.

Each document keeps a list of its brackets without a partner. An edit that has a bracket and not its
partner goes through the text once to make the list again. Any other edit only moves the places in it. Drawing looks up the
ones on screen and searches for nothing (ADR-0162). The list is kept in Plain Text too, so that it is
there as soon as another language is picked.

## Consequences

- An open bracket can be found by scrolling through the file, also right after opening it. But if a later
  `)` that belongs to nothing takes it, as in a Markdown list with `1)`, neither of the two is marked.
- A new tab is Plain Text. So a `(` typed there has no mark until the file is saved under a name whose
  language the app knows, or until the user picks a language.
- One shell script in three, and one Markdown file in twenty, has a red mark although nothing is wrong
  with it. Logs, CSV files and LaTeX count as languages too, so a `:)` or a line that was cut off is marked
  there. If that bothers people, a setting or leaving out strings and comments would be the next step.
- In the line with the caret, the red box is about as light as the grey band around it: 1.2 to 1 in the light
  theme, and 1.0 in the dark one. There only its hue and the line under it show.
- While you type `foo(a, b)`, a `(` is marked until you type the `)`. Inside another call, as in
  `print(foo(a, b)`, it is the one of `print`, because the last `)` belongs to the nearer `(`.
- On the box, code in a faint colour is still harder to read than elsewhere. A bracket in a comment has a
  contrast of 2.9 to 1 in the light theme and 2.4 in the dark one. On the box of a pair it has 2.6 and 1.9
  in the caret's line. In the dark theme, red and pink code has 2.7 to 3.1 on the red box, such as the `)`
  in `case`. In the light theme, the orange text of a list in Markdown has 2.9. The maintainer has seen
  pictures of both boxes and accepts that. If it bothers people, a bracket on a box could get the normal
  text colour. That needs more work, because the widget gets the colours of the code line by line.
- Without colours, the box looks the same as the selection in the light theme (1.05 to 1). So a marked
  bracket right beside selected text can look selected too, which is why a pair has no boxes then (#363).
- Typing, pasting or deleting a bracket without its partner costs one pass over the text: 3 to 12 ms at
  12 MB and up to 0.1 ms at 100 KB. So does an undo, a redo, a replacement or a text operation that has only
  one bracket of a pair between its first and its last change. The budgets for both in AGENTS.md §4 have an exception for this.
- With the caret beside a bracket without a partner, each message used to read the rest of the document,
  about 11 ms at 12 MB. The list already has the answer, so that cost is gone.
- Without wrapping, a line is one long row, and all of its letters are gone through in every frame if it
  has such a bracket: 1.3 to 1.9 ms in a line of 500 KB.
- Each such bracket on screen is a little more to paint. A window of 1920 × 1080 that is full of `(` takes
  0.2 s for each key and not 20 ms, and one with ten of them in each line 24 ms and not 18.
- In text with a `\r`, each message goes through all the editor's lines if there is such a bracket: about
  2 ms with 200,000 lines.
- The list needs 8 bytes for each bracket without a partner. A file of 12 MB with nothing but `(` would
  need 96 MB, as one with nothing but line breaks does for its line starts.
