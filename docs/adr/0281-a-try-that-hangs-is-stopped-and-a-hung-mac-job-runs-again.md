# ADR-0281: A try that hangs is stopped, and a job that froze on a Mac may run again

Status: accepted
Date: 2026-12-28
Issue: #559, #617
Governs: packaging/try-again.sh, packaging/apt-install.sh, packaging/smoke-common.sh, packaging/smoke-linux.sh, packaging/smoke-desktop.sh, .github/workflows/native-ci.yml, .github/workflows/packaging.yml, AGENTS.md

## Context

A failed test is never tried again until it passes; that is a rule of this project. But the checks
need servers and machines that nobody here controls.

Servers are sometimes broken for a moment or in the middle of an update, so ADR-0240 allowed three
tries for the download of a system's image and for the install in a package test. It did not cover a
server that stops answering. In one run `apt-get update` on the runner waited for an Ubuntu server
until the job's time limit of 45 minutes, and the other installs on runners had a single try.

GitHub's machines can freeze too. Jobs on `macos-26-intel` stop responding now and then, whatever
step they are in: no time limit inside the machine fires, the job ends minutes after its own limit,
and its log is lost. Another project counted 7 of 435 jobs, and none of 1,350 on `macos-26` or 2,446
on `macos-15-intel` (issue 15596 of actions/runner-images, open since 25 December 2026). It happened
to us on 28 December: the clippy step, which takes under a minute in most runs, was still running
when the job ended after 55 minutes with a limit of 45.

## Decision

This replaces ADR-0240.

Every download of a system's image, and every install from the servers of a Linux system, goes
through `packaging/try-again.sh`. It has up to three tries, and a try that runs into its time limit is
stopped and counts as failed.

| What | Pauses | Limit of a try |
| --- | --- | --- |
| image of a package check (`linux-smoke`) | 15 s, 1 min | 20 min |
| image of a desktop check | 15 s, 1 min | 5 min |
| index and download of the runner's packages | 15 s, 1 min | 20 min |
| install in a container of a package test | 1 min, 4 min | 20 min |
| install in a container with a desktop | 1 min, 4 min | 5 min |

The maintainer decided on 28 December 2026 that the limit also covers the downloads and installs for
the other Linux systems ("Yes"), set the two long limits ("Perhaps 20 mins would work better?"), and
agreed to 20 minutes for the image of a package check.

The longest healthy ones seen were 3 minutes for the index and 32 and a half for the download on a
runner when Ubuntu's mirror was slow, 5 minutes and 9 seconds for the image of Silverblue and under 3
minutes for most others, 7 and a half for an install in a container and at least 3 and a half for a
desktop.

One healthy download on a runner took 32 minutes and 26 seconds, longer than a try. It still ends
well: the try is stopped at 20 minutes and the next one goes on where it was, so the whole fits into
the job's limit.

On a runner, `packaging/apt-install.sh` fetches the index and downloads in one try, and then installs
from what was downloaded. They are one try because `apt-get update` ends with 0 when it cannot reach
a server. The install asks no server and is never stopped, so dpkg is not either, and a next try
keeps what is downloaded already. In a container the limit is inside it, because stopping
`docker exec` leaves its command running, and apt first finishes what a stopped try left. Every try
fetches the index of the distribution again.

The test itself, which starts the app and looks for its window, is never tried again.

A job may be started again without asking the maintainer, once for a run, in two cases:

- A package check still fails after these tries, only because a server outside failed.
- A job on a Mac froze: its time limit stopped it, the step it was in takes a small part of that time
  in other runs, and GitHub has no log of the job. It ends some minutes after its limit.

The PR says so. AGENTS.md §2 rule 6 has the conditions.

## Consequences

- A package that cannot be installed still fails, with the reason, but at least five minutes later.
  An image that cannot be downloaded fails at least 75 seconds later.
- A server that never answers turns a check red only after more than an hour: about 62 minutes for
  apt on a runner, 66 for an install in a container. That is later than the 45 minutes of #559. What
  we gain is that a server which comes back within that time no longer makes the run red. So the jobs
  that install with apt on a runner or in a container may run for 70 or 75 minutes.
- A package check tries two formats one after the other. If the distribution's server is dead, both
  hang, and the job's limit cuts the second one. The log of the first is there.
- A download on a runner that takes longer than a try is stopped and goes on where it was. In a
  container of Debian or Ubuntu it starts again, because their images delete all downloaded packages
  at each `apt-get update`.
- A package manager other than apt that is stopped while it installs may leave work half done in the
  container. The next try may then fail.
- zypper and dnf have to be told to fetch the index, because they would otherwise keep the one they
  have.
- A test of ours that hangs is not covered: GitHub keeps the log of such a job, so it stays red.
- Whoever starts a job once more has to read its log first, or see that there is none.
  `restart-unstarted.yml` cannot do that, so it still leaves a run alone in which something failed or
  ran too long (ADR-0111).
- When GitHub has repaired the fault of `macos-26-intel`, the second case can go.
- On your own machine, `docker run` downloads an image that is missing, in one try.
