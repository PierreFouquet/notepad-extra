# ADR-0294: Package tests share a machine where they can

Status: accepted
Date: 2026-12-30
Issue: #688
Governs: .github/workflows/packaging.yml, packaging/smoke-matrix.sh, packaging/smoke-all-linux.sh, packaging/smoke-windows.ps1, AGENTS.md

## Context

Since ADR-0183 and ADR-0184, every supported release and every desktop is a job of its own. With the
builds, that makes 54 jobs for each push to a pull request or to `main`. 38 of them test the Linux
packages. They run in containers and take one or two minutes each, so they do not need a machine each.
GitHub runs only 20 or 40 of our jobs at the same time, depending on the plan, and so one run holds up
the next.

The maintainer wants fewer jobs with the same tests: "What runs shouldn't change, just reducing how many
workflow runs should."

Not taken:

- Six jobs, one for each system and chip, that build and test. A package would then be tested on the
  machine that built it. On Linux that is Ubuntu 22.04, with an older Podman than the one that runs
  Silverblue, Kinoite and Bazzite today. A Mac can only test its own version of macOS.
- One test after the other on each machine. Going by the times of three runs, the Linux tests for x86_64
  would take about 42 minutes.
- Some of the tests only on `main`. We would find a problem after merging it.

## Decision

This replaces one part of ADR-0183: on Linux and Windows, a test is no longer a job.
`packaging/smoke-matrix.sh` still takes the list of tests from `packaging/support-floors.toml`.

- **Linux:** all tests for one chip run in one job, the desktops too, and three of them at the same time.
  Silverblue, Kinoite and Bazzite are large, so no two of these run at once. On GitHub's machine, an
  image is deleted when no other test needs it.
- **Windows:** all tests on one version of Windows run in one job, one after the other, because each
  installs the app on the machine itself. Each starts without anything that the one before left, even if
  that one failed.
- **macOS:** each test stays a job, because it needs a machine with its version of macOS.
- **Builds:** they stay jobs of their own, on the machines they have today.
- **The metainfo and the menu entry** are checked in the job that lists the releases. The packages are
  tested even if that check fails.

A test that fails does not stop the others. The job is red at the end, and its page has a table with the
result of every test.

A test keeps the time limit that it had as a job, with the download of its image: 75 minutes for a Linux
system, 30 for a desktop and 45 for Windows. When it runs out, only that test is stopped, and it counts as
failed. The Linux jobs may take three hours, because all tests of a distribution wait when its server is
dead.

A job with several tests may be started again under the rule of ADR-0281 only if every test that failed in
it failed because of a server outside.

## Consequences

- 16 jobs instead of 54. A new Linux release adds a test but no job, and a new macOS still adds a job.
- "Re-run failed jobs" repeats every test on that machine, not only the one that failed.
- The result for Linux comes later. In the first four runs, the job took 14 to 20 minutes for x86_64 and 7
  to 8 for Arm. If Debian's server is dead, it can take two and a half hours.
- Three tests slow each other down, and the app has 8 seconds to show its window. If tests fail only
  because the machine is busy, two run at the same time instead. That needs no new decision. A failed test
  prints the load of the machine.
- A test that got lost would leave the job green. So the script that runs the tests has a self-test: every
  test on the list has a result, and one failure makes the job red.
- The wait for a Mac stays as it is.
