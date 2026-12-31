# ADR-0314: Lines out of sight give their memory back

Status: accepted
Date: 2026-12-31
Issue: #162
Governs: vendor/cosmic-text

## Context

A line that is laid out needs 200 to 500 times the memory of its text, the most if each letter is a word of its
own, as in `a a a`. Since only the lines on screen are laid out (ADR-0296), opening a file is cheap, but each line
that was on screen once stayed laid out. We thought that nobody would page through enough lines for that to matter.
Holding Page Down for 40 seconds in a log took 1 GB, and 42 pages of a file with 4 KB of JSON in each line took 1.5
GB. Nothing gave it back as long as the file was open.

Not taken:

- `prune`, with which `shape_until_scroll` of cosmic-text forgets lines out of sight. It keeps the memory of each line
  for its next layout, so almost nothing would be given back. It also goes through all lines of the text each time.
- To forget lines in every frame. The way back to the last page would be laid out anew each time.

## Decision

Our copy of cosmic-text counts the bytes of the text that it lays out. Once that is more than 256 KB, all lines that
are not on screen give back what their layout needs, and it starts to count again.

This narrows ADR-0296, where those lines stayed laid out.

## Consequences

- In the log above, the same pages now end at 274 MB instead of 1,033, and in the JSON at 449 MB instead of 1,500.
  Up to 64 MB of that are the words that are remembered for all texts (ADR-0308).
- The laid out lines of one tab need at most about 130 MB, and those on screen on top of that.
- What still grows are the colours, because iced keeps them with the line: about 3 KB for a line of a log, and about
  100 times the text in JSON. For all of a log with 200,000 lines that is about 0.7 GB.
- A line that was forgotten is laid out again when it comes back into view, as if it was new. The words in it are mostly
  still remembered.
- With wrapping on, the scrollbar estimates the rows of a forgotten line, as it does for one that was never on screen
  (ADR-0297).
- To forget, all lines are looked at once, and the memory of some thousand lines is given back. That takes 5 to 6 ms
  in a log with 20,000 lines, and 11 to 13 ms with 500,000. In ordinary text that happens
  after some 80 pages, and with a line of more than 256 KB on screen after each key in it.
