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

# Of the names under `hidden_file_extensions`, the ones that the app knows.
KNOWN_NAMES = ["authorized_keys2", "known_hosts.old"]

# The start of a line in `known_hosts`. In an empty line, syntect would not end what starts
# there, and it would go on in the next line. So the line has to hold something.
HOST_START = r"^((@)(?:revoked|cert-authority))?"
FIXED_HOST_START = r"^(?=.)((@)(?:revoked|cert-authority))?"

# The `:` before the port in `ProxyJump host:22`. As long as the port is missing, this does not
# fit, and the host name that starts at the `:` instead would go on in the next line.
PORT = r":(?={{zero_to_65535}}(?![\w:]))"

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


class Loader(yaml.SafeLoader):
    """Reads everything but `true` and `false` as text, also `yes`, `off` and numbers."""

    yaml_implicit_resolvers = {}


Loader.add_implicit_resolver("tag:yaml.org,2002:bool", re.compile("^(true|false)$"), ["t", "f"])


class Dumper(yaml.SafeDumper):
    def ignore_aliases(self, data):
        return True


def load(folder, file):
    """A language together with all that it extends."""
    # PyYAML refuses `%YAML 1.2`.
    text = (folder / file).read_text(encoding="utf-8").replace("%YAML 1.2\n", "", 1)
    language = yaml.load(text, Loader)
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


def convert(value):
    """The patterns of `value`, changed so that syntect reads them as they are meant."""
    if isinstance(value, list):
        converted = []
        for item in value:
            if item == MISTAKE:
                continue
            if isinstance(item, dict) and item.get("match") == PORT:
                converted.append({"match": ":$", "scope": item["scope"]})
            converted.append(convert(item))
        return converted
    if not isinstance(value, dict):
        return value
    converted = {}
    for key, item in value.items():
        if key in ("captures", "escape_captures"):
            # A number that is text here makes syntect skip the scope without an error.
            converted[key] = {int(group): scope for group, scope in item.items()}
        elif key in ("match", "escape"):
            converted[key] = FIXED_HOST_START if item == HOST_START else end_with_the_line(item)
            # The same, but without reading on to the end of the word, again for each part of it.
            converted[key] = converted[key].replace(r"(?=\S+)", r"(?=\S)")
            converted[key] = converted[key].replace(HOST_BEFORE_PORT, FIXED_HOST_BEFORE_PORT)
        elif key == "with_prototype" and value.get("push") == "value-option-body":
            converted[key] = convert([pattern for pattern in item if pattern != COMMAS])
        elif item == PATH:
            converted[key] = COLOURED_PATH
        else:
            converted[key] = convert(item)
    return converted


def end_with_the_line(pattern):
    r"""Makes a look-ahead for white space, such as `(?=[\s,])`, find the end of a line too.

    There it finds the `\n`, but the app hands over each line without it. What should end with
    its line would then go on in the next one.
    """
    pattern = re.sub(r"(\[[^]^]*\\s[^]]*\])\)$", r"(?:\1|$))", pattern)
    return re.sub(r"^\(\?=(,\|\\s|\\s\|,)\)$", r"(?=\1|$)", pattern)


def main():
    source = Path(__file__).parent / "original"
    for title in LANGUAGES:
        language = load(source, f"{title}.sublime-syntax")
        hidden = language.pop("hidden_file_extensions", [])
        known = [file for file in hidden if file in KNOWN_NAMES]
        if known:
            language["file_extensions"] += known
        # Not `convert` on all of it: a context can be called `match`, too.
        contexts = language["contexts"]
        language["contexts"] = {name: convert(patterns) for name, patterns in contexts.items()}
        text = yaml.dump(language, Dumper=Dumper, sort_keys=False, allow_unicode=True, width=1000)
        text = re.sub(r"scope:source\.shell\.embedded\.ssh[a-z.]*", "scope:source.shell.bash", text)
        target = Path(__file__).parent / f"{title}.sublime-syntax"
        target.write_text(HEADER.format(name=title) + text, encoding="utf-8", newline="\n")


main()
