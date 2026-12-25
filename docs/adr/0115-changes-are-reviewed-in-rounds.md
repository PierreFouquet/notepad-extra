# ADR-0115: Every change is reviewed in rounds before its PR

Status: accepted
Date: 2026-10-25
Issue: #164
Governs: AGENTS.md

## Context

A single review finds part of the problems, and the fixes it leads to can bring new ones. A reviewer
who has first read the author's explanation tends to see what the author saw. And nobody who reads a
large change as a whole checks every line of it.

## Decision

Before its pull request, a change goes through these rounds. Findings are fixed between them.

1. Two full reviews, one after the other. The second also catches what the first one's fixes broke.
2. Up to four reviews of one part each, such as the code, the tests or the texts, close enough to
   check every line. A small change has fewer parts.

Every reviewer had no part in writing the change, and starts from the change itself, not from what
the author says about it.

A small mistake found outside the change is corrected in the same pull request, as a commit of its
own under its own issue and its own row in a spec (ADR-0208). A pull request of its own would cost
more than a few lines are worth. A larger one becomes an issue, and so does every breach of a design
list (ADR-0121).

## Consequences

- A change takes longer to reach its pull request, and arrives there with fewer problems.
- The pull request points to what each round found and what was done about it.
- Who the reviewers are is ADR-0116.
