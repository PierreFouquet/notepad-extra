# ADR-0036: A save that would lose characters is refused

Status: accepted
Date: 2026-07-13
Issue: #103
Governs: crates/core/src/encoding.rs

## Context

An older encoding such as Windows-1252 can hold only a few hundred different characters. Text with
an emoji cannot be written in it. #103 asked for a policy decided up front, either a warning or a
replacement character, and never a file that is damaged without a word. Left alone, the encoding
library writes an HTML code such as `&#128512;` in place of the character.

## Decision

Nothing is written. The save fails with a message that names the encoding and says how many
characters do not fit.

## Consequences

- The file on disk keeps its last good version, and the text in the tab is unchanged.
- To save anyway, the user removes the characters or picks another encoding. UTF-8 and UTF-16 hold
  every character, so they never refuse.
- The message counts the characters but does not say where they are.
- The library does not report every character that it replaces: for `Shift_JIS` it writes `\` in place
  of `¥` and says nothing (#288). So the app decodes the bytes again before it writes them and compares
  the text. UTF-8, UTF-16 and encodings with one byte for each character do not need this.
