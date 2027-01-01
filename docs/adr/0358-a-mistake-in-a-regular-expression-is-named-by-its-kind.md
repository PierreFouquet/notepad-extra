# ADR-0358: A mistake in a regular expression is named by its kind

Status: proposed
Date: 2027-01-01
Issue: #241
Governs: crates/core/src/find.rs, crates/core/Cargo.toml

## Context

The app says itself what is wrong with a regular expression. The `regex` crate only gives a finished
text of several lines, about the pattern with our group around it. We could read that text, or ask
`regex-syntax`, the parser inside `regex`, which gives the kind of mistake as a value.

## Decision

When a pattern does not compile, the core parses what the user typed once more with `regex-syntax`
and picks our sentence by the kind of mistake. `regex-syntax` becomes a direct dependency of the core.
Whether a pattern compiles is still decided by `regex` alone.

## Consequences

The sentences do not break when `regex` words its text differently. The crate is built already, so no
new code comes into the app, but its version has to stay the one that `regex` uses. A kind we have no
sentence for gets a general one.
