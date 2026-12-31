# ADR-0295: Short checks share the job of the core

Status: accepted
Date: 2026-12-31
Issue: #693
Governs: .github/workflows/native-ci.yml

## Context

`native-ci.yml` starts 12 jobs for every push to a pull request or to `main`. Three of them usually take
less than half a minute: the licences and dependencies, the docs, and the test of the script that
restarts jobs. Each still needs a machine, and a place among the jobs that GitHub runs for us at the same
time.

As in ADR-0294, the maintainer wants fewer jobs with the same checks.

Not taken:

- One job for these three, beside the one for the core. The list on a pull request would then still tell
  a problem with a licence from a failed test. But it is one job more, and it would install the same Rust
  a second time.
- Coverage and the fuzz targets in the same job too. They take two and four minutes, so we would wait
  longer to hear about a failed test, and fuzzing needs another Rust.

## Decision

The three become steps of the job `core`, which is then called "core, licences, and docs".

- A check that fails does not stop the others. The job is red at the end, and its page shows which steps
  failed.
- Each check is stopped after 10 minutes and then counts as failed. In 36 runs, the longest took 64
  seconds. Installing Rust has the same limit and once took three minutes. The job keeps its limit of 45
  minutes.
- The checks that do not need Rust run before it is installed, so a slow download does not hold them up.
- A new check that takes seconds, and needs no other system, becomes a step here and not a job.

## Consequences

- 9 jobs instead of 12. By the times of those runs, the job takes about a minute and a half instead of a
  minute and a quarter. The fuzz targets still take longer.
- The list of checks on a pull request only says that this job failed. To see which check it was, you
  have to open it.
- "Re-run failed jobs" repeats every check in the job.
- GitHub keeps what the job has built for later runs only if all of its checks passed. After a red one, the
  next run builds from an older state, or from nothing.
- If Rust cannot be installed, that step is red, and the checks after it run with the older Rust that the
  machine comes with. Their results do not count then, green ones included.
- The checks of the licences and of the copied code no longer have a machine of their own. They run before
  clippy and the tests, because those run code of the dependencies, which could change what the checks
  read. What earlier runs on `main`, or of the same pull request, left in the cache is still there before
  them.
- If a build hangs, the next step that builds waits for it and is stopped after 10 minutes too. If cargo
  hangs while it downloads crates, every later step that needs crates waits like that, so the job can reach
  its 45 minutes before the tests have run. It is not green then either.
- Nobody would notice a missing condition until an earlier check fails, or a missing time limit until that
  check hangs. So a test looks for both in every check of this job.
- If the job ever takes longer than the fuzz targets, it is time to split it again.
