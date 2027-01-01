#!/usr/bin/env python3
"""Converts the languages of sublimetext-sshconfig into files that syntect can read (ADR-0285).

It reads the files in `original/` and writes ours next to itself. README.md says when to run it.
Needs PyYAML.
"""

import re
from pathlib import Path

import yaml

LANGUAGES = [
    "Authorized Keys",
    "Known Hosts",
    "PEM",
    "Public Key",
    "SSH Common",
    "SSH Config",
    "SSH Crypto",
    "SSHD Config",
]

# Names that `ssh-keygen` gives to keys, too, and that the project does not list. Those with `_rk`
# are for keys that `ssh-keygen -K` reads from a security key.
MORE_NAMES = {
    "PEM": [
        "id_ecdsa",
        "id_ecdsa_sk",
        "id_ecdsa_sk_rk",
        "id_ecdsa384_sk",
        "id_ecdsa384_sk_rk",
        "id_ed25519_sk",
        "id_ed25519_sk_rk",
        "id_mldsa44_ed25519",
        "id_mldsa87_p384",
        "ssh_host_dsa_key",
        "ssh_host_mldsa44_ed25519_key",
        "ssh_host_mldsa87_p384_key",
        # Keys and requests of certificates, which are plain PEM text too (#669).
        "key",
        "csr",
    ]
}

# The last line of a key in a `.pem` file. The project's pattern repeats words of the first line, and
# syntect makes such a pattern again for each line of the key. A long file took seconds.
KEY_END = r"^\1END \2\3"
FIXED_KEY_END = r"^-{4}[ -]END .*[ -]-{4}"

# The start of a line in `known_hosts`. In an empty line, syntect would not end what starts
# there, and it would go on in the next line. So the line has to hold something.
HOST_START = r"^((@)(?:revoked|cert-authority))?"
FIXED_HOST_START = r"^(?=.)((@)(?:revoked|cert-authority))?"

# The start of a host in `ProxyJump`. It also fits a `"`, and a `:` without a port after it, but a
# host ends there. As the last letter of a line, that would go on in the next one. And it reads on
# to the end of the word, again for each part of it.
JUMP_HOST = r"(?=\S+)"
JUMP_HOST_END = {"match": r'(?=[\s,:"])', "pop": "1"}
FIXED_JUMP_HOST = r'(?=[^\s,:"])'

# What closes a quote, a command in quotes, and the brackets and the host in `[host]:22`. If it is
# missing, as while somebody types, the text would go on in the next line.
CLOSING = [
    '"',
    r'(?<!\\)\"(?=\s*(?:#.*)?)',
    r"(\])(?:(:)({{zero_to_65535}}))?",
    r"(?=,|\])",
]

# The scope of a file path. The light theme has no colour for names, so a path is a string as well.
PATH = "meta.path.ssh.common entity.name.ssh.common"
COLOURED_PATH = "meta.path.ssh.common string.unquoted.ssh.common entity.name.ssh.common"

# In `from="a,b",no-pty`, this takes the `,` at which the value of `from` should end, and the
# options after it would have no colours.
COMMAS = {"include": "punctuation-comma-sequence"}

# Behind a setting that the project knows as yes or no only, this marks all else as a mistake. But
# some take more, such as `Compression delayed`, and a comment may follow: `X11Forwarding no # why`.
MISTAKE = {"match": r'[^"\s]+', "scope": "invalid.illegal.sshd_config"}

# The host before the port in `permitopen="host:22"`. If a `:` and a number come later in the line,
# as in `me@home:2`, the project's pattern reads on to there, over the `"` and the key.
HOST_BEFORE_PORT = r'(?:([^"]*)(:))?'
FIXED_HOST_BEFORE_PORT = r'(?:([^",\s]*)(:))?'

HEADER = """\
%YAML 1.2
---
# Made by convert.py from `{name}.sublime-syntax` of
# https://github.com/robballou/sublimetext-sshconfig. README.md says what was changed.
# Copyright (C) 2014 Rob Ballou, (C) 2018 Michael Lyons. Licence: GPL-3.0, see LICENSE.md.
"""


ORIGINAL = Path(__file__).parent / "original"


class Loader(yaml.SafeLoader):
    """Reads everything but `true` and `false` as text, also `yes`, `off` and numbers."""

    yaml_implicit_resolvers = {}


Loader.add_implicit_resolver("tag:yaml.org,2002:bool", re.compile("^(true|false)$"), ["t", "f"])


class Dumper(yaml.SafeDumper):
    def ignore_aliases(self, data):
        return True


def read(file):
    # PyYAML refuses `%YAML 1.2`.
    return yaml.load(file.read_text(encoding="utf-8").replace("%YAML 1.2\n", "", 1), Loader)


def load_shells(folder):
    """The scope of each of the project's shell languages, and the patterns for its tokens.

    They extend a file of Sublime Text that we do not have. All they add are tokens, such as `%h`.
    """
    shells = {}
    for file in folder.glob("*.sublime-syntax"):
        shell = read(file)
        tokens = shell["variables"]["ssh_config_character_escapes"]
        shells[shell["scope"]] = [
            {"match": "%%", "scope": "constant.character.escape.ssh"},
            {"match": tokens, "scope": "constant.other.placeholder.ssh"},
        ]
    return shells


def load(folder, file):
    """A language together with all that it extends."""
    language = read(folder / file)
    base = language.pop("extends", None)
    if base is None:
        return language
    base = load(folder, base)
    contexts = base["contexts"]
    for name, patterns in language["contexts"].items():
        if "meta_prepend" in patterns[0]:
            patterns = patterns[1:] + contexts[name]
        elif "meta_append" in patterns[0]:
            patterns = contexts[name] + patterns[1:]
        contexts[name] = patterns
    variables = base.get("variables", {}) | language.get("variables", {})
    return language | {"variables": variables, "contexts": contexts}


SHELLS = load_shells(ORIGINAL / "embed")


def convert(value):
    """The patterns of `value`, changed so that syntect reads them as they are meant."""
    if isinstance(value, list):
        return [convert(item) for item in value if item != MISTAKE]
    if not isinstance(value, dict):
        return value
    converted = {}
    for key, item in value.items():
        if key in ("captures", "escape_captures"):
            # A number that is text here makes syntect skip the scope without an error.
            converted[key] = {int(group): scope for group, scope in item.items()}
        elif key in ("match", "escape"):
            if item in CLOSING and (key == "escape" or "pop" in value):
                item += "|$"
            if item == HOST_START:
                item = FIXED_HOST_START
            elif item == JUMP_HOST and JUMP_HOST_END in value["push"]:
                item = FIXED_JUMP_HOST
            elif item == KEY_END:
                item = FIXED_KEY_END
            item = item.replace(HOST_BEFORE_PORT, FIXED_HOST_BEFORE_PORT)
            converted[key] = end_with_the_line(item)
        elif key == "with_prototype" and value.get("push") == "value-option-body":
            converted[key] = convert([pattern for pattern in item if pattern != COMMAS])
        elif item == PATH:
            converted[key] = COLOURED_PATH
        else:
            converted[key] = convert(item)
    command = converted.get("embed", "").removeprefix("scope:")
    if command in SHELLS:
        # With patterns of our own, syntect does not add the one that ends the command.
        end = {"match": f"(?={converted['escape']})", "pop": "1"}
        converted |= {"embed": "scope:source.shell.bash", "with_prototype": [end, *SHELLS[command]]}
    return converted


def end_with_the_line(pattern):
    r"""Makes a look-ahead for white space, such as `(?=[\s,])`, find the end of a line too.

    There it finds the `\n`, but the app hands over each line without it. What should end with
    its line would then go on in the next one.
    """
    pattern = re.sub(r"(\[[^]^]*\\s[^]]*\])\)$", r"(?:\1|$))", pattern)
    return re.sub(r"^\(\?=(,\|\\s|\\s\|,)\)$", r"(?=\1|$)", pattern)


def main():
    for title in LANGUAGES:
        language = load(ORIGINAL, f"{title}.sublime-syntax")
        # Hidden only means that Sublime Text does not list them in its dialogs.
        names = language.pop("hidden_file_extensions", []) + MORE_NAMES.get(title, [])
        if "file_extensions" in language:
            language["file_extensions"] += names
        # Not `convert` on all of it: a context can be called `match`, too.
        contexts = language["contexts"]
        language["contexts"] = {name: convert(patterns) for name, patterns in contexts.items()}
        text = yaml.dump(language, Dumper=Dumper, sort_keys=False, allow_unicode=True, width=1000)
        target = Path(__file__).parent / f"{title}.sublime-syntax"
        target.write_text(HEADER.format(name=title) + text, encoding="utf-8", newline="\n")


main()
