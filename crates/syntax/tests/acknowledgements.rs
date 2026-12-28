//! The notices of the syntax definitions and themes that two-face brings (#204). They
//! are only to be had from Rust, so this test keeps the file that
//! `scripts/license-audit.sh` puts into the licence texts.

use std::collections::BTreeMap;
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
