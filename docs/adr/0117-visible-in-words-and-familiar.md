# ADR-0117: The interface is visible, in words and familiar

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/design/app.md

## Context

`docs/design/app.md` lists the colours, sizes and elements of the app. No list covers every case, so
a new feature also has to be judged where no exact rule exists. The maintainer chose two principles
for that.

## Decision

- **Visible and in words.** Common actions are on screen with a text label. A symbol alone needs an
  explanation the user can bring up. Nothing is reachable only through a hidden menu or a shortcut.
- **Familiar.** The app behaves like Windows Notepad and Notepad++ where people have habits: the
  same shortcuts, words and places.

## Consequences

- Somebody who knows only Notepad can find their way without reading anything.
- Words take more room than icons, so the bars have to wrap in a narrow window (ADR-0056).
- A new idea that breaks a habit needs a reason, and that reason is an ADR.
- Some symbols in the app have no explanation today, and some actions are only in the right-click
  menu. Each gets an issue (ADR-0121).
