# ADR-0227: A key pressed with Ctrl or Alt loses its character before a widget sees it

Status: proposed
Date: 2026-12-26
Issue: #222, #225
Governs: crates/iced/src/keyboard.rs, crates/iced/src/main.rs

## Context

A shortcut must not type its letter (ADR-0160). So far the editor saw to that itself: it looked the
key up in the table of shortcuts, and did nothing if it was there. That left two gaps. Ctrl+1 is not
in the table, so it typed `1`. And the fields of the find bar are iced's own, with no way to ask them
to do the same, so Ctrl+`=` typed `=` there.

## Decision

A key pressed together with Ctrl or Alt types nothing, whether or not it is a shortcut. The widget
around the whole window (ADR-0226) sees every key press first. It takes the character out and hands on
the rest, so the arrow keys, Ctrl+C and the others work as before.

Which keys these are depends on the system:

- On Linux: with Ctrl, with Alt, or with both.
- On Windows: with Ctrl or with Alt. With both a key types, because that is how AltGr arrives there,
  and for that reason it is no shortcut then.
- On a Mac: with Ctrl or with Cmd. Option types characters there.

This replaces the last sentence of the decision in ADR-0160: the editor no longer looks at the table.
The rest of it stands. There is still one listener and one table.

## Consequences

- A new shortcut or a new text field needs nothing for this.
- AltGr on Linux is a key of its own there and not Alt, so it goes on typing.
- What an input method has put together is not a key press, so it is not affected.
- On Windows, Ctrl and Alt on the left together type `@` with a German keyboard and no longer ask to
  quit. On the other hand, Ctrl+Alt+S no longer saves there.
