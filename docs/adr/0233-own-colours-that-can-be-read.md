# ADR-0233: The interface uses its own colours, chosen so that text can be read

Status: proposed
Date: 2026-12-25
Issue: #238, #239, #237
Governs: crates/iced/src/theme.rs

## Context

ADR-0053 took the colours one to one from the first version of the app. Some of them break the rule in
`docs/design/app.md` that text has a contrast of at least 4.5 to 1. White text has 3.7 on the red of
both themes and 3.3 on the blue of the dark one (#238). Line numbers (#239) and selected text (#237)
are too faint as well.

For the text on red and blue, a darker red is enough in the light theme. In the dark theme there are two
ways: darker colours with white text, or the same colours with dark text. The blue is also the strip on
top of the active tab and the outline of a focused field. The lightest blue that is dark enough for
white text, `#3a76ce`, makes both harder to see:

| The blue against | Today | `#3a76ce` |
| --- | --- | --- |
| The editor, at the strip of the active tab | 4.5 | 3.3 |
| The find bar, at the outline of its field | 3.8 | 2.8 |

For the selection there are two ways in the dark theme as well: a blue lighter than the editor, which is
more usual, or a darker one. A lighter blue takes contrast from highlighted code. With one that can still
be seen, `#0d357e`, selected comments have 2.3 to 1, and the design list asks for 3.

## Decision

The app has its own palette of named colours, one set for light and one for dark. They began as the
colours of the first version. Where text would otherwise have less contrast than the design list asks
for, it takes another colour from the list, a value changes, or a new name is added to the list
(ADR-0118).

In the dark theme, the text on `accent`, `accent_hover` and `danger` is black, and these three stay as
they are. The selection there is a blue darker than the editor, `#000058`.

The rest of ADR-0053 still holds. The shell styles its bars, buttons, tabs, cards and menus from these
names, and a custom `iced::Theme` made of the same colours covers what it does not style itself.

## Consequences

- A colour is changed in one place, `theme.rs`. `docs/design/app.md` says what each name is for.
- A test in `theme.rs` works out the contrast for the styles there and fails if one is too faint. #239
  and #237 add their colours to it.
- In both themes `tab_active_bg` must stay equal to `app_bg`, because that joins the active tab to the
  editor below it (ADR-0054).
- Text on `accent` and `danger` is white in the light theme and black in the dark one. So a style takes
  that colour by its name, `accent_fg`.
- Black on `danger` has 4.7 in the dark theme while the button is pointed at, close to the limit. White
  there would need a darker red and a colour name of its own.
- Highlighted code is easier to read on the dark selection than without it: comments have 3.8 to 1 there.
  A night light, which takes the blue out of the screen, does not hide that selection. But the
  selection is a little harder to see than a lighter blue would be on a screen with glare, for people who
  cannot see blue, and in text fields.
- This is to replace ADR-0053. When it is accepted, the status of ADR-0053 becomes `superseded by
  ADR-0233`, and `theme.rs`, `main.rs` and `docs/native-rendering.md` point here instead.
