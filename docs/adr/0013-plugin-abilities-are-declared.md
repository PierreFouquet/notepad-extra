# ADR-0013: A plugin gets only the abilities its plugin.toml declares

Status: accepted
Date: 2026-07-08
Issue: #6
Governs: .github/pull_request_template.md

## Context

A plugin is code from somebody else that runs while a user types. #6 asked that plugins cannot hide
keyloggers or other harmful code. A user should be able to see what a plugin wants to do before it
runs.

## Decision

Each plugin comes with a `plugin.toml` that names it and lists the abilities it needs, such as
changing the text. The app reads this file without starting the script. When the script starts, only
the functions for those abilities are given to it. The others do not exist for the script.

## Consequences

- The list of plugins can be shown without running any of them.
- A script that calls something it did not declare fails, and does no harm.
- A plugin sent to this repository must ask for as little as it can. The pull request template has
  the questions for it, with one about the network, which no plugin may use (ADR-0001).
- Not built yet. #6 tracks it.
