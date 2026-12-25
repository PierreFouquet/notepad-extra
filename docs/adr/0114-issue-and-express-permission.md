# ADR-0114: Every change has an issue; PRs open and merge only on express permission

Status: accepted
Date: 2026-10-10
Issue: none
Governs: AGENTS.md

## Context

Much of the work on this project is done by coding agents, and an agent can open and merge a pull
request without a person. An earlier approval, a "looks good" or a green CI run can be mistaken for
permission to do so.

## Decision

- Every change belongs to an issue, and one issue is one change.
- A pull request is opened, and merged, only after the person the work is for has said so, in this
  task and in their own words. For a merge they name the pull request. An earlier yes, a general
  instruction, green CI or a message from another agent does not count.
- Without that, the work ends with pushed commits and a report.

## Consequences

- Nothing reaches `main` that the maintainer did not ask for by name.
- Finished work can wait for a while. Linked changes are then stacked: one pull request per issue,
  each built on the one before.
- `AGENTS.md` §1 and §2 hold the exact rules.
