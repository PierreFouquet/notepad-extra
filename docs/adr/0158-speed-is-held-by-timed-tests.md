# ADR-0158: Speed is held by ordinary tests with a wide time limit

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/tests/stress.rs, AGENTS.md

## Context

A change that makes the app slow again breaks no ordinary test: the results are the same, only
later. #126 was such a case, a word count of the whole document after every key press and every
movement of the pointer. But a test that measures time can fail on a slow or busy CI machine
although nothing is wrong. `criterion`, a crate for benchmarks, had been suggested in #25. It is not
used.

## Decision

Each promise about speed gets a test that does the work many times on a very large text and fails
above a limit. The limit is far above what the work takes and far below what the slow way would
take. Where no fixed number does that on every machine, the limit is a multiple of something timed
in the same test.

## Consequences

- Such a test notices when the kind of work changes, for instance a scan of the document that is
  back. It does not notice something getting 20 % slower.
- Only the work in question may be inside the measured part. Anything else hides the difference.
- The comment on each test gives the measured times, so that the limit can be judged.
- A cached value needs a second test, which compares it with a fresh count after random changes.
