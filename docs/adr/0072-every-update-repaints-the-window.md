# ADR-0072: Every update repaints the whole window

Status: accepted
Date: 2026-07-10
Issue: #32, #126
Governs: crates/iced/src/main.rs, docs/native-rendering.md

## Context

The software renderer (ADR-0006) compares each frame with an older one and redraws only the parts
that differ. On Wayland, with fast changes such as typing, it compares with the wrong older frame.
Parts of the window then show old content: torn lines while typing, half-drawn letters in the
language dropdown, and doubled rows when a dropdown is scrolled. The app cannot correct this from
outside iced.

## Decision

Every message also changes the blue of the window's background, by less than 1/255. You cannot see it,
but iced then redraws the whole window. There are 256 such colours, one after the other, because iced
handles all waiting messages before it draws: with only two, a second message would take back the change
of the first (#412). After a scroll, three more frames are redrawn like that, because the last step of a
scroll would otherwise leave old content on screen.

Two messages are exceptions. Moving the pointer over the editor changes nothing on screen and
happens all the time, and resizing the window redraws everything anyway.

## Consequences

- What is on screen is always right, unless exactly 256 messages come between two frames. The price is
  that the renderer's own saving, drawing only the changed parts, is given up. This is cheap for a
  window of this size.
- Drawing must stay cheap, because it covers the whole window each time. AGENTS.md §4 has the
  budgets.
- `repaint_nudge` and `scroll_settle` in the shell look useless and are not. Removing either brings
  the old content back.
