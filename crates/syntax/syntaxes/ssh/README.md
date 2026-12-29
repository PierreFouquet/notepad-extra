# The languages of the SSH files

- **From:** the folder `syntax` of
  [robballou/sublimetext-sshconfig](https://github.com/robballou/sublimetext-sshconfig), commit
  `06329437990c475a896b9867ebeec86d6fef827a`.
- **Licence:** GPL-3.0, Copyright (C) 2014 Rob Ballou, (C) 2018 Michael Lyons. The text is in
  [LICENSE.md](LICENSE.md).
- **The project's own files:** the eight that ours are made from are in [original/](original/), unchanged.
  Read those: ours have no comments, and their long patterns are on one line. A change of ours goes into
  `convert.py`.
- **Our changes:** made by [convert.py](convert.py) on 29 December 2026, because syntect cannot read
  the files as they are:
  - A file that extends another one holds the contents of both.
  - `authorized_keys2` and `known_hosts.old` are ordinary file names. In the project they are under
    `hidden_file_extensions`, which syntect does not know. The other names there are left out.
  - What ends before white space also ends at the end of a line. In Sublime Text, the line's `\n`
    counts as white space, but our editor hands over each line without it (ADR-0063). For the same
    reason, an empty line in `known_hosts` starts nothing. In `ssh_config`, a `:` at the end of a
    `ProxyJump` line starts nothing either, as long as the port is missing.
  - A file path is a string as well as a name, because our light theme has no colour for names.
  - In `authorized_keys`, the options after `from="…",` and `principals="…",` have their colours. The
    project's pattern takes the comma that should end the value.
  - In `authorized_keys`, the port in `permitopen="host:22"` is looked for only up to the closing `"`.
  - Behind a setting that takes yes or no, nothing is marked as a mistake. The project marks comments
    there, and values that are fine, such as `Compression delayed`.
  - `(?=\S+)` is `(?=\S)`. Both fit the same places, but the first reads on to the end of the word, and
    a very long `ProxyJump` line took seconds.
  - Shell commands inside these files have the colours of Bash. The project's own small variants for
    them build on a file of Sublime Text that we do not have.

They take the place of the older versions in `two-face`, which have no licence (ADR-0286).

syntect does not know `branch` either, so an underlined heading in a `.pem` file has no colour.

## Taking a newer version

You need Python 3 with PyYAML.

1. Copy the eight files from the project's folder `syntax` into `original/`, and its `LICENSE.md` here.
2. Run `python3 convert.py` here. It writes our files again.
3. Look at what has changed with `git diff`, and run the tests of `notepad-syntax`. A feature of
   Sublime Text that syntect does not know often gives no error. The colours are only missing, or
   go on in the next line. Two tests find some of this in `SAMPLES` in
   `crates/syntax/tests/language_set.rs`, so add a line there for each new keyword, and the scope it
   should have.
4. Write the new commit above and in `THIRD-PARTY.md`, and the new date above and in
   `packaging/licences/syntaxes-and-themes-by-hand.txt`.
5. If the copyright lines have changed, change them in `convert.py` and in those three files too.
6. Run `LICENSE_AUDIT_ONLINE=1 bash scripts/license-audit.sh --write`.
