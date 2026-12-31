# ADR-0067: The highlighter keeps a checkpoint every 32 lines

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/iced/src/highlight.rs

## Context

What colours a line gets depends on the lines before it, for example on a comment that is still
open. To colour a changed line again, the highlighter needs the state it was in at that point. It
used to keep the state for every line, at about 1.5 KB each. In a debug build, 100,000 lines of Rust
took 146 MB, and an edit near the top spent 93 ms only on throwing away the states after it.

## Decision

The state is kept for every 32nd line. After an edit, highlighting starts again at the last kept
line at or before the change.

## Consequences

- The same file now takes 16 MB, and going back for the same edit takes 1 ms. Since the states hold no
  colours (ADR-0300), it is about half of that.
- An edit colours up to 31 lines more than needed. That is less than one screen, which is 50 to 60
  lines at 1080p. A distance of 64 would halve the memory again and double this extra work. The
  memory is already small, so the cheaper edit wins. The lines coloured last are remembered (#700), so
  these take hardly any time while their text is the same.
- Starting earlier than asked is safe, because iced asks the highlighter where it starts and goes on
  from there.
- Checkpoints help only when going back. ADR-0300 says what happens after a jump far down. Each tab has
  its own checkpoints (ADR-0301).
