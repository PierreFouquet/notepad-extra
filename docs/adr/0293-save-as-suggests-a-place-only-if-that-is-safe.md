# ADR-0293: `Save As` suggests a place only if that is quick and safe

Status: accepted
Date: 2026-12-30
Issue: #295
Governs: crates/iced/src/saving.rs, crates/core/src/app/saving.rs

## Context

`Save As` starts in the folder of the file, with its name filled in. Three things can go wrong with that:

- The app has to look at the folder first. Without a desktop portal the dialog is a program that is started
  in that folder, and if the folder is gone or may not be opened, no dialog appears. On a drive that no
  longer answers, this look never ends. But then the dialog is the way to save the text elsewhere.
- Without a portal, a file that is picked in a folder whose name is not valid UTF-8 gets lost on the way
  back to the app.
- If another program has changed the file, or parts of it could not be read, `Save` asks before it
  overwrites the file. `Save As…` is the recommended answer, because it keeps both versions. With the old
  name filled in, Enter would pick the very file that should be kept.

## Decision

The look at the folder has one second. If it takes longer, or if the folder is gone, may not be opened or
has a name that is not valid UTF-8, the dialog opens without the folder. If `Save` would ask before it
overwrites the file, the name stays empty, unless the file is missing.

## Consequences

- The dialog comes after one second at the latest, even if the drive hangs. What is typed in that second
  still goes into the text (#337).
- A slow drive that has to wake up can take longer than a second. Then the dialog starts elsewhere.
- For each look at a drive that hangs, one thread stays until the drive answers, as in ADR-0045.
- With a portal, a folder that is not UTF-8 would work, and is left out all the same. The app does not know
  which of the two dialogs will come.
- With the name empty, the user has to type it. Whoever wants the old file can pick it in the list, and then
  the system asks before it replaces it.
- `Save` also asks if the file is missing. Then there is nothing to overwrite, so the name is filled in.
  After `Keep mine` the app does not take note that the file is gone (ADR-0250), so there it stays empty.
- The app goes by what it knows. It may not have heard of a change on a network drive (ADR-0045). Then the
  name is filled in, and only the system asks. `Save` looks at the file once more before it writes
  (ADR-0271), and after it has asked, the name stays empty here too.
