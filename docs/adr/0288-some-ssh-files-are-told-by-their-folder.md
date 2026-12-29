# ADR-0288: Some SSH files are told by the folder they are in

Status: accepted
Date: 2026-12-29
Issue: #661
Governs: crates/syntax/src/lib.rs, crates/iced/src/opening.rs

## Context

A file's language comes from its name alone (ADR-0064). That is not enough for the settings of SSH. The
file that most people edit is `~/.ssh/config`, and many other programs have a file called `config` too,
such as Git. The files in `/etc/ssh/sshd_config.d` end in `.conf`, and that extension belongs to `nginx`
in our list, so they get the wrong colours.

The app could look at the text instead. But then telling the language would need the text of the file,
which ADR-0064 decided against, and settings for SSH have no first line that gives them away.

## Decision

For three kinds of file the name of the folder counts as well, and it is looked at first:

| Folder | File | Language |
| --- | --- | --- |
| `.ssh` | `config` | `SSH Config` |
| `ssh_config.d` | `*.conf` | `SSH Config` |
| `sshd_config.d` | `*.conf` | `SSHD Config` |

Only the folder that the file is in counts, not the ones above it, and upper and lower case are the same.
For all other files ADR-0064 holds as before.

A file can be named on the command line without its folder, as in `notepad-extra config`. The app adds
the current folder to such a name before it opens the file, so this works there as well.

## Consequences

- Detection still needs only a path, and works for a file that does not exist yet.
- A copy of `~/.ssh/config` in another folder is plain text. The user can pick its language (ADR-0065).
- If the name on the command line has `../` right in front of the file, such as `../config`, the app does
  not know on Linux and macOS which folder that is, and the file goes by its name alone. The same happens
  if the current folder is a link to one with another name, because the system gives the app the other
  name. To know better, the app would have to ask the disk for the real path, which can take long on a
  network drive (#424).
- Another program whose files can only be told by their folder needs a decision of its own. If there are
  more than a handful, a more general rule would be better.
