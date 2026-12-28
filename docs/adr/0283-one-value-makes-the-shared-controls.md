# ADR-0283: One value holds the font and the colours and makes the shared controls

Status: accepted
Date: 2026-12-28
Issue: #261
Governs: crates/iced/src/chrome.rs

## Context

The interface font is a setting, and iced cannot change its default font while the app runs. So each
text needs the font by hand. A control without it compiles, and shows the wrong font as soon as the
user picks another one. Several parts of the window use the same controls, and each part is to get a
file of its own (#616).

## Decision

`Chrome`, a small `Copy` value, holds the interface font and the colours. Its methods make a text, a
button, a text field, a dropdown and the layer that closes a menu. A part of the window asks for it
once and hands it on. The font in it is private, so that no part makes a control of its own with it,
and a test reads the sources for a text, a button, a field or a dropdown that is made elsewhere.

A button takes its style from `theme.rs` as it is, such as `theme::ghost`. So the kinds of buttons
stay listed in one place.

The other design: free functions, `button(label, font, style)`. A part cannot forget the font there
either, but each call passes it, and the colours for a field or a dropdown, one by one.

## Consequences

- A change to all buttons, such as the size of their text, has one place. An explanation on those
  without words (#246) is more than that: iced puts it around the button, and each call has to say
  the words.
- A control that takes no font, such as a card or a bar, stays a style in `theme.rs`.
- A new kind of control with text goes into `chrome.rs`, and into the test that reads the sources.
