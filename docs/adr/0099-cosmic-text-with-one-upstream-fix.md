# ADR-0099: cosmic-text carries one unreleased upstream fix

Status: superseded by ADR-0263
Date: 2026-10-10
Issue: #149
Governs: vendor/cosmic-text, Cargo.toml

## Context

cosmic-text lays out the text that iced draws. Version 0.15.0 panics on a line that holds paragraphs
of different directions, such as `abc`, the character U+2029 and then a Hebrew word. Opening or
pasting such a line ended the app, and so did a file name like that on a tab.

No other release helps. iced 0.14, the newest, needs cosmic-text 0.15, and every release up to
0.19.0 has the fault. cosmic-text has fixed it in its commit `1e0074c`, which is in no release yet.
#149 first suggested a way around it in our own code: treating these characters as line breaks, or
replacing them in the editor.

## Decision

`vendor/cosmic-text` is 0.15.0 with exactly that commit, kept in the way ADR-0098 describes.

## Consequences

- Such a line is laid out in the direction of its first paragraph, and each word still reads its own
  way.
- The editor shows exactly the text of the file. The ways around the fault would have changed it.
- The copy goes as soon as the iced release we use needs a cosmic-text release with the fix.
  `vendor/cosmic-text/VENDORED.md` says how. The tests for #149 in `crates/iced/src/text_editor.rs`
  must then pass without the patch.
