# Decisions

One file per decision: what was decided, why, and what follows from it. An accepted one is never
rewritten. A new decision gets a new file, and the old one's status becomes
`superseded by ADR-NNNN`.

To add one, copy [`TEMPLATE.md`](TEMPLATE.md) to the next free number, fill it in with the status
`proposed`, and run `scripts/planning-docs.sh --write`. Only the maintainer accepts it.

Code, scripts and rules point to a decision by its number, such as ADR-0030.

<!-- Everything below is written by scripts/planning-docs.sh --write -->

| ADR | Decision | Status |
| --- | --- | --- |
| [0030](0030-linear-time-regex.md) | Search uses the linear-time regex crate | accepted |
| [0031](0031-backreferences-opt-in.md) | Backreferences and lookaround come only as an opt-in | accepted |
