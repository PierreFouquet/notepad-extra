#![no_main]
//! Fuzz the pure update core with random streams of messages. Whatever the shell
//! sends, and in whatever order, the core must never panic, and what is checked
//! below must hold after every step.

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use notepad_core::{
    DiskMeta, FileEncoding, FindOption, Look, Message, State, TabId, TextOp, ThemeChoice, encoding,
    update,
};
use std::io::ErrorKind;
use std::path::PathBuf;

/// Makes one kind of message out of random bytes.
type Make = fn(&mut Unstructured) -> arbitrary::Result<Message>;

// Built by hand, not derived on the core types (ADR-0107). The test
// `the_fuzz_target_makes_every_kind_of_message` in the core's `app.rs` looks here for the
// exact text `Ok(Message::Name` of every kind.
//
// Numbers are small. An id made of 8 random bytes belongs to no open document, so the
// core would ignore it, and such a line or selection would be past the end of the text.
const MESSAGES: &[Make] = &[
    |_| Ok(Message::NewTab),
    |_| Ok(Message::OpenRequested),
    |_| Ok(Message::SaveRequested),
    |u| Ok(Message::SaveAsRequested { id: arb_id(u)? }),
    |u| Ok(Message::Edited(String::arbitrary(u)?)),
    |u| {
        Ok(Message::PartEdited {
            range: u.int_in_range(0..=8)?..u.int_in_range(0..=8)?,
            text: String::arbitrary(u)?,
        })
    },
    |_| Ok(Message::Undo),
    |_| Ok(Message::Redo),
    |u| Ok(Message::TabSelected(u.int_in_range(0usize..=8)?)),
    |u| Ok(Message::TabClosed(arb_id(u)?)),
    |u| {
        Ok(Message::FileLoaded {
            path: arb_path(u)?,
            content: String::arbitrary(u)?,
            encoding: FileEncoding::default(),
            lossy: bool::arbitrary(u)?,
            disk: None,
        })
    },
    |u| {
        Ok(Message::FileReloaded {
            id: arb_id(u)?,
            content: String::arbitrary(u)?,
            encoding: FileEncoding::default(),
            lossy: bool::arbitrary(u)?,
            disk: None,
        })
    },
    |u| {
        Ok(Message::SavePathChosen {
            id: arb_id(u)?,
            path: arb_path(u)?,
        })
    },
    |u| {
        Ok(Message::FileSaved {
            id: arb_id(u)?,
            path: arb_path(u)?,
            disk: None,
            content: String::arbitrary(u)?.into(),
            encoding: FileEncoding::default(),
        })
    },
    |u| {
        Ok(Message::SaveFailed {
            partly: u.arbitrary()?,
            id: arb_id(u)?,
            path: arb_path(u)?,
            content: String::arbitrary(u)?.into(),
        })
    },
    // Find, Replace and Go to line (#33). The check of `find.current` below
    // finds a match that is out of date, for example after an undo made the
    // text shorter.
    |_| Ok(Message::FindOpened),
    |u| Ok(Message::FindOpenedWith(String::arbitrary(u)?)),
    |_| Ok(Message::FindClosed),
    |u| Ok(Message::FindQueryChanged(String::arbitrary(u)?)),
    |u| Ok(Message::ReplaceTextChanged(String::arbitrary(u)?)),
    |u| {
        Ok(Message::FindOptionToggled(*u.choose(&[
            FindOption::CaseSensitive,
            FindOption::WholeWord,
            FindOption::Regex,
        ])?))
    },
    |u| {
        Ok(Message::FindNext {
            selection: (u.int_in_range(0..=8)?, u.int_in_range(0..=8)?),
        })
    },
    |u| {
        Ok(Message::FindPrev {
            selection: (u.int_in_range(0..=8)?, u.int_in_range(0..=8)?),
        })
    },
    |u| {
        Ok(Message::ReplaceNext {
            selection: (u.int_in_range(0..=8)?, u.int_in_range(0..=8)?),
        })
    },
    |u| {
        Ok(Message::ReplaceAll {
            selection: (u.int_in_range(0..=8)?, u.int_in_range(0..=8)?),
        })
    },
    |u| Ok(Message::GoToLine(u.int_in_range(0..=8)?)),
    // Text operations (#54), on a selection or on the whole document.
    |u| {
        Ok(Message::TextOperation {
            op: arb_text_op(u)?,
            selection: (u.int_in_range(0..=8)?, u.int_in_range(0..=8)?),
        })
    },
    // Closing an unsaved tab (#31): discard, save and close, or give up saving.
    |u| Ok(Message::TabCloseDiscard(arb_id(u)?)),
    |u| Ok(Message::TabCloseSave(arb_id(u)?)),
    |u| {
        let (id, asks_still) = (arb_id(u)?, u.arbitrary()?);
        Ok(Message::SaveAbandoned { id, asks_still })
    },
    |u| {
        let (id, asks_still) = (arb_id(u)?, u.arbitrary()?);
        Ok(Message::SavePathTaken {
            id,
            path: arb_path(u)?,
            asks_still,
        })
    },
    // Zoom (#35), mixed with everything else, so that the limits of the font
    // size are tested too.
    |_| Ok(Message::ZoomIn),
    |_| Ok(Message::ZoomOut),
    |_| Ok(Message::ZoomReset),
    // The other settings, and the language and the encoding of a tab.
    |_| Ok(Message::ToggleWordWrap),
    |_| Ok(Message::ToggleLineNumbers),
    |u| {
        let theme = [ThemeChoice::Light, ThemeChoice::System, ThemeChoice::Dark];
        Ok(Message::SetTheme(*u.choose(&theme)?))
    },
    |u| Ok(Message::SetEditorFont(String::arbitrary(u)?)),
    |u| Ok(Message::SetUiFont(String::arbitrary(u)?)),
    |_| Ok(Message::SetLanguage(None)),
    |u| {
        Ok(Message::SetLanguage(Some(arb_name(
            u,
            &["Rust", "Plain Text"],
        )?)))
    },
    |u| Ok(Message::SetEncoding(arb_encoding(u)?)),
    |u| Ok(Message::ReopenAs(arb_encoding(u)?)),
    // Quitting with unsaved files (#69): ask, discard all, save all.
    |_| Ok(Message::QuitRequested),
    |u| {
        Ok(Message::QuitDiscardAll {
            counted: vec![arb_id(u)?, arb_id(u)?],
        })
    },
    |_| Ok(Message::QuitSaveAll),
    // A file changed by another program (#51): it has other contents, the same ones or
    // is gone, and the answers are reload, keep mine and overwrite.
    |u| {
        Ok(Message::DiskChanged {
            id: arb_id(u)?,
            meta: arb_file(u)?,
        })
    },
    // A save finds that out before the watch does (#211).
    |u| {
        Ok(Message::SaveHeldBack {
            id: arb_id(u)?,
            path: arb_path(u)?,
            found: arb_file(u)?,
            content: String::arbitrary(u)?.into(),
        })
    },
    |u| Ok(Message::ReloadFromDisk { id: arb_id(u)? }),
    |u| Ok(Message::KeepMine { id: arb_id(u)? }),
    |u| {
        Ok(Message::OverwriteConfirmed {
            id: arb_id(u)?,
            path: arb_path(u)?,
            look: None,
        })
    },
    // A file to open, which may be open already (#209).
    |u| Ok(Message::OpenPathChosen(arb_path(u)?)),
    // The About panel (#40).
    |_| Ok(Message::AboutOpened),
    |_| Ok(Message::AboutClosed),
    |u| Ok(Message::OpenUrl(arb_name(u, &["https://example.com"])?)),
    |u| Ok(Message::LicencesOpened(arb_name(u, &["MIT\n"])?)),
];

/// The id of an open document, or of none.
fn arb_id(u: &mut Unstructured) -> arbitrary::Result<TabId> {
    u.int_in_range(0..=8)
}

/// What another program has left on the disk: a file with one of a few contents, or none.
fn arb_file(u: &mut Unstructured) -> arbitrary::Result<Result<DiskMeta, Look>> {
    Ok(if bool::arbitrary(u)? {
        Ok(DiskMeta {
            modified: None,
            len: u.int_in_range(0..=1)?,
            hash: u.int_in_range(0..=1)?,
        })
    } else {
        Err(Err(ErrorKind::NotFound))
    })
}

/// One of a few paths, so that a file to open can be open already (#209), and the end of a
/// write belongs to one that is running (#353).
fn arb_path(u: &mut Unstructured) -> arbitrary::Result<PathBuf> {
    let n = u.int_in_range(0u8..=3)?;
    Ok(PathBuf::from(format!("/t/{n}.txt")))
}

/// One of the `known` names, or any other text, which the core must ignore. Random
/// bytes alone would hardly ever spell a known one.
fn arb_encoding(u: &mut Unstructured) -> arbitrary::Result<FileEncoding> {
    let all: Vec<FileEncoding> = encoding::options().collect();
    Ok(*u.choose(&all)?)
}

fn arb_name(u: &mut Unstructured, known: &[&str]) -> arbitrary::Result<String> {
    if bool::arbitrary(u)? {
        Ok(u.choose(known)?.to_string())
    } else {
        String::arbitrary(u)
    }
}

fn arb_text_op(u: &mut Unstructured) -> arbitrary::Result<TextOp> {
    // Without a limit this could fill the memory: `TabsToSpaces` writes that many spaces
    // for each tab.
    let width = u.int_in_range(0..=8)?;
    let ops = [
        TextOp::SortLines {
            descending: bool::arbitrary(u)?,
            case_insensitive: bool::arbitrary(u)?,
        },
        TextOp::ReverseLines,
        TextOp::RemoveDuplicateLines,
        TextOp::RemoveBlankLines,
        TextOp::Uppercase,
        TextOp::Lowercase,
        TextOp::TitleCase,
        TextOp::ToggleCase,
        TextOp::TrimTrailingWhitespace,
        TextOp::TabsToSpaces { width },
        TextOp::SpacesToTabs { width },
        TextOp::Indent,
        TextOp::Unindent { width },
    ];
    Ok(*u.choose(&ops)?)
}

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    let mut state = State::default();
    for _ in 0..256 {
        if u.is_empty() {
            break;
        }
        let Ok(msg) = u.choose(MESSAGES).and_then(|make| make(&mut u)) else {
            break;
        };
        let _ = update(&mut state, msg);
        assert!(!state.docs.is_empty(), "docs must never be empty");
        assert!(
            state.active < state.docs.len(),
            "active index must stay in bounds"
        );
        // Zoom (#35) must always leave the font size inside its limits.
        assert!(state.preferences().font_size >= State::MIN_FONT_SIZE);
        assert!(state.preferences().font_size <= State::MAX_FONT_SIZE);
        // The highlighted match must never reach past the end of the text.
        if let Some(hit) = state.find.current {
            let content = state.active_doc().content();
            assert!(hit.end <= content.len(), "match end past buffer");
            assert!(content.is_char_boundary(hit.start) && content.is_char_boundary(hit.end));
        }
        // One `ReplaceAll` can make the text many times as long, up to about its length
        // times that of the replacement. So an input stops when the text is too long, or
        // when the next replacement could make it so. Large texts are tested in
        // `tests/stress.rs`.
        let text = state.active_doc().content().len();
        if text > 10_000 || text * state.find.replacement.len() > 1_000_000 {
            break;
        }
    }
});
