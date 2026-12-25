# Close review of the decisions

- **Issues:** #157, #206
- **Reviewed:** all of `docs/adr/` at `c5e3f43`, 218 decisions, by a reviewer who had not seen the
  earlier rounds
- **Ran:** Architect, Plain-language editor, Simplifier
- **Skipped:** the others, which look at the app, its tests or its packages

The reviewer checked the main claim of about 185 decisions against the code, a script, a workflow or
an issue, and only read the rest. Nothing about a real Mac or Windows PC could be tried, and no
timing was measured again.

## Findings

Fixed in `1e69421`, and the last three rows in the commit that adds this file.

| How bad | Finding | What was done |
| --- | --- | --- |
| major | ADR-0196 settled the question about `audit.yml` that ADR-0109 leaves open | It says that the question is open |
| major | ADR-0159 said that the app adds nothing to the menu bar of a Mac | The library that opens the window adds Hide and Quit. Corrected, with #217 |
| major | ADR-0122 blamed the blinking caret for the slow word count. Three others repeated a part of it | Corrected: the count ran after every key press, scroll step and pointer movement |
| major | ADR-0043 said that "Keep in editor" settles the matter for a deleted file too | Corrected, with #278 |
| major | ADR-0044 described a case that cannot happen | Deleted |
| major | ADR-0045 left out that a program that keeps writing in one folder holds back every report | Seen in the running app. #286, and the decision says so |
| minor | ADR-0042 and ADR-0130 promised more than saving on closing or quitting does | Corrected, with #207 and #211 |
| minor | ADR-0095 contradicted itself about the tests that hold back a release | Corrected |
| minor | ADR-0129, ADR-0166 and ADR-0047 left out ways to move the caret or lose an error | Added, with #240 |
| minor | ADR-0161 called a menu that is cut off "accepted", while #230 is open about it | Corrected |
| minor | ADR-0122 had a wrong size, ADR-0084 named too many facts that come from the manifest, ADR-0090 missed its first issue | Corrected |
| minor | Five decisions named too many or too few files under `Governs` | Corrected |
| minor | Stiff wording that repeats from file to file, such as "somebody who", "of its own" and "to be decided" | About 180 sentences rewritten. `docs/writing.md` and ADR-0219 now say how we write |
| minor | Three decisions did not name the open bugs that break them | #212, #220, #227 and #273 are named |
| minor | ADR-0035 allows two guesses that the rule before them never leaves to a guess | It says so |
| none | Eight decisions about the process are accepted, but #157 does not mention them | They stand. The maintainer accepted the planning spec and both design lists, which hold them; the commit "docs: accept the planning spec and the design lists (#157)" records it |

## Wishes

None are left. The reviewer's two wishes are the last two minor rows.
