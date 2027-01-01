# ADR-0327: A second click in the same place does not close the next tab

Status: accepted
Date: 2027-01-01
Issue: #542
Governs: crates/iced/src/close_guard.rs, crates/iced/src/tab_bar.rs

## Context

When a tab closes, the next one moves into its place. With names of the same length, and always in
the menu of `▾ N more`, its `×` is then under the pointer, so a double-click closes two tabs. Leaving
it so lets a user close many tabs by clicking in one place as fast as they like.

## Decision

After a click on a `×`, another click on a `×` less than 6 px away does nothing for 300 ms. iced
tells a double-click by the same two limits. The time starts when the next tab is on the screen, as
in ADR-0273, because iced does not say when a click was made. An ignored click does not start it
again.

## Consequences

- A double-click closes one tab.
- Closing tabs by clicking in one place still works, at about three a second.
- The pause of ADR-0273, 500 ms, is too long here, so the two stay apart.
