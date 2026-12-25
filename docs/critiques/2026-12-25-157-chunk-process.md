# Close review of the process docs and the docs check

- **Issue:** #157
- **Reviewed:** `AGENTS.md`, the READMEs, the seven specs about the project, both design lists, the 26
  personas, the PR template and `scripts/planning-docs.sh` at `c5e3f43`
- **Ran:** New contributor, Release engineer, Distro maintainer, Tester, Plain-language editor
- **Skipped:** the others, which look at the app or its code

The reviewer took checks out of the script one by one to see whether its self-test notices. All 374
links in our Markdown files lead somewhere. No rule was lost in the move.

## Findings

The script is fixed in `71ff799`, the docs in `94bec99`.

| How bad | Finding | What was done |
| --- | --- | --- |
| major | A file in the root whose name starts with a dash turned the check of decision numbers off, and it still said that all was well | Fixed, and any other error of the search is reported now |
| major | The check did not notice when `accent` or `danger` was missing from the design list, because each is a colour and also a style | Colours and styles are compared separately |
| minor | Files with an umlaut or a quote in their name were skipped | Fixed |
| minor | The self-test still passed with nine checks taken out, and empty files passed too | Tests added for five of them, and empty files are reported. The four that are left are small filters |
| minor | `AGENTS.md` said that the check compares sizes | It says who compares them |
| minor | The release steps in the README left out the review by all personas and the new version number when a system is dropped | Added |
| minor | Nobody was told to change `proposed` to `accepted`, and someone with a fork had no first step | Added |
| minor | The design lists asked for one issue per breach, against ADR-0121 | Corrected |
| minor | The colour table was wrong about dropdowns, and three places write white directly | Corrected. The white is part of #238 now |
| minor | An accepted ADR could "never be rewritten", not even for better wording | What it decides stays, its wording may change |
| minor | The security checklist forgot the preferences file | Corrected |
| minor | The PR template described plugins as if they existed | It points to the decisions |
| minor | Nothing led to `docs/writing.md` | `AGENTS.md` and four other files link to it |
| minor | All 26 personas opened in the same way | Each has its own introduction |
| none | A contributor who works alone has nobody to review the change | Not decided here. It is a question for the maintainer |

## Wishes

For the maintainer to decide:

- `docs/design/app.md` could also list the space inside cards and bars, and the round pill.
- The self-test could cover the last four filters.
