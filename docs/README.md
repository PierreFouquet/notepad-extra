# The docs of this project

New here? Read [`AGENTS.md`](../AGENTS.md) first, then the spec of the area you want to change.

| Where | What it holds |
| --- | --- |
| [`AGENTS.md`](../AGENTS.md) | The rules, the speed budgets and the checks |
| [`specs/`](specs/README.md) | What the app and the project must do, one file per feature or area |
| [`adr/`](adr/README.md) | Why it is done this way and not another, one file per decision |
| [`design/app.md`](design/app.md) | How the app looks and behaves. New features use what is on this list |
| [`design/code.md`](design/code.md) | How the code is designed |
| [`reviewers/`](reviewers/README.md) | The checklists reviewers work through, one per persona |
| [`critiques/`](critiques/README.md) | What each review found, and what was done about it |
| [`blockers/`](blockers/README.md) | Tasks that got stuck, and what was tried |
| [`research/`](research/README.md) | Surveys behind a decision |
| [`writing.md`](writing.md) | How we write, from button texts to commit messages |
| [`testing.md`](testing.md) | How this project tests |
| [`native-rendering.md`](native-rendering.md) | Drawing traps in the shell |
| [`supported-systems.md`](supported-systems.md) | The oldest supported release of each system: sources, dates and what to do next |
| [`advisories.md`](advisories.md) | Known problems in dependencies that the audit ignores, each with its reason |
| [`../evals/`](../evals/README.md) | First-contact checks: can someone new do this using only what is on screen? |

An issue says why a change is wanted and tracks its progress. If an issue and a spec disagree, the
spec wins.

`scripts/planning-docs.sh --check` finds broken pointers, wrong statuses and outdated indexes.
`--write` regenerates the indexes. The rules behind all this are in
[`specs/planning-docs.md`](specs/planning-docs.md).
