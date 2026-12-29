# ADR-0250: "Keep mine" holds until the text is saved or loaded again

Status: accepted
Date: 2026-12-26
Issue: #329, #404
Governs: crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/core/src/app/outside_changes.rs, crates/core/src/document.rs, crates/iced/src/main.rs, crates/iced/src/outside_changes.rs

## Context

"Keep mine" used to accept the file as it was at that moment. Two things went wrong with that:

- Each later change was announced again. For a log that another program writes to all the time, the bar
  was back after two seconds, and there was no way to get rid of it (#329).
- The document did not count as unsaved if nothing had been typed. Its tab closed without a question,
  and the text was gone, because the file has another one (#404).

## Decision

After "Keep mine", nothing more about that file is announced until the document is saved or its file is
loaded again. Until then the document counts as unsaved, and a save asks before it overwrites the file.

## Consequences

- The answer is given once, however often the file changes.
- A save asks although the user has already chosen their own text. The file can have changed since, and
  nothing else says so any more.
- If the file is deleted after "Keep mine", the app does not say so. The text is not lost by that,
  because the document counts as unsaved.
- If the file gets back the content that was loaded, the answer has no point any more. The document is
  as it was before the change, and the next one is announced.
- This is a third reason to count as unsaved, beside the comparison with the saved text (ADR-0019) and
  a missing file (ADR-0133).
