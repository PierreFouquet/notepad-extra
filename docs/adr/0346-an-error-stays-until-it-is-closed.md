# ADR-0346: An error has a card of its own and stays until it is closed

Status: accepted
Date: 2027-01-01
Issue: #240
Governs: crates/iced/src/main.rs, crates/iced/src/status_bar.rs

## Context

With ADR-0166 an error takes the place of the status bar, and goes away when the user types, or when
another file is opened or saved without a problem. So an error can be gone before anybody has read it,
above all if there are several.

## Decision

An error has a card under the tabs, above the questions, and the status bar stays. It goes with its `×`,
or when the same file is then opened or saved without a problem. Typing does not close it. Of several
errors, the oldest is shown first.

## Consequences

- No error goes away unread.
- An error stays in sight while the user goes on working, and takes up one row of the text.
- This takes the place of ADR-0166 once it is built.
