//! The notices of the syntax definitions and themes that are built in (#204). Those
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

/// The packages get the text from the file kept by hand, not from the folder.
#[test]
fn the_licence_of_racket_is_in_the_file_kept_by_hand() {
    let by_hand = include_str!("../../../packaging/licences/syntaxes-and-themes-by-hand.txt");
    let licence = include_str!("../syntaxes/racket/LICENSE");
    assert!(
        by_hand.contains(&format!(
            "\n  crates/syntax/syntaxes/racket\n\n{licence}\n---"
        )),
        "copy the text of `syntaxes/racket/LICENSE` into the file kept by hand"
    );
}

/// Sources whose licence asks for no notice, so their text is in neither file.
const NO_NOTICE: &[&str] = &[
    // The licence of Sublime's Packages: "Permission to copy, use, modify, sell and
    // distribute this software is granted", with no condition. bat leaves it out too.
    "syntaxes/01_Packages",
    // Unlicense
    "syntaxes/02_Extra/GLSL",
    "syntaxes/02_Extra/Kotlin",
    // WTFPL
    "syntaxes/02_Extra/GraphQL",
    "syntaxes/02_Extra/Gomod",
    "themes/github-sublime-theme",
    // Made in code by syntect, whose licence is with those of the crates.
    "syntect",
    // The empty language, which is our own.
    "crates/syntax/build.rs",
];

/// Sources for which we found no licence. The maintainer has decided to keep them
/// (ADR-0286). Add nothing here without asking the maintainer.
const NO_LICENCE_FOUND: &[&str] = &[
    "syntaxes/02_Extra/Fortran",
    "syntaxes/02_Extra/INI",
    "syntaxes/02_Extra/LESS",
    "syntaxes/02_Extra/TodoTxt",
    "syntaxes/02_Extra/Verilog",
];

/// Every theme and language that is built in has a source in `sources.txt`, and the
/// licence of each source is dealt with. A new release of two-face that brings one
/// more fails here.
#[test]
fn every_built_in_theme_and_language_has_a_known_licence() {
    let themes: syntect::highlighting::ThemeSet = two_face::theme::extra().into();
    let syntaxes = notepad_syntax::syntax_set();
    let built_in: BTreeSet<(bool, &str)> = themes
        .themes
        .keys()
        .map(|name| (true, name.as_str()))
        .chain(syntaxes.syntaxes().iter().map(|s| (false, s.name.as_str())))
        .collect();

    let listed = listing();
    let listed: BTreeSet<String> = listed
        .for_syntaxes()
        .iter()
        .chain(listed.for_themes())
        .filter_map(|licence| licence.rel_path.parent())
        .map(|folder| folder.display().to_string().replace('\\', "/"))
        .collect();
    let by_hand = include_str!("../../../packaging/licences/syntaxes-and-themes-by-hand.txt");

    let mut known = BTreeSet::new();
    for line in include_str!("sources.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let (source, names) = line.split_once(": ").expect("`source: names`");
        let places = [
            listed.contains(source),
            by_hand.contains(&format!("\n  {source}\n")),
            NO_NOTICE.contains(&source),
            NO_LICENCE_FOUND.contains(&source),
        ];
        assert!(
            places.iter().filter(|here| **here).count() == 1,
            "{source}, which {names} come from, has to be in exactly one of these: the \
             licences that two-face lists, the file kept by hand, NO_NOTICE, \
             NO_LICENCE_FOUND. In that order: {places:?}"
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
