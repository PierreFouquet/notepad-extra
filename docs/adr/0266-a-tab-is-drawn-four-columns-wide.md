# ADR-0266: A tab is drawn four columns wide

Status: accepted
Date: 2026-12-26
Issue: #470, #300
Governs: vendor/cosmic-text, crates/core/src/textops.rs

## Context

A tab was drawn eight columns wide, which is what cosmic-text does unless it is told otherwise. But
`Tabs → Spaces` and `Spaces → Tabs` count four spaces for a tab as long as the user has not chosen
another width (ADR-0148). So `Tabs → Spaces` moved the text to the left, and taking away four spaces in
front of a tab did not move the line at all.

cosmic-text can draw a tab in any width. iced has no way to pass one on, and gives our copy of its editor
widget only a view of the laid-out text that cannot change it.

## Decision

A tab goes to the next multiple of four columns, so it looks as wide as it counts.

Our copy of cosmic-text starts with four instead of eight. This is an exception to the rule that the copy
holds only fixes and nothing that is merely nicer (ADR-0099). It stays one if that rule comes to allow
small fixes of our own.

## Consequences

- `Tabs → Spaces` leaves indented text where it is.
- Files that are written for tabs of eight columns, such as the code of the Linux kernel, look narrower,
  and columns lined up with tabs can shift.
- Our copy differs from the release in one more line. No release will have it, so the copy can only go
  once iced lets the app choose the width.
- When the user can choose a width (#300), the drawn one has to follow it. A fixed number in the copy is
  then not enough.
