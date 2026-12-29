# Critiques

One file per review round: `<date>-<issue>-<round>.md`, for example `2026-12-28-157-full-1.md`. The
round is `full-1`, `full-2`, or `chunk-` and the part it looked at.

Each file says:

- which commit was reviewed, and against what
- which personas ran, and which ones from the table were skipped, each with the reason, and what the
  person who was asked changed in that list (ADR-0287)
- each finding, and what was done: fixed in which commit, filed as which issue, or why it stands
- the wishes, for the maintainer to decide

The PR links to these files instead of repeating them.
