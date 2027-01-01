//! The languages that notepad-extra knows (#32).
//!
//! There is **one** [`SyntaxSet`], for finding a file's language, for the list to
//! pick from and for the highlighting (ADR-0151). This crate offers:
//!
//! * [`detect`]: the **name** of a file's language, from the name of the file, and for a
//!   few files from their folder (for auto-detection and the status bar).
//! * [`catalog`]: the languages in groups, for the picker.
//! * [`syntax_set`]: the set that the shell highlights with.
//! * [`ThemeMode`] and [`highlight_theme`]: the colours of the code in the light and in
//!   the dark theme (#36).
//!
//! The themes and most of the languages come from two-face (ADR-0063), and a few
//! languages from the files in `syntaxes/` (ADR-0285). All are built into the app. syntect
//! uses its **fancy-regex** engine (ADR-0062).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use syntect::dumps::from_uncompressed_data;
use syntect::highlighting::{Color, Theme};
use syntect::parsing::SyntaxSet;
use two_face::theme::EmbeddedThemeName;

/// The name of the language that means "no highlighting". It is syntect's own
/// language for plain text, so a file for which [`detect`] returns it looks the
/// same as one for which "Plain Text" was picked.
pub const PLAIN_TEXT: &str = "Plain Text";

/// All languages, over 200, as the build script has put them together (ADR-0285).
/// Loaded once.
///
/// In the place of each language of two-face that is not in the app, there is an empty
/// one, called "Left out".
///
/// Highlight each line *without* its `\n`: this set is made for that.
pub fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    // The build script takes the `_no_newlines` variant of two-face's set: iced's editor
    // (cosmic-text) gives the highlighter each line without its `\n`.
    SET.get_or_init(|| {
        from_uncompressed_data(include_bytes!(concat!(env!("OUT_DIR"), "/languages.bin")))
            .expect("the build script has written the languages")
    })
}

/// The light or dark theme (#36). It sets the colours of the interface and, through
/// [`highlight_theme`], those of the code. It is what is drawn. What the user has chosen,
/// which can also be the system's theme, is in the settings (#87).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// A light interface, and code in the colours of GitHub's light theme. The one
    /// to draw if the system says nothing (ADR-0349).
    #[default]
    Light,
    /// A dark interface, and code in the colours of Monokai.
    Dark,
}

/// The colours of InspiredGitHub that are too faint on selected text, each with the
/// stronger one that takes its place (ADR-0284). They are written as `0xRRGGBBAA`.
const LIGHT_STRONGER: &[(u32, u32)] = &[
    (0x969896ff, 0x7e807eff),
    (0x63a35cff, 0x558c4fff),
    (0x62a35cff, 0x548c4fff),
    (0x55a532ff, 0x4a8f2bff),
    (0xed6a43ff, 0xe74616ff),
];

/// The same for Monokai Extended: a white that is too transparent.
const DARK_STRONGER: &[(u32, u32)] = &[(0xffffff33, 0xffffff5e)];

/// The syntect [`Theme`] for the code in the light or dark theme (#36, ADR-0284):
///
/// * [`ThemeMode::Light`]: **InspiredGitHub**, the colours of GitHub's light theme.
/// * [`ThemeMode::Dark`]: **Monokai Extended**.
///
/// Both come from two-face (ADR-0063), and a few faint colours are made stronger. Each
/// theme is made at the first call for it.
pub fn highlight_theme(mode: ThemeMode) -> &'static Theme {
    static LIGHT: OnceLock<Theme> = OnceLock::new();
    static DARK: OnceLock<Theme> = OnceLock::new();
    let (made, name, stronger) = match mode {
        ThemeMode::Light => (&LIGHT, EmbeddedThemeName::InspiredGithub, LIGHT_STRONGER),
        ThemeMode::Dark => (&DARK, EmbeddedThemeName::MonokaiExtended, DARK_STRONGER),
    };
    made.get_or_init(|| {
        let mut theme = two_face::theme::extra().get(name).clone();
        for colour in theme
            .scopes
            .iter_mut()
            .filter_map(|item| item.style.foreground.as_mut())
        {
            let hex = u32::from_be_bytes([colour.r, colour.g, colour.b, colour.a]);
            if let Some(&(_, new)) = stronger.iter().find(|&&(old, _)| old == hex) {
                let [r, g, b, a] = new.to_be_bytes();
                *colour = Color { r, g, b, a };
            }
        }
        theme
    })
}

/// File extensions that the set does not have, each with the **name** of its
/// language (ADR-0151). They are only asked after the set itself, so they fill gaps
/// and never overrule it. A test checks that every language named here exists.
const EXT_ALIASES: &[(&str, &str)] = &[
    // Kinds of JSON, with comments or one value per line, that the JSON grammar
    // does not list. They still read well as JSON.
    ("jsonc", "JSON"),
    ("json5", "JSON"),
    ("ndjson", "JSON"),
    // JavaScript modules and JSX, which the JavaScript grammar does not list.
    ("mjs", "JavaScript"),
    ("cjs", "JavaScript"),
    ("jsx", "JavaScript"),
    // A Markdown extension that the grammar does not list.
    ("mkd", "Markdown"),
    // Jinja2, which is almost the same language as Twig (ADR-0286).
    ("j2", "HTML (Twig)"),
    ("jinja", "HTML (Twig)"),
    ("jinja2", "HTML (Twig)"),
];

/// The **name** of the language for a path or a bare file name, or [`PLAIN_TEXT`].
/// Only the name of the file counts, never its content (ADR-0064), and for a few files
/// the folder they are in (ADR-0288).
///
/// The returned `&'static str` belongs to the [`syntax_set`], so it is cheap to
/// keep on a document and to compare.
///
/// The first lookup loads the languages, if nothing has yet, and builds an index of
/// them, which takes a few milliseconds. After that, the cost does not depend on how
/// many there are (ADR-0154).
pub fn detect(path: &str) -> &'static str {
    // 1. By folder. This comes first, or `.conf` files of SSH would be taken for nginx.
    if let Some(syntax) = by_folder(path) {
        return syntax;
    }
    // 1b. Keys of a security key, written under a name of their own by `ssh-keygen -K` (#669).
    if let Some(syntax) = security_key(path) {
        return syntax;
    }

    let index = index();
    let name = basename(path);
    let ext = extension_of(path);

    // 2. By extension. syntect ignores ASCII case there (`MAIN.RS` is Rust), so the
    //    index has lower case only, and the extension is made lower case too. That
    //    allocates only if it has upper case.
    let ext_lower = ext.map(ascii_lowercase);
    if let Some(ext) = &ext_lower
        && let Some(&syntax) = index.by_token.get(ext.as_ref())
    {
        return syntax;
    }

    // 3. By the whole name. syntect lists names such as Dockerfile and Makefile among
    //    its extensions, so a file without an extension can still be recognised.
    if !name.is_empty()
        && let Some(&syntax) = index.by_token.get(ascii_lowercase(name).as_ref())
    {
        return syntax;
    }

    // 4. By our own list of extensions that the set does not have (such as `.jsonc`).
    if let Some(ext) = &ext_lower
        && let Some(&syntax) = index.aliases.get(ext.as_ref())
    {
        return syntax;
    }

    PLAIN_TEXT
}

/// The language of a file whose name alone does not tell it, such as `~/.ssh/config`
/// (ADR-0288).
fn by_folder(path: &str) -> Option<&'static str> {
    let mut folders = path.rsplit(['/', '\\']).skip(1);
    let folder = folders.next()?;
    let name = ascii_lowercase(basename(path));
    let language = match ascii_lowercase(folder).as_ref() {
        ".ssh" if name == "config" => "SSH Config",
        "ssh_config.d" if name.ends_with(".conf") => "SSH Config",
        "sshd_config.d" if name.ends_with(".conf") => "SSHD Config",
        // Every file of `~/.ssh/config.d` is SSH settings, whatever its name (#669). Only
        // this folder's own parent counts, for this one rule (ADR-0335).
        "config.d"
            if folders
                .next()
                .is_some_and(|above| ascii_lowercase(above) == ".ssh") =>
        {
            "SSH Config"
        }
        _ => return None,
    };
    canonical(language)
}

/// A key that `ssh-keygen -K` wrote from a security key, such as `id_ed25519_sk_rk_work`,
/// is a PEM key (#669). A `.pub` file of one is a public key, which goes by its extension.
fn security_key(path: &str) -> Option<&'static str> {
    let name = ascii_lowercase(basename(path));
    let is_key = (name.starts_with("id_ed25519_sk_rk_") || name.starts_with("id_ecdsa_sk_rk_"))
        && !name.ends_with(".pub");
    if is_key {
        canonical("Private Encrypted Mail (PEM) Key")
    } else {
        None
    }
}

/// `s` in ASCII lower case. If it is lower case already, as most extensions are, it
/// is returned as it is, which costs nothing (#126).
fn ascii_lowercase(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

/// The index for [`detect`] and [`canonical`] (ADR-0154). It is built once, when it
/// is first needed, from the [`syntax_set`] that the shell highlights with.
struct Index {
    /// Extension or file name, in ASCII lower case, to the name of the language. If
    /// two languages claim the same one, the **later** one in the set wins, as in
    /// syntect's `find_syntax_by_extension`, which searches from the end.
    by_token: HashMap<String, &'static str>,
    /// The name of a language to the same name as a `&'static str`. Here too the
    /// later one wins, as in syntect's `find_syntax_by_name`.
    by_name: HashMap<&'static str, &'static str>,
    /// [`EXT_ALIASES`], each with its language looked up in `by_name`. An alias for
    /// a language that is not in the set is left out.
    aliases: HashMap<&'static str, &'static str>,
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(build_index)
}

fn build_index() -> Index {
    let syntaxes = syntax_set().syntaxes();
    let mut by_token = HashMap::new();
    let mut by_name = HashMap::new();
    // From the first to the last, each overwriting the one before, so the last one
    // wins. syntect's `.iter().rev().find(..)` gives the same answer.
    for syntax in syntaxes {
        let name = syntax.name.as_str();
        for token in &syntax.file_extensions {
            by_token.insert(token.to_ascii_lowercase(), name);
        }
        by_name.insert(name, name);
    }
    let aliases = EXT_ALIASES
        .iter()
        .filter_map(|&(alias, target)| by_name.get(target).map(|&name| (alias, name)))
        .collect();
    Index {
        by_token,
        by_name,
        aliases,
    }
}

/// The last part of a path, after the last `/` or `\`, or the whole string if it
/// has neither.
fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `name` as the `&'static str` from the [`syntax_set`], or `None` if there is no
/// language with this name. [`PLAIN_TEXT`] counts as one. A `String`, such as a
/// name picked in the list, becomes the same `&'static str` that [`detect`]
/// returns, so the two can be compared and kept in the same way.
///
/// The first lookup loads the languages, if nothing has yet, and builds an index of
/// them, which takes a few milliseconds. After that, the cost does not depend on how
/// many there are (ADR-0154).
pub fn canonical(name: &str) -> Option<&'static str> {
    if name == PLAIN_TEXT {
        return Some(PLAIN_TEXT);
    }
    index().by_name.get(name).copied()
}

/// The extension of the file name in `path`, without the dot, or `None` if it has
/// none. Both `/` and `\` separate folders, so Windows paths work too. A name with
/// its only dot at the front (`.gitignore`) has no extension.
fn extension_of(path: &str) -> Option<&str> {
    let name = basename(path);
    let dot = name.rfind('.')?;
    if dot == 0 {
        return None; // ".gitignore": the whole name is not an extension
    }
    let ext = &name[dot + 1..];
    if ext.is_empty() { None } else { Some(ext) }
}

/// One group in the language picker: its name and its languages, in alphabetical
/// order. [`PLAIN_TEXT`] is in no group. The shell puts it and "Auto-detect" at the
/// top of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageGroup {
    pub name: &'static str,
    pub languages: Vec<&'static str>,
}

/// The groups, in the order they are shown (ADR-0155). A language belongs to the
/// **first** group that names it, so each one is in one group only. Any language
/// not named here goes into "Other" at the end. A name that the syntax set does not
/// have is skipped.
const GROUP_ORDER: &[(&str, &[&str])] = &[
    (
        "Popular",
        &[
            "Rust",
            "Python",
            "JavaScript",
            "TypeScript",
            "Java",
            "C#",
            "Go",
            "C",
            "C++",
            "HTML",
            "CSS",
            "JSON",
            "Markdown",
        ],
    ),
    (
        "Web · Markup",
        &[
            "TypeScriptReact",
            "SCSS",
            "Sass",
            "Less",
            "XML",
            "YAML",
            "TOML",
            "GraphQL",
            "Vue Component",
            "Svelte",
            "Astro",
            "LaTeX",
            "TeX",
            "reStructuredText",
            "Textile",
            "BibTeX",
            "Graphviz (DOT)",
        ],
    ),
    (
        "Scripting",
        &[
            "Ruby",
            "PHP",
            "Perl",
            "Lua",
            "ShellScript (Bash)",
            "Bourne Again Shell (bash)",
            "PowerShell",
            "Tcl",
            "Batch File",
            "Groovy",
            "R",
            "MATLAB",
            "Julia",
        ],
    ),
    (
        "Systems · Compiled",
        &[
            "Kotlin",
            "Swift",
            "Dart",
            "Objective-C",
            "Objective-C++",
            "D",
            "Pascal",
            "Haskell",
            "OCaml",
            "F#",
            "Scala",
            "Clojure",
            "Lisp",
            "Erlang",
            "Elixir",
            "Elm",
            "Nim",
            "Zig",
            "Solidity",
            "x86_64 Assembly",
        ],
    ),
    (
        "Data · Config",
        &[
            "SQL",
            "Diff",
            "Makefile",
            "CMake",
            "Dockerfile",
            "Terraform",
            "Protocol Buffer",
            "Nix",
            "Regular Expression",
            "Java Properties",
            "INI",
        ],
    ),
];

/// What the [`syntax_set`] holds but the picker does not offer (ADR-0285): the empty
/// language that `build.rs` puts in, and two that only the other SSH languages use.
const NOT_LISTED: &[&str] = &["Left out", "SSH Common", "SSH Crypto"];

/// The group for all languages that [`GROUP_ORDER`] does not name.
const OTHER_GROUP: &str = "Other";

/// All languages in groups, for the picker, made once from the [`syntax_set`].
/// Every language except [`PLAIN_TEXT`] is in it once, but for `SSH Common` and
/// `SSH Crypto`, which no file is written in (ADR-0285). The ones that no group names are
/// under "Other". Empty groups are left out, and inside a group the order is alphabetical,
/// without regard to case.
pub fn catalog() -> &'static [LanguageGroup] {
    static CATALOG: OnceLock<Vec<LanguageGroup>> = OnceLock::new();
    CATALOG.get_or_init(build_catalog)
}

fn build_catalog() -> Vec<LanguageGroup> {
    // The names in the set. syntect can list one more than once (for hidden
    // variants, for example); here each comes only once.
    let mut available: std::collections::BTreeSet<&'static str> = syntax_set()
        .syntaxes()
        .iter()
        .map(|s| s.name.as_str())
        .filter(|n| *n != PLAIN_TEXT && !NOT_LISTED.contains(n))
        .collect();

    let mut groups: Vec<LanguageGroup> = Vec::new();
    for (group_name, members) in GROUP_ORDER {
        let mut languages: Vec<&'static str> = Vec::new();
        for &member in *members {
            // Remove the name, so that no later group (and not "Other") gets it
            // too.
            if let Some(&name) = available.get(member) {
                available.remove(member);
                languages.push(name);
            }
        }
        if !languages.is_empty() {
            sort_ci(&mut languages);
            groups.push(LanguageGroup {
                name: group_name,
                languages,
            });
        }
    }

    // All that is left, in alphabetical order, under "Other".
    if !available.is_empty() {
        let mut languages: Vec<&'static str> = available.into_iter().collect();
        sort_ci(&mut languages);
        groups.push(LanguageGroup {
            name: OTHER_GROUP,
            languages,
        });
    }
    groups
}

fn sort_ci(names: &mut [&'static str]) {
    names.sort_by_key(|name| name.to_ascii_lowercase());
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    #[test]
    fn bundled_syntaxes_load() {
        // two-face's larger set has over 200 languages. A much smaller number means
        // that the built-in file is empty or broken, or that syntect's own small
        // set is used.
        let n = syntax_set().syntaxes().len();
        assert!(n >= 150, "expected 150+ bundled syntaxes, got {n}");
    }

    /// How bright a colour is, from 0 to 1 (Rec. 601), for the theme tests below
    /// (#36).
    fn luma(c: syntect::highlighting::Color) -> f32 {
        (0.299 * f32::from(c.r) + 0.587 * f32::from(c.g) + 0.114 * f32::from(c.b)) / 255.0
    }

    #[test]
    fn theme_mode_defaults_to_light() {
        // A new installation opens in the light theme, and so does a settings file
        // from before there was a theme.
        assert_eq!(ThemeMode::default(), ThemeMode::Light);
    }

    #[test]
    fn paired_highlight_themes_load_and_differ() {
        // The light theme has a light background, the dark theme a dark one, and
        // they are not the same theme (#36).
        let light = highlight_theme(ThemeMode::Light);
        let dark = highlight_theme(ThemeMode::Dark);
        let lbg = light
            .settings
            .background
            .expect("light theme has a background");
        let dbg = dark
            .settings
            .background
            .expect("dark theme has a background");
        assert!(luma(lbg) > 0.6, "light theme background should be light");
        assert!(luma(dbg) < 0.4, "dark theme background should be dark");
        assert_ne!(
            (lbg.r, lbg.g, lbg.b),
            (dbg.r, dbg.g, dbg.b),
            "the two themes must not share a background"
        );
    }

    #[test]
    fn every_stronger_colour_takes_the_place_of_one_in_the_theme() {
        // An update of the themes that changes one of these colours would otherwise
        // leave its entry unused (#362).
        for (mode, name, stronger) in [
            (
                ThemeMode::Light,
                EmbeddedThemeName::InspiredGithub,
                LIGHT_STRONGER,
            ),
            (
                ThemeMode::Dark,
                EmbeddedThemeName::MonokaiExtended,
                DARK_STRONGER,
            ),
        ] {
            let colours = |theme: &Theme| -> Vec<Option<u32>> {
                let hex = |c: Color| u32::from_be_bytes([c.r, c.g, c.b, c.a]);
                let items = theme.scopes.iter();
                items.map(|item| item.style.foreground.map(hex)).collect()
            };
            let built_in = colours(two_face::theme::extra().get(name));
            for (old, _) in stronger {
                assert!(
                    built_in.contains(&Some(*old)),
                    "{mode:?}: {old:08x} is not used"
                );
            }
            // All other colours stay, also white that is not see-through.
            for (was, is) in built_in.into_iter().zip(colours(highlight_theme(mode))) {
                let listed = stronger.iter().find(|&&(old, _)| Some(old) == was);
                let expected = listed.map_or(was, |&(_, new)| Some(new));
                assert!(
                    is == expected,
                    "{mode:?}: {was:08x?} became {is:08x?} and not {expected:08x?}"
                );
            }
        }
    }

    #[test]
    fn paired_themes_have_readable_contrast() {
        // In each theme, text and background must differ enough in brightness to be
        // readable (#36).
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let theme = highlight_theme(mode);
            let bg = theme.settings.background.expect("theme has a background");
            let fg = theme.settings.foreground.expect("theme has a foreground");
            assert!(
                (luma(fg) - luma(bg)).abs() > 0.3,
                "{mode:?} theme foreground/background contrast is too low to read"
            );
        }
    }

    #[test]
    fn detects_common_languages_by_extension() {
        assert_eq!(detect("/a/b/main.rs"), "Rust");
        assert_eq!(detect("script.PY"), "Python"); // upper case does not matter
        assert_eq!(detect("index.html"), "HTML");
        assert_eq!(detect(r"C:\proj\styles.css"), "CSS"); // Windows path
        assert_eq!(detect("data.json"), "JSON");
    }

    #[test]
    fn detects_modern_languages_the_default_set_lacks() {
        // syntect's own set does not have these. two-face's set must have them.
        assert_eq!(detect("Cargo.toml"), "TOML");
        assert_eq!(detect("app.ts"), "TypeScript");
        assert_eq!(detect("main.kt"), "Kotlin");
        assert_eq!(detect("View.swift"), "Swift");
        assert_eq!(detect("widget.dart"), "Dart");
    }

    #[test]
    fn extension_aliases_fill_gaps_in_the_bundled_set() {
        // Extensions that only our own list knows.
        assert_eq!(detect("tsconfig.jsonc"), "JSON");
        assert_eq!(detect("data.json5"), "JSON");
        assert_eq!(detect("logs.ndjson"), "JSON");
        assert_eq!(detect("bundle.mjs"), "JavaScript");
        assert_eq!(detect("server.cjs"), "JavaScript");
        assert_eq!(detect("App.jsx"), "JavaScript");
        assert_eq!(detect("notes.mkd"), "Markdown");
        // Jinja2 as Twig (#659). Only the last extension counts.
        for name in ["a.j2", "a.html.j2", "a.jinja", "a.jinja2"] {
            assert_eq!(detect(name), "HTML (Twig)", "{name}");
        }
        // Upper case does not matter here either.
        assert_eq!(detect("Config.JSONC"), "JSON");
    }

    #[test]
    fn every_alias_target_exists_in_the_set() {
        // An alias for a language that does not exist would give Plain Text without
        // any error.
        for (alias, target) in EXT_ALIASES {
            assert!(
                canonical(target).is_some(),
                "alias .{alias} -> {target:?} has no matching syntax"
            );
        }
    }

    /// The simple version that the index is compared with (ADR-0137): syntect's own
    /// searches through the whole set, up to three for one file.
    mod reference {
        use super::super::{EXT_ALIASES, PLAIN_TEXT, basename, extension_of, syntax_set};

        pub fn detect(path: &str) -> &'static str {
            let set = syntax_set();
            let name = basename(path);
            if let Some(ext) = extension_of(path)
                && let Some(syntax) = set
                    .find_syntax_by_extension(ext)
                    .or_else(|| set.find_syntax_by_extension(&ext.to_ascii_lowercase()))
            {
                return syntax.name.as_str();
            }
            if !name.is_empty()
                && let Some(syntax) = set.find_syntax_by_extension(name)
            {
                return syntax.name.as_str();
            }
            if let Some(ext) = extension_of(path) {
                let lower = ext.to_ascii_lowercase();
                if let Some(name) = EXT_ALIASES
                    .iter()
                    .find(|(alias, _)| *alias == lower)
                    .and_then(|(_, name)| canonical(name))
                {
                    return name;
                }
            }
            PLAIN_TEXT
        }

        pub fn canonical(name: &str) -> Option<&'static str> {
            if name == PLAIN_TEXT {
                return Some(PLAIN_TEXT);
            }
            syntax_set()
                .find_syntax_by_name(name)
                .map(|syntax| syntax.name.as_str())
        }
    }

    #[test]
    fn indexed_detection_matches_syntects_scans_for_every_known_token() {
        // Every extension and file name that any language in the set lists: as
        // written, in upper case, with a folder in front, and as the extension of a
        // file. The index must give the same language as syntect's own search, also
        // when two languages claim the same one.
        let mut checked = 0usize;
        for syntax in syntax_set().syntaxes() {
            for token in &syntax.file_extensions {
                for path in [
                    token.clone(),
                    token.to_ascii_uppercase(),
                    format!("/some/dir/{token}"),
                    format!("stem.{token}"),
                    format!(r"C:\dir\STEM.{}", token.to_ascii_uppercase()),
                ] {
                    assert_eq!(detect(&path), reference::detect(&path), "{path:?}");
                    checked += 1;
                }
            }
            // And every name of a language must give the same result.
            assert_eq!(canonical(&syntax.name), reference::canonical(&syntax.name));
        }
        assert!(checked > 500, "the set should declare hundreds of tokens");
        // The same for our own list, an unknown extension and Plain Text.
        for path in [
            "x.jsonc",
            "X.MJS",
            "a.nope",
            "",
            ".",
            "Dockerfile",
            "README",
        ] {
            assert_eq!(detect(path), reference::detect(path), "{path:?}");
        }
        assert_eq!(canonical(PLAIN_TEXT), reference::canonical(PLAIN_TEXT));
        assert_eq!(canonical("Nope"), reference::canonical("Nope"));
    }

    #[test]
    fn lowercase_fold_borrows_when_already_lower() {
        // An extension in lower case, as most are, must not allocate.
        assert!(matches!(ascii_lowercase("rs"), Cow::Borrowed("rs")));
        assert!(matches!(ascii_lowercase("日本.txt"), Cow::Borrowed(_)));
        assert_eq!(ascii_lowercase("RS"), Cow::<str>::Owned("rs".into()));
        assert_eq!(ascii_lowercase("Main.RS").as_ref(), "main.rs");
    }

    #[test]
    fn unknown_and_extensionless_paths_are_plain_text() {
        assert_eq!(detect("notes.unknownext"), PLAIN_TEXT);
        assert_eq!(detect("notes.txt"), PLAIN_TEXT); // .txt is not a syntax
        assert_eq!(detect("README"), PLAIN_TEXT); // no extension, unknown name
        assert_eq!(detect(""), PLAIN_TEXT);
        assert_eq!(detect("trailing."), PLAIN_TEXT); // empty extension
    }

    #[test]
    fn detects_well_known_files_by_full_name() {
        // Files without an extension that syntect knows by name.
        assert_eq!(detect("Dockerfile"), "Dockerfile");
        assert_eq!(detect("/repo/Makefile"), "Makefile");
        assert_eq!(detect(".gitignore"), "Git Ignore"); // found by its whole name
        // If there is an extension, it counts first, before the whole name.
        assert_eq!(detect("Cargo.toml"), "TOML");
    }

    #[test]
    fn some_files_get_their_language_from_their_folder() {
        for (path, language) in [
            ("/home/me/.ssh/config", "SSH Config"),
            (r"C:\Users\Me\.ssh\config", "SSH Config"),
            (r"C:\Users\Me\.SSH\Config", "SSH Config"),
            (".ssh/config", "SSH Config"),
            ("/etc/ssh/ssh_config.d/20-work.conf", "SSH Config"),
            ("/etc/ssh/sshd_config.d/50-cloud-init.conf", "SSHD Config"),
            ("/etc/ssh/sshd_config.d/OLD.CONF", "SSHD Config"),
            // Other files in these folders go by their name, as everywhere.
            ("/home/me/.ssh/known_hosts", "Known Hosts"),
            ("/home/me/.ssh/deploy.py", "Python"),
            ("/home/me/.ssh/config.bak", PLAIN_TEXT),
            ("/home/me/.ssh/my.conf", "nginx"),
            ("/etc/ssh/ssh_config.d/README", PLAIN_TEXT),
            ("/etc/ssh/sshd_config.d/README", PLAIN_TEXT),
            ("/etc/ssh/ssh_config.d/myconf", PLAIN_TEXT),
            ("/etc/ssh/sshd_config.d/myconf", PLAIN_TEXT),
            // Only the folder that the file is in counts.
            ("/home/me/.ssh/old/config", PLAIN_TEXT),
            ("/etc/ssh/sshd_config.d/old/a.conf", "nginx"),
            ("/repo/.git/config", PLAIN_TEXT),
            ("/home/me/my.ssh/config", PLAIN_TEXT),
            ("/etc/nginx/nginx.conf", "nginx"),
            ("config", PLAIN_TEXT),
            ("a.conf", "nginx"),
        ] {
            assert_eq!(detect(path), language, "{path}");
        }
    }

    /// Files of keys and requests are plain text, and a security key's file may have a
    /// name of its own. A `config.d` folder in `.ssh` holds SSH settings, whatever their
    /// names (#669, ADR-0335). Other names keep their language (ADR-0288).
    #[test]
    fn keys_requests_and_config_d_files_get_their_colours() {
        const PEM: &str = "Private Encrypted Mail (PEM) Key";
        for (path, language) in [
            ("/home/me/server.key", PEM),
            ("/home/me/request.csr", PEM),
            ("/home/me/.ssh/id_ed25519_sk_rk_work", PEM),
            ("/home/me/.ssh/id_ecdsa_sk_rk_work", PEM),
            ("/home/me/.ssh/id_ed25519_sk_rk_work.pub", "Public Key"),
            ("/home/me/.ssh/config.d/work", "SSH Config"),
            ("/home/me/.ssh/config.d/work.conf", "SSH Config"),
            ("/home/me/.SSH/Config.D/Work", "SSH Config"),
            // Only a `config.d` that is itself in `.ssh` counts.
            ("/home/me/config.d/work", PLAIN_TEXT),
            ("/etc/ssh/config.d/work", PLAIN_TEXT),
            ("/home/me/.ssh/config.d/old/work", PLAIN_TEXT),
            ("/home/me/.ssh/other.d/work", PLAIN_TEXT),
        ] {
            assert_eq!(detect(path), language, "{path}");
        }
    }

    /// The two shell grammars in two-face's set. A file such as `.bashrc` may get
    /// either of them, but not Plain Text (#97 item 6).
    const SHELL_SYNTAXES: &[&str] = &["Bourne Again Shell (bash)", "ShellScript (Bash)"];

    #[test]
    fn shell_dotfiles_detect_as_a_shell_not_plain_text() {
        // Names such as `.bashrc` have no extension. They must be found by their
        // whole name, and not end up as Plain Text (#97 item 6).
        for name in [
            ".bashrc",
            ".zshrc",
            ".profile",
            ".bash_profile",
            ".zprofile",
        ] {
            let got = detect(name);
            assert!(
                SHELL_SYNTAXES.contains(&got),
                "{name} should detect as a shell, got {got:?}"
            );
        }
        // A folder in front makes no difference.
        assert!(SHELL_SYNTAXES.contains(&detect("/home/user/.zshrc")));
    }

    #[test]
    fn dotless_shell_config_names_are_intentionally_plain_text() {
        // `bashrc`, `zshrc` and `profile` *without* the dot are not names of real
        // files. The real ones start with a dot (`.bashrc`, …). Plain Text is right
        // for these (ADR-0156).
        for name in ["bashrc", "zshrc", "profile"] {
            assert_eq!(detect(name), PLAIN_TEXT, "{name} is not a real filename");
        }
    }

    #[test]
    fn catalog_covers_every_syntax_exactly_once() {
        // All groups together must have every language of the set except Plain
        // Text and those that are not listed, and none of them twice.
        let mut flattened: Vec<&str> = Vec::new();
        for group in catalog() {
            flattened.extend(group.languages.iter().copied());
        }
        let unique: BTreeSet<&str> = flattened.iter().copied().collect();
        assert_eq!(
            unique.len(),
            flattened.len(),
            "a syntax appears in more than one group"
        );

        let expected: BTreeSet<&str> = syntax_set()
            .syntaxes()
            .iter()
            .map(|s| s.name.as_str())
            .filter(|n| *n != PLAIN_TEXT && !NOT_LISTED.contains(n))
            .collect();
        assert_eq!(
            unique, expected,
            "catalog must list every other syntax exactly once"
        );
    }

    #[test]
    fn only_the_placeholder_and_two_ssh_helpers_are_not_in_the_list() {
        let listed: BTreeSet<&str> = catalog()
            .iter()
            .flat_map(|group| group.languages.iter().copied())
            .collect();
        let set = syntax_set().syntaxes().iter().map(|s| s.name.as_str());
        let missing: BTreeSet<&str> = set.filter(|name| !listed.contains(name)).collect();
        let expected = [PLAIN_TEXT, "Left out", "SSH Common", "SSH Crypto"];
        assert_eq!(missing, BTreeSet::from(expected));
        // Hidden too, but `.tfstate` files open in it (ADR-0285).
        assert!(listed.contains(detect("terraform.tfstate")));
    }

    #[test]
    fn popular_group_leads_and_contains_rust() {
        let groups = catalog();
        assert_eq!(groups[0].name, "Popular");
        assert!(groups[0].languages.contains(&"Rust"));
    }

    #[test]
    fn group_languages_are_sorted_case_insensitively() {
        // This compares the names themselves and does not sort them again with
        // `sort_ci`. The list was *made* with `sort_ci`, so sorting it once more
        // would change nothing even if `sort_ci` did nothing at all.
        for group in catalog() {
            assert!(!group.languages.is_empty(), "group {} is empty", group.name);
            for pair in group.languages.windows(2) {
                // In variables of their own, because an index inside the message
                // only runs when the test fails, and the coverage check would then
                // count that line as not covered.
                let (lo, hi) = (pair[0], pair[1]);
                assert!(
                    lo.to_ascii_lowercase() <= hi.to_ascii_lowercase(),
                    "group {} is not sorted: {lo:?} precedes {hi:?}",
                    group.name
                );
            }
        }
    }

    proptest! {
        /// Whatever the string (paths, separators, any characters), `detect` does
        /// not panic, returns a known language and agrees with syntect's own
        /// search.
        #[test]
        fn detect_never_panics_and_returns_known(path in ".{0,200}") {
            let name = detect(&path);
            prop_assert!(canonical(name).is_some(), "detect returned unknown name: {name:?}");
            prop_assert_eq!(name, reference::detect(&path));
        }

        /// Paths with names and extensions that look real (upper and lower case,
        /// both separators, a dot at the front) give the same language with the
        /// index as with syntect's own search.
        #[test]
        fn indexed_detect_matches_scans_on_path_shapes(
            dir in "(/[a-z]{1,4}|C:\\\\[A-Z]{1,3}){0,2}",
            stem in "[.]?[A-Za-z_]{0,6}",
            ext in "(rs|RS|Py|toml|JSONC|mjs|txt|nope|md|Dockerfile|gitignore|)",
        ) {
            let path = format!("{dir}/{stem}.{ext}");
            prop_assert_eq!(detect(&path), reference::detect(&path));
            let bare = format!("{dir}/{stem}{ext}");
            prop_assert_eq!(detect(&bare), reference::detect(&bare));
        }
    }
}
