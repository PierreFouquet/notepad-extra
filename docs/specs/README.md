# Specs

One file per feature or area. It says what the app or the project must do, and it is kept up to date
for as long as the feature exists.

Every change needs an accepted row in the `Changes` table of the spec it touches before its code is
written. If the behaviour changes, the change also edits the contract. A new area starts from
[`TEMPLATE.md`](TEMPLATE.md). Only the maintainer accepts a spec or a row.

<!-- Everything below is written by scripts/planning-docs.sh --write -->

| Spec | Status | Issue |
| --- | --- | --- |
| [Planning and decision docs](planning-docs.md) | accepted | #157, #206 |
