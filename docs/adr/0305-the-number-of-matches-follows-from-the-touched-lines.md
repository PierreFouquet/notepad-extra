# ADR-0305: The number of matches follows from the touched lines

Status: accepted
Date: 2026-12-31
Issue: #701
Governs: crates/core/src/app/find_bar.rs, crates/core/src/find.rs, crates/core/src/document.rs

## Context

While the find bar is open, it says how many matches there are. Until now, every key in the text searched
the whole document for that: 19.6 ms at 12 MB with 200,000 matches. After an edit no match is selected, so
that one number is all the bar needs.

Not taken:

- To keep a list of all matches and search again only near the edit. The list has to be moved with every
  key, and in a regular expression one letter at the end can change a match at the top.
- To count a little after the key. That is right for every search, but it needs a timer, and the number is
  out of date until then.

## Decision

A plain search text without a line break cannot match across lines. So after an edit, an undo, or a redo,
the matches in the touched lines before the change are taken off the number, and those in them now are
added.

A regular expression can look beyond its line. Only one that surely does not is counted in the same way,
and only in text without a `\r`. We tell it from the pattern: it has no option or named group, no class of
what is not something, no range that starts with a tab, and only escapes that are known to stay in the
line. For every other one the whole text is searched. `regex-syntax` could tell it exactly, but it would be
one more dependency that has to keep up with `regex`.

The whole text is also searched after `Replace`, which shows the number of the selected match, after `All`
and the text operations, which can touch every line, and for a new search text or another tab.

## Consequences

- Typing with the find bar open costs about as much as with it closed, unless `.*` is on and the search
  can leave its line, as `\s+` and `[^x]` can.
- The number is always the one a new search would give. A random test compares the two after every step.
- In a text that is one single line, a key searches it twice instead of once. So does an undo of `All`.
- If typing with such a search is too slow in large files, counting a little later is the next thing to try.
