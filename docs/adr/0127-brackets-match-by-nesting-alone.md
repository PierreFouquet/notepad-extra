# ADR-0127: Brackets are matched by nesting alone, even in strings and comments

Status: superseded by ADR-0290
Date: 2026-07-07
Issue: #41
Governs: crates/core/src/brackets.rs

## Context

A bracket inside a string or a comment is not part of the code around it. To leave such brackets
out, the search has to know which language the text is in and where its strings and comments are.
When bracket matching was written, the app had no highlighting yet, so nothing knew that.

## Decision

The partner of `(`, `[` or `{` is found by counting nested brackets in the plain text, whatever they
stand in.

## Consequences

- It works the same in every language and in plain text, and needs nothing but the text.
- A single bracket in a string or a comment can make the brackets around it look unmatched, or match
  the wrong one.
- The app has highlighting now, but in the shell. The core, where brackets are matched, does not
  know what is a string. Giving it that knowledge would be the way to improve this.
