# ADR-0291: A design guide from outside can raise a question, but our own list decides

Status: accepted
Date: 2026-12-30
Issue: #672
Governs: docs/design/app.md, docs/reviewers/interface-designer.md

## Context

Microsoft, KDE and others publish good lists of what makes an interface easy to use. Before 1.0 we want
to look at our own with their help. But each guide also describes a look of its own. Microsoft's explains
ribbons and wizards, KDE's its own components and spacing. Some of it even breaks our rules. KDE lets
less important actions be reachable only through a hamburger menu, and with us nothing may be reachable
only through a hidden one.

A reviewer who holds the app against such a guide word for word would report all of that.

Not taken:

- To follow the guide of the system that the app runs on. The app would then look different on each one,
  and we would have to design it three times.
- To put one of the guides for coding agents into the repository as it is. It brings its own defaults for
  colours, corners and spacing, which would stand next to those on our list.
- A finished tool that checks the design. The ones we found read web pages and apps for phones, and none
  reads Rust.

## Decision

`docs/design/app.md` says how the app looks and behaves. A guide from outside does not change that. It
may raise a question, and the maintainer decides whether the list changes.

We take a rule from a guide if it would still make sense in an app that looks nothing like the one the
guide was written for. "Say nothing twice" does, and "group commands in a ribbon" does not. What we take
is written into our own checklists, in our own words.

`docs/research/design-guides.md` names each guide, what we took and what we left out.

## Consequences

- A reviewer who finds a breach of an outside guide, but neither of `app.md` nor of our checklists,
  reports it as a wish.
- A reviewer needs to read only our checklists.
- The guides go on changing, and our copy of the ideas does not. The date on the page says how old it is.
- Shortcuts, words and places still follow Windows Notepad and Notepad++, because `app.md` itself says so.
