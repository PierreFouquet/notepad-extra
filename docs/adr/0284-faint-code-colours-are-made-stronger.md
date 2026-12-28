# ADR-0284: Code has the colours of InspiredGitHub and Monokai Extended, a few made stronger

Status: accepted
Date: 2026-12-28
Issue: #362
Governs: crates/syntax/src/lib.rs

## Context

ADR-0153 gave each theme of the app one set of colours for code, taken as it is: InspiredGitHub in
light and Monokai Extended in dark. Some of those colours, those of comments among them, are too
faint. While they are selected they have less than the 3 to 1 that `docs/design/app.md` asks for.
The light selection cannot be paler and still be seen. Another set of colours would have changed all
of the code and not only what is too faint.

## Decision

This replaces ADR-0153.

Each theme of the app has one fixed set of colours for code. Light uses InspiredGitHub. Dark uses
Monokai Extended, to match the first version.

Where one of these colours is too faint on selected text, a stronger one takes its place. A list in
the code names each colour and the one it becomes, and it is applied when the theme is loaded. In
light, five colours are a little darker. In dark, the white of lines across the page is 37 %
opaque and no longer 20 %.

## Consequences

- Switching the theme switches both together, and there is no separate choice of colours for code.
- Code in the light theme looks a little different from GitHub's.
- Four other colours are below 3 to 1 and stay as they are, because nobody sees them: no built-in
  language uses three of them, and the fourth is only for the blanks of a line such as `- - -` in
  Markdown.
- A test holds every colour of both themes that a built-in language can use, except the one for those
  blanks, and the colour of all other code. It fails if an update brings a new faint colour, or a
  language that uses one of the three. Then that colour gets a stronger one in the list.
- For the fourth, a test looks at such lines in Markdown and nowhere else. No test notices if an
  update gives that colour to other text, for example to another language inside Markdown.
- Another test fails if a colour in the list is gone from its theme.
