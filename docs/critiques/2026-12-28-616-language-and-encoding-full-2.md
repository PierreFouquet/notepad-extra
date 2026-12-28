# Second full review of the language and the encoding in their own file

- **Issue:** #616
- **Reviewed:** `fdf48202` against `528cc6cb`, also in place of the reviews by part
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Data guardian,
  Security, New contributor
- **Not tried:** the tests of the shell, clippy, the fuzz check and the coverage

No findings. The fixes of the first review are right, and the code only moves.

One gap is older than the change: no test of the core notices if picking an encoding forgets the chosen
language. It is noted in #632.
