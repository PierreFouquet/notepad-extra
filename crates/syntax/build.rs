//! Puts the languages of the app together when it is built (ADR-0285): those of two-face,
//! without the ones that have no licence (ADR-0286), and the files in `syntaxes/`.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use syntect::dumps::dump_to_uncompressed_file;
use syntect::parsing::{SyntaxDefinition, SyntaxSetBuilder};

/// The languages of two-face that do not get into the app.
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

/// Stands in the place of each of them. The languages of two-face refer to each other by
/// their position, so none may move up. `NOT_LISTED` in `src/lib.rs` has its name too.
const PLACEHOLDER: &str = "%YAML 1.2
---
name: Left out
hidden: true
scope: text.left-out
contexts:
  main: []
";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=syntaxes");

    let theirs = two_face::syntax::extra_no_newlines().into_builder();
    for name in TAKEN_OUT {
        if !theirs.syntaxes().iter().any(|syntax| syntax.name == *name) {
            return Err(format!("two-face has no language {name:?} any more (ADR-0285)").into());
        }
    }

    // `false`: the editor hands over each line without its `\n`, as in `syntax_set`.
    let placeholder = SyntaxDefinition::load_from_str(PLACEHOLDER, false, None)?;
    let mut languages = SyntaxSetBuilder::new();
    for syntax in theirs.syntaxes() {
        let taken_out = TAKEN_OUT.contains(&syntax.name.as_str());
        languages.add(if taken_out { &placeholder } else { syntax }.clone());
    }
    for path in our_files(Path::new("syntaxes"))? {
        let text =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let syntax = SyntaxDefinition::load_from_str(&text, false, None)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        languages.add(syntax);
    }

    let file = Path::new(&env::var("OUT_DIR")?).join("languages.bin");
    dump_to_uncompressed_file(&languages.build(), file)?;
    Ok(())
}

/// The language files in the folders of `folder`, sorted, so that every build is the same.
fn our_files(folder: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut files = Vec::new();
    for project in fs::read_dir(folder)? {
        let project = project?.path();
        // Finder leaves a file `.DS_Store` in the folders it shows.
        if project.is_dir() {
            for file in fs::read_dir(project)? {
                files.push(file?.path());
            }
        }
    }
    files.retain(|file| file.extension().is_some_and(|ext| ext == "sublime-syntax"));
    files.sort();
    Ok(files)
}
