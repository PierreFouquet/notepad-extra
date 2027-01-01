//! The keyboard shortcuts (#39): which keys there are, and the message that each one
//! gives. This is the only table of them (ADR-0160). [`crate::keyboard`] calls [`on_key`]
//! for every key press and sends the message (ADR-0237).

use crate::{FindField, Message, keyboard};
use notepad_core as core;
use std::env::consts::OS;

/// Turn a key press into a [`Message`] for the keyboard shortcuts (#39), whatever has
/// the focus. `at` is the widget that has it. In a field of the find bar, Undo and Redo
/// become [`Message::UndoIn`] and [`Message::RedoIn`] (#224), and the three keys that open
/// the bar become [`Message::GoToField`] (#231).
/// For a key without Ctrl, Cmd or Alt it can be `None` although something has the focus,
/// because nobody has looked.
///
/// * **F3 / Shift+F3**: find the next / previous match.
/// * **Escape**: close the About panel or the find bar. [`crate::Shell::dispatch`] looks which
///   is open.
/// * **Ctrl+Tab / Ctrl+Shift+Tab**: the next / previous tab, with Ctrl on a Mac too (#248).
/// * Ctrl or Cmd with another key: see [`command_shortcut`]. If `key` is no shortcut,
///   `modified_key` counts, which is what it types with Shift and Num Lock (#367). A
///   French keyboard types 0 only with Shift.
pub fn on_key(
    at: Option<&iced::advanced::widget::Id>,
    key: &iced::keyboard::Key,
    modified_key: &iced::keyboard::Key,
    physical_key: iced::keyboard::key::Physical,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    use iced::keyboard::Key;
    use iced::keyboard::key::Named;

    match key.as_ref() {
        Key::Named(Named::F3) => {
            return Some(if modifiers.shift() {
                Message::FindPrev
            } else {
                Message::FindNext
            });
        }
        Key::Named(Named::Escape) => return Some(Message::Escape),
        Key::Named(Named::Tab)
            if modifiers - iced::keyboard::Modifiers::SHIFT == iced::keyboard::Modifiers::CTRL =>
        {
            return Some(Message::NextTab {
                back: modifiers.shift(),
            });
        }
        _ => {}
    }
    let message = command_shortcut(key, physical_key, modifiers, OS)
        .or_else(|| command_shortcut(modified_key, physical_key, modifiers, OS))?;
    let field = FindField::ALL
        .into_iter()
        .find(|field| at == Some(&field.id()));
    Some(match (message, field) {
        (Message::Core(core::Message::Undo), Some(field)) => Message::UndoIn(field),
        (Message::Core(core::Message::Redo), Some(field)) => Message::RedoIn(field),
        (Message::OpenFind(to), Some(_)) => Message::GoToField(to),
        (message, _) => message,
    })
}

/// The shortcuts made of Ctrl or Cmd and a character (#39). [`on_key`] looks a
/// key up here.
///
/// * **Ctrl/Cmd+N / O / S**: new, open, save. **Shift** with `S` is save as.
/// * **Ctrl/Cmd+Z / Ctrl/Cmd+Shift+Z / Ctrl/Cmd+Y**: undo, redo, redo.
/// * **Ctrl/Cmd+F / H / G**: open the find bar with the caret in the find, replace or
///   go-to-line field (#128, ADR-0164).
/// * **Ctrl/Cmd+W**: close the active tab (#248).
/// * **Ctrl/Cmd+ = / + / - / _ / 0**: zoom in, in, out, out, back to normal.
/// * **Ctrl/Cmd+Q**: quit, but ask about unsaved changes first (#69).
///
/// [`iced::keyboard::Modifiers::command`] is Cmd (⌘) on macOS and Ctrl elsewhere, so
/// one table is enough. If `key` types a letter that is not Latin, `physical_key` counts,
/// the place of the key on an English keyboard (#222). Everything else gives `None`:
/// ordinary typing, and the editor's own Ctrl+C/V/X/A. `system` is for [`keyboard::types`].
fn command_shortcut(
    key: &iced::keyboard::Key,
    physical_key: iced::keyboard::key::Physical,
    modifiers: iced::keyboard::Modifiers,
    system: &str,
) -> Option<Message> {
    if !modifiers.command() || keyboard::types(modifiers, system) {
        return None;
    }
    match key.to_latin(physical_key)?.to_ascii_lowercase() {
        'n' => Some(Message::Core(core::Message::NewTab)),
        'o' => Some(Message::Core(core::Message::OpenRequested)),
        's' => Some(if modifiers.shift() {
            Message::SaveAs
        } else {
            Message::Core(core::Message::SaveRequested)
        }),
        'z' => Some(if modifiers.shift() {
            Message::Core(core::Message::Redo)
        } else {
            Message::Core(core::Message::Undo)
        }),
        'y' => Some(Message::Core(core::Message::Redo)),
        'f' => Some(Message::OpenFind(FindField::Find)),
        'h' => Some(Message::OpenFind(FindField::Replace)),
        'g' => Some(Message::OpenFind(FindField::GoTo)),
        'w' => Some(Message::CloseActiveTab),
        '=' | '+' => Some(Message::Core(core::Message::ZoomIn)),
        '-' | '_' => Some(Message::Core(core::Message::ZoomOut)),
        '0' => Some(Message::Core(core::Message::ZoomReset)),
        // Quit, after asking about unsaved changes (#69). macOS needs this one: its ⌘Q
        // can end the app without a `CloseRequested` event for the window. On Linux and
        // Windows it does the same as ✕.
        'q' => Some(Message::Core(core::Message::QuitRequested)),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use iced::keyboard::key::{Code, Named, NativeCode, Physical};
    use iced::keyboard::{Key, Modifiers};

    /// A key for a character, as the app gets it from iced: the key without Shift.
    pub fn ch(c: &str) -> Key {
        Key::Character(c.into())
    }

    /// The "command" modifier: ⌘ on macOS and Ctrl elsewhere. With it, the tests check
    /// what the app does on each system.
    pub fn cmd() -> Modifiers {
        Modifiers::COMMAND
    }

    /// [`super::on_key`] for a key whose place on the keyboard does not matter.
    pub fn on_key(key: Key, modifiers: Modifiers) -> Option<Message> {
        let nowhere = Physical::Unidentified(NativeCode::Unidentified);
        super::on_key(None, &key, &key, nowhere, modifiers)
    }

    #[test]
    fn letters_with_ctrl_or_cmd_send_their_commands() {
        // Each letter with Ctrl/Cmd gives the message that belongs to it (#39).
        // `on_key` gives it, whatever has the focus.
        assert!(matches!(
            on_key(ch("n"), cmd()),
            Some(Message::Core(core::Message::NewTab))
        ));
        assert!(matches!(
            on_key(ch("o"), cmd()),
            Some(Message::Core(core::Message::OpenRequested))
        ));
        assert!(matches!(
            on_key(ch("s"), cmd()),
            Some(Message::Core(core::Message::SaveRequested))
        ));
        assert!(matches!(
            on_key(ch("z"), cmd()),
            Some(Message::Core(core::Message::Undo))
        ));
        assert!(matches!(
            on_key(ch("y"), cmd()),
            Some(Message::Core(core::Message::Redo))
        ));
        // Find, Replace and Go to line open the same bar, but each puts the caret in
        // its own field (#128). So check the *field* as well. Otherwise nobody would
        // notice if all three went to the same one.
        for (c, want) in [
            ("f", FindField::Find),
            ("h", FindField::Replace),
            ("g", FindField::GoTo),
        ] {
            match on_key(ch(c), cmd()) {
                Some(Message::OpenFind(got)) => {
                    assert_eq!(got, want, "Ctrl+{c} should focus {want:?}, not {got:?}")
                }
                other => panic!("Ctrl+{c} should open the find bar, got {other:?}"),
            }
        }
    }

    #[test]
    fn shift_picks_the_second_command_of_a_key() {
        // With Shift, Save becomes Save As, Undo becomes Redo, and F3 finds the
        // previous match.
        assert!(matches!(
            on_key(ch("s"), cmd() | Modifiers::SHIFT),
            Some(Message::SaveAs)
        ));
        assert!(matches!(
            on_key(ch("z"), cmd() | Modifiers::SHIFT),
            Some(Message::Core(core::Message::Redo))
        ));
        assert!(matches!(
            on_key(Key::Named(Named::F3), Modifiers::SHIFT),
            Some(Message::FindPrev)
        ));
    }

    #[test]
    fn both_characters_of_each_zoom_key_work() {
        // Ctrl+= and Ctrl++ both zoom in, Ctrl+- and Ctrl+_ both zoom out, and Ctrl+0
        // goes back to the normal size. Each pair of characters is usually on one key.
        for c in ["=", "+"] {
            assert!(matches!(
                on_key(ch(c), cmd()),
                Some(Message::Core(core::Message::ZoomIn))
            ));
        }
        for c in ["-", "_"] {
            assert!(matches!(
                on_key(ch(c), cmd()),
                Some(Message::Core(core::Message::ZoomOut))
            ));
        }
        assert!(matches!(
            on_key(ch("0"), cmd()),
            Some(Message::Core(core::Message::ZoomReset))
        ));
    }

    #[test]
    fn f3_and_escape_work_without_ctrl_or_cmd() {
        // These two shortcuts need no Ctrl or Cmd.
        assert!(matches!(
            on_key(Key::Named(Named::F3), Modifiers::empty()),
            Some(Message::FindNext)
        ));
        assert!(matches!(
            on_key(Key::Named(Named::Escape), Modifiers::empty()),
            Some(Message::Escape)
        ));
    }

    #[test]
    fn shortcuts_ignore_the_letter_case_of_the_key() {
        // Some keyboard layouts send the capital letter. The table is asked with the
        // small one, so Ctrl+Shift+S is still Save As.
        assert!(matches!(
            on_key(ch("S"), cmd() | Modifiers::SHIFT),
            Some(Message::SaveAs)
        ));
        assert!(matches!(
            on_key(ch("N"), cmd()),
            Some(Message::Core(core::Message::NewTab))
        ));
    }

    #[test]
    fn plain_keys_and_unused_shortcuts_are_left_alone() {
        // Plain typing, without Ctrl or Cmd, is never a shortcut, so the editor still
        // gets it.
        assert!(on_key(ch("n"), Modifiers::empty()).is_none());
        assert!(on_key(ch("a"), Modifiers::empty()).is_none());
        // Nor is a letter with Alt alone.
        assert!(on_key(ch("s"), Modifiers::ALT).is_none());
        // The editor's own Ctrl+C/V/X/A, and Ctrl with any key that is no shortcut,
        // give nothing here, so the widget deals with them. (Ctrl+Q is not in this
        // list, because it is the shortcut for quitting, #69.)
        for c in ["c", "v", "x", "a", "1"] {
            assert!(
                on_key(ch(c), cmd()).is_none(),
                "Ctrl+{c} is not a shortcut of the app"
            );
        }
        // A named key that is no shortcut gives nothing either.
        assert!(on_key(Key::Named(Named::Enter), Modifiers::empty()).is_none());
    }

    /// What Ctrl or Cmd does together with the key at `place` if that key types `c`.
    fn command_at(place: Code, c: &str) -> String {
        command_with(place, ch(c), ch(c))
    }

    /// The same for a key that types something else with Shift or Num Lock.
    fn command_with(place: Code, key: Key, modified: Key) -> String {
        let place = Physical::Code(place);
        format!("{:?}", super::on_key(None, &key, &modified, place, cmd()))
    }

    /// #248
    #[test]
    fn ctrl_tab_changes_tabs_and_uses_ctrl_on_a_mac_too() {
        let tab = || Key::Named(Named::Tab);
        for (held, back) in [
            (Modifiers::CTRL, false),
            (Modifiers::CTRL | Modifiers::SHIFT, true),
        ] {
            let got = on_key(tab(), held);
            assert!(matches!(got, Some(Message::NextTab { back: b }) if b == back));
        }
        for held in [
            Modifiers::empty(),
            Modifiers::ALT,
            Modifiers::LOGO,
            Modifiers::CTRL | Modifiers::ALT,
            Modifiers::CTRL | Modifiers::LOGO,
        ] {
            assert!(on_key(tab(), held).is_none(), "{held:?}");
        }
        assert!(matches!(
            on_key(ch("w"), cmd()),
            Some(Message::CloseActiveTab)
        ));
    }

    /// #389. Of several shortcuts for the same thing, one is enough.
    #[test]
    fn the_man_page_names_every_shortcut() {
        let man = include_str!("../../../packaging/linux/notepad-extra.1");
        let names = |shortcut: &str| {
            man.split_whitespace()
                .any(|word| word.trim_matches('"') == shortcut)
        };
        let mut found = std::collections::BTreeMap::<String, bool>::new();
        for (held, prefix) in [(cmd(), "Ctrl+"), (cmd() | Modifiers::SHIFT, "Ctrl+Shift+")] {
            for key in ' '..='~' {
                let key = key.to_ascii_uppercase().to_string();
                if let Some(message) = on_key(ch(&key), held) {
                    *found.entry(format!("{message:?}")).or_default() |=
                        names(&format!("{prefix}{key}"));
                }
            }
        }
        assert!(found.contains_key("Core(QuitRequested)"));
        let missing: Vec<_> = found.iter().filter(|(_, named)| !**named).collect();
        assert!(missing.is_empty(), "{missing:?}");
        for shortcut in [
            "F3",
            "Shift+F3",
            "Esc",
            "Tab",
            "Shift+Tab",
            "Ctrl+Tab",
            "Ctrl+Shift+Tab",
        ] {
            assert!(names(shortcut), "{shortcut}");
        }
    }

    #[test]
    fn a_letter_that_is_not_latin_counts_as_the_place_of_its_key() {
        // Each row: the key on an English keyboard, and what it types there, on a
        // Russian and on a Greek keyboard.
        for (place, english, russian, greek) in [
            (Code::KeyN, "n", "т", "ν"),
            (Code::KeyO, "o", "щ", "ο"),
            (Code::KeyS, "s", "ы", "σ"),
            (Code::KeyZ, "z", "я", "ζ"),
            (Code::KeyY, "y", "н", "υ"),
            (Code::KeyF, "f", "а", "φ"),
            (Code::KeyH, "h", "р", "η"),
            (Code::KeyG, "g", "п", "γ"),
        ] {
            let wanted = command_at(place, english);
            assert_ne!(wanted, "None");
            assert_eq!(command_at(place, russian), wanted, "Russian {russian}");
            assert_eq!(command_at(place, greek), wanted, "Greek {greek}");
        }
        assert_eq!(command_at(Code::KeyQ, "й"), "Some(Core(QuitRequested))");
        // A Greek keyboard has a `;` there, and that counts as itself.
        assert_eq!(command_at(Code::KeyQ, ";"), "None");
        // A Thai keyboard has a letter in the place of the 0.
        assert_eq!(command_at(Code::Digit0, "จ"), "Some(Core(ZoomReset))");
        let place = Physical::Code(Code::KeyS);
        let (key, held) = (ch("ы"), cmd() | Modifiers::SHIFT);
        let save_as = super::on_key(None, &key, &key, place, held);
        assert!(matches!(save_as, Some(Message::SaveAs)));
    }

    #[test]
    fn a_latin_letter_or_a_sign_counts_wherever_its_key_is() {
        for (keyboard, place, c, wanted) in [
            ("French", Code::KeyW, "z", "Some(Core(Undo))"),
            ("French", Code::KeyZ, "w", "Some(CloseActiveTab)"),
            ("French", Code::KeyA, "q", "Some(Core(QuitRequested))"),
            ("French", Code::KeyQ, "a", "None"),
            ("French", Code::Digit6, "-", "Some(Core(ZoomOut))"),
            ("Dvorak", Code::KeyY, "f", "Some(OpenFind(Find))"),
            ("Dvorak", Code::KeyF, "u", "None"),
            ("Dvorak", Code::KeyQ, "'", "None"),
            ("Turkish", Code::Equal, "-", "Some(Core(ZoomOut))"),
            ("Turkish", Code::KeyI, "ı", "None"),
        ] {
            assert_eq!(command_at(place, c), wanted, "{keyboard} {c}");
        }
    }

    /// #367
    #[test]
    fn a_digit_or_sign_that_needs_shift_or_num_lock_counts_with_it() {
        let insert = || Key::Named(Named::Insert);
        for (keyboard, place, key, modified, wanted) in [
            (
                "French",
                Code::Digit0,
                ch("à"),
                ch("0"),
                "Some(Core(ZoomReset))",
            ),
            (
                "Czech",
                Code::Digit0,
                ch("é"),
                ch("0"),
                "Some(Core(ZoomReset))",
            ),
            (
                "Hungarian",
                Code::Digit7,
                ch("7"),
                ch("="),
                "Some(Core(ZoomIn))",
            ),
            (
                "Turkish",
                Code::Digit4,
                ch("4"),
                ch("+"),
                "Some(Core(ZoomIn))",
            ),
            (
                "number pad",
                Code::Numpad0,
                insert(),
                ch("0"),
                "Some(Core(ZoomReset))",
            ),
            // Without Shift or Num Lock it is not that character.
            ("French", Code::Digit0, ch("à"), ch("à"), "None"),
            ("number pad", Code::Numpad0, insert(), insert(), "None"),
            // If the key is a shortcut without Shift, that one counts.
            (
                "French",
                Code::Digit6,
                ch("-"),
                ch("6"),
                "Some(Core(ZoomOut))",
            ),
            (
                "German",
                Code::Digit0,
                ch("0"),
                ch("="),
                "Some(Core(ZoomReset))",
            ),
            // The letters a, c, v and x with Shift are not for the table either.
            ("English", Code::KeyC, ch("c"), ch("C"), "None"),
        ] {
            let got = command_with(place, key.clone(), modified);
            assert_eq!(got, wanted, "{keyboard} {key:?}");
        }
    }

    #[test]
    fn ctrl_and_alt_together_are_no_shortcut_on_windows() {
        // They are AltGr there, and with Q a German keyboard types `@`.
        let held = cmd() | Modifiers::CTRL | Modifiers::ALT;
        let nowhere = Physical::Unidentified(NativeCode::Unidentified);
        let quit = |system| command_shortcut(&ch("q"), nowhere, held, system);
        assert!(quit("windows").is_none());
        assert!(quit("linux").is_some());
        assert_eq!(on_key(ch("q"), held).is_none(), OS == "windows");
    }
}
