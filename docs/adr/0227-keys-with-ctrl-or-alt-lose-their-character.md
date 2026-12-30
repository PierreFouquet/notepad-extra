# ADR-0227: A key pressed with Ctrl or Alt loses its character before a widget sees it

Status: accepted
Date: 2026-12-26
Issue: #222, #225
Governs: crates/iced/src/keyboard.rs, crates/iced/src/shortcuts.rs

## Context

A shortcut must not type its letter (ADR-0160). So far the editor saw to that itself: it looked the
key up in the table of shortcuts, and did nothing if it was there. That left two gaps. Ctrl+1 is not
in the table, so it typed `1`. And the fields of the find bar are iced's own, with no way to ask them
to do the same, so Ctrl+`=` typed `=` there.

It would be shorter to hold back the whole key press. But then whoever does that has to know the keys
for copy, cut, paste and select all, because on a Mac and with Russian letters they carry a character
too.

## Decision

A key pressed together with Ctrl or Alt types nothing, whether or not it is a shortcut. The widget
around the whole window (ADR-0226) sees every key press first. It takes the character out and hands on
the rest, so the arrow keys, Ctrl+C and the others work as before.

Which keys these are depends on the system:

- On Linux: with Ctrl, with Alt, or with both.
- On Windows: with Ctrl or with Alt. The two together are AltGr there, so with both a key types, and
  then it is no shortcut of the table.
- On a Mac: with Ctrl or with Cmd. Option types characters there.

This replaces the last sentence of the decision in ADR-0160: the editor no longer looks at the table.
The rest of it stands. There is still one listener and one table.

## Consequences

- A new shortcut or a new text field needs nothing for this.
- AltGr goes on typing. On Linux it is a key of its own and not Alt. On Windows, winit, the library
  below iced, reports it as no Ctrl and no Alt at all.
- On Windows, Ctrl and Alt pressed by hand count as AltGr too. With Q they type `@` on a German
  keyboard, where they used to quit. For the same reason Ctrl+Alt+S no longer saves there.
- For A, C and X that is not true yet: with Ctrl and Alt pressed by hand, they still select everything,
  copy and cut on Windows. The editor and iced's fields look for these keys themselves and ask only for
  Ctrl (#375).
- What an input method has put together is not a key press, so it is not affected. On Linux with X11 that
  goes for some keys too, such as the Arabic one for `لا`, so they type with Ctrl as well (#678).
- The widget is also the one place where a key that types two letters can be put right for the text and for
  the fields of the find bar at once, because iced's fields cannot be changed (#368). It hands such a key on
  as a word from an input method, of which both take every letter. So whoever changes what happens to such a
  word changes these keys too.
- What Windows and a Mac do is read from the code of winit and iced and has not been tried.
