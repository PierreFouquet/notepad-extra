# ADR-0317: When painting is slow, new colours are shown less often

Status: proposed
Date: 2026-12-31
Issue: #710
Governs: crates/iced/src/highlight.rs

## Context

While long lines wait for their colours, new ones are shown every 0.1 s, and the whole window is painted each time
(ADR-0310). At 3840 × 2160 with letters of 6 pt, one picture takes 0.37 s. So nothing else got done between two
pictures, and each one brought the colours of only three lines. With 277 lines of 4.3 KB of JSON on screen, that
took 41 s. The colours themselves need little more than a second.

Not taken: to keep the first old colours that a waiting line gets (ADR-0311), so that it is not laid out again. That
saved only a tenth.

## Decision

After each picture with new colours, the next one waits three times as long as that picture took, at least 0.1 s
and at most 2 s. So painting takes no more than about a quarter of the time. If all lines are done, their colours
are shown at once.

This narrows ADR-0310, which shows new colours at most every 0.1 s.

## Consequences

- The window above is done after 10 s instead of 41, and one of 1200 × 4000 after 7 s instead of 24.
- At 1920 × 1080 nothing changes, because a picture takes less than 0.03 s.
- On a slow computer, an ordinary window can have the longer pause too. The colours then come in fewer steps,
  and all of them are there sooner.
