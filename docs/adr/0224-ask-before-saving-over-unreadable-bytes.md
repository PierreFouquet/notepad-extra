# ADR-0224: The app asks before it saves over bytes it could not read

Status: accepted
Date: 2026-12-26
Issue: #214
Governs: crates/core/src/encoding.rs, crates/core/src/document.rs, crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/core/src/app/opening.rs, crates/iced/src/main.rs, crates/iced/src/questions.rs, crates/iced/src/saving.rs

## Context

Every file opens, and bytes that are not valid in its encoding are shown as `�` (ADR-0034). The tab
then holds less than the file. A save writes the `�` into the file, and the bytes are gone, even if
nothing was edited. ADR-0036 does not catch this. It looks at the characters of the text, but here
the loss happened when the file was read.

There were two other ways. The save could be refused, as in ADR-0036, but then nobody could repair
such a file here. Or the app could keep the bytes and write them back, but then it would have to know
through every edit which `�` stands for which bytes.

## Decision

The app remembers that a file held bytes it could not read, says so, and asks before the first save.
It uses the question that already exists for a file that another program has changed (ADR-0271).

## Consequences

- A save asks before these bytes are lost. The user can overwrite the file, save under another name, or
  cancel.
- `Save As` asks too if the user picks the same file, because that is a save over it. The system's
  file picker asks only whether to replace the file. Under another name, nothing is lost, and nothing
  asks. The app does not notice a second name that is not a link, for example a hard link or a folder
  that is mounted twice, and then the bytes are lost without this question.
- After the save, the file holds the same as the tab, so the next one does not ask.
- The core remembers it next to the saved text, because both change at the same moments: when a file
  is read and when it is written.
- `Reopen as…` refuses bytes that do not fit (ADR-0037). So it is the way out if only the encoding was
  wrong, and the message names it.
- Nothing shows which places are meant. The user can search for `�`.
