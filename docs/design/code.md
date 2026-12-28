# How the code is designed

Status: accepted
Issue: #157

The standard is John Ousterhout's *A Philosophy of Software Design*. This file says in our own words
what we take from it, and where we differ. It covers everything in the repository: the app, the tests,
the scripts and the workflows.

Its main idea is that the enemy is complexity: whatever makes the code hard to understand or to
change. It shows in three ways. A small change needs edits in many places. A reader has to know a lot
before changing anything. Or it is not even clear what they would have to know.

If something in the code breaks this list, open an issue for it, unless one already covers it
(ADR-0121).

## Rules

1. **Leave the design a little better.** Working code is not enough. Each change is made the way the
   code would look if it had been planned from the start.
2. **Deep modules.** A module does much and asks for little. A simple interface matters more than a
   simple inside. Splitting code into many small pieces is not a goal, and length alone is no reason to
   split.
3. **Hide decisions.** A format, a limit or a workaround is known in one place. If two modules must
   change together, one of them knows too much.
4. **Build pieces somewhat general.** The interface fits more than today's caller, without features
   nobody uses. What serves one case only stays out of the general code.
5. **Each layer adds something.** A function that only hands its arguments to a similar one is removed,
   or one of the two is.
6. **Keep the hard part inside.** If something is difficult, the module deals with it, so that its
   callers do not have to. Do not add a setting where a good default would do.
7. **Together or apart.** Pieces that share knowledge, or are only ever used together, belong together.
   Pieces that can be understood alone belong apart. Each part of the window, and each group of commands
   in the core, has a file of its own with its tests, and what several of them use is in a shared file,
   however short it is (ADR-0280).
8. **Design errors out.** The best error is one that cannot happen, because the operation has a
   sensible meaning in that case too. The rest are handled in as few places as possible.
9. **Design it twice.** Every larger interface is sketched in two really different ways before one is
   chosen. The ADR names the other one.
10. **Names are precise.** A name says what the thing is and is used for nothing else. If no good name
    comes to mind, the design is unclear.
11. **Be consistent.** The same thing is done the same way everywhere. A better way is adopted
    everywhere or not at all.
12. **Make it obvious.** If a reviewer has to ask, the code changes, not the reviewer.
13. **Simple and fast.** Write the code that does the whole job and is simplest to use and to read,
    which is not always the shortest. It does no needless work, such as a second pass over the text,
    or a copy or a new string that nobody needs. If a faster way is harder to read, show with numbers
    that it is worth it (AGENTS.md §4 "Measuring", ADR-0220).

## Comments

This is where we differ. Ousterhout wants the reasons for a design in comments. Here they are in ADRs,
and the comment points there.

- A comment on a public item says what the caller can rely on: what it does, what it returns, what can
  go wrong. It does not describe the inside.
- A comment inside says what the code cannot say itself, or warns what breaks if this line is changed.
- A comment that repeats the code is deleted.

## Warning signs

A reviewer who sees one of these asks for a change, or reports it.

| Sign | What it looks like |
| --- | --- |
| Shallow module | The interface is about as complicated as what it hides |
| Leaked knowledge | The same decision shows up in several modules |
| Split by order of steps | Read, change and write are three modules that all know the format |
| Shows too much | Callers must know rare features to use the common one, or only tests use it |
| Pass-through | A function does nothing but call another with the same arguments |
| Repetition | The same lines, or nearly the same, appear again |
| Special case in general code | A shared module knows about one of its callers |
| Joined functions | One cannot be understood without reading the other |
| Comment repeats code | Its words are the words of the line below |
| Comment gives away the inside | The comment for callers explains how it works |
| Vague name | `data`, `handle`, `process` |
| Hard to name or describe | You cannot say in one short sentence what it does |
| Not obvious | A quick first guess about what it does is wrong |

## Limits

- An accepted ADR or a rule in AGENTS.md comes first, such as the speed budgets in §4 or the split
  between core and shell. Following it is not a breach.
- Code taken over from others (`vendor/`, and the parts of `text_editor.rs` that come from iced) stays
  as close to its source as possible. The rules apply to our changes in it.
- A breach is fixed under its own issue, not in passing.
