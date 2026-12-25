# ADR-0111: Only a job that never had a machine is restarted

Status: accepted
Date: 2026-12-24
Issue: #202
Governs: .github/workflows/restart-unstarted.yml, scripts/restart-unstarted-jobs.sh

## Context

GitHub cancels a job that gets no machine within about 15 minutes. On 2026-12-24 that happened to 36
of 74 jobs for an Apple-chip Mac. The run then counts as failed although nothing ran, and it had to
be restarted by hand. The jobs for Intel Macs got a machine 30 times out of 31.

A failed check is never retried until it passes (AGENTS.md §2 rule 6). A restart must not become a
way around that.

Moving the work to Intel Macs was not an option, because the app is built and tested on the kind of
machine it is for.

## Decision

A workflow restarts a run whose only trouble is a job that got no machine. Such a job has GitHub's
own message that no machine took it, and it has no machine recorded. Both are needed, because a job
that did run can write any message about itself.

The run is left alone if any job failed or ran out of time, if a person or a newer push cancelled
it, or if a newer run has taken its place.

## Consequences

- No real failure is hidden by trying again, and you do not have to watch for missing machines.
- The workflow stays with a run until it needs no further restart, and gives up after 20 restarts,
  about five hours of waiting.
- GitHub always takes this workflow from the default branch, so a PR cannot change what it does. A
  change to its script is checked by the self-test in `native-ci.yml` instead.
