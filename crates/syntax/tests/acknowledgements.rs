//! The notices of the syntax definitions and themes that two-face brings (#204). Those
//! that two-face lists are only to be had from Rust, so a test here keeps the file that
//! `scripts/license-audit.sh` puts into the licence texts. It does not list all, so
//! another test holds what is built in against `sources.txt` (#650).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use two_face::acknowledgement::{License, listing};

/// Each text once, with the files it is for.
fn section(title: &str, licences: &[License]) -> String {
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for licence in licences {
        let text = licence.text.replace('\r', "").trim_end().to_string();
        let file = licence.rel_path.display().to_string().replace('\\', "/");
        texts.entry(text).or_default().push(file);
    }
    let mut blocks: Vec<(Vec<String>, String)> = texts
        .into_iter()
        .map(|(text, mut files)| {
            files.sort();
            (files, text)
        })
        .collect();
    blocks.sort();
    let mut out = format!("{title}\n");
    for (files, text) in blocks {
        out += &format!(
            "\n{}\nFor:\n  {}\n\n{text}\n",
            "-".repeat(80),
            files.join("\n  ")
        );
    }
    out
}

#[test]
fn the_notices_of_the_syntaxes_and_themes_are_up_to_date() {
    let all = listing();
    let expected = format!(
        "{}\n{}",
        section("Syntax definitions, from two-face", all.for_syntaxes()),
        section("Themes, from two-face", all.for_themes()),
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/licences/syntaxes-and-themes.txt");
    if std::env::var_os("WRITE_ACKNOWLEDGEMENTS").is_some() {
        std::fs::write(&path, &expected).expect("write the notices");
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == expected,
        "{} is out of date: run `WRITE_ACKNOWLEDGEMENTS=1 cargo test -p notepad-syntax \
         --test acknowledgements`, then `scripts/license-audit.sh --write`",
        path.display()
    );
}

/// Sources whose licence asks for no notice, so their text is in neither file.
const NO_NOTICE: &[(&str, &str)] = &[
    // "Permission to copy, use, modify, sell and distribute this software is
    // granted", with no condition about a notice. bat leaves it out too.
    ("syntaxes/01_Packages", "the licence of Sublime's Packages"),
    ("syntaxes/02_Extra/GLSL", "Unlicense"),
    ("syntaxes/02_Extra/Kotlin", "Unlicense"),
    ("syntaxes/02_Extra/GraphQL", "WTFPL"),
    ("syntaxes/02_Extra/Gomod", "WTFPL"),
    ("themes/github-sublime-theme", "WTFPL"),
    (
        "syntect",
        "made in code by syntect, whose licence the crates' texts hold",
    ),
];

/// Sources for which we found no licence. What to do about them is open (#652). Add
/// nothing here without asking the maintainer.
const NO_LICENCE_FOUND: &[&str] = &[
    "syntaxes/02_Extra/FSharp",
    "syntaxes/02_Extra/Fortran",
    "syntaxes/02_Extra/INI",
    "syntaxes/02_Extra/Jinja2",
    "syntaxes/02_Extra/LESS",
    "syntaxes/02_Extra/LiveScript",
    "syntaxes/02_Extra/Racket",
    "syntaxes/02_Extra/TodoTxt",
    "syntaxes/02_Extra/Verilog",
    "syntaxes/02_Extra/ssh-config",
];

/// Every theme and language that is built in has a source in `sources.txt`, and the
/// licence of each source is dealt with. A new release of two-face that brings one
/// more fails here.
#[test]
fn every_built_in_theme_and_language_has_a_known_licence() {
    let themes: syntect::highlighting::ThemeSet = two_face::theme::extra().into();
    let syntaxes = two_face::syntax::extra_no_newlines();
    let built_in: BTreeSet<(bool, &str)> = themes
        .themes
        .keys()
        .map(|name| (true, name.as_str()))
        .chain(syntaxes.syntaxes().iter().map(|s| (false, s.name.as_str())))
        .collect();

    let listed = listing();
    let listed: Vec<String> = listed
        .for_syntaxes()
        .iter()
        .chain(listed.for_themes())
        .map(|licence| licence.rel_path.display().to_string().replace('\\', "/"))
        .collect();
    let by_hand = include_str!("../../../packaging/licences/syntaxes-and-themes-by-hand.txt")
        .replace('\r', "");

    let mut known = BTreeSet::new();
    for line in include_str!("sources.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let (source, names) = line.split_once(": ").expect("`source: names`");
        let folder = format!("{source}/");
        assert!(
            listed.iter().any(|file| file.starts_with(&folder))
                || by_hand.contains(&format!("\n  {source}\n"))
                || NO_NOTICE.iter().any(|(free, _)| *free == source)
                || NO_LICENCE_FOUND.contains(&source),
            "no licence text for {source}, which {names} come from"
        );
        let is_theme = source.starts_with("themes/");
        known.extend(names.split(" | ").map(|name| (is_theme, name)));
    }

    let new: Vec<_> = built_in.difference(&known).collect();
    assert!(
        new.is_empty(),
        "built in but not in sources.txt (`true` is a theme): {new:?}. Look up their \
         licences and add them."
    );
    let gone: Vec<_> = known.difference(&built_in).collect();
    assert!(gone.is_empty(), "in sources.txt but not built in: {gone:?}");
}
