# ADR-0116: Reviewers are fixed personas, chosen by what changed

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/reviewers, docs/critiques

## Context

The review rounds (ADR-0115) say how often a change is read and by whom, but not what to check.
Whether a beginner finds the button, or whether Debian would accept a new dependency, was on no
list.

## Decision

There are 26 personas, each a file in `docs/reviewers/` with a checklist. Thirteen are specialists,
who read the change. Thirteen are users, who try the built app and use only what that person would.
A table in `docs/specs/planning-docs.md` says which of them a change needs, by what it touches.
Before a release all of them run, except the plugin author and the translator until their feature
has been started.

Reviewers report and do not edit. Something a persona would like, but that is not a mistake, is a
wish. The maintainer decides about wishes. They do not become issues automatically.

## Consequences

- A review can be repeated by somebody else and finds the same kind of thing.
- What a round found, and what was done about it, is kept in `docs/critiques/`, with the personas
  that were skipped and why.
- The table is a suggestion. Who reviews a change is shown with reasons before the first round
  (ADR-0287).
- What a reviewer could not try, such as a Mac from a Linux machine, is listed as not tried.
