# ADR-0308: The app remembers how each word is drawn

Status: accepted
Date: 2026-12-31
Issue: #436
Governs: vendor/cosmic-text

## Context

If the chosen font lacks a letter, cosmic-text tries other fonts until one has it, and starts over for the next
word. In Japanese nearly each letter is a word. On a computer without the font that cosmic-text expects for
Japanese, that can be ten fonts or more for each letter.

After a key, all words of the line are shaped again as well, which takes long in a very long line.

cosmic-text has a memory for shaped words, but it is switched off, and it has faults: it mixes up the two
directions of a bracket, never forgets anything, and does not notice a new font.

cosmic-text also makes a plan for each font and script, and keeps only the last six. More room for them would only
have made each try quicker. Remembering just which font has a letter would not have helped in long lines.

## Decision

Our copy of cosmic-text switches that memory on, without the faults. A word is found by its text, font, colours,
and now also its direction. When a font is loaded, or when there is no room for a word in 64 MB, the memory is
emptied.

The limit counts bytes and not letters, because the font and the colours of a short word need more room than its
letters.

## Consequences

- A word with a letter from another font is looked up in the other fonts once for each font, colour, and direction
  that it is shown in. That first time is as slow as before.
- After a key, only the changed word of a line is shaped again. The line is still laid out as a whole.
- The memory is kept until the app is closed. What is needed to manage it comes on top of the 64 MB, and for short
  words that can be about half as much again (calculated).
- In a line with more different words than there is room for, a key is about as slow as before.
- On a computer without the usual Japanese font, a page of Japanese then takes 1 ms instead of 870. The price is
  highest in a text where no word comes twice: 54 MB more, and the first layout takes a little longer.
- What is remembered must look the same as what is shaped anew. A test compares the two with random texts.
- One of the four faults, the direction, is known to the authors of cosmic-text (their #568). The other three can be
  reported: nothing is forgotten, a font that is loaded later is not noticed, and the table has no random seed, so
  a text can be made whose words are all compared with each other. If they cure them, our changes go.
