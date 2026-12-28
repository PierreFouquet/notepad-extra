# ADR-0281: A try that hangs is stopped, and a job that froze on a Mac may run again

Status: accepted
Date: 2026-12-28
Issue: #559, #617
Governs: packaging/try-again.sh, packaging/apt-install.sh, packaging/smoke-linux.sh, packaging/smoke-desktop.sh, .github/workflows/native-ci.yml, .github/workflows/packaging.yml, AGENTS.md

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

Every command that asks a server for an image or a package goes through `packaging/try-again.sh`. It
has up to three tries, and a try that runs into its time limit is stopped and counts as failed.

| What | Pauses | Limit of a try |
| --- | --- | --- |
| download of a system's image | 15 s, 1 min | 5 min |
| `apt-get update` on a runner | 15 s, 1 min | 5 min |
| download of the runner's packages | 15 s, 1 min | 10 min |
| install in a container of a package test | 1 min, 4 min | 10 min |
| install in a container with a desktop | 1 min, 4 min | 5 min |

The limits are well above what healthy runs have needed: 3 minutes for the index and 9 minutes for
the packages on a runner when Ubuntu's mirror was slow, under 3 minutes for an image, about 7
minutes for an install in a container and 2 minutes for a desktop.

On a runner, `packaging/apt-install.sh` asks the server in two steps, the index and the download, and
then installs from what was downloaded. Only the first two are stopped and tried again, so dpkg is
never stopped, and a next try keeps what is downloaded already. The script runs as root, so that the
limit can stop apt-get. In a container the limit is inside it, because stopping `docker exec` leaves
its command running, and apt installs start with `dpkg --configure -a`. Every try fetches the index
of the distribution again.

The test itself, which starts the app and looks for its window, is never tried again.

A job may be started again without asking the maintainer, once for a run, in two cases:

- A package check still fails after these tries, only because a server outside failed.
- A job on a Mac froze: its time limit stopped it, the step it was in takes a small part of that time
  in other runs, and GitHub has no log of the job. It ends some minutes after its limit.

The PR says so. AGENTS.md §2 rule 6 has the conditions.

## Consequences

- A package that cannot be installed still fails, with the reason, but at least five minutes later.
  An image that cannot be downloaded fails at least 75 seconds later.
- A server that never answers makes a check fail in about half an hour or less, with a log that says
  which command was stopped. If two commands of one job hang for two tries each, the job's own limit
  can still come first.
- A download slower than any seen so far is stopped once or twice and goes on where it was.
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
