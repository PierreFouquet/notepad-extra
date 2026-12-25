# ADR-0219: Everything we write is simple, clear and sounds human

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/writing.md, docs/reviewers/plain-language-editor.md

## Context

A large part of the docs, comments and issues is drafted by coding agents. Such text can be correct
and still be hard work to read: long, stiff, full of stock phrases, and the same in every file. The
people who read it range from someone trying the app for the first time to someone who packages it
for a Linux distribution.

## Decision

All wording is simple, clear and understandable. It sounds like a person wrote it, not like it was
generated. This covers the app itself, the docs, comments, commit messages, issues and reviews.
[`docs/writing.md`](../writing.md) says how.

## Consequences

- The plain-language editor reads every change with this in mind. No script can check it.
- A text that is right but hard to read counts as a mistake and is rewritten.
- The docs and the comments were gone over once for this. The texts in the app still have to be
  (#245), and so do the names and messages of tests (#296).
