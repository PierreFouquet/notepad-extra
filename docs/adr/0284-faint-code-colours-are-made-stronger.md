# ADR-0284: Code has the colours of InspiredGitHub and Monokai Extended, a few made stronger

Status: accepted
Date: 2026-12-28
Issue: #362
Governs: crates/syntax/src/lib.rs

## Context

ADR-0153 gave each theme of the app one set of colours for code, taken as it is: InspiredGitHub in
light and Monokai Extended in dark. Some of those colours, those of comments among them, are too
faint. While they are selected they have less than the 3 to 1 that `docs/design/app.md` asks for.
The light selection cannot be paler and still be seen. The other way was another theme.

## Decision

This replaces ADR-0153.

Each theme of the app has one fixed set of colours for code. Light uses InspiredGitHub. Dark uses
Monokai Extended, to match the first version.

Where one of these colours is too faint on selected text, a stronger one takes its place. A list in
the code names each colour and the one it becomes, and it is applied when the theme is loaded. In
light the five colours are a little darker. In dark, the white that lets 80 % of the background
through lets 63 % through.

Four colours of the two themes stay below 3 to 1, because no built-in language gives one of them to
a character that can be seen.

## Consequences

- Switching the theme switches both together, and there is no separate choice of colours for code.
- Code in the light theme looks a little different from GitHub's.
- A test holds every colour of both themes. It fails if an update brings a faint colour that the list
  does not know, and another one fails if a colour in the list is gone from its theme.
- A new or updated language can give one of the four to text. Then it needs a stronger colour too.
