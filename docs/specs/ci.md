# CI

Status: accepted
Issue: #157, #27, #45, #98, #129, #133, #142, #149, #177, #202, #203, #445, #301, #274, #273, #270, #275, #576, #559, #617

What GitHub checks automatically, and when. The [spec for tests](tests.md) says what the tests
cover.

## Contract

### What runs when

| Workflow | Runs on | Does |
| --- | --- | --- |
| `native-ci.yml` | every PR, every push to `main`, by hand | Tests and checks the code, the dependencies and the docs |
| `packaging.yml` | every PR, every push to `main`, by hand | Builds each package, installs it and opens it |
| `audit.yml` | every PR, every push to `main`, by hand | Looks for known vulnerabilities in the dependencies (ADR-0196) |
| `audit-weekly.yml` | Mondays, by hand | Does the same |
| `os-floors.yml` | Mondays, by hand | Looks for supported systems that need attention (ADR-0083) |
| `release.yml` | a published release, by hand | Builds the packages and uploads them |
| `restart-unstarted.yml` | the end of a run of the test, package or release workflow that did not pass | Restarts it if a job never had a machine (ADR-0111) |

### Every workflow

- A workflow that runs on PRs has no `schedule` (ADR-0109).
- In the workflows that run on PRs, a newer push to a PR cancels the older runs for that PR. Their
  other runs, on `main` or started by hand, are never cancelled by another (ADR-0244).
- Rust is the newest stable release (ADR-0206). Only the fuzz job uses nightly.
- The builds, lints and tests of `native-ci.yml` use the committed lockfiles and fail if one is out
  of date (ADR-0197).
- A check may read the repository and nothing else. Writing needs a right that the job names
  (ADR-0207).
- Every job has a time limit.
- An install with apt on a runner has three tries for what needs a server, each with a time limit
  (ADR-0281).

### The checks on every PR

`native-ci.yml` and `audit.yml` fail when one of these does not hold:

- The code is formatted, the fuzz targets too, and clippy gives no warnings.
- All tests pass on Linux, Windows and macOS, on both chips of each (ADR-0110).
- On Linux the built app opens its window, on X11 and on Wayland (ADR-0093).
- Coverage reaches its limits, even with a single random case (ADR-0104, ADR-0105).
- Every fuzz target builds and runs for 15 seconds without a finding (ADR-0198).
- No crate compiles C code with `cc` on Linux, Windows or macOS (ADR-0002).
- No dependency is copyleft-only, whatever system it is for (ADR-0097, ADR-0265).
- The licence list and the dependency lists for distributions match `Cargo.lock` (ADR-0205).
- Each crate under `vendor/` is its release plus the recorded patch (ADR-0098).
- No dependency has a known vulnerability, except the ones listed with a reason (ADR-0100). Crates
  under `vendor/` are checked as the release they came from.
- The self-tests of `restart-unstarted-jobs.sh`, `no-c-code.sh`, `license-audit.sh` and
  `packaging-deps.sh` pass, and `scripts/planning-docs.sh` finds no problem.
- `license-audit.sh` and `packaging-deps.sh` stop if `Cargo.lock` is out of date.

The checks of the core, the licences and dependencies, the docs, and the restart script share the job "core,
licences, and docs". One that fails, or is stopped after 10 minutes, does not stop the others, and the job is
red at the end. There is one exception: if cargo hangs in a build or a download, the later steps that need it
wait too (ADR-0295).

### The weekly look at the supported systems

- A review date or an end of support is reported from 13 days before it, and for as long as it
  stands in the file (ADR-0201).
- A supported system that endoflife.date calls ended, or ending earlier than we recorded, is
  reported, and so is a tested release that has ended or a supported one that is not tested
  (ADR-0200).
- The findings are in one open issue, which the workflow opens, updates and closes (ADR-0202).
- A run fails unless it found nothing and every lookup was answered.
- The exit status shows whether something was found, whether the check itself is broken and whether
  an answer is missing, even if more than one is true.

### Restarting

- A run is restarted only if every job in it passed, was skipped or never had a machine, and at
  least one never had one (ADR-0111).
- A run is left alone if a job failed or ran too long, if a person or a newer push cancelled it, or
  if a newer run has taken its place. If its PR has a newer commit, no job starts to look at it,
  except for a PR from a fork.
- The workflow gives up on a run after 20 restarts, or when GitHub does not answer for ten minutes.
- If a package check still fails only because a server outside failed, or a job froze on a Mac, no
  workflow starts it again. AGENTS.md §2 rule 6 says when it may be started again by hand
  (ADR-0281).

## Out of scope

- How the packages are built and tested, and how a release is published. The specs for packages and
  releases say that.
- Which systems are supported. The spec for supported systems says that.
- When a PR may be opened or merged: AGENTS.md §2.
- Opening PRs that update dependencies.

## Acceptance

- The checks on every PR: `.github/workflows/native-ci.yml`, `.github/workflows/audit.yml`.
- A short check that fails or hangs does not stop the others:
  `a_short_check_that_fails_or_hangs_does_not_stop_the_others`.
- Coverage: `scripts/coverage.sh`.
- Licences and lists: `scripts/license-audit.sh --check`, `scripts/packaging-deps.sh --check`, and
  their `--self-test`.
- C code: `scripts/no-c-code.sh`, and its `--self-test`.
- Patched crates: `scripts/vendored-crates.sh check`, `scripts/vendored-crates.sh audit`.
- The markers in the editor widget: `scripts/editor-marks.sh`, and its `--self-test`.
- Supported systems: `scripts/os-floors.sh --self-test`. The file agrees with its copies:
  `declared_os_floors_match_the_support_floors_file`.
- Restarting: `scripts/restart-unstarted-jobs.sh --self-test`. It also compares the condition of the
  job in `restart-unstarted.yml` with the expected text.
- No test: a job is started again only when AGENTS.md allows it. If one was, the PR says so.
- A try that hangs is stopped, and no workflow asks a server with apt by itself:
  `packaging/try-again.sh --self-test`.
- The same build machines and time limits in `release.yml` and `packaging.yml`, and no job of theirs
  on `macos-latest` or `windows-latest`: `both_workflows_build_on_the_same_machines`.
- No schedule on PRs: `a_workflow_that_runs_on_pull_requests_has_no_schedule`.
- Docs: `scripts/planning-docs.sh --self-test`, `scripts/planning-docs.sh --check`.
- What GitHub does with the triggers, the rights, the cancelling of older runs and the tracking issue
  has no test. A run shows it.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #445 | A newer push to a PR also cancels the older runs of `native-ci.yml` and `audit.yml`, not only those of `packaging.yml` | accepted |
| #446 | `restart-unstarted.yml` starts no job for a run whose PR has a newer commit | accepted |
| #301 | `audit.yml` loses its weekly run. A workflow of its own does the same check, with the same steps, every Monday and by hand (ADR-0109) | accepted |
| #274 | The format of the fuzz crate is checked too, and `license-audit.sh` and `packaging-deps.sh` stop when `Cargo.lock` is out of date | accepted |
| #273 | CI fails if a crate in the build compiles C code, on Linux, Windows or macOS (ADR-0002) | accepted |
| #270 | The test of the supported systems reads only what has an effect in the workflows, not the wording of their comments | accepted |
| #275 | A test compares the build machines and time limits of all three systems in `release.yml` and `packaging.yml`, not only the Linux machines | accepted |
| #576 | A run in which a job got no machine is also restarted if GitHub's list of runs lacks it. That no longer counts as a newer run | accepted |
| #559 | An `apt-get update` or download on a runner that gets no answer is stopped after a few minutes and tried again, up to three times. The same day the maintainer set the two long limits, for the download on a runner and the install in a container, to 20 minutes ("Perhaps 20 mins would work better?") | accepted |
| #617 | A job that froze on a Mac may be started again without asking, once for a run, and the PR says so | accepted |
| #296 | The names of the jobs and steps, and the reason that `restart-unstarted-jobs.sh` gives for leaving a run as it is, say in plain words what happens. The jobs do the same as before. No test: only GitHub shows the names | accepted |
| #693 | The same checks of `native-ci.yml` take 9 jobs instead of 12. The checks of the licences and dependencies, of the docs, and of the restart script join the job of the core, which is then called "core, licences, and docs". When a check in it fails, the others still run, and the job is red at the end. Each is stopped after 10 minutes. `AGENTS.md` and `vendor/cosmic-text/VENDORED.md` name the job where they now say "the licence job" (ADR-0295) | accepted |
