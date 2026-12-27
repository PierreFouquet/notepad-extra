# ADR-0271: A save looks at the file right before it writes

Status: accepted
Date: 2026-12-27
Issue: #211, #385, #521
Governs: crates/core/src/app.rs, crates/core/src/document.rs, crates/core/src/io.rs, crates/iced/src/main.rs

## Context

A save must not destroy what another program has put in the file without a word. Until now (ADR-0130) it
asked only if the watch had reported a change. But the watch needs a third of a second for that, and two
seconds in a busy folder (ADR-0045). Of some changes it hears nothing at all, for example if a folder
further up is renamed (#385) or a drive is taken away while another program uses it (#521). `Save` then
wrote over the other text, or made a second copy of the file in the old place.

## Decision

Right before each save, the app looks at the time and the size of the file once more. If they are not those
that the tab knows, the file is read. If its content is another one too, or if the file is gone, nothing is
written, and the app asks, as it does for a change that the watch has reported.

The tab knows the file as it was loaded or saved last. Two answers of the user change that:

- After `Keep in editor` the tab knows that the file is gone.
- `Overwrite` is about the file as it was when the question came up. If it has changed again since then, the
  app asks again.

`Save As` asks nothing and does not look, because the system's own dialog has already asked about
overwriting.

## Consequences

- The user can overwrite, save under another name, or cancel. Nothing is written until they answer. The same
  holds for a save that closes a tab or quits the app.
- The app's own saves are no reason to ask. A save that has waited for another one (ADR-0249) knows what that
  one has written.
- Some drives round the time of a file, or change it when the file is closed. There the next save reads the
  file once, finds its own text and writes. So does a save to a file that was only touched.
- `Effect::WriteFile` says which file is expected, and the thread that writes compares. What it finds goes to
  the core as if the watch had reported it. So there is one question and one place that decides, and the
  core still needs no access to the disk (ADR-0004).
- The look takes about 0.01 ms, too little to see in the time of a save. The window does not wait for it. A
  drive that no longer answers holds up the look instead of the write.
- A moment is left between the look and the write. Where a new file is swapped in (ADR-0236), the look comes
  when that is complete, so it is about 0.1 ms. Where the text goes into the old file, it is as short until
  the file is emptied. What another program writes there while the save is running is still lost.
- The look sees only what the drive says. A change that keeps the size within one step of the clock is not
  noticed (#505), nor is one right after a save of the app (#500). By the manual, Linux can remember the time
  and the size of a file on a network drive for up to a minute, so what another computer has just changed
  there can still be lost (#523).
- The user cannot overwrite a file that another program changes faster than they can answer, such as a log
  that grows all the time. The question comes back each time. `Save As…` and `Cancel` still work. Without the
  look after `Overwrite` the first answer would do, but a change that the user was never asked about would
  be lost.
- If a save has failed and left only a part of the text in the file, the next one asks, as if another program
  had done that.
- If the tab was closed with `Don’t Save` during its save, or has gone to another file, there is no question
  that could be asked. The file is left alone then, and a message says so. In that case the text that the
  user has saved before is not written, against ADR-0249.
- If two tabs have one file under different names (#465), the second one asks about what the first one has
  saved, although the app does not know that it is one file. That does not help if both save at the same time.
- A pipe or a device is written without a look, because a look could not be followed by a read. That would
  take the text away from another program, or wait for ever.
