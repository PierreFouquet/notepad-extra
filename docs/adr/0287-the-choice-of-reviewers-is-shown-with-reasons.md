# ADR-0287: Which personas review a change is shown with reasons before the first round

Status: accepted
Date: 2026-12-29
Issue: #660
Governs: AGENTS.md, docs/specs/planning-docs.md, docs/critiques

## Context

A table says which personas a change needs, by what it touches (ADR-0116). It cannot know how much of
an area a change touches, so personas may be left out if the critique says why. But the critique is
written after the round. The maintainer learned only then who had reviewed a change and who had not,
and the critique gave no reason for the personas that did run.

The table could also be followed to the letter, with nobody left out. Then a change to a licence text
would be tried by three users who cannot find anything in it.

## Decision

The table is a suggestion. Before the first round there is a list of the personas that will run, and
of the ones from the table that will not. Each has a reason, and it says what in this change that
persona can find or why there is nothing for them. What the persona does in general is no reason.

A coding agent shows this list to the person it works for and waits for the answer. That person can
add or take out any persona. The agent asks in the same message which model the reviewers should use.
People who arrange the reviews themselves decide on their own.

The answer holds for all rounds of the change. If a fix touches something new, the agent shows what it
would add and asks again.

The critique has the list with its reasons, and says what the person changed in it.

Before a release all personas run, as ADR-0116 says, so there is nothing to choose.

## Consequences

- Leaving somebody out can be corrected before the review and not only after it.
- The work waits for one more answer. When it is clear early what a change will touch, the question
  can go along with the one about the spec row.
- If nobody ever changes the list, showing it without waiting for an answer would be enough.
