# ADR-0122: Counts and line positions are updated by each edit, not recounted

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/document.rs, crates/core/src/status.rs

## Context

The status bar shows the characters, words and lines of the document, and the place of the caret.
All of these were counted from the start each time the interface was built. That happens after every
key press, every scroll step and every movement of the pointer over the editor. At 200,000 lines
(12.4 MB) one count took 52.6 ms, 40.8 ms of it for the words. Each time, the app also compared the
whole text with the saved one, and walked the text from the top to find the caret.

Counting again after each change, instead of each time the interface is built, would still cost that
much on every keystroke.

## Decision

A document keeps its totals and the position of every line start, and each edit updates them from
the piece that changed. Characters are added and subtracted, line starts are put in and shifted, and
words are counted again only around the edit (ADR-0306). Only a load counts everything.

## Consequences

- The status bar reads numbers that are ready, and the line and column of a position are looked up
  in the list of line starts. The size of the document hardly matters.
- The list of line starts gets exactly the memory it needs when a file is loaded, so the line breaks
  are counted first. A list that grows as needed can hold up to twice as much. At 200,000 lines it
  would keep about 0.5 MB more for as long as the tab is open.
- A kept value can be wrong where a fresh count cannot. AGENTS.md §4 therefore asks for two tests
  with each one: that it always equals a fresh count, and that reading it stays cheap.
