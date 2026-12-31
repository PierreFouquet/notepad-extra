//! The set of languages that `build.rs` puts together (#659, ADR-0285), against the one
//! of two-face, and what the files in `syntaxes/` do.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use notepad_syntax::{ThemeMode, detect, highlight_theme, syntax_set};
use syntect::highlighting::Highlighter;
use syntect::parsing::syntax_definition::Pattern;
use syntect::parsing::{ParseState, Regex, ScopeStack, ScopeStackOp, SyntaxDefinition, SyntaxSet};

/// The languages of two-face that are not in the app (ADR-0286).
const TAKEN_OUT: &[&str] = &[
    "Authorized Keys",
    "HTML (Jinja2)",
    "Jinja2",
    "Known Hosts",
    "Private Key",
    "Racket",
    "SSH Common",
    "SSH Config",
    "SSH Crypto",
    "SSHD Config",
];

/// The languages in `syntaxes/`, in the order of their files.
const OURS: &[&str] = &[
    "Racket",
    "Authorized Keys",
    "Known Hosts",
    "Private Encrypted Mail (PEM) Key",
    "Public Key",
    "SSH Common",
    "SSH Config",
    "SSH Crypto",
    "SSHD Config",
];

const BASH: &str = "Bourne Again Shell (bash)";

/// How some patterns of Bash begin in the app, and how they begin in two-face (ADR-0303).
const BEGINNINGS: &[(&str, &str)] = &[
    (r"(?>\s*)\b(", r"\s*\b("),
    (r"(?=(?>\s*)([|;]", r"(?=\s*([|;]"),
    (r"(?=}|(?>\s+)#|(?>\s*)(?:[|;]", r"(?=}|\s+#|\s*(?:[|;]"),
];

/// Our Bash with the beginnings that its patterns have in two-face.
fn with_the_old_beginnings(mut bash: SyntaxDefinition) -> SyntaxDefinition {
    for pattern in bash.contexts.values_mut().flat_map(|c| &mut c.patterns) {
        if let Pattern::Match(pattern) = pattern {
            for (new, old) in BEGINNINGS {
                if let Some(rest) = pattern.regex.regex_str().strip_prefix(new) {
                    pattern.regex = Regex::new(format!("{old}{rest}"));
                }
            }
        }
    }
    bash
}

#[test]
fn every_other_language_is_the_one_of_two_face() {
    let theirs = two_face::syntax::extra_no_newlines().into_builder();
    let ours = syntax_set().clone().into_builder();
    let (theirs, ours) = (theirs.syntaxes(), ours.syntaxes());

    // A reference from one language to another is its position in the set, and is compared
    // here too. So this fails if a language is taken out without anything in its place.
    let mut taken_out = Vec::new();
    for (their, our) in theirs.iter().zip(ours) {
        if TAKEN_OUT.contains(&their.name.as_str()) {
            taken_out.push(their.name.as_str());
            assert_eq!((our.name.as_str(), our.hidden), ("Left out", true));
            assert!(our.file_extensions.is_empty());
            let mut contexts = our.contexts.values();
            let patterns = contexts.find(|context| context.patterns.len() > 1);
            assert!(patterns.is_none(), "{} is not empty", their.name);
        } else if their.name == BASH {
            let same = *their == with_the_old_beginnings(our.clone());
            assert!(same, "Bash differs in more than the beginnings of patterns");
        } else {
            // No `assert_eq!`: it would print whole languages.
            assert!(their == our, "{} differs from {}", our.name, their.name);
        }
    }
    taken_out.sort_unstable();
    assert_eq!(taken_out, TAKEN_OUT);

    let added = &ours[theirs.len()..];
    let added: Vec<&str> = added.iter().map(|syntax| syntax.name.as_str()).collect();
    assert_eq!(added, OURS);
}

#[test]
fn every_reference_between_the_languages_leads_somewhere() {
    assert_eq!(syntax_set().find_unlinked_contexts(), Default::default());
}

/// Two languages with one name could not be told apart in the list.
#[test]
fn no_two_languages_have_the_same_name() {
    let set = syntax_set().syntaxes().iter().map(|s| s.name.as_str());
    let mut seen = BTreeSet::new();
    let twice: Vec<&str> = set
        .filter(|name| *name != "Left out" && !seen.insert(*name))
        .collect();
    assert!(
        twice.is_empty(),
        "name the one of two-face in `TAKEN_OUT` in `build.rs`: {twice:?}"
    );
}

/// The files of Jinja2 had no licence, so nothing of them may be in the app (ADR-0286).
#[test]
fn no_language_holds_anything_of_jinja() {
    let set = syntax_set().clone().into_builder();
    for syntax in set.syntaxes() {
        let text = format!("{syntax:?}").to_lowercase();
        assert!(!text.contains("jinja"), "{}", syntax.name);
    }
}

#[test]
fn the_files_get_the_languages_from_our_folder() {
    let key = "Private Encrypted Mail (PEM) Key";
    for (file, language) in [
        ("a.rkt", "Racket"),
        ("a.rktl", "Racket"),
        ("a.rktd", "Racket"),
        ("ssh_config", "SSH Config"),
        ("sshd_config", "SSHD Config"),
        ("known_hosts", "Known Hosts"),
        ("known_hosts.old", "Known Hosts"),
        ("authorized_keys", "Authorized Keys"),
        ("authorized_keys2", "Authorized Keys"),
        ("id_ed25519.pub", "Public Key"),
        ("key.pem", key),
        // `~/.ssh/config` and the like are in `tests::some_files_get_their_language_from_their_folder`.
        ("id_rsa", key),
        ("id_dsa", key),
        ("id_ecdsa", key),
        ("id_ecdsa_sk", key),
        ("id_ecdsa_sk_rk", key),
        ("id_ecdsa384_sk", key),
        ("id_ecdsa384_sk_rk", key),
        ("/home/me/.ssh/id_ed25519", key),
        ("id_ed25519_sk", key),
        ("id_ed25519_sk_rk", key),
        ("id_ed448", key),
        ("id_eddsa", key),
        ("id_mldsa44_ed25519", key),
        ("id_mldsa87_p384", key),
        ("ssh_host_rsa_key", key),
        ("ssh_host_dsa_key", key),
        ("ssh_host_ecdsa_key", key),
        ("ssh_host_ed25519_key", key),
        ("ssh_host_mldsa44_ed25519_key", key),
        ("ssh_host_mldsa87_p384_key", key),
        ("server.crt", key),
        ("server.cer", key),
        ("server.cert", key),
        ("me.asc", key),
        ("ssh_host_rsa_key.pub", "Public Key"),
        ("id_ed25519-cert.pub", "Public Key"),
    ] {
        assert_eq!(detect(file), language, "{file}");
    }
}

/// Our languages come last in the set, so a name that one of them shares with another language
/// would be taken from that one without an error.
#[test]
fn our_languages_take_no_names_from_the_others() {
    let names = |ours: bool| -> BTreeSet<String> {
        let syntaxes = syntax_set().syntaxes().iter();
        syntaxes
            .filter(|syntax| OURS.contains(&syntax.name.as_str()) == ours)
            .flat_map(|syntax| &syntax.file_extensions)
            .map(|name| name.to_ascii_lowercase())
            .collect()
    };
    let shared: Vec<_> = names(true).intersection(&names(false)).cloned().collect();
    assert_eq!(shared, Vec::<String>::new());
}

/// The scopes of each piece of `text`, with the pieces. `line_end` is what each line is
/// handed over with.
fn scopes(set: &SyntaxSet, language: &str, text: &str, line_end: &str) -> Vec<(String, String)> {
    // The last one with this name is ours. The one of two-face, if it is there, comes first.
    let mut syntaxes = set.syntaxes().iter().rev();
    let syntax = syntaxes.find(|syntax| syntax.name == language).unwrap();
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut found = Vec::new();
    for line in text.lines() {
        let whole = format!("{line}{line_end}");
        let changes = state.parse_line(&whole, set).expect("a line that parses");
        let mut start = 0;
        for (end, change) in changes.iter().chain([&(line.len(), ScopeStackOp::Noop)]) {
            let end = (*end).min(line.len());
            if start < end {
                found.push((line[start..end].to_owned(), stack.to_string()));
            }
            start = end;
            stack.apply(change).expect("scopes that fit together");
        }
    }
    found
}

/// Whether `piece` has a scope that begins with `scope`.
fn has(found: &[(String, String)], piece: &str, scope: &str) -> bool {
    let mut pieces = found.iter().filter(|(text, _)| text.trim() == piece);
    pieces.any(|(_, scopes)| scopes.split(' ').any(|one| one.starts_with(scope)))
}

/// syntect leaves out a part of a pattern without an error if its number is written as text
/// (`syntaxes/ssh/convert.py`). `#` and `Port` get their scopes from such numbers.
#[test]
fn the_numbered_parts_of_a_pattern_have_their_colours() {
    let found = scopes(syntax_set(), "SSHD Config", "#Port 22", "");
    let comment = has(&found, "#", "punctuation.definition.comment");
    assert!(comment, "{found:?}");
    assert!(has(&found, "Port", "meta.keyword.comment"), "{found:?}");
}

/// A text in each of our languages, with something of each kind that can end with its line,
/// and pieces of it with the scope that gives each its colour.
type Sample = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);
const SAMPLES: &[Sample] = &[
    (
        "SSH Config",
        "Include config.d/*
Host work *.example.org !old
  HostName 10.0.0.1
  Port 2222
  IdentityFile ~/.ssh/id_ed25519
  Ciphers aes256-ctr,aes128-ctr
  ProxyJump me@jump:22
  ProxyJump me@unfinished:
  ProxyCommand nc %h %p
  LocalCommand \"echo %d\"
  KnownHostsCommand /usr/bin/hosts %H
  ServerAliveInterval 1m
  PubkeyAuthentication host-bound
  RefuseConnection \"not from here\"
# A comment

Match host work user \"me\" exec \"test -f %i\"
  ForwardAgent no
",
        &[
            ("Host", "keyword.declaration.host-alias"),
            ("work", "entity.name.label.host-alias"),
            ("10.0.0.1", "constant.numeric.ip-address"),
            ("id_ed25519", "entity.name"),
            ("id_ed25519", "string.unquoted"),
            ("aes256-ctr", "support.function.cipher"),
            ("jump", "string.unquoted.hostname"),
            ("ProxyCommand", "keyword.other"),
            ("nc", "variable.function.shell"),
            ("%p", "constant.other.placeholder"),
            ("%d", "constant.other.placeholder"),
            ("%H", "constant.other.placeholder"),
            ("%i", "constant.other.placeholder"),
            ("host-bound", "string.unquoted"),
            ("Match", "keyword.control"),
            ("no", "constant.language.boolean"),
        ],
    ),
    (
        "SSHD Config",
        "Port 22
HostKey /etc/ssh/ssh_host_ed25519_key
PermitRootLogin no
PasswordAuthentication yes # not for long
LoginGraceTime 2m
Compression delayed
PermitUserEnvironment LANG,LC_*
KexAlgorithms curve25519-sha256
Subsystem sftp /usr/lib/openssh/sftp-server
AuthorizedKeysCommand /usr/bin/keys %k
Banner \"/etc/issue\"

#Banner none
Match User backup,!root Group \"one two\"
  ChrootDirectory /srv/%u
  ForceCommand internal-sftp
",
        &[
            ("Port", "keyword.other"),
            ("22", "constant.numeric"),
            ("ssh_host_ed25519_key", "entity.name"),
            ("ssh_host_ed25519_key", "string.unquoted"),
            ("delayed", "string.unquoted"),
            ("LANG,LC_*", "string.unquoted"),
            ("yes", "constant.language.boolean"),
            ("curve25519-sha256", "support.function"),
            ("Match", "keyword.control"),
            ("backup", "string.unquoted"),
            ("internal-sftp", "variable.function.shell"),
            ("/usr/bin/keys", "variable.function.shell"),
            ("%k", "constant.other.placeholder"),
            ("issue", "string.quoted"),
            ("one two", "string.quoted"),
        ],
    ),
    (
        "Known Hosts",
        "# A comment

# Another one after an empty line
example.org,10.0.0.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W me@home
@revoked *.example.org ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB

[example.org]:2222 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W
",
        &[
            ("A comment", "comment.line"),
            ("example", "string.unquoted"),
            ("revoked", "variable.annotation"),
            ("ssh-rsa", "support.type.key-type"),
            ("AAAAB3NzaC1yc2EAAAADAQAB", "variable.other.fingerprint"),
            ("2222", "constant.numeric.port-number"),
        ],
    ),
    (
        "Authorized Keys",
        "# A comment

command=\"/bin/ls -l\",no-pty ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W me@home
from=\"10.0.0.0/8\" ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB
from=\"10.0.0.0/8,!10.1.*\",command=\"/bin/rrsync /srv\",no-user-rc ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB
principals=\"a,b\",restrict ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W
permitopen=\"db:5432\",no-X11-forwarding ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W laptop:2024
ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W
",
        &[
            ("command", "keyword.other"),
            ("/bin/ls", "variable.function.shell"),
            ("no-pty", "keyword.other"),
            ("from", "keyword.other"),
            ("/bin/rrsync", "variable.function.shell"),
            ("no-user-rc", "keyword.other"),
            ("restrict", "keyword.other"),
            ("5432", "constant.numeric.port-number"),
            ("no-X11-forwarding", "keyword.other"),
            ("ssh-ed25519", "support.type.key-type"),
            ("home", "string.unquoted"),
        ],
    ),
    (
        "Public Key",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ7W me@home

ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB
",
        &[
            ("ssh-rsa", "support.type.key-type"),
            ("AAAAB3NzaC1yc2EAAAADAQAB", "variable.other.fingerprint"),
            ("home", "string.unquoted"),
        ],
    ),
    (
        "Private Encrypted Mail (PEM) Key",
        "-----BEGIN CERTIFICATE-----
MIIBIjANBgkqhkiG9w0B
-----END CERTIFICATE-----

A text between two keys
---- BEGIN SSH2 PUBLIC KEY ----
Comment: \"a key\"
x-note: one line that \\
goes on in the next

AAAAB3NzaC1yc2EAAAAD
---- END SSH2 PUBLIC KEY ----

-----BEGIN PGP PUBLIC KEY BLOCK-----

mDMEZ2FtZRYJKwYBBAHa
=uJ7W
-----END PGP PUBLIC KEY BLOCK-----
",
        &[
            ("-----BEGIN CERTIFICATE-----", "punctuation.section.block"),
            ("MIIBIjANBgkqhkiG9w0B", "string.unquoted"),
            ("-----END CERTIFICATE-----", "punctuation.section.block"),
            (
                "-----BEGIN PGP PUBLIC KEY BLOCK-----",
                "punctuation.section.block",
            ),
            ("mDMEZ2FtZRYJKwYBBAHa", "string.unquoted"),
        ],
    ),
    (
        "Racket",
        "#lang racket
; A comment
(define (add a [b 1]) ; another one
  #| two
     lines |#
  (+ a b))

(define text \"one
two\")
(displayln '(a . #t))
",
        &[
            ("#lang", "keyword.control"),
            ("A comment", "comment.line"),
            ("define", "keyword.declaration"),
            ("add", "entity.name.function"),
            ("a", "variable.parameter"),
            ("1", "constant.numeric"),
            ("+", "keyword.operator"),
            ("one", "string.quoted"),
            ("displayln", "support.function"),
            ("#t", "constant.language"),
        ],
    ),
];

/// The projects write their files for lines that end in `\n`, but the editor hands over
/// each line without it. What ends at that `\n` must not go on in the next line.
#[test]
fn every_line_has_the_colours_it_has_with_a_line_end() {
    let mut with_line_ends = two_face::syntax::extra_newlines().into_builder();
    // Not `add_from_folder`, which would also read the project's own files in `ssh/original`.
    for project in ["racket", "ssh"] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("syntaxes")
            .join(project);
        for file in fs::read_dir(folder).expect("the folder of a project") {
            let file = file.expect("a file").path();
            if file.extension().is_some_and(|ext| ext == "sublime-syntax") {
                let text = fs::read_to_string(&file).expect("a language file");
                let language = SyntaxDefinition::load_from_str(&text, true, None);
                with_line_ends.add(language.expect("a language"));
            }
        }
    }
    let with_line_ends = with_line_ends.build();
    for (language, text, _) in SAMPLES {
        let expected = scopes(&with_line_ends, language, text, "\n");
        let found = scopes(syntax_set(), language, text, "");
        // Pieces can be cut in different places where the scopes are the same.
        assert_eq!(joined(&found), joined(&expected), "{language}");
    }
}

/// The test above compares our files with themselves, so it does not notice a colour that
/// is lost with and without line ends.
#[test]
fn each_of_our_languages_has_its_colours() {
    for (language, text, coloured) in SAMPLES {
        let found = scopes(syntax_set(), language, text, "");
        assert!(!coloured.is_empty(), "{language}");
        for (piece, scope) in *coloured {
            assert!(
                has(&found, piece, scope),
                "{language}: {piece} is no {scope}: {found:?}"
            );
        }
        // Nothing in the samples is wrong, so nothing may look like a mistake.
        let mistake = found.iter().find(|(_, scopes)| scopes.contains("invalid"));
        assert_eq!(mistake, None, "{language}");
    }
    let sampled = SAMPLES.iter().map(|(language, ..)| *language);
    let helpers = ["SSH Common", "SSH Crypto"];
    assert_eq!(
        sampled.chain(helpers).collect::<BTreeSet<_>>(),
        BTreeSet::from_iter(OURS.iter().copied()),
        "each of our languages has a sample"
    );
}

/// This is not in `SAMPLES`, because programs that look for secrets in a repository take a whole
/// private key in a file for a real one.
#[test]
fn a_private_key_has_its_colours() {
    for kind in ["OPENSSH", "RSA", "EC", "ENCRYPTED"] {
        let first = format!("-----BEGIN {kind} PRIVATE KEY-----");
        let key = "b3BlbnNzaC1r";
        let text = format!("{first}\n{key}\n-----END {kind} PRIVATE KEY-----\n");
        let found = scopes(syntax_set(), detect("id_rsa"), &text, "");
        assert!(
            has(&found, &first, "punctuation.section.block"),
            "{found:?}"
        );
        assert!(has(&found, key, "string.unquoted"), "{found:?}");
    }
}

/// The project calls a path a name, for which the light theme has no colour (ADR-0286).
#[test]
fn a_file_path_has_a_colour_in_both_themes() {
    for (language, text, name) in [
        ("SSH Config", "IdentityFile ~/.ssh/id_rsa", "id_rsa"),
        ("SSHD Config", "HostKey /etc/ssh/host_key", "host_key"),
    ] {
        let found = scopes(syntax_set(), language, text, "");
        let piece = found.iter().find(|(text, _)| text == name);
        let stack: ScopeStack = piece.expect(name).1.parse().expect("scopes");
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let theme = Highlighter::new(highlight_theme(mode));
            let colour = theme.style_for_stack(stack.as_slice()).foreground;
            let plain = theme.get_default().foreground;
            assert_ne!(colour, plain, "{language}, {mode:?}: {stack}");
        }
    }
}

/// With the project's own pattern, each part of the line is read on to the end of the line. One
/// long line then takes at least four times as long as the same text in 16 lines.
#[test]
fn a_very_long_line_of_jump_hosts_is_quick() {
    // The shortest of several runs, so that a pause of the machine in one of them does not count.
    let time = |lines: usize, hosts: usize| {
        let line = format!("ProxyJump {}", "a:".repeat(hosts));
        let lines = vec![line.as_str(); lines];
        let run = |_| time_to_parse("SSH Config", &lines);
        (0..5).map(run).min().unwrap()
    };
    // The same amount of text, so that other programs slow both down alike.
    let (short, long) = (time(16, 1_000), time(1, 16_000));
    assert!(
        long < short * 5 / 2,
        "{short:?} in 16 lines, {long:?} in one"
    );
}

/// The project's own pattern for the last line of a key repeats words of its first line. syntect
/// then makes a new pattern for each line of the key, which takes over a hundred times as long.
#[test]
fn a_long_key_is_quick() {
    let mut lines = vec!["mDMEZ2FtZRYJKwYBBAHaRw8BAQdAmDMEZ2FtZRYJKwYBBAHaRw8BAQdA"; 200];
    // The shortest of many short runs: on a busy machine, a long run always has pauses in it.
    let time = |lines: &[&str]| {
        let run = |_| time_to_parse("Private Encrypted Mail (PEM) Key", lines);
        (0..30).map(run).min().unwrap()
    };
    // Without the first line, these are no key, only lines of text.
    let text = time(&lines);
    lines[0] = "-----BEGIN PGP MESSAGE-----";
    let key = time(&lines);
    assert!(key < text * 30, "{text:?} as text, {key:?} as a key");
}

/// Our engine gives up on a pattern after a million steps, and it then counts as not found. The
/// patterns of two-face need more than that here, so the `;` would not end the command (#663).
#[test]
fn a_command_behind_many_blanks_has_its_colour() {
    // One pattern looks at the blanks before the `;`, and another one at those before the `b`.
    for (start, end) in [("echo a", ""), ("x", "b")] {
        let found = |blanks: usize| {
            let line = format!("{start}{}{end}; alias b=c", " ".repeat(blanks));
            let mut found = scopes(syntax_set(), BASH, &line, "");
            found.retain(|(piece, _)| !piece.trim().is_empty());
            for (piece, _) in &mut found {
                *piece = piece.trim().to_owned();
            }
            found
        };
        let expected = found(1);
        assert!(has(&expected, "alias", "support.function.alias"));
        assert_eq!(found(3_000), expected, "{start:?} and {end:?}");
    }
}

/// The name of a command has a pattern of its own for the blanks behind it, which the lines
/// above do not need (#663). With the one of two-face this takes three to five times as long as
/// the same blanks behind an argument.
#[test]
fn many_blanks_behind_the_name_of_a_command_are_quick() {
    let time = |start: &str| {
        let line = format!("{start}{}b", " ".repeat(500));
        time_to_parse(BASH, &[&line])
    };
    // In turns, so that both are measured while the computer is as busy.
    let [mut argument, mut name] = [std::time::Duration::MAX; 2];
    for _ in 0..30 {
        argument = argument.min(time("echo a"));
        name = name.min(time("x"));
    }
    assert!(
        name < argument * 5 / 2,
        "{argument:?} behind an argument, {name:?} behind a name"
    );
}

/// The new beginnings of the patterns change nothing but the time (ADR-0303).
#[test]
fn the_bash_rules_find_the_same_as_those_of_two_face() {
    let theirs = two_face::syntax::extra_no_newlines();
    let check = |line: String| {
        let [ours, theirs] = [syntax_set(), &theirs].map(|set| scopes(set, BASH, &line, ""));
        assert_eq!(ours, theirs, "{line:?}");
    };
    let pieces = [
        "", "  ", "\t", "alias", "export", "function", "f()", "x", "\"", "=", ";", "|", "&>", "#",
        "}",
    ];
    for command in ["", "echo a", "x a"] {
        for first in pieces {
            for second in pieces {
                for third in pieces {
                    check(format!("{command} {first}{second}{third}"));
                }
            }
        }
    }
}

/// How long it takes to find the scopes of `lines`.
fn time_to_parse(language: &str, lines: &[&str]) -> std::time::Duration {
    let syntax = syntax_set().find_syntax_by_name(language).unwrap();
    let mut state = ParseState::new(syntax);
    let start = std::time::Instant::now();
    for line in lines {
        state
            .parse_line(line, syntax_set())
            .expect("a line that parses");
    }
    start.elapsed()
}

/// Neighbours with the same scopes as one piece.
fn joined(found: &[(String, String)]) -> Vec<(String, &str)> {
    let mut pieces: Vec<(String, &str)> = Vec::new();
    for (text, scopes) in found {
        match pieces.last_mut() {
            Some((last, same)) if same == scopes => last.push_str(text),
            _ => pieces.push((text.clone(), scopes)),
        }
    }
    pieces
}

/// While somebody types, a line often ends inside a quote, a bracket or a command. The colours
/// of the line after it must not change with it.
#[test]
fn a_line_that_is_not_finished_changes_no_colours_after_it() {
    for (language, next) in [
        ("SSH Config", "Port 22"),
        ("SSHD Config", "Port 22"),
        (
            "Known Hosts",
            "example.org ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB",
        ),
        ("Authorized Keys", "no-pty ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB"),
        ("Public Key", "ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB"),
        // In Racket and in a `.pem` file, a text may go on in the next line.
    ] {
        // `meta` scopes only say where something is, as in a `Match` block, and have no colour.
        let colours = |text: &str| {
            let found = scopes(syntax_set(), language, text, "").into_iter();
            let coloured = found.map(|(piece, scopes)| {
                let scopes = scopes.split(' ').filter(|one| !one.starts_with("meta."));
                (piece, scopes.collect::<Vec<_>>().join(" "))
            });
            coloured.collect::<Vec<_>>()
        };
        let expected = colours(next);
        let (_, sample, _) = SAMPLES.iter().find(|(name, ..)| *name == language).unwrap();
        for line in sample.lines() {
            for (end, _) in line.char_indices().chain([(line.len(), ' ')]) {
                for typed in ["", " ", "\""] {
                    let half = format!("{}{typed}", &line[..end]);
                    let found = colours(&format!("{half}\n{next}"));
                    assert!(found.ends_with(&expected), "{language}, {half}: {found:?}");
                }
            }
        }
    }
}
