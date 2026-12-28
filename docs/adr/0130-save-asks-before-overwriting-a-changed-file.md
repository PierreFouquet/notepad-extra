# ADR-0130: Save asks before it overwrites a file that was changed outside the app

Status: superseded by ADR-0271
Date: 2026-07-19
Issue: #51
Governs: crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/iced/src/main.rs

## Context

If a file was changed by another program since it was loaded, a save would destroy that change
without a word. The app watches the files that are open (ADR-0043), so it usually knows about the
change before the user saves. The core could also have the file looked at again right before each
save.

## Decision

Save asks first if the watch has reported that the file changed or is gone. It goes by that report
and does not look at the file again. Save As never asks this, because the system's own dialog has
already asked about overwriting, and the report is about the old file and not the new one.

## Consequences

- The user can overwrite, save under another name, or cancel. Nothing is written until they answer.
  The same holds for a save that closes a tab or quits the app.
- The check needs no access to the disk, so it stays in the core and is tested there (ADR-0004).
- A change is overwritten without a question if the save comes before the watch has reported it
  (#211).
