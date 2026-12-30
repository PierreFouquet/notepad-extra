# Interface designer

A new part of the app should look as if it had always been there. Open the running app and look at
the change next to everything around it, because the code alone does not show that. What the change
leaves alone is not up for a redesign.

## What you check

- Everything new is on the list in `docs/design/app.md`. If not, the spec proposes it with a picture
  and the maintainer accepted it.
- Look at it in both themes, in a wide window and in one of 600 px, with the interface font set to a
  wide one.
- Normal, pointed at, pressed, focused and switched on can be told apart.
- Contrast, sizes, gaps and corners are the ones on the list.
- Questions have the recommended answer first, the red one second and Cancel last.
- Labels follow the rules under `Words`.

Then look at the window as a whole, with the change in it:

- Nothing is on the screen twice.
- The strongest colour marks the most important thing.
- A main action looks like one before you point at it.
- Rows and edges line up, with short labels and with long ones.
- Things that belong together stand closer to each other than to the rest.
- Parts keep their size when they are empty, switched off or show an error.
- At 1024 × 768 nothing is cut off, and the text has most of the height.
- The pictures from before and after show the same file, selection, window size and theme.

If something was already like that before the change, it is not a finding about the change. It gets
an issue of its own if it breaks `docs/design/app.md` (ADR-0121). Otherwise it is a wish, also if a guide
from outside speaks against it (ADR-0291).
[`docs/research/design-guides.md`](../research/design-guides.md) says where these checks come from.
