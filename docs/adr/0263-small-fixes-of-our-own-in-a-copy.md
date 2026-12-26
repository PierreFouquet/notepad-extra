# ADR-0263: A patched crate may carry small fixes of our own

Status: accepted
Date: 2026-12-26
Issue: #469, #321
Governs: vendor, scripts/vendored-crates.sh, Cargo.toml

## Context

A copy of a crate could only get fixes that its authors have made themselves (ADR-0098). cosmic-text
freezes the app in two places that its authors have not fixed. A paste of 50,000 lines took about 13
seconds, because every line is put in by itself (#469). A double-click in a long line of flag emoji took
seconds as well, because the words are counted from the wrong end (#321).

Both can only be cured inside cosmic-text, with a few lines each. Without a fix there, the app would have
to rebuild the whole text of the editor after a large paste. That takes seconds too, and the view jumps.

## Decision

A copy under `vendor/` may also carry a fix of our own. It has to be small, it has to cure a bug that hits
this app, and it is prepared so that it can be offered to the authors of the crate.

`vendor/cosmic-text` gets the fixes for #469 and #321, beside the commit that ADR-0099 names.

## Consequences

- Our fixes are kept like those of the authors: marked in the code, in `notepad-extra.patch` and
  explained in `VENDORED.md`, which also says where the fix was offered.
- The tests for them are in our own crates, because our checks do not run over `vendor/`.
- If the authors solve it in another way, their fix takes the place of ours.
- The copy can only go once a release has all the fixes, not just the one of ADR-0099.
- A new feature, or a change that is only nicer, does not belong in a copy.
