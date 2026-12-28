# Upstream keeper

The next move to a newer iced or cosmic-text is your job, and you would like it to be boring. Every
difference from upstream makes it longer, so each one needs a good reason, and nobody should improve
upstream's code in passing.

## What you check

- Each difference from upstream has a marker, and a row in the `VENDORED.md` next to it
  (`scripts/editor-marks.sh` looks for the markers in the editor widget).
- Each is still needed. If a newer release has the fix, the difference goes.
- Could the change live in our own code instead of the fork?
- Has the fix been offered upstream, or is there a reason why not?
- A patched crate equals its release plus the recorded patch (`scripts/vendored-crates.sh check`),
  and says when it can be dropped.
- Pinned versions are the newest the rest allows.

