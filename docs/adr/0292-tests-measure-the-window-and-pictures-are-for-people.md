# ADR-0292: Tests measure the window, and pictures of it are only for people

Status: accepted
Date: 2026-12-30
Issue: #673
Governs: crates/iced/src/look.rs, docs/testing.md, docs/design/app.md

## Context

The tests of the interface find a button by its text and press it (ADR-0108). They do not notice when a
label is cut off or a gap has a new size. A person has to look at that, in every state, width and theme,
and bringing about each state by hand takes long. So it is rarely done in full.

The Simulator that these tests use also knows where each text is and how large it is. That is the same on
every system, as long as the app draws in the font that it brings. A picture is not the same everywhere,
which is why ADR-0108 compares none.

## Decision

Tests measure the window. They build it in different states, widths and with short and long names, and
check that the label of each button has the room it needs and that edges line up. It has enough room if
it is as large as on its own. Asking only whether it is inside the window is not enough: a button that is
squeezed cuts off its own label.

Another test compares the text sizes, gaps and paddings in the code with the ones in
`docs/design/app.md`.

What breaks the list today is named in the test with the number of its issue. The test also fails when
such a breach is gone and still named there.

Pictures are made only when somebody asks for them, with `WRITE_PICTURES=<folder>`. They are for the
eyes of a reviewer. No test compares them, as ADR-0108 says, and they are not committed.

## Consequences

- A label that is cut off in one of the states that the test builds is noticed before a review.
- A new state of the window has to be added to the list of states, or nobody measures it.
- A test cannot say whether something looks good. Reviewers still open the app.
- A fix of an old breach has to take it off the list in the test.
- A text that may break into rows, such as a question, an error or a very long file name, has to stay
  inside the window with all its rows. That a name takes nine rows in the list of further tabs is
  something a person sees.
- Dropdowns are not measured, because the Simulator does not say where they are. Neither is the space
  between two parts. `docs/testing.md` has an example that no test notices.
- The pictures come from the Simulator. The frame of the window and the fonts of the computer are not in
  them.
