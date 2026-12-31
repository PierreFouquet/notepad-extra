# ADR-0318: Lines out of sight lose their colours, too

Status: accepted
Date: 2026-12-31
Issue: #721
Governs: vendor/cosmic-text, crates/iced/src/highlight.rs, crates/iced/src/text_editor.rs

## Context

A line that goes out of sight gives back what its layout needs (ADR-0314), but it kept its colours until the file was
closed. In JSON these take about 100 times the memory of the text. A file of 32 MiB with 16 KB in each line needed
3.8 GB once somebody had paged through it, and the app opens such a file without a question.

The highlighter knows only from which line to which the lines have their colours. So it has to hear when some are gone.

Not taken:

- The buffer says which lines it kept. If it forgets twice before the next frame, that is not enough, and the
  highlighter would have to follow every other reason why a line can lose its colours.
- The colours of some more pages stay. In JSON with 16 KB in each line, every page would take about 50 MB.

## Decision

When a line gives back what its layout needs, its colours go as well.

After each layout, the editor looks at the lines on screen. If one of them has no colours although the highlighter
thinks so, the highlighter starts at the view again, as it does after a jump. It goes on from the state that it had
there before, so that is no new guess, and most of the lines of the last pages are still remembered with their colours
(ADR-0313).

Pieces of a line that lie side by side and look the same are kept as one. That halves the work for JSON.

This adds to ADR-0314.

## Consequences

- The file above now takes 0.44 GB at most, instead of 3.8. After paging through all of a log with 200,000 lines, the
  app takes 0.28 GB instead of 0.96.
- A line that comes back into view costs what it cost the first time: it is laid out once without colours and once with
  them. In a log and in JSON with 4 KB in each line, a page takes as long as before in both directions. In TypeScript,
  Page Up over many pages takes about 5 ms longer, 18 instead of 13. In the JSON with 16 KB in each line, it takes
  0.31 s instead of 0.15, and Page Down 0.26 s instead of 0.36.
- A line of up to 1 KB has its colours in the first frame. A longer one that is no longer remembered can be
  without them until the thread is done with it, as when it was on screen for the first time (ADR-0310). In TypeScript
  with 2 KB in every line, the last two or three pages have their colours at once. Further back it takes 1.5 to 1.9 s
  until all lines of a page have theirs in a window of 1280 × 800, and 1.5 to 2.8 s at 1920 × 1080, about as long as on
  the way down. While the colours were kept, that took less than 0.1 s. The text is there after 0.1 to 0.2 s.
- To give back the memory takes about as long as before: 5 to 6 ms with 20,000 lines, 8 to 9 with 200,000, and 11 to 15
  with 500,000.
- A text whose colours are set only once, as with iced's `rich_text`, would lose them out of sight. The app has none
  that is long enough for that.
