# Design guides from outside

Date: 2026-12-30
Issue: #672
Decision: ADR-0291

Before 1.0 we want to look at the whole interface. This survey looked for guides that help with that,
and for a tool that finds mistakes by itself. Our own list, [`design/app.md`](../design/app.md), decides
how the app looks, so each guide was read with one question: would this rule still make sense in an
app that looks nothing like the one it was written for?

What passed is in the checklist of the
[interface designer](../reviewers/interface-designer.md), in our own words. A reviewer does not have to
read the guides.

## What we took

| Check | From |
| --- | --- |
| Nothing is on the screen twice | Microsoft: remove text that is said twice. una/unslop-ui: go over the window once more and take out what nobody would miss |
| The strongest colour marks the most important thing | una/unslop-ui: one filled button for the main action, and a colour means one thing |
| A main action looks like one before you point at it | Microsoft: only secondary commands may wait for the pointer to show that they can be clicked |
| Rows and edges line up, with short labels and with long ones | no-slop-ui and una/unslop-ui |
| Things that belong together stand closer to each other than to the rest | una/unslop-ui: a small gap inside a pair, a medium one between items, a large one between groups |
| Parts keep their size when they are empty, switched off or show an error | no-slop-ui |
| At 1024 × 768 nothing is cut off, and the text has most of the height | Microsoft: lay out windows for 1024 × 768, and never cut off a label. KDE: give the content as much room as possible |
| The pictures from before and after show the same thing | no-slop-ui |

Some of their rules were on our list already: a shortcut is never the only way, a symbol has an
explanation, a button says what it does, and what floats has an outline.

## What we left out

| Guide | Left out | Why |
| --- | --- | --- |
| [Microsoft's checklist for desktop programs](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations) and its [page about toolbars](https://learn.microsoft.com/en-us/windows/win32/uxguide/cmd-toolbars) | Ribbons, wizards, property sheets, command links, toolbars made of icons, and the rules for capitals, `…` and text styles | They describe the look of Windows 7. The page itself says that it has not been updated since |
| KDE's guidelines about [showing content](https://develop.kde.org/hig/displaying_content/), [getting input](https://develop.kde.org/hig/getting_input/) and [keeping it simple](https://develop.kde.org/hig/simple_by_default/) | Their components, colours, icons and units for spacing, tabs over the whole width, hiding the tabs when there is only one, a hamburger menu | They make all KDE apps look alike. The hamburger menu would also break our first principle |
| [una/unslop-ui](https://github.com/una/unslop-ui), MIT, c8b18b5 | Everything about web pages, such as photos, logos, slogans and what is shown while a page loads | We have none of it |
| [no-slop-ui](https://github.com/LeoStehlik/no-slop-ui), MIT, 50a6a72 | Sidebars, dashboards, colour palettes, recipes for web frameworks | The same |

Our switches, such as `Wrap`, are buttons that stay filled while they are on. KDE advises against that,
because a button does not show that it can be switched on. Ours stay, because they are on our list.

[WCAG2ICT](https://www.w3.org/TR/wcag2ict-22/) says how the accessibility rules for the web apply to a
program. It is a source for #82. Nobody has gone through it for this survey.

## Tools

None of the tools we found reads Rust, so none can check our window:

- [unslop](https://github.com/avivgerz-hue/unslop), MIT, 1528b43, reads only `.tsx`, `.jsx`, `.vue`,
  `.svelte`, `.html` and `.css`. With us it would look at no file and report no mistake.
- [unslop-anything](https://github.com/erkamyaman/unslop-anything), MIT, aa2c6fc, reads only the code
  of web pages and phone apps. The Rust in its repository is the tool itself.

So reviewers look at the window themselves. #673 has an idea for tests that could do a part of it.

Some of these guides can also be installed for a coding agent. We did not do that, because they bring
their own defaults for colours, corners and spacing, which would compete with our list (ADR-0291).
