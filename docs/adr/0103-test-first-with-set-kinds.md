# ADR-0103: Features are built test-first, with set kinds of tests

Status: accepted
Date: 2026-07-03
Issue: #25, #27
Governs: docs/testing.md, .github/pull_request_template.md, .github/ISSUE_TEMPLATE, crates/core/tests/stress.rs, crates/core/fuzz

## Context

The app was rewritten from a web view to native Rust, one feature at a time. Each part had to be
tested thoroughly before it shipped, and "tested" had to mean the same for every one of them. A
standard that nothing enforces is only a wish, so the test tools and the coverage limit were built
before the first feature.

The behaviour lives in a function that opens no window and touches no file (ADR-0004). Extreme
cases, such as a thousand tabs or a million pasted lines, can therefore be a list of messages in an
ordinary test.

## Decision

The test comes first. A change is done when CI has run, wherever they apply:

1. unit tests of the core;
2. property tests (`proptest`) where the input varies;
3. stress tests for extreme use, such as huge files, thousands of tabs or a hostile search pattern;
4. tests of the edges and the error paths, such as a cancelled dialog or a missing file;
5. fuzz targets for everything that parses or decodes;
6. for a bug, a test that fails before the fix and passes after it.

Coverage has a lower limit (ADR-0104), and the packages are installed and started (ADR-0093).

## Consequences

- Every test has to fail when the behaviour it is named after breaks. "It did not crash" is only
  enough where not crashing is the point.
- The PR template lists the kinds. If one is left out, the PR says why.
- The bug form asks for steps to reproduce because they become the test, and the feature form asks
  for the edge cases.
- Even a small fix comes with a test.
