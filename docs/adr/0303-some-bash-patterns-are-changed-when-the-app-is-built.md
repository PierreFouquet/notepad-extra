# ADR-0303: Some Bash patterns are changed when the app is built

Status: accepted
Date: 2026-12-31
Issue: #663
Governs: crates/syntax/build.rs

## Context

Seven patterns in the Bash rules of `two-face` begin with any number of blanks. For a run of spaces, our
engine starts at each one, takes all that follow, and then gives them back one by one. In a line with
1,000 spaces that takes 0.1 s, with each edit of the line. After a million steps the engine gives up, and
syntect takes that for "not found". So behind still more spaces, a command also had the wrong colours.

These are the rules from November 2019 that bat ships. Newer ones need features that syntect 5.3 lacks. A
newer engine would do better, but syntect 5.3 asks for this one.

## Decision

The build script (ADR-0285) puts `(?>\s*)` in the place of `\s*` at the beginning of these patterns, and
`(?>\s+)` in the place of `\s+`. That takes all blanks in one go and never gives one back. It finds the same
as before, because what has to come after the blanks is never a blank itself.

## Consequences

- There is no copy of the Bash rules to look after. The build stops if one of the three beginnings
  is no longer found in a new `two-face`.
- A test compares what both versions find in thousands of short lines.
- Other languages have such patterns too. 1,000 blanks in a row take 0.4 to 0.8 s in SystemVerilog, Less, Sass,
  and SCSS, and up to 0.13 s in any other, but 100 take no more than 25 ms. They stay as they are, because
  such lines are rare, and one of more than 1 KB holds up nothing any more (ADR-0310).
- When syntect uses an engine that does this itself, the list goes.
