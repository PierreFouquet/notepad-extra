# ADR-0336: A pipe or command keeps its text while the large-file question waits

Status: accepted
Date: 2027-01-01
Issue: #366
Governs: crates/iced/src/questions.rs, crates/iced/src/large_file.rs

## Context

A file from a command, such as `notepad-extra <(seq 1 60000)`, can be read only once. The app reads it to
count the lines, and then asks before it opens a large text (ADR-0298). Since #210 it drops the text while
it asks and reads the file again after the answer. For a file on the disk that is right, because the file
may have changed. For a pipe the second read fails, so `Open anyway` cannot open the text.

Three ways were possible:

- Open such a text without asking. This changes ADR-0298, which asks before every large file.
- Keep the text while the question waits, only for a pipe or a command. This keeps the question.
- Leave it as it is, and let the user save the output to a file first.

## Decision

For a text that is not a normal file, the app keeps the text it has read while the question waits. If the
answer is `Open anyway`, it opens that text, and it does not read the pipe again. If the answer is no, the
text is dropped. Every normal file is read again after the answer, as before.

## Consequences

- The question is still asked, as ADR-0298 says. Only the second read is left out, for pipes and commands.
- The text stays in memory for as long as the question is open, only for such a text.
- This is a second path through the code for the answer, so it needs its own tests.
- Opening without asking was not chosen, because it would change ADR-0298 for every large file.
- Leaving it as it is was not chosen, because the app then refuses a text that it has already read.
