# The languages of the SSH files

- **From:** the folder `syntax` of
  [robballou/sublimetext-sshconfig](https://github.com/robballou/sublimetext-sshconfig), commit
  `06329437990c475a896b9867ebeec86d6fef827a`.
- **Licence:** GPL-3.0, Copyright (C) 2014 Rob Ballou, (C) 2018 Michael Lyons. The text is in
  [LICENSE.md](LICENSE.md).
- **The project's own files:** those that ours are made from are in [original/](original/), unchanged.
  Read those: ours have no comments, and their long patterns are on one line. A change of ours goes into
  `convert.py`.
- **Our changes:** made by [convert.py](convert.py) on 29 December 2026, because syntect cannot read
  the files as they are:
  - A file that extends another one holds the contents of both.
  - The names under `hidden_file_extensions`, such as `id_rsa` and `.crt`, are ordinary file names,
    because syntect does not know that key. Only `syntax_test_crypto`, for the project's own tests, is
    left out.
  - We add some names that OpenSSH gives to keys and that the project lacks, such as `id_ecdsa` (#661).
    They come from `pathnames.h` in OpenSSH 10.7. Those with `_rk` are put together in `ssh-keygen.c`,
    and `ssh_host_dsa_key` is from older versions, such as 10.0.
  - What ends before white space also ends at the end of a line. In Sublime Text, the line's `\n`
    counts as white space, but our editor hands over each line without it (ADR-0063). For the same
    reason, an empty line in `known_hosts` starts nothing.
  - A line that is not finished changes no colours after it. In our editor, a quote or a bracket that is
    not closed yet would often colour the lines below, too. In Sublime Text we saw that only in
    `authorized_keys` and in the `Match` lines of `sshd_config`.
  - A file path is a string as well as a name, because our light theme has no colour for names.
  - In `authorized_keys`, the options after `from="…",` and `principals="…",` have their colours. The
    project's pattern takes the comma that should end the value.
  - In `authorized_keys`, the port in `permitopen="host:22"` is looked for only up to the closing `"`.
  - Behind a setting that takes yes or no, nothing is marked as a mistake. The project marks comments
    there, and values that are fine, such as `Compression delayed`.
  - In `ProxyJump`, no host starts at a `:` or a `"`, and looking for one does not read on to the end of
    the word. A very long line took seconds.
  - In a `.pem` file, any line such as `-----END … -----` ends the key. The project asks for the same kind
    as in the first line, and with that, syntect took seconds for a file of 10,000 lines.
  - Shell commands inside these files have the colours of Bash. The project's own shell languages, in
    `original/embed/`, build on a file of Sublime Text that we do not have. We take from them which
    tokens a command can hold, such as `%h`, so these have their colours.

They take the place of the older versions in `two-face`, which have no licence (ADR-0286).

syntect does not know `branch` either, so an underlined heading in a `.pem` file has no colour.

We have offered three of these fixes to the project: the options in `authorized_keys`
([#49](https://github.com/robballou/sublimetext-sshconfig/pull/49)), the settings that take yes or no
([#50](https://github.com/robballou/sublimetext-sshconfig/pull/50)), and the quote in a `Match` line
([#51](https://github.com/robballou/sublimetext-sshconfig/pull/51)). When we take a version that has
one of them, see whether `convert.py` still needs its own.

## Taking a newer version

You need Python 3 with PyYAML.

1. Put the files of the project's folder `syntax`, with `embed`, into `original/`, and its `LICENSE.md` here.
2. In `MORE_NAMES` in `convert.py`, add names of keys that are new in OpenSSH, and take out those that the
   project has by now. Then run `python3 convert.py` here. It writes our files again.
3. Look at what has changed with `git diff`, and run the tests of `notepad-syntax`. A feature of
   Sublime Text that syntect does not know often gives no error. The colours are only missing, or
   go on in the next line. Two tests find some of this in `SAMPLES` in
   `crates/syntax/tests/language_set.rs`, so add a line there for each new keyword, and the scope it
   should have.
4. Write the new commit above and in `THIRD-PARTY.md`, and the new date above and in
   `packaging/licences/syntaxes-and-themes-by-hand.txt`.
5. If the copyright lines have changed, change them in `convert.py` and in those three files too.
6. Run `LICENSE_AUDIT_ONLINE=1 bash scripts/license-audit.sh --write`.
