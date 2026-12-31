# ADR-0263: Our copy of cosmic-text may carry small fixes of our own

Status: accepted
Date: 2026-12-26
Issue: #469, #321, #294, #284, #499, #486, #436, #719, #720
Governs: vendor/cosmic-text, Cargo.toml

## Context

The copy of cosmic-text held one fix by its authors and nothing else (ADR-0099). But cosmic-text freezes
the app in two more places, and there its authors have no fix. A paste of 50,000 lines took about 13
seconds, because every line is put in by itself (#469). Ctrl+Left in a long line of flag emoji took
seconds as well, because the words are counted from the wrong end (#321).

Both can only be cured inside cosmic-text, with a few lines each. Without a fix there, the app would have
to rebuild the whole text of the editor after a large paste. That takes seconds too, and the view jumps.

Later one more was found. After a new theme, language or font, dragging the scrollbar a long way froze a
large file for seconds, and so did a key that brings back the caret from far away. cosmic-text lays out
every line on the way (#284). The widget cannot set the scroll position itself, because iced lets it only
read the buffer.

A smaller one is about the keys. After Home and Ctrl+End, Down moved the caret to the start of the last line,
because cosmic-text looked for the caret on one side of a letter only (#499).

Another freeze, with a long line of characters that no font has (#294), its authors have cured in their
commit `2b4c6be`. That did not help if each of these characters is a word of its own, because cosmic-text
tried all fonts again for each word (#486). In a window so low that no text fits, the app also crashed after
the lines on screen were deleted (#284), and their commit `83e8bd2` cures that. Like `1e0074c`, both are in no
release that we can use.

## Decision

Our copy of cosmic-text may also carry fixes of our own. Each has to be small, has to cure a bug that hits
this app, and is prepared so that it can be offered to the authors of cosmic-text. For any other crate,
only a fix by its authors goes into a copy, as before (ADR-0098).

`vendor/cosmic-text` is 0.15.0 with the commits `1e0074c` (#149), `2b4c6be` (#294) and `83e8bd2` (#284) of
its authors, and with our own fixes for #469, #321, #284, #499, #486, and #436
(ADR-0308).

## Consequences

- Our fixes are kept like those of the authors: marked in the code, in `notepad-extra.patch` and
  explained in `VENDORED.md`, which also says where a fix was offered.
- The tests for all of them are in our own crates, because our checks do not run over `vendor/`.
- If the authors solve something in another way, their fix takes the place of ours.
- The copy goes as soon as the iced release we use needs a cosmic-text release with all these fixes.
  The tests must then pass without the patch.
- A line with text in both directions is laid out in the direction of its first paragraph, and each word
  still reads its own way (#149).
- A new feature, or a change that is only nicer, does not belong in the copy. There are two exceptions: how wide
  a tab is drawn (ADR-0266), and how many rows a line takes that is not on screen (ADR-0297).
- The copy of iced's painter is an exception: it has two fixes of our own (ADR-0309).
- The copy also has a change by the authors and two of our own that keep cosmic-text from laying out more than the
  lines on screen (ADR-0296). Another one of ours gives back the memory of lines that are out of sight (ADR-0314).
- Two texts that crashed the app are cured in it too: one by two commits of the authors, which take a newer
  harfrust (#719), and one by a small fix of our own (#720).
