# ADR-0053: The interface uses its own colours, taken from the first version

Status: superseded by ADR-0233
Date: 2026-07-13
Issue: #70
Governs: crates/iced/src/theme.rs

## Context

The first version of the app was built with Tauri and had its own look. The move to iced lost it:
the app used iced's stock light and dark themes and its default buttons. #70 asked for a modern look
again, either by copying the first version or by trying out new ideas.

## Decision

The app has its own palette of named colours, one set for light and one for dark, taken one to one
from the first version's style sheet. The shell styles its bars, buttons, tabs, cards and menus from
these names. A custom `iced::Theme` made of the same colours covers whatever the shell does not
style itself, such as the boxes around matching brackets in the editor.

## Consequences

- The app kept the colours it had before the move, and the core did not have to change for it.
- A colour is changed in one place, `theme.rs`. `docs/design/app.md` says what each name is for.
- In both themes `tab_active_bg` must stay equal to `app_bg`, because that joins the active tab to
  the editor below it (ADR-0054).
- A widget without a style of ours still gets matching colours, but it does not look exactly like
  the others.
