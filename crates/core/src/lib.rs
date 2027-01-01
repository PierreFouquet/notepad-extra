//! `notepad-core`: everything the editor does, without a window (#28,
//! ADR-0004).
//!
//! The app is one state machine:
//!
//! ```text
//! update(&mut State, Message) -> Vec<Effect>
//! ```
//!
//! [`update`] never touches a file, a window or the GPU. It changes the [`State`]
//! and returns [`Effect`]s, which tell the shell what to do, such as to show a
//! file dialog, or to read or write a file.
#![forbid(unsafe_code)]

pub mod app;
mod brackets;
pub mod document;
pub mod encoding;
pub mod find;
pub mod geometry;
pub mod history;
pub mod io;
pub mod prefs;
pub mod status;
pub mod text;
pub mod textops;

pub use app::{
    DiskMeta, DiskStatus, Effect, Expected, FileToRead, FindOption, FindState, Look, Message,
    State, TabId, update,
};
pub use brackets::{BracketMatch, is_list_number};
pub use document::Document;
pub use encoding::{Decode, FileEncoding};
pub use find::{Match, Matcher, Replacement, SearchError, SearchOptions};
pub use history::{Edit, History, diff};
// So that the shell gets the theme type from this crate too (#36).
pub use notepad_syntax::ThemeMode;
pub use prefs::{Preferences, ThemeChoice};
pub use status::{StatusBar, status};
pub use text::EndOfLine;
pub use textops::TextOp;
