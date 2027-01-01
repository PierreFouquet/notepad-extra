# ADR-0335: Files in `config.d` inside `.ssh` are told by the folder above, too

Status: accepted
Date: 2027-01-01
Issue: #669
Governs: crates/syntax/src/lib.rs

## Context

ADR-0288 decided that only the folder a file is in counts for the language of SSH files. Its consequences
say that another program with files that only their folder can tell needs a decision of its own.

OpenSSH reads the files in `~/.ssh/config.d/` as part of `~/.ssh/config`. Their names are free, such as
`work`, with or without `.conf`. The folder is called `config.d` by many other programs too, so that name
alone is not enough. Looking at the folder above it, `.ssh`, is enough to be sure.

## Decision

A file whose folder is called `config.d`, and whose folder above is called `.ssh`, opens as `SSH Config`,
whatever its name is. Upper and lower case are the same. This is the one case where a folder above the
file's own folder counts. Every other file goes by ADR-0288 and ADR-0064 as before.

## Consequences

- The rule looks at two folders of the path, so it has the same limits as ADR-0288: a name on the command
  line with `../` in front, or a folder that is a link, can point to another folder than the one the user
  means (see ADR-0288).
- Another program with a `config.d` folder inside a folder other than `.ssh` keeps its own language.
- Any other folder that only its name can tell needs its own decision. If there are more than a handful,
  a more general rule should be made instead.
