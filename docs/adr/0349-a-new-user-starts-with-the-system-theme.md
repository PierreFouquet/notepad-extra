# ADR-0349: A new user starts with the system theme

Status: accepted
Date: 2027-01-01
Issue: #87, #472
Governs: crates/core/src/prefs.rs

## Context

ADR-0060 starts the app in the light theme, because following the system was separate work. That work
is now planned. This replaces ADR-0060.

## Decision

Without a remembered choice, the theme is `System`. That includes a preferences file that names no
theme. A remembered light or dark stays.

## Consequences

- On a computer that is set to dark, the first window is dark.
- If the computer says nothing, the app is light, as before.
