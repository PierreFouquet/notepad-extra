# ADR-0052: Preferences are written one at a time, and atomically

Status: accepted
Date: 2026-07-11
Issue: #96
Governs: crates/iced/src/prefs_file.rs, crates/core/src/io.rs

## Context

Every change of a setting writes the whole preferences file in the background. While Ctrl and + are
held down, several of these writes ran at once, and nothing said which would end last. An older
state could win. Also, a crash in the middle of a write left half a file, which loads as the
defaults (ADR-0050), so all settings were lost.

## Decision

Only one write runs at a time. Changes that arrive meanwhile are not queued: only the newest state
is kept and written next. Each write goes to a temporary file beside the real one, which then takes
its place in one step.

## Consequences

- The file always ends up with the last state, and a burst of changes costs few writes.
- After a crash the file holds either the old settings or the new ones, never half.
- The end of a write has to be reported even when it failed or there was nowhere to write to.
  Otherwise the waiting state would never be written.
