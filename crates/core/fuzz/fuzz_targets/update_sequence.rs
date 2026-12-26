#![no_main]
//! Fuzz the pure update core with random streams of messages. Whatever the shell
//! sends, and in whatever order, the core must never panic, and what is checked
//! below must hold after every step.

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use notepad_core::{DiskMeta, FileEncoding, FindOption, Message, State, TabId, update};
use std::path::PathBuf;

// Built by hand, not derived on the core types (ADR-0107). Add every new `Message`
// here, or it is never fuzzed.
fn arb_message(u: &mut Unstructured) -> arbitrary::Result<Message> {
    Ok(match u.int_in_range(0u8..=36)? {
        0 => Message::NewTab,
        1 => Message::OpenRequested,
        2 => Message::SaveRequested,
        3 => Message::SaveAsRequested {
            id: TabId::arbitrary(u)?,
        },
        4 => Message::Edited(String::arbitrary(u)?),
        5 => Message::Undo,
        6 => Message::Redo,
        7 => Message::TabSelected(u.int_in_range(0usize..=8)?),
        8 => Message::TabClosed(u.int_in_range(0usize..=8)?),
        9 => Message::FileLoaded {
            path: PathBuf::from(String::arbitrary(u)?),
            content: String::arbitrary(u)?,
            encoding: FileEncoding::default(),
            disk: None,
        },
        10 => Message::SavePathChosen {
            id: TabId::arbitrary(u)?,
            path: arb_save_path(u)?,
        },
        11 => Message::FileSaved {
            id: TabId::arbitrary(u)?,
            path: arb_save_path(u)?,
            disk: None,
            content: String::arbitrary(u)?,
            encoding: FileEncoding::default(),
        },
        // Find, Replace and Go to line (#33). The check of `find.current` below
        // finds a match that is out of date, for example after an undo made the
        // text shorter.
        12 => Message::FindOpened,
        13 => Message::FindClosed,
        14 => Message::FindQueryChanged(String::arbitrary(u)?),
        15 => Message::ReplaceTextChanged(String::arbitrary(u)?),
        16 => Message::FindOptionToggled(match u.int_in_range(0u8..=2)? {
            0 => FindOption::CaseSensitive,
            1 => FindOption::WholeWord,
            _ => FindOption::Regex,
        }),
        17 => Message::FindNext,
        18 => Message::FindPrev,
        19 => Message::ReplaceNext,
        20 => Message::ReplaceAll,
        21 => Message::GoToLine(usize::arbitrary(u)?),
        // Closing an unsaved tab (#31): discard, save and close, or give up saving,
        // for any id.
        22 => Message::TabCloseDiscard(TabId::arbitrary(u)?),
        23 => Message::TabCloseSave(TabId::arbitrary(u)?),
        24 => Message::SaveAbandoned {
            id: TabId::arbitrary(u)?,
        },
        // Zoom (#35), mixed with everything else, so that the limits of the font
        // size are tested too.
        25 => Message::ZoomIn,
        26 => Message::ZoomOut,
        27 => Message::ZoomReset,
        // Quitting with unsaved files (#69): ask, discard all, save all.
        28 => Message::QuitRequested,
        29 => Message::QuitDiscardAll,
        30 => Message::QuitSaveAll,
        // A file changed by another program (#51): it has other contents or is gone,
        // and the answers are reload, keep mine and overwrite, for any id.
        31 => Message::DiskChanged {
            id: TabId::arbitrary(u)?,
            meta: if bool::arbitrary(u)? {
                Some(DiskMeta {
                    modified: None,
                    len: u64::arbitrary(u)?,
                    hash: u64::arbitrary(u)?,
                })
            } else {
                None
            },
        },
        32 => Message::ReloadFromDisk {
            id: TabId::arbitrary(u)?,
        },
        33 => Message::KeepMine {
            id: TabId::arbitrary(u)?,
        },
        // A file to open, which may be open already (#209).
        34 => Message::OpenPathChosen(PathBuf::from(String::arbitrary(u)?)),
        35 => Message::SaveFailed {
            id: TabId::arbitrary(u)?,
            path: arb_save_path(u)?,
        },
        _ => Message::OverwriteConfirmed {
            id: TabId::arbitrary(u)?,
        },
    })
}

/// One of a few paths, so that the end of a write belongs to one that is running (#353).
fn arb_save_path(u: &mut Unstructured) -> arbitrary::Result<PathBuf> {
    let n = u.int_in_range(0u8..=3)?;
    Ok(PathBuf::from(format!("/t/{n}.txt")))
}

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    let mut state = State::default();
    for _ in 0..256 {
        if u.is_empty() {
            break;
        }
        let Ok(msg) = arb_message(&mut u) else { break };
        let _ = update(&mut state, msg);
        assert!(!state.docs.is_empty(), "docs must never be empty");
        assert!(
            state.active < state.docs.len(),
            "active index must stay in bounds"
        );
        // Zoom (#35) must always leave the font size inside its limits.
        assert!(state.font_size() >= State::MIN_FONT_SIZE);
        assert!(state.font_size() <= State::MAX_FONT_SIZE);
        // The highlighted match must never reach past the end of the text.
        if let Some(hit) = state.find.current {
            let content = state.active_doc().content();
            assert!(hit.end <= content.len(), "match end past buffer");
            assert!(content.is_char_boundary(hit.start) && content.is_char_boundary(hit.end));
        }
    }
});
