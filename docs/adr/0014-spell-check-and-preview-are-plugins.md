# ADR-0014: Spell check and Markdown preview are plugins, not core features

Status: accepted
Date: 2026-07-04
Issue: #57, #58, #6
Governs: none

## Context

Checking spelling and previewing Markdown both bring crates of their own, and spell check also
brings dictionaries. #57 and #58 ask for them without making the app itself any bigger than a plain
editor.

## Decision

Both are built as official plugins (ADR-0010) that come with the app. The app itself stays a small
editor for text and code.

## Consequences

- They wait until plugins exist (#6).
- Dictionaries are part of the plugin, and the preview does not load pictures from the network
  (ADR-0001).
- The app has no web view (ADR-0209), so the preview has to draw Markdown with the app's own
  toolkit.
- Not built yet. #57 and #58 track them.
