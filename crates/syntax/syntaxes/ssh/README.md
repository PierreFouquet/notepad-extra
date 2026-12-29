# The languages of the SSH files

- **From:** the folder `syntax` of
  [robballou/sublimetext-sshconfig](https://github.com/robballou/sublimetext-sshconfig), commit
  `06329437990c475a896b9867ebeec86d6fef827a`.
- **Licence:** GPL-3.0, Copyright (C) 2014 Rob Ballou, (C) 2018 Michael Lyons. The text is in
  [LICENSE.md](LICENSE.md).
- **Our changes:** made by [convert.py](convert.py) on 29 December 2026, because syntect cannot read
  the files as they are:
  - A file that extends another one holds the contents of both.
  - `authorized_keys2` and `known_hosts.old` are ordinary file names. In the project they are under
    `hidden_file_extensions`, which syntect does not know. The other names there are left out.
  - What ends before white space also ends at the end of a line. In Sublime Text, the line's `\n`
    counts as white space, but our editor hands over each line without it (ADR-0063). In
    `known_hosts`, an empty line starts nothing, for the same reason, and nor does a `:` at the end of
    a `ProxyJump` line, where the port is still missing.
  - A file path is a string as well as a name, because our light theme has no colour for names.
  - In `authorized_keys`, the options after `from="…",` and `principals="…",` have their colours. The
    project's pattern takes the comma that should end the value.
  - `Compression` and `PermitUserEnvironment` in `sshd_config` take more than yes and no.
  - `(?=\S+)` is `(?=\S)`. Both fit the same places, but the first reads on to the end of the word, and
    a very long `ProxyJump` line took seconds.
  - Shell commands inside these files have the colours of Bash. The project's own small variants for
    them build on a file of Sublime Text that we do not have.

They take the place of the older versions in `two-face`, which have no licence (ADR-0286).

syntect does not know `branch` either, so an underlined heading in a `.pem` file has no colour.

## Taking a newer version

You need Python 3 with PyYAML, and the project, checked out at the new commit.

1. Run `python3 convert.py <the project's folder>` here. It writes the files again.
2. Copy `LICENSE.md`, and write the new commit and the date above.
3. Look at what has changed with `git diff`, and run the tests of `notepad-syntax`. A feature of
   Sublime Text that syntect does not know often gives no error. The colours are only missing, or
   go on in the next line. Two tests find some of this in `SAMPLES`, so add a line there for each new
   keyword, and the scope it should have.
4. If the copyright lines have changed, change them in `convert.py` and in
   `packaging/licences/syntaxes-and-themes-by-hand.txt` too.
