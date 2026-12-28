//! The fonts: one that is built in, and those of the computer (#61).
//!
//! DejaVu Sans Mono is part of the program ([`BUNDLED_FONT_FACES`]) and the default
//! for the editor and the interface, so the app can show text on a computer without
//! any fonts (ADR-0061). Its source and licence: `fonts/ATTRIBUTION.md`.
//!
//! All the other fonts in the two pickers are the ones installed on the computer
//! ([`available_families`]).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use iced::Font;

/// The family that is built in, so it always works. It must stay the same as
/// [`notepad_core::State::DEFAULT_EDITOR_FONT`] and
/// [`notepad_core::State::DEFAULT_UI_FONT`]. Otherwise the default font would be one
/// that the computer may not have.
pub const BUNDLED_FAMILY: &str = "DejaVu Sans Mono";

/// The font files of [`BUNDLED_FAMILY`], exactly as published: normal, bold, oblique
/// and bold oblique. `run` registers them with iced at the start.
pub const BUNDLED_FONT_FACES: &[&[u8]] = &[
    include_bytes!("../fonts/dejavu-sans-mono/DejaVuSansMono.ttf"),
    include_bytes!("../fonts/dejavu-sans-mono/DejaVuSansMono-Bold.ttf"),
    include_bytes!("../fonts/dejavu-sans-mono/DejaVuSansMono-Oblique.ttf"),
    include_bytes!("../fonts/dejavu-sans-mono/DejaVuSansMono-BoldOblique.ttf"),
];

/// The family that iced loads on every computer and draws a few symbols in. It has no
/// letters, so the app does not use it for text (#280).
pub const SYMBOL_FAMILY: &str = "Iced-Icons";

/// The [`iced::Font`] for the family called `name`. An empty name gives the bundled
/// family.
///
/// iced wants a font name that lives as long as the program. So each name is stored
/// once and never freed (see [`intern`]). That is a few short strings, one per font
/// ever chosen, and `view` can call this on every frame.
pub fn resolve(name: &str) -> Font {
    let name = name.trim();
    let name = if name.is_empty() {
        BUNDLED_FAMILY
    } else {
        name
    };
    Font::with_name(intern(name))
}

/// `name` as a string that lives as long as the program, which [`Font::with_name`]
/// needs. The first call for a name stores it for good, and later calls return the
/// same copy.
fn intern(name: &str) -> &'static str {
    if name == BUNDLED_FAMILY {
        return BUNDLED_FAMILY;
    }
    static CACHE: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().expect("font intern cache poisoned");
    if let Some(&s) = map.get(name) {
        return s;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    map.insert(name.to_owned(), leaked);
    leaked
}

/// The families the pickers offer, sorted and without duplicates: the bundled one and
/// all that are installed on the computer. The list is made once, so a font installed
/// later appears after a restart.
///
/// The names come from the font database that iced draws with, so iced can use every
/// family in the list.
pub fn available_families() -> &'static [String] {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut set: BTreeSet<String> = BTreeSet::new();
        // Offered even if the font database is empty or cannot be read.
        set.insert(BUNDLED_FAMILY.to_string());
        if let Ok(mut system) = iced_graphics::text::font_system().write() {
            for face in system.raw().db().faces() {
                if let Some((family, _language)) = face.families.first() {
                    set.insert(family.clone());
                }
            }
        }
        set.remove(SYMBOL_FAMILY);
        set.into_iter().collect()
    })
}

/// Give iced the fonts of [`BUNDLED_FAMILY`], also as its default font and its monospace one. A
/// test needs that before its first text, because the computer may have other fonts or none at
/// all (#504).
#[cfg(test)]
pub fn load_bundled() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut system = iced_graphics::text::font_system().write().unwrap();
        for face in BUNDLED_FONT_FACES {
            system.load_font((*face).into());
        }
        let fonts = system.raw().db_mut();
        fonts.set_sans_serif_family(BUNDLED_FAMILY);
        fonts.set_monospace_family(BUNDLED_FAMILY);
    });
}

/// A family that is like the built-in one with every letter twice as wide, so that a test can
/// tell by the layout whether a text is in the font that was picked. Call this in a process of
/// its own: the fonts are the same for the whole process.
#[cfg(test)]
pub fn load_wide() -> &'static str {
    const NAME: &str = "Wide Test Font";
    load_bundled();
    let mut bytes = BUNDLED_FONT_FACES[0].to_vec();
    let number = |b: &[u8], at: usize| usize::from(u16::from_be_bytes([b[at], b[at + 1]]));
    let long = |b: &[u8], at: usize| number(b, at) << 16 | number(b, at + 2);
    // The list of the tables, 16 bytes for each: its name, a checksum, its place and length.
    let table = |b: &[u8], name: &[u8]| {
        let entry = (0..number(b, 4)).map(|i| 12 + 16 * i);
        let entry = entry.into_iter().find(|&at| &b[at..at + 4] == name);
        long(b, entry.expect("the table") + 8)
    };
    // `hhea` says how many letters `hmtx` gives a width, in 4 bytes each.
    let letters = number(&bytes, table(&bytes, b"hhea") + 34);
    let widths = table(&bytes, b"hmtx");
    for at in (0..letters).map(|i| widths + 4 * i) {
        let width = u16::try_from(2 * number(&bytes, at)).expect("a width");
        bytes[at..at + 2].copy_from_slice(&width.to_be_bytes());
    }
    let mut system = iced_graphics::text::font_system().write().unwrap();
    let db = system.raw().db_mut();
    db.load_font_data(bytes);
    let mut face = db.faces().last().expect("the face").clone();
    db.remove_face(face.id);
    face.families[0].0 = NAME.to_owned();
    db.push_face_info(face);
    NAME
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::font::Family;

    /// Checks that iced has the app's own font files, and that a text for which no font is set is
    /// in this font and not in one of the computer (#504).
    fn check_the_default_fonts() {
        use iced_graphics::text::cosmic_text::{Family, fontdb::Source};
        let mut system = iced_graphics::text::font_system().write().unwrap();
        let db = system.raw().db();
        // The computer may have this font too, but iced reads that one from a file.
        let own = db.faces().filter(|face| {
            face.families[0].0 == BUNDLED_FAMILY && matches!(face.source, Source::Binary(_))
        });
        assert_eq!(own.count(), BUNDLED_FONT_FACES.len());
        for family in [Family::SansSerif, Family::Monospace] {
            assert_eq!(db.family_name(&family), BUNDLED_FAMILY, "{family:?}");
        }
    }

    #[test]
    fn a_test_with_the_app_draws_in_the_bundled_font() {
        // The fonts are the same for the whole process, so this needs one of its own.
        if crate::tests::alone("fonts::tests::a_test_with_the_app_draws_in_the_bundled_font") {
            let _ = crate::Shell::new();
            check_the_default_fonts();
        }
    }

    #[test]
    fn a_test_with_only_an_editor_draws_in_the_bundled_font() {
        if crate::tests::alone("fonts::tests::a_test_with_only_an_editor_draws_in_the_bundled_font")
        {
            let _ = crate::tests::content_of("");
            check_the_default_fonts();
        }
    }

    /// Whether `bytes` start like a TrueType or OpenType file (`sfnt`).
    fn is_sfnt(bytes: &[u8]) -> bool {
        matches!(
            bytes.get(0..4),
            Some([0x00, 0x01, 0x00, 0x00]) // TrueType outlines
                | Some(b"true")            // Apple TrueType
                | Some(b"OTTO")            // CFF / OpenType outlines
                | Some(b"ttcf") // TrueType collection
        )
    }

    #[test]
    fn all_bundled_faces_are_real_fonts() {
        // Without these files the app has no font of its own (#61). Each must be there,
        // have a plausible size and start like a font.
        assert_eq!(BUNDLED_FONT_FACES.len(), 4, "Book/Bold/Oblique/BoldOblique");
        for (i, face) in BUNDLED_FONT_FACES.iter().enumerate() {
            assert!(face.len() > 10_000, "face {i} implausibly small");
            assert!(is_sfnt(face), "face {i} is not a valid sfnt font");
        }
    }

    #[test]
    fn resolve_maps_a_name_to_that_family() {
        assert_eq!(resolve("Arial").family, Family::Name("Arial"));
        assert_eq!(
            resolve(BUNDLED_FAMILY).family,
            Family::Name("DejaVu Sans Mono")
        );
    }

    #[test]
    fn resolve_trims_and_defaults_empty_to_the_bundled_family() {
        assert_eq!(
            resolve("   ").family,
            Family::Name("DejaVu Sans Mono"),
            "an empty/whitespace name falls back to the bundled family"
        );
        assert_eq!(
            resolve("  Fira Code  ").family,
            Family::Name("Fira Code"),
            "surrounding whitespace is trimmed"
        );
    }

    #[test]
    fn interning_is_stable_across_calls() {
        // Both calls must return the same copy of the name. Otherwise `view`, which
        // calls `resolve` on every frame, would use more memory with each frame.
        let (a, b) = ("Some Installed Face", "Some Installed Face");
        let (Family::Name(x), Family::Name(y)) = (resolve(a).family, resolve(b).family) else {
            panic!("expected named families");
        };
        assert!(
            std::ptr::eq(x, y),
            "same name must intern to the same pointer"
        );
    }

    /// In it, every label of the app would be gone (#280).
    #[test]
    fn the_font_for_iceds_symbols_is_not_offered() {
        use iced::advanced::text::Renderer;
        // This is the one that iced draws with, and iced has loaded it.
        let symbols = iced::Renderer::ICON_FONT.family;
        assert_eq!(symbols, Family::Name(SYMBOL_FAMILY));
        let is_loaded = {
            let mut system = iced_graphics::text::font_system().write().unwrap();
            let mut faces = system.raw().db().faces();
            faces.any(|face| face.families[0].0 == SYMBOL_FAMILY)
        };
        assert!(is_loaded);

        assert!(!available_families().contains(&SYMBOL_FAMILY.to_string()));
    }

    #[test]
    fn available_families_always_contains_the_bundled_family() {
        // The fonts are the same for the whole process, so this needs one of its own.
        if !crate::tests::alone(
            "fonts::tests::available_families_always_contains_the_bundled_family",
        ) {
            return;
        }
        // A computer that has two faces of one family, and nothing else. Many have the
        // bundled family too, and then the list would have it anyway.
        let mut system = iced_graphics::text::font_system().write().unwrap();
        let db = system.raw().db_mut();
        db.load_font_data(BUNDLED_FONT_FACES[0].to_vec());
        let mut face = db.faces().last().unwrap().clone();
        for id in db.faces().map(|face| face.id).collect::<Vec<_>>() {
            db.remove_face(id);
        }
        face.families[0].0 = "An Installed Face".to_string();
        db.push_face_info(face.clone());
        db.push_face_info(face);
        drop(system);

        // Sorted and without duplicates, as the picker shows them.
        assert_eq!(available_families(), ["An Installed Face", BUNDLED_FAMILY]);
    }
}
