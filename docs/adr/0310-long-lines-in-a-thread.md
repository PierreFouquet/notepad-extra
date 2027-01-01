# ADR-0310: Long lines get their colours in a thread

Status: accepted
Date: 2026-12-31
Issue: #710
Governs: crates/iced/src/highlight.rs, crates/iced/src/text_editor.rs

## Context

syntect colours a line in one go, and the window waited for it. For each KB that takes about 1 ms in JSON
and in prose with Markdown, 15 in CSS, 20 in JavaScript, and up to 35 in TypeScript. So every key in a line
of 16 KB of TypeScript took 0.3 to 0.6 s, and a jump to a screen full of lines of 4 KB took seconds.

Not taken:

- A lower limit than the 16 KB of ADR-0304. Lines of JSON would lose colours that are quick to work out.
- A new thread for each line. The regex engine keeps a set of its caches for each of the last eight
  threads: 67 MB for TypeScript, and 9 MB with one thread that stays.
- To hand over all lines on screen at once. The ones after a line depend on it, and after a key the thread
  would first work through lines that nobody needs any more.

## Decision

A line of more than 1 KB gets its colours in a thread, one line after the other. There is one thread for
the whole program, and each tab hands it one line at a time. It gets a copy of that line and
the state before it, and not of the whole text.

Before each frame the window waits for the thread for up to 8 ms, as it reads on for that long (ADR-0300).
A line that is not ready by then is shown without colours, and those after it get theirs as if it was not
there. The lines on screen come first, and then those above them that decide about their colours. New
colours are painted at most every 0.1 s, because the whole window is painted for them (ADR-0072).

## Consequences

- When you type in such a line, the new colours are there when the thread is done, at worst after twice the time
  above, because it finishes the text before the last key first. Until then, the line keeps the old ones
  (ADR-0311). Prose and JSON of up to about 8 KB are ready within the 8 ms.
- Lines below it can have the wrong colours for that moment, for example if it opens a comment.
- The answer holds the text and the state that it is about. So one that comes too late cannot colour
  another text.
- A line of up to 1 KB can still hold up the window, for 14 to 35 ms in TypeScript, and longer with many blanks in a
  row (ADR-0303).
- After a new theme, another language or a reload, the thread first finishes the line that the tab had handed
  over before, although nobody needs it any more. The other tabs wait for that too.
- If the system has no thread for us, the window does the work itself.
- If the parser ever panics in the thread, the line has no colours, and the thread goes on. In a line of up to 1 KB, a
  panic still ends the app. We know of no text that causes one.
- If the parser never came back from a line, no long line would get colours any more until the app is started again.
  Since ADR-0319 it comes back from every line.
- The next version of syntect will be able to pause inside a line. Then the thread can go.
