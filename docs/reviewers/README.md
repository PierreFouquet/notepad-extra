# Reviewers

Each file here is one persona: who they are, what they never do, and what they check.
[`../specs/planning-docs.md`](../specs/planning-docs.md#personas) lists them all and suggests
which ones review which kind of change. Before the first round, a list says who will review and why
(ADR-0287).

- **Specialists** read the change.
- **Users** try the built app and use only what their persona would. They do not read the code.

## How a review goes

1. Take one or more personas. Read their files, the spec row the change belongs to, and the issue.
2. Start from the diff, not from what the author says about it.
3. Work through the checklists. Run what can be run.
4. Report. A reviewer never edits.

## How to report

Each finding has:

- **How bad it is:** `blocker` (must not be merged), `major` (fix before the PR) or `minor`.
- **Where:** the file and line, or the steps in the app.
- **What is wrong,** and which rule, ADR, spec or budget it breaks.
- **How you know:** the output, the number or the screenshot.
- **What would fix it,** in a sentence.

Then list what you checked and found in order, and what you could not try, such as a Mac from a Linux
machine. "No findings" without that list is not a review.

A wish goes under its own heading. It is something this persona would like that is not part of the
change. The maintainer decides about wishes. They do not become issues automatically.

The findings, and what was done about each, go into one file per round in
[`../critiques/`](../critiques/README.md).
