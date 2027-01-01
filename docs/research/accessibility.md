# How accessible the app is today

Date: 2027-01-01
Issue: #82

This describes the app with iced 0.14.0 and winit 0.30.13, the versions in `Cargo.lock`. It comes from
reading the code, their source, and their projects' pages. Nobody has tried it with a screen reader, and
this survey did not run the app at all.

In short: you can write, save, and search with the keyboard, but you cannot answer the app's questions or
change tabs, and a screen reader gets nothing of what is in the window.

## Screen readers

A screen reader learns what is in a window from a tree of parts that the app reports to the system:
this is a button, it is called Save, and so on. [AccessKit](https://github.com/AccessKit/accesskit) is
the Rust library for that. It has adapters for Windows, macOS, and Linux, one for winit, and text fields
with one line or many.

Notepad Extra does not have it. There is no `accesskit` crate in `Cargo.lock`, and #82's remark that iced
integrates it does not hold. iced's [issue #552](https://github.com/iced-rs/iced/issues/552), "Implement
accessibility support", is open. In June 2024 a maintainer wrote that it was planned for the release after
the next one, and 0.14.0 has none. winit has no tree of its own either.

So we expect a screen reader to find the window's title on Windows and macOS, which the system takes from
the window itself, and on Linux perhaps not even that. The text, the buttons, the tabs, the status bar,
the questions, and the error messages are only pixels. The file dialogs are the system's own
windows, so they should work as they do in other apps.

## The keyboard alone

What works is in [keyboard shortcuts](../specs/keyboard-shortcuts.md): all of editing, new, open, save,
save as, undo, redo, find and replace one match, go to line, zoom, and quit.

Nothing else can be reached. iced's [buttons](https://docs.rs/iced_widget/0.14.2/src/iced_widget/button.rs.html)
and [dropdowns](https://docs.rs/iced_widget/0.14.2/src/iced_widget/pick_list.rs.html) take no keyboard
focus; only text fields and the editor do. A button also has no look for being focused. That leaves out:

- **Every question the app asks**, such as the one about unsaved edits when you quit. The keyboard cannot
  answer it, and Escape does not cancel it (#242).
- Going to another tab, and closing one (#248).
- `Replace all`, and the find options `Aa`, `W`, and `.*`. Tab does not go from one field of the find bar
  to the next.
- Wrap, line numbers, the theme, About, both fonts, the language, the text operations, the encoding,
  and `Reopen as…`.

The right-click menu cannot be opened, but everything in it has a shortcut. Tab types a tab in the text,
so moving the focus out of the editor will need another key.

[`design/app.md`](../design/app.md) already says that every action works from the keyboard, and that
Escape means Cancel. The app breaks both.

## Large text

The editor's text goes from 6 to 96 pt. The rest of the window has fixed sizes, 11 to 22 px, and `UI font:`
picks the font but not the size. The whole window follows the screen's
[scale factor](https://docs.rs/winit/0.30.13/winit/window/struct.Window.html#method.scale_factor), and the
bars wrap when they get too wide (ADR-0056).

Windows has a separate "Text size" setting, and we found nothing in winit that reads it. On Linux, winit
takes `Xft.dpi` on X11 and the compositor's scale on Wayland. Whether a desktop's "large text" switch
reaches the app was not tried. iced lets an app
[scale its window](https://docs.rs/iced/0.14.0/iced/application/struct.Application.html#method.scale_factor),
which we do not use.

## High contrast

There is no high-contrast theme, and the app follows no setting of the system, not even light or dark
(#87). winit
[asks Windows about high contrast](https://docs.rs/winit/0.30.13/src/winit/platform_impl/windows/dark_mode.rs.html)
only to decide the colour of the title bar.

Text is in good shape: tests in `theme.rs`, such as
`the_text_of_every_style_stands_out_from_its_background`, hold it to 4.5 to 1. Outlines are faint. Those
of buttons, dropdowns, and fields have 1.3 to 1.5 to 1 against what is around them, worked out from the
colours in `theme.rs`. [WCAG 2.2](https://www.w3.org/TR/WCAG22/#non-text-contrast) asks for 3 to 1 where
an outline is what shows that something is there, as with an empty text field.

## Colour as the only sign

We found no place where it is, going by the code and not by a picture in shades of grey. An unsaved tab has
a `•`, the active tab a line along its top, a switch that is on is filled, a bracket without a partner has
a line under it, and errors are written out. The focused field of the find bar gets a blue outline, and it
also has the caret.

Some labels are only a sign, though: `#`, `×`, `Aa`, `W`, and `.*`. The app has no tooltips, so nothing
says what they do (#246).

## The target we suggest

For the maintainer to decide: **by 1.0, everything the app can do works with the keyboard alone, and you can see where
the focus is.** We can reach this in our own code, and it also helps people who have no disability. Screen
reader support would wait for iced, and the README would say that there is none.

## Follow-ups

Some of these already have an issue of their own in the epic #302, and stay there: #242, #248, #87, and #246.
The new issue about accessibility, with a PR of its own, is for the rest only. The order is by how much they
help among those we can do now.

1. Answer and cancel every question from the keyboard, and close menus with Escape. Without this, someone
   without a mouse cannot quit with unsaved edits or open a file that the app asks about. All of it is #242,
   so nothing is left for the new issue.
2. Switch and close tabs from the keyboard. This is #248, with nothing left for the new issue.
3. Reach the toolbar, the dropdowns, the find options, and `Replace all` from the keyboard, with a focus
   that can be seen. This probably means widgets of our own or a change to iced's. It is for the new issue,
   except Tab between the fields of the find bar, which is in #242.
4. Say in the README what works without a mouse, and that screen readers do not. For the new issue.
5. Let the user make the text of the whole window larger. For the new issue.
6. Give text fields and dropdowns outlines of 3 to 1, and follow the system's high contrast setting, which
   are for the new issue. Following its light or dark setting is #87.
7. Give `#`, `×`, `Aa`, `W`, and `.*` an explanation that can be brought up. This is #246. The new issue only
   has to see that the keyboard can bring it up too, which #246 already mentions.

Screen reader support is not in this list, although for blind people it would help more than all of it,
since without it they cannot use the app. It is a large job that starts in iced. The next step would be
to ask on iced's issue where it stands, and to find out whether the editor could report its text through
AccessKit from outside iced. We have not checked either.
