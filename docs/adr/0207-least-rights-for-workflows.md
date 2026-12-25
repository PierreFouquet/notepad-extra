# ADR-0207: A workflow gets only the rights it needs

Status: accepted
Date: 2026-12-24
Issue: #190, #202
Governs: .github/workflows

## Context

The checks run actions, tools and system images that come from elsewhere, and they write nothing to
GitHub. Their access token could still change the contents of the repository, its packages and its
runs.

## Decision

Every workflow that only checks something may read the repository and nothing else. A job that has
to write gets that one right by name: the floor check's issue job may write issues, and the restart
workflow may write runs.

## Consequences

- A tool that turns out to be hostile cannot change the repository from a check.
- A new job that writes something fails until its right is written into the workflow.
- The restart workflow has a token that can start and stop runs. GitHub always takes that file from
  the default branch, so a PR cannot change what is done with the token.
