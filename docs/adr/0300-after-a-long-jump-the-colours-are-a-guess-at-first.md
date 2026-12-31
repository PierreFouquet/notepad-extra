# ADR-0300: After a long jump the colours are a guess at first

Status: accepted
Date: 2026-12-31
Issue: #138
Governs: crates/iced/src/highlight.rs, crates/iced/src/text_editor.rs

## Context

What colours a line gets depends on all lines before it. So after a jump, for example with Ctrl+End, the
app coloured every line in between before it drew the next frame. That took about 40 seconds in 200,000
lines of Rust. Other languages are slower: a line of TypeScript takes about four times as long as one of
Rust. A new theme did the same with all lines above the view.

The colours could start near the view, as if the text began there. In real files that was right for Rust,
JSON, and Markdown, but a quarter to half of the lines were wrong in JavaScript, Python, TypeScript, and
Bash. The app could also leave the text without colours until it has read all of it. Reading in a thread
of its own would need a copy of the text, and a way to throw its work away after each edit.

## Decision

If the state at the view is not known yet, the lines on screen are coloured as if the text began there.
In each frame the app then reads on for up to 8 ms, from the last line it knows towards the view, and asks
for another frame. When it gets there, the lines on screen are coloured again with the right state.

The state that is kept for every 32nd line (ADR-0067) no longer holds colours, only where the parser is.

## Consequences

- A jump costs the lines on screen and up to 31 lines above them, once for the guess and once for the right
  colours.
- Some colours can change under the eyes of the reader. Nothing on the screen says that they still may.
- In a PHP file nearly all lines are wrong until the text is read, because the parser needs the `<?php` from
  the top. Going on from the last known state would be better there, but it was worse in most other
  languages.
- The app reads only while the view is further down than what it knows. If you scroll back up or change the
  tab, it stops and keeps what it has.
- After an edit far above the view, or with another font, the app reads again from there. It does not notice
  if the state is the same as before the edit.
- A new theme needs no reading, because the kept states hold no colours. They also take only about half the
  memory.
- When the right colours are there, the whole window is drawn again (ADR-0072). The frames before that paint
  nothing, because nothing on the screen has changed.
- A frame can take longer than the 8 ms, because a line cannot be interrupted.
