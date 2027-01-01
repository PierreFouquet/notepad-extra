# ADR-0357: A folder named `data` beside the app makes it portable

Status: accepted
Date: 2027-01-01
Issue: #24
Governs: crates/iced/src/prefs_file.rs

## Context

The settings can be kept on a USB stick with the app. The app needs a sign to do that. It could be a
marker file with the data in a folder next to it, an option on the command line, or the folder
itself.

## Decision

The folder `data` beside the app is the sign and the place. Beside the app is next to the `.AppImage`
file, next to the `.app` on a Mac, and otherwise next to the program. The app never makes the folder,
and never falls back to the user's settings folder while it is there.

## Consequences

- Making or removing one folder turns it on or off, without a setting.
- A folder `data` that happens to be beside the app, such as in a folder of downloads, turns it on
  too.
- A Mac runs a downloaded app that was never moved from a hidden copy. Then the folder is not found,
  and the app uses the user's settings folder.
- What the system records by itself, such as the recent folders of its file picker, stays on the
  computer.
