//! The app's window, called the shell (#28), built with iced.
//!
//! What the app does is decided in [`notepad_core`], by its pure
//! `update(State, Message) -> Vec<Effect>` (ADR-0004). The shell only does two things:
//!
//! 1. **`view`** draws the current [`core::State`] as a tree of iced widgets.
//! 2. It carries out the [`Effect`]s that the core returns: native dialogs (`rfd`),
//!    reading and writing files ([`core::io`]), the window title. What comes of them
//!    goes back to the core as new messages.
//!
//! Each tab has its own editor buffer, a [`text_editor::Content`] stored by
//! [`TabId`] (#94, ADR-0041). The active tab's buffer is the one on screen. Switching
//! tabs shows another buffer, so every tab keeps its caret and its scroll position. A
//! buffer is only rebuilt when the core says that it has put another text into the
//! document ([`Effect::TextReplaced`], after a reload or a reopen). Undo, redo, replace
//! and the text operations change the buffer in place: see
//! [`Shell::apply_edit_to_buffer`] (#137, ADR-0252).
//!
//! The shell never decides what happens, so [`Shell::apply_core`] and most of the rest
//! can be tested below without a window.
#![forbid(unsafe_code)]
// Without this, Windows opens a terminal next to the editor, and closing that terminal
// ends the app without asking about unsaved changes (#185). Debug builds and the tests
// keep the console (ADR-0073).
#![cfg_attr(not(any(debug_assertions, test)), windows_subsystem = "windows")]

use iced::widget::text::Wrapping;
use iced::widget::{
    Column, Row, Space, button, column, container, mouse_area, opaque, pick_list, row, scrollable,
    stack, text, text_input,
};
use iced::{Element, Fill, Length, Point, Subscription, Task, Vector, border};
use notepad_core as core;
use notepad_core::io::NotSaved;
use notepad_core::{DiskMeta, DiskStatus, Effect, FileToRead, FindOption, Look, TabId};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::ErrorKind;
use std::mem::{Discriminant, discriminant};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

// Our copy of iced 0.14's `text_editor` (ADR-0068), with a visible vertical scrollbar
// (#34) and more added. The `text_editor` function, `Cursor` and `Position` are the
// same as in iced.
mod text_editor;
use text_editor::{BracketHighlight, Cursor, Position, text_editor};

// Fonts (#61, ADR-0061): the one font family that is built into the app, and the way
// from the name of a family, picked or saved, to an `iced::Font`.
mod fonts;

// Syntax highlighting (#32): a syntect highlighter for the language of the active tab.
// The editor widget takes it through `highlight_with`. Why not iced's own: ADR-0062.
mod highlight;
use highlight::SyntectHighlighter;

// The app's own look (#70, ADR-0233): the colours, and the styles of the buttons,
// panels, inputs and dropdowns that `view` draws.
mod theme;

// How every dropdown is made (#219).
mod dropdown;
use dropdown::dropdown;

// A leftover Wayland display that would keep the app from starting on X11 (#192).
#[cfg(target_os = "linux")]
mod display;

// A failed start or a crash, shown to the user in a native dialog (#187).
mod failure;

// The licences of the libraries in the app, which build.rs compresses (ADR-0277).
mod licences;

// Gives the keyboard to the text or to a field of the find bar (#221).
mod keyboard;

// The pause before a question or another message with buttons can be answered (ADR-0273).
mod pause;
use pause::pause;

// What build.rs embeds in the Windows exe (#193), included here for its tests.
#[cfg(test)]
#[path = "../windows_resource.rs"]
mod windows_resource;

// Notices when another program changes an open file (#51). It watches the files with
// `notify` and reports the changed ones as `Message::DiskEvent`. What a change means is
// decided in `notepad_core` (ADR-0004).
mod watch;

/// The app's id on Linux: the Wayland app-id and the X11 `WM_CLASS` (ADR-0017). It has
/// to be the name of `packaging/linux/io.github.PierreFouquet.NotepadExtra.desktop`
/// without `.desktop`, and the same as the `StartupWMClass` in that file (#95). On
/// Wayland the desktop finds the icon and groups the windows through this name. It
/// ignores the icon that the program sets, so `icons/icon.png` does not help there.
/// Flatpak (#91) wants it to be the Flatpak app id. Without it, winit uses the name of
/// the binary.
#[cfg(target_os = "linux")]
const APPLICATION_ID: &str = "io.github.PierreFouquet.NotepadExtra";

/// The settings of the app's window. They have a function of their own so that a test
/// can check `exit_on_close_request: false` (#69). Without that setting, closing the
/// window would throw away unsaved tabs without asking. The builder chain in [`run`]
/// cannot be tested without a window.
fn window_settings() -> iced::window::Settings {
    #[allow(unused_mut)] // only changed in the Linux block below
    let mut settings = iced::window::Settings {
        icon: window_icon(),
        // Closing the window must not lose unsaved tabs (#69). With this off, a request
        // to close arrives as `window::Event::CloseRequested`, which becomes
        // `Message::QuitRequested`. The shell closes the window itself, with
        // `request_exit`, once the core says it is safe. The setting has to be here,
        // inside the `Settings` for `.window(..)`. That call replaces all settings, so
        // an `.exit_on_close_request` before it would have no effect.
        exit_on_close_request: false,
        ..iced::window::Settings::default()
    };
    // `platform_specific` is a different struct on each system, and only the one for
    // Linux has an app id. macOS and Windows take the app's identity from the bundle or
    // the program file (#95).
    #[cfg(target_os = "linux")]
    {
        settings.platform_specific.application_id = APPLICATION_ID.to_string();
    }
    settings
}

pub fn main() -> ExitCode {
    failure::run(run, failure::show_dialog)
}

/// Build the app and run it until its window closes. Everything that can fail at
/// startup happens in here, under [`failure::run`] (#187).
fn run() -> iced::Result {
    #[cfg(target_os = "linux")]
    display::leave_a_dead_wayland_display();
    // Read the saved settings once (#96). They give the app its `default_font` and the
    // shell its first state, so `boot_with` takes them instead of reading the file
    // again. `view` sets the editor font and the UI font on each widget, so a font
    // picked later shows at once.
    let prefs = load_preferences();
    let ui_default = fonts::resolve(&prefs.ui_font);
    // The files named on the command line open, with one tab for each file (#92). The
    // `.desktop` entry's `Exec=notepad-extra %F` and the man page promise that.
    // `boot_with` opens them, so that a test can pass it any list.
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let mut app = iced::application(
        move || Shell::boot_with(prefs.clone(), files.clone()),
        Shell::update,
        Shell::view,
    )
    .title(Shell::title)
    .subscription(Shell::subscription)
    .style(Shell::app_style)
    .theme(Shell::theme)
    .default_font(ui_default)
    .window(window_settings());
    // The font that is built in, so that the app never depends on an installed one
    // (#61).
    for face in fonts::BUNDLED_FONT_FACES {
        app = app.font(*face);
    }
    app.run()?;
    // When the Wayland compositor ends the connection, because it is gone or because it
    // rejects something the app did, winit returns an error. iced drops that error and
    // returns as after a normal exit, so the window would vanish with no message (#187).
    #[cfg(target_os = "linux")]
    assert!(
        EXIT_REQUESTED.load(Ordering::Relaxed),
        "the connection to the display was lost"
    );
    Ok(())
}

/// Whether the app itself has asked to close, through [`request_exit`].
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Turn a window event into a message: files dragged onto the window (#42), a request
/// to close the window (#69), and a new size (#70). Any other event gives `None`.
/// [`keyboard::keyboard`] calls this for every event, in its order (ADR-0237).
///
/// A drag reports that files are over the window, that they left it again, or that they
/// were dropped. Hovering and dropping are reported **once per file**, so several files
/// send several messages.
///
/// A [`Message::QuitRequested`] does not close the window yet, because
/// [`window_settings`] sets `exit_on_close_request` to `false`. The core first looks
/// for unsaved changes.
fn on_window_event(event: &iced::Event) -> Option<Message> {
    use iced::window::Event;
    let iced::Event::Window(event) = event else {
        return None;
    };
    match event {
        Event::FileHovered(_) => Some(Message::FilesHovered),
        Event::FilesHoveredLeft => Some(Message::FilesHoveredLeft),
        Event::FileDropped(path) => Some(Message::FileDropped(path.clone())),
        Event::CloseRequested => Some(Message::QuitRequested),
        // The tab strip needs the width to know which tabs fit (#70).
        Event::Resized(size) => Some(Message::WindowResized(size.width)),
        _ => None,
    }
}

/// Close the app's only window, which ends the app (#69). Called once the core says it
/// is safe: nothing was unsaved, the user chose to discard, or everything has been
/// saved. `window::latest` finds the window, so nobody has to pass its id around.
fn request_exit() -> Task<Message> {
    EXIT_REQUESTED.store(true, Ordering::Relaxed);
    iced::window::latest().and_then(iced::window::close)
}

/// Turn a key press into a [`Message`] for the keyboard shortcuts (#39), whatever has
/// the focus. `at` is the widget that has it, which matters only for Undo and Redo: in a
/// field of the find bar they become [`Message::UndoIn`] and [`Message::RedoIn`] (#224).
/// For a key without Ctrl, Cmd or Alt it can be `None` although something has the focus,
/// because nobody has looked.
///
/// * **F3 / Shift+F3**: find the next / previous match.
/// * **Escape**: close the About panel or the find bar. [`Shell::dispatch`] looks which
///   is open.
/// * Ctrl or Cmd with another key: see [`command_shortcut`]. If `key` is no shortcut,
///   `modified_key` counts, which is what it types with Shift and Num Lock (#367). A
///   French keyboard types 0 only with Shift.
///
/// Shortcuts are carried out from here only (ADR-0160). [`keyboard::keyboard`] calls this
/// for every key press (ADR-0237).
fn on_key(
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
        _ => {}
    }
    let message = command_shortcut(key, physical_key, modifiers)
        .or_else(|| command_shortcut(modified_key, physical_key, modifiers))?;
    let field = FindField::ALL
        .into_iter()
        .find(|field| at == Some(&field.id()));
    Some(match (message, field) {
        (Message::Undo, Some(field)) => Message::UndoIn(field),
        (Message::Redo, Some(field)) => Message::RedoIn(field),
        (Message::OpenFind(to), Some(_)) => Message::GoToField(to),
        (message, _) => message,
    })
}

/// The shortcuts made of Ctrl or Cmd and a character (#39). [`on_key`] carries them
/// out.
///
/// * **Ctrl/Cmd+N / O / S**: new, open, save. **Shift** with `S` is save as.
/// * **Ctrl/Cmd+Z / Ctrl/Cmd+Shift+Z / Ctrl/Cmd+Y**: undo, redo, redo.
/// * **Ctrl/Cmd+F / H / G**: open the find bar with the caret in the find, replace or
///   go-to-line field (#128, ADR-0164).
/// * **Ctrl/Cmd+ = / + / - / _ / 0**: zoom in, in, out, out, back to normal.
/// * **Ctrl/Cmd+Q**: quit, but ask about unsaved changes first (#69).
///
/// [`iced::keyboard::Modifiers::command`] is Cmd (⌘) on macOS and Ctrl elsewhere, so
/// one table is enough. If `key` types a letter that is not Latin, `physical_key` counts,
/// the place of the key on an English keyboard (#222). Everything else gives `None`:
/// ordinary typing, and the editor's own Ctrl+C/V/X/A.
fn command_shortcut(
    key: &iced::keyboard::Key,
    physical_key: iced::keyboard::key::Physical,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    if !modifiers.command() || keyboard::types(modifiers, std::env::consts::OS) {
        return None;
    }
    match key.to_latin(physical_key)?.to_ascii_lowercase() {
        'n' => Some(Message::NewTab),
        'o' => Some(Message::Open),
        's' => Some(if modifiers.shift() {
            Message::SaveAs
        } else {
            Message::Save
        }),
        'z' => Some(if modifiers.shift() {
            Message::Redo
        } else {
            Message::Undo
        }),
        'y' => Some(Message::Redo),
        'f' => Some(Message::OpenFind(FindField::Find)),
        'h' => Some(Message::OpenFind(FindField::Replace)),
        'g' => Some(Message::OpenFind(FindField::GoTo)),
        '=' | '+' => Some(Message::ZoomIn),
        '-' | '_' => Some(Message::ZoomOut),
        '0' => Some(Message::ZoomReset),
        // Quit, after asking about unsaved changes (#69). macOS needs this one: its ⌘Q
        // can end the app without a `CloseRequested` event for the window. On Linux and
        // Windows it does the same as ✕.
        'q' => Some(Message::QuitRequested),
        _ => None,
    }
}

/// Turn every step of the mouse wheel into a [`Message::ScrollNudge`]. An open dropdown
/// keeps the wheel for itself and sends no message when it is scrolled, so `update` would
/// not run and old rows would stay on screen (ADR-0072). Every other event goes through
/// [`keyboard::keyboard`]. This is a function and not a closure because
/// `iced::event::listen_with` only takes a plain function.
fn on_event(
    event: iced::Event,
    _status: iced::event::Status,
    _id: iced::window::Id,
) -> Option<Message> {
    use iced::mouse::Event::WheelScrolled;
    matches!(event, iced::Event::Mouse(WheelScrolled { .. })).then_some(Message::ScrollNudge)
}

/// Do `work` on a thread of its own (ADR-0045). iced has only as many as the processor has
/// cores. A drive that hangs would hold them up, and then no other file could be opened or
/// saved. `None` if the thread cannot start or `work` panics.
async fn on_own_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done, result) = iced::futures::channel::oneshot::channel();
    let work = move || done.send(work());
    std::thread::Builder::new().spawn(work).ok()?;
    result.await.ok()
}

/// The worker behind the watch for changes by other programs (#51). It starts the
/// watcher ([`watch::spawn_watch`]) and looks at the files of each batch that may have
/// changed, first of all at every file. What it sees goes out as a [`Message::DiskEvent`].
/// When other folders have to be watched, it starts from the beginning (ADR-0045).
/// `files` is the list to watch, and iced also tells the subscriptions apart by it.
/// `Subscription::run_with` only takes a plain function, so the list has to come in as an
/// argument.
// `run_with` wants a `fn(&D)`. Here `D` is the shell's shared `Arc<[PathBuf]>` (#126),
// which hashes by its content, so the same files mean the same subscription. The stream
// is boxed because `run_with` wants a single type for it, and an `impl Stream` would
// borrow from `&D` (edition 2024).
fn watch_worker(
    files: &Arc<[PathBuf]>,
) -> std::pin::Pin<Box<dyn iced::futures::Stream<Item = Message> + Send>> {
    use iced::futures::channel::mpsc::Sender;
    use iced::futures::{SinkExt, StreamExt, stream};
    // The watcher wants its own list. This runs only when the list of files
    // changes, not each time iced asks for the subscriptions, so the copy is fine.
    let files = files.to_vec();
    Box::pin(iced::stream::channel(
        16,
        move |mut output: Sender<Message>| async move {
            let mut may_be_others = false;
            loop {
                let watched = files.clone();
                let watch = on_own_thread(move || watch::spawn_watch(watched)).await;
                let Some((batches, watchers)) = watch.flatten() else {
                    // No watcher could start, neither the native one nor the poller that
                    // stands in for it (#175). Wait forever instead of ending the stream.
                    // iced would take an ended stream as done, and would not start it again
                    // until the list of files changes.
                    std::future::pending::<()>().await;
                    return;
                };
                // Neither this watch nor the one before it reports what happened in between,
                // so the first batch is all files (#343).
                let mut batches = stream::iter([files.clone()]).chain(batches);
                while let Some(paths) = batches.next().await {
                    let looks = on_own_thread(move || watch::look_at(paths)).await;
                    let looks = looks.unwrap_or_default();
                    let report = Message::DiskEvent {
                        looks,
                        may_be_others,
                    };
                    if output.send(report).await.is_err() {
                        return; // the app is gone
                    }
                    may_be_others = false;
                }
                may_be_others = true;
                // The watchers have to live as long as the inner loop: the native one, if it
                // started, and any poller (#171, #175). When they are dropped, here or because
                // iced drops the stream, the watch ends and so do its threads.
                drop(watchers);
            }
        },
    ))
}

/// The icon of the window and the taskbar (#66).
///
/// `icons/icon.png` is built into the program, so no file is needed at run time.
/// `window::icon::from_rgba` wants plain pixels, so the PNG is decoded here (ADR-0101).
///
/// Returns `None` if the picture cannot be decoded or is not 8-bit RGBA. A bad icon
/// must not keep the window from opening.
///
/// This works on **Windows** (title bar and taskbar) and on **Linux** (window manager
/// and taskbar), except on Wayland: see `APPLICATION_ID`. **macOS ignores it**. There
/// the dock icon is the `.icns` in the `.app` bundle (#43).
fn window_icon() -> Option<iced::window::Icon> {
    static PNG: &[u8] = include_bytes!("../../../icons/icon.png");

    // png 0.18's `Decoder` needs `BufRead + Seek`. A `Cursor` over the bytes has both.
    let mut reader = png::Decoder::new(std::io::Cursor::new(PNG))
        .read_info()
        .ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    iced::window::icon::from_rgba(buf, info.width, info.height).ok()
}

/// Everything that can happen in the shell: what the user does, what the editor widget
/// reports, and the results of the effects that the core asked for.
#[derive(Debug, Clone)]
enum Message {
    NewTab,
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
    TabSelected(usize),
    TabClosed(TabId),
    /// The user answered the close-with-unsaved prompt for document `id` (#31).
    CloseChoiceMade {
        id: TabId,
        choice: CloseChoice,
    },
    /// Somebody asked to close the window or quit the app: ✕, `Alt+F4`, `Ctrl+Q` /
    /// `Cmd+Q` (#69). If nothing is unsaved, the core lets the app close at once.
    /// Otherwise a bar asks first.
    QuitRequested,
    /// The user answered the quit-with-unsaved prompt (#69).
    QuitChoiceMade(QuitChoice),
    /// The `text_editor` widget reported an action (typing, moving the caret, …).
    Edit(text_editor::Action),
    /// The open dialog was closed (`None` = cancelled).
    OpenPicked(Option<PathBuf>),
    /// A file was dropped onto the window (#42). It opens in a tab, like a file picked
    /// in the open dialog. This comes once per file, so dropping several sends several
    /// of these.
    FileDropped(PathBuf),
    /// A dragged file is over the window (#42): show the "drop to open" overlay.
    FilesHovered,
    /// The drag left the window without a drop (#42): hide the overlay.
    FilesHoveredLeft,
    /// A file has been read, to open it or because a tab that has it open needs it again
    /// (reload, "Reopen as…"). The result is what the file looked like before that, and the
    /// raw bytes. They are passed by value, so that a UTF-8 file is not copied (#126). An
    /// error only means that the file could not be read: it is missing, it is a folder, or
    /// access is denied. What happens to bytes that are not valid is up to
    /// [`FileToRead::decode`]: "Reopen as…" refuses them (ADR-0037), and any other file is
    /// shown as well as it can be (ADR-0034).
    FileRead {
        file: FileToRead,
        result: Result<(DiskMeta, Vec<u8>), String>,
    },
    /// The user said yes to loading the file of the [`PendingLoad`] with this id
    /// (#102, #212). It is read again (#210) and loads like any other file.
    LoadConfirmed(u64),
    /// The user said no to loading that file. The tabs stay as they are.
    LoadCancelled(u64),
    /// The "save as" dialog for document `id` was closed (`None` = cancelled).
    SavePicked {
        id: TabId,
        path: Option<PathBuf>,
    },
    /// A write to disk finished for document `id`. `content` and `encoding` are what
    /// was written, because the document may have changed in the meantime (#163).
    Saved {
        id: TabId,
        path: PathBuf,
        content: String,
        encoding: core::FileEncoding,
        /// `Ok` is the fingerprint of the bytes just written (#51). From now on the
        /// file on disk is compared with it. `Err` says why nothing was written, or why
        /// the write failed.
        result: Result<DiskMeta, NotSaved>,
    },

    // ---- External-change watch (#51) ----
    /// These open files may have changed on disk, and this is how they look. It comes from
    /// the watcher ([`watch`]), which waits a moment, so that a burst of changes gives one
    /// report, and which reports all files when it starts. [`look_at_file`] sends it too. A file
    /// whose time and size are still those its tab remembers is left alone, unless
    /// `may_be_others`: a link can lead to another file with the same time and size (#355).
    /// One that has changed is read, and [`Message::DiskChangeObserved`] has the result. A
    /// path without a tab does nothing.
    DiskEvent {
        looks: HashMap<PathBuf, Look>,
        may_be_others: bool,
    },
    /// A changed file has been read and hashed in the background. `meta` is its new
    /// fingerprint, or `Err` if it is gone or cannot be read. The core decides what
    /// that means: our own write, only a new time, or a real change. `base` is what the
    /// tab remembered when the check began.
    DiskChangeObserved {
        id: TabId,
        path: PathBuf,
        base: Option<DiskMeta>,
        meta: Result<DiskMeta, Look>,
    },
    /// "Reload" on the bar for a file that changed on disk (#51): load the file of
    /// this document again and lose its unsaved edits.
    ReloadChangedFile(TabId),
    /// "Keep mine" or "Keep in editor" on the same bar (#51), which was about this status:
    /// keep the text of this document and close the bar. How long that holds:
    /// [`core::Message::KeepMine`].
    KeepMyChanges(TabId, DiskStatus),
    /// "Save As…" on the same bar: save this document under another name. The toolbar and
    /// Ctrl+Shift+S send [`Message::SaveAs`], which is about the active tab.
    SaveTabAs(TabId),
    /// The user answered the bar for a save over a file that has changed or has bytes
    /// that could not be read (#51, #214). `id` is the document that the bar names,
    /// which need not be the active one.
    OverwriteChoiceMade {
        id: TabId,
        choice: OverwriteChoice,
    },

    /// Close the banner with a read or save error (#97 item 7). The status bar that it
    /// covered comes back at once, not only with the next edit (ADR-0166).
    DismissError,

    /// The mouse wheel was turned, over the editor or over an open dropdown. This
    /// carries nothing and changes nothing. It is there so that [`Shell::update`] runs
    /// and the whole window is drawn again. An open dropdown sends no message of its
    /// own when it is scrolled, and with the software renderer old rows would stay on
    /// screen, some of them twice (ADR-0072).
    ScrollNudge,
    /// One frame has passed after a scroll. The few of these after each scroll
    /// ([`Shell::scroll_settle`]) make sure that the whole window is drawn again, so
    /// that nothing old is left from the last step.
    ScrollSettle,

    /// The window has a new size. The tab strip needs the width to know which tabs fit
    /// and which go into the `▾` menu (#70). iced draws the window again after a resize
    /// anyway, so [`Shell::update`] does not force a repaint for this, as for
    /// [`Message::EditorCursorMoved`].
    WindowResized(f32),

    /// Open or close the menu behind `▾ N more`, which lists the tabs that do not fit
    /// on the strip (#70).
    ToggleTabsMenu,

    // ---- Editor context menu (#97 item 3) ----
    /// The pointer moved over the editor. The position is remembered, so that the
    /// context menu can open there. iced has no other way to tell the shell where the
    /// pointer is, so this comes with every movement. Handling it has to stay cheap,
    /// and [`Shell::update`] does not force a repaint for it (see there).
    EditorCursorMoved(Point),
    /// Right-click on the editor: open the cut/copy/paste/select-all menu (ADR-0161) at
    /// the last known position of the pointer.
    ContextMenuOpened,
    /// Close the context menu or the menu behind `▾ N more`, because the user clicked
    /// beside it.
    MenusDismissed,
    /// Copy the selection to the clipboard and close the menu. Without a selection,
    /// only close it.
    ContextCopy,
    /// Cut: copy the selection to the clipboard, delete it and close the menu. The
    /// deletion is an ordinary edit, so it can be undone.
    ContextCut,
    /// Paste, and close the menu. The menu sends it without text, and the widget around
    /// the window puts in what the clipboard holds, before any key that comes after the
    /// click (#525). `None` or an empty text pastes nothing. Otherwise it goes the same way
    /// as Ctrl+V, so it is one step to undo.
    ContextPaste(Option<String>),
    /// Select the whole text and close the menu.
    ContextSelectAll,

    // ---- Find / Replace / Go-to-line (#33) ----
    /// Show or hide the find / replace bar.
    ToggleFind,
    /// Open the find and replace bar, and then [`Message::GoToField`] (#39, #128).
    /// Ctrl+F, Ctrl+H and Ctrl+G all send this (ADR-0164). If the bar is open already, a
    /// second Ctrl+F does not close it, but takes over newly selected text (#231), and so
    /// does Ctrl+H (#508). Ctrl+G only moves the caret.
    OpenFind(FindField),
    /// Put the caret in this field of the open bar and select what is in it. The same keys
    /// send this if the caret is in a field already.
    GoToField(FindField),
    /// Close the find / replace bar.
    CloseFind,
    /// The search pattern input changed.
    FindQueryChanged(String),
    /// The replacement input changed.
    ReplaceQueryChanged(String),
    /// Undo or redo the last step in one field of the bar (#224). It is the last step in
    /// the document right after a replacement, or if the bar is closed by then.
    UndoIn(FindField),
    RedoIn(FindField),
    /// Select the next / previous match.
    FindNext,
    FindPrev,
    /// Replace the current match / all matches.
    ReplaceOne,
    ReplaceAll,
    /// Flip a search option (case / whole-word / regex).
    ToggleOption(FindOption),
    /// The text of the go-to-line field changed. Only the shell knows it until it is
    /// submitted.
    GoToInputChanged(String),
    /// Jump to the line typed in the go-to input.
    GoToSubmit,

    // ---- Editor zoom / font size (#35) ----
    /// Make the text in the editor larger, smaller or normal again. Sent by the zoom
    /// buttons in the toolbar and by Ctrl with = / + / - / _ / 0 (#39).
    ZoomIn,
    ZoomOut,
    ZoomReset,

    // ---- Word wrap (#34) ----
    /// Turn word wrap on or off. This is a button in the toolbar and has no shortcut.
    ToggleWordWrap,

    // ---- Line numbers (#41) ----
    /// Show or hide the line numbers. Toolbar only, like [`Message::ToggleWordWrap`].
    ToggleLineNumbers,

    // ---- Light / Dark theme (#36) ----
    /// Switch between the light and the dark theme. Toolbar only, like
    /// [`Message::ToggleWordWrap`].
    ToggleTheme,

    // ---- Font family selection (#61) ----
    /// The editor font picker chose a family, the built-in one or an installed one.
    SetEditorFont(String),
    /// The UI font picker chose a family. The interface shows it at once, because
    /// `view` sets the font on each widget, and it is saved right away.
    SetUiFont(String),

    // ---- Language selection (#32) ----
    /// The language picker chose an entry. [`AUTO_DETECT_LABEL`] gives up the user's
    /// own choice (`None` for the core). A group heading changes nothing. Anything else
    /// sets the language of the active tab.
    SetLanguage(String),

    // ---- Line & text operations (#54) ----
    /// The picker for line and text operations chose an entry. [`textop_from_label`]
    /// turns it into a [`core::TextOp`]. A group heading or an unknown label does
    /// nothing. The operation changes the selection, or the whole document if there is
    /// none, and is one step to undo.
    SelectTextOp(String),
    /// Tab was pressed in the text, or Shift+Tab (#223). Tab types a tab, or indents the
    /// selected lines if there are several. Shift+Tab takes a level away from the
    /// selected lines, or from the line of the caret (ADR-0261).
    TabKeyPressed {
        shift: bool,
    },

    // ---- Character encoding selection (#50/#59/#103) ----
    /// The encoding picker in the status bar chose a label. That always *converts*
    /// ([`core::Message::SetEncoding`]): the tab counts as changed, and the next save
    /// writes the new encoding, unless characters would be lost. The file is not read
    /// again (ADR-0038). The core ignores a label it does not know.
    SetEncoding(String),
    /// The "Reopen as…" picker chose a label: read the active tab's file again in that
    /// encoding, because the detected one was wrong. The bytes have to be valid in it
    /// ([`core::Message::ReopenAs`]). If the tab has unsaved changes, a question comes
    /// before they are lost (#212). The core ignores this for a tab without a file, and a
    /// label it does not know.
    ReopenAs(String),

    // ---- Preferences persistence (#38) ----
    /// A preferences write finished. The result is ignored, also a failure
    /// (ADR-0051).
    PreferencesSaved,

    // ---- About dialog + external links (#40) ----
    /// Show or hide the About panel.
    ToggleAbout,
    /// Close the About panel.
    CloseAbout,
    /// Show the licences of the libraries in the app, which closes the About panel
    /// (ADR-0277).
    OpenLicences,
    /// Open a link from the About panel in the user's browser. The core checks the URL
    /// first, and only then asks the shell to open it (see `core::Message::OpenUrl`).
    OpenLink(String),
    /// An external-link open finished. The result is ignored, also a failure
    /// (ADR-0170).
    LinkOpened,

    // ---- Keyboard shortcuts (#39) ----
    /// The Escape key: close the About panel, or else the find bar, if one of them is
    /// open. What Escape means depends on what is open, so it needs a message of its
    /// own. The other shortcuts send the same messages as the buttons (New, Save, Undo,
    /// …).
    Escape,
}

/// The field of the find bar that gets the caret when the bar is opened (#128).
/// `Ctrl+F`, `Ctrl+H` and `Ctrl+G` open the same bar and differ only in this
/// (ADR-0164).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindField {
    /// The search pattern field (`Ctrl+F`, and the toolbar's **Find** button).
    Find,
    /// The replacement field (`Ctrl+H`).
    Replace,
    /// The go-to-line field (`Ctrl+G`).
    GoTo,
}

impl FindField {
    const ALL: [FindField; 3] = [FindField::Find, FindField::Replace, FindField::GoTo];

    /// The widget id of this field. [`Shell::find_bar`] puts it on the `text_input`,
    /// and `dispatch` sets the focus with it. Both take it from here, so they cannot
    /// differ.
    fn id(self) -> iced::advanced::widget::Id {
        iced::advanced::widget::Id::new(match self {
            FindField::Find => "find-query",
            FindField::Replace => "find-replacement",
            FindField::GoTo => "find-goto",
        })
    }
}

/// The user's answer to the close-with-unsaved prompt (#31).
#[derive(Debug, Clone, Copy)]
enum CloseChoice {
    /// Save the document, then close it.
    Save,
    /// Discard the unsaved changes and close.
    Discard,
    /// Keep the document open.
    Cancel,
}

/// The user's answer to the quit-with-unsaved prompt (#69). The same as
/// [`CloseChoice`], but for all documents.
#[derive(Debug, Clone)]
enum QuitChoice {
    /// Save every dirty document, then quit.
    SaveAll,
    /// Discard every unsaved change and quit. The question has `counted` these documents.
    DiscardAll { counted: Vec<TabId> },
    /// Keep the app open.
    Cancel,
}

/// The user's answer to the question before a save over a file that has changed or has
/// bytes that could not be read (#51, #214).
#[derive(Debug, Clone, Copy)]
enum OverwriteChoice {
    /// Write over the file after all.
    Overwrite,
    /// Save under another name, so that both versions are kept.
    SaveAs,
    /// Do not save. The text and the file both stay as they are.
    Cancel,
}

/// A question that the user has to answer. It is a bar in the window, not a native dialog
/// (ADR-0007), and the window shows one at a time (ADR-0275).
#[derive(Debug, Clone)]
enum Question {
    /// Close this tab, although it has unsaved changes (#31)?
    Close(TabId),
    /// Quit, although these documents are unsaved (#69)? The question comes with the core's
    /// [`Effect::ConfirmQuit`], and [`Shell::refresh_questions`] keeps the list right.
    Quit(Vec<TabId>),
    Load(PendingLoad),
    Overwrite(PendingOverwrite),
}

impl Question {
    /// What tells one question from another: its kind, and the tab or the file it is about.
    fn key(&self) -> (Discriminant<Question>, u64) {
        let about = match self {
            Question::Close(id) => *id,
            Question::Quit(_) => 0,
            Question::Load(load) => load.id,
            Question::Overwrite(save) => save.id,
        };
        (discriminant(self), about)
    }

    /// The tab whose file it would load again or overwrite.
    fn tab_of_file(&self) -> Option<TabId> {
        match self {
            Question::Load(load) => load.file.tab,
            Question::Overwrite(save) => Some(save.id),
            Question::Close(_) | Question::Quit(_) => None,
        }
    }
}

/// A file with this many lines or more opens only after the user agrees (#102,
/// ADR-0048). When a text is loaded, `text_editor` shapes *every line* of it, which
/// means finding the place of each character, and the first `update` lays them all out
/// again. That takes about 56 µs and 37 KB of memory per line. Scrolling and editing
/// are cheap afterwards.
const LARGE_FILE_LINES: usize = 50_000;
/// The same limit for the size of the decoded text (#102, #126). Shaping costs more the
/// longer the lines are, so this catches files with fewer but longer lines (ADR-0048).
const LARGE_FILE_BYTES: usize = 8 * 1024 * 1024;
/// The same limit for a single line, in bytes (#102). One huge line opens *fast*, but
/// then every edit shapes the whole line again (ADR-0048), and the core counts the
/// words in it again (`Document::splice`, #126). The core only ends a line at `\n`, so
/// the line is measured that way too, and a lone `\r` does not make it shorter (#148).
const LARGE_FILE_LINE_BYTES: usize = 500_000;

/// A file that is loaded only if the user says yes, because it is large (#102, #236) or
/// because "Reopen as…" would throw away the unsaved changes of its tab (#212). It does
/// not hold the text, because a yes loads what is in the file by then (#210).
#[derive(Debug, Clone)]
struct PendingLoad {
    /// A different number for each waiting file, so that an answer only counts for the
    /// file it was given for (#148). The bar for the next file appears in the same
    /// place with the same buttons. Without the id, two clicks that arrive together would
    /// answer for two files. A later one comes too early for the next file ([`pause`]).
    id: u64,
    file: FileToRead,
    /// What was measured, for the prompt. `None` if the file is not large.
    scan: Option<LargeFileScan>,
    /// The file as it was read, to tell whether it is opened again (#410).
    disk: DiskMeta,
}

/// What [`large_file_scan`] measured in a text that is over one of the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LargeFileScan {
    /// The size of the decoded text.
    bytes: usize,
    /// The lines the editor will show. A line ends at `\n`, at `\r\n` or at a lone
    /// `\r`, because cosmic-text ends a line there too. So a file from classic Mac OS
    /// (CR only) counts with its real number of lines, not as one (#148).
    lines: usize,
    /// A line is over the limit, but only for the core. The core ends lines at `\n`
    /// alone, so for it lone `\r`s join lines that are short in the editor (#148).
    cr_joined: bool,
}

/// The (line, byte column) just after `text`, if `text` begins at `start`. Only for
/// text without a `\r`, where the core and the buffer have the same lines.
fn end_of(start: Position, text: &str) -> Position {
    match text.rfind('\n') {
        None => Position {
            line: start.line,
            column: start.column + text.len(),
        },
        Some(last) => Position {
            line: start.line + text.matches('\n').count(),
            column: text.len() - last - 1,
        },
    }
}

/// Where [`editor_position`] puts an offset between the two bytes of a line ending
/// (`\r\n`, `\n\r`), where the caret cannot be (#153).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Round {
    /// At the end of the line's text. This is for the start of a selection, which then
    /// still covers the offset.
    Back,
    /// At the start of the next line. This is for the end of a selection, or a caret.
    Forward,
}

/// The position in `editor` of byte `offset` of `doc`'s text, which is the text
/// `editor` holds. Without a `\r`, both have the same lines, and the line index finds
/// the place in O(log n) (#126). With a `\r`, only the buffer knows its own lines, and
/// going through them takes O(lines) (#153, ADR-0027). With the line index, the caret
/// could land past the end of a line, and the next key press would panic inside
/// cosmic-text.
fn editor_position(
    doc: &core::Document,
    editor: &text_editor::Content,
    offset: usize,
    round: Round,
) -> Position {
    if !doc.has_cr() {
        let (line, column) = doc.line_col_of(offset);
        return Position { line, column };
    }
    match editor.position_of(offset) {
        (position, 0) => position,
        (position, _) if round == Round::Back => position,
        (position, _) => Position {
            line: position.line + 1,
            column: 0,
        },
    }
}

/// The byte offset in `doc`'s text of `position` in `editor`, which holds that text. It
/// is the reverse of [`editor_position`] and has the same two ways (#153).
fn doc_offset(doc: &core::Document, editor: &text_editor::Content, position: Position) -> usize {
    if doc.has_cr() {
        editor.offset_of(position)
    } else {
        doc.offset_at(position.line, position.column)
    }
}

/// Where the caret is, and what is selected if anything is, as byte offsets in `doc`'s
/// text, which `editor` holds. The selection goes from its start to its end. The caret
/// can be in the middle of it, for example after a triple-click (#220).
fn caret_and_selection(
    doc: &core::Document,
    editor: &text_editor::Content,
) -> (usize, Option<(usize, usize)>) {
    let at = editor.cursor().position;
    let caret = doc_offset(doc, editor, at);
    // An end on the caret's own line is found from the caret. In text with a `\r`, each
    // use of `doc_offset` walks the lines again (ADR-0027).
    let offset = |end: Position| {
        if end.line == at.line {
            caret - at.column + end.column
        } else {
            doc_offset(doc, editor, end)
        }
    };
    let selection = editor
        .selection_bounds()
        .map(|(start, end)| (offset(start), offset(end)));
    (caret, selection)
}

/// Where an edit goes in a buffer that still holds the text from before it, for text
/// with a `\r` (#153): the start, the end of the text to remove, and the text to
/// insert. Both positions come from the buffer's own lines
/// ([`text_editor::Content::position_of`]), because the core's line index does not know
/// the breaks at `\r`.
///
/// The core compares bytes, so an edit can begin or end between the two bytes of a
/// `\r\n` or `\n\r`, where the caret cannot be. Then the whole line ending is replaced,
/// and the byte of it that should stay is inserted again. That byte is read from
/// `text`, the core's text after the edit: before `edit.at` and after the inserted text
/// nothing has changed.
fn cr_edit_span(
    content: &text_editor::Content,
    text: &str,
    edit: core::Edit,
) -> (Position, Position, String) {
    let (start, back) = content.position_of(edit.at);
    let removed_to = edit.at + edit.removed.len();
    let (removed_end, ahead) = match content.position_of(removed_to) {
        (end, 0) => (end, 0),
        (end, _) => {
            let next = Position {
                line: end.line + 1,
                column: 0,
            };
            (next, content.offset_of(next) - removed_to)
        }
    };
    let inserted_to = edit.at + edit.inserted.len();
    let inserted = [
        &text[edit.at - back..edit.at],
        edit.inserted.as_str(),
        &text[inserted_to..inserted_to + ahead],
    ]
    .concat();
    (start, removed_end, inserted)
}

/// Replace the text from `start` to `removed_end` in the buffer with `inserted`
/// (ADR-0252). Both positions are those from before the edit. The caret is then at the
/// end of `inserted`, until the core's [`Effect::RevealRange`] says where it goes.
fn splice_buffer(
    content: &mut text_editor::Content,
    start: Position,
    removed_end: Position,
    inserted: String,
) {
    content.move_to(Cursor {
        position: removed_end,
        selection: (removed_end != start).then_some(start),
    });
    content.perform(text_editor::Action::Edit(if inserted.is_empty() {
        text_editor::Edit::Delete
    } else {
        text_editor::Edit::Paste(Arc::new(inserted))
    }));
}

/// A document whose save waits for an answer. The file has changed on disk since we
/// loaded or saved it (#51, ADR-0271), or some of its bytes could not be read (#214,
/// ADR-0224), so the core sent [`Effect::ConfirmOverwrite`] instead of writing.
#[derive(Debug, Clone)]
struct PendingOverwrite {
    id: TabId,
    title: String,
    path: Option<PathBuf>,
    /// What the file at `path` looked like when the question came up, once the app has seen
    /// it. The answer is only about that version (ADR-0271).
    look: Option<Look>,
}

/// Measure a decoded text against the limits for large files (#102), in one pass.
/// Returns `Some` if the user should be asked first: at [`LARGE_FILE_LINES`] lines, at
/// [`LARGE_FILE_BYTES`] bytes, or with a line of [`LARGE_FILE_LINE_BYTES`] bytes.
/// Otherwise `None`, and the file opens at once. The lines are counted even if the size
/// alone decides, because the prompt shows the number.
///
/// What a line is differs between the limits (#148, ADR-0048). The number of lines is
/// that of the editor: [`str::lines`] ends a line at `\n` and `\r\n`, and the split
/// below adds the lone `\r`. The longest line is that of the core, which ends lines
/// only at `\n`. The line endings of this text are not unified yet, but `str::lines`
/// already leaves out the `\r` of a `\r\n`, so the lengths are those that the core will
/// see.
fn large_file_scan(content: &str) -> Option<LargeFileScan> {
    let mut lines = 0usize;
    let mut longest = 0usize;
    let mut longest_shown = 0usize;
    if content.contains('\r') {
        for line in content.lines() {
            longest = longest.max(line.len());
            for shown in line.split('\r') {
                lines += 1;
                longest_shown = longest_shown.max(shown.len());
            }
        }
        // A lone `\r` at the very end finishes the last line, as a `\n` would. It does
        // not start another one, so take back the empty piece that `split` gave.
        if content.ends_with('\r') {
            lines -= 1;
        }
    } else {
        // Text without a `\r`, the usual case. One look at the whole text tells, and
        // then each line does not have to be searched again.
        for line in content.lines() {
            lines += 1;
            longest = longest.max(line.len());
        }
        longest_shown = longest;
    }
    let long_line = longest >= LARGE_FILE_LINE_BYTES;
    (lines >= LARGE_FILE_LINES || long_line || content.len() >= LARGE_FILE_BYTES).then_some(
        LargeFileScan {
            bytes: content.len(),
            lines,
            cr_joined: long_line && longest_shown < LARGE_FILE_LINE_BYTES,
        },
    )
}

/// Whether loading `file` throws away unsaved changes, because it replaces the text of a
/// tab that has some.
fn loses_edits(core: &core::State, file: &FileToRead) -> bool {
    let loses = |d: &core::Document| Some(d.id) == file.tab && d.loses_changes_if_read_again();
    core.docs.iter().any(loses)
}

/// What the bar for a waiting file says. If the file is not large, that is only what a
/// yes loses (#212). For a large one (#102, ADR-0048) it is which limit the file is over,
/// in words the user knows, and what opening it costs. With many lines it gives the
/// lines and the size, and if only the size is over the limit, the size. One huge line
/// is called that, because "1 lines" would mislead. If the core sees a huge line only
/// because the line endings are lone `\r`s, the text says so, whichever limit the file
/// is over (#148). `loses_edits` says whether a yes throws away unsaved edits, and
/// `waiting` is the number of large files that come after this one.
fn load_prompt(pending: &PendingLoad, loses_edits: bool, waiting: usize) -> String {
    let path = &pending.file.path;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let Some(scan) = pending.scan else {
        return format!(
            "\u{201c}{name}\u{201d} has unsaved changes. Loading it again will lose them."
        );
    };
    // In MiB, like the limit `LARGE_FILE_BYTES`.
    let size = format!("{:.1} MiB", scan.bytes as f64 / (1024.0 * 1024.0));
    // On screen this is many short lines. Only the core has one long one.
    const CR: &str =
        "uses classic Mac OS (CR) line endings, which are edited as one very long line";
    let scale = if scan.lines >= LARGE_FILE_LINES {
        format!("has {} lines ({size})", scan.lines)
    } else if scan.bytes >= LARGE_FILE_BYTES {
        format!("is {size}")
    } else if scan.cr_joined {
        CR.to_string()
    } else {
        "has a very long line".to_string()
    };
    let cr = if scan.cr_joined && !scale.starts_with("uses") {
        format!(" and {CR}")
    } else {
        String::new()
    };
    let cost = if pending.file.tab.is_none() {
        "Opening it may take a while and, for the largest files, use several GB of memory."
    } else {
        "Loading it again may take a while and, for the largest files, use several GB of memory."
    };
    let edits = if loses_edits {
        " Your unsaved edits will be lost."
    } else {
        ""
    };
    let queue = match waiting {
        0 => String::new(),
        1 => " 1 more large file is waiting.".to_string(),
        n => format!(" {n} more large files are waiting."),
    };
    format!("\u{201c}{name}\u{201d} {scale}{cr}. {cost}{edits}{queue}")
}

/// What [`Shell::view`] shows that depends on the caret. It is worked out **once after
/// a message**, and `view` only reads it (#126, ADR-0162).
///
/// `view` runs after every batch of messages, even when only the pointer moved over the
/// editor. So it must not work this out itself: [`core::brackets::match_at`] walks from
/// the caret to the matching bracket. If there is none, it walks to the end of the
/// document, or to its start for a closing bracket.
/// (The caret blinks every 500 ms. That redraws the widgets that are there, with their
/// `draw` and `layout`, and does not run `view`.)
///
/// The caret only moves in [`Shell::dispatch`], through `Content::perform` or
/// `move_to`. The document, the active tab, the language and the encoding only change
/// through `apply_core`. So [`Shell::update`] works this out again after every message
/// that can change any of them, and not after the others (see there).
#[derive(Debug, Clone, PartialEq)]
struct Readouts {
    /// What the status bar shows for the active document (#37/#55).
    status: core::StatusBar,
    /// The bracket pair next to the caret (#41), in the widget's coordinates, or
    /// `None` when the caret touches no bracket or something is selected (#363).
    bracket: Option<BracketHighlight>,
}

impl Readouts {
    /// Work out both for `doc` and its editor buffer. This needs no renderer, so tests
    /// can call it. The widget counts in lines and byte columns, the core in bytes.
    /// [`caret_and_selection`] gives what [`core::status()`] and
    /// [`core::brackets::match_at`] take, and [`editor_position`] turns the brackets
    /// back. With the document's line index that is O(1) and O(log n) (#126), but not
    /// if the text holds a `\r` (#153).
    ///
    /// If the text holds a `\r`, only the editor knows its lines, so their numbers come
    /// from there (ADR-0223).
    fn of(doc: &core::Document, editor: &text_editor::Content) -> Self {
        let (caret, selection) = caret_and_selection(doc, editor);
        let to_pos = |off: usize| editor_position(doc, editor, off, Round::Back);
        let status = if doc.has_cr() {
            let at = editor.cursor().position;
            let before_caret = &doc.content()[caret - at.column..caret];
            core::StatusBar {
                line: at.line + 1,
                column: before_caret.chars().count() + 1,
                lines: editor.line_count(),
                // Asked about byte 0, the core has no column to count. Its line can be
                // the whole text up to the caret.
                ..core::status(doc, 0, selection)
            }
        } else {
            core::status(doc, caret, selection)
        };
        let bracket = match selection {
            None => core::brackets::match_at(doc.content(), caret),
            Some(_) => None,
        };
        Readouts {
            status,
            bracket: bracket.map(|m| BracketHighlight {
                here: to_pos(m.here),
                partner: m.partner.map(to_pos),
            }),
        }
    }
}

/// The tabs of one frame (#70): the name of each, which ones are on the strip and which
/// behind `▾ N more`. Worked out once per [`Shell::view`], for [`Shell::tab_strip`] and
/// for [`Shell::tabs_overflow_menu`] (ADR-0162). A tab without unsaved changes borrows
/// the document's title. Only a tab with changes needs its own string, for its
/// "•".
struct TabSplit<'a> {
    /// The name of each tab, by tab index.
    names: Vec<Cow<'a, str>>,
    /// The tabs on the strip, in order.
    visible: Vec<usize>,
    /// The tabs in the overflow menu, in order.
    overflow: Vec<usize>,
}

/// The whole shell: the core's state, and what only the window needs to know, such as
/// the editor buffers, the last error and which bars and menus are open.
struct Shell {
    core: core::State,
    /// The editor buffer of each tab, by [`TabId`] (#94, ADR-0041). It also holds that
    /// tab's caret and scroll position. [`Shell::sync_editor_cache`] keeps exactly one
    /// for each document in `core.docs`. So there is always one for the active tab,
    /// which [`Shell::active_editor`] relies on.
    editors: HashMap<TabId, text_editor::Content>,
    title: String,
    error: Option<String>,
    /// The text of the go-to-line field. It becomes a number only when it is submitted.
    /// Everything else about finding is in the core.
    goto_input: String,
    /// What can be undone in each field of the find bar (#224), in the order of
    /// [`FindField`]. Every change of a field after the bar has opened must be in here,
    /// because a step only fits the text it was made in.
    field_history: [core::History; 3],
    /// The replacements that Undo and Redo in a field of the find bar are for (#224):
    /// their tab, and the numbers of their undo steps. They were made one after the
    /// other, and nothing else has changed that text or a field since.
    replaced: Option<(TabId, RangeInclusive<u64>)>,
    /// The tabs in which the search has selected what is selected: a match, or what `Replace`
    /// has put in (#231, #541). That is not taken over as the new search text. An id is not
    /// used again, so one of a closed tab may stay.
    search_selected: HashSet<TabId>,
    /// The questions that wait for an answer. [`Shell::view`] shows the first one, and
    /// [`Shell::ask`] says where a new one goes (ADR-0275).
    questions: VecDeque<Question>,
    /// The id for the next [`PendingLoad`] (#148).
    next_load_id: u64,
    /// Whether a dragged file is over the window (#42). [`Shell::view`] then shows the
    /// "drop to open" overlay.
    drag_hover: bool,
    /// Where the editor's context menu is open, or `None` if it is closed (#97 item 3,
    /// ADR-0161). The place is counted from the editor's top left corner, as `on_move`
    /// reports it, so [`Shell::view`] does not need to know where the editor is in the
    /// window.
    context_menu: Option<Point>,
    /// Where the pointer was last seen over the editor, counted from the editor's top
    /// left corner. A right-click opens the menu there. iced only reports the pointer
    /// through `mouse_area::on_move`, with every movement, so [`Shell::update`] must
    /// not repaint for it (ADR-0072).
    cursor_in_editor: Point,
    /// Whether the settings are being written right now (#96). Only one write runs at a
    /// time (ADR-0052). A change that comes meanwhile waits in
    /// [`Shell::pending_prefs`].
    prefs_writing: bool,
    /// The settings to write when the running write is done, if they changed meanwhile
    /// (#96). Only the *newest* are kept (ADR-0052).
    pending_prefs: Option<core::Preferences>,
    /// Counted up by [`Shell::update`], and read by [`Shell::app_style`] to change the
    /// background colour a little. Without it, parts of the window can show old
    /// content. It looks useless and is not: ADR-0072.
    repaint_nudge: u8,
    /// How many more frames redraw the whole window after a scroll (ADR-0072). Without
    /// them, the last step of the mouse wheel can leave old content on screen until
    /// something else happens. While this is not 0, [`Shell::subscription`] sends a
    /// [`Message::ScrollSettle`] with each frame, which counts it down. At 0 the app is
    /// idle again.
    scroll_settle: u8,
    /// The width of the window in logical pixels (#70), from `window::Event::Resized`.
    /// The tab strip is as wide as the window, and `view` has no other way to learn how
    /// many tabs fit on it. Until the first such event, this is iced's default width.
    window_width: f32,
    /// Whether the menu behind `▾ N more` on the tab strip is open (#70). It lists the
    /// tabs that do not fit, and choosing one closes it. The core knows nothing of it,
    /// as with [`Shell::drag_hover`].
    tabs_menu_open: bool,
    /// What the status bar and the bracket highlight show for the active document
    /// (#126). [`Shell::update`] refreshes it after `dispatch`, and [`Shell::view`]
    /// only reads it: see [`Readouts`]. It always fits the caret, because nothing moves
    /// the caret outside `dispatch`.
    readouts: Readouts,
    /// The files of all tabs that have one, sorted and without duplicates. These are
    /// the files that are watched for changes (#51). iced tells one
    /// [`Shell::watch_subscription`] from another by this list. When the list changes,
    /// because a tab was opened, closed or saved under another name, iced starts a new
    /// watcher. So exactly the open files are watched. [`Shell::apply_core`] only
    /// replaces the list when it really has changed. iced asks for the subscription
    /// after every update, and that costs one `Arc` clone (ADR-0162).
    watched: Arc<[PathBuf]>,
    /// The files that are being read to see whether they have changed, each for one tab.
    /// `true` means that the watch has reported the file once more since then. It is looked
    /// at again when the read is done, and not before (ADR-0044).
    checks: HashMap<(TabId, PathBuf), bool>,
}

impl Shell {
    /// How the app starts: the default shell, then the saved settings (#38), then the
    /// `FILE` arguments from the command line (#92). [`run`] has already read the
    /// settings, because the first font depends on them, so they come in as an argument
    /// (#96). Tests that do not need this use [`Shell::new`], which is the same every
    /// time and never sees the user's real settings.
    fn boot_with(prefs: core::Preferences, files: Vec<PathBuf>) -> (Self, Task<Message>) {
        let (mut shell, task) = Self::new();
        // `view` reads the font size, the word wrap and the rest from the core each
        // time, so no editor buffer has to be built again.
        shell.core.apply_preferences(&prefs);
        let open = shell.open_startup_files(files);
        // The files were opened through `dispatch` and not `update`, so do here what
        // `update` would have done (#126). The first frame has to show the status of
        // the active file, not that of the blank tab.
        shell.refresh_readouts();
        (shell, Task::batch([task, open]))
    }

    /// Open the files from the command line, one tab for each file (#92). The `.desktop`
    /// entry's `Exec=notepad-extra %F` and the man page's `FILE…` promise it. Each goes
    /// through [`Message::FileRead`], like one that is dropped (#42). So a path that
    /// cannot be read (missing, a folder, no permission) opens no tab, and the status
    /// bar shows the error. An empty argument, or one that begins with `-`, is left out
    /// ([`arg_names_a_file`]).
    ///
    /// The files are read *one after the other*, in the order given. With a `Task` for
    /// each, the tabs would be in the order in which the reads happen to finish
    /// (ADR-0047).
    fn open_startup_files(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let tasks: Vec<Task<Message>> = paths
            .into_iter()
            // Leave out what a launcher adds, before reading, so that an ordinary start
            // shows no error.
            .filter(|path| arg_names_a_file(path))
            .map(|path| {
                // A drop and the picker give the full path, and a tab is found by it
                // before the file is read (ADR-0221).
                let file = FileToRead::opening(std::path::absolute(&path).unwrap_or(path));
                let result = core::io::read_file_bytes(&file.path);
                self.dispatch(Message::FileRead { file, result })
            })
            .collect();
        Task::batch(tasks)
    }

    fn new() -> (Self, Task<Message>) {
        // In the app, iced does it later, when it opens the window.
        #[cfg(test)]
        fonts::load_bundled();
        let core = core::State::default();
        // Store the buffer of the first document here, because `active_editor` needs
        // one even before the first `apply_core` (#94).
        let mut editors = HashMap::new();
        editors.insert(
            core.active_doc().id,
            text_editor::Content::with_text(core.active_doc().content()),
        );
        let title = window_title(&core);
        // The first frame is drawn before any `update`, so the readouts have to be
        // there already (#126).
        let readouts = Readouts::of(core.active_doc(), &editors[&core.active_doc().id]);
        (
            Shell {
                core,
                editors,
                title,
                error: None,
                goto_input: String::new(),
                field_history: Default::default(),
                replaced: None,
                search_selected: HashSet::new(),
                questions: VecDeque::new(),
                next_load_id: 0,
                drag_hover: false,
                context_menu: None,
                cursor_in_editor: Point::ORIGIN,
                prefs_writing: false,
                pending_prefs: None,
                repaint_nudge: 0,
                scroll_settle: 0,
                // iced's default window is 1024×768. The first `Resized` event brings
                // the real width (#70).
                window_width: 1024.0,
                tabs_menu_open: false,
                readouts,
                // The first document has no file, so there is nothing to watch yet.
                watched: Arc::from(Vec::new()),
                checks: HashMap::new(),
            },
            Task::none(),
        )
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    /// Where every message from iced comes in. After [`Shell::dispatch`] has handled
    /// it, [`Shell::repaint_nudge`] is counted up, so that the next frame redraws the
    /// whole window (ADR-0072), and the [`Readouts`] and the questions about unsaved
    /// changes are refreshed for that frame (#126, #448, ADR-0162).
    ///
    /// Two messages get neither. [`Message::EditorCursorMoved`] comes with *every*
    /// movement of the pointer over the editor and only notes where it is (#97 item 3).
    /// [`Message::WindowResized`] only notes the width and closes an open menu, and iced
    /// redraws the window after a resize anyway. Neither can move the caret or change a
    /// document.
    ///
    /// The scroll messages ([`Message::ScrollNudge`], [`Message::ScrollSettle`] and the
    /// widget's `Scroll` action) cannot do that either, so they do not refresh the
    /// readouts. But they are there to redraw the window, so they do count.
    /// Any other message may have changed something and does both.
    fn update(&mut self, message: Message) -> Task<Message> {
        let changes_state = !matches!(
            message,
            Message::EditorCursorMoved(_) | Message::WindowResized(_)
        );
        // Scrolling has to redraw the window, but it moves no caret and changes no
        // document, so the readouts are still right. One step of the wheel is a
        // `Scroll` action, a `ScrollNudge` and three `ScrollSettle` frames. Refreshing
        // for each of them would look for the matching bracket up to five times (#126).
        let moves_caret_or_text = changes_state
            && !matches!(
                message,
                Message::ScrollNudge
                    | Message::ScrollSettle
                    | Message::Edit(text_editor::Action::Scroll { .. })
            );
        let notices = self.notices();
        let task = self.dispatch(message);
        if changes_state {
            self.repaint_nudge = self.repaint_nudge.wrapping_add(1);
        }
        if moves_caret_or_text {
            self.refresh_readouts();
            self.refresh_questions();
        }
        // A question that appears closes an open menu. Otherwise the first click on an
        // answer would only do that (#291).
        if self.notices() != notices {
            self.close_menus();
        }
        task
    }

    /// Close the right-click menu and the list of tabs.
    fn close_menus(&mut self) {
        self.context_menu = None;
        self.tabs_menu_open = false;
    }

    /// Which question the window asks, and whether it shows an error or "Drop files to
    /// open". It is only there to be compared with an earlier one, so that a new question
    /// is noticed.
    fn notices(&self) -> impl PartialEq + use<> {
        (
            self.questions.front().map(Question::key),
            self.announces_disk_change(),
            self.error.is_some(),
            self.drag_hover,
        )
    }

    /// Whether the window says that the file of the active tab has changed on disk (#51).
    /// It does not while it asks whether to load that file again (#236) or whether to
    /// overwrite a file, which can be that of another tab (#218), while the tab is being
    /// saved (#334), or while a tab or the app waits for a save to close (#207).
    fn announces_disk_change(&self) -> bool {
        let doc = self.core.active_doc();
        let is_asked = match self.questions.front() {
            Some(Question::Load(load)) => load.file.tab == Some(doc.id),
            Some(Question::Overwrite(_)) => true,
            _ => false,
        };
        doc.disk_status.is_announced()
            && !is_asked
            && !self.core.is_being_saved(doc.id)
            && !self.core.closing_waits_for_save()
    }

    /// The colours of the interface (#70) for the current [`core::ThemeMode`].
    /// Everything in [`Shell::view`] that we style ourselves takes them from here.
    /// [`Shell::theme`] has the same colours for the rest.
    fn tokens(&self) -> theme::Tokens {
        tokens_for(self.core.preferences().theme)
    }

    /// The background of the window, in the colour `app_bg` like the interface on it
    /// (#70). [`Shell::repaint_nudge`] takes up to 1/255 off its blue. Nobody can see that,
    /// but it makes iced redraw the whole window (ADR-0072).
    fn app_style(&self, theme: &iced::Theme) -> iced::theme::Style {
        use iced::theme::Base;
        let mut style = theme.base();
        style.background_color = self.tokens().app_bg;
        style.background_color.b -= f32::from(self.repaint_nudge) / 65_536.0;
        style
    }

    /// The `iced::Theme` of the whole app (#36, #70). It holds the same colours as
    /// [`tokens`](Self::tokens), for what the shell does *not* style itself, such as
    /// the boxes around brackets in the editor. iced asks for it on every frame, so a
    /// change of theme shows at once. The colours of the highlighted code are chosen in
    /// [`Shell::view`], by the same `ThemeMode`.
    ///
    /// Each theme is built once ([`app_theme`], ADR-0162). A custom `iced::Theme` is an
    /// `Arc`, so handing out a clone costs next to nothing.
    fn theme(&self) -> iced::Theme {
        app_theme(self.core.preferences().theme)
    }

    /// The active tab's editor buffer. There is always one (#94): with every
    /// `apply_core`, [`Shell::sync_editor_cache`] adds one for each document in
    /// `core.docs` that lacks it, and the active document is one of them.
    fn active_editor(&self) -> &text_editor::Content {
        self.editors
            .get(&self.core.active_doc().id)
            .expect("active tab has an editor buffer")
    }

    /// The same buffer as [`Shell::active_editor`], to be changed. The `id` is copied
    /// first, so that `core` is no longer borrowed when `editors` is.
    fn active_editor_mut(&mut self) -> &mut text_editor::Content {
        let id = self.core.active_doc().id;
        self.editors
            .get_mut(&id)
            .expect("active tab has an editor buffer")
    }

    fn dispatch(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::NewTab => self.apply_core(core::Message::NewTab),
            Message::Open => self.apply_core(core::Message::OpenRequested),
            Message::Save => self.apply_core(core::Message::SaveRequested),
            Message::SaveAs => self.dispatch(Message::SaveTabAs(self.core.active_doc().id)),
            Message::SaveTabAs(id) => {
                // The file picker takes the place of a question about overwriting this
                // tab's file (#51). If the user picks the same file, the core asks again
                // if it has to (#214). A question about another tab stays.
                self.take_overwrite(id);
                self.apply_core(core::Message::SaveAsRequested { id })
            }
            // Undo and redo change the text in the core. It returns the exact edit
            // (`Effect::ApplyEdit`), and the shell makes the same edit in the buffer
            // (#137). The toolbar sends these, and Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y
            // (#39), unless the caret is in a field of the find bar (#224).
            Message::Undo => self.apply_core(core::Message::Undo),
            Message::Redo => self.apply_core(core::Message::Redo),
            Message::TabSelected(i) => {
                // The tab may have been chosen in the overflow menu, so close that. The
                // tab is now the active one and so has a place on the strip (#70).
                self.tabs_menu_open = false;
                self.apply_core(core::Message::TabSelected(i))
            }
            Message::TabClosed(id) => self.apply_core(core::Message::TabClosed(id)),
            Message::CloseChoiceMade { id, choice } => {
                // The bar may be about another tab by now. That question stays.
                self.take_question(|q| matches!(q, Question::Close(tab) if *tab == id));
                match choice {
                    CloseChoice::Save => self.apply_core(core::Message::TabCloseSave(id)),
                    CloseChoice::Discard => self.apply_core(core::Message::TabCloseDiscard(id)),
                    CloseChoice::Cancel => Task::none(),
                }
            }

            // Quitting (#69). If nothing is unsaved, the core lets the app close at
            // once. Otherwise it sends `ConfirmQuit`, the shell shows the quit bar, and
            // the answer goes back to the core.
            Message::QuitRequested => self.apply_core(core::Message::QuitRequested),
            Message::QuitChoiceMade(choice) => {
                self.take_question(|q| matches!(q, Question::Quit(_)));
                match choice {
                    QuitChoice::SaveAll => self.apply_core(core::Message::QuitSaveAll),
                    QuitChoice::DiscardAll { counted } => {
                        self.apply_core(core::Message::QuitDiscardAll { counted })
                    }
                    QuitChoice::Cancel => Task::none(),
                }
            }

            Message::Edit(mut action) => {
                // A paste brings its own line endings, but the text uses `\n` only
                // (ADR-0021). Convert them here, without a copy (ADR-0123), so that the
                // buffer and the core still get the same text.
                if let text_editor::Action::Edit(text_editor::Edit::Paste(text)) = &mut action {
                    let text = Arc::make_mut(text);
                    *text = core::EndOfLine::normalize(std::mem::take(text)).1;
                }
                // Moving the caret or selecting must not reach the core. Only a real
                // edit changes the text, and perhaps the dirty flag.
                let is_edit = action.is_edit();
                // Any other action makes what is selected the user's own.
                if !matches!(action, text_editor::Action::Scroll { .. }) {
                    self.search_selected.remove(&self.core.active_doc().id);
                }
                self.active_editor_mut().perform(action);
                if is_edit {
                    // A real edit closes the error banner, and the status bar (Ln/Col,
                    // …) is back (#97 item 7, ADR-0166).
                    self.error = None;
                    let text = self.active_editor().text();
                    self.apply_core(core::Message::Edited(text))
                } else {
                    Task::none()
                }
            }

            // A file that was picked and one that was dropped go the same way: to its tab
            // if it is open (ADR-0221), and otherwise read in the background, then
            // `FileRead`. If the read fails, because the file is missing or is a folder,
            // that shows the error and opens no tab. #42 wants that for a dropped folder.
            // Binary files do open (ADR-0034).
            Message::OpenPicked(Some(path)) => self.open(path),
            Message::OpenPicked(None) => Task::none(),
            Message::FileDropped(path) => {
                // The files have been dropped, so hide the overlay. With several files
                // this comes once for each, which does no harm.
                self.drag_hover = false;
                self.open(path)
            }
            // A drag (#42): show the overlay while a file is over the window, and hide
            // it if the drag leaves without a drop.
            Message::FilesHovered => {
                self.drag_hover = true;
                Task::none()
            }
            Message::FilesHoveredLeft => {
                self.drag_hover = false;
                Task::none()
            }

            Message::FileRead { file, result } => self.load_file(file, result, false),

            // Load the file that the answer was meant for, if it still waits. The others keep
            // their turn. The file is read here and not in the background (ADR-0048).
            Message::LoadConfirmed(id) => match self.take_load(id) {
                Some(p) => {
                    let path = &p.file.path;
                    // A pipe gives its text only once, and reading it again can hang the
                    // window.
                    let result = if std::fs::metadata(path).is_ok_and(|m| !m.is_file()) {
                        Err(format!(
                            "\u{201c}{}\u{201d} cannot be read a second time. Save its text to \
                             a file and open that.",
                            path.display()
                        ))
                    } else {
                        core::io::read_file_bytes(path)
                    };
                    self.load_file(p.file, result, true)
                }
                None => Task::none(),
            },

            // Drop the file and load nothing. The user is still asked about the others
            // that wait (#148).
            Message::LoadCancelled(id) => {
                self.take_load(id);
                Task::none()
            }

            Message::SavePicked {
                id,
                path: Some(path),
            } => {
                // The tab can have the same file by another path, for example through a
                // link. Then give the core that one, so that it asks before bytes that
                // could not be read are lost (#214). No other save needs this. The picked
                // path comes first: for a new file, the app then does not wait for the
                // old one, which can be on a drive that no longer answers.
                let doc = self.core.docs.iter().find(|d| d.id == id && d.lossy());
                let own = doc.and_then(|d| d.path.clone()).filter(|own| {
                    let real = path.canonicalize().ok();
                    real.is_some() && real == own.canonicalize().ok()
                });
                let path = own.unwrap_or(path);
                self.apply_core(core::Message::SavePathChosen { id, path })
            }
            // The save dialog was cancelled. The core has to know, so that it forgets a
            // "save before closing". Otherwise a later, unrelated save would close the
            // tab (#31).
            // A question about overwriting can have come up meanwhile. The tab stays
            // unsaved until that is answered too (#575).
            Message::SavePicked { id, path: None } => {
                let asks = |q: &Question| matches!(q, Question::Overwrite(save) if save.id == id);
                let asks_still = self.questions.iter().any(asks);
                let closed = core::Message::SaveAbandoned { id, asks_still };
                self.apply_core(closed)
            }

            Message::Saved {
                id,
                path,
                content,
                encoding,
                result,
            } => {
                let is_written = result.is_ok();
                let ended = match result {
                    // The write has taken the fingerprint of the bytes it wrote (#51). The
                    // tab remembers it, so our own save is never taken for a change by
                    // another program (ADR-0044).
                    Ok(disk) => {
                        self.error = None;
                        // The file now has the text of the tab, so nobody has to be asked any
                        // more whether to load it again (#214). The core ends what waited for
                        // the save itself.
                        let loads = |q: &Question| matches!(q, Question::Load(load) if load.file.tab == Some(id));
                        self.questions.retain(|q| !loads(q));
                        // If another tab asks about this file, the answer covers this save too.
                        for question in &mut self.questions {
                            if let Question::Overwrite(other) = question
                                && other.path.as_ref() == Some(&path)
                            {
                                other.look = Some(disk.look());
                            }
                        }
                        core::Message::FileSaved {
                            id,
                            path,
                            disk: Some(disk),
                            content,
                            encoding,
                        }
                    }
                    Err(NotSaved::Changed(found)) => core::Message::SaveHeldBack {
                        id,
                        path,
                        found,
                        content,
                    },
                    Err(NotSaved::Failed(e)) => {
                        self.error = Some(e);
                        core::Message::SaveFailed { id, path, content }
                    }
                };
                let next = self.apply_core(ended);
                // A question about overwriting goes when the core does not wait for it any
                // more (#575).
                let asks = |d: &core::Document| d.id == id && d.asks_to_overwrite();
                if is_written && !self.core.docs.iter().any(asks) {
                    self.take_overwrite(id);
                }
                // The watch was not listened to during the save, so look at the file now
                // (#334). Closing the app does not wait for that.
                let doc = self.core.docs.iter().find(|d| d.id == id);
                let path = doc.and_then(|doc| doc.path.clone());
                next.chain(look_at_file(path))
            }

            // ---- External-change watch (#51) ----
            // The watch has looked at these open files. Those that are not as their tab
            // remembers them are read, or reported to the core at once if they are gone.
            Message::DiskEvent {
                looks,
                may_be_others,
            } => {
                // A question about overwriting is about the file as it is seen first.
                for question in &mut self.questions {
                    if let Question::Overwrite(save) = question
                        && let Some(look) = save.path.as_ref().and_then(|path| looks.get(path))
                    {
                        save.look.get_or_insert(*look);
                    }
                }
                // Copy what is needed from the tabs. `self.core` must not be borrowed any
                // more when `apply_core` is called below.
                let docs = self.core.docs.iter();
                let changed: Vec<(TabId, Option<DiskMeta>, PathBuf, Look)> = docs
                    // During its save, a tab would see its own half-written file. It looks
                    // when the save has ended (#334).
                    .filter(|doc| !self.core.is_being_saved(doc.id))
                    .filter_map(|doc| {
                        let (path, look) = looks.get_key_value(doc.path.as_ref()?)?;
                        let base = doc.disk_meta().copied();
                        let changed = (doc.id, base, path.clone(), *look);
                        // A check that is still running may have read another version (#232).
                        let is_read = self.checks.contains_key(&(doc.id, path.clone()));
                        (may_be_others || is_read || !doc.nothing_new(*look)).then_some(changed)
                    })
                    .collect();
                let checks = changed
                    .into_iter()
                    .map(|(id, base, path, look)| match look {
                        // Gone, or the app cannot tell. Then the file may be there, and a
                        // save would overwrite it. There is nothing to hash.
                        Err(_) => {
                            let meta = Err(look);
                            self.apply_core(core::Message::DiskChanged { id, meta })
                        }
                        // Changed, or there again: hash it in the background, then report.
                        Ok(_) => self.compare_file(id, base, path),
                    });
                Task::batch(checks)
            }
            Message::DiskChangeObserved {
                id,
                path,
                base,
                meta,
            } => {
                let reported_again = self.checks.remove(&(id, path.clone())) == Some(true);
                let docs = &self.core.docs;
                // The tab was closed or saved under another name in the meantime.
                let Some(doc) = docs
                    .iter()
                    .find(|d| d.id == id && d.path.as_ref() == Some(&path))
                else {
                    return Task::none();
                };
                // If the tab was saved or loaded during the check, that may have read our own
                // half-written file (#334). So the file is read once more. A look at its time
                // and size is not enough: if it changed during a `Reload`, the tab can know
                // them already, but not the new text (#232).
                if doc.disk_meta() != base.as_ref() {
                    let base = doc.disk_meta().copied();
                    return self.compare_file(id, base, path);
                }
                // The file can have changed again since the check began. That newer change has
                // a check of its own, which may already be done. So this result is dropped if
                // it says that the file is as the tab knows it when it no longer is, or if the
                // tab knows that the file is gone and that is so again (ADR-0044). Only one look
                // at the file, because on a drive that no longer answers it can take a minute
                // (#424).
                let now = || core::io::look_of(std::fs::metadata(&path));
                let is_out_of_date = meta.is_ok_and(|read| match doc.disk_status {
                    _ if doc.file_is_unchanged(&read) => now() != read.look(),
                    DiskStatus::Gone { look, .. } => look.is_err() && now() == look,
                    _ => false,
                });
                let told = if is_out_of_date {
                    Task::none()
                } else {
                    self.apply_core(core::Message::DiskChanged { id, meta })
                };
                if reported_again {
                    told.chain(look_at_file(Some(path)))
                } else {
                    told
                }
            }
            // "Reload" on the disk-changed bar: lose the edits and take the file from
            // disk.
            Message::ReloadChangedFile(id) => self.apply_core(core::Message::ReloadFromDisk { id }),
            // "Keep mine" or "Keep in editor" on the same bar: keep the text and close the
            // bar. If the bar says something else by now, nobody has read that, and it stays.
            Message::KeepMyChanges(id, said) => {
                let said = (id, discriminant(&said));
                let mut docs = self.core.docs.iter();
                if docs.any(|doc| (doc.id, discriminant(&doc.disk_status)) == said) {
                    self.apply_core(core::Message::KeepMine { id })
                } else {
                    Task::none()
                }
            }
            // The stale-save bar. A cancel has to reach the core, as from the save
            // dialog, so that a close or a quit that waited for this save is called off
            // (#207). A click may come after the bar has moved on to another file, and
            // then it counts for nothing (ADR-0007).
            Message::OverwriteChoiceMade { id, choice } => {
                let Some(PendingOverwrite { look, .. }) = self.take_overwrite(id) else {
                    return Task::none();
                };
                let answer = match choice {
                    OverwriteChoice::Overwrite => core::Message::OverwriteConfirmed { id, look },
                    OverwriteChoice::SaveAs => core::Message::SaveAsRequested { id },
                    OverwriteChoice::Cancel => core::Message::SaveAbandoned {
                        id,
                        asks_still: false,
                    },
                };
                self.apply_core(answer)
            }

            // Close the error banner (#97 item 7). Only the shell knows about the
            // error, so the core is not asked. The next frame shows the status bar
            // again.
            Message::DismissError => {
                self.error = None;
                Task::none()
            }

            // `update` makes this frame redraw the whole window. The counter does the
            // same for the next three, so that the last step of a scroll leaves nothing
            // old on screen (see `scroll_settle`).
            Message::ScrollNudge => {
                self.scroll_settle = 3;
                Task::none()
            }
            // One of the frames after a scroll. `update` has already made it redraw the
            // whole window, so all that is left is to count down.
            Message::ScrollSettle => {
                self.scroll_settle = self.scroll_settle.saturating_sub(1);
                Task::none()
            }

            // The tab strip needs the width to know which tabs fit (#70). An open menu could
            // now be out of sight and still take the next click, so it closes. iced redraws
            // the window after a resize anyway.
            Message::WindowResized(width) => {
                self.window_width = width;
                self.close_menus();
                Task::none()
            }

            // Open or close the tab overflow menu (#70). Only the shell knows about it.
            Message::ToggleTabsMenu => {
                self.tabs_menu_open = !self.tabs_menu_open;
                Task::none()
            }

            // ---- Editor context menu (#97 item 3, ADR-0161) ----
            // Remember where the pointer is, so that a right-click can open the menu
            // there. This comes with every movement of the pointer, so it has to stay
            // cheap, and `update` does not repaint for it (see there).
            Message::EditorCursorMoved(pos) => {
                self.cursor_in_editor = pos;
                Task::none()
            }
            // A right-click opens the menu where the pointer is. Choosing an action or
            // clicking somewhere else closes it. Only the shell knows about the menu.
            Message::ContextMenuOpened => {
                self.context_menu = Some(self.cursor_in_editor);
                Task::none()
            }
            Message::MenusDismissed => {
                self.close_menus();
                Task::none()
            }
            // Copy the selection to the clipboard. If nothing is selected, only close
            // the menu.
            Message::ContextCopy => {
                self.context_menu = None;
                match self.active_editor().selection() {
                    Some(sel) if !sel.is_empty() => iced::clipboard::write(sel),
                    _ => Task::none(),
                }
            }
            // Cut: copy the selection, then delete it as an ordinary edit. So this
            // closes an error banner and can be undone, like deleting with the
            // keyboard. If nothing is selected, only close the menu.
            Message::ContextCut => {
                self.context_menu = None;
                match self.active_editor().selection() {
                    Some(sel) if !sel.is_empty() => {
                        let copy = iced::clipboard::write(sel);
                        let delete = self.dispatch(Message::Edit(text_editor::Action::Edit(
                            text_editor::Edit::Delete,
                        )));
                        Task::batch([copy, delete])
                    }
                    _ => Task::none(),
                }
            }
            // Send the text the same way as Ctrl+V, so that it is one step to undo. If
            // the clipboard is empty or cannot be read, there is nothing to paste.
            Message::ContextPaste(text) => {
                self.context_menu = None;
                match text.filter(|text| !text.is_empty()) {
                    Some(text) => self.dispatch(Message::Edit(text_editor::Action::Edit(
                        text_editor::Edit::Paste(std::sync::Arc::new(text)),
                    ))),
                    None => Task::none(),
                }
            }
            // Select All only selects, it is no edit. The widget has an action for it.
            Message::ContextSelectAll => {
                self.context_menu = None;
                self.dispatch(Message::Edit(text_editor::Action::SelectAll))
            }

            // ---- Find / Replace / Go-to-line (#33) ----
            // The toolbar button opens the bar or closes it. When it opens the bar, the
            // caret goes into the find field, as with Ctrl+F (#128, ADR-0164).
            Message::ToggleFind => {
                if self.core.find.open {
                    self.apply_core(core::Message::FindClosed)
                } else {
                    self.dispatch(Message::OpenFind(FindField::Find))
                }
            }
            // Open the bar if it is not open yet (#39, ADR-0164), and set the focus in
            // any case (#128). The focus comes *after* the opening, because the field
            // has to be there first.
            Message::OpenFind(field) => {
                let open = if !self.core.find.open {
                    self.open_find()
                } else if field != FindField::GoTo
                    && let Some(text) = self.selected_in_a_line()
                    // The text of a match must not replace a regular expression.
                    && !self.search_selected.contains(&self.core.active_doc().id)
                {
                    // A step of its own, so that Undo in the field brings the old text back.
                    if let Some(edit) = core::diff(self.field_text(FindField::Find), &text) {
                        self.field_history[FindField::Find as usize].record_alone(edit);
                        self.replaced = None;
                    }
                    self.apply_core(core::Message::FindOpenedWith(text))
                } else {
                    Task::none()
                };
                Task::batch([open, self.dispatch(Message::GoToField(field))])
            }
            // Escape has closed the bar before this key while the app was busy (#432).
            Message::GoToField(field) if !self.core.find.open => {
                self.dispatch(Message::OpenFind(field))
            }
            // The text in the field is selected, so typing replaces it. The focus puts the
            // caret at the end, so it comes before the selection.
            Message::GoToField(field) => iced::widget::operation::focus(field.id())
                .chain(iced::widget::operation::select_all(field.id())),
            Message::CloseFind => self.apply_core(core::Message::FindClosed),
            Message::FindQueryChanged(q) => self.typed_into(FindField::Find, q),
            Message::ReplaceQueryChanged(r) => self.typed_into(FindField::Replace, r),
            Message::GoToInputChanged(s) => self.typed_into(FindField::GoTo, s),
            // These are for the document right after a replacement.
            Message::UndoIn(_) if self.next_is_replacement()[0] => self.dispatch(Message::Undo),
            Message::RedoIn(_) if self.next_is_replacement()[1] => self.dispatch(Message::Redo),
            Message::UndoIn(field) => self.step_in(field, core::History::undo),
            Message::RedoIn(field) => self.step_in(field, core::History::redo),
            Message::FindNext => {
                let selection = self.search_from();
                self.apply_core(core::Message::FindNext { selection })
            }
            Message::FindPrev => {
                let selection = self.search_from();
                self.apply_core(core::Message::FindPrev { selection })
            }
            // The core replaces the text. Its `ApplyEdit` makes the same change in the
            // buffer (#137). After a single replace, its `RevealRange` then selects the
            // next match, or the new text if there is none. After replacing all, it
            // selects what was selected before (#281).
            Message::ReplaceOne => {
                let selection = self.search_from();
                self.replace(core::Message::ReplaceNext { selection })
            }
            Message::ReplaceAll => {
                let selection = self.selection();
                self.replace(core::Message::ReplaceAll { selection })
            }
            Message::ToggleOption(option) => {
                self.apply_core(core::Message::FindOptionToggled(option))
            }
            Message::GoToSubmit => match self.goto_input.trim().parse::<usize>() {
                // Only the editor knows the lines of text with a `\r` (ADR-0223).
                Ok(line) if self.core.active_doc().has_cr() => {
                    let editor = self.active_editor_mut();
                    let line = line.clamp(1, editor.line_count()) - 1;
                    editor.move_to(Cursor {
                        position: Position { line, column: 0 },
                        selection: None,
                    });
                    Task::none()
                }
                Ok(line) => self.apply_core(core::Message::GoToLine(line)),
                Err(_) => Task::none(), // not a number: do nothing
            },

            Message::ZoomIn => self.apply_core(core::Message::ZoomIn),
            Message::ZoomOut => self.apply_core(core::Message::ZoomOut),
            Message::ZoomReset => self.apply_core(core::Message::ZoomReset),
            Message::ToggleWordWrap => self.apply_core(core::Message::ToggleWordWrap),
            Message::ToggleLineNumbers => self.apply_core(core::Message::ToggleLineNumbers),
            // The editor colours the text again after this, because the `theme` in the
            // highlighter's `Settings` has changed (#36).
            Message::ToggleTheme => self.apply_core(core::Message::ToggleTheme),
            Message::SetEditorFont(family) => self.apply_core(core::Message::SetEditorFont(family)),
            Message::SetUiFont(family) => self.apply_core(core::Message::SetUiFont(family)),

            // The language picker (#32). "Auto-detect" gives up the user's own choice,
            // a group heading does nothing, and any other label sets that language. It
            // applies to this tab only, and the text stays the same.
            Message::SetLanguage(label) => {
                if is_group_header(&label) {
                    Task::none()
                } else {
                    let choice = (label != AUTO_DETECT_LABEL).then_some(label);
                    self.apply_core(core::Message::SetLanguage(choice))
                }
            }

            // Line and text operations (#54). A group heading or an unknown label does
            // nothing. The core changes the selection, or the whole text if there is
            // none. Its `ApplyEdit` makes the same change in the buffer (#137). Its
            // `RevealRange` then selects the changed text, or only moves the caret (#344).
            Message::SelectTextOp(label) => match textop_from_label(&label) {
                Some(op) => self.text_operation(op),
                None => Task::none(),
            },
            // What is selected is looked up here and not when the key is pressed, because
            // the app may be busy, and an older key may still change it.
            Message::TabKeyPressed { shift: true } => self.text_operation(core::TextOp::Unindent {
                width: core::textops::DEFAULT_TAB_WIDTH,
            }),
            Message::TabKeyPressed { shift: false } => {
                let Cursor {
                    position,
                    selection,
                } = self.active_editor().cursor();
                if selection.is_some_and(|end| end.line != position.line) {
                    self.text_operation(core::TextOp::Indent)
                } else {
                    let tab = text_editor::Edit::Insert('\t');
                    self.dispatch(Message::Edit(text_editor::Action::Edit(tab)))
                }
            }

            // The encoding picker (#50, #59, #103) always *converts* (ADR-0038): the
            // tab counts as changed, and the next save writes the new encoding, unless
            // characters would be lost. The core ignores a label it does not know.
            Message::SetEncoding(label) => self.apply_core(core::Message::SetEncoding(label)),
            // "Reopen as…" (#50, ADR-0038): read the file again in the chosen encoding,
            // because the detected one was wrong. Its bytes have to be valid in it. The
            // core does nothing for a tab without a file.
            Message::ReopenAs(label) => self.apply_core(core::Message::ReopenAs(label)),

            // The settings have been written (#38), or could not be (ADR-0051). If they
            // changed meanwhile, write the newest ones now (#96, ADR-0052).
            Message::PreferencesSaved => {
                self.prefs_writing = false;
                match self.pending_prefs.take() {
                    Some(prefs) => self.queue_prefs_write(prefs),
                    None => Task::none(),
                }
            }

            // ---- About dialog + external links (#40) ----
            Message::ToggleAbout => {
                let msg = if self.core.about_open() {
                    core::Message::AboutClosed
                } else {
                    core::Message::AboutOpened
                };
                self.apply_core(msg)
            }
            Message::CloseAbout => self.apply_core(core::Message::AboutClosed),
            Message::OpenLicences => {
                self.apply_core(core::Message::LicencesOpened(licences::text()))
            }
            // The core decides whether the URL is safe to open. If not, it returns no
            // effect, so the system never gets to see it.
            Message::OpenLink(url) => self.apply_core(core::Message::OpenUrl(url)),
            // The link has been opened, or could not be. Either way there is nothing to
            // do (see `Message::LinkOpened`).
            Message::LinkOpened => Task::none(),

            // Escape (#39) closes the About panel, or else the find bar, if one of them
            // is open.
            Message::Escape => {
                if self.core.about_open() {
                    self.apply_core(core::Message::AboutClosed)
                } else if self.core.find.open {
                    self.apply_core(core::Message::FindClosed)
                } else {
                    Task::none()
                }
            }
        }
    }

    /// Open the file at `path`, or go to its tab if it is open (ADR-0221). The watch does
    /// not see every change, so the file of that tab is checked now, as if the watch had
    /// reported it. Otherwise the tab could show an older text without saying so.
    fn open(&mut self, path: PathBuf) -> Task<Message> {
        self.error = None;
        let check = look_at_file(Some(path.clone()));
        let open = self.apply_core(core::Message::OpenPathChosen(path));
        // With `Task::batch` the file could be read on the window's thread, and a slow
        // drive would freeze the window. iced polls a batch again at once if one of its
        // tasks has nothing to do, and an open file is not read.
        check.chain(open)
    }

    /// The path of the tab that has the file at `path`. The tab may have opened it by
    /// another path, for example through a link. The disk is asked for the real path only
    /// of a tab for which a file with this time and size would be nothing new (ADR-0221).
    fn open_path_of(&self, path: &Path) -> Option<PathBuf> {
        if self.core.tab_of(path).is_some() {
            return Some(path.to_path_buf());
        }
        let now = core::io::look_of(std::fs::metadata(path));
        let docs = self.core.docs.iter();
        let mut same = docs
            .filter(|d| d.nothing_new(now))
            .filter_map(|d| d.path.as_ref())
            .peekable();
        same.peek()?;
        let file = path.canonicalize().ok()?;
        same.find(|open| open.canonicalize().is_ok_and(|open| open == file))
            .cloned()
    }

    /// The place of the question about opening the file at `path`, if there is one already
    /// (#410), by this path or by another one (ADR-0221). By another path only if the file has
    /// the same time, size and contents, so that the disk is not asked about every file that
    /// waits.
    fn waits_to_open(&self, path: &Path, disk: DiskMeta) -> Option<usize> {
        let real = |path: &Path| path.canonicalize().ok();
        self.questions.iter().position(|question| match question {
            Question::Load(p) if p.file.tab.is_none() => {
                p.file.path == path
                    || p.disk == disk
                        && real(&p.file.path).is_some_and(|open| Some(open) == real(path))
            }
            _ => false,
        })
    }

    /// Read the file of document `id` in the background, to see whether its content has
    /// changed. `base` is what the tab knows of it now. Ends in a
    /// [`Message::DiskChangeObserved`].
    ///
    /// If it is being read for that already, it is only looked at once more afterwards.
    /// Otherwise the reads of a file on a slow drive would overlap (#309).
    fn compare_file(&mut self, id: TabId, base: Option<DiskMeta>, path: PathBuf) -> Task<Message> {
        if let Some(reported_again) = self.checks.get_mut(&(id, path.clone())) {
            *reported_again = true;
            return Task::none();
        }
        self.checks.insert((id, path.clone()), false);
        let file = path.clone();
        let read = on_own_thread(move || core::io::read_fingerprint(&file));
        Task::perform(read, move |meta| Message::DiskChangeObserved {
            id,
            path: path.clone(),
            base,
            meta: meta.unwrap_or(Err(Err(ErrorKind::Other))),
        })
    }

    /// Read a file in the background and send its bytes as [`Message::FileRead`]. A file
    /// from the open dialog, a dropped one (#42) and one that a tab needs again all come
    /// this way.
    fn read_file(file: FileToRead) -> Task<Message> {
        Task::perform(
            async move {
                let result = core::io::read_file_bytes(&file.path);
                (file, result)
            },
            |(file, result)| Message::FileRead { file, result },
        )
    }

    /// Take in the bytes of a file that was read. Every file comes through here (#236).
    /// Its text goes to the core, for a new tab or in place of the text of
    /// [`FileToRead::tab`], and the editor buffer it belongs to is built. If the file is
    /// large (#102, ADR-0048), or if "Reopen as…" would lose unsaved changes (#212), this
    /// only asks, unless the user has already `agreed`.
    fn load_file(
        &mut self,
        file: FileToRead,
        result: Result<(DiskMeta, Vec<u8>), String>,
        agreed: bool,
    ) -> Task<Message> {
        if let Some(id) = file.tab {
            // The tab was closed or saved under another name in the meantime.
            let docs = &self.core.docs;
            if !docs
                .iter()
                .any(|d| d.id == id && d.path.as_ref() == Some(&file.path))
            {
                return Task::none();
            }
            // Only what was read last for a tab counts, so an older question goes.
            self.take_question(|q| matches!(q, Question::Load(p) if p.file.tab == Some(id)));
        }
        // It may have got a tab since it was read or since the question came up, or a tab
        // may have opened it by another path (ADR-0221).
        if file.tab.is_none()
            && result.is_ok()
            && let Some(open) = self.open_path_of(&file.path)
        {
            return self.open(open);
        }
        // The decoding takes the bytes over, so that valid UTF-8, the usual case, is not
        // copied (#126).
        let text = result.and_then(|(disk, bytes)| {
            let (content, encoding, lossy) = file.decode.decode(bytes)?;
            Ok((content, encoding, lossy, disk))
        });
        let (content, encoding, lossy, disk) = match text {
            Ok(text) => text,
            Err(e) => {
                self.error = Some(e);
                return Task::none();
            }
        };
        self.error = None;
        // Ask first, before everything else that waits (ADR-0275). But several files that are
        // opened keep their order (#148). The text is dropped, and `LoadConfirmed` reads the
        // file again (#210).
        if !agreed {
            let scan = large_file_scan(&content);
            // Only "Reopen as…" decodes strictly. The bar with "Reload" has already said
            // that there are unsaved edits.
            let reopened = matches!(file.decode, core::Decode::Strict(_));
            if scan.is_some() || (reopened && loses_edits(&self.core, &file)) {
                let mut place = 0;
                if file.tab.is_none() {
                    let opens =
                        |q: &&Question| matches!(q, Question::Load(p) if p.file.tab.is_none());
                    place = self.questions.iter().take_while(opens).count();
                    match self.waits_to_open(&file.path, disk) {
                        Some(old) if old < place => return Task::none(),
                        // It is asked about already, but behind something else.
                        Some(old) => drop(self.questions.remove(old)),
                        None => {}
                    }
                }
                let pending = PendingLoad {
                    id: self.next_load_id,
                    file,
                    scan,
                    disk,
                };
                self.next_load_id += 1;
                self.questions.insert(place, Question::Load(pending));
                return Task::none();
            }
        }
        match file.tab {
            None => self.apply_core(core::Message::FileLoaded {
                path: file.path,
                content,
                encoding,
                lossy,
                disk: Some(disk),
            }),
            Some(id) => {
                let withdrawn = self.withdraw_overwrite_question(id);
                let loaded = self.apply_core(core::Message::FileReloaded {
                    id,
                    content,
                    encoding,
                    lossy,
                    disk: Some(disk),
                });
                // What the watch has reported since the file was read was compared with the
                // old text, so look at the file once more (#384).
                withdrawn.chain(loaded).chain(look_at_file(Some(file.path)))
            }
        }
    }

    /// What the shell listens to all the time. Dropped files (#42) and other events of
    /// the window become messages in [`on_event`]. The watch reports open files that
    /// change on disk (#51).
    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            iced::event::listen_with(on_event),
            self.watch_subscription(),
        ];
        // For a few frames after a scroll, send a message with each frame, so that it
        // redraws the whole window (see `scroll_settle`). When the counter is at 0,
        // this subscription goes away and the app only redraws when something happens.
        if self.scroll_settle > 0 {
            subs.push(iced::window::frames().map(|_| Message::ScrollSettle));
        }
        Subscription::batch(subs)
    }

    /// The watch over the files of all tabs that have one (#51). iced tells
    /// subscriptions apart by their data, which is the sorted list of files here. When
    /// a tab is opened, closed or saved under another name, the list is another one.
    /// Then iced ends the old watcher and starts a new one, so no old watches are left
    /// behind. If no tab has a file, nothing runs. The list is the stored
    /// [`Shell::watched`], so asking for the subscription costs one `Arc` clone
    /// (ADR-0162).
    fn watch_subscription(&self) -> Subscription<Message> {
        if self.watched.is_empty() {
            Subscription::none()
        } else {
            Subscription::run_with(Arc::clone(&self.watched), watch_worker)
        }
    }

    /// Bring [`Shell::watched`] in line with the files of the tabs (#51, #126). The
    /// paths are collected *by reference* and compared with the list. Only if they
    /// differ is a new list made. So a message that opens, closes or renames no tab
    /// costs a few comparisons, and the subscription keeps the very same `Arc`.
    fn refresh_watched(&mut self) {
        let mut paths: Vec<&Path> = self
            .core
            .docs
            .iter()
            .filter_map(|d| d.path.as_deref())
            .collect();
        paths.sort_unstable();
        paths.dedup();
        if !self
            .watched
            .iter()
            .map(PathBuf::as_path)
            .eq(paths.iter().copied())
        {
            self.watched = paths.into_iter().map(Path::to_path_buf).collect();
        }
    }

    /// Give a message to the core and carry out every [`Effect`] it returns.
    fn apply_core(&mut self, msg: core::Message) -> Task<Message> {
        // What comes when a file has been written, the user has not just asked for.
        let by_itself = matches!(msg, core::Message::FileSaved { .. });
        let effects = core::update(&mut self.core, msg);
        if self.next_is_replacement() == [false, false] {
            self.replaced = None;
        }
        self.sync_editor_cache();
        self.refresh_watched();
        let tasks = effects.into_iter().map(|e| self.run_effect(e, by_itself));
        Task::batch(tasks.collect::<Vec<_>>())
    }

    /// Close the question about overwriting the file of document `id`, if there is one,
    /// because the file has been read again and the question was about the file as it was
    /// before (#214). That counts as cancelled, so nothing waits any longer for this save.
    fn withdraw_overwrite_question(&mut self, id: TabId) -> Task<Message> {
        match self.take_overwrite(id) {
            Some(_) => {
                let cancelled = core::Message::SaveAbandoned {
                    id,
                    asks_still: false,
                };
                self.apply_core(cancelled)
            }
            None => Task::none(),
        }
    }

    /// Ask `question`, before the others because the user has just asked for it, or after them
    /// if it comes up `by_itself` (ADR-0275). One that is there already is still about the file
    /// as it was when it came up, because the user may have read it (ADR-0271).
    fn ask(&mut self, question: Question, by_itself: bool) {
        let key = question.key();
        let is_it = |q: &Question| q.key() == key;
        if !by_itself {
            let question = self.take_question(is_it).unwrap_or(question);
            self.questions.push_front(question);
        } else if !self.questions.iter().any(is_it) {
            self.questions.push_back(question);
        }
    }

    /// Take out the question that is `wanted`, for its answer or because it has no point any
    /// more. A click can come when the question is gone or another one is shown. It counts
    /// only for the one it names (ADR-0007).
    fn take_question(&mut self, wanted: impl Fn(&Question) -> bool) -> Option<Question> {
        let place = self.questions.iter().position(wanted)?;
        self.questions.remove(place)
    }

    /// Take out the question about overwriting the file of document `id`.
    fn take_overwrite(&mut self, id: TabId) -> Option<PendingOverwrite> {
        match self.take_question(|q| matches!(q, Question::Overwrite(save) if save.id == id))? {
            Question::Overwrite(save) => Some(save),
            _ => None,
        }
    }

    /// Take out the question about loading the file with this `id` (#148, ADR-0048).
    fn take_load(&mut self, id: u64) -> Option<PendingLoad> {
        match self.take_question(|q| matches!(q, Question::Load(load) if load.id == id))? {
            Question::Load(load) => Some(load),
            _ => None,
        }
    }

    /// Bring the editor buffers in line with the core's documents (#94, ADR-0041), in
    /// two steps. Both are skipped if there is already one buffer for each document
    /// (#126).
    ///
    /// 1. **Remove** the buffers of closed tabs, so that they do not pile up, and the
    ///    questions whether to load their files again (#236) or to overwrite them (#313).
    /// 2. **Create** a buffer for each tab that has none, from its document's text: a
    ///    new tab, an opened file, the first document, or one whose buffer was dropped
    ///    for [`Effect::TextReplaced`]. A tab that has a buffer keeps it, with its
    ///    caret and scroll position, even when it becomes the active one.
    ///
    /// Undo, redo, replace and the text operations need no new buffer. They reach it as
    /// an exact edit ([`Shell::apply_edit_to_buffer`], #137). Neither does `Edited`,
    /// whose text *came from* the editor.
    fn sync_editor_cache(&mut self) {
        // The usual case (#126): as many buffers as documents, and every document has
        // one. The ids are unique, so nothing is missing and nothing is left over. That
        // is so for every message that opens or closes no tab. This runs for *every*
        // message to the core, even for each key press, so it must not build the
        // `HashSet` that step 1 needs.
        let in_step = self.editors.len() == self.core.docs.len()
            && self
                .core
                .docs
                .iter()
                .all(|d| self.editors.contains_key(&d.id));
        if !in_step {
            // 1. Remove the buffers of closed tabs, and the questions about them.
            let live: HashSet<TabId> = self.core.docs.iter().map(|d| d.id).collect();
            self.editors.retain(|id, _| live.contains(id));
            self.questions
                .retain(|q| q.tab_of_file().is_none_or(|id| live.contains(&id)));

            // 2. Create a buffer for each tab that has none.
            for doc in &self.core.docs {
                self.editors
                    .entry(doc.id)
                    .or_insert_with(|| text_editor::Content::with_text(doc.content()));
            }
        }
    }

    /// Make the edit that the core has made to document `id` (undo, redo, replace, a
    /// text operation) in that tab's editor buffer too (#137, ADR-0252).
    ///
    /// The buffer still holds the text from before the edit. If that text has no `\r`,
    /// its lines are those of the core's text. Then the line index finds the start of
    /// the edit in O(log n), and the removed text itself tells where the end is. The
    /// old text has no `\r` if neither the document now nor the removed text has one.
    /// That costs a look at a flag and at the removed text, O(edit). With a `\r`, both
    /// ends come from the buffer's own lines ([`cr_edit_span`], #153, ADR-0027).
    fn apply_edit_to_buffer(&mut self, id: TabId, edit: core::Edit) {
        let Some(doc) = self.core.docs.iter().find(|d| d.id == id) else {
            return;
        };
        let Some(content) = self.editors.get_mut(&id) else {
            return;
        };
        let (start, removed_end, inserted) = if doc.has_cr() || edit.removed.contains('\r') {
            cr_edit_span(content, doc.content(), edit)
        } else {
            let (line, column) = doc.line_col_of(edit.at);
            let start = Position { line, column };
            (start, end_of(start, &edit.removed), edit.inserted)
        };
        splice_buffer(content, start, removed_end, inserted);
    }

    /// What is selected in the active document, as byte offsets with the caret second. If
    /// nothing is selected, both are the caret.
    fn selection(&self) -> (usize, usize) {
        let editor = self.active_editor();
        let (caret, selection) = caret_and_selection(self.core.active_doc(), editor);
        let (start, end) = selection.unwrap_or((caret, caret));
        // The caret can be in the middle of selected lines (#220), so ask the editor at which
        // end it is. After a triple click both ends are the clicked place, and the caret goes
        // to the end (#331).
        let Cursor {
            position: at,
            selection: anchor,
        } = editor.cursor();
        let backwards = anchor.is_some_and(|a| (at.line, at.column) < (a.line, a.column));
        if backwards {
            (end, start)
        } else {
            (start, end)
        }
    }

    /// The current match, if it is still what is selected in the editor.
    fn selected_match(&self) -> Option<core::find::Match> {
        let current = self.core.find.current?;
        (self.cursor_at(current.start, current.end) == self.active_editor().cursor())
            .then_some(current)
    }

    /// Where a search starts (#231). A match that is still selected is given exactly, also
    /// if it begins or ends inside a `\r\n`, where the caret cannot be.
    fn search_from(&self) -> (usize, usize) {
        self.selected_match()
            .map_or_else(|| self.selection(), |m| (m.start, m.end))
    }

    /// The caret of the editor at byte `end`, with everything from `start` selected.
    fn cursor_at(&self, start: usize, end: usize) -> Cursor {
        let doc = self.core.active_doc();
        let editor = self.active_editor();
        let round = |back| if back { Round::Back } else { Round::Forward };
        Cursor {
            position: editor_position(doc, editor, end, round(end < start)),
            selection: (start != end)
                .then(|| editor_position(doc, editor, start, round(start < end))),
        }
    }

    /// The text that is selected in the editor, if it is within one line.
    fn selected_in_a_line(&self) -> Option<String> {
        self.active_editor()
            .selection()
            .filter(|sel| !sel.is_empty() && !sel.contains('\n'))
    }

    /// Open the find bar. If text within one line is selected, it becomes the search
    /// text (#97 item 1). A selection over several lines, or none, leaves the field as
    /// it is. Opening the bar never moves the caret in the editor (item 2, ADR-0129).
    /// What was typed into the fields before can no longer be undone (#224).
    fn open_find(&mut self) -> Task<Message> {
        self.field_history = Default::default();
        self.replaced = None;
        let msg = match self.selected_in_a_line() {
            Some(sel) => core::Message::FindOpenedWith(sel),
            None => core::Message::FindOpened,
        };
        self.apply_core(msg)
    }

    /// The text in a field of the find bar.
    fn field_text(&self, field: FindField) -> &str {
        match field {
            FindField::Find => &self.core.find.query,
            FindField::Replace => &self.core.find.replacement,
            FindField::GoTo => &self.goto_input,
        }
    }

    /// Put `text` into a field of the find bar. A new search text is searched for.
    fn set_field(&mut self, field: FindField, text: String) -> Task<Message> {
        self.replaced = None;
        match field {
            FindField::Find => self.apply_core(core::Message::FindQueryChanged(text)),
            FindField::Replace => self.apply_core(core::Message::ReplaceTextChanged(text)),
            FindField::GoTo => {
                self.goto_input = text;
                Task::none()
            }
        }
    }

    /// The user has changed a field of the find bar to `text`. This can be undone there
    /// (#224).
    fn typed_into(&mut self, field: FindField, text: String) -> Task<Message> {
        let old = self.field_text(field).to_owned();
        let history = &mut self.field_history[field as usize];
        if let Some(edit) = history.diff_as_typed(&old, &text) {
            history.record(edit);
        }
        self.set_field(field, text)
    }

    /// Replace one match or all, as `message` says, and add the step to
    /// [`Shell::replaced`].
    fn replace(&mut self, message: core::Message) -> Task<Message> {
        let one = matches!(message, core::Message::ReplaceNext { .. });
        let [before, _] = self.core.active_doc().next_steps();
        // `apply_core` clears `replaced`, because the new step is not in it yet.
        let row = self.replaced.clone();
        let task = self.apply_core(message);
        let doc = self.core.active_doc();
        // Without a match there is no new step.
        if let [Some(step), _] = doc.next_steps()
            && before != Some(step)
        {
            let first = row.map_or(step, |(_, steps)| *steps.start());
            self.replaced = Some((doc.id, first..=step));
            // After the last match, what `Replace` has put in stays selected. It is no
            // match, but the user has not selected it (#547).
            if one {
                self.search_selected.insert(doc.id);
            }
        }
        task
    }

    /// Whether the next undo and the next redo in the document are for a replacement in
    /// [`Shell::replaced`].
    fn next_is_replacement(&self) -> [bool; 2] {
        let doc = self.core.active_doc();
        doc.next_steps().map(|next| match (&self.replaced, next) {
            (Some((tab, steps)), Some(step)) => *tab == doc.id && steps.contains(&step),
            _ => false,
        })
    }

    /// Undo or redo one step in a field of the find bar (#224). `step` says which. The
    /// caret goes behind what changed, as in the text (ADR-0025).
    fn step_in(
        &mut self,
        field: FindField,
        step: fn(&mut core::History) -> Option<core::Edit>,
    ) -> Task<Message> {
        let Some(edit) = step(&mut self.field_history[field as usize]) else {
            return Task::none();
        };
        let mut text = self.field_text(field).to_owned();
        // A step that does not fit must not end the app.
        if text.get(edit.at..edit.at + edit.removed.len()) != Some(&edit.removed) {
            return Task::none();
        }
        edit.apply(&mut text);
        // The field counts what a reader would call characters, and not bytes.
        let caret = text_input::Value::new(&text[..edit.at + edit.inserted.len()]).len();
        Task::batch([
            self.set_field(field, text),
            iced::widget::operation::move_cursor_to(field.id(), caret),
        ])
    }

    /// Write the settings to disk, never more than one write at a time (#96, ADR-0052).
    /// If one is running, `prefs` waits in [`Shell::pending_prefs`], in place of what
    /// waited there before, and is written next (see [`Message::PreferencesSaved`]).
    fn queue_prefs_write(&mut self, prefs: core::Preferences) -> Task<Message> {
        if self.prefs_writing {
            self.pending_prefs = Some(prefs); // only the newest is kept
            Task::none()
        } else {
            self.prefs_writing = true;
            prefs_write_task(config_path(), prefs)
        }
    }

    /// Carry out one [`Effect`] from the core. `by_itself` is for a question, see
    /// [`Shell::ask`].
    fn run_effect(&mut self, effect: Effect, by_itself: bool) -> Task<Message> {
        match effect {
            Effect::SetTitle { title, dirty } => {
                self.title = format_title(&title, dirty);
                Task::none()
            }
            Effect::PickOpenPath => Task::perform(pick_open(), Message::OpenPicked),
            Effect::ReadFile(file) => Self::read_file(file),
            Effect::PickSavePath { id } => {
                Task::perform(pick_save(), move |path| Message::SavePicked { id, path })
            }
            Effect::WriteFile {
                id,
                path,
                content,
                eol,
                encoding,
                expected,
            } => {
                // Without an answer, the core would wait for ever.
                let error = "Failed to save file: the save could not be started or broke off. \
                             Try again.";
                let failed = Message::Saved {
                    id,
                    path: path.clone(),
                    content: String::new(),
                    encoding,
                    result: Err(NotSaved::Failed(error.into())),
                };
                let write = on_own_thread(move || {
                    write_document(id, path, content, eol, encoding, expected)
                });
                Task::future(async move { write.await.unwrap_or(failed) })
            }
            Effect::TextReplaced { id } => {
                self.editors.remove(&id);
                self.sync_editor_cache();
                Task::none()
            }
            Effect::ApplyEdit { id, edit } => {
                self.apply_edit_to_buffer(id, edit);
                Task::none()
            }
            // Select a range of bytes in the editor, or only move the caret if the
            // range is empty, as for go-to-line. The core counts in the same text that
            // the editor holds. `editor_position` turns the offsets into the widget's
            // lines and columns. It uses the line index and does not read the text
            // (#126), but if the text holds a `\r`, it goes through the buffer's own
            // lines (#153). The range is shown also if it is already selected (#284).
            Effect::RevealRange { start, end } => {
                let cursor = self.cursor_at(start, end);
                self.active_editor_mut().move_to(cursor);
                self.active_editor().show_caret();
                // Without a match, only what was selected before can still be selected, after
                // `All` or a text operation. So the note stays as it is.
                if self.core.find.current == Some(core::find::Match { start, end }) {
                    self.search_selected.insert(self.core.active_doc().id);
                }
                Task::none()
            }
            Effect::ShowError(message) => {
                self.error = Some(message);
                Task::none()
            }
            // Ask about unsaved changes with a bar in the window. Its buttons send a
            // [`Message::CloseChoiceMade`].
            Effect::ConfirmClose { id } => {
                self.ask(Question::Close(id), by_itself);
                Task::none()
            }
            // Ask before quitting with a bar in the window (#69, ADR-0171). Its buttons
            // send a [`Message::QuitChoiceMade`].
            Effect::ConfirmQuit => {
                self.ask(Question::Quit(self.core.unsaved()), by_itself);
                Task::none()
            }
            // Ask before writing over a file, with a bar in the window (see
            // [`PendingOverwrite`]).
            Effect::ConfirmOverwrite { id, title } => {
                let doc = self.core.docs.iter().find(|d| d.id == id);
                let path = doc.and_then(|doc| doc.path.clone());
                let look = look_at_file(path.clone());
                let question = PendingOverwrite {
                    id,
                    title,
                    path,
                    look: None,
                };
                self.ask(Question::Overwrite(question), by_itself);
                look
            }
            // The core says it is safe to exit (#69). Closing the only window ends the
            // app.
            Effect::Quit => request_exit(),
            // Write the settings to their file in the background (#38). In a burst of
            // changes only the newest are written next, so that old ones never win
            // (#96): see [`Shell::queue_prefs_write`].
            Effect::SavePreferences(prefs) => self.queue_prefs_write(prefs),
            // Open a link from the About panel in the system's browser, in the
            // background (#40, ADR-0009). The core has checked the URL, and
            // `open_external` checks it again. The result is ignored (ADR-0170).
            Effect::OpenUrl(url) => {
                Task::perform(async move { core::io::open_external(&url) }, |_| {
                    Message::LinkOpened
                })
            }
        }
    }

    /// What the status bar shows for the active document (#37, #55). [`Shell::update`]
    /// has worked it out after the last message ([`Readouts::of`]). This only reads it,
    /// so `view` may call it on every frame (#126).
    fn status(&self) -> &core::StatusBar {
        &self.readouts.status
    }

    /// Run `op` on what is selected in the editor. What it changes if nothing is, the core
    /// decides (#54).
    fn text_operation(&mut self, op: core::TextOp) -> Task<Message> {
        let selection = self.selection();
        self.apply_core(core::Message::TextOperation { op, selection })
    }

    /// The pair of brackets to highlight in the active document (#41). This too only
    /// reads what has been worked out before, like [`Shell::status`] (#126).
    fn active_bracket(&self) -> Option<BracketHighlight> {
        self.readouts.bracket
    }

    /// Work out [`Shell::readouts`] again for the active document and its buffer
    /// (#126). [`Shell::update`] calls this after every message that can move the caret
    /// or change the document. [`Shell::boot_with`] calls it too, because the files it
    /// opens go straight to `dispatch`.
    fn refresh_readouts(&mut self) {
        self.readouts = Readouts::of(self.core.active_doc(), self.active_editor());
    }

    /// Look again what is unsaved for the question about quitting (#448), and take back
    /// each question about unsaved changes that are saved or undone by now (#338). One
    /// about a large file stays.
    fn refresh_questions(&mut self) {
        let core = &self.core;
        self.questions.retain_mut(|question| match question {
            Question::Close(id) => core.is_unsaved(*id),
            Question::Quit(unsaved) => {
                *unsaved = core.unsaved();
                !unsaved.is_empty()
            }
            Question::Load(load) => load.scan.is_some() || loses_edits(core, &load.file),
            Question::Overwrite(_) => true,
        });
    }

    /// The font of the interface (#61), from the setting `ui_font`. `view` and its
    /// parts put it on every widget, so that a newly picked font shows at once. iced
    /// cannot change its default font while the app runs.
    fn ui_font(&self) -> iced::Font {
        fonts::resolve(&self.core.preferences().ui_font)
    }

    /// What the language picker shows as chosen (#32): the language the active tab
    /// uses, whether it was detected or chosen by the user. So for a `.toml` file it
    /// says "TOML". It is always one of the [`language_options`], so the `pick_list`
    /// can show it.
    fn language_picker_selection(&self) -> String {
        self.core.active_doc().language().to_string()
    }

    /// The zoom control (`A− │ A │ A+`, #35): three [`theme::segment`] buttons side by
    /// side within one rounded border ([`theme::segment_group`]). The middle one shows
    /// the font size. A click on it sets the normal size again, like Ctrl+0 (#39).
    fn zoom_group(&self, ui: iced::Font, t: theme::Tokens) -> Element<'_, Message> {
        let seg = |label: String, msg: Message, corners: border::Radius| {
            button(text(label).font(ui))
                .style(theme::segment(t, corners))
                .padding([4, 9])
                .on_press(msg)
        };
        let size = format!("{} pt", self.core.preferences().font_size);
        let left = border::left(theme::SEGMENT_CORNER);
        let right = border::right(theme::SEGMENT_CORNER);
        container(
            row![
                seg("A\u{2212}".to_owned(), Message::ZoomOut, left),
                seg(size, Message::ZoomReset, 0.into()),
                seg("A+".to_owned(), Message::ZoomIn, right),
            ]
            .spacing(0),
        )
        .padding(1)
        .style(theme::segment_group(t))
        .clip(true)
        .into()
    }

    /// One tab (#70): a button to choose it, a `×` to close it, and a line of 2px along
    /// the top, which has the accent colour on the active tab. The two buttons only
    /// look like one, because iced does not allow a button inside a button. The active
    /// tab has the colour `tab_active_bg`, which equals `app_bg`, so it joins the
    /// editor right below it (ADR-0054).
    ///
    /// The width has to be set to `Shrink`. A column takes over `Fill` from its
    /// children, and the line along the top is `Fill`. Without `Shrink` every tab would
    /// get an equal share of the window, and in narrow tabs there would be no room for
    /// the `×`. With it, a tab is as wide as its name and the `×`, and the line still
    /// goes across the whole tab.
    ///
    /// `name` comes from the frame's [`TabSplit`]. For a tab without unsaved changes it
    /// is the borrowed title, so no new string is needed (#126), unless the name is not
    /// UTF-8.
    fn tab_widget<'a>(
        i: usize,
        id: TabId,
        name: Cow<'a, str>,
        active: bool,
        ui: iced::Font,
        t: theme::Tokens,
    ) -> Element<'a, Message> {
        let fg = if active { t.tab_active_fg } else { t.tab_fg };
        let strip = container(Space::new())
            .width(Fill)
            .height(Length::Fixed(2.0))
            .style(theme::tab_top(active, t));
        let body = container(
            row![
                button(text(name).font(ui))
                    .style(theme::tab_label(fg))
                    .on_press(Message::TabSelected(i)),
                button(text("\u{00d7}").font(ui))
                    .style(theme::tab_close(t))
                    .on_press(Message::TabClosed(id)),
            ]
            .spacing(2)
            .align_y(iced::Alignment::Center)
            .padding([5, 10]),
        )
        .style(theme::tab_body(active, t));
        column![strip, body].width(Length::Shrink).into()
    }

    /// The name of each tab, and which tabs are on the strip and which in the overflow
    /// menu (#70). `view` cannot measure text, so the widths are estimated for iced's
    /// default text size of about 16px (ADR-0055). The constants cover the padding of
    /// the tab and of its two buttons, the `×` and the gaps. They have to be generous.
    /// If they are too small, a tab is cut off before the overflow button appears.
    /// [`Shell::view`] calls this once per frame and gives the result to
    /// [`Shell::tab_strip`] and [`Shell::tabs_overflow_menu`], so that both agree.
    fn tab_split(&self) -> TabSplit<'_> {
        let names: Vec<Cow<'_, str>> = self
            .core
            .docs
            .iter()
            .map(|doc| {
                // `dirty()` only reads flags (#126). Only the marker, and a name that
                // is not UTF-8, need a new string.
                if doc.dirty() {
                    Cow::Owned(format!("{} \u{2022}", doc.title()))
                } else {
                    doc.title()
                }
            })
            .collect();
        const GLYPH_W: f32 = 9.0;
        const TAB_CHROME_W: f32 = 70.0;
        // Room for the `▾ N more` button at the right end of the strip.
        const OVERFLOW_W: f32 = 130.0;
        let widths: Vec<f32> = names
            .iter()
            .map(|s| s.chars().count() as f32 * GLYPH_W + TAB_CHROME_W)
            .collect();
        let (visible, overflow) =
            split_tabs_for_width(&widths, self.window_width, OVERFLOW_W, self.core.active);
        TabSplit {
            names,
            visible,
            overflow,
        }
    }

    /// The tab strip (#70): the tabs from the left, each as wide as its name needs.
    /// Those that do not fit are in [`Shell::tabs_overflow_menu`], which a `▾ N more`
    /// button opens (ADR-0055). The active tab is always on the strip. The strip is as
    /// wide as the window and has the colour `tabs_bg`, so the active tab (`app_bg`)
    /// stands out.
    fn tab_strip<'a>(
        &'a self,
        ui: iced::Font,
        t: theme::Tokens,
        split: &TabSplit<'a>,
    ) -> Element<'a, Message> {
        let active = self.core.active;
        let mut tabs = row![].spacing(0);
        for &i in &split.visible {
            // Cloning a borrowed name only copies a pointer. Only the name of a tab
            // with unsaved changes, or one that is not UTF-8, is a real `String` clone
            // (#126).
            tabs = tabs.push(Self::tab_widget(
                i,
                self.core.docs[i].id,
                split.names[i].clone(),
                i == active,
                ui,
                t,
            ));
        }
        if !split.overflow.is_empty() {
            // In the accent colour while the menu is open, like the toggles in the
            // toolbar.
            tabs = tabs.push(
                button(text(format!("\u{25be} {} more", split.overflow.len())).font(ui))
                    .style(theme::toggle(t, self.tabs_menu_open))
                    .padding([6, 10])
                    .on_press(Message::ToggleTabsMenu),
            );
        }
        container(tabs)
            .width(Fill)
            .style(theme::bar(t.tabs_bg))
            .into()
    }

    /// The menu with the tabs that do not fit on the strip (#70, ADR-0055), each with a
    /// button to choose it and a `×` to close it. `view` floats this card over the top
    /// right corner of the editor, so that it hangs below the `▾ N more` button. The
    /// card has a fixed width and cuts off longer names.
    fn tabs_overflow_menu<'a>(
        &'a self,
        ui: iced::Font,
        t: theme::Tokens,
        split: &TabSplit<'a>,
    ) -> Element<'a, Message> {
        let mut list = column![].spacing(2);
        for &i in &split.overflow {
            list = list.push(
                row![
                    button(text(split.names[i].clone()).font(ui))
                        .style(theme::ghost(t))
                        .width(Fill)
                        .on_press(Message::TabSelected(i)),
                    button(text("\u{00d7}").font(ui))
                        .style(theme::tab_close(t))
                        .on_press(Message::TabClosed(self.core.docs[i].id)),
                ]
                .spacing(4)
                .align_y(iced::Alignment::Center),
            );
        }
        // Limit the height of the card and let a longer list scroll inside it. `ROW_H`
        // is an estimate of the height of a row, and `MAX_H` is the limit.
        const ROW_H: f32 = 34.0;
        const MAX_H: f32 = 360.0;
        let list_h = (split.overflow.len() as f32 * ROW_H).min(MAX_H);
        let card = container(scrollable(list).height(Length::Fixed(list_h)))
            .padding(6)
            .width(Length::Fixed(260.0))
            .clip(true)
            .style(theme::card(t));
        // Put the card in the top right corner of the editor, a few pixels in, so that it
        // hangs below the `▾ N more` button.
        container(lifted(card, Vector::new(-8.0, 0.0)))
            .width(Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .padding(iced::padding::top(4))
            .into()
    }

    fn view(&self) -> Element<'_, Message> {
        // The font of the interface (#61), from the saved setting. Every widget below
        // gets it, so that a newly picked font shows *at once*. iced has no default
        // font that could be changed while the app runs. `Font` is `Copy`, so `ui` is
        // passed around by value.
        let ui = self.ui_font();
        // Every colour of the interface comes from the tokens of the current theme
        // (#70). `Tokens` is `Copy`, so each `.style()` closure can have its own.
        let t = self.tokens();
        // The theme button (#36) names the theme it switches *to* (ADR-0167). Both
        // symbols, moon and sun, are in the built-in DejaVu Sans Mono. The 🌙 emoji is
        // not, so the moon is ☾.
        let theme_label = if self.core.preferences().theme == core::ThemeMode::Dark {
            "\u{2600} Light" // ☀, a click switches to light
        } else {
            "\u{263E} Dark" // ☾, a click switches to dark
        };
        // New, Open and Save are filled buttons, most others are plain ones (ghost).
        // The toggles below have the accent colour while they are on.
        let tb = |label: &'static str| button(text(label).font(ui)).style(theme::btn(t));
        let gh = |label: &'static str| button(text(label).font(ui)).style(theme::ghost(t));
        // A thin vertical line between groups of buttons.
        let sep = || {
            container(Space::new())
                .width(Length::Fixed(1.0))
                .height(Length::Fixed(20.0))
                .style(theme::bar(t.divider))
        };
        // The toolbar has two groups: file and edit actions, and the view toggles. Each
        // control comes with an estimate of its width, `GLYPH_W` for each character, as
        // on the tab strip. If the window is wide enough, both groups are in one row,
        // with the view group at the right end. If not, the controls go on in further
        // rows (ADR-0056).
        const GLYPH_W: f32 = 9.5;
        const BTN_CHROME: f32 = 28.0;
        const SEP_W: f32 = 13.0;
        const ZOOM_W: f32 = 168.0; // the three-button "A− 16 pt A+" group
        const PICKER_CHROME: f32 = 46.0; // pick_list padding + the arrow
        const SPACING: f32 = 6.0;
        let bw = |chars: usize| chars as f32 * GLYPH_W + BTN_CHROME;
        // A pick_list is as wide as its widest option, even while it shows the
        // placeholder.
        let picker_w = textop_widest_label() as f32 * GLYPH_W + PICKER_CHROME;
        let edit_items: Vec<(f32, Element<'_, Message>)> = vec![
            (bw(3), tb("New").on_press(Message::NewTab).into()),
            (bw(4), tb("Open").on_press(Message::Open).into()),
            (bw(4), tb("Save").on_press(Message::Save).into()),
            (bw(7), gh("Save As").on_press(Message::SaveAs).into()),
            (SEP_W, sep().into()),
            (bw(4), tb("Undo").on_press(Message::Undo).into()),
            (bw(4), tb("Redo").on_press(Message::Redo).into()),
            (
                // Find (#33), in the accent colour while the find bar is open.
                bw(4),
                button(text("Find").font(ui))
                    .style(theme::toggle(t, self.core.find.open))
                    .on_press(Message::ToggleFind)
                    .into(),
            ),
            (
                // Line and text operations (#54). Every entry is an action, so none is
                // ever shown as chosen and the placeholder stays. The action changes
                // the selection, or the whole document if nothing is selected.
                picker_w,
                dropdown(
                    pick_list(textop_options(), None::<String>, Message::SelectTextOp)
                        .placeholder(TEXT_OPS_PLACEHOLDER),
                    ui,
                    t,
                ),
            ),
        ];
        let view_items: Vec<(f32, Element<'_, Message>)> = vec![
            // Zoom (#35): smaller, back to the normal size, larger, as one control.
            (ZOOM_W, self.zoom_group(ui, t)),
            (
                // Word wrap (#34), in the accent colour while it is on.
                bw(4),
                button(text("Wrap").font(ui))
                    .style(theme::toggle(t, self.core.preferences().word_wrap))
                    .on_press(Message::ToggleWordWrap)
                    .into(),
            ),
            (
                // Line numbers (#41), in the accent colour while they show.
                bw(1),
                button(text("#").font(ui))
                    .style(theme::toggle(t, self.core.preferences().show_line_numbers))
                    .on_press(Message::ToggleLineNumbers)
                    .into(),
            ),
            (
                // The theme button (#36), named after the theme it switches *to*.
                bw(theme_label.chars().count()),
                gh(theme_label).on_press(Message::ToggleTheme).into(),
            ),
            (
                // The About panel (#40), in the accent colour while it is open.
                bw(5),
                button(text("About").font(ui))
                    .style(theme::toggle(t, self.core.about_open()))
                    .on_press(Message::ToggleAbout)
                    .into(),
            ),
        ];
        // The width of a group in one row, with the gaps between its items.
        let group_w = |items: &[(f32, Element<'_, Message>)]| -> f32 {
            items.iter().map(|(w, _)| *w).sum::<f32>()
                + SPACING * items.len().saturating_sub(1) as f32
        };
        // Do both fit in one row? With a little to spare, so that the bar wraps just
        // before something would be cut off.
        let one_row = group_w(&edit_items) + SPACING + group_w(&view_items) + 20.0
            <= self.window_width.max(1.0);
        let toolbar_rows: Element<'_, Message> = if one_row {
            let edit = Row::with_children(edit_items.into_iter().map(|(_, e)| e))
                .spacing(SPACING)
                .align_y(iced::Alignment::Center);
            let view = Row::with_children(view_items.into_iter().map(|(_, e)| e))
                .spacing(SPACING)
                .align_y(iced::Alignment::Center);
            row![edit, Space::new().width(Fill), view]
                .align_y(iced::Alignment::Center)
                .into()
        } else {
            let mut all = edit_items;
            all.extend(view_items);
            wrap_items(all, self.window_width.max(1.0) - 20.0, SPACING)
        };
        let toolbar = container(container(toolbar_rows).padding([6, 8]).width(Fill))
            .style(theme::bar(t.toolbar_bg))
            .width(Fill);

        // The names of the tabs and which of them fit, worked out once per frame
        // (ADR-0162) for the strip, for the overflow menu and for the check below
        // whether to show that menu.
        let split = self.tab_split();
        let tabs = self.tab_strip(ui, t, &split);

        let editor = text_editor(self.active_editor())
            .id(keyboard::TEXT)
            .on_action(Message::Edit)
            .key_binding(keyboard::in_the_text)
            .font(fonts::resolve(&self.core.preferences().editor_font))
            .size(f32::from(self.core.preferences().font_size))
            .wrapping(if self.core.preferences().word_wrap {
                Wrapping::Word
            } else {
                Wrapping::None
            })
            // Line numbers follow the setting (#41). The current line and matching
            // brackets are always highlighted.
            .line_numbers(self.core.preferences().show_line_numbers)
            .active_line(true)
            .bracket_match(self.active_bracket())
            // Syntax highlighting (#32, ADR-0062), in the language of the active tab.
            // "Plain Text" has a syntax too, one without colours. So text without
            // highlighting goes the same way, and the type of the widget does not
            // change.
            .highlight_with::<SyntectHighlighter>(
                highlight::Settings {
                    syntax: self.core.active_doc().language(),
                    // The colours of the code go with the theme of the interface (#36,
                    // ADR-0153): GitHub-light in the light one, Monokai in the dark
                    // one.
                    theme: self.core.preferences().theme,
                },
                highlight::to_format,
            )
            .style(theme::editor(t))
            .height(Fill);

        // A right-click on the editor opens a cut/copy/paste/select-all menu (#97 item
        // 3, ADR-0161). The editor widget ignores the right button, so the `mouse_area`
        // around it can catch the click. The menu opens where the pointer is, so follow
        // it. `update` does not repaint for this.
        let editor = mouse_area(editor)
            .on_right_press(Message::ContextMenuOpened)
            .on_move(Message::EditorCursorMoved);
        // The menu that is open, if any.
        let menu = if let Some(anchor) = self.context_menu {
            Some(self.context_menu_card(ui, anchor))
        } else if self.tabs_menu_open && !split.overflow.is_empty() {
            // After tabs were closed in it, the menu can still count as open although all
            // tabs fit. Then there is nothing to show, and nothing may take a click.
            //
            // It hangs from the top right corner of the editor (#70, ADR-0055). The
            // editor begins right under the tab strip, unless a bar is open between
            // them, so this corner is just below the `▾ N more` button and no offset
            // has to be worked out.
            Some(self.tabs_overflow_menu(ui, t, &split))
        } else {
            None
        };
        let menu_open = menu.is_some();
        let editor = float(editor.into(), menu.into_iter().collect());

        let status: Element<'_, Message> = match &self.error {
            // A read or save error takes the place of the status bar, with a `×` to
            // close it (#97 item 7, ADR-0166). An edit closes it too (see
            // `Message::Edit` in `dispatch`).
            Some(e) => {
                let bar = row![
                    text(format!("Error: {e}")).font(ui).width(Fill),
                    button(text("\u{00d7}").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::DismissError),
                ];
                pause(e, bar.spacing(16).align_y(iced::Alignment::Center))
            }
            None => {
                let s = self.status();
                // On the left: where the caret is, how much is selected, and how large
                // the document is.
                //
                // "Sel n" is only shown when something is selected (#97 item 8,
                // ADR-0059). For an empty selection `core::status` gives 0, and the
                // check below relies on that.
                let mut cells: Vec<String> = vec![format!("Ln {}, Col {}", s.line, s.column)];
                if s.selection > 0 {
                    cells.push(format!("Sel {}", s.selection));
                }
                cells.push(format!("{} chars", s.chars));
                cells.push(format!("{} words", s.words));
                cells.push(format!("{} lines", s.lines));
                let left_chars: usize = cells.iter().map(|c| c.chars().count()).sum();
                let left_cells = cells.len();
                let mut left = row![].spacing(16);
                for c in cells {
                    left = left.push(text(c).font(ui));
                }
                // On the right: the language, the line endings, and two dropdowns for
                // the encoding (#50, ADR-0038). The first one shows the document's
                // encoding. Choosing another *converts*: the next save writes that one,
                // unless characters would be lost. The detected encoding may be a rare
                // one that is not in the list, but it is shown all the same, so this is
                // never empty. The second one, "Reopen as…", reads the file again in
                // the chosen encoding, if its bytes are valid in it. It never shows a
                // choice.
                let mode = container(text(s.language).font(ui).size(11))
                    .padding([1, 9])
                    .style(theme::pill(t));
                let right = row![
                    mode,
                    text(s.eol).font(ui),
                    dropdown(
                        pick_list(encoding_options(), Some(&s.encoding), Message::SetEncoding),
                        ui,
                        t,
                    ),
                    dropdown(
                        pick_list(encoding_options(), None::<String>, Message::ReopenAs)
                            .placeholder("Reopen as…"),
                        ui,
                        t,
                    ),
                ]
                .spacing(16)
                .align_y(iced::Alignment::Center);
                // Estimate how wide both groups are. If they fit, they share one row,
                // with the right group at the far end. If the window is too narrow, the
                // right group with its dropdowns gets its own line (ADR-0056). The
                // 24 is about the padding of the status bar itself.
                let est_left = left_chars as f32 * 7.0 + 16.0 * left_cells.saturating_sub(1) as f32;
                let est_right =
                    s.language.chars().count() as f32 * 6.0 + 20.0 + 34.0 + 130.0 + 150.0 + 48.0;
                if est_left + est_right + 24.0 <= self.window_width.max(1.0) {
                    row![left, Space::new().width(Fill), right]
                        .align_y(iced::Alignment::Center)
                        .into()
                } else {
                    column![
                        left,
                        row![Space::new().width(Fill), right].align_y(iced::Alignment::Center),
                    ]
                    .spacing(4)
                    .into()
                }
            }
        };

        // The font pickers (#61), one for the editor and one for the interface. Each
        // lists the built-in family and all installed ones. A choice shows at once, and
        // the UI font also changes these pickers.
        let families = fonts::available_families();
        // The language picker (#32) shows the language *in use*, whether it was
        // detected or chosen by the user. So for a `.toml` file it says "TOML".
        // "Auto-detect" is in the list to give up a choice. `language()` only returns
        // languages that are in `language_options()`, so the picker always has
        // something to show.
        let language_selection = self.language_picker_selection();
        // The controls bar (#70) holds the pickers for the editor font, the UI font and
        // the language. It lies *above* the tab strip (ADR-0054). A label and its
        // picker are one unit, so they never end up in different rows. Unlike the
        // toolbar, this bar wraps by the real widths of the units (`Row::wrap`), not by
        // estimates (#169, ADR-0056).
        let editor_font_unit = row![
            text("Editor font:").font(ui),
            dropdown(
                pick_list(
                    families,
                    Some(self.core.preferences().editor_font.clone()),
                    Message::SetEditorFont,
                )
                // A fixed width, so that a font with a long name does not make the
                // picker wider and crowd the bar.
                .width(Length::Fixed(200.0)),
                ui,
                t,
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let ui_font_unit = row![
            text("UI font:").font(ui),
            dropdown(
                pick_list(
                    families,
                    Some(self.core.preferences().ui_font.clone()),
                    Message::SetUiFont,
                )
                .width(Length::Fixed(200.0)),
                ui,
                t,
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let language_unit = row![
            text("Language:").font(ui),
            dropdown(
                pick_list(
                    language_options(),
                    Some(language_selection),
                    Message::SetLanguage,
                ),
                ui,
                t,
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let controls_units = [editor_font_unit, ui_font_unit, language_unit]
            .into_iter()
            .zip(CONTROLS_UNIT_IDS)
            .map(|(unit, id)| container(unit).id(id).into());
        let controls = container(
            container(
                Row::with_children(controls_units)
                    .spacing(6)
                    .align_y(iced::Alignment::Center)
                    .wrap(),
            )
            .padding([4, 8])
            .width(Fill),
        )
        .style(theme::bar(t.toolbar_bg))
        .width(Fill);

        // A line of 1px between the bars above and the tab strip below (#70).
        let chrome_sep = container(Space::new())
            .width(Fill)
            .height(Length::Fixed(1.0))
            .style(theme::bar(t.toolbar_border));
        // No padding and no gaps, so the bars reach from edge to edge and the tab strip
        // lies directly on the editor (#70, ADR-0054).
        //
        // The column must fill the window in both directions. Otherwise iced gives the
        // editor the width of the toolbar to wrap in instead of that of the window.
        // Long lines then run out of the window and cannot be reached (#34).
        //
        // The questions and the find bar have a place in it even while they are not
        // shown. Otherwise what comes after them would move, and iced would forget its
        // state (ADR-0226).
        let mut questions = column![].width(Fill);
        if let Some(question) = self.questions.front() {
            questions = questions.push(match question {
                Question::Close(id) => self.confirm_bar(*id),
                Question::Quit(unsaved) => self.quit_confirm_bar(unsaved),
                Question::Load(load) => self.load_confirm_bar(load),
                Question::Overwrite(save) => self.overwrite_confirm_bar(save),
            });
        }
        if self.announces_disk_change() {
            questions = questions.push(self.disk_change_bar());
        }
        let find_bar = if self.core.find.open {
            self.find_bar()
        } else {
            Space::new().into()
        };
        let content = column![
            toolbar,
            controls,
            chrome_sep,
            tabs,
            questions,
            find_bar,
            editor,
            container(status)
                .width(Fill)
                .padding([4, 12])
                .style(theme::status_bar(t)),
        ]
        .width(Fill)
        .height(Fill);

        // While a menu is open, a see-through layer covers the whole window, and only the
        // menu is above it. A click beside the menu lands on that layer, which closes the
        // menu and keeps the click to itself (#291). Because the layer has a shape for the
        // pointer, iced hides the pointer from what is below: no button lights up, and the
        // wheel does not scroll the text.
        let mut in_front = Vec::new();
        if menu_open {
            in_front.push(
                mouse_area(Space::new().width(Fill).height(Fill))
                    .on_press(Message::MenusDismissed)
                    .on_right_press(Message::MenusDismissed)
                    .interaction(iced::mouse::Interaction::Idle)
                    .into(),
            );
        }

        // The About panel (#40), in the middle of the window. The layer behind it dims
        // the rest and closes the panel on a click beside it. Like the one for a menu, it
        // hides the pointer from what is below (#388). The panel is not part of the column,
        // so it covers the editor instead of pushing it down.
        if self.core.about_open() {
            in_front.push(
                mouse_area(
                    container(Space::new())
                        .width(Fill)
                        .height(Fill)
                        .style(theme::bar(t.overlay)),
                )
                .on_press(Message::CloseAbout)
                .on_right_press(Message::CloseAbout)
                .interaction(iced::mouse::Interaction::Idle)
                .into(),
            );
            in_front.push(self.about_panel());
        }

        // While a file is dragged over the window, show the "drop to open" overlay on
        // top of everything (#42).
        if self.drag_hover {
            in_front.push(Self::drop_overlay(ui, t));
        }

        let screen = keyboard::Screen {
            document: self.core.active_doc().id,
            find_open: self.core.find.open,
            covered: self.core.about_open(),
        };
        keyboard::keyboard(float(content.into(), in_front), screen)
    }

    /// The bar that asks "close with unsaved changes?" (#31, ADR-0007). Its buttons,
    /// Save, Don't Save and Cancel, send a [`CloseChoice`] with the id of the document.
    /// So the right tab closes, even if the tabs have moved meanwhile.
    fn confirm_bar(&self, id: TabId) -> Element<'_, Message> {
        let ui = self.ui_font();
        let t = self.tokens();
        // Read when the bar is drawn, because "Save As" can change it while the bar is open.
        let title = self.title_of(id);
        let prompt = format!("\u{201c}{title}\u{201d} has unsaved changes.");
        let bar = container(
            row![
                text(prompt).font(ui),
                button(text("Save").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::CloseChoiceMade {
                        id,
                        choice: CloseChoice::Save,
                    }),
                button(text("Don\u{2019}t Save").font(ui))
                    .style(theme::danger(t))
                    .on_press(Message::CloseChoiceMade {
                        id,
                        choice: CloseChoice::Discard,
                    }),
                button(text("Cancel").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::CloseChoiceMade {
                        id,
                        choice: CloseChoice::Cancel,
                    }),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        )
        .padding(10)
        .style(theme::card(t));
        pause((id, title), bar)
    }

    /// The name of tab `id`, or nothing if it is closed.
    fn title_of(&self, id: TabId) -> Cow<'_, str> {
        let doc = self.core.docs.iter().find(|doc| doc.id == id);
        doc.map(|doc| doc.title()).unwrap_or_default()
    }

    /// The bar that asks before quitting with unsaved changes (#69, ADR-0171). It is
    /// like [`Shell::confirm_bar`], but for all documents. Its buttons, Save all,
    /// Discard all and Cancel, send a [`QuitChoice`].
    fn quit_confirm_bar<'a>(&'a self, unsaved: &'a Vec<TabId>) -> Element<'a, Message> {
        let (dirty, counted) = (unsaved.len(), unsaved.clone());
        let ui = self.ui_font();
        let t = self.tokens();
        let noun = if dirty == 1 { "document" } else { "documents" };
        let prompt = format!("{dirty} unsaved {noun}.");
        let bar = container(
            row![
                text(prompt).font(ui),
                button(text("Save all").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::SaveAll)),
                button(text("Discard all").font(ui))
                    .style(theme::danger(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::DiscardAll { counted })),
                button(text("Cancel").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::Cancel)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        )
        .padding(10)
        .style(theme::card(t));
        pause(unsaved, bar)
    }

    /// The bar for a file that is only loaded after a yes. If that loses unsaved edits, it
    /// says so, and the button is red.
    fn load_confirm_bar<'a>(&'a self, pending: &'a PendingLoad) -> Element<'a, Message> {
        let ui = self.ui_font();
        let t = self.tokens();
        let loses_edits = loses_edits(&self.core, &pending.file);
        let is_large = |q: &&Question| matches!(q, Question::Load(p) if p.scan.is_some());
        let waiting = self.questions.iter().skip(1).filter(is_large).count();
        let prompt = load_prompt(pending, loses_edits, waiting);
        let label = if pending.file.tab.is_none() {
            "Open anyway"
        } else {
            "Load anyway"
        };
        let yes = button(text(label).font(ui)).on_press(Message::LoadConfirmed(pending.id));
        let yes = if loses_edits {
            yes.style(theme::danger(t))
        } else {
            yes.style(theme::accent(t))
        };
        let bar = container(
            row![
                // If the text took the width that is left, the answers would be at the right
                // edge and not beside it (#212).
                text(prompt).font(ui),
                row![
                    yes,
                    button(text("Cancel").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::LoadCancelled(pending.id)),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .wrap(),
        )
        .padding(10)
        .style(theme::card(t));
        // What the words depend on.
        let says = (loses_edits, waiting);
        pause((pending.id, says), bar)
    }

    /// The bar for a file that changed on disk (#51, ADR-0043), from the [`DiskStatus`]
    /// of the *active* tab. There are three cases. Without unsaved edits, it offers
    /// Reload and Keep mine. With unsaved edits, Reload would lose them, so it is the
    /// red button, and there is Save As too. If the file was deleted or moved, the text
    /// stays in the editor, and the bar offers Save As and Keep in editor. A change on
    /// disk never throws away edits without asking.
    fn disk_change_bar(&self) -> Element<'_, Message> {
        let doc = self.core.active_doc();
        let ui = self.ui_font();
        let t = self.tokens();
        let id = doc.id;
        let name = doc.title();
        let inner = match doc.disk_status {
            // `view` only calls this while something is announced.
            DiskStatus::InSync | DiskStatus::Kept(_) | DiskStatus::Gone { answered: true, .. } => {
                return row![].into();
            }
            DiskStatus::Gone {
                answered: false, ..
            } => row![
                text(format!(
                    "\u{201c}{name}\u{201d} was deleted or moved on disk. Your text is kept here."
                ))
                .font(ui),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::SaveTabAs(id)),
                button(text("Keep in editor").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::KeepMyChanges(id, doc.disk_status)),
            ],
            // The file and the text have both changed. Reload loses the edits, so it is
            // the red button, and Save As is there to keep both.
            DiskStatus::Modified(_) if doc.dirty() => row![
                text(format!(
                    "\u{201c}{name}\u{201d} changed on disk, and you have unsaved edits."
                ))
                .font(ui),
                button(text("Reload").font(ui))
                    .style(theme::danger(t))
                    .on_press(Message::ReloadChangedFile(id)),
                button(text("Keep mine").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::KeepMyChanges(id, doc.disk_status)),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::SaveTabAs(id)),
            ],
            // No unsaved edits: Reload loses nothing, so it is the main button.
            DiskStatus::Modified(_) => row![
                text(format!("\u{201c}{name}\u{201d} changed on disk.")).font(ui),
                button(text("Reload").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::ReloadChangedFile(id)),
                button(text("Keep mine").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::KeepMyChanges(id, doc.disk_status)),
            ],
        };
        let bar = container(inner.spacing(8).align_y(iced::Alignment::Center))
            .padding(10)
            .style(theme::card(t));
        // What the words depend on.
        let says = (discriminant(&doc.disk_status), doc.dirty());
        pause((id, says), bar)
    }

    /// The bar that asks before a save writes over a file (see [`PendingOverwrite`]) and
    /// says why. Overwrite writes anyway, Save As writes to another file, and Cancel does
    /// not write.
    fn overwrite_confirm_bar<'a>(&'a self, pending: &'a PendingOverwrite) -> Element<'a, Message> {
        let ui = self.ui_font();
        let t = self.tokens();
        let id = pending.id;
        // Read when the bar is drawn, because the file can also change while it is open.
        let doc = self.core.docs.iter().find(|doc| doc.id == id);
        let name = format!("\u{201c}{}\u{201d}", pending.title);
        let prompt = match doc {
            Some(doc) if doc.lossy() && !doc.disk_status.save_asks() => {
                format!("Parts of {name} could not be read. Overwrite it and lose them?")
            }
            Some(doc) if doc.lossy() => format!(
                "{name} changed on disk since you opened it, and parts of it could not be \
                 read. Overwrite it?"
            ),
            _ => format!("{name} changed on disk since you opened it. Overwrite it?"),
        };
        let answer = move |choice| Message::OverwriteChoiceMade { id, choice };
        let bar = container(
            row![
                text(prompt).font(ui),
                button(text("Overwrite").font(ui))
                    .style(theme::danger(t))
                    .on_press(answer(OverwriteChoice::Overwrite)),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::accent(t))
                    .on_press(answer(OverwriteChoice::SaveAs)),
                button(text("Cancel").font(ui))
                    .style(theme::ghost(t))
                    .on_press(answer(OverwriteChoice::Cancel)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .wrap(),
        )
        .padding(10)
        .style(theme::card(t));
        // What the words depend on.
        let says = doc.map(|doc| (doc.lossy(), doc.disk_status.save_asks()));
        pause((id, says), bar)
    }

    /// The overlay that shows while a file is dragged over the window (#42). It dims
    /// the window and says "Drop files to open" in the middle. It takes no input, and
    /// it is gone as soon as the files are dropped or leave the window.
    fn drop_overlay<'a>(font: iced::Font, t: theme::Tokens) -> Element<'a, Message> {
        let card = container(text("Drop files to open").font(font).size(22))
            .padding([16, 28])
            .style(move |_theme: &iced::Theme| container::Style {
                text_color: Some(t.accent_fg),
                background: Some(t.accent.into()),
                border: iced::border::rounded(8),
                ..container::Style::default()
            });
        container(card)
            .center(Fill)
            .width(Fill)
            .height(Fill)
            .style(move |_theme| container::Style {
                background: Some(t.overlay.into()),
                ..container::Style::default()
            })
            .into()
    }

    /// The right-click menu of the editor (#97 item 3, ADR-0161): a card with cut,
    /// copy, paste and select all. `anchor` is where the click was, counted from the
    /// editor's top left corner. Each button does its action and closes the menu.
    fn context_menu_card(&self, ui: iced::Font, anchor: Point) -> Element<'_, Message> {
        let t = self.tokens();
        let item = |label: &'static str, msg: Message| {
            button(text(label).font(ui))
                .style(theme::ghost(t))
                .width(Fill)
                .on_press(msg)
        };
        // In a low window the card gets less room than it needs, and the entries scroll.
        let card = container(scrollable(
            column![
                item("Cut", Message::ContextCut),
                item("Copy", Message::ContextCopy),
                item("Paste", Message::ContextPaste(None)),
                item("Select All", Message::ContextSelectAll),
            ]
            .spacing(2),
        ))
        .padding(4)
        .width(Length::Fixed(160.0))
        .style(theme::card(t));
        lifted(card, anchor - Point::ORIGIN)
    }

    /// The About panel (#40): the name and version of the app, its licence, the licences
    /// of its libraries and the links of the project. The version is
    /// `NOTEPAD_EXTRA_VERSION`, which `build.rs` takes from `[workspace.package]`, so it
    /// needs no network. A link sends
    /// [`Message::OpenLink`]. The core checks the URL, and only then asks the shell to
    /// give it to the system's browser ([`core::io::open_external`]). The app itself
    /// never uses the network.
    ///
    /// This is a panel in the window, not a native dialog (ADR-0007).
    fn about_panel(&self) -> Element<'_, Message> {
        let ui = self.ui_font();
        let t = self.tokens();
        let heading = format!("{APP_NAME} {}", env!("NOTEPAD_EXTRA_VERSION"));
        let card = container(
            column![
                text(heading).font(ui).size(20),
                text(LICENSE).font(ui),
                row![
                    button(text("Homepage").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::OpenLink(HOMEPAGE_URL.to_string())),
                    button(text("License").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::OpenLink(LICENSE_URL.to_string())),
                    button(text("Third-party licenses").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::OpenLicences),
                    button(text("Report an issue").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::OpenLink(ISSUES_URL.to_string())),
                    button(text("Close").font(ui))
                        .style(theme::accent(t))
                        .on_press(Message::CloseAbout),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(8),
        )
        .padding(16)
        .style(theme::card(t));
        // In the middle of the window. `view` puts a layer behind it that dims the rest
        // and closes the panel on a click beside it (#40). `opaque` keeps a click on the
        // panel from getting there (#293).
        container(opaque(card)).center(Fill).into()
    }

    /// The bar for find, replace and go to line, shown while `find.open`. Everything it
    /// shows comes from the core, except the text of the go-to-line field.
    fn find_bar(&self) -> Element<'_, Message> {
        let find = &self.core.find;
        let ui = self.ui_font();
        let t = self.tokens();

        let readout = if let Some(err) = &find.error {
            format!("\u{26a0} {err}")
        } else if find.query.is_empty() {
            String::new()
        } else if find.count == 0 {
            "No matches".to_string()
        } else if find.ordinal > 0 {
            format!("{} / {}", find.ordinal, find.count)
        } else {
            format!("{} matches", find.count)
        };

        let find_row = row![
            text_input("Find", &find.query)
                .id(FindField::Find.id())
                .font(ui)
                .style(theme::input(t))
                .on_input(Message::FindQueryChanged)
                .on_submit(Message::FindNext)
                .width(Length::Fixed(220.0)),
            button(text("Prev").font(ui))
                .style(theme::btn(t))
                .on_press(Message::FindPrev),
            button(text("Next").font(ui))
                .style(theme::btn(t))
                .on_press(Message::FindNext),
            option_button(
                "Aa",
                find.options.case_sensitive,
                FindOption::CaseSensitive,
                ui,
                t,
            ),
            option_button("W", find.options.whole_word, FindOption::WholeWord, ui, t),
            option_button(".*", find.options.regex, FindOption::Regex, ui, t),
            text(readout).font(ui),
            button(text("\u{00d7}").font(ui))
                .style(theme::ghost(t))
                .on_press(Message::CloseFind),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);

        let replace_row = row![
            text_input("Replace with", &find.replacement)
                .id(FindField::Replace.id())
                .font(ui)
                .style(theme::input(t))
                .on_input(Message::ReplaceQueryChanged)
                .on_submit(Message::ReplaceOne)
                .width(Length::Fixed(220.0)),
            button(text("Replace").font(ui))
                .style(theme::btn(t))
                .on_press(Message::ReplaceOne),
            button(text("All").font(ui))
                .style(theme::btn(t))
                .on_press(Message::ReplaceAll),
            text("Go to line:").font(ui),
            text_input("n", &self.goto_input)
                .id(FindField::GoTo.id())
                .font(ui)
                .style(theme::input(t))
                .on_input(Message::GoToInputChanged)
                .on_submit(Message::GoToSubmit)
                .width(Length::Fixed(70.0)),
            button(text("Go").font(ui))
                .style(theme::btn(t))
                .on_press(Message::GoToSubmit),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);

        // The bar is on the right, a few pixels from the edge (#70). It is part of the
        // layout and does not float over the editor (ADR-0165).
        container(
            container(column![find_row, replace_row].spacing(6))
                .padding(10)
                .style(theme::card(t)),
        )
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding([0, 8])
        .into()
    }
}

/// Decide which tabs go on the strip and which into the overflow menu (#70, ADR-0055).
/// Returns their indices as `(strip, menu)`. If all tabs fit into `avail`, all are on
/// the strip. If not, the strip is filled from the left up to `avail - reserve`, where
/// `reserve` is the room for the `▾` button. The `active` tab always gets a place, if
/// need be that of the last one that fitted. Only numbers go in and come out, so tests
/// need no window.
fn split_tabs_for_width(
    widths: &[f32],
    avail: f32,
    reserve: f32,
    active: usize,
) -> (Vec<usize>, Vec<usize>) {
    let n = widths.len();
    let total: f32 = widths.iter().sum();
    if total <= avail {
        return ((0..n).collect(), Vec::new());
    }
    let budget = (avail - reserve).max(0.0);
    let mut used = 0.0;
    let mut visible: Vec<usize> = Vec::new();
    for (i, &w) in widths.iter().enumerate() {
        if used + w <= budget {
            used += w;
            visible.push(i);
        } else {
            break;
        }
    }
    // The active tab has to be visible. If it did not fit, it takes the place of the
    // last one that did.
    if !visible.contains(&active) {
        visible.pop();
        visible.push(active);
    }
    let shown: HashSet<usize> = visible.iter().copied().collect();
    let overflow: Vec<usize> = (0..n).filter(|i| !shown.contains(i)).collect();
    (visible, overflow)
}

/// The button for a search option (#70), in the accent colour while the option is on
/// and plain while it is off.
fn option_button<'a>(
    label: &'a str,
    active: bool,
    option: FindOption,
    font: iced::Font,
    t: theme::Tokens,
) -> iced::widget::Button<'a, Message> {
    button(text(label).font(font))
        .style(theme::toggle(t, active))
        .on_press(Message::ToggleOption(option))
}

// ---- Language picker (#32) ------------------------------------------------

/// The picker entry that gives up the user's own choice, so that the language is
/// detected from the file name again. No syntax has this name.
const AUTO_DETECT_LABEL: &str = "Auto-detect";

/// The name of a group as a heading in the flat list of a picker. Choosing it does
/// nothing (ADR-0168).
fn group_header(name: &str) -> String {
    format!("──  {name}  ──")
}

/// Whether a picker label is a group heading, which does nothing when it is chosen.
/// Headings begin with the `──` from [`group_header`], and no syntax name does.
fn is_group_header(label: &str) -> bool {
    label.starts_with("──")
}

/// The entries of the language picker, built once: "Auto-detect", "Plain Text", then
/// each group of the catalogue as a heading with its languages below it.
fn language_options() -> &'static [String] {
    static OPTS: OnceLock<Vec<String>> = OnceLock::new();
    OPTS.get_or_init(|| {
        let mut opts = vec![
            AUTO_DETECT_LABEL.to_string(),
            notepad_syntax::PLAIN_TEXT.to_string(),
        ];
        for group in notepad_syntax::catalog() {
            opts.push(group_header(group.name));
            opts.extend(group.languages.iter().map(|s| (*s).to_string()));
        }
        opts
    })
}

/// The entries of the two encoding pickers (#50), built once from the core's list, so
/// that the two lists cannot differ. `pick_list` wants its own `String`s.
fn encoding_options() -> &'static [String] {
    static OPTS: OnceLock<Vec<String>> = OnceLock::new();
    OPTS.get_or_init(|| {
        core::encoding::options()
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    })
}

/// The widget ids of the three "label + picker" units on the controls bar, in their
/// order (#169). Tests use them to find where each unit is.
const CONTROLS_UNIT_IDS: [&str; 3] = [
    "controls-editor-font",
    "controls-ui-font",
    "controls-language",
];

/// Move the card of a menu `by` so much, and lift it above the whole window. There it is
/// drawn last and gets the clicks first, also before the layer in [`Shell::view`] that
/// closes it. If it would reach past the right or the bottom edge of the window, it ends
/// where it would have begun (#230).
fn lifted<'a>(card: impl Into<Element<'a, Message>>, by: Vector) -> Element<'a, Message> {
    // Where the card begins, along one side of the window.
    let begin = |at: f32, length: f32, window: f32| {
        if at + length <= window {
            at
        } else {
            (at - length).max(0.0)
        }
    };
    iced::widget::float(card)
        .translate(move |card, window| {
            let by = Vector::new(
                begin(card.x + by.x, card.width, window.width) - card.x,
                begin(card.y + by.y, card.height, window.height) - card.y,
            );
            // iced only lifts what it moves.
            if by == Vector::ZERO {
                Vector::new(1.0, 0.0)
            } else {
                by
            }
        })
        .into()
}

/// Put `over` on top of `under`. `under` keeps its place in the tree of widgets, and with
/// it its state, whether there is something on top or not (ADR-0226).
///
/// To iced a `column` is the same as a `stack`. With nothing on top it must be the
/// `column`: a `stack` asks `under` for the shape of the pointer once more per frame, and
/// with wrapping on, the editor walks all its lines for that (#126).
fn float<'a>(under: Element<'a, Message>, over: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    if over.is_empty() {
        column![under].into()
    } else {
        stack![under].extend(over).into()
    }
}

/// Put the controls of the toolbar into as many rows as `available` makes necessary,
/// each filled from the left (ADR-0056). Each item comes with an *estimate* of its
/// width, a little on the wide side, so that a row ends just before something would be
/// cut off. If everything fits, there is one row.
fn wrap_items<'a>(
    items: Vec<(f32, Element<'a, Message>)>,
    available: f32,
    spacing: f32,
) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    let mut current: Vec<Element<'a, Message>> = Vec::new();
    let mut used = 0.0f32;
    for (w, el) in items {
        let extra = if current.is_empty() { w } else { spacing + w };
        if !current.is_empty() && used + extra > available {
            rows.push(
                Row::with_children(std::mem::take(&mut current))
                    .spacing(spacing)
                    .align_y(iced::Alignment::Center)
                    .into(),
            );
            used = w;
            current.push(el);
        } else {
            used += extra;
            current.push(el);
        }
    }
    if !current.is_empty() {
        rows.push(
            Row::with_children(current)
                .spacing(spacing)
                .align_y(iced::Alignment::Center)
                .into(),
        );
    }
    Column::with_children(rows).spacing(spacing).into()
}

// ---- Line & text operations picker (#54) ----

/// The placeholder of the picker for line and text operations. Every entry is an action
/// and none stays chosen, so the picker looks like a menu and not like a setting.
const TEXT_OPS_PLACEHOLDER: &str = "Text ops…";

/// The entries of that picker: group headings, as in the language picker
/// ([`group_header`]), and the labels that [`textop_from_label`] knows. Built once,
/// because `pick_list` wants its own `String`s.
fn textop_options() -> &'static [String] {
    static OPTS: OnceLock<Vec<String>> = OnceLock::new();
    OPTS.get_or_init(|| {
        [
            &group_header("Sort") as &str,
            "Sort Lines A→Z",
            "Sort Lines Z→A",
            "Sort Lines A→Z (ignore case)",
            "Sort Lines Z→A (ignore case)",
            &group_header("Lines"),
            "Reverse Lines",
            "Remove Duplicate Lines",
            "Remove Blank Lines",
            &group_header("Case"),
            "UPPERCASE",
            "lowercase",
            "Title Case",
            "tOGGLE cASE",
            &group_header("Whitespace"),
            "Trim Trailing Whitespace",
            "Tabs → Spaces",
            "Spaces → Tabs",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    })
}

/// The length of the longest [`textop_options`] label, in characters. The `pick_list`
/// is as wide as that label. Counted once (ADR-0162).
fn textop_widest_label() -> usize {
    static WIDEST: OnceLock<usize> = OnceLock::new();
    *WIDEST.get_or_init(|| {
        textop_options()
            .iter()
            .map(|s| s.chars().count())
            .max()
            .unwrap_or(0)
    })
}

/// The [`core::TextOp`] for a label of that picker. A group heading or an unknown label
/// gives `None` and so does nothing. A new label has to be added here and in
/// [`textop_options`].
fn textop_from_label(label: &str) -> Option<core::TextOp> {
    use core::TextOp::*;
    let width = core::textops::DEFAULT_TAB_WIDTH;
    Some(match label {
        "Sort Lines A→Z" => SortLines {
            descending: false,
            case_insensitive: false,
        },
        "Sort Lines Z→A" => SortLines {
            descending: true,
            case_insensitive: false,
        },
        "Sort Lines A→Z (ignore case)" => SortLines {
            descending: false,
            case_insensitive: true,
        },
        "Sort Lines Z→A (ignore case)" => SortLines {
            descending: true,
            case_insensitive: true,
        },
        "Reverse Lines" => ReverseLines,
        "Remove Duplicate Lines" => RemoveDuplicateLines,
        "Remove Blank Lines" => RemoveBlankLines,
        "UPPERCASE" => Uppercase,
        "lowercase" => Lowercase,
        "Title Case" => TitleCase,
        "tOGGLE cASE" => ToggleCase,
        "Trim Trailing Whitespace" => TrimTrailingWhitespace,
        "Tabs → Spaces" => TabsToSpaces { width },
        "Spaces → Tabs" => SpacesToTabs { width },
        _ => return None,
    })
}

/// The colours of the interface for `mode` (#70). [`Shell::tokens`] and [`app_theme`]
/// both take them from here, so they cannot disagree about which theme is on.
fn tokens_for(mode: core::ThemeMode) -> theme::Tokens {
    match mode {
        core::ThemeMode::Light => theme::LIGHT,
        core::ThemeMode::Dark => theme::DARK,
    }
}

/// The `iced::Theme` for `mode` (#36, #70), built **once** per mode. Callers get a
/// clone of its `Arc` (#126, ADR-0162). iced asks the app for its theme on every frame,
/// and `iced::Theme::custom` mixes dozens of colours, for every state of every widget
/// (`palette::Extended::generate`).
fn app_theme(mode: core::ThemeMode) -> iced::Theme {
    static LIGHT: OnceLock<iced::Theme> = OnceLock::new();
    static DARK: OnceLock<iced::Theme> = OnceLock::new();
    let cell = match mode {
        core::ThemeMode::Light => &LIGHT,
        core::ThemeMode::Dark => &DARK,
    };
    cell.get_or_init(|| {
        let t = tokens_for(mode);
        iced::Theme::custom(
            APP_NAME.to_owned(),
            iced::theme::Palette {
                background: t.app_bg,
                text: t.text,
                primary: t.accent,
                success: t.accent,
                // We have no colour of our own for a warning, so this is the red for
                // danger. Nothing in the interface uses `warning`.
                warning: t.danger,
                danger: t.danger,
            },
        )
    })
    .clone()
}

/// The display name in the About panel (#40) and of the two iced themes.
const APP_NAME: &str = "Notepad Extra";
/// The licence of the project, shown in the About panel. The crate metadata and the
/// packaging `metainfo.xml` name the same one.
const LICENSE: &str = "GPL-3.0-or-later";
/// The project homepage, opened from the About panel (#40).
const HOMEPAGE_URL: &str = "https://github.com/PierreFouquet/notepad-extra";
/// The project issue tracker, opened from the About panel (#40).
const ISSUES_URL: &str = "https://github.com/PierreFouquet/notepad-extra/issues";
/// The full text of the licence (the `LICENSE` file of the repository), opened from the
/// About panel (#40).
const LICENSE_URL: &str = "https://github.com/PierreFouquet/notepad-extra/blob/main/LICENSE";

/// The window title for a document: "• " if it is `dirty`, then its `title` (the file
/// name or `Untitled`), then the name of the app. The first title ([`window_title`])
/// and every later one ([`Effect::SetTitle`]) are made here, so that none lacks the
/// marker or the app's name (#93).
fn format_title(title: &str, dirty: bool) -> String {
    let dot = if dirty { "\u{2022} " } else { "" };
    format!("{dot}{title} — Notepad Extra")
}

/// The first window title, for the active document. Later ones come with
/// [`Effect::SetTitle`].
fn window_title(core: &core::State) -> String {
    let doc = core.active_doc();
    format_title(&doc.title(), doc.dirty())
}

async fn pick_open() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .pick_file()
        .await
        .map(|h| h.path().to_path_buf())
}

async fn pick_save() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .save_file()
        .await
        .map(|h| h.path().to_path_buf())
}

/// Look at the file at `path` now, as if the watch had reported it. It happens in the
/// background, because a drive that no longer answers can take a minute (#424).
fn look_at_file(path: Option<PathBuf>) -> Task<Message> {
    let look = on_own_thread(move || watch::look_at(Vec::from_iter(path)));
    Task::perform(look, |looks| Message::DiskEvent {
        looks: looks.unwrap_or_default(),
        may_be_others: false,
    })
}

/// Write the text of document `id` to `path`, with the line ending `eol` and in `encoding`
/// (#50). Returns the [`Message::Saved`] for it, with the text and the encoding as they
/// came in, and with the fingerprint of what is in the file now (#51). The watcher will
/// also report our own write, and with this the app sees that nothing new is there
/// (ADR-0044).
///
/// If the encoding does not have one of the characters, nothing is written, and the file
/// stays as it is (#103, ADR-0036). Nor if the file there is not `expected` (ADR-0271).
fn write_document(
    id: TabId,
    path: PathBuf,
    content: String,
    eol: core::EndOfLine,
    encoding: core::FileEncoding,
    expected: Option<core::Expected>,
) -> Message {
    let write = || {
        let bytes = core::encoding::encode_for_save(&eol.join(&content), encoding)?;
        core::io::write_file_bytes(&path, &bytes, expected)?;
        Ok(watch::fingerprint(&path, &bytes))
    };
    Message::Saved {
        result: write(),
        id,
        path,
        content,
        encoding,
    }
}

/// Write the settings to their file in the background (#38). They go to a temporary
/// file first, which then takes the place of the real one. So a crash cannot leave half
/// a file, which would reset all settings (#96, ADR-0052).
///
/// [`Message::PreferencesSaved`] always has to come, even if there is no folder
/// for settings or the write has failed (ADR-0051). Without it, no other write would
/// ever start. Only [`Shell::queue_prefs_write`] calls this, so only one write runs at
/// a time.
fn prefs_write_task(path: Option<PathBuf>, prefs: core::Preferences) -> Task<Message> {
    match path {
        Some(path) => Task::perform(
            async move { core::io::write_file_atomic(&path, &prefs.to_json()) },
            |_| Message::PreferencesSaved,
        ),
        None => Task::perform(async {}, |_| Message::PreferencesSaved),
    }
}

/// Whether a command-line argument is a file to open. Launchers add arguments that are
/// not (ADR-0163): an empty one, or one that begins with `-`, such as the
/// `-psn_0_NNNNN` that macOS gives to an `.app` started from the Finder. A file whose
/// name really begins with `-` can be opened as `./-name`.
fn arg_names_a_file(arg: &Path) -> bool {
    let arg = arg.as_os_str().to_string_lossy();
    !arg.is_empty() && !arg.starts_with('-')
}

/// Read the saved settings (#38), or use the defaults on *any* failure: no folder for
/// settings, no file, a file that cannot be read, or broken JSON. So bad settings can
/// never keep the app from starting.
fn load_preferences() -> core::Preferences {
    match config_path() {
        Some(path) => load_preferences_from(&path),
        None => core::Preferences::default(),
    }
}

/// The settings in the file at `path`, or the defaults if it cannot be read. Broken
/// *contents* are dealt with in [`core::Preferences::from_json`]. This is separate from
/// [`load_preferences`] so that a test can save and load a temporary file and never
/// touches the real settings.
fn load_preferences_from(path: &Path) -> core::Preferences {
    let Ok(text) = core::io::read_file(path) else {
        return core::Preferences::default();
    };
    let mut prefs = core::Preferences::from_json(&text);
    // Version 0.6.1 and older offered this font. In it no label can be read (#280).
    for font in [&mut prefs.editor_font, &mut prefs.ui_font] {
        if font == fonts::SYMBOL_FAMILY {
            *font = fonts::BUNDLED_FAMILY.to_string();
        }
    }
    prefs
}

/// The file with the settings: `notepad-extra/preferences.json` in the user's folder
/// for settings, which is found through the environment (ADR-0169). `None` if there is
/// no such folder. Then the app works, but the settings are not saved.
/// `write_file_atomic` creates missing folders.
fn config_path() -> Option<PathBuf> {
    let mut dir = config_dir()?;
    dir.push("notepad-extra");
    dir.push("preferences.json");
    Some(dir)
}

/// The system's folder for the settings of the user.
///
/// * **Windows:** `%APPDATA%`.
/// * **macOS:** `$HOME/Library/Application Support`.
/// * **Linux and others:** `$XDG_CONFIG_HOME` if it is an absolute path, as the XDG
///   spec demands, else `$HOME/.config`.
#[cfg(target_os = "windows")]
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn config_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library").join("Application Support"))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn config_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let path = PathBuf::from(xdg);
        // The XDG spec says a relative $XDG_CONFIG_HOME must be ignored.
        if path.is_absolute() {
            return Some(path);
        }
    }
    home_dir().map(|h| h.join(".config"))
}

/// The user's home folder from `$HOME`, or `None` if it is unset or empty. Windows does
/// not need this, because it has `%APPDATA%`.
#[cfg(not(target_os = "windows"))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    //! Tests of the shell without a window or a GPU: they send messages and check the
    //! state.
    use super::*;

    impl Shell {
        /// The tab that the window asks about closing.
        pub(crate) fn asks_to_close(&self) -> Option<TabId> {
            match self.questions.front()? {
                Question::Close(id) => Some(*id),
                _ => None,
            }
        }

        /// The documents that the question about quitting counts, if the window asks it.
        pub(crate) fn asks_to_quit(&self) -> Option<Vec<TabId>> {
            match self.questions.front()? {
                Question::Quit(unsaved) => Some(unsaved.clone()),
                _ => None,
            }
        }

        /// The document whose file the window asks to overwrite.
        pub(crate) fn asks_to_overwrite(&self) -> Option<TabId> {
            match self.questions.front()? {
                Question::Overwrite(save) => Some(save.id),
                _ => None,
            }
        }

        /// The files that wait to be loaded, in their order.
        pub(crate) fn asks_to_load(&self) -> Vec<&PendingLoad> {
            let loads = self.questions.iter().filter_map(|question| match question {
                Question::Load(load) => Some(load),
                _ => None,
            });
            loads.collect()
        }
    }

    /// What the app gets when the file at `path` has been read to open it.
    pub(super) fn file_read(
        path: impl Into<PathBuf>,
        result: Result<(DiskMeta, Vec<u8>), String>,
    ) -> Message {
        let file = FileToRead::opening(path);
        Message::FileRead { file, result }
    }

    /// The same when the file of the open tab `id` has been read again.
    pub(super) fn file_read_again(
        id: TabId,
        path: impl Into<PathBuf>,
        decode: core::Decode,
        result: Result<(DiskMeta, Vec<u8>), String>,
    ) -> Message {
        let file = FileToRead {
            tab: Some(id),
            decode,
            ..FileToRead::opening(path)
        };
        Message::FileRead { file, result }
    }

    /// Opens a file with this content in a tab, with the `FileRead` that the app would
    /// send. The tab then has a fingerprint to compare a change on disk with, with the time
    /// of the file at `path`, if there is one.
    fn open_file(shell: &mut Shell, path: &str, content: &str) -> TabId {
        let bytes = content.as_bytes().to_vec();
        let disk = watch::fingerprint(Path::new(path), &bytes);
        let _ = shell.update(file_read(path, Ok((disk, bytes))));
        shell.core.active_doc().id
    }

    /// What the app gets when the write of `content` to `path` for document `id` is done,
    /// as UTF-8. `result` is the fingerprint of the file after it, or why it was not
    /// written.
    fn file_saved(
        id: TabId,
        path: impl Into<PathBuf>,
        content: impl Into<String>,
        result: Result<DiskMeta, NotSaved>,
    ) -> Message {
        Message::Saved {
            id,
            path: path.into(),
            content: content.into(),
            encoding: core::FileEncoding::default(),
            result,
        }
    }

    /// Document `id` is saved to `path`, and nothing is edited in the meantime. `disk` is
    /// the fingerprint of the file after that.
    fn saved(shell: &mut Shell, id: TabId, path: &str, disk: DiskMeta) {
        let path = PathBuf::from(path);
        let _ = shell.update(Message::SavePicked {
            id,
            path: Some(path.clone()),
        });
        let doc = shell.core.docs.iter().find(|d| d.id == id);
        let doc = doc.expect("an open document");
        let (content, encoding) = (doc.content().to_string(), doc.encoding);
        let _ = shell.update(Message::Saved {
            id,
            path,
            content,
            encoding,
            result: Ok(disk),
        });
    }

    /// What a click on the `×` of the tab at `index` sends.
    pub(super) fn close_tab(shell: &Shell, index: usize) -> Message {
        Message::TabClosed(shell.core.docs[index].id)
    }

    /// Do the work that `task` has in the background, such as writing a file, and return
    /// the messages about its results.
    fn finish(task: Task<Message>) -> Vec<Message> {
        results(task).collect()
    }

    /// The same, but each message comes as soon as it is there.
    fn results(task: Task<Message>) -> impl Iterator<Item = Message> {
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task::into_stream};
        into_stream(task)
            .into_iter()
            .flat_map(block_on_stream)
            .filter_map(|action| match action {
                Action::Output(message) => Some(message),
                _ => None,
            })
    }

    /// Hands `message` to the shell and does everything that follows from it, as iced
    /// would: tasks are run, and what they send back goes to the shell too. Returns
    /// whether the app has ended. Like iced, it does nothing more after that.
    ///
    /// The files are really read and written. Do not use this for a message that opens
    /// a file picker or a browser, or that saves the settings of the user.
    pub(super) fn update_and_finish(shell: &mut Shell, message: Message) -> bool {
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task, window};
        let Some(actions) = task::into_stream(shell.update(message)) else {
            return false;
        };
        for action in block_on_stream(actions) {
            match action {
                Action::Output(message) => {
                    if update_and_finish(shell, message) {
                        return true;
                    }
                }
                Action::Window(window::Action::GetLatest(answer)) => {
                    let _ = answer.send(Some(iced::window::Id::unique()));
                }
                Action::Window(window::Action::Close(_)) | Action::Exit => return true,
                _ => {}
            }
        }
        false
    }

    /// What the app gets when it reads a file with these `bytes`. The time of the file is
    /// missing.
    pub(crate) fn read_as(bytes: impl Into<Vec<u8>>) -> Result<(DiskMeta, Vec<u8>), String> {
        let bytes = bytes.into();
        Ok((watch::fingerprint(Path::new(""), &bytes), bytes))
    }

    /// The file is not there.
    pub(crate) const GONE: Look = Err(ErrorKind::NotFound);

    /// A click on `Keep mine` or `Keep in editor` in the bar for the active tab.
    pub(crate) fn keep(shell: &Shell) -> Message {
        let doc = shell.core.active_doc();
        Message::KeepMyChanges(doc.id, doc.disk_status)
    }

    /// The watcher reports `path`, and has looked at it.
    pub(super) fn watched(path: &Path) -> Message {
        Message::DiskEvent {
            looks: watch::look_at(vec![path.to_path_buf()]),
            may_be_others: false,
        }
    }

    /// An editor with `text`, for a test that does not start the app.
    pub(crate) fn content_of(text: &str) -> text_editor::Content {
        fonts::load_bundled();
        text_editor::Content::with_text(text)
    }

    /// Run the test `name` again in a process of its own, where the folders of the user are
    /// temporary ones, and check that it passes. `true` means: this is that process.
    pub(crate) fn alone(name: &str) -> bool {
        use crate::failure::tests::{IN_CHILD, run_in_child};
        if std::env::var_os(IN_CHILD).is_some() {
            return true;
        }
        let home = tempfile::tempdir().unwrap();
        run_in_child(name, |child| {
            child.envs(["HOME", "XDG_CONFIG_HOME", "APPDATA"].map(|v| (v, home.path())));
        });
        false
    }

    /// What `task` does with the clipboard first, without doing it.
    fn clipboard_action(task: Task<Message>) -> Option<iced_test::runtime::clipboard::Action> {
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task::into_stream};
        block_on_stream(into_stream(task)?).find_map(|action| match action {
            Action::Clipboard(action) => Some(action),
            _ => None,
        })
    }

    fn paste(s: &str) -> text_editor::Action {
        text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(s.to_string())))
    }

    /// A paste after which the text holds exactly `s`, even if a `\r` stands right before
    /// a `\n` in it. Pasted as it is, such a pair would become a single `\n` (#215).
    fn paste_exactly(s: &str) -> text_editor::Action {
        paste(&core::EndOfLine::Crlf.join(s))
    }

    #[test]
    fn window_icon_decodes_from_the_embedded_png() {
        // The built-in `icons/icon.png` has to decode to an RGBA icon (#66). Otherwise
        // the window would show the system's generic one.
        let icon = window_icon();
        assert!(icon.is_some(), "embedded icon.png should decode to an Icon");
    }

    #[test]
    fn starts_with_one_untitled_tab() {
        let (shell, _) = Shell::new();
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        // The first title is complete: the name and the app's name, and no marker
        // (#93).
        assert_eq!(shell.title, "Untitled — Notepad Extra");
        assert_eq!(shell.active_editor().text().trim_end(), "");
    }

    #[test]
    fn boot_with_no_files_keeps_the_single_untitled_tab() {
        // Without files on the command line, there is just the blank tab (#92). Such a start
        // has nothing to do in the background. Above all it does not write the settings
        // that it has just read.
        let (shell, task) = Shell::boot_with(core::Preferences::default(), Vec::new());
        assert_eq!(task.units(), 0, "the start does some work");
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
    }

    #[test]
    fn boot_opens_cli_files_one_tab_each_and_focuses_the_last() {
        // `notepad-extra a.txt b.rs` opens both files, in this order, and the last one
        // is active (#92). The `%F` in the `.desktop` entry and the `FILE…` in the man
        // page promise that.
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.rs");
        std::fs::write(&a, "alpha").unwrap();
        std::fs::write(&b, "fn beta() {}").unwrap();

        let (shell, _) = Shell::boot_with(core::Preferences::default(), vec![a.clone(), b.clone()]);
        // The first file goes into the blank tab, so two files mean exactly two tabs.
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.core.docs[0].path.as_deref(), Some(a.as_path()));
        assert_eq!(shell.core.docs[1].path.as_deref(), Some(b.as_path()));
        assert_eq!(shell.core.active_doc().path.as_deref(), Some(b.as_path()));
        assert_eq!(shell.core.active_doc().content(), "fn beta() {}");
        // The editor shows the active file, and nothing counts as changed.
        assert_eq!(shell.active_editor().text().trim_end(), "fn beta() {}");
        assert!(shell.core.docs.iter().all(|d| !d.dirty()));
        assert!(shell.title.contains("b.rs"), "title: {}", shell.title);
    }

    #[test]
    fn boot_opens_a_file_that_is_named_twice_once() {
        // The picker and a drop give the whole path, so the tab has to have it too, or a
        // file named on the command line would get a second tab later (#209).
        let whole = std::path::absolute("Cargo.toml").expect("a working folder");
        let names = ["Cargo.toml", "build.rs", "./Cargo.toml"].map(PathBuf::from);
        let (mut shell, _) = Shell::boot_with(core::Preferences::default(), names.to_vec());
        assert_eq!(shell.core.docs.len(), 2, "one tab per file");
        assert_eq!(shell.core.active, 0, "the last file named is active");
        let _ = shell.update(Message::TabSelected(1));
        drop_file(&mut shell, &whole);
        assert_eq!(shell.core.docs.len(), 2, "it is the file named first");
        let path = &shell.core.active_doc().path;
        assert_eq!(path.as_ref(), Some(&whole), "the tab has the whole path");
    }

    #[test]
    fn boot_skips_unreadable_cli_paths_and_surfaces_the_error() {
        // A path that cannot be read (a missing file, a folder) opens no tab, as with
        // drag and drop (#42). The good files still open (#92).
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good.md");
        std::fs::write(&good, "# ok").unwrap();
        let missing = dir.path().join("no-such-file.txt");

        let (shell, _) = Shell::boot_with(
            core::Preferences::default(),
            vec![good.clone(), missing, dir.path().to_path_buf()],
        );
        assert_eq!(shell.core.docs.len(), 1, "only the readable file opened");
        assert_eq!(
            shell.core.active_doc().path.as_deref(),
            Some(good.as_path())
        );
        assert_eq!(shell.core.active_doc().content(), "# ok");
        assert!(
            shell.error.is_some(),
            "the failed read is surfaced in the status bar"
        );
    }

    #[test]
    fn boot_with_only_bad_paths_still_starts_usable() {
        // If nothing on the command line can be read, the app must not panic or be left
        // without a tab (#92). It starts with the blank tab and shows the error.
        let (shell, _) = Shell::boot_with(
            core::Preferences::default(),
            vec![PathBuf::from("/definitely/not/here.txt")],
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(shell.error.is_some());
    }

    #[test]
    fn arg_names_a_file_skips_launcher_tokens() {
        // Real paths can be opened. So can a file whose name begins with `-`, if it is
        // written as `./-name`, and a Windows path.
        assert!(arg_names_a_file(Path::new("/home/u/notes.txt")));
        assert!(arg_names_a_file(Path::new("relative.md")));
        assert!(arg_names_a_file(Path::new("./-dash-but-explicit.txt")));
        assert!(arg_names_a_file(Path::new(r"C:\Users\u\notes.txt")));
        // What launchers add cannot: the process number that the macOS Finder passes, a
        // bare switch, and an empty argument.
        assert!(!arg_names_a_file(Path::new("-psn_0_123456")));
        assert!(!arg_names_a_file(Path::new("-x")));
        assert!(!arg_names_a_file(Path::new("")));
    }

    #[test]
    fn boot_ignores_launcher_injected_args() {
        // Regression: on the first start the banner said "Failed to read file … (os
        // error 2)", because `-psn_…` from the Finder was taken for a missing file. Any
        // switch and any empty argument has to be ignored, so the app starts just as it
        // does without arguments.
        let (shell, _) = Shell::boot_with(
            core::Preferences::default(),
            vec![PathBuf::from("-psn_0_98765"), PathBuf::from("")],
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(
            shell.error.is_none(),
            "launcher tokens must not raise an error banner, got: {:?}",
            shell.error
        );
    }

    #[test]
    fn title_keeps_dirty_marker_and_app_name_across_updates() {
        // The `•` and the "— Notepad Extra" have to be there after a `SetTitle` too,
        // not only in the first title (#93).
        let (mut shell, _) = Shell::new();

        // An edit makes the document dirty: the marker appears, and the app's name
        // stays.
        let _ = shell.update(Message::Edit(paste("code")));
        assert!(
            shell.title.starts_with("\u{2022} "),
            "dirty marker: {}",
            shell.title
        );
        assert!(
            shell.title.contains("Notepad Extra"),
            "app name: {}",
            shell.title
        );

        // A save takes the marker away. The app's name stays, and now the file name is
        // there too.
        let id = shell.core.active_doc().id;
        saved(&mut shell, id, "/tmp/new.py", changed_meta());
        assert_eq!(shell.title, "new.py — Notepad Extra");

        // Another edit brings the marker back, and undoing it takes the marker away
        // again, because that is the saved text. So the title follows `dirty()` both
        // ways.
        let _ = shell.update(Message::Edit(paste("!")));
        assert!(shell.title.starts_with("\u{2022} "));
        let _ = shell.update(Message::Undo);
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.title, "new.py — Notepad Extra");

        // It always names the active tab.
        let _ = shell.update(Message::NewTab);
        assert_eq!(shell.title, "Untitled — Notepad Extra");
        let _ = shell.update(Message::TabSelected(0));
        assert_eq!(shell.title, "new.py — Notepad Extra");
    }

    #[test]
    fn reverting_a_new_doc_to_empty_clears_the_dirty_dot() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("hello")));
        assert!(shell.core.active_doc().dirty());
        assert!(
            shell.title.starts_with("\u{2022} "),
            "dot appears: {}",
            shell.title
        );
        // Select everything and delete it: the text is empty again, as it was at the
        // start.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(
            text_editor::Edit::Backspace,
        )));
        assert_eq!(shell.active_editor().text().trim_end(), "");
        assert!(
            !shell.core.active_doc().dirty(),
            "empty again == saved baseline"
        );
        assert!(
            !shell.title.starts_with('\u{2022}'),
            "dot cleared: {}",
            shell.title
        );
    }

    #[test]
    fn reverting_a_saved_doc_to_its_baseline_clears_the_dirty_dot() {
        let (mut shell, _) = Shell::new();
        // Load a saved file "hello" (no trailing newline), like opening from disk.
        let _ = shell.update(file_read("/tmp/greeting.txt", read_as("hello")));
        assert!(!shell.core.active_doc().dirty(), "freshly loaded == clean");
        // Append "goodbye" then delete it again, ending back at "hello".
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentEnd,
        )));
        let _ = shell.update(Message::Edit(paste("goodbye")));
        assert!(shell.core.active_doc().dirty());
        for _ in 0.."goodbye".len() {
            let _ = shell.update(Message::Edit(text_editor::Action::Edit(
                text_editor::Edit::Backspace,
            )));
        }
        assert_eq!(shell.active_editor().text().trim_end(), "hello");
        assert!(
            !shell.core.active_doc().dirty(),
            "back at the saved baseline, content={:?}",
            shell.core.active_doc().content(),
        );
        assert!(
            !shell.title.starts_with('\u{2022}'),
            "dot cleared: {}",
            shell.title
        );
    }

    #[test]
    fn concurrent_pref_writes_coalesce_to_the_latest_snapshot() {
        // While the settings are being written, more changes must not start more
        // writes. Only the newest are kept, and they are written when the running write
        // is done (#96, ADR-0052).
        //
        // The writes are really done, so the user's own settings must not be in reach.
        if !alone("tests::concurrent_pref_writes_coalesce_to_the_latest_snapshot") {
            return;
        }
        let (mut shell, _) = Shell::new();
        let a = core::Preferences {
            font_size: 14,
            ..Default::default()
        };
        let b = core::Preferences {
            font_size: 16,
            ..Default::default()
        };
        let c = core::Preferences {
            font_size: 18,
            ..Default::default()
        };

        // The first change: nothing is being written, so this one is.
        let first = shell.run_effect(Effect::SavePreferences(a.clone()), false);
        assert!(shell.prefs_writing);
        assert!(shell.pending_prefs.is_none());

        // Two more while that runs. They start no write, and only the *latest* is kept.
        for prefs in [b, c.clone()] {
            let write = shell.run_effect(Effect::SavePreferences(prefs), false);
            assert_eq!(write.units(), 0, "a second write at the same time");
        }
        assert_eq!(shell.pending_prefs.as_ref(), Some(&c));

        // The write is done, and the next start would read it. Now the one that was kept
        // is written, and nothing waits any more.
        assert!(matches!(finish(first)[..], [Message::PreferencesSaved]));
        assert_eq!(load_preferences(), a);
        let second = shell.update(Message::PreferencesSaved);
        assert!(matches!(finish(second)[..], [Message::PreferencesSaved]));
        assert_eq!(load_preferences(), c, "not the newest settings");
        assert!(shell.prefs_writing);
        assert!(shell.pending_prefs.is_none());

        // That write is done as well, and nothing waits, so nothing is written any
        // more.
        let _ = shell.update(Message::PreferencesSaved);
        assert!(!shell.prefs_writing);
        assert!(shell.pending_prefs.is_none());
    }

    #[test]
    fn new_tab_adds_and_focuses_a_blank_buffer() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::NewTab);
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.core.active, 1);
        assert_eq!(shell.active_editor().text().trim_end(), "");
    }

    // ---- Tab-strip overflow (#70) ----

    #[test]
    fn tab_overflow_splits_inline_vs_dropdown_and_keeps_active_visible() {
        // Five tabs of 100px each in a strip of 250px. The `▾` button takes 40px, which
        // leaves 210px, so two tabs fit.
        let widths = [100.0_f32; 5];

        // The active tab is one of those that fit: two are on the strip, three in the
        // menu.
        let (visible, overflow) = split_tabs_for_width(&widths, 250.0, 40.0, 0);
        assert_eq!(visible, vec![0, 1], "two 100px tabs fit the 210px budget");
        assert_eq!(
            overflow,
            vec![2, 3, 4],
            "the rest collapse into the dropdown"
        );

        // The active tab does not fit. It has to take the place of the last one that
        // did (1). Otherwise nobody could see which tab is active.
        let (visible, overflow) = split_tabs_for_width(&widths, 250.0, 40.0, 4);
        assert!(visible.contains(&4), "the active tab is always kept inline");
        assert_eq!(visible, vec![0, 4]);
        assert_eq!(overflow, vec![1, 2, 3]);

        // All tabs fit: all are on the strip and none in the menu.
        let (visible, overflow) = split_tabs_for_width(&widths, 10_000.0, 40.0, 3);
        assert_eq!(visible, vec![0, 1, 2, 3, 4]);
        assert!(overflow.is_empty(), "no dropdown when the tabs all fit");
    }

    #[test]
    fn tab_names_borrow_clean_titles_and_allocate_only_the_dirty_marker() {
        // `tab_split` runs once per frame (#126). The name of a tab without unsaved
        // changes has to be the document's own title, borrowed. Only a name with the
        // "•", or one that is not UTF-8, may be a new string. The `Cow` variant tells
        // which it is.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/clean.txt", "clean");
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("x")));
        let split = shell.tab_split();
        assert_eq!(split.names.len(), 2);
        assert!(
            matches!(split.names[0], Cow::Borrowed("clean.txt")),
            "a clean tab borrows its title: {:?}",
            split.names[0]
        );
        assert!(
            matches!(&split.names[1], Cow::Owned(name) if name == "Untitled \u{2022}"),
            "a dirty tab owns its marked name: {:?}",
            split.names[1]
        );
        // Both fit into the default width: both are on the strip and none is in the
        // menu.
        assert_eq!(split.visible, vec![0, 1]);
        assert!(split.overflow.is_empty());
    }

    #[test]
    fn the_widest_textop_label_matches_the_options() {
        // The toolbar works out the width of the text-ops picker from this number,
        // which is only counted once (#126). It has to be the length of the picker's
        // longest option.
        let expected = textop_options()
            .iter()
            .map(|s| s.chars().count())
            .max()
            .expect("the picker has options");
        assert_eq!(textop_widest_label(), expected);
        assert_eq!(
            textop_widest_label(),
            "Sort Lines A\u{2192}Z (ignore case)".chars().count(),
            "the widest entry today"
        );
    }

    #[test]
    fn typing_marks_the_document_dirty() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.active_doc().dirty());
        let _ = shell.update(Message::Edit(paste("hello")));
        assert!(shell.core.active_doc().dirty());
        assert_eq!(shell.core.active_doc().content().trim_end(), "hello");
    }

    #[test]
    fn cursor_move_does_not_dirty() {
        let (mut shell, _) = Shell::new();
        let move_action = text_editor::Action::Move(text_editor::Motion::Right);
        let _ = shell.update(Message::Edit(move_action));
        assert!(!shell.core.active_doc().dirty());
    }

    #[test]
    fn file_read_loads_content_into_the_active_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/hello.rs", read_as("fn main() {}\n")));
        assert_eq!(shell.core.active_doc().title(), "hello.rs");
        assert_eq!(shell.core.active_doc().language(), "Rust");
        assert_eq!(shell.active_editor().text().trim_end(), "fn main() {}");
        assert!(shell.error.is_none());
    }

    #[test]
    fn a_file_mixing_a_paragraph_separator_with_rtl_text_opens_and_renders() {
        // A line with left-to-right text, U+2029 PARAGRAPH SEPARATOR and then Hebrew
        // used to panic cosmic-text inside `Shell::update`, when the tab's editor
        // buffer was built. The same characters in a file *name* made the tab strip
        // panic at the first `view`. Both have to open and draw now, and the editor has
        // to hold exactly the core's text (#149).
        let (mut shell, _) = Shell::new();
        let text = "abc\u{2029}\u{5e9}\u{5dc}\u{5d5}\u{5dd}\nnext line\n";
        let _ = shell.update(file_read(
            "/tmp/abc\u{2029}\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt",
            read_as(text),
        ));
        assert!(shell.error.is_none());
        assert_eq!(shell.core.active_doc().content(), text);
        assert_eq!(shell.active_editor().text(), text);
        let _ui = iced_test::simulator(shell.view());
    }

    #[test]
    fn a_failed_read_surfaces_an_error_without_touching_docs() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/nope", Err("boom".to_string())));
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert_eq!(shell.error.as_deref(), Some("boom"));
    }

    #[test]
    fn a_real_edit_clears_the_error_banner_but_a_cursor_move_does_not() {
        // The error banner covers the status bar. The next *real* edit closes it, so
        // that Ln/Col and the rest are back. Only moving the caret leaves it open (#97
        // item 7).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/nope", Err("boom".to_string())));
        assert_eq!(shell.error.as_deref(), Some("boom"));

        // Moving the caret is no edit, so the banner has to stay.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Right,
        )));
        assert_eq!(
            shell.error.as_deref(),
            Some("boom"),
            "a non-edit action must not clear the banner"
        );

        // After a real edit the banner has to be gone.
        let _ = shell.update(Message::Edit(paste("typed")));
        assert!(shell.error.is_none(), "an edit clears the banner");
    }

    #[test]
    fn dismissing_the_error_restores_the_status_row_without_touching_the_doc() {
        // The `×` closes the banner at once (#97 item 7), and leaves the text alone.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        let _ = shell.update(file_read("/tmp/nope", Err("boom".to_string())));
        assert_eq!(shell.error.as_deref(), Some("boom"));

        let _ = shell.update(Message::DismissError);
        assert!(shell.error.is_none(), "dismiss clears the banner");
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
    }

    // ---- Editor context menu (#97 item 3) ----
    // Opening the menu with a real mouse is not tested (ADR-0161). What its messages do
    // is tested here: the edits in the buffer, and whether the menu is open. Reading
    // and writing the clipboard are `Task`s, which never run in these tests, so no real
    // clipboard is touched.

    #[test]
    fn right_click_opens_the_menu_and_every_action_closes_it() {
        // A right-click opens the menu. Every action closes it, and so does a click
        // somewhere else.
        let (mut shell, _) = Shell::new();
        assert!(shell.context_menu.is_none(), "the menu starts hidden");
        for action in [
            Message::MenusDismissed,
            Message::ContextCopy,
            Message::ContextCut,
            Message::ContextPaste(None),
            Message::ContextSelectAll,
        ] {
            let _ = shell.update(Message::ContextMenuOpened);
            assert!(shell.context_menu.is_some(), "right-click shows the menu");
            let _ = shell.update(action);
            assert!(shell.context_menu.is_none(), "the action closes the menu");
        }
    }

    #[test]
    fn right_click_opens_the_menu_at_the_tracked_cursor() {
        // The menu opens where the pointer is. That is the position from the last
        // `EditorCursorMoved`, not a fixed corner (#97 item 3).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::EditorCursorMoved(Point::new(42.0, 17.0)));
        let _ = shell.update(Message::ContextMenuOpened);
        assert_eq!(shell.context_menu, Some(Point::new(42.0, 17.0)));

        // While the menu is closed, the position goes on following the pointer. So the
        // next time the menu opens at the newer place.
        let _ = shell.update(Message::MenusDismissed);
        let _ = shell.update(Message::EditorCursorMoved(Point::new(5.0, 90.0)));
        let _ = shell.update(Message::ContextMenuOpened);
        assert_eq!(shell.context_menu, Some(Point::new(5.0, 90.0)));
    }

    #[test]
    fn context_select_all_selects_the_whole_buffer() {
        // Select All in the menu uses the widget's own `SelectAll`, so the whole text
        // has to be selected afterwards.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("pick me")));
        let _ = shell.update(Message::ContextMenuOpened);
        let _ = shell.update(Message::ContextSelectAll);
        assert_eq!(
            shell.active_editor().selection().as_deref(),
            Some("pick me")
        );
    }

    #[test]
    fn context_paste_inserts_the_clipboard_through_the_core_edit_path() {
        // The text from the clipboard goes in as one ordinary edit: at the caret, *and*
        // it reaches the core as `Edited`, so it can be undone like text that was
        // typed. A clipboard that is empty or cannot be read changes nothing.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("start ")));
        let _ = shell.update(Message::ContextPaste(Some("END".to_string())));
        assert_eq!(shell.active_editor().text().trim_end(), "start END");
        // The core has the same text as the widget. Without that, the paste could not
        // be undone.
        assert_eq!(shell.core.active_doc().content().trim_end(), "start END");

        // With all of it selected, an empty paste could take the selection away.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let before = shell.active_editor().text();
        let _ = shell.update(Message::ContextPaste(None));
        let _ = shell.update(Message::ContextPaste(Some(String::new())));
        assert_eq!(
            shell.active_editor().text(),
            before,
            "an empty paste is a no-op"
        );
    }

    #[test]
    fn context_cut_deletes_the_selection_while_copy_leaves_it() {
        // Cut copies the selected text and deletes it. Copy leaves the text alone. If
        // nothing is selected, Cut must do nothing. Above all it must not delete the
        // character at the caret.
        use iced_test::runtime::clipboard::Action::Write;
        let copied = |task| match clipboard_action(task) {
            Some(Write { contents, .. }) => contents,
            other => panic!("nothing is copied: {other:?}"),
        };
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keepcut")));

        // Nothing selected, and the caret is before the "k": Cut must not change the text.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentStart,
        )));
        let _ = shell.update(Message::ContextCut);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "cut with no selection is a no-op"
        );

        // With a selection, Copy leaves the text as it is.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert_eq!(copied(shell.update(Message::ContextCopy)), "keepcut");
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "copy leaves the buffer"
        );

        // With a selection, Cut removes it. The clipboard then has the only copy.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert_eq!(copied(shell.update(Message::ContextCut)), "keepcut");
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "cut deletes the selection"
        );
    }

    #[test]
    fn switching_tabs_swaps_the_editor_buffer() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/a.txt", read_as("aaa")));
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("bbb")));
        assert_eq!(shell.active_editor().text().trim_end(), "bbb");
        // Back to the first tab: the editor must show its content, not "bbb".
        let _ = shell.update(Message::TabSelected(0));
        assert_eq!(shell.active_editor().text().trim_end(), "aaa");
    }

    #[test]
    fn the_editor_cache_reconciles_whenever_its_keys_drift_from_the_docs() {
        // `sync_editor_cache` runs with every message to the core (#126). It skips its
        // first two steps when there is already one buffer for each document, and only
        // then. This test breaks that in each possible way and checks that the steps
        // run again. The app itself never breaks it, because document ids only come
        // from the core.
        let (mut shell, _) = Shell::new();
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::NewTab);
        let second = shell.core.active_doc().id;
        let ids = |shell: &Shell| {
            let mut ids: Vec<TabId> = shell.editors.keys().copied().collect();
            ids.sort_unstable();
            ids
        };
        assert_eq!(ids(&shell), vec![first, second]);

        // A buffer without a document is removed with the next message. `CloseFind`
        // changes nothing in the core here, but it goes through all of `apply_core`.
        shell.editors.insert(u64::MAX, content_of("ghost"));
        let _ = shell.update(Message::CloseFind);
        assert_eq!(ids(&shell), vec![first, second], "an orphan is pruned");

        // A missing buffer is made again from the document's text.
        shell.editors.remove(&first);
        let _ = shell.update(Message::CloseFind);
        assert_eq!(
            ids(&shell),
            vec![first, second],
            "a missing one is recreated"
        );

        // As many buffers as documents, but one belongs to no document and one is
        // missing. Comparing only the numbers would not notice that.
        let stray = shell.editors.remove(&first).expect("recreated above");
        shell.editors.insert(u64::MAX, stray);
        let _ = shell.update(Message::CloseFind);
        assert_eq!(
            ids(&shell),
            vec![first, second],
            "a swapped key is reconciled, not mistaken for in-step"
        );
        assert_eq!(
            shell.editors[&first].text().trim_end(),
            "",
            "the buffer comes back from the (blank) document, not the stray"
        );
    }

    #[test]
    fn switching_tabs_restores_the_caret() {
        // Switching back to a tab restores its caret, and with it its scroll position,
        // which is in the same buffer. It does not go back to the top (#94).
        let (mut shell, _) = Shell::new();
        // Leave the caret of tab 0 at the end of three pasted lines.
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let parked = shell.active_editor().cursor();
        assert_eq!((parked.position.line, parked.position.column), (2, 5));

        // Go to a second tab and type there, so that its caret is somewhere else.
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("elsewhere")));

        // Back in tab 0, the caret is exactly where it was, and not at (0, 0).
        let _ = shell.update(Message::TabSelected(0));
        let restored = shell.active_editor().cursor();
        assert_eq!(
            (restored.position.line, restored.position.column),
            (2, 5),
            "returning to a tab restores its caret (#94)"
        );
        assert_eq!(shell.active_editor().text().trim_end(), "one\ntwo\nthree");
    }

    #[test]
    fn file_saved_clears_dirty_and_relabels() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("code")));
        let id = shell.core.active_doc().id;
        saved(&mut shell, id, "/tmp/new.py", changed_meta());
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.core.active_doc().language(), "Python");
    }

    #[test]
    fn a_document_is_written_with_its_line_ending_and_encoding() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let latin = core::FileEncoding::from_label("Windows-1252").unwrap();
        let done = write_document(
            7,
            path.clone(),
            "é\nb".into(),
            core::EndOfLine::Crlf,
            latin,
            None,
        );
        let Message::Saved {
            id,
            content,
            encoding,
            result,
            ..
        } = done
        else {
            panic!("expected Saved, got {done:?}");
        };
        assert_eq!(std::fs::read(&path).unwrap(), b"\xe9\r\nb");
        assert_eq!(result, Ok(watch::fingerprint(&path, b"\xe9\r\nb")));
        // The document compares itself with this, so it has to be what was given (#163).
        assert_eq!((id, content.as_str(), encoding), (7, "é\nb", latin));
        // A character that the encoding does not have: the file stays as it was.
        let done = write_document(
            7,
            path.clone(),
            "你".into(),
            core::EndOfLine::Lf,
            latin,
            None,
        );
        assert!(matches!(done, Message::Saved { result: Err(_), .. }));
        assert_eq!(std::fs::read(&path).unwrap(), b"\xe9\r\nb");
    }

    #[test]
    fn an_edit_during_a_write_keeps_the_dot_and_the_tab() {
        // The user closes the tab with "Save" and types before the file is written.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "one");
        let _ = shell.update(Message::Edit(paste("two ")));
        let content = shell.core.active_doc().content().to_string();
        let _ = shell.update(close_tab(&shell, 0));
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        });
        let _ = shell.update(Message::Edit(paste("three ")));
        let _ = shell.update(file_saved(
            id,
            PathBuf::from("/tmp/note.txt"),
            content,
            Ok(changed_meta()),
        ));
        assert_eq!(shell.active_editor().text().trim_end(), "two three one");
        assert_eq!(shell.title, "\u{2022} note.txt — Notepad Extra");
        assert_eq!(shell.asks_to_close(), Some(id));
    }

    #[test]
    fn a_save_that_waits_for_another_is_written_even_if_that_one_fails() {
        let (mut shell, path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("two ")));
        let _ = shell.update(Message::Save);
        let _ = shell.update(Message::Edit(paste("three ")));
        let _ = shell.update(Message::Save);
        // The first write fails, and the second one really runs.
        let failed = file_saved(
            id,
            path.clone(),
            "two hello",
            Err(NotSaved::Failed("disk full".into())),
        );
        update_and_finish(&mut shell, failed);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two three hello");
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.error, None);
    }

    #[test]
    fn a_write_that_panics_has_failed() {
        // Without a message, the file could never be saved again and the app never close.
        use iced_test::futures::futures::executor::block_on;
        assert_eq!(
            block_on(on_own_thread(|| panic!("as intended"))),
            None::<()>
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_drive_that_hangs_holds_up_neither_the_window_nor_other_files() {
        // iced polls a task on the window's thread first and then on a few others, which
        // everything in the background shares. A pipe that nobody reads hangs just like
        // such a drive.
        use iced_test::futures::futures::{FutureExt, StreamExt};
        use iced_test::runtime::task::into_stream;
        let dir = tempfile::tempdir().expect("tempdir");
        let pipe = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo").success());
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, pipe.to_str().unwrap(), "one");
        let _ = shell.update(Message::Save);
        let _ = shell.update(Message::Edit(paste("two ")));
        let _ = shell.update(Message::Save);
        let first = file_saved(id, pipe.clone(), "one", Ok(changed_meta()));
        // This starts the second write, together with other work.
        let mut work = into_stream(shell.update(first)).expect("a file to write");
        let limit = std::time::Duration::from_secs(10);
        let (done, polled) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for _ in 0..100 {
                let _ = work.next().now_or_never();
            }
            let _ = done.send(());
        });
        let polled = polled.recv_timeout(limit);
        assert!(polled.is_ok(), "the write runs on the thread that polls it");
        // Reading a pipe that nobody writes to would never end.
        let (done, written) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(std::fs::read(&pipe)));
        let written = written.recv_timeout(limit).expect("a write");
        assert_eq!(written.unwrap(), b"two one");
    }

    #[test]
    fn an_answer_about_one_tab_leaves_the_question_about_another_open() {
        // The app can ask about another tab just before a click on the first question is
        // handled, for example because a file has been written. Here, closing the second
        // tab does that.
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "one");
            let _ = shell.update(Message::Edit(paste("two ")));
            id
        });
        let _ = shell.update(close_tab(&shell, 0));
        let _ = shell.update(close_tab(&shell, 1));
        let _ = shell.update(Message::CloseChoiceMade {
            id: first,
            choice: CloseChoice::Discard,
        });
        assert!(!is_open(&shell, first));
        assert_eq!(shell.asks_to_close(), Some(second));
    }

    #[test]
    fn undo_then_redo_resyncs_the_editor_buffer() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("hello")));
        assert_eq!(shell.active_editor().text().trim_end(), "hello");

        let _ = shell.update(Message::Undo);
        assert_eq!(shell.active_editor().text().trim_end(), "");
        assert!(!shell.core.active_doc().dirty());

        let _ = shell.update(Message::Redo);
        assert_eq!(shell.active_editor().text().trim_end(), "hello");
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn undo_then_redo_reveals_the_edit_site_not_the_top() {
        // Undo and redo change the text in the core. The shell makes the same edit in
        // the buffer (#137), and then the core's `RevealRange` moves the caret to it,
        // so that the user sees what has changed (#94). This tests all of it together.
        let (mut shell, _) = Shell::new();
        // Two steps to undo. The first text ends in a line break, which also ends the
        // step, so "edit" becomes a separate step.
        let _ = shell.update(Message::Edit(paste("top\n")));
        let _ = shell.update(Message::Edit(paste("edit")));

        // Undo removes "edit". The caret goes to the place where it was, the start of
        // line 2, and never to the top of the document.
        let _ = shell.update(Message::Undo);
        assert_eq!(shell.active_editor().text().trim_end(), "top");
        let undo = shell.active_editor().cursor();
        assert_eq!(
            (undo.position.line, undo.position.column),
            (1, 0),
            "undo reveals the edit site, not (0, 0)"
        );

        // Redo brings it back, and the caret goes to the end of it.
        let _ = shell.update(Message::Redo);
        assert_eq!(shell.active_editor().text().trim_end(), "top\nedit");
        let redo = shell.active_editor().cursor();
        assert_eq!(
            (redo.position.line, redo.position.column),
            (1, 4),
            "redo reveals the end of the restored edit"
        );
    }

    #[test]
    fn undo_with_nothing_to_undo_is_harmless() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Undo);
        let _ = shell.update(Message::Redo);
        assert_eq!(shell.active_editor().text().trim_end(), "");
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.core.docs.len(), 1);
    }

    // ---- Closing with unsaved changes (#31) ----

    #[test]
    fn closing_a_dirty_tab_asks_before_removing_it() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("unsaved")));
        assert!(shell.core.active_doc().dirty());
        let _ = shell.update(close_tab(&shell, 0));
        // The tab is still there, and the bar asks first.
        assert!(shell.core.active_doc().dirty());
        assert!(shell.asks_to_close().is_some());
    }

    #[test]
    fn closing_a_clean_tab_removes_it_without_asking() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/a.txt", read_as("aaa"))); // doc 0, clean
        let _ = shell.update(Message::NewTab); // doc 1, pristine blank, active
        let _ = shell.update(close_tab(&shell, 0)); // close the clean loaded tab
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.asks_to_close().is_none());
    }

    #[test]
    fn closing_the_active_tab_keeps_the_survivor_caret() {
        // When the active tab is closed, another one becomes active. Its buffer has to
        // be exactly as it was left, with the same caret and scroll position. It must
        // not be built again, which would put the caret at the top (#94).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep\nthis\ncaret")));
        let parked = shell.active_editor().cursor();
        assert_eq!((parked.position.line, parked.position.column), (2, 5));

        // A new blank tab becomes active and is closed again. It is untouched, so
        // nothing asks.
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(close_tab(&shell, 1));
        assert_eq!(shell.core.active, 0, "focus falls back to the survivor");
        assert!(shell.asks_to_close().is_none());

        // The caret of the other tab has not moved.
        let restored = shell.active_editor().cursor();
        assert_eq!((restored.position.line, restored.position.column), (2, 5));
        assert_eq!(shell.active_editor().text().trim_end(), "keep\nthis\ncaret");
    }

    #[test]
    fn cancelling_the_close_keeps_the_tab_and_clears_the_prompt() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("stay")));
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 0));
        assert!(shell.asks_to_close().is_some());
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Cancel,
        });
        assert!(shell.asks_to_close().is_none());
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.core.active_doc().dirty());
        assert_eq!(shell.active_editor().text().trim_end(), "stay");
    }

    #[test]
    fn the_question_about_a_tab_goes_away_when_nothing_is_left_to_save() {
        // Regression (#338): it stayed and offered "Don't Save" in red.
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "one");
            let _ = shell.update(Message::Edit(paste("two ")));
            id
        });
        let asks_about = |shell: &Shell| shell.asks_to_close();
        // Undo in another tab does not count, and neither do its changes.
        let _ = shell.update(close_tab(&shell, 0));
        let _ = shell.update(Message::Undo);
        assert_eq!(asks_about(&shell), Some(first));
        let _ = shell.update(Message::Redo);
        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::Undo);
        assert_eq!(asks_about(&shell), None);
        // It does not come back with the changes, and no tab has closed.
        let _ = shell.update(Message::Redo);
        assert_eq!(asks_about(&shell), None);
        assert!(is_open(&shell, first) && is_open(&shell, second));

        // Ctrl+S leaves nothing to save either.
        let _ = shell.update(close_tab(&shell, 0));
        assert_eq!(asks_about(&shell), Some(first));
        let _ = shell.update(Message::Save);
        written(&mut shell, first);
        assert_eq!(asks_about(&shell), None);
        assert!(is_open(&shell, first));
    }

    #[test]
    fn discarding_via_the_shell_removes_the_tab_and_resyncs_the_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/keep.txt", read_as("keep"))); // doc 0, clean
        let _ = shell.update(Message::NewTab); // doc 1, active
        let _ = shell.update(Message::Edit(paste("throwaway"))); // doc 1 dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 1)); // asks
        assert!(shell.asks_to_close().is_some());
        let _ = shell.update(Message::TabSelected(0)); // look at doc 0 before answering
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Discard,
        });
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.asks_to_close().is_none());
        // The editor shows the document that is left.
        assert_eq!(shell.active_editor().text().trim_end(), "keep");
    }

    #[test]
    fn saving_via_the_shell_closes_the_tab_after_the_write_lands() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/doc.txt", read_as("orig"))); // doc 0, clean, titled
        let _ = shell.update(Message::NewTab); // doc 1 (blank), active
        let _ = shell.update(Message::Edit(paste("second"))); // doc 1 content
        let _ = shell.update(Message::TabSelected(0)); // focus doc 0
        let _ = shell.update(Message::Edit(paste("edited"))); // doc 0 dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 0)); // asks
        let _ = shell.update(Message::TabSelected(1)); // look at doc 1 before answering
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        });
        // The tab stays open until the write has finished.
        assert_eq!(shell.core.docs.len(), 2);
        saved(&mut shell, id, "/tmp/doc.txt", changed_meta());
        assert_eq!(shell.core.docs.len(), 1);
        // The editor shows the second tab, the one that is left.
        assert_eq!(shell.active_editor().text().trim_end(), "second");
    }

    #[test]
    fn cancelling_the_save_picker_during_close_does_not_close_later() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("scratch"))); // untitled, dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(close_tab(&shell, 0)); // asks
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        }); // → save picker
        let _ = shell.update(Message::NewTab); // another tab is active
        let _ = shell.update(Message::SavePicked { id, path: None }); // user cancels
        assert_eq!(shell.core.docs[0].id, id); // still open
        // A later save of the same tab must not close it by surprise.
        saved(&mut shell, id, "/tmp/x.txt", changed_meta());
        assert_eq!(shell.core.docs[0].id, id);
    }

    #[test]
    fn dialogs_writes_and_the_watcher_answer_for_their_own_tab() {
        // All of these take time, and another tab can be active when they are done.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("first.txt");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("first")));
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("second")));

        // The first tab waits for its save to close. A folder cannot be written, so the
        // save fails, and the next one must not close the tab.
        let _ = shell.update(close_tab(&shell, 0));
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        for path in [dir.path(), &path] {
            let path = Some(path.to_path_buf());
            update_and_finish(&mut shell, Message::SavePicked { id, path });
        }
        assert_eq!(
            shell.core.docs.len(),
            2,
            "the tab closed after a failed save"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first");
        assert!(!shell.core.docs[0].dirty());
        assert!(shell.core.docs[1].dirty());

        std::fs::write(&path, "changed").unwrap();
        update_and_finish(&mut shell, watched(&path));
        assert!(matches!(
            shell.core.docs[0].disk_status,
            DiskStatus::Modified(_)
        ));
        std::fs::remove_file(&path).unwrap();
        update_and_finish(&mut shell, watched(&path));
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.docs[0].disk_status, gone);
        assert_eq!(shell.core.docs[1].disk_status, DiskStatus::InSync);
    }

    // ---- Opening large files (#102) ----
    // These test that the app asks first (ADR-0048). They must never let a huge text
    // reach the editor: shaping about 200,000 lines takes about 65 s in a debug build
    // (#102), and 50,000 lines a quarter of that. So loading is tested with one long
    // line, which is shaped quickly, and asking with many lines that are only counted.

    /// A text of `lines` lines, each `line_bytes` bytes long including its `\n`.
    fn lines_of(lines: usize, line_bytes: usize) -> String {
        format!("{}\n", "a".repeat(line_bytes - 1)).repeat(lines)
    }

    /// What the scan returns for `text` if it is large and has `lines` lines, none of
    /// them long only because of `\r`.
    fn scan(text: &str, lines: usize) -> LargeFileScan {
        LargeFileScan {
            bytes: text.len(),
            lines,
            cr_joined: false,
        }
    }

    #[test]
    fn opening_a_many_line_file_asks_before_loading() {
        let (mut shell, _) = Shell::new();
        let big = "x\n".repeat(LARGE_FILE_LINES);
        // The lines are short, so only the limit for the *number of lines* is reached:
        // 100 KB is far below the limit for the size, and no line is near the one for a
        // single line.
        assert!(big.len() < LARGE_FILE_BYTES);
        let _ = shell.update(file_read("/tmp/huge.log", read_as(big)));
        // The file waits for the answer. Nothing is loaded or shaped.
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("a many-line file arms the confirm bar");
        assert_eq!(pending.scan.unwrap().lines, LARGE_FILE_LINES);
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}huge.log\u{201d} has 50000 lines (0.1 MiB). Opening it may take a while \
             and, for the largest files, use several GB of memory."
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.active_editor().text().trim_end(), "");
        let _ = shell.view(); // the bar can be built, here with many lines
    }

    #[test]
    fn opening_a_many_megabyte_file_asks_before_loading() {
        // Fewer lines than the limit and none of them long, but 10 MB in total, so only
        // the limit for the *size* is reached. More text costs more to shape: 200,000
        // lines of 60 bytes took 7.5 GB of memory (#126).
        let (mut shell, _) = Shell::new();
        let wide = lines_of(40_000, 256);
        assert!(wide.len() >= LARGE_FILE_BYTES && wide.len() < 2 * LARGE_FILE_BYTES);
        let _ = shell.update(file_read("/tmp/wide.csv", read_as(wide)));
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("a many-megabyte file arms the confirm bar");
        assert_eq!(pending.scan.unwrap().lines, 40_000);
        assert!(
            pending.scan.unwrap().lines < LARGE_FILE_LINES,
            "the line gate did not trip"
        );
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}wide.csv\u{201d} is 9.8 MiB. Opening it may take a while and, for the \
             largest files, use several GB of memory."
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.active_editor().text().trim_end(), "");
        let _ = shell.view(); // the bar can be built, here with the size
    }

    #[test]
    fn opening_one_enormous_line_asks_before_loading() {
        // A single long line is fast to *open* but slow to *edit*. So its length has a
        // separate limit, although this is only 1 line (#102). 500 KB are below the
        // limit for the size, so only this one is reached.
        let (mut shell, _) = Shell::new();
        let long = "a".repeat(LARGE_FILE_LINE_BYTES);
        assert!(long.len() < LARGE_FILE_BYTES);
        let _ = shell.update(file_read("/tmp/oneline.txt", read_as(long)));
        let pending = *shell
            .asks_to_load()
            .first()
            .expect("an enormous single line arms the confirm bar");
        assert_eq!(pending.scan.unwrap().lines, 1);
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}oneline.txt\u{201d} has a very long line. Opening it may take a while \
             and, for the largest files, use several GB of memory."
        );
        assert_eq!(shell.active_editor().text().trim_end(), "");
        let _ = shell.view(); // the bar can be built, here with a long line
    }

    #[test]
    fn a_file_just_under_every_threshold_is_not_gated() {
        // First a text that is below all three limits: one line too few, almost the
        // full size, and no long line. Then each limit is reached on its own. So if one
        // is missing or compares the wrong way, its case fails. (This only calls the
        // scan. Really shaping 50,000 lines in a debug build would take tens of
        // seconds.)
        let under_lines = LARGE_FILE_LINES - 1;
        let line_bytes = (LARGE_FILE_BYTES - 1) / under_lines; // 167 → 8.35 MB total
        let under = lines_of(under_lines, line_bytes);
        assert!(under.len() < LARGE_FILE_BYTES);
        assert_eq!(under.lines().count(), under_lines);
        assert_eq!(large_file_scan(&under), None, "just under all three: opens");

        // One line more reaches the limit for the lines.
        let one_more_line = format!("{under}z\n");
        assert!(one_more_line.len() < LARGE_FILE_BYTES);
        assert_eq!(
            large_file_scan(&one_more_line),
            Some(scan(&one_more_line, LARGE_FILE_LINES))
        );

        // The missing bytes on the last line, which is still short, and as many lines
        // as before. This reaches the limit for the size.
        let pad = LARGE_FILE_BYTES - under.len();
        assert!(pad + line_bytes < LARGE_FILE_LINE_BYTES);
        let heavier = format!("{}{}\n", &under[..under.len() - 1], "b".repeat(pad));
        assert_eq!(heavier.len(), LARGE_FILE_BYTES);
        assert_eq!(heavier.lines().count(), under_lines);
        assert_eq!(large_file_scan(&heavier), Some(scan(&heavier, under_lines)));

        // One line as long as the limit for a single line, in place of the last 3,000
        // short ones. That is fewer lines and fewer bytes than `under`, so only this
        // limit can be reached.
        let stretched = format!(
            "{}{}\n",
            &under[..under.len() - 3_000 * line_bytes],
            "c".repeat(LARGE_FILE_LINE_BYTES)
        );
        assert!(stretched.len() < under.len());
        assert_eq!(stretched.lines().count(), under_lines - 2_999);
        assert_eq!(
            large_file_scan(&stretched),
            Some(scan(&stretched, under_lines - 2_999))
        );
    }

    #[test]
    fn an_ordinary_file_opens_without_asking() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(
            "/tmp/small.txt",
            read_as("just a few lines\nnothing huge\n"),
        ));
        assert!(
            shell.asks_to_load().is_empty(),
            "no prompt for a small file"
        );
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "just a few lines\nnothing huge"
        );
    }

    #[test]
    fn confirming_a_large_open_loads_the_file_as_it_is_then() {
        // Another program changes the file while the question waits. With the older text
        // and its fingerprint in the tab, the change would never be noticed, and the
        // next save would overwrite the newer file (#210).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let path = ask_about_long_line(&mut shell, dir.path(), "oneline.txt");
        // Still over the limit, and longer than before. The user has said yes, so
        // nothing asks a second time.
        let newer = "b".repeat(LARGE_FILE_LINE_BYTES + 1);
        std::fs::write(&path, &newer).expect("change the file");

        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "nothing asks again");
        let doc = shell.core.active_doc();
        assert_eq!(doc.title(), "oneline.txt");
        assert!(doc.content() == newer, "the tab has the newer text");
        assert!(shell.active_editor().text() == newer, "and shows it");
        assert_eq!(
            doc.disk_meta(),
            Some(&watch::fingerprint(&path, newer.as_bytes())),
            "the next change is compared with the text in the tab"
        );
    }

    #[test]
    fn a_yes_to_a_file_that_cannot_be_loaded_any_more_changes_no_text() {
        // The file is deleted while the question waits: the error shows, and no tab
        // opens (#210).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let path = ask_about_long_line(&mut shell, dir.path(), "oneline.txt");
        std::fs::remove_file(&path).expect("delete the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error.is_some(), "the error is shown");
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");

        // `Reopen as UTF-8`, and by the time of the yes the file has a byte that is not
        // valid there. It is refused, as without the question.
        let path = dir.path().join("grown.log");
        let (mut shell, id) = asking_to_load_again(path.to_str().unwrap(), false);
        std::fs::write(&path, [0xFF]).expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error.is_some(), "the refusal is shown");
        assert_eq!(shell.core.docs[0].content(), "small");
        assert_eq!(shell.editors[&id].text(), "small");
    }

    #[cfg(unix)]
    #[test]
    fn a_yes_never_reads_what_is_no_normal_file() {
        // A pipe gives its text only once, and reading it again can hang the window
        // (#210). `/dev/null` is no normal file either, but reading it ends at once. So
        // this fails without the check, where a pipe would hang the test.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(
            "/dev/null",
            read_as("a".repeat(LARGE_FILE_LINE_BYTES)),
        ));
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error.is_some(), "the error is shown");
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
    }

    #[test]
    fn a_large_file_with_unreadable_bytes_says_so_once_it_is_open() {
        let (mut shell, _) = Shell::new();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("huge.log");
        let start = b"\xEF\xBB\xBF\xFF";
        let bytes = [start, &[b'a'; LARGE_FILE_LINE_BYTES][..]].concat();
        std::fs::write(&path, bytes).expect("write the file");
        drop_file(&mut shell, &path);
        assert_eq!(shell.asks_to_load().len(), 1);
        assert!(shell.error.is_none(), "nothing is open yet");
        // The yes reads the file again. By now it is short, which is quicker to lay out.
        std::fs::write(&path, start).expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.error.is_some());
        assert!(shell.core.active_doc().lossy());
    }

    #[test]
    fn cancelling_a_large_open_loads_nothing() {
        let (mut shell, _) = Shell::new();
        shell.ask(
            Question::Load(PendingLoad {
                id: 0,
                file: FileToRead::opening("/tmp/huge.log"),
                scan: Some(scan("", LARGE_FILE_LINES)),
                disk: DiskMeta {
                    modified: None,
                    len: 0,
                    hash: 0,
                },
            }),
            true,
        );
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "cancelling clears the bar");
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "nothing was loaded"
        );
    }

    /// Opens a file called `name` in `dir` that is over the limit for a single line, as
    /// far as the question. One long line loads quickly, so a test can say yes to it.
    fn ask_about_long_line(shell: &mut Shell, dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, "a".repeat(LARGE_FILE_LINE_BYTES)).expect("write the file");
        drop_file(shell, &path);
        path
    }

    /// The id of the file that the bar shows, which is the one its buttons answer for.
    fn front_id(shell: &Shell) -> u64 {
        shell.asks_to_load().first().expect("a file is waiting").id
    }

    /// The files that wait for an answer, in their order.
    fn queued(shell: &Shell) -> Vec<&Path> {
        shell
            .asks_to_load()
            .iter()
            .map(|p| p.file.path.as_path())
            .collect()
    }

    #[test]
    fn a_second_gated_file_waits_behind_the_first_instead_of_replacing_it() {
        // Two large files that come together, from one drop or from the command line.
        // The second one must not take the place of the first, because then the first
        // would neither open nor be mentioned (#148).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(
            "/tmp/many.log",
            read_as("x\n".repeat(LARGE_FILE_LINES)),
        ));
        let wide = ask_about_long_line(&mut shell, dir.path(), "wide.txt");
        assert_eq!(queued(&shell), [Path::new("/tmp/many.log"), &wide]);

        // Cancel drops only the first file. The second one gets the bar.
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert_eq!(queued(&shell), [&wide]);
        assert_eq!(shell.core.docs.len(), 1, "nothing was opened");
        let _ = shell.view(); // the bar can be built for the second file

        // Now the second file is opened. The first was never loaded.
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.active_doc().title(), "wide.txt");
        assert_eq!(shell.core.docs.len(), 1, "it reused the blank tab");
    }

    #[test]
    fn opening_one_gated_file_still_offers_the_next() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        ask_about_long_line(&mut shell, dir.path(), "wide.txt");
        let _ = shell.update(file_read(
            "/tmp/many.log",
            read_as("x\n".repeat(LARGE_FILE_LINES)),
        ));
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert_eq!(shell.core.active_doc().title(), "wide.txt");
        assert_eq!(
            queued(&shell),
            [Path::new("/tmp/many.log")],
            "the second file is still offered after the first opens"
        );
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.docs.len(), 1);
    }

    #[test]
    fn line_endings_count_the_lines_the_editor_shows() {
        // cosmic-text ends a line at `\n`, at `\r\n` and also at a lone `\r`. So the
        // same text costs the same to shape with each of them, and has to give the same
        // number of lines (#148). Each case is right at the limit, so a count that is
        // off by one gives another result.
        for ending in ["\n", "\r\n", "\r"] {
            let line = format!("x{ending}");
            let ended = line.repeat(LARGE_FILE_LINES);
            assert_eq!(
                large_file_scan(&ended),
                Some(scan(&ended, LARGE_FILE_LINES)),
                "{ending:?}: a final line ending does not start another line"
            );
            let open = format!("{}x", line.repeat(LARGE_FILE_LINES - 1));
            assert_eq!(
                large_file_scan(&open),
                Some(scan(&open, LARGE_FILE_LINES)),
                "{ending:?}: an unterminated last line counts"
            );
            assert_eq!(
                large_file_scan(&line.repeat(LARGE_FILE_LINES - 1)),
                None,
                "{ending:?}: one line under the gate"
            );
        }
        // A lone `\r` right before a `\r\n` ends a line too: first "x", then an empty
        // line.
        let pair = "x\r\r\n";
        let pairs = pair.repeat(LARGE_FILE_LINES / 2);
        assert_eq!(
            large_file_scan(&pairs),
            Some(scan(&pairs, LARGE_FILE_LINES))
        );
        assert_eq!(
            large_file_scan(&pair.repeat(LARGE_FILE_LINES / 2 - 1)),
            None
        );
    }

    #[test]
    fn a_cr_only_file_reports_its_real_line_count() {
        // A file from classic Mac OS: 600 KB in lines of 12 bytes that end in a lone
        // `\r`. For `str::lines` that is one line of 600 KB, but the editor shows
        // 50,000 short ones. So the prompt must not say "has a very long line" (#148).
        let (mut shell, _) = Shell::new();
        let mac = "abcdefghijk\r".repeat(LARGE_FILE_LINES);
        assert_eq!(mac.len(), 600_000);
        let _ = shell.update(file_read("/tmp/mac.txt", read_as(mac)));
        let pending = *shell.asks_to_load().first().expect("gated");
        assert_eq!(pending.scan.unwrap().lines, LARGE_FILE_LINES);
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}mac.txt\u{201d} has 50000 lines (0.6 MiB) and uses classic Mac OS (CR) \
             line endings, which are edited as one very long line. Opening it may take a \
             while and, for the largest files, use several GB of memory."
        );
    }

    #[test]
    fn a_cr_joined_long_line_stays_gated_and_says_why() {
        // There are fewer lines than the limit, and the size is below its limit too.
        // But the core ends a line only at `\n`, so for it this is one line of 540 KB,
        // and every key press would count the words in all of it again
        // (`Document::splice`). So the limit for a long line still has to be reached.
        // The prompt names the cause, and not "a very long line" that the user cannot
        // see (#148).
        let (mut shell, _) = Shell::new();
        let mac = "abcdefghijk\r".repeat(45_000);
        let _ = shell.update(file_read("/tmp/mac.txt", read_as(mac)));
        let pending = *shell.asks_to_load().first().expect("gated");
        assert_eq!(pending.scan.unwrap().lines, 45_000);
        assert!(pending.scan.unwrap().cr_joined);
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}mac.txt\u{201d} uses classic Mac OS (CR) line endings, which are edited \
             as one very long line. Opening it may take a while and, for the largest files, \
             use several GB of memory."
        );
        let _ = shell.view(); // the bar can be built, here with the CR text
    }

    #[test]
    fn an_answer_for_a_file_the_bar_no_longer_shows_is_ignored() {
        // An answer carries the id of the file that the bar showed (#148). Two clicks
        // that arrive together both name the first file. The second one must not answer
        // for the second file, which has the bar by then.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        ask_about_long_line(&mut shell, dir.path(), "first.txt");
        let second = ask_about_long_line(&mut shell, dir.path(), "second.txt");
        let first = front_id(&shell);
        let _ = shell.update(Message::LoadConfirmed(first));
        assert_eq!(shell.core.active_doc().title(), "first.txt");

        // The same click again, and then a late Cancel. Both name the first file.
        let _ = shell.update(Message::LoadConfirmed(first));
        let _ = shell.update(Message::LoadCancelled(first));
        assert_eq!(queued(&shell), [&second]);
        assert_eq!(shell.core.docs.len(), 1, "the second file was not opened");

        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
    }

    #[test]
    fn the_prompt_says_how_many_more_large_files_are_waiting() {
        // The bar comes back for each waiting file. The first one says so, so that this
        // surprises nobody (#148).
        let pending = PendingLoad {
            id: 0,
            file: FileToRead::opening("/tmp/huge.log"),
            scan: Some(scan("", LARGE_FILE_LINES)),
            disk: DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            },
        };
        let base = "\u{201c}huge.log\u{201d} has 50000 lines (0.0 MiB). Opening it may take a \
                    while and, for the largest files, use several GB of memory.";
        assert_eq!(load_prompt(&pending, false, 0), base);
        assert_eq!(
            load_prompt(&pending, false, 1),
            format!("{base} 1 more large file is waiting.")
        );
        assert_eq!(
            load_prompt(&pending, false, 2),
            format!("{base} 2 more large files are waiting.")
        );
    }

    #[test]
    fn the_prompt_fits_a_file_that_is_already_open() {
        let pending = PendingLoad {
            id: 0,
            file: FileToRead {
                tab: Some(1),
                ..FileToRead::opening("/tmp/huge.log")
            },
            scan: Some(scan("", LARGE_FILE_LINES)),
            disk: DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            },
        };
        let base = "\u{201c}huge.log\u{201d} has 50000 lines (0.0 MiB). Loading it again may \
                    take a while and, for the largest files, use several GB of memory.";
        assert_eq!(load_prompt(&pending, false, 0), base);
        assert_eq!(
            load_prompt(&pending, true, 1),
            format!("{base} Your unsaved edits will be lost. 1 more large file is waiting.")
        );
    }

    #[test]
    fn a_cr_joined_file_over_the_size_gate_still_warns_about_the_long_line() {
        // 42,000 lines of 200 bytes that end in a lone `\r`: below the limit for the
        // lines, over the one for the size, and a single line of 8 MB for the core. The
        // prompt begins with the size, but it also has to name the line endings,
        // because they are what makes every key press slow.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(
            "/tmp/mac.txt",
            read_as(format!("{}\r", "a".repeat(199)).repeat(42_000)),
        ));
        let pending = *shell.asks_to_load().first().expect("gated");
        assert_eq!(pending.scan.unwrap().lines, 42_000);
        assert_eq!(
            load_prompt(pending, false, 0),
            "\u{201c}mac.txt\u{201d} is 8.0 MiB and uses classic Mac OS (CR) line endings, \
             which are edited as one very long line. Opening it may take a while and, for \
             the largest files, use several GB of memory."
        );
    }

    #[test]
    fn only_lone_crs_that_make_the_long_line_change_the_phrasing() {
        let half = "c".repeat(LARGE_FILE_LINE_BYTES / 2);
        // Two lines that are short on screen, but one long line for the core, because
        // of the lone `\r`.
        assert_eq!(
            large_file_scan(&format!("{half}\r{half}")),
            Some(LargeFileScan {
                bytes: LARGE_FILE_LINE_BYTES + 1,
                lines: 2,
                cr_joined: true,
            })
        );
        // A line that is long on screen as well stays "a very long line", even if there
        // are lone `\r`s elsewhere in the file.
        let long = "c".repeat(LARGE_FILE_LINE_BYTES);
        for (start, lines) in [("a\rb\n", 3), ("a\r", 2)] {
            let text = format!("{start}{long}");
            assert_eq!(large_file_scan(&text), Some(scan(&text, lines)));
        }
    }

    // ---- Quitting and closing the window (#69) ----

    #[test]
    fn the_window_holds_the_close_request_for_the_quit_guard() {
        // A request to close the window must not end the app by itself (#69). The shell
        // has to get it as `QuitRequested`, so that it can ask about unsaved tabs. If
        // this setting is `true`, for example because `.window(..)` replaces a separate
        // `.exit_on_close_request` call, closing the window throws the unsaved tabs
        // away, and no `CloseRequested` ever reaches us.
        assert!(
            !window_settings().exit_on_close_request,
            "the window must hold its close request for the unsaved-changes guard"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn window_settings_carry_the_desktop_entry_app_id() {
        // The Wayland app id and the X11 `WM_CLASS` have to equal the name of the
        // `.desktop` file and its `StartupWMClass` (#95). Otherwise the desktop finds
        // neither the icon nor the other windows of the app. Flatpak (#91) wants
        // exactly this name too.
        assert_eq!(
            window_settings().platform_specific.application_id,
            "io.github.PierreFouquet.NotepadExtra"
        );
    }

    #[test]
    fn close_request_and_ctrl_q_route_to_the_quit_guard() {
        // Closing the window (✕, Alt+F4) and Ctrl/⌘+Q both go through the check for
        // unsaved changes. They never end the app directly (#69).
        let close = iced::Event::Window(iced::window::Event::CloseRequested);
        assert!(matches!(
            on_window_event(&close),
            Some(Message::QuitRequested)
        ));
        // Ctrl/⌘+Q, whether the key arrives as "q" or as "Q".
        assert!(matches!(
            on_key(ch("q"), cmd()),
            Some(Message::QuitRequested)
        ));
        assert!(matches!(
            on_key(ch("Q"), cmd()),
            Some(Message::QuitRequested)
        ));
        // A plain "q" is just typing.
        assert!(on_key(ch("q"), Modifiers::empty()).is_none());
    }

    #[test]
    fn quitting_with_a_dirty_tab_asks_before_exiting() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("unsaved")));
        assert!(shell.core.active_doc().dirty());
        assert!(
            !update_and_finish(&mut shell, Message::QuitRequested),
            "the app stays open"
        );
        // The quit bar shows, with the number of unsaved documents.
        let id = shell.core.active_doc().id;
        assert_eq!(shell.asks_to_quit(), Some(vec![id]));
        assert_eq!(shell.core.docs.len(), 1);
        let _ = shell.view(); // the quit bar can be built
    }

    #[test]
    fn quitting_clean_exits_without_a_prompt() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.active_doc().dirty());
        assert!(
            update_and_finish(&mut shell, Message::QuitRequested),
            "the app exits"
        );
        assert!(
            shell.asks_to_quit().is_none(),
            "a clean quit raises no prompt"
        );
        // Without this, `run` would take the end for a lost connection (#187).
        assert!(EXIT_REQUESTED.load(Ordering::Relaxed));
    }

    #[test]
    fn the_quit_bar_counts_every_unsaved_document() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one"))); // doc 0 dirty
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("two"))); // doc 1 dirty
        let _ = shell.update(Message::QuitRequested);
        let both = shell.core.docs.iter().map(|doc| doc.id).collect();
        assert_eq!(shell.asks_to_quit(), Some(both));
        let _ = shell.view();
    }

    #[test]
    fn cancelling_quit_keeps_the_app_and_clears_the_prompt() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("stay")));
        let _ = shell.update(Message::QuitRequested);
        assert!(shell.asks_to_quit().is_some());
        let cancel = Message::QuitChoiceMade(QuitChoice::Cancel);
        assert!(!update_and_finish(&mut shell, cancel), "the app stays open");
        assert!(shell.asks_to_quit().is_none());
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.core.active_doc().dirty(), "the doc keeps its changes");
        assert_eq!(shell.active_editor().text().trim_end(), "stay");
    }

    #[test]
    fn discarding_all_on_quit_exits() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("throwaway")));
        let _ = shell.update(Message::QuitRequested);
        assert!(shell.asks_to_quit().is_some());
        let counted = shell.core.unsaved();
        let discard_all = Message::QuitChoiceMade(QuitChoice::DiscardAll { counted });
        assert!(update_and_finish(&mut shell, discard_all), "the app exits");
    }

    #[test]
    fn saving_all_on_quit_writes_each_dirty_doc() {
        let dir = tempfile::tempdir().expect("tempdir");
        let files = ["a.txt", "b.txt"].map(|name| dir.path().join(name));
        let (mut shell, _) = Shell::new();
        for path in &files {
            std::fs::write(path, "orig").expect("seed file");
            drop_file(&mut shell, path);
            let _ = shell.update(Message::Edit(paste("edited ")));
        }
        let save_all = Message::QuitChoiceMade(QuitChoice::SaveAll);
        assert!(update_and_finish(&mut shell, save_all), "the app exits");
        for path in &files {
            assert_eq!(std::fs::read_to_string(path).unwrap(), "edited orig");
        }
    }

    #[test]
    fn cancelling_a_save_picker_during_quit_keeps_the_app() {
        // For an Untitled document, Save all opens the Save As dialog. Cancelling that
        // cancels quitting too, and the tab is still there (#69).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("scratch"))); // untitled, dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::QuitRequested);
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll)); // → save picker
        let cancel = Message::SavePicked { id, path: None };
        assert!(!update_and_finish(&mut shell, cancel), "the app stays open");
        assert!(shell.asks_to_quit().is_none(), "the question is answered");
        assert_eq!(shell.core.docs.len(), 1, "still open");
        assert!(shell.core.active_doc().dirty(), "the changes are kept");
        // A later save of the same tab must not end the app by surprise.
        let dir = tempfile::tempdir().unwrap();
        let path = Some(dir.path().join("x.txt"));
        let save = Message::SavePicked { id, path };
        assert!(!update_and_finish(&mut shell, save), "the app stays open");
        assert!(!shell.core.active_doc().dirty(), "it is saved");
    }

    #[test]
    fn a_file_that_is_dropped_or_agreed_to_while_the_app_waits_to_close_keeps_it_open() {
        // Regression (#516): the app went away with the file that had just been opened.
        let dir = tempfile::tempdir().expect("tempdir");
        let [slow, small] = ["slow.txt", "small.txt"].map(|name| dir.path().join(name));
        for path in [&slow, &small] {
            std::fs::write(path, "orig").expect("seed file");
        }
        for agrees in [false, true] {
            let (mut shell, _) = Shell::new();
            drop_file(&mut shell, &slow);
            let _ = shell.update(Message::Edit(paste("edited ")));
            let id = shell.core.active_doc().id;
            let large = ask_about_long_line(&mut shell, dir.path(), "large.txt");
            // This write does not end yet.
            let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
            let opened = if agrees {
                let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
                &large
            } else {
                drop_file(&mut shell, &small);
                &small
            };
            let done = file_saved(id, slow.clone(), "edited orig", Ok(changed_meta()));
            assert!(!update_and_finish(&mut shell, done), "the app stays open");
            assert_eq!(shell.core.active_doc().path.as_ref(), Some(opened));
        }
    }

    // ---- Find / Replace / Go-to-line (#33) ----

    #[test]
    fn toggling_find_opens_and_closes_the_bar() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open);
        let _ = shell.update(Message::ToggleFind);
        assert!(shell.core.find.open);
        let _ = shell.update(Message::ToggleFind);
        assert!(!shell.core.find.open);
    }

    #[test]
    fn find_query_selects_the_match_in_the_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("foo".into()));
        assert_eq!(shell.core.find.count, 2);
        // The `RevealRange` effect has selected the first match in the widget.
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        // Find Next selects the second one.
        let _ = shell.update(Message::FindNext);
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        assert_eq!(shell.core.find.current.map(|m| m.start), Some(8));
    }

    /// `Next` scrolls back to a match that is still selected, if it is the only one (#284).
    #[test]
    fn find_next_scrolls_back_to_the_only_match() {
        use iced_test::runtime::user_interface::{Cache, UserInterface};
        let (mut shell, _) = Shell::new();
        let text = format!("needle\n{}", "short\n".repeat(200));
        let _ = shell.update(Message::Edit(paste(&text)));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("needle".into()));

        // The state of the widgets is kept from one frame to the next, as in the app.
        let mut cache = Cache::default();
        let mut renderer = iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0));
        let mut next_frame = |shell: &Shell| {
            let window = iced::Size::new(1024.0, 768.0);
            let built = std::mem::take(&mut cache);
            let mut ui = UserInterface::build(shell.view(), window, built, &mut renderer);
            let now = std::time::Instant::now();
            let _ = ui.update(
                &[iced::Event::Window(iced::window::Event::RedrawRequested(
                    now,
                ))],
                iced::mouse::Cursor::Unavailable,
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Vec::new(),
            );
            cache = ui.into_cache();
        };
        next_frame(&shell);
        let scroll = text_editor::Action::Scroll { lines: 100 };
        let _ = shell.update(Message::Edit(scroll));
        next_frame(&shell);
        let _ = shell.update(Message::FindNext);
        next_frame(&shell);

        // A click at the top of the view puts the caret into the first line that is there.
        shell
            .active_editor_mut()
            .perform(text_editor::Action::Click(Point::new(5.0, 5.0)));
        assert_eq!(shell.active_editor().cursor().position.line, 0);
    }

    /// A field of the find bar makes the same steps as the text (#426).
    #[test]
    fn a_word_typed_in_a_field_before_the_same_letters_is_one_step() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let _ = shell.update(Message::FindQueryChanged("The cat sat.".into()));
        // The space of ` so` goes in front of the space that is there.
        for typed in ["The cat  sat.", "The cat s sat.", "The cat so sat."] {
            let _ = shell.update(Message::FindQueryChanged(typed.into()));
        }
        let _ = shell.update(Message::UndoIn(FindField::Find));
        assert_eq!(shell.core.find.query, "The cat sat.");
    }

    /// The caret cannot be inside a `\r\n`, so by the selection alone `Prev` found the same
    /// match there again and again (#231).
    #[test]
    fn next_and_prev_get_past_a_match_inside_a_two_byte_ending() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste_exactly("a\r\nb")));
        let _ = shell.update(Message::ToggleOption(core::FindOption::Regex));
        let _ = shell.update(Message::FindQueryChanged("x*".into()));
        for (step, want) in [
            (Message::FindNext, [4, 0, 1, 2, 3]),
            (Message::FindPrev, [2, 1, 0, 4, 3]),
        ] {
            let starts = [(); 5].map(|()| {
                let _ = shell.update(step.clone());
                shell.core.find.current.expect("a match").start
            });
            assert_eq!(starts, want, "{step:?}");
        }
        // `Replace` takes the match exactly too: the empty one between `\r` and `\n`.
        while shell.core.find.current.expect("a match").start != 2 {
            let _ = shell.update(Message::FindNext);
        }
        let _ = shell.update(Message::ReplaceQueryChanged("X".into()));
        let _ = shell.update(Message::ReplaceOne);
        assert_eq!(shell.core.active_doc().content(), "a\rX\nb");
    }

    #[test]
    fn go_to_line_moves_the_editor_cursor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let _ = shell.update(Message::GoToInputChanged("2".into()));
        let _ = shell.update(Message::GoToSubmit);
        let cursor = shell.active_editor().cursor();
        assert_eq!(cursor.position.line, 1); // 0-based → line 2
        assert_eq!(cursor.position.column, 0);
    }

    #[test]
    fn non_numeric_go_to_input_is_ignored() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("a\nb")));
        let _ = shell.update(Message::GoToInputChanged("not-a-number".into()));
        let _ = shell.update(Message::GoToSubmit); // must not panic
        assert_eq!(caret_of(shell.active_editor()), ((1, 1), None));
    }

    #[test]
    fn replace_one_rewrites_the_buffer_and_reselects() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("ab ab ab")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("ab".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("X".into()));
        let _ = shell.update(Message::ReplaceOne);
        assert_eq!(shell.core.active_doc().content(), "X ab ab");
        assert_eq!(shell.active_editor().text().trim_end(), "X ab ab");
        // The editor has the new text, and the next match is selected.
        assert_eq!(shell.active_editor().selection().as_deref(), Some("ab"));
    }

    #[test]
    fn replace_all_rewrites_every_match() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("ab ab ab")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("ab".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("X".into()));
        let _ = shell.update(Message::ReplaceAll);
        assert_eq!(shell.active_editor().text().trim_end(), "X X X");
        assert_eq!(shell.core.find.count, 0);
    }

    /// A shell with a file that holds `text`, in which the find bar has searched for `query`
    /// and is to write `replacement` in its place.
    fn shell_to_replace(text: &str, query: &str, replacement: &str) -> Shell {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/replace.txt", read_as(text)));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged(query.into()));
        let _ = shell.update(Message::ReplaceQueryChanged(replacement.into()));
        shell
    }

    #[test]
    fn replacing_all_leaves_nothing_selected_of_the_match_that_was() {
        // Regression (#281): the search selects the first match. After replacing all, that
        // selection went on to the last change, or its first letters were still selected.
        for (text, query, replacement) in [
            ("pear\napple\n\nfig\npear\ncherry", "pear", "kiwi"),
            ("pear\napple\n\nfig\npear\ncherry", "pear", "fig"),
            // The letters that stay the same are not part of the edit.
            ("foo bar foo", "foo", "foobar"),
            ("one pear", "pear", "kiwi"),
        ] {
            let mut shell = shell_to_replace(text, query, replacement);
            assert_eq!(shell.active_editor().selection().as_deref(), Some(query));
            let _ = shell.update(Message::ReplaceAll);
            assert_eq!(
                shell.active_editor().text(),
                text.replace(query, replacement)
            );
            // The caret was behind the match, and is behind what took its place.
            let caret = (0, text.find(query).unwrap() + replacement.len());
            assert_eq!(caret_of(shell.active_editor()), (caret, None), "{text:?}");
        }
    }

    #[test]
    fn replacing_all_keeps_the_same_text_selected() {
        // Regression (#331): what was selected with a double or triple click was only
        // selected from the clicked place on, or not at all. And with a change above and
        // below it (#281), any selection was gone, and the view went to the last change.
        use text_editor::{Action::Select, Motion};
        let selections = [
            (vec![CLICK_SELECTIONS[0].clone()], "two"),
            (vec![CLICK_SELECTIONS[1].clone()], "foo one two three"),
            (
                vec![CLICK_SELECTIONS[0].clone(), Select(Motion::End)],
                "two three",
            ),
            (vec![Select(Motion::Right), Select(Motion::Right)], "wo"),
            (vec![Select(Motion::Home)], "foo one t"),
        ];
        for text in [
            "foo\nfoo one two three\nfoo",
            "foo\rfoo one two three\rfoo",
            "\nfoo one two three\n",
        ] {
            for replacement in ["x", "longer"] {
                for (actions, selected) in &selections {
                    let mut shell = shell_to_replace(text, "foo", replacement);
                    shell.active_editor_mut().move_to(Cursor {
                        position: Position { line: 1, column: 9 },
                        selection: None,
                    });
                    for action in actions {
                        let _ = shell.update(Message::Edit(action.clone()));
                    }
                    assert_eq!(
                        shell.active_editor().selection().as_deref(),
                        Some(*selected)
                    );
                    let _ = shell.update(Message::ReplaceAll);
                    assert_eq!(
                        shell.active_editor().selection(),
                        Some(selected.replace("foo", replacement)),
                        "{actions:?} in {text:?}"
                    );
                    // The caret stays at the end where it was.
                    let (caret, anchor) = caret_of(shell.active_editor());
                    let backwards = matches!(actions[..], [Select(Motion::Home)]);
                    assert_eq!(Some(caret) < anchor, backwards, "{actions:?}");
                }
            }
        }
    }

    #[test]
    fn replacing_all_leaves_the_caret_at_its_end_of_a_clicked_selection() {
        // After a triple click the caret is where the user clicked, which can be the start of
        // what is selected. That does not make the selection a backwards one.
        use text_editor::{Action, Motion};
        for (click, actions, caret, anchor) in [
            ((1, 0), vec![Action::SelectLine], (1, 13), (1, 0)),
            ((1, 0), vec![Action::SelectWord], (1, 3), (1, 0)),
            // Upwards from the end of the word, so the caret is at the start.
            (
                (2, 5),
                vec![Action::SelectWord, Action::Select(Motion::Up)],
                (1, 7),
                (2, 4),
            ),
        ] {
            let mut shell = shell_to_replace("foo\none two three\none two three\nfoo", "foo", "x");
            let (line, column) = click;
            shell.active_editor_mut().move_to(Cursor {
                position: Position { line, column },
                selection: None,
            });
            for action in &actions {
                let _ = shell.update(Message::Edit(action.clone()));
            }
            let selected = shell.active_editor().selection();
            let _ = shell.update(Message::ReplaceAll);
            assert_eq!(shell.active_editor().selection(), selected, "{actions:?}");
            assert_eq!(
                caret_of(shell.active_editor()),
                (caret, Some(anchor)),
                "{actions:?}"
            );
        }
    }

    #[test]
    fn toggling_a_search_option_reaches_the_core() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("Foo foo")));
        let _ = shell.update(Message::ToggleFind);
        let _ = shell.update(Message::FindQueryChanged("foo".into()));
        assert_eq!(shell.core.find.count, 2); // case-insensitive
        let _ = shell.update(Message::ToggleOption(FindOption::CaseSensitive));
        assert_eq!(shell.core.find.count, 1);
    }

    #[test]
    fn opening_find_prefills_from_a_single_line_selection() {
        // When the find bar opens, text selected within one line becomes the search
        // text (#97 item 1). The search then covers the whole document, not just the
        // selection. Nothing has been searched for before, so the "foo" in the field
        // can only come from the selection.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Home,
        )));
        for _ in 0..3 {
            let _ = shell.update(Message::Edit(text_editor::Action::Select(
                text_editor::Motion::Right,
            )));
        }
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        assert!(shell.core.find.query.is_empty(), "no query before opening");
        let _ = shell.update(Message::ToggleFind);
        assert!(shell.core.find.open);
        // The text in the field comes from the selection...
        assert_eq!(shell.core.find.query, "foo");
        // ...and every occurrence counts, not just the selected one.
        assert_eq!(shell.core.find.count, 2);
        // Opening the bar has selected no other match (item 2).
        assert!(shell.core.find.current.is_none());
    }

    #[test]
    fn opening_find_takes_over_a_double_clicked_word() {
        // Regression (#220): the search text was not the word.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("foo bar foo")));
        shell.active_editor_mut().move_to(Cursor {
            position: Position { line: 0, column: 5 },
            selection: None,
        });
        let _ = shell.update(Message::Edit(text_editor::Action::SelectWord));
        let _ = shell.update(Message::ToggleFind);
        assert_eq!(shell.core.find.query, "bar");
        assert_eq!(shell.core.find.count, 1);
    }

    /// A double-click on the match that is selected selects it once more. That is what the
    /// user wants to search for now, also instead of a regular expression (#231, #307).
    #[test]
    fn ctrl_f_and_ctrl_h_take_over_a_double_click_on_the_match_and_not_the_match_alone() {
        use text_editor::Action;
        let click = || Action::Click(iced::Point::ORIGIN);
        let open = |shell: &mut Shell, field| {
            let _ = shell.update(Message::OpenFind(field));
            shell.core.find.query.clone()
        };
        for (actions, query) in [
            (vec![], "d.g"),
            (vec![click(), Action::SelectWord], "dog"),
            (vec![Action::SelectWord, Action::Scroll { lines: 1 }], "dog"),
            // After the click somewhere else, the user selects the match again, by dragging.
            (vec![click()], "dog"),
        ] {
            // Ctrl+H goes by the same rule as Ctrl+F (#508).
            for field in [FindField::Find, FindField::Replace] {
                let mut shell = shell_to_replace("cat dog cow dug", "d.g", "");
                let _ = shell.update(Message::ToggleOption(FindOption::Regex));
                let on_the_match = shell.active_editor().cursor();
                for action in &actions {
                    let _ = shell.update(Message::Edit(action.clone()));
                }
                shell.active_editor_mut().move_to(on_the_match);
                let selected = shell.active_editor().selection();
                assert_eq!(selected.as_deref(), Some("dog"), "{actions:?}");
                assert_eq!(
                    open(&mut shell, field),
                    query,
                    "{field:?} after {actions:?}"
                );
            }
        }

        // It still is after another tab, whatever was clicked or searched for there.
        for (in_the_other_tab, query) in [
            (vec![], "d.g"),
            (vec![Message::Edit(Action::SelectWord)], "d.g"),
            (vec![Message::FindQueryChanged("c.w".into())], "c.w"),
        ] {
            for field in [FindField::Find, FindField::Replace] {
                let mut shell = shell_to_replace("cat dog cow dug", "d.g", "");
                let _ = shell.update(Message::ToggleOption(FindOption::Regex));
                let _ = shell.update(Message::FindNext);
                let _ = shell.update(Message::NewTab);
                for message in &in_the_other_tab {
                    let _ = shell.update(message.clone());
                }
                let _ = shell.update(Message::TabSelected(0));
                let selected = shell.active_editor().selection();
                assert_eq!(selected.as_deref(), Some("dug"));
                let _ = shell.update(Message::Edit(Action::Scroll { lines: 1 }));
                assert_eq!(
                    open(&mut shell, field),
                    query,
                    "{field:?} after {in_the_other_tab:?}"
                );
                // What is double-clicked now is taken over again.
                let _ = shell.update(Message::Edit(Action::SelectWord));
                let selected = shell.active_editor().selection();
                assert_eq!(Some(open(&mut shell, field)), selected);
            }
        }

        // A text operation and `All` keep something selected, but the user has not selected it.
        let unindent = || Message::TabKeyPressed { shift: true };
        let upper = || Message::SelectTextOp("UPPERCASE".into());
        for (message, query, still) in [
            (unindent(), "d.g", "dog"),
            (upper(), "d.g", "DOG"),
            (Message::ReplaceAll, "c.w", "dog"),
        ] {
            for by_the_user in [false, true] {
                let mut shell = shell_to_replace("\tcat dog cow dug", "d.g", "X");
                let _ = shell.update(Message::ToggleOption(FindOption::Regex));
                let _ = shell.update(Message::NewTab);
                let _ = shell.update(Message::FindQueryChanged(query.into()));
                let _ = shell.update(Message::TabSelected(0));
                if by_the_user {
                    let _ = shell.update(Message::Edit(Action::SelectWord));
                }
                let _ = shell.update(message.clone());
                let selected = shell.active_editor().selection();
                assert_eq!(selected.as_deref(), Some(still), "{message:?}");
                let want = if by_the_user { still } else { query };
                assert_eq!(open(&mut shell, FindField::Find), want, "{message:?}");
            }
        }

        // After the last match, the new text is selected (#547). The user has not selected it,
        // until they double-click it.
        let mut shell = shell_to_replace("one cat two", "cat", "cow");
        let _ = shell.update(Message::ReplaceOne);
        let selected = shell.active_editor().selection();
        assert_eq!(selected.as_deref(), Some("cow"));
        assert_eq!(open(&mut shell, FindField::Replace), "cat");
        let _ = shell.update(Message::Edit(Action::SelectWord));
        let taken = shell.active_editor().selection();
        assert_eq!(Some(open(&mut shell, FindField::Find)), taken);

        // The next match is selected by the search again.
        let mut shell = shell_to_replace("cat dog cow dug", "d.g", "");
        let _ = shell.update(Message::ToggleOption(FindOption::Regex));
        let _ = shell.update(Message::Edit(Action::SelectWord));
        let _ = shell.update(Message::FindNext);
        assert_eq!(open(&mut shell, FindField::Find), "d.g");
    }

    /// `Next`, `Prev`, `Replace`, Ctrl+F and a text operation go by all that is selected after
    /// a double-click or a triple-click, also if Shift and an arrow key have changed it (#231,
    /// #307, #311).
    #[test]
    fn find_and_text_operations_go_by_what_was_selected_with_clicks() {
        use text_editor::{Action, Motion};
        let click = |actions: &[Action]| {
            let mut shell = shell_to_replace("a dog\na dog, b dog\na dog", "dog", "X");
            // Before the `g` of the first `dog` in the second line.
            shell.active_editor_mut().move_to(Cursor {
                position: Position { line: 1, column: 4 },
                selection: None,
            });
            for action in actions {
                let _ = shell.update(Message::Edit(action.clone()));
            }
            shell
        };
        let by = |motion| vec![Action::SelectWord, Action::Select(motion)];
        for (actions, selected, next, changed) in [
            (vec![Action::SelectWord], "dog", 15, "a DOG, b dog"),
            (by(Motion::Left), "do", 15, "a DOg, b dog"),
            (by(Motion::Right), "dog,", 15, "a DOG, b dog"),
            (by(Motion::WordRight), "dog, b", 15, "a DOG, B dog"),
            (by(Motion::End), "dog, b dog", 21, "a DOG, B DOG"),
            (by(Motion::Home), "a ", 8, "A dog, b dog"),
            (vec![Action::SelectLine], "a dog, b dog", 21, "A DOG, B DOG"),
        ] {
            let mut shell = click(&actions);
            let is_selected = |shell: &Shell| {
                let selection = shell.active_editor().selection();
                assert_eq!(selection.as_deref(), Some(selected), "{actions:?}");
            };
            is_selected(&shell);
            for (step, start) in [(Message::FindNext, next), (Message::FindPrev, 2)] {
                let _ = shell.update(step.clone());
                let found = shell.core.find.current.map(|m| m.start);
                assert_eq!(found, Some(start), "{step:?} after {actions:?}");
                shell = click(&actions);
            }
            let _ = shell.update(Message::ReplaceOne);
            let text = shell.core.active_doc().content();
            assert_eq!(text, "a dog\na X, b dog\na dog", "{actions:?}");

            let mut shell = click(&actions);
            let _ = shell.update(Message::OpenFind(FindField::Find));
            assert_eq!(shell.core.find.query, selected, "{actions:?}");
            is_selected(&shell);

            let mut shell = click(&actions);
            let _ = shell.update(Message::SelectTextOp("UPPERCASE".into()));
            let text = shell.core.active_doc().content();
            assert_eq!(text, format!("a dog\n{changed}\na dog"), "{actions:?}");
            let selection = shell.active_editor().selection();
            assert_eq!(selection, Some(selected.to_uppercase()), "{actions:?}");
        }
    }

    #[test]
    fn opening_find_ignores_a_multiline_selection() {
        // Only a selection *within one line* becomes the search text (#97 item 1). With
        // a selection over several lines, the field stays empty.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo")));
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert_eq!(
            shell.active_editor().selection().as_deref(),
            Some("one\ntwo")
        );
        let _ = shell.update(Message::ToggleFind);
        assert!(shell.core.find.open);
        assert!(
            shell.core.find.query.is_empty(),
            "a multi-line selection must not prefill"
        );
    }

    // ---- Status bar (#37) ----

    #[test]
    fn status_reports_the_caret_line_and_column() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        // Paste leaves the caret at the end of "three" on line 3.
        let s = shell.status();
        assert_eq!(s.line, 3);
        assert_eq!(s.column, 6); // after the 5 chars of "three"
        assert_eq!(s.selection, 0);
    }

    #[test]
    fn status_follows_go_to_line() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let _ = shell.update(Message::GoToInputChanged("2".into()));
        let _ = shell.update(Message::GoToSubmit);
        let s = shell.status();
        assert_eq!((s.line, s.column), (2, 1));
    }

    #[test]
    fn status_reports_the_selection_length() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("hello")));
        // Nothing is selected, so the number is 0, and `view` leaves out "Sel" (its
        // `if s.selection > 0`, #97 item 8, ADR-0059).
        assert_eq!(shell.status().selection, 0);
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let s = shell.status();
        assert_eq!(s.selection, 5);
        // The widget's own selected text has to agree.
        assert_eq!(
            shell
                .active_editor()
                .selection()
                .as_deref()
                .map(|t| t.chars().count()),
            Some(5)
        );
    }

    /// The two selections that come from a click (#220): a double-click selects a word, a
    /// triple-click a line.
    const CLICK_SELECTIONS: [text_editor::Action; 2] = [
        text_editor::Action::SelectWord,
        text_editor::Action::SelectLine,
    ];

    #[test]
    fn a_double_clicked_word_and_a_triple_clicked_line_count_in_the_status_bar() {
        // The caret goes to the end of the word (#307), or stays where it is in the line.
        for (select, (length, column)) in CLICK_SELECTIONS.into_iter().zip([(5, 6), (12, 2)]) {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste("one\nzwölf wörter")));
            shell.active_editor_mut().move_to(Cursor {
                position: Position { line: 1, column: 1 },
                selection: None,
            });
            let _ = shell.update(Message::Edit(select.clone()));
            let s = shell.status();
            assert_eq!(s.selection, length, "{select:?}");
            assert_eq!((s.line, s.column), (2, column), "{select:?}");
            // Moving the caret ends the selection, and with it the number.
            let _ = shell.update(Message::Edit(text_editor::Action::Move(
                text_editor::Motion::Right,
            )));
            assert_eq!(shell.status().selection, 0, "after {select:?}");
        }
    }

    #[test]
    fn status_reflects_language_eol_and_encoding_after_load() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\r\nok\r\n")));
        let s = shell.status();
        assert_eq!(s.language, "Rust");
        assert_eq!(s.eol, "CRLF");
        assert_eq!(s.encoding, "UTF-8");
    }

    // ---- Opening, reopening and converting encodings (#50, #59, #103) ----

    #[test]
    fn opening_utf16_le_bom_bytes_decodes_and_status_names_the_encoding() {
        let (mut shell, _) = Shell::new();
        // "hi" as UTF-16 LE with a byte-order mark.
        let bytes = vec![0xFF, 0xFE, b'h', 0x00, b'i', 0x00];
        let _ = shell.update(file_read("/tmp/u16.txt", read_as(bytes)));
        assert_eq!(shell.core.active_doc().content(), "hi");
        assert_eq!(shell.status().encoding, "UTF-16 LE");
        assert!(shell.error.is_none());
    }

    #[test]
    fn opening_non_utf8_bytes_opens_lossily_without_error() {
        let (mut shell, _) = Shell::new();
        // 0x92 is a curly apostrophe in Windows-1252, but on its own it is not valid
        // UTF-8. The file still has to open, without an error and not as a hex dump
        // (#59).
        let bytes = vec![b'i', b't', 0x92, b's'];
        let _ = shell.update(file_read("/tmp/win.txt", read_as(bytes)));
        assert!(
            shell.error.is_none(),
            "a non-UTF-8 file opens, never errors"
        );
        assert_eq!(shell.core.active_doc().content(), "it’s");
    }

    #[test]
    fn reloading_bytes_redecodes_the_active_tab_under_the_chosen_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.txt");
        std::fs::write(&path, "é").unwrap();
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path));
        assert_eq!(shell.core.active_doc().content(), "é");
        // The two bytes of the "é" in UTF-8 are two characters in Windows-1252. The app
        // reads the file again and replaces the text.
        update_and_finish(&mut shell, Message::ReopenAs("Windows-1252".into()));
        assert_eq!(shell.core.active_doc().content(), "Ã©");
        assert_eq!(shell.active_editor().text(), "Ã©");
        assert_eq!(shell.status().encoding, "Windows-1252");
    }

    // ---- Edits by the core, made in the buffer in place (#137) ----

    /// A buffer that holds `text`, with the caret at `line` and `column`.
    fn buffer_at(text: &str, (line, column): (usize, usize)) -> text_editor::Content {
        let mut content = content_of(text);
        content.move_to(Cursor {
            position: Position { line, column },
            selection: None,
        });
        content
    }

    fn caret_of(content: &text_editor::Content) -> ((usize, usize), Option<(usize, usize)>) {
        let c = content.cursor();
        (
            (c.position.line, c.position.column),
            c.selection.map(|p| (p.line, p.column)),
        )
    }

    fn core_edit(at: usize, removed: &str, inserted: &str) -> core::Edit {
        core::Edit {
            at,
            removed: removed.to_string(),
            inserted: inserted.to_string(),
        }
    }

    #[test]
    fn splicing_an_edit_rewrites_exactly_its_span() {
        // Replace over several lines, delete over several lines, insert lines:
        // afterwards the buffer holds exactly the core's text.
        let cases = [
            ("abc\ndef\nghi", core_edit(1, "bc\nd", "X")),
            ("abc\ndef\nghi", core_edit(2, "c\ndef\ng", "")),
            ("abc\ndef", core_edit(3, "", "\nnew\nlines")),
            ("abc", core_edit(0, "abc", "x\ny")),
            ("", core_edit(0, "", "fresh")),
            ("tab\tsé\nש", core_edit(4, "sé", "SÉ")),
        ];
        for (text, edit) in cases {
            let mut expected = text.to_string();
            edit.apply(&mut expected);
            let mut content = content_of(text);
            let (line, column) = core::find::line_col_of(&expected, edit.at);
            let start = Position { line, column };
            let removed_end = end_of(start, &edit.removed);
            splice_buffer(&mut content, start, removed_end, edit.inserted.clone());
            assert_eq!(content.text(), expected, "{edit:?} on {text:?}");
        }
    }

    #[test]
    fn splicing_an_edit_into_text_with_a_cr_follows_the_buffers_own_lines() {
        // The editor ends a line at a lone `\r`, and takes `\r\n` and `\n\r` as one
        // line ending each. So the place of the edit has to come from the buffer's own
        // lines. The core can end an edit in the middle of such a pair, where the caret
        // cannot be. Then the whole line ending is replaced (#153).
        let cases = [
            // Lone CRs (a CR-only file): the edit is on the editor's line 2.
            ("one\rtwo\rthree", core_edit(8, "three", "3")),
            // Removes the `\n` of a `\r\n`, so it begins inside the line ending.
            ("one\r\ntwo", core_edit(4, "\n", " ")),
            // Removes the `\r` of a `\r\n`, so it ends inside the line ending.
            ("one\r\ntwo", core_edit(3, "\r", "")),
            // Inserts between the two bytes of a `\n\r`.
            ("a\n\rb", core_edit(2, "", "X")),
            // Begins inside one `\r\n` and ends inside the next.
            ("a\r\n\r\nb", core_edit(2, "\n\r", "")),
            (
                "mixed\r\nendings\nhere\rand\n\rthere",
                core_edit(15, "here\rand", "H"),
            ),
            ("x\ry\rz", core_edit(1, "\r", "\n\r\n")),
        ];
        for (text, edit) in cases {
            let mut expected = text.to_string();
            edit.apply(&mut expected);
            let mut content = content_of(text);
            let (start, removed_end, inserted) = cr_edit_span(&content, &expected, edit.clone());
            splice_buffer(&mut content, start, removed_end, inserted);
            assert_eq!(content.text(), expected, "{edit:?} on {text:?}");
        }

        // The buffer's lines depend on how the text was typed, and not only on the
        // text. Enter at the start of "b" leaves `\r` and `\n` as two line endings. So
        // offset 2 begins a line here. If the buffer were built from "a\r\nb", offset 2
        // would be inside one `\r\n`.
        let mut content = buffer_at("a\rb", (1, 0));
        content.perform(text_editor::Action::Edit(text_editor::Edit::Enter));
        assert_eq!(content.text(), "a\r\nb");
        assert_eq!(content.line_count(), 3);
        let (start, removed_end, inserted) = cr_edit_span(&content, "a\rb", core_edit(2, "\n", ""));
        assert_eq!(
            (start, removed_end, inserted.as_str()),
            (
                Position { line: 1, column: 0 },
                Position { line: 2, column: 0 },
                ""
            )
        );
        splice_buffer(&mut content, start, removed_end, inserted);
        assert_eq!(content.text(), "a\rb");
    }

    #[test]
    fn a_rewrite_of_text_with_a_cr_is_spliced_in_place() {
        // The edit in place (#137) works for text with a `\r` too (#153), and the caret
        // keeps its place in the text.
        for (text, query, replacement, replaced, caret_after) in [
            ("one\rtwo\nthree", "three", "3", "one\rtwo\n3", (2, 1)),
            ("one\r\ntwo", "\n", " ", "one\r two", (1, 4)),
            // This leaves no `\r` in the document. The edit is still made in place.
            ("one\r\ntwo", "\r", "", "one\ntwo", (1, 3)),
        ] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste_exactly(text)));
            let _ = shell.update(Message::FindQueryChanged(query.into()));
            let _ = shell.update(Message::Edit(text_editor::Action::Move(
                text_editor::Motion::DocumentEnd,
            )));
            let _ = shell.update(Message::ReplaceQueryChanged(replacement.into()));
            let _ = shell.update(Message::ReplaceAll);
            assert_eq!(shell.core.active_doc().content(), replaced);
            assert_eq!(shell.active_editor().text(), replaced);
            assert_eq!(
                caret_of(shell.active_editor()),
                (caret_after, None),
                "{query:?} in {text:?}"
            );
            let _ = shell.update(Message::Undo);
            assert_eq!(shell.core.active_doc().content(), text);
            assert_eq!(shell.active_editor().text(), text);
        }
    }

    /// A shell with a file that has only `\r` as line endings, as on classic Mac OS
    /// (#153). Loading does not change them, so the core sees one line and the editor
    /// three.
    fn shell_with_cr_file() -> Shell {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(
            "/tmp/classic-mac.txt",
            read_as(b"one\rtwo\rthree"),
        ));
        assert_eq!(shell.active_editor().line_count(), 3);
        shell
    }

    /// The line, the column and the number of lines in the status bar.
    fn line_numbers(shell: &Shell) -> (usize, usize, usize) {
        let status = shell.status();
        (status.line, status.column, status.lines)
    }

    fn go_to(shell: &mut Shell, line: &str) {
        let _ = shell.update(Message::GoToInputChanged(line.into()));
        let _ = shell.update(Message::GoToSubmit);
    }

    #[test]
    fn the_status_bar_and_go_to_line_count_the_editors_lines_in_text_with_a_cr() {
        // Regression (#155): both counted lines at `\n` only, so this file had one line,
        // its end was in column 14, and going to line 2 led back to line 1.
        let mut shell = shell_with_cr_file();
        assert_eq!(line_numbers(&shell), (1, 1, 3));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentEnd,
        )));
        assert_eq!(line_numbers(&shell), (3, 6, 3));
        for (typed, line) in [("2", 2), ("0", 1), ("3", 3), ("1", 1), ("999", 3)] {
            go_to(&mut shell, typed);
            assert_eq!(line_numbers(&shell), (line, 1, 3), "go to {typed:?}");
        }
        let _ = shell.update(Message::Edit(paste("é!")));
        assert_eq!(shell.core.active_doc().content(), "one\rtwo\ré!three");
        assert_eq!(line_numbers(&shell), (3, 3, 3), "in characters, not bytes");

        // A `\n` ends a line as well, and one more at the end starts another.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentEnd,
        )));
        let _ = shell.update(Message::Edit(paste("\nfour\n")));
        assert_eq!(line_numbers(&shell), (5, 1, 5));
        go_to(&mut shell, "4");
        assert_eq!(line_numbers(&shell), (4, 1, 5));
        assert_eq!(caret_of(shell.active_editor()), ((3, 0), None));
    }

    #[test]
    fn line_numbers_follow_the_editor_where_the_text_alone_does_not_tell() {
        // Enter right behind a `\r` leaves two endings and an empty line in the editor
        // (#155). The same text from a file has two lines (ADR-0027).
        let mut shell = shell_with_cr_file();
        go_to(&mut shell, "2");
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(
            text_editor::Edit::Enter,
        )));
        assert_eq!(shell.core.active_doc().content(), "one\r\ntwo\rthree");
        assert_eq!(line_numbers(&shell), (3, 1, 4));
        go_to(&mut shell, "2");
        assert_eq!(line_numbers(&shell), (2, 1, 4));
        go_to(&mut shell, "3");
        assert_eq!(line_numbers(&shell), (3, 1, 4));
        let _ = shell.update(Message::Edit(paste("X")));
        assert_eq!(shell.core.active_doc().content(), "one\r\nXtwo\rthree");
    }

    #[test]
    fn finding_in_text_with_a_cr_selects_the_match_and_typing_replaces_it() {
        // Regression (#153): by the core's lines, which only end at `\n`, the selection
        // went to (0, 8)..(0, 13). That is past the end of the editor's line "one", and
        // the next key press panicked inside cosmic-text.
        let mut shell = shell_with_cr_file();
        let _ = shell.update(Message::FindQueryChanged("three".into()));
        let _ = shell.update(Message::FindNext);
        assert_eq!(caret_of(shell.active_editor()), ((2, 5), Some((2, 0))));
        assert_eq!(shell.active_editor().selection().as_deref(), Some("three"));
        assert_eq!(shell.status().selection, 5);
        let _ = shell.update(Message::Edit(paste("3")));
        assert_eq!(shell.core.active_doc().content(), "one\rtwo\r3");
        assert_eq!(shell.active_editor().text(), "one\rtwo\r3");
    }

    #[test]
    fn a_text_operation_on_a_selection_in_text_with_a_cr_changes_the_selected_text() {
        // Regression (#153): the selection (1, 0)..(1, 3) went through the core's line
        // index, which has no line 1 here, and UPPERCASE changed "one" instead.
        let mut shell = shell_with_cr_file();
        let at = |line, column| Position { line, column };
        shell.active_editor_mut().move_to(Cursor {
            position: at(1, 3),
            selection: Some(at(1, 0)),
        });
        let _ = shell.update(Message::SelectTextOp("UPPERCASE".into()));
        assert_eq!(shell.core.active_doc().content(), "one\rTWO\rthree");
        assert_eq!(shell.active_editor().text(), "one\rTWO\rthree");
    }

    #[test]
    fn a_text_operation_changes_only_the_word_or_line_that_was_clicked() {
        // Regression (#220): the caret and the other end of such a selection are the same
        // place, so it counted as empty, and the operation changed the whole text. In a
        // file with `\r` as its line ending, the places come from the editor's own lines
        // (#153).
        let lf = "one two three\nfour five\nsix";
        for text in [lf.to_string(), lf.replace('\n', "\r")] {
            for (select, changed) in CLICK_SELECTIONS.into_iter().zip(["FIVE", "FOUR FIVE"]) {
                let (mut shell, _) = Shell::new();
                let _ = shell.update(file_read("/tmp/words.txt", read_as(text.clone())));
                shell.active_editor_mut().move_to(Cursor {
                    position: Position { line: 1, column: 7 },
                    selection: None,
                });
                let _ = shell.update(Message::Edit(select));
                assert_eq!(shell.status().selection, changed.len(), "in {text:?}");
                let _ = shell.update(Message::SelectTextOp("UPPERCASE".into()));
                let want = text.replace(&changed.to_lowercase(), changed);
                assert_eq!(shell.core.active_doc().content(), want);
                assert_eq!(shell.active_editor().text(), want);
                // The changed text is selected again.
                assert_eq!(shell.active_editor().selection().as_deref(), Some(changed));
                assert_eq!(shell.status().selection, changed.len());
            }
        }
    }

    proptest::proptest! {
        /// The lines of an operation are those that the editor shows for a file with
        /// this text, whatever is selected in it. A line that is removed takes its own
        /// ending with it (ADR-0223). The line with the `z` is never removed, so the
        /// rules for the end of a text (ADR-0146) do not come into it.
        #[test]
        fn a_line_operation_sees_the_lines_the_editor_shows(
            text in "[ab \n\r]{0,10}z(\n|\r|\r\n|\n\r)?",
        ) {
            use crate::core::textops::{TextOp, apply_to};
            let editor = content_of(&text);
            let lines: Vec<_> = editor.lines().map(|l| (l.text, l.ending.as_str())).collect();
            let places: Vec<Position> = (0..lines.len())
                .flat_map(|line| (0..=lines[line].0.len()).map(move |column| Position { line, column }))
                .collect();
            for (i, from) in places.iter().enumerate() {
                for to in &places[i + 1..] {
                    // Nothing is selected in a line that the selection only touches at
                    // its start (#227).
                    let end = if to.column == 0 { to.line } else { to.line + 1 };
                    let selected = &lines[from.line..end];
                    let mut seen = std::collections::HashSet::new();
                    for (op, changed) in [
                        (
                            TextOp::ReverseLines,
                            selected
                                .iter()
                                .rev()
                                .zip(selected)
                                .map(|((text, _), (_, ending))| (text.clone(), *ending))
                                .collect(),
                        ),
                        (
                            TextOp::RemoveDuplicateLines,
                            selected.iter().filter(|line| seen.insert(&line.0)).cloned().collect(),
                        ),
                        (
                            TextOp::RemoveBlankLines,
                            selected.iter().filter(|line| !line.0.trim().is_empty()).cloned().collect::<Vec<_>>(),
                        ),
                    ] {
                        let want: String = [&lines[..from.line], &changed, &lines[end..]]
                            .concat()
                            .iter()
                            .flat_map(|(text, ending)| [text.as_ref(), *ending])
                            .collect();
                        let selection = (editor.offset_of(*from), editor.offset_of(*to));
                        let got = apply_to(&text, op, selection).content;
                        proptest::prop_assert_eq!(got, want, "{:?} from {:?} to {:?}", op, from, to);
                    }
                }
            }
        }
    }

    #[test]
    fn a_line_operation_keeps_whole_lines_selected_for_the_next_one() {
        // Regression (#227): Shift+Down twice selects two lines and ends at the start of
        // the third, which was sorted too. The second operation has to work on the same
        // two lines.
        for ending in ["\n", "\r"] {
            // With `\r`, the operations saw one line only (#235).
            let (mut shell, _) = Shell::new();
            let text = format!("z{ending}b{ending}a");
            let _ = shell.update(Message::Edit(paste(&text)));
            shell.active_editor_mut().move_to(Cursor {
                position: Position { line: 0, column: 0 },
                selection: None,
            });
            for _ in 0..2 {
                let _ = shell.update(Message::Edit(text_editor::Action::Select(
                    text_editor::Motion::Down,
                )));
            }
            for (label, first, second) in
                [("Sort Lines A→Z", "b", "z"), ("Reverse Lines", "z", "b")]
            {
                let _ = shell.update(Message::SelectTextOp(label.into()));
                let changed = format!("{first}{ending}{second}{ending}a");
                assert_eq!(shell.core.active_doc().content(), changed);
                assert_eq!(shell.active_editor().text(), changed);
                assert_eq!(caret_of(shell.active_editor()), ((2, 0), Some((0, 0))));
            }
        }
    }

    #[test]
    fn a_text_operation_leaves_the_caret_in_the_line_with_the_same_number() {
        // Regression (#344): with a change above and below the caret, it went to the last
        // change, and the view with it. The `|` is the caret.
        for ending in ["\n", "\r"] {
            for (label, before, after) in [
                ("Trim Trailing Whitespace", "a  \nb |c  \nd  ", "a\nb |c\nd"),
                ("UPPERCASE", "a\nb |c\nd", "A\nB |C\nD"),
                ("Tabs → Spaces", "\ta\n\tb|c\n\td", "    a\n    b|c\n    d"),
                ("Sort Lines A→Z", "d\né|c\nbbb\na", "a\nb|bb\nd\néc"),
                ("Reverse Lines", "a\nbc|d\ne\nf", "f\ne|\nbcd\na"),
                ("Remove Blank Lines", "a\n\nb|\nc\nd\n", "a\nb\nc|\nd\n"),
            ] {
                let before = before.replace('\n', ending);
                let (mut shell, _) = Shell::new();
                let _ = shell.update(file_read(
                    "/tmp/lines.txt",
                    read_as(before.replace('|', "")),
                ));
                let editor = shell.active_editor_mut();
                let (position, _) = editor.position_of(before.find('|').unwrap());
                editor.move_to(Cursor {
                    position,
                    selection: None,
                });
                let _ = shell.update(Message::SelectTextOp(label.into()));
                let editor = shell.active_editor();
                let mut text = editor.text();
                text.insert(editor.offset_of(editor.cursor().position), '|');
                assert_eq!(text, after.replace('\n', ending), "{label}");
                assert_eq!(editor.cursor().selection, None);
            }
        }
    }

    #[test]
    fn a_word_selection_made_longer_with_the_keyboard_counts_in_full() {
        // Shift and an arrow key after a double-click go on from the end of the word (#311).
        // The start of the selection is on another line than the caret here.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one two\nseventh four")));
        shell.active_editor_mut().move_to(Cursor {
            position: Position { line: 0, column: 5 },
            selection: None,
        });
        let _ = shell.update(Message::Edit(text_editor::Action::SelectWord));
        let _ = shell.update(Message::Edit(text_editor::Action::Select(
            text_editor::Motion::Down,
        )));
        let selected = shell.active_editor().selection().expect("a selection");
        assert_eq!(selected, "two\nseventh");
        assert_eq!(shell.status().selection, selected.len());
        let _ = shell.update(Message::SelectTextOp("UPPERCASE".into()));
        assert_eq!(shell.core.active_doc().content(), "one TWO\nSEVENTH four");
    }

    #[test]
    fn bracket_highlights_in_text_with_a_cr_land_on_the_editors_lines() {
        // Regression (#153): the brackets were placed by the core's line index, on line
        // 0 and past the end of "one".
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\r(a)")));
        shell.active_editor_mut().move_to(Cursor {
            position: Position { line: 1, column: 0 },
            selection: None,
        });
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Right,
        )));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Left,
        )));
        assert_eq!(
            shell.active_bracket(),
            Some(BracketHighlight {
                here: Position { line: 1, column: 0 },
                partner: Some(Position { line: 1, column: 2 }),
            })
        );
    }

    #[test]
    fn a_caret_revealed_inside_a_two_byte_ending_lands_on_the_next_line() {
        // Search for the start of a line in "a\n\rb". For the core, line 2 begins between
        // the `\n` and the `\r` of one `\n\r`, where the caret cannot be. A caret goes
        // forward, to the line that begins there (#153).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("a\n\rb")));
        assert_eq!(shell.active_editor().line_count(), 2);
        let _ = shell.update(Message::ToggleOption(core::FindOption::Regex));
        let _ = shell.update(Message::FindQueryChanged("^".into()));
        let _ = shell.update(Message::FindNext);
        assert_eq!(caret_of(shell.active_editor()), ((0, 0), None));
        let _ = shell.update(Message::FindNext);
        assert_eq!(caret_of(shell.active_editor()), ((1, 0), None));
        let _ = shell.update(Message::Edit(paste("X")));
        assert_eq!(shell.core.active_doc().content(), "a\n\rXb");
        assert_eq!(shell.active_editor().text(), "a\n\rXb");
    }

    #[test]
    fn a_selection_revealed_across_a_two_byte_ending_covers_the_whole_ending() {
        // Finding the `\n` of a `\r\n` reveals offsets 4..5, which begin inside the
        // line ending. The start of a selection goes back, so the selection covers the
        // match by taking the whole line ending (#153).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste_exactly("one\r\ntwo")));
        assert_eq!(shell.core.active_doc().content(), "one\r\ntwo");
        let _ = shell.update(Message::FindQueryChanged("\n".into()));
        let _ = shell.update(Message::FindNext);
        assert_eq!(caret_of(shell.active_editor()), ((1, 0), Some((0, 3))));
    }

    #[test]
    fn a_selection_that_begins_or_ends_inside_a_two_byte_ending_covers_it() {
        // Without the "X" in the middle, the `\r` and the `\n` are one line ending, and the
        // selection begins or ends between the two. The ending must not be lost then, at
        // whichever end the caret is.
        for (from, to, selected) in [((1, 1), (2, 3), "\ntwo"), ((0, 2), (1, 0), "one\n")] {
            for (caret, anchor) in [(from, to), (to, from)] {
                let mut shell = shell_to_replace("X one\rX\ntwo X", "X", "");
                let at = |(line, column)| Position { line, column };
                shell.active_editor_mut().move_to(Cursor {
                    position: at(caret),
                    selection: Some(at(anchor)),
                });
                let selection = |shell: &Shell| shell.active_editor().selection();
                assert_eq!(selection(&shell).as_deref(), Some(selected));
                let _ = shell.update(Message::ReplaceAll);
                assert_eq!(shell.active_editor().text(), " one\r\ntwo ");
                assert_eq!(
                    selection(&shell).as_deref(),
                    Some(selected),
                    "caret {caret:?}"
                );
            }
        }
    }

    #[test]
    fn a_redo_after_a_reveal_inserts_without_eating_the_revealed_selection() {
        // Found by `buffer_sync` (#137). Replacing one match selects the new text. The
        // redo after it only inserts something: a caret without a selection goes to the
        // place, and the text is pasted. But `move_to` in the editor kept the anchor of
        // the old selection, so the paste also replaced the selected "\n". The buffer
        // then said " " and the core "\n ".
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("\n")));
        let _ = shell.update(Message::Edit(paste(" ")));
        let _ = shell.update(Message::Undo);
        let _ = shell.update(Message::FindQueryChanged("\n".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("\n".into()));
        let _ = shell.update(Message::ReplaceOne);
        let _ = shell.update(Message::Redo);
        assert_eq!(shell.core.active_doc().content(), "\n ");
        assert_eq!(shell.active_editor().text(), "\n ");
    }

    #[test]
    fn go_to_line_over_a_selection_leaves_a_bare_caret() {
        // Go to line sets only a caret (#137). The old anchor must not stay behind.
        // Otherwise the selection would run on to the new line, and the next key press
        // would replace all of it.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("abc\ndef\nghi")));
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentStart,
        )));
        let _ = shell.update(Message::Edit(text_editor::Action::Select(
            text_editor::Motion::Right,
        )));
        assert_eq!(shell.active_editor().selection().as_deref(), Some("a"));
        let _ = shell.update(Message::GoToInputChanged("3".into()));
        let _ = shell.update(Message::GoToSubmit);
        assert_eq!(caret_of(shell.active_editor()), ((2, 0), None));
        let _ = shell.update(Message::Edit(paste("X")));
        assert_eq!(shell.active_editor().text(), "abc\ndef\nXghi");
        assert_eq!(shell.core.active_doc().content(), "abc\ndef\nXghi");
    }

    #[test]
    fn undo_redo_on_a_large_document_does_not_rebuild_the_buffer() {
        // Cost pin (#137). If the editor's text were built again, cosmic-text would shape
        // every line for each undo, as it does once while the file loads: over a second in
        // a debug build. In place, an undo and a redo take less than a millisecond. Other
        // programs can slow them down, so the fastest round counts, and loading on the same
        // machine is the measure (#474).
        let text: String = (0..10_000).map(|i| format!("line number {i}\n")).collect();
        let (mut shell, _) = Shell::new();
        let started = std::time::Instant::now();
        let _ = shell.update(file_read("/tmp/ten-thousand.txt", read_as(text)));
        let loading = started.elapsed();
        let _ = shell.update(Message::Edit(paste("edited ")));
        let rounds = (0..10).map(|_| {
            let started = std::time::Instant::now();
            let _ = shell.update(Message::Undo);
            let _ = shell.update(Message::Redo);
            started.elapsed()
        });
        let fastest = rounds.min().expect("ten rounds");
        assert!(
            fastest * 100 < loading,
            "an undo and a redo took {fastest:?}, and loading the text {loading:?}"
        );
        assert_eq!(
            shell.active_editor().text(),
            shell.core.active_doc().content()
        );
    }

    mod buffer_sync {
        //! Invalidation pin for the edits made in the buffer in place (#137). After any
        //! sequence of typing, moving the caret, undo, redo, replacing and text
        //! operations, the editor buffer holds exactly the document's text.
        //! The selection that the shell works out is the text that the editor copies (#220).
        //! The status bar and Go to line count the lines that the editor shows (#155).
        use super::*;
        use proptest::prelude::*;

        #[derive(Debug, Clone)]
        enum Op {
            Type(String),
            Move(text_editor::Motion),
            Select(text_editor::Motion),
            SelectWord,
            SelectLine,
            SelectAll,
            Backspace,
            Delete,
            Enter,
            Undo,
            Redo,
            ReplaceAll(String, String),
            ReplaceOne(String, String),
            FindNext(String),
            GoTo(usize),
            Transform(&'static str),
            /// Tab, or Shift+Tab for `true`.
            TabKey(bool),
        }

        fn motion() -> impl Strategy<Value = text_editor::Motion> {
            use text_editor::Motion::*;
            prop_oneof![
                Just(Left),
                Just(Right),
                Just(Up),
                Just(Down),
                Just(WordLeft),
                Just(WordRight),
                Just(Home),
                Just(End),
                Just(DocumentStart),
                Just(DocumentEnd),
            ]
        }

        fn op() -> impl Strategy<Value = Op> {
            // Mostly ASCII, line breaks, `\r`s and tabs, and some characters that are
            // longer than a byte or run from right to left. The `\r`s give every line
            // ending that the editor knows (`\n`, `\r`, `\r\n`, `\n\r`). With Enter and
            // pastes next to them, the buffer gets lines that it would not have if it
            // were built from its text (#153).
            let text = "[ab \n\r\t]{0,6}|[aé ש\n\r]{0,4}";
            let query = "[ab]{1,2}|\n|\r|\r\n";
            prop_oneof![
                text.prop_map(Op::Type),
                motion().prop_map(Op::Move),
                motion().prop_map(Op::Select),
                Just(Op::SelectWord),
                Just(Op::SelectLine),
                Just(Op::SelectAll),
                Just(Op::Backspace),
                Just(Op::Delete),
                Just(Op::Enter),
                Just(Op::Undo),
                Just(Op::Redo),
                (query, text).prop_map(|(q, r)| Op::ReplaceAll(q, r)),
                (query, text).prop_map(|(q, r)| Op::ReplaceOne(q, r)),
                query.prop_map(Op::FindNext),
                (1usize..8).prop_map(Op::GoTo),
                prop_oneof![
                    Just("Sort Lines A→Z"),
                    Just("Reverse Lines"),
                    Just("Remove Duplicate Lines"),
                    Just("Remove Blank Lines"),
                    Just("UPPERCASE"),
                    Just("Trim Trailing Whitespace"),
                ]
                .prop_map(Op::Transform),
                any::<bool>().prop_map(Op::TabKey),
            ]
        }

        fn run(shell: &mut Shell, op: Op) {
            let messages = match op {
                Op::Type(s) => vec![Message::Edit(paste_exactly(&s))],
                Op::Move(m) => vec![Message::Edit(text_editor::Action::Move(m))],
                Op::Select(m) => vec![Message::Edit(text_editor::Action::Select(m))],
                Op::SelectWord => vec![Message::Edit(text_editor::Action::SelectWord)],
                Op::SelectLine => vec![Message::Edit(text_editor::Action::SelectLine)],
                Op::SelectAll => vec![Message::Edit(text_editor::Action::SelectAll)],
                Op::Backspace => vec![Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Backspace,
                ))],
                Op::Delete => vec![Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Delete,
                ))],
                Op::Enter => vec![Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Enter,
                ))],
                Op::Undo => vec![Message::Undo],
                Op::Redo => vec![Message::Redo],
                Op::ReplaceAll(q, r) => vec![
                    Message::FindQueryChanged(q),
                    Message::ReplaceQueryChanged(r),
                    Message::ReplaceAll,
                ],
                Op::ReplaceOne(q, r) => vec![
                    Message::FindQueryChanged(q),
                    Message::ReplaceQueryChanged(r),
                    Message::ReplaceOne,
                ],
                Op::FindNext(q) => vec![Message::FindQueryChanged(q), Message::FindNext],
                Op::GoTo(line) => vec![
                    Message::GoToInputChanged(line.to_string()),
                    Message::GoToSubmit,
                ],
                Op::Transform(label) => vec![Message::SelectTextOp(label.to_string())],
                Op::TabKey(shift) => vec![Message::TabKeyPressed { shift }],
            };
            for message in messages {
                let _ = shell.update(message);
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]
            #[test]
            fn the_buffer_always_holds_the_documents_text(
                // Enough lines for the text operations to change something.
                start in "[ab \n\r]{0,20}",
                ops in prop::collection::vec(op(), 1..24),
            ) {
                let (mut shell, _) = Shell::new();
                run(&mut shell, Op::Type(start));
                for op in ops {
                    let shown = format!("{op:?}");
                    let went_to = if let Op::GoTo(line) = op { Some(line) } else { None };
                    run(&mut shell, op);
                    let doc = shell.core.active_doc();
                    let editor = shell.active_editor();
                    let text = editor.text();
                    prop_assert_eq!(&text, doc.content(), "after {}", shown);
                    // The caret has to give an offset in the core's text that splits
                    // its line just where the caret does, and that offset has to give
                    // the same position again (#153).
                    let caret = editor.cursor().position;
                    let offset = doc_offset(doc, editor, caret);
                    let line = editor.line(caret.line).expect("the caret's line");
                    prop_assert!(text.is_char_boundary(offset), "after {}", shown);
                    prop_assert!(text[..offset].ends_with(&line.text[..caret.column]), "after {}", shown);
                    prop_assert!(text[offset..].starts_with(&line.text[caret.column..]), "after {}", shown);
                    let column = line.text[..caret.column].chars().count();
                    prop_assert_eq!(
                        line_numbers(&shell),
                        (caret.line + 1, column + 1, editor.line_count()),
                        "after {}", shown
                    );
                    if let Some(line) = went_to {
                        let line = line.min(editor.line_count()) - 1;
                        prop_assert_eq!(caret, Position { line, column: 0 }, "after {}", shown);
                    }
                    prop_assert_eq!(
                        editor_position(doc, editor, offset, Round::Forward),
                        caret,
                        "after {}", shown
                    );
                    // What counts as selected is the text that the editor would copy
                    // (#220). It copies every line ending as `\n`, so with a `\r` in
                    // the text, compare without the line endings.
                    let breaks: &[char] = if doc.has_cr() { &['\r', '\n'] } else { &[] };
                    let (_, selection) = caret_and_selection(doc, editor);
                    let selected = selection.map_or("", |(start, end)| &text[start..end]);
                    let no_breaks = |s: &str| s.replace(breaks, "");
                    prop_assert_eq!(
                        no_breaks(selected),
                        no_breaks(&editor.selection().unwrap_or_default()),
                        "after {}", shown
                    );
                }
            }
        }

        #[derive(Debug, Clone)]
        enum TabOp {
            /// The file of one tab is read again, after a change by another program if
            /// `disk`, and as "Reopen as…" reads it otherwise.
            Reload {
                tab: usize,
                text: String,
                disk: bool,
            },
            Select(usize),
            Close(usize),
            InTheActiveTab(Op),
        }

        fn tab_op() -> impl Strategy<Value = TabOp> {
            prop_oneof![
                (0usize..4, "[ab \n\r]{0,8}", any::<bool>())
                    .prop_map(|(tab, text, disk)| TabOp::Reload { tab, text, disk }),
                (0usize..4).prop_map(TabOp::Select),
                (0usize..4).prop_map(TabOp::Close),
                op().prop_map(TabOp::InTheActiveTab),
            ]
        }

        /// The caret of each tab's buffer.
        fn carets(shell: &Shell) -> HashMap<TabId, Position> {
            let buffers = shell.editors.iter();
            buffers.map(|(id, c)| (*id, c.cursor().position)).collect()
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]
            #[test]
            fn every_tabs_buffer_holds_its_documents_text(
                ops in prop::collection::vec(tab_op(), 1..16),
            ) {
                // A file may be read again while its tab is in the background (#143).
                let (mut shell, _) = Shell::new();
                for name in ["a", "b", "c"] {
                    open_file(&mut shell, &format!("/tmp/{name}.txt"), "one\ntwo");
                }
                for op in ops {
                    let shown = format!("{op:?}");
                    let before = carets(&shell);
                    let pick = |tab: usize| &shell.core.docs[tab % shell.core.docs.len()];
                    // The one tab whose caret may move.
                    let moved = match op {
                        TabOp::Reload { tab, text, disk } => {
                            let doc = pick(tab);
                            let (id, path) = (doc.id, doc.path.clone());
                            if let Some(path) = path {
                                let path = path.to_str().expect("a path of this test");
                                let _ = shell.update(reload_result(id, path, &text, disk));
                            }
                            Some(id)
                        }
                        TabOp::Select(tab) => {
                            let _ = shell.update(Message::TabSelected(tab));
                            None
                        }
                        TabOp::Close(tab) => {
                            let id = pick(tab).id;
                            let _ = shell.update(Message::TabClosed(id));
                            let choice = CloseChoice::Discard;
                            let _ = shell.update(Message::CloseChoiceMade { id, choice });
                            None
                        }
                        TabOp::InTheActiveTab(op) => {
                            let id = shell.core.active_doc().id;
                            run(&mut shell, op);
                            Some(id)
                        }
                    };
                    prop_assert_eq!(shell.editors.len(), shell.core.docs.len(), "after {}", shown);
                    for doc in &shell.core.docs {
                        let buffer = &shell.editors[&doc.id];
                        prop_assert_eq!(buffer.text(), doc.content(), "after {}", shown);
                        if let Some(caret) = before.get(&doc.id)
                            && moved != Some(doc.id)
                        {
                            prop_assert_eq!(buffer.cursor().position, *caret, "after {}", shown);
                        }
                    }
                }
            }
        }
    }

    /// The result of a reload (if `disk`) or a reopen for tab `id`, whose file is at
    /// `path`, as the reading in the background delivers it.
    fn reload_result(id: TabId, path: &str, bytes: &str, disk: bool) -> Message {
        let decode = if disk {
            core::Decode::Keep(core::FileEncoding::default())
        } else {
            core::Decode::Strict(core::FileEncoding::default())
        };
        file_read_again(id, path, decode, read_as(bytes))
    }

    #[test]
    fn a_reload_that_lands_after_a_tab_switch_rebuilds_the_reloaded_tabs_buffer() {
        // The file for a reload (#51) or a reopen (#50) can arrive after the user has
        // switched tabs (#143). Then the buffer of the reloaded tab A has to be built
        // again, not that of the active tab B. Otherwise B's caret would jump to the
        // top and A would keep its old text. The first key press in A would then send
        // that old text to the core and undo the reload without telling anyone.
        for disk in [true, false] {
            let (mut shell, _) = Shell::new();
            let a = open_file(&mut shell, "/tmp/a.txt", "old a");
            let _ = shell.update(Message::NewTab);
            let _ = shell.update(Message::Edit(paste("bbb\nccc")));
            let b_caret = shell.active_editor().cursor().position;
            assert_eq!((b_caret.line, b_caret.column), (1, 3));

            let _ = shell.update(reload_result(a, "/tmp/a.txt", "new a", disk));
            assert_eq!(shell.core.docs[0].content(), "new a", "disk = {disk}");
            // Without a fingerprint, the next change to the file would go unnoticed.
            assert!(shell.core.docs[0].disk_meta().is_some(), "disk = {disk}");
            let b_after = shell.active_editor().cursor().position;
            assert_eq!(
                (b_after.line, b_after.column),
                (1, 3),
                "the active tab B is left alone (disk = {disk})"
            );
            assert_eq!(shell.active_editor().text(), "bbb\nccc");

            let _ = shell.update(Message::TabSelected(0));
            assert_eq!(shell.active_editor().text(), "new a", "disk = {disk}");
            let _ = shell.update(Message::Edit(paste("!")));
            assert_eq!(
                shell.core.active_doc().content(),
                "!new a",
                "typing in A keeps the reload (disk = {disk})"
            );
            assert_eq!(shell.core.active_doc().id, a);
        }
    }

    #[test]
    fn a_reload_puts_the_caret_at_the_start() {
        // Also when the file holds the same text as before.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "one\ntwo");
        for text in ["one\ntwo", "other"] {
            let end = text_editor::Motion::DocumentEnd;
            let _ = shell.update(Message::Edit(text_editor::Action::Move(end)));
            assert_ne!(caret_of(shell.active_editor()).0, (0, 0));
            let _ = shell.update(reload_result(id, "/tmp/a.txt", text, true));
            assert_eq!(caret_of(shell.active_editor()), ((0, 0), None), "{text:?}");
        }
    }

    #[test]
    fn a_reload_for_a_tab_closed_meanwhile_touches_no_buffer() {
        // The tab was closed before its file arrived. The file is ignored, and no buffer
        // is built for it or in place of another.
        let (mut shell, _) = Shell::new();
        let a = open_file(&mut shell, "/tmp/a.txt", "a");
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("b")));
        let _ = shell.update(close_tab(&shell, 0));
        assert_eq!(shell.core.docs.len(), 1);
        let caret = shell.active_editor().cursor().position;
        assert_eq!((caret.line, caret.column), (0, 1));
        let _ = shell.update(reload_result(a, "/tmp/a.txt", "late", true));
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.active_editor().text(), "b");
        let after = shell.active_editor().cursor().position;
        assert_eq!(
            (after.line, after.column),
            (0, 1),
            "the surviving tab's buffer was not rebuilt"
        );
        assert_eq!(shell.editors.len(), 1, "no buffer for the closed tab");
    }

    /// A shell with two tabs, the file at `path` and an active blank one. The first tab's
    /// file was read again and is large now, so the shell asks before it loads it. Only a
    /// test that says yes needs a real file there.
    fn asking_to_load_again(path: &str, disk: bool) -> (Shell, TabId) {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path, "small");
        let _ = shell.update(Message::NewTab);
        let big = "a".repeat(LARGE_FILE_LINE_BYTES);
        let _ = shell.update(reload_result(id, path, &big, disk));
        (shell, id)
    }

    #[test]
    fn reading_an_open_file_again_asks_first_if_it_is_large() {
        // Shaping a large file blocks the window for seconds, no matter why it is read
        // (#236). `Load anyway` replaces the text of the tab that asked for it, which is
        // not the active one here, and opens no other tab. The file has changed once more
        // by then, and the tab gets that text (#210).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grown.log");
        let newer = "b".repeat(LARGE_FILE_LINE_BYTES);
        std::fs::write(&path, &newer).expect("write the file");
        for disk in [true, false] {
            let (mut shell, id) = asking_to_load_again(path.to_str().unwrap(), disk);
            assert_eq!(queued(&shell), [path.as_path()], "disk = {disk}");
            assert_eq!(shell.core.docs[0].content(), "small", "disk = {disk}");

            let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
            assert!(shell.asks_to_load().is_empty());
            assert_eq!(shell.core.docs.len(), 2, "disk = {disk}");
            let doc = &shell.core.docs[0];
            assert_eq!(doc.id, id);
            assert!(doc.content() == newer, "disk = {disk}");
            assert_eq!(
                doc.disk_meta(),
                Some(&watch::fingerprint(&path, newer.as_bytes())),
                "the next change is compared with the text in the tab (disk = {disk})"
            );
            assert_eq!(shell.editors[&id].text(), doc.content());
            assert_eq!(shell.core.active_doc().content(), "");
        }
    }

    #[test]
    fn saving_a_tab_withdraws_the_question_about_loading_it_again() {
        // Whether the tab was saved to its file or under another name, it has the text of
        // its file now (#236). The question has no point any more, and it names the old
        // file.
        for path in ["/tmp/grown.log", "/tmp/other.log"] {
            let (mut shell, id) = asking_to_load_again("/tmp/grown.log", true);
            let question = front_id(&shell);
            let _ = shell.update(file_read(
                "/tmp/new.log",
                read_as("b".repeat(LARGE_FILE_LINE_BYTES)),
            ));
            let _ = shell.update(Message::TabSelected(0));
            let _ = shell.update(Message::Edit(paste("mine ")));
            saved(&mut shell, id, path, changed_meta());
            assert_eq!(
                queued(&shell),
                [Path::new("/tmp/new.log")],
                "saved to {path}: only the question about the other file stays"
            );
            // A late click on the question changes nothing either.
            let _ = shell.update(Message::LoadConfirmed(question));
            assert_eq!(shell.core.active_doc().content(), "mine small");
        }
    }

    #[test]
    fn a_file_that_arrives_after_its_tab_was_saved_under_another_name_is_ignored() {
        // The file is read in the background, and that can take a while. If it were
        // loaded, or asked about, the tab of b.txt would get the text of a.txt (#236).
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "mine");
        saved(&mut shell, id, "/tmp/b.txt", changed_meta());
        for text in ["old".to_string(), "a".repeat(LARGE_FILE_LINE_BYTES)] {
            let _ = shell.update(reload_result(id, "/tmp/a.txt", &text, true));
            assert!(shell.asks_to_load().is_empty());
            assert_eq!(shell.core.active_doc().content(), "mine");
        }
    }

    #[test]
    fn loading_a_tab_again_withdraws_the_question_about_overwriting_its_file() {
        // Both questions can wait for the same tab: Reload, and then Ctrl+S. After the
        // file is loaded there is nothing left to overwrite.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grown.log");
        std::fs::write(&path, "new").expect("write the file");
        let (mut shell, id) = asking_to_load_again(path.to_str().unwrap(), true);
        let other = open_file(&mut shell, "/tmp/other.txt", "other");
        let _ = shell.update(Message::TabSelected(0));
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Save);
        assert_eq!(shell.asks_to_overwrite(), Some(id));

        let _ = shell.update(reload_result(other, "/tmp/other.txt", "newer", true));
        assert!(shell.asks_to_overwrite().is_some(), "that was another tab");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_overwrite().is_none());
    }

    #[test]
    fn a_question_about_loading_again_goes_when_its_tab_has_no_use_for_it() {
        // Closing the tab.
        let (mut shell, _) = asking_to_load_again("/tmp/grown.log", true);
        let _ = shell.update(file_read(
            "/tmp/new.log",
            read_as("b".repeat(LARGE_FILE_LINE_BYTES)),
        ));
        let _ = shell.update(close_tab(&shell, 0));
        assert_eq!(
            queued(&shell),
            [Path::new("/tmp/new.log")],
            "only the question about a file that is not open yet stays"
        );

        // Reading the file once more: another encoding was picked, or the file is small
        // again, or cannot be read.
        let (mut shell, id) = asking_to_load_again("/tmp/grown.log", false);
        let old = front_id(&shell);
        let big = "b".repeat(LARGE_FILE_LINE_BYTES);
        let _ = shell.update(reload_result(id, "/tmp/grown.log", &big, false));
        assert_eq!(shell.asks_to_load().len(), 1);
        assert_ne!(front_id(&shell), old);
        let _ = shell.update(reload_result(id, "/tmp/grown.log", "cut", true));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.core.docs[0].content(), "cut");

        let (mut shell, id) = asking_to_load_again("/tmp/grown.log", false);
        let _ = shell.update(file_read_again(
            id,
            "/tmp/grown.log",
            core::Decode::Keep(core::FileEncoding::default()),
            Err("gone".to_string()),
        ));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.error.as_deref(), Some("gone"));
    }

    /// A shell whose only tab has a file at `path` that holds `bytes`. The word "mine" was
    /// typed in front of its text and is not saved.
    fn edited_file(path: &Path, bytes: &[u8]) -> Shell {
        std::fs::write(path, bytes).expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, path);
        let _ = shell.update(Message::Edit(paste("mine ")));
        shell
    }

    #[test]
    fn reopening_asks_before_it_loses_unsaved_changes() {
        // Regression (#212): the typed word was gone, and Undo did not bring it back.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let reopen = Message::ReopenAs("ISO-8859-2".to_string());
        update_and_finish(&mut shell, reopen.clone());
        assert_eq!(shell.core.active_doc().content(), "mine café");
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty());
        let doc = shell.core.active_doc();
        assert_eq!((doc.content(), doc.dirty()), ("mine café", true));
        assert_eq!(shell.status().encoding, "Windows-1252");

        // This time a yes, from another tab. It loads what is in the file by then.
        update_and_finish(&mut shell, reopen);
        let _ = shell.update(Message::NewTab);
        std::fs::write(&path, b"\xe9t\xe9").expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "nothing asks again");
        assert_eq!(shell.core.active_doc().content(), "");
        let doc = &shell.core.docs[0];
        assert_eq!((doc.content(), doc.dirty()), ("été", false));
        assert_eq!(doc.encoding.label(), "ISO-8859-2");
        assert_eq!(shell.editors[&doc.id].text(), "été");
    }

    #[test]
    fn the_question_before_reopening_goes_away_with_the_unsaved_changes() {
        // Regression (#338): it still said that they will be lost.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let reopen = Message::ReopenAs("ISO-8859-2".to_string());
        update_and_finish(&mut shell, reopen.clone());
        assert_eq!(queued(&shell), [path.as_path()]);
        assert!(!update_and_finish(&mut shell, Message::Undo));
        assert!(shell.asks_to_load().is_empty());
        assert_eq!(shell.active_editor().text(), "café");
        assert_eq!(shell.status().encoding, "Windows-1252");

        // A large file is asked about in any case.
        let _ = shell.update(Message::Redo);
        std::fs::write(&path, "a".repeat(LARGE_FILE_LINE_BYTES)).expect("change the file");
        update_and_finish(&mut shell, reopen);
        let _ = shell.update(Message::Undo);
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn reopening_asks_about_an_encoding_that_was_picked_and_not_saved() {
        // That makes a tab unsaved without an edit, and closing the tab asks too.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("abc.txt");
        std::fs::write(&path, "abc").expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        let _ = shell.update(Message::SetEncoding("UTF-16 LE".to_string()));
        update_and_finish(&mut shell, Message::ReopenAs("Windows-1252".to_string()));
        assert_eq!(shell.status().encoding, "UTF-16 LE");
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn reopening_asks_before_it_loses_a_text_that_was_kept() {
        // Regression (#404): the text was gone, and it was nowhere else.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "theirs").expect("change the file");
        update_and_finish(&mut shell, watched(&path));
        let _ = shell.update(keep(&shell));
        update_and_finish(&mut shell, Message::ReopenAs("Windows-1252".to_string()));
        assert_eq!(shell.core.active_doc().content(), "hello");
        assert_eq!(queued(&shell), [path.as_path()]);
    }

    #[test]
    fn a_refused_reopening_does_not_ask_and_keeps_the_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let reopen = Message::ReopenAs("UTF-8".to_string());
        update_and_finish(&mut shell, reopen.clone());
        assert!(shell.asks_to_load().is_empty());
        assert!(shell.error.is_some(), "the refusal is shown");
        assert_eq!(shell.core.active_doc().content(), "mine café");

        // The bytes fit, but not any more when the user says yes.
        std::fs::write(&path, "café").expect("change the file");
        update_and_finish(&mut shell, reopen);
        assert!(shell.error.is_none());
        std::fs::write(&path, b"caf\xe9").expect("change the file");
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.error.is_some(), "the refusal is shown");
        assert_eq!(shell.core.active_doc().content(), "mine café");
    }

    #[test]
    fn reopening_a_large_file_with_unsaved_changes_asks_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("grown.txt");
        let mut shell = edited_file(&path, b"small");
        std::fs::write(&path, "a".repeat(LARGE_FILE_LINE_BYTES)).expect("change the file");
        update_and_finish(&mut shell, Message::ReopenAs("UTF-8".to_string()));
        assert_eq!(queued(&shell), [path.as_path()]);
        assert!(
            shell.asks_to_load()[0].scan.is_some(),
            "it says that the file is large"
        );
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert!(shell.asks_to_load().is_empty(), "nothing asks again");
        assert_eq!(shell.core.active_doc().char_count(), LARGE_FILE_LINE_BYTES);
    }

    #[test]
    fn the_question_about_unsaved_changes_comes_before_those_about_large_files() {
        // The user has just picked the encoding, so the answer to that cannot wait.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        let mut shell = edited_file(&path, b"caf\xe9");
        let _ = shell.update(file_read(
            "/tmp/many.log",
            read_as("x\n".repeat(LARGE_FILE_LINES)),
        ));
        // The second pick takes the place of the first.
        for encoding in ["ISO-8859-2", "ISO-8859-15"] {
            update_and_finish(&mut shell, Message::ReopenAs(encoding.to_string()));
            assert_eq!(queued(&shell), [&path, Path::new("/tmp/many.log")]);
        }
        let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
        assert_eq!(shell.status().encoding, "ISO-8859-15");
        assert_eq!(queued(&shell), [Path::new("/tmp/many.log")]);
    }

    #[test]
    fn reloading_bytes_invalid_in_the_chosen_encoding_is_blocked() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/x.txt", "plain");
        // A reopen as UTF-16 LE with an odd number of bytes, which cannot be valid.
        // They are refused, so the banner says so and the buffer stays as it is. A save
        // that would lose characters is stopped in the same way.
        let utf_16 = core::FileEncoding::from_label("UTF-16 LE").unwrap();
        let _ = shell.update(file_read_again(
            id,
            "/tmp/x.txt",
            core::Decode::Strict(utf_16),
            read_as(vec![0x00, 0x01, 0x02]),
        ));
        assert!(
            shell.error.is_some(),
            "a non-decodable reopen is blocked with an error"
        );
        assert_eq!(
            shell.core.active_doc().content(),
            "plain",
            "the buffer is untouched"
        );
        assert_eq!(
            shell.status().encoding,
            "UTF-8",
            "the encoding is untouched"
        );
    }

    #[test]
    fn set_encoding_on_an_untitled_tab_converts_and_marks_dirty() {
        let (mut shell, _) = Shell::new();
        // The blank tab has no file. Choosing an encoding *converts* it all the same:
        // the encoding is noted for the next save, and the tab counts as changed.
        let _ = shell.update(Message::SetEncoding("UTF-16 LE".to_string()));
        assert_eq!(shell.status().encoding, "UTF-16 LE");
        assert!(
            shell.core.active_doc().dirty(),
            "a convert marks the tab dirty"
        );
    }

    #[test]
    fn set_encoding_with_an_unknown_label_is_ignored() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::SetEncoding("UTF-16 LE".to_string()));
        let _ = shell.update(Message::SetEncoding("nonsense".to_string()));
        assert_eq!(shell.status().encoding, "UTF-16 LE");
    }

    // ---- Language selection (#32) ----

    #[test]
    fn set_language_message_pins_then_reverts_and_status_follows() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        assert_eq!(shell.status().language, "Rust"); // auto-detected

        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_eq!(shell.core.active_doc().language(), "Python");
        assert_eq!(
            shell.status().language,
            "Python",
            "status follows the override"
        );
        let _ = shell.view(); // the view with highlighting can still be built

        // "Auto-detect" gives up the user's own choice, and the detected language is
        // back.
        let _ = shell.update(Message::SetLanguage(AUTO_DETECT_LABEL.to_string()));
        assert_eq!(shell.core.active_doc().language(), "Rust");
        assert_eq!(shell.core.active_doc().manual_lang, None);
    }

    #[test]
    fn picker_shows_the_auto_detected_language() {
        let (mut shell, _) = Shell::new();
        // A new Untitled tab has no known language, so the picker says "Plain Text".
        assert_eq!(shell.language_picker_selection(), "Plain Text");

        // For a file that is opened, the picker shows the detected language without any
        // choice by the user.
        let _ = shell.update(file_read(
            "/tmp/Cargo.toml",
            read_as("[package]\nname = \"x\"\n"),
        ));
        assert_eq!(shell.core.active_doc().manual_lang, None, "still on auto");
        assert_eq!(
            shell.language_picker_selection(),
            "TOML",
            "the picker reflects the auto-detected language"
        );
        // A language that the user chose is shown too. It is always one of the picker's
        // options.
        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_eq!(shell.language_picker_selection(), "Python");
        assert!(
            language_options()
                .iter()
                .any(|o| *o == shell.language_picker_selection()),
            "the selection must be one of the picker's options"
        );
    }

    #[test]
    fn updates_count_up_the_repaint_nudge_except_cursor_tracking() {
        // Every message counts up the nudge, which makes that frame redraw the whole
        // window. The exceptions are pointer movements and resizing (ADR-0072).
        let (mut shell, _) = Shell::new();
        let base = shell.repaint_nudge;

        // Opening a file counts.
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        assert_ne!(shell.repaint_nudge, base, "opening a file must count");
        let after_open = shell.repaint_nudge;

        // So does a message that has nothing to do with the file or its language.
        let _ = shell.update(Message::ToggleWordWrap);
        assert_ne!(
            shell.repaint_nudge, after_open,
            "every painting update must count, not just language changes"
        );
        let after_toggle = shell.repaint_nudge;

        // A movement of the pointer changes nothing on screen and comes all the time,
        // so it must *not* count (#97 item 3, ADR-0072). It cannot move the
        // caret either, so it must not refresh the readouts (ADR-0162). To show that,
        // the caret is moved first without the readouts knowing.
        let cached = shell.status().clone();
        shell.active_editor_mut().move_to(Cursor {
            position: Position { line: 0, column: 3 },
            selection: None,
        });
        let _ = shell.update(Message::EditorCursorMoved(Point::new(3.0, 4.0)));
        assert_eq!(
            shell.repaint_nudge, after_toggle,
            "cursor tracking must not count"
        );
        assert_eq!(
            shell.status(),
            &cached,
            "cursor tracking must not refresh the readouts"
        );

        // Choosing a language counts again, and refreshes the readouts with
        // the caret as it is now.
        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_ne!(shell.repaint_nudge, after_toggle);
        assert_eq!(
            (shell.status().column, shell.status().language),
            (4, "Python"),
            "a painting update refreshes the readouts"
        );
    }

    /// iced handles all waiting messages before it draws the next frame. That frame has another
    /// background than the last one, so `present` in iced redraws the whole window (#412). With
    /// the 256th message the colours start again. Nobody sees them.
    #[test]
    fn several_messages_before_a_frame_still_redraw_the_whole_window() {
        let (mut shell, _) = Shell::new();
        for theme in ["light", "dark"] {
            let background = |shell: &Shell| shell.app_style(&shell.theme()).background_color;
            let last_frame = background(&shell);
            let plain = shell.tokens().app_bg;
            for messages in 1..=255 {
                let _ = shell.update(Message::ScrollNudge);
                let now = background(&shell);
                assert_ne!(now, last_frame, "{messages} messages, {theme} theme");
                let off = plain.b - now.b;
                assert!((0.0..1.0 / 255.0).contains(&off), "{off} off");
                assert_eq!((now.r, now.g), (plain.r, plain.g));
            }
            let _ = shell.update(Message::ToggleTheme);
        }
    }

    #[test]
    fn plain_text_selection_disables_highlighting_label() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        let _ = shell.update(Message::SetLanguage(notepad_syntax::PLAIN_TEXT.to_string()));
        assert_eq!(shell.core.active_doc().language(), "Plain Text");
    }

    #[test]
    fn selecting_a_group_header_is_inert() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("code")));
        let _ = shell.update(Message::SetLanguage("Python".into()));
        let _ = shell.update(Message::SetLanguage(group_header("Popular")));
        assert_eq!(
            shell.core.active_doc().manual_lang,
            Some("Python"),
            "a separator must not change the language"
        );
    }

    #[test]
    fn language_options_lead_with_auto_and_plain_text_and_include_headers() {
        let opts = language_options();
        assert_eq!(opts[0], AUTO_DETECT_LABEL);
        assert_eq!(opts[1], notepad_syntax::PLAIN_TEXT);
        assert!(opts.iter().any(|o| is_group_header(o)), "has group headers");
        assert!(opts.iter().any(|o| o == "Rust"), "lists real languages");
        assert!(!is_group_header("Rust"), "a language is not a header");
    }

    #[test]
    fn every_textop_label_maps_and_headers_stay_inert() {
        // Every entry of the picker does what it says.
        let ops = [
            ("Sort Lines A→Z", "b\nC\na", "C\na\nb"),
            ("Sort Lines Z→A", "b\nC\na", "b\na\nC"),
            ("Sort Lines A→Z (ignore case)", "b\nC\na", "a\nb\nC"),
            ("Sort Lines Z→A (ignore case)", "b\nC\na", "C\nb\na"),
            ("Reverse Lines", "b\nC\na", "a\nC\nb"),
            ("Remove Duplicate Lines", "a\n\na", "a\n"),
            ("Remove Blank Lines", "a\n\na", "a\na"),
            ("UPPERCASE", "aBc d", "ABC D"),
            ("lowercase", "aBc d", "abc d"),
            ("Title Case", "aBc d", "Abc D"),
            ("tOGGLE cASE", "aBc d", "AbC D"),
            ("Trim Trailing Whitespace", " a ", " a"),
            ("Tabs → Spaces", "\ta", "    a"),
            ("Spaces → Tabs", "    a", "\ta"),
        ];
        let (headers, labels): (Vec<&str>, Vec<&str>) = textop_options()
            .iter()
            .map(String::as_str)
            .partition(|label| is_group_header(label));
        assert_eq!(labels, ops.map(|(label, ..)| label));
        for (label, text, result) in ops {
            let op = textop_from_label(label).expect(label);
            assert_eq!(op.apply(text), result, "{label}");
        }
        // A heading and an unknown label do nothing.
        for label in headers.into_iter().chain(["not a real op"]) {
            assert_eq!(textop_from_label(label), None);
        }
    }

    /// For a shell in which only "keep me" was typed. A buffer that was built again has
    /// the same text, but its caret is at the top.
    fn assert_text_and_caret_kept(shell: &Shell) {
        assert_eq!(shell.active_editor().text(), "keep me");
        let caret = shell.active_editor().cursor().position;
        assert_eq!((caret.line, caret.column), (0, 7), "the caret has moved");
    }

    #[test]
    fn zoom_messages_change_the_core_font_size_without_touching_the_buffer() {
        // Zooming only changes the font size in the core (#35). The editor buffer must
        // not be built again or emptied, so text that was typed is still there
        // afterwards.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        let base = shell.core.preferences().font_size;

        let _ = shell.update(Message::ZoomIn);
        assert_eq!(shell.core.preferences().font_size, base + 1);
        let _ = shell.update(Message::ZoomReset);
        assert_eq!(
            shell.core.preferences().font_size,
            core::State::DEFAULT_FONT_SIZE
        );

        // The text and the dirty flag are as before.
        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn wrap_toggle_flips_core_state_without_touching_the_buffer() {
        // The Wrap button only changes the setting in the core (#34). As with zooming,
        // the text that was typed has to stay.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(!shell.core.preferences().word_wrap, "starts off");

        let _ = shell.update(Message::ToggleWordWrap);
        assert!(shell.core.preferences().word_wrap);
        let _ = shell.update(Message::ToggleWordWrap);
        assert!(!shell.core.preferences().word_wrap);

        // The text and the dirty flag are as before, and the view can be built with and
        // without word wrap.
        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
        let _ = shell.view();
        let _ = shell.update(Message::ToggleWordWrap);
        let _ = shell.view();
    }

    // ---- Line numbers and brackets (#41) ----

    #[test]
    fn line_numbers_toggle_flips_core_state_and_the_view_still_builds() {
        // The "#" button only changes the setting in the core, like Wrap, and the text
        // has to stay. At the start the line numbers show.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(shell.core.preferences().show_line_numbers, "starts on");

        let _ = shell.update(Message::ToggleLineNumbers);
        assert!(!shell.core.preferences().show_line_numbers);
        let _ = shell.view(); // the view without line numbers can be built
        let _ = shell.update(Message::ToggleLineNumbers);
        assert!(shell.core.preferences().show_line_numbers);
        let _ = shell.view(); // the view with line numbers can be built

        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
    }

    // ---- Light / Dark theme (#36) ----

    #[test]
    fn theme_toggle_flips_core_and_maps_to_iced_theme() {
        // The theme button only changes the setting in the core, like Wrap, and the
        // text has to stay. The app starts light, and each click switches. `theme()`
        // returns the theme that belongs to the mode (#70), so light has to carry the
        // `LIGHT` tokens and dark the `DARK` ones. The view can be built in both.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));

        assert_eq!(
            shell.core.preferences().theme,
            core::ThemeMode::Light,
            "starts light"
        );
        let light = shell.theme().palette();
        assert_eq!(
            light.background,
            theme::LIGHT.app_bg,
            "light bg is LIGHT.app_bg"
        );
        assert_eq!(light.text, theme::LIGHT.text, "light text is LIGHT.text");
        assert_eq!(
            light.primary,
            theme::LIGHT.accent,
            "light primary is LIGHT.accent"
        );
        let _ = shell.view(); // the light view can be built

        let _ = shell.update(Message::ToggleTheme);
        assert_eq!(shell.core.preferences().theme, core::ThemeMode::Dark);
        let dark = shell.theme().palette();
        assert_eq!(
            dark.background,
            theme::DARK.app_bg,
            "dark bg is DARK.app_bg"
        );
        assert_eq!(dark.text, theme::DARK.text, "dark text is DARK.text");
        assert_eq!(
            dark.primary,
            theme::DARK.accent,
            "dark primary is DARK.accent"
        );
        // The two really differ. If `tokens()` always gave the same colours, this would
        // fail.
        assert_ne!(dark.background, light.background, "dark and light differ");
        let _ = shell.view(); // the dark view can be built

        let _ = shell.update(Message::ToggleTheme);
        assert_eq!(shell.core.preferences().theme, core::ThemeMode::Light);
        assert_eq!(shell.theme().palette().background, theme::LIGHT.app_bg);

        // The text and the dirty flag are as before.
        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn the_iced_theme_is_built_once_per_mode_and_shared_across_frames() {
        // iced asks for the theme on every frame (#126). So each mode has to give
        // clones of one shared `Arc` and not mix all the colours again for each call.
        let same = |a: &iced::Theme, b: &iced::Theme| match (a, b) {
            (iced::Theme::Custom(a), iced::Theme::Custom(b)) => Arc::ptr_eq(a, b),
            _ => panic!("the app theme is always the custom variant"),
        };
        let (mut shell, _) = Shell::new();
        let light = shell.theme();
        assert!(
            same(&light, &shell.theme()),
            "two frames in light mode share one theme"
        );

        let _ = shell.update(Message::ToggleTheme);
        let dark = shell.theme();
        assert!(!same(&light, &dark), "dark mode is a different theme");
        assert_eq!(dark.palette().background, theme::DARK.app_bg);
        assert!(
            same(&dark, &shell.theme()),
            "two frames in dark mode share one theme"
        );

        let _ = shell.update(Message::ToggleTheme);
        assert!(
            same(&light, &shell.theme()),
            "toggling back reuses the light theme rather than rebuilding it"
        );
    }

    #[test]
    fn active_bracket_highlights_the_pair_next_to_the_caret() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("(x)")));
        // After the paste the caret is right behind the ')', so the ')' (column 2)
        // belongs to the '(' (column 0).
        let b = shell.active_bracket().expect("a bracket next to the caret");
        assert_eq!(b.here, Position { line: 0, column: 2 });
        assert_eq!(b.partner, Some(Position { line: 0, column: 0 }));
    }

    #[test]
    fn active_bracket_is_none_when_the_caret_touches_no_bracket() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("abc")));
        assert!(shell.active_bracket().is_none());
    }

    /// While something is selected, no bracket is marked, because the mark would look like
    /// part of the selection (#363).
    #[test]
    fn active_bracket_is_none_while_something_is_selected() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("(x)")));
        let _ = shell.update(Message::Edit(text_editor::Action::Select(
            text_editor::Motion::Left,
        )));
        assert!(shell.active_bracket().is_none(), "the `)` is selected");
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Right,
        )));
        assert!(shell.active_bracket().is_some(), "nothing is selected");
    }

    #[test]
    fn active_bracket_marks_an_unbalanced_bracket_with_no_partner() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("(")));
        // The caret is behind a lone '('. The bracket is highlighted but has no
        // partner.
        let b = shell
            .active_bracket()
            .expect("the lone bracket is highlighted");
        assert_eq!(b.here, Position { line: 0, column: 0 });
        assert_eq!(b.partner, None);
    }

    // ---- Readouts, worked out once per update (#126) ----
    //
    // `view` only reads the status bar and the bracket highlight. `update` works them
    // out. These tests check two things: that the readouts follow every kind of change,
    // and that the messages which cannot change them leave them alone. For the second,
    // a test moves the caret *without a message*, which the app itself never does. If
    // the readouts still show the old caret afterwards, nothing has worked them out
    // again.

    #[test]
    fn pointer_tracking_and_resizes_do_not_recompute_the_readouts() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("ab(x)\nmore")));
        // The caret is at the end of line 2, with no bracket next to it.
        assert_eq!((shell.status().line, shell.status().column), (2, 5));
        assert!(shell.active_bracket().is_none());
        // Move the *real* caret right behind the ')' on line 1, without a message.
        // There the status bar would say (1, 6), and the caret would be next to a pair
        // of brackets.
        shell.active_editor_mut().move_to(Cursor {
            position: Position { line: 0, column: 5 },
            selection: None,
        });

        let _ = shell.update(Message::EditorCursorMoved(Point::new(3.0, 4.0)));
        assert_eq!(
            (shell.status().line, shell.status().column),
            (2, 5),
            "pointer motion must not recompute the status readout"
        );
        assert!(
            shell.active_bracket().is_none(),
            "pointer motion must not recompute the bracket readout"
        );
        let _ = shell.update(Message::WindowResized(640.0));
        assert_eq!(
            (shell.status().line, shell.status().column),
            (2, 5),
            "a resize must not recompute the readouts either"
        );
        assert!(shell.active_bracket().is_none());
        // Scrolling redraws the window but moves no caret. One step of the wheel sends
        // the `Scroll` action, a `ScrollNudge` and the `ScrollSettle` frames. None of
        // them may work out the readouts again. Otherwise each step would look for the
        // matching bracket up to five times (#126).
        for message in [
            Message::Edit(text_editor::Action::Scroll { lines: 1 }),
            Message::ScrollNudge,
            Message::ScrollSettle,
        ] {
            let _ = shell.update(message);
            assert_eq!(
                (shell.status().line, shell.status().column),
                (2, 5),
                "scrolling must not recompute the status readout"
            );
            assert!(
                shell.active_bracket().is_none(),
                "scrolling must not recompute the bracket readout"
            );
        }

        // Any other message may have changed something, so it works out the readouts
        // again, with the caret where it is now.
        let _ = shell.update(Message::DismissError);
        assert_eq!(
            (shell.status().line, shell.status().column),
            (1, 6),
            "the next state-changing update refreshes the status readout"
        );
        let b = shell
            .active_bracket()
            .expect("the pair next to the parked caret");
        assert_eq!(b.here, Position { line: 0, column: 4 });
        assert_eq!(b.partner, Some(Position { line: 0, column: 2 }));
    }

    #[test]
    fn readouts_follow_caret_moves_edits_and_undo() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo")));
        let after_paste = shell.status().clone();
        assert_eq!((after_paste.line, after_paste.column), (2, 4));

        // Moving the caret is no edit, so the core does not hear of it. The position
        // still has to follow.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentStart,
        )));
        assert_eq!(
            (shell.status().line, shell.status().column),
            (1, 1),
            "a cursor-move action refreshes the caret readout"
        );
        assert_eq!(
            shell.status().chars,
            after_paste.chars,
            "a cursor move leaves the totals alone"
        );

        // An edit changes the totals, the caret and the bracket.
        let _ = shell.update(Message::Edit(paste("(")));
        assert_eq!(
            shell.status().chars,
            after_paste.chars + 1,
            "an edit refreshes the character total"
        );
        assert_eq!((shell.status().line, shell.status().column), (1, 2));
        let b = shell.active_bracket().expect("the bracket just typed");
        assert_eq!(b.here, Position { line: 0, column: 0 });
        assert_eq!(b.partner, None, "an unbalanced opener has no partner");

        // Undo changes the text, and the shell makes the same edit in the buffer. The
        // total is as before, and there is no bracket any more.
        let _ = shell.update(Message::Undo);
        assert_eq!(
            shell.status().chars,
            after_paste.chars,
            "undo refreshes the totals"
        );
        assert!(
            shell.active_bracket().is_none(),
            "undo refreshes the bracket readout"
        );
    }

    #[test]
    fn readouts_follow_a_tab_switch() {
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/three.rs", "a\nb\nc");
        let rust_tab = shell.status().clone();
        assert_eq!((rust_tab.lines, rust_tab.language), (3, "Rust"));

        let _ = shell.update(Message::NewTab);
        assert_eq!(
            (shell.status().lines, shell.status().language),
            (1, "Plain Text"),
            "a new tab refreshes the readouts to the blank document"
        );

        let _ = shell.update(Message::TabSelected(0));
        assert_eq!(
            shell.status(),
            &rust_tab,
            "switching back refreshes the readouts to that tab's document"
        );
    }

    #[test]
    fn readouts_follow_a_find_reveal() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let _ = shell.update(Message::ToggleFind);
        assert_eq!(shell.status().selection, 0);
        // Typing a search text selects the first match through `Effect::RevealRange`,
        // which moves the caret inside `dispatch`.
        let _ = shell.update(Message::FindQueryChanged("two".into()));
        let s = shell.status();
        assert_eq!(
            s.selection, 3,
            "the revealed selection shows in the readout"
        );
        assert_eq!(
            (s.line, s.column),
            (2, 4),
            "the caret readout sits at the end of the revealed match"
        );
    }

    #[test]
    fn readouts_follow_language_and_encoding_changes() {
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.status().language, "Plain Text");
        assert_eq!(shell.status().encoding, "UTF-8");
        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_eq!(
            shell.status().language,
            "Python",
            "a language change refreshes the readout"
        );
        let _ = shell.update(Message::SetEncoding("UTF-16 LE".to_string()));
        assert_eq!(
            shell.status().encoding,
            "UTF-16 LE",
            "an encoding change refreshes the readout"
        );
        assert_eq!(
            shell.status().language,
            "Python",
            "an encoding change keeps the rest of the readout"
        );
    }

    // ---- Preferences persistence (#38) ----

    #[test]
    fn preferences_persist_across_a_simulated_restart() {
        // Settings changed in one session have to be there in the next (#38). This
        // saves and loads a real file. Only its *place* is another one, a temporary
        // folder, so that the user's real settings are never touched.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notepad-extra").join("preferences.json");

        // The settings of an even older session. This file gets a second name, to see
        // at the end that it was replaced and not written over (ADR-0052).
        let save = |path, prefs| {
            let messages = finish(prefs_write_task(path, prefs));
            assert!(matches!(messages[..], [Message::PreferencesSaved]));
        };
        save(Some(path.clone()), core::Preferences::default());
        let old = dir.path().join("old.json");
        std::fs::hard_link(&path, &old).expect("second name");

        // Session 1: the user changes the zoom, the word wrap and the fonts.
        let (mut session1, _) = Shell::new();
        let _ = session1.update(Message::ToggleWordWrap);
        let _ = session1.update(Message::ZoomIn);
        let _ = session1.update(Message::ZoomIn);
        let _ = session1.update(Message::SetEditorFont("Fira Code".into()));
        let _ = session1.update(Message::SetUiFont("Inter".into()));
        let saved_size = session1.core.preferences().font_size;
        assert_ne!(
            saved_size,
            core::State::DEFAULT_FONT_SIZE,
            "zoom actually moved"
        );
        save(Some(path.clone()), session1.core.preferences().clone());
        // A save that fails has to end as well, or no other would ever start (ADR-0051).
        save(None, core::Preferences::default());
        save(Some(old.join("below-a-file")), core::Preferences::default());

        // Session 2, after the "restart", has to have the saved settings, not the
        // defaults.
        let (session2, _) = Shell::boot_with(load_preferences_from(&path), Vec::new());
        assert_eq!(
            session2.core.preferences().font_size,
            saved_size,
            "zoom restored"
        );
        assert!(session2.core.preferences().word_wrap, "word-wrap restored");
        assert_eq!(
            session2.core.preferences().editor_font,
            "Fira Code",
            "editor font restored"
        );
        assert_eq!(
            session2.core.preferences().ui_font,
            "Inter",
            "UI font restored"
        );
        assert_eq!(load_preferences_from(&old), core::Preferences::default());
    }

    /// Version 0.6.1 could save it (#280).
    #[test]
    fn saved_settings_with_the_font_for_iceds_symbols_get_the_built_in_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        let load = |editor: &str, ui: &str| {
            let saved = core::Preferences {
                editor_font: editor.to_string(),
                ui_font: ui.to_string(),
                ..core::Preferences::default()
            };
            std::fs::write(&path, saved.to_json()).expect("write the settings");
            let loaded = load_preferences_from(&path);
            [loaded.editor_font, loaded.ui_font]
        };
        let built_in = fonts::BUNDLED_FAMILY;
        assert_eq!(load("Iced-Icons", "Inter"), [built_in, "Inter"]);
        assert_eq!(load("Inter", "Iced-Icons"), ["Inter", built_in]);
    }

    #[test]
    fn font_pickers_change_the_core_fonts_independently() {
        // Each picker changes its own setting and leaves the other alone. Both start
        // with the built-in font.
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.preferences().editor_font, fonts::BUNDLED_FAMILY);
        assert_eq!(shell.core.preferences().ui_font, fonts::BUNDLED_FAMILY);

        let _ = shell.update(Message::SetEditorFont("Iosevka".into()));
        assert_eq!(shell.core.preferences().editor_font, "Iosevka");
        assert_eq!(
            shell.core.preferences().ui_font,
            fonts::BUNDLED_FAMILY,
            "UI font untouched by the editor picker"
        );

        let _ = shell.update(Message::SetUiFont("Noto Sans".into()));
        assert_eq!(shell.core.preferences().ui_font, "Noto Sans");
        assert_eq!(
            shell.core.preferences().editor_font,
            "Iosevka",
            "editor font untouched"
        );
    }

    #[test]
    fn a_missing_config_loads_defaults_like_first_run() {
        // Without a settings file, because there is none yet or it was deleted, the app
        // has to start with the defaults and must not fail.
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("does-not-exist.json");

        let (mut shell, _) = Shell::new();
        shell
            .core
            .apply_preferences(&load_preferences_from(&missing));
        assert_eq!(
            shell.core.preferences().font_size,
            core::State::DEFAULT_FONT_SIZE
        );
        assert!(!shell.core.preferences().word_wrap);
    }

    #[test]
    fn a_corrupt_config_loads_defaults_without_panicking() {
        // A broken settings file, for example one that was cut off, must not keep the
        // app from starting. It starts with the defaults.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, "{ this is not valid json").expect("write junk");

        let (mut shell, _) = Shell::new();
        shell.core.apply_preferences(&load_preferences_from(&path));
        assert_eq!(
            shell.core.preferences().font_size,
            core::State::DEFAULT_FONT_SIZE
        );
        assert!(!shell.core.preferences().word_wrap);
    }

    // ---- Opening and saving files (#29) ----

    #[test]
    fn cancelling_the_open_dialog_leaves_everything_untouched() {
        // Cancelling the open dialog (`OpenPicked(None)`) must change nothing: no new
        // tab, no error, and the text is still there.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("in progress")));
        let _ = shell.update(Message::Open); // would show the picker
        let _ = shell.update(Message::OpenPicked(None)); // user cancels
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.error.is_none());
        assert_eq!(shell.active_editor().text().trim_end(), "in progress");
        assert!(shell.core.active_doc().dirty());
    }

    /// Save the active tab, which belongs to the file `path`, and return what is in that
    /// file afterwards.
    fn save(shell: &mut Shell, path: &Path) -> String {
        use iced_test::futures::futures::{StreamExt, executor::block_on};
        let writing = iced_test::runtime::task::into_stream(shell.update(Message::Save));
        block_on(writing.expect("a save has work to do").count());
        std::fs::read_to_string(path).expect("the saved file")
    }

    #[test]
    fn text_pasted_with_windows_line_endings_is_saved_with_the_files_own() {
        // Regression (#215): the `\r` of a pasted `\r\n` stayed in the text. A file with
        // `\r\n` was then saved with `\r\r\n`, and one with `\n` had both endings. A lone
        // `\r` is no line ending of Windows and stays.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notes.txt");
        let pasted = "x\r\n\r\ny\rz\r\n";
        for (file, saved) in [
            ("one\r\ntwo\r\n", "x\r\n\r\ny\rz\r\none\r\ntwo\r\n"),
            ("one\ntwo\n", "x\n\ny\rz\none\ntwo\n"),
        ] {
            for message in [
                Message::Edit(paste(pasted)), // Ctrl+V
                Message::ContextPaste(Some(pasted.to_string())),
            ] {
                std::fs::write(&path, file).expect("seed the file");
                let (mut shell, _) = Shell::new();
                let _ = shell.update(file_read(path.clone(), read_as(file)));
                let _ = shell.update(message.clone());
                assert_eq!(save(&mut shell, &path), saved, "{message:?} into {file:?}");
            }
        }
    }

    #[test]
    fn a_paste_with_windows_line_endings_over_a_selection_is_one_step() {
        // The editor and the core get the same text (#215), so the caret stands right
        // behind it, and undo and redo find it again.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\ntwo")));
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let _ = shell.update(Message::Edit(paste("x\r\nyz")));
        assert_eq!(caret_of(shell.active_editor()), ((1, 2), None));
        let holds = |shell: &Shell, text: &str| {
            assert_eq!(shell.core.active_doc().content(), text);
            assert_eq!(shell.active_editor().text(), text);
        };
        holds(&shell, "x\nyz");
        let _ = shell.update(Message::Undo);
        holds(&shell, "one\ntwo");
        let _ = shell.update(Message::Redo);
        holds(&shell, "x\nyz");
    }

    // ---- Keyboard shortcuts (#39) ----

    use iced::keyboard::key::{Code, Named, NativeCode, Physical};
    use iced::keyboard::{Key, Modifiers};

    /// A key for a character, as the app gets it from iced: the key without Shift.
    fn ch(c: &str) -> Key {
        Key::Character(c.into())
    }

    /// The "command" modifier: ⌘ on macOS and Ctrl elsewhere. With it, the tests check
    /// what the app does on each system.
    fn cmd() -> Modifiers {
        Modifiers::COMMAND
    }

    /// [`super::on_key`] for a key whose place on the keyboard does not matter.
    fn on_key(key: Key, modifiers: Modifiers) -> Option<Message> {
        let nowhere = Physical::Unidentified(NativeCode::Unidentified);
        super::on_key(None, &key, &key, nowhere, modifiers)
    }

    #[test]
    fn command_char_accelerators_map_to_their_intents() {
        // Each letter with Ctrl/Cmd gives the message that belongs to it (#39).
        // `on_key` sends it, whatever has the focus.
        assert!(matches!(on_key(ch("n"), cmd()), Some(Message::NewTab)));
        assert!(matches!(on_key(ch("o"), cmd()), Some(Message::Open)));
        assert!(matches!(on_key(ch("s"), cmd()), Some(Message::Save)));
        assert!(matches!(on_key(ch("z"), cmd()), Some(Message::Undo)));
        assert!(matches!(on_key(ch("y"), cmd()), Some(Message::Redo)));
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
    fn shift_variants_select_the_secondary_intent() {
        // With Shift, Save becomes Save As, Undo becomes Redo, and F3 finds the
        // previous match.
        assert!(matches!(
            on_key(ch("s"), cmd() | Modifiers::SHIFT),
            Some(Message::SaveAs)
        ));
        assert!(matches!(
            on_key(ch("z"), cmd() | Modifiers::SHIFT),
            Some(Message::Redo)
        ));
        assert!(matches!(
            on_key(Key::Named(Named::F3), Modifiers::SHIFT),
            Some(Message::FindPrev)
        ));
    }

    #[test]
    fn zoom_accelerators_cover_both_glyphs_of_each_key() {
        // Ctrl+= and Ctrl++ both zoom in, Ctrl+- and Ctrl+_ both zoom out, and Ctrl+0
        // goes back to the normal size. Each pair of characters is usually on one key.
        for c in ["=", "+"] {
            assert!(matches!(on_key(ch(c), cmd()), Some(Message::ZoomIn)));
        }
        for c in ["-", "_"] {
            assert!(matches!(on_key(ch(c), cmd()), Some(Message::ZoomOut)));
        }
        assert!(matches!(on_key(ch("0"), cmd()), Some(Message::ZoomReset)));
    }

    #[test]
    fn f3_and_escape_fire_without_the_command_modifier() {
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
    fn accelerators_ignore_the_letter_case_of_the_key() {
        // Some keyboard layouts send the capital letter. The table is asked with the
        // small one, so Ctrl+Shift+S is still Save As.
        assert!(matches!(
            on_key(ch("S"), cmd() | Modifiers::SHIFT),
            Some(Message::SaveAs)
        ));
        assert!(matches!(on_key(ch("N"), cmd()), Some(Message::NewTab)));
    }

    #[test]
    fn plain_keys_and_unbound_accelerators_are_left_alone() {
        // Plain typing, without Ctrl or Cmd, is never a shortcut, so the editor still
        // gets it.
        assert!(on_key(ch("n"), Modifiers::empty()).is_none());
        assert!(on_key(ch("a"), Modifiers::empty()).is_none());
        // The editor's own Ctrl+C/V/X/A, and Ctrl with any key that is no shortcut,
        // give nothing here, so the widget deals with them. (Ctrl+Q is not in this
        // list, because it is the shortcut for quitting, #69.)
        for c in ["c", "v", "x", "a", "1"] {
            assert!(
                on_key(ch(c), cmd()).is_none(),
                "Ctrl+{c} is not a shell accelerator"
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
        assert!(found.contains_key("QuitRequested"));
        let missing: Vec<_> = found.iter().filter(|(_, named)| !**named).collect();
        assert!(missing.is_empty(), "{missing:?}");
        for shortcut in ["F3", "Shift+F3", "Esc", "Tab", "Shift+Tab"] {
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
        assert_eq!(command_at(Code::KeyQ, "й"), "Some(QuitRequested)");
        // A Greek keyboard has a `;` there, and that counts as itself.
        assert_eq!(command_at(Code::KeyQ, ";"), "None");
        // A Thai keyboard has a letter in the place of the 0.
        assert_eq!(command_at(Code::Digit0, "จ"), "Some(ZoomReset)");
        let place = Physical::Code(Code::KeyS);
        let (key, held) = (ch("ы"), cmd() | Modifiers::SHIFT);
        let save_as = super::on_key(None, &key, &key, place, held);
        assert!(matches!(save_as, Some(Message::SaveAs)));
    }

    #[test]
    fn a_latin_letter_or_a_sign_counts_wherever_its_key_is() {
        for (keyboard, place, c, wanted) in [
            ("French", Code::KeyW, "z", "Some(Undo)"),
            ("French", Code::KeyZ, "w", "None"),
            ("French", Code::KeyA, "q", "Some(QuitRequested)"),
            ("French", Code::KeyQ, "a", "None"),
            ("French", Code::Digit6, "-", "Some(ZoomOut)"),
            ("Dvorak", Code::KeyY, "f", "Some(OpenFind(Find))"),
            ("Dvorak", Code::KeyF, "u", "None"),
            ("Dvorak", Code::KeyQ, "'", "None"),
            ("Turkish", Code::Equal, "-", "Some(ZoomOut)"),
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
            ("French", Code::Digit0, ch("à"), ch("0"), "Some(ZoomReset)"),
            ("Czech", Code::Digit0, ch("é"), ch("0"), "Some(ZoomReset)"),
            ("Hungarian", Code::Digit7, ch("7"), ch("="), "Some(ZoomIn)"),
            ("Turkish", Code::Digit4, ch("4"), ch("+"), "Some(ZoomIn)"),
            (
                "number pad",
                Code::Numpad0,
                insert(),
                ch("0"),
                "Some(ZoomReset)",
            ),
            // Without Shift or Num Lock it is not that character.
            ("French", Code::Digit0, ch("à"), ch("à"), "None"),
            ("number pad", Code::Numpad0, insert(), insert(), "None"),
            // If the key is a shortcut without Shift, that one counts.
            ("French", Code::Digit6, ch("-"), ch("6"), "Some(ZoomOut)"),
            ("German", Code::Digit0, ch("0"), ch("="), "Some(ZoomReset)"),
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
        let quit = on_key(ch("q"), cmd() | Modifiers::ALT);
        assert_eq!(quit.is_none(), cfg!(target_os = "windows"));
    }

    #[test]
    fn on_event_leaves_keys_and_window_events_alone() {
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;

        // The widget around the window has carried them out already. Here they would run
        // twice, and too early (#432).
        let key = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: ch("s"),
            modified_key: ch("s"),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers: cmd(),
            text: None,
            repeat: false,
        });
        assert!(on_event(key, status, id).is_none());

        let close = iced::Event::Window(iced::window::Event::CloseRequested);
        assert!(on_event(close, status, id).is_none());

        // Letting go of a key is no shortcut and gives nothing.
        let released = iced::Event::Keyboard(iced::keyboard::Event::KeyReleased {
            key: ch("s"),
            modified_key: ch("s"),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers: cmd(),
        });
        assert!(on_event(released, status, id).is_none());
    }

    #[test]
    fn open_find_is_idempotent() {
        // Ctrl+F opens the bar. Pressing it again must not close it, unlike the button
        // in the toolbar (`ToggleFind`).
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open);
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open);
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open, "a second open keeps the bar up");
        // The shortcut for another field does not close an open bar either. It only
        // moves the caret.
        let _ = shell.update(Message::OpenFind(FindField::Replace));
        assert!(shell.core.find.open, "Ctrl+H keeps the open bar up");
    }

    #[test]
    fn escape_dismisses_about_then_find_then_is_inert() {
        let (mut shell, _) = Shell::new();

        // Nothing is open: Escape does nothing.
        let _ = shell.update(Message::Escape);
        assert!(!shell.core.about_open() && !shell.core.find.open);

        // Both are open: Escape closes the About panel first...
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let _ = shell.update(Message::ToggleAbout);
        assert!(shell.core.about_open() && shell.core.find.open);
        let _ = shell.update(Message::Escape);
        assert!(!shell.core.about_open(), "About closes first");
        assert!(shell.core.find.open, "the find bar is still up");

        // ...and pressing it again closes the find bar.
        let _ = shell.update(Message::Escape);
        assert!(!shell.core.find.open, "the find bar closes next");
    }

    // ---- Dropping files onto the window (#42) ----

    /// Drop the file at `path` onto the shell and wait until it is read.
    fn drop_file(shell: &mut Shell, path: &Path) {
        update_and_finish(shell, Message::FileDropped(path.to_path_buf()));
    }

    #[test]
    fn on_window_event_maps_each_drag_phase() {
        // Each part of a drag gives its own message: a file is over the window, the
        // drag has left it, a file was dropped. Window events that do not matter give
        // nothing.
        let hovered = iced::Event::Window(iced::window::Event::FileHovered("/tmp/x.txt".into()));
        assert!(matches!(
            on_window_event(&hovered),
            Some(Message::FilesHovered)
        ));
        let left = iced::Event::Window(iced::window::Event::FilesHoveredLeft);
        assert!(matches!(
            on_window_event(&left),
            Some(Message::FilesHoveredLeft)
        ));
        let dropped = iced::Event::Window(iced::window::Event::FileDropped("/tmp/x.txt".into()));
        assert!(matches!(
            on_window_event(&dropped),
            Some(Message::FileDropped(p)) if p == Path::new("/tmp/x.txt")
        ));
        // A window event that does not matter gives nothing.
        let other = iced::Event::Window(iced::window::Event::Unfocused);
        assert!(on_window_event(&other).is_none());
    }

    #[test]
    fn a_wheel_scroll_forces_a_full_repaint() {
        // An open dropdown sends no message when it is scrolled. The subscription sends
        // `ScrollNudge` instead, so that `update` redraws the whole window. Otherwise
        // old rows would stay on screen, some of them twice (ADR-0072).
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;
        let scroll = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 },
        });
        assert!(matches!(
            on_event(scroll, status, id),
            Some(Message::ScrollNudge)
        ));

        // `update` counts up the nudge for it, so the next frame redraws the whole window.
        let (mut shell, _) = Shell::new();
        let before = shell.repaint_nudge;
        let _ = shell.update(Message::ScrollNudge);
        assert_ne!(shell.repaint_nudge, before);
        // A few more frames after the scroll do the same: while the counter is not 0,
        // `subscription` sends a `ScrollSettle` with each frame.
        assert!(shell.scroll_settle > 0, "scroll arms the settle window");
        // Each of them counts up the nudge again, and `scroll_settle` down. At 0 the app
        // only redraws when something happens.
        let mut guard = 0;
        while shell.scroll_settle > 0 {
            let prev = shell.repaint_nudge;
            let _ = shell.update(Message::ScrollSettle);
            assert_ne!(
                shell.repaint_nudge, prev,
                "each settle tick forces a repaint"
            );
            guard += 1;
            assert!(guard < 10, "settle window must drain, not loop forever");
        }
    }

    #[test]
    fn the_drop_overlay_tracks_the_drag_phases() {
        // The overlay (#42) only shows while a file is over the window. It is gone when
        // the drag leaves the window or the file is dropped. The view can be built with
        // it and without it.
        let (mut shell, _) = Shell::new();
        assert!(!shell.drag_hover, "no overlay at rest");

        let _ = shell.update(Message::FilesHovered);
        assert!(shell.drag_hover, "hover raises the overlay");
        let _ = shell.view();

        let _ = shell.update(Message::FilesHoveredLeft);
        assert!(!shell.drag_hover, "leaving lowers it");

        // A drop also hides the overlay.
        let _ = shell.update(Message::FilesHovered);
        assert!(shell.drag_hover);
        let _ = shell.update(Message::FileDropped(PathBuf::from("/tmp/nope.txt")));
        assert!(!shell.drag_hover, "a drop lowers the overlay");
    }

    #[test]
    fn dropping_files_opens_a_tab_each() {
        // Several files dropped onto a new window open in a tab each (#42), with their
        // own text. The first one takes the blank tab, and the last one is active.
        let dir = tempfile::tempdir().expect("tempdir");
        let files = [
            ("a.rs", "fn a() {}\n"),
            ("b.txt", "bee\n"),
            ("c.md", "# cee"),
        ];
        let (mut shell, _) = Shell::new();
        for (name, body) in files {
            let path = dir.path().join(name);
            std::fs::write(&path, body).expect("seed file");
            drop_file(&mut shell, &path);
        }
        assert_eq!(shell.core.docs.len(), files.len());
        assert!(shell.error.is_none());
        assert_eq!(shell.core.active_doc().title(), "c.md");
        assert_eq!(shell.active_editor().text().trim_end_matches('\n'), "# cee");
    }

    #[test]
    fn opening_a_file_that_is_open_goes_to_its_tab() {
        // Regression (#209): it got a second tab that knew nothing of the first, and
        // saving there wrote older text over newer.
        let dir = tempfile::tempdir().expect("tempdir");
        let [a, b] = ["a.txt", "b.txt"].map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, "old").expect("seed the file");
            path
        });
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &a);
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("new, ")));
        let caret = shell.active_editor().cursor();
        let picked = Message::OpenPicked(Some(a.clone()));
        for message in [Message::FileDropped(a.clone()), picked] {
            drop_file(&mut shell, &b);
            assert_ne!(shell.core.active_doc().id, first, "b.txt has its own tab");
            let _ = shell.update(message.clone());
            assert_eq!(shell.core.active_doc().id, first, "after {message:?}");
        }
        // It may also have been read already, because it was dropped twice in a row.
        drop_file(&mut shell, &b);
        drop_file(&mut shell, &a);
        assert_eq!(shell.core.docs.len(), 2, "one tab per file");
        assert_eq!(shell.core.active_doc().id, first);
        assert_eq!(shell.core.active_doc().content(), "new, old");
        assert!(shell.core.active_doc().dirty());
        assert_eq!(shell.active_editor().text().trim_end(), "new, old");
        assert_eq!(shell.active_editor().cursor(), caret, "the caret stays");
        let _ = shell.update(Message::Undo);
        assert_eq!(shell.core.active_doc().content(), "old");
    }

    #[test]
    fn a_file_that_is_open_by_another_path_is_found_too() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let mut others = vec!["sub/../a.txt"];
        // Many disks on Windows and macOS do not tell capital letters apart.
        if dir.path().join("A.TXT").exists() {
            others.push("A.TXT");
        }
        #[cfg(unix)]
        for (target, link) in [("a.txt", "link.txt"), (".", "folder")] {
            std::os::unix::fs::symlink(target, dir.path().join(link)).expect("a link");
        }
        if cfg!(unix) {
            others.extend(["link.txt", "folder/a.txt"]);
        }
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        let _ = shell.update(Message::Edit(paste("new, ")));
        let caret = shell.active_editor().cursor();
        let _ = shell.update(Message::NewTab);
        for other in others {
            let _ = shell.update(Message::TabSelected(1));
            drop_file(&mut shell, &dir.path().join(other));
            assert_eq!(
                (shell.core.docs.len(), shell.core.active),
                (2, 0),
                "{other} is the file in the first of two tabs"
            );
            let doc = shell.core.active_doc();
            assert_eq!(
                (doc.content(), doc.path.as_ref()),
                ("new, old", Some(&path))
            );
            assert_eq!(shell.active_editor().cursor(), caret, "the caret stays");
        }

        // Another file with the same text and the same time is not this one.
        let copy = dir.path().join("copy.txt");
        std::fs::write(&copy, "old").expect("write the copy");
        let time = std::fs::metadata(&path).and_then(|m| m.modified());
        std::fs::File::options()
            .write(true)
            .open(&copy)
            .and_then(|file| file.set_modified(time?))
            .expect("give it the time of the first");
        drop_file(&mut shell, &copy);
        assert_eq!(shell.core.docs.len(), 3, "the copy has its own tab");
        let doc = shell.core.active_doc();
        assert_eq!(doc.disk_meta(), shell.core.docs[0].disk_meta());
        assert_eq!(doc.path, Some(copy));
    }

    #[test]
    fn opening_a_file_does_not_hold_up_the_window() {
        // iced polls a new task once on the window's thread. Another thread goes on with it
        // only if it is not done by then. So the first poll must not read the file (#209).
        use iced_test::futures::futures::StreamExt;
        use iced_test::futures::futures::task::{Context, noop_waker_ref};
        use iced_test::runtime::task::into_stream;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        let starts_reading = |shell: &mut Shell, message| {
            let mut work = into_stream(shell.update(message)).expect("a file to read");
            let first = work.poll_next_unpin(&mut Context::from_waker(noop_waker_ref()));
            assert!(first.is_pending(), "read on the window's thread: {first:?}");
        };
        starts_reading(&mut shell, Message::FileDropped(path.clone()));
        starts_reading(&mut shell, Message::OpenPicked(Some(path.clone())));
        // Now it is open and has changed, so it is read to compare it.
        drop_file(&mut shell, &path);
        std::fs::write(&path, "changed").expect("change the file");
        starts_reading(&mut shell, Message::FileDropped(path));
    }

    #[test]
    fn a_check_reports_the_size_of_the_text_it_has_read() {
        // The size the system gives can be wrong by then, or always, as for the files in
        // `/proc`. The tab then said that its file changed, although it had not (#209).
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task::into_stream};
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        std::fs::write(&path, "for a moment").expect("change the file");
        let check = into_stream(shell.update(Message::FileDropped(path.clone())));
        std::fs::write(&path, "old").expect("change it back");
        let results: Vec<_> = block_on_stream(check.expect("a file to read")).collect();
        assert_eq!(results.len(), 1, "the file is read once: {results:?}");
        for result in results {
            if let Action::Output(message) = result {
                let _ = shell.update(message);
            }
        }
        let status = shell.core.active_doc().disk_status;
        assert_eq!(status, DiskStatus::InSync, "it holds the same text");
    }

    #[test]
    fn opening_a_file_that_is_open_checks_it_on_the_disk() {
        // The watch does not see every change. Without this check the tab showed the old
        // text, and the next save wrote it over the newer one (#209).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        // The last one was dropped twice, and the second read is done after the change.
        let read_before = file_read(path.clone(), read_as(b"old"));
        for message in [
            Message::FileDropped(path.clone()),
            Message::OpenPicked(Some(path.clone())),
            read_before,
        ] {
            std::fs::write(&path, "old").expect("seed the file");
            let (mut shell, _) = Shell::new();
            drop_file(&mut shell, &path);
            drop_file(&mut shell, dir.path());
            assert!(shell.error.is_some(), "a folder cannot be opened");

            std::fs::write(&path, "from another program").expect("change the file");
            update_and_finish(&mut shell, message.clone());
            assert_eq!(shell.error, None, "the error was not about this file");
            assert_eq!(shell.core.docs.len(), 1, "one tab after {message:?}");
            let doc = shell.core.active_doc();
            assert_eq!(doc.content(), "old", "the user decides");
            assert!(
                matches!(doc.disk_status, DiskStatus::Modified(_)),
                "the tab has to say that the file changed, not {:?}, after {message:?}",
                doc.disk_status
            );
        }

        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        std::fs::remove_file(&path).expect("delete the file");
        drop_file(&mut shell, &path);
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);
        assert_eq!(shell.core.docs.len(), 1);
    }

    #[test]
    fn a_large_file_that_is_opened_twice_gets_one_tab() {
        // A file can still be asked about twice, for example if a link is pointed at
        // another file that waits. What was read before a question says nothing about the
        // file as it is after the answer. Taking it for that hid a change by another
        // program, and the next save overwrote it (#209).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        for (id, name) in (0..).zip(["a.txt", "a.txt", "sub/../a.txt"]) {
            shell.ask(
                Question::Load(PendingLoad {
                    id,
                    file: FileToRead::opening(dir.path().join(name)),
                    scan: Some(scan("", LARGE_FILE_LINES)),
                    disk: DiskMeta {
                        modified: None,
                        len: 0,
                        hash: 0,
                    },
                }),
                true,
            );
        }
        let _ = shell.update(Message::LoadConfirmed(0));
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let caret = shell.active_editor().cursor();

        std::fs::write(&path, "from another program").expect("change the file");
        update_and_finish(&mut shell, Message::LoadConfirmed(1));
        assert_eq!(shell.core.docs.len(), 1, "one tab for the file");
        let doc = shell.core.active_doc();
        assert_eq!(doc.content(), "mine, old");
        assert!(
            matches!(doc.disk_status, DiskStatus::Modified(_)),
            "the tab has to say that the file changed, not {:?}",
            doc.disk_status
        );
        assert_eq!(shell.active_editor().cursor(), caret, "the caret stays");

        // Now the tab knows the file as it is, and the last question is from before that.
        let _ = shell.update(keep(&shell));
        update_and_finish(&mut shell, Message::LoadConfirmed(2));
        assert_eq!(shell.core.docs.len(), 1, "it is open by another path");
        let doc = shell.core.active_doc();
        assert_eq!(doc.content(), "mine, old");
        assert!(!doc.disk_status.is_announced(), "no change since then");
    }

    #[test]
    fn a_large_file_that_is_opened_again_before_the_answer_is_asked_about_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        let wide = ask_about_long_line(&mut shell, dir.path(), "wide.txt");

        #[cfg(unix)]
        std::os::unix::fs::symlink("wide.txt", dir.path().join("link.txt")).expect("a link");
        let others = [
            "wide.txt",
            "wide.txt",
            "./wide.txt",
            "sub/../wide.txt",
            #[cfg(unix)]
            "link.txt",
        ];
        for other in others {
            drop_file(&mut shell, &dir.path().join(other));
            assert_eq!(queued(&shell), [&wide], "{other}");
        }

        // Another large file has its own question, and is asked about once too.
        let second = ask_about_long_line(&mut shell, dir.path(), "second.txt");
        drop_file(&mut shell, &second);
        drop_file(&mut shell, &wide);
        assert_eq!(queued(&shell), [&wide, &second]);

        // After a "Cancel", opening the file asks again.
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        drop_file(&mut shell, &wide);
        assert_eq!(queued(&shell), [&second, &wide]);
    }

    #[test]
    fn a_waiting_file_that_measured_differently_is_not_looked_up() {
        // The disk is asked for real paths on the window's thread, and a network drive
        // may not answer, so only a waiting file with the same fingerprint is looked up.
        // Here the file has changed in between, to another text of the same size, which
        // shows it: it is asked about twice.
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        let wide = ask_about_long_line(&mut shell, dir.path(), "wide.txt");
        std::fs::write(&wide, "b".repeat(LARGE_FILE_LINE_BYTES)).expect("change the file");

        // By the very same path the disk is not needed.
        drop_file(&mut shell, &wide);
        assert_eq!(queued(&shell), [&wide]);
        let other = dir.path().join("sub/../wide.txt");
        drop_file(&mut shell, &other);
        assert_eq!(queued(&shell), [&wide, &other]);
    }

    #[test]
    fn two_large_files_that_are_gone_are_still_two() {
        // Neither has a real path any more, and that does not make them one file.
        let (mut shell, _) = Shell::new();
        for path in ["/nowhere/a.txt", "/nowhere/b.txt"] {
            let _ = shell.update(file_read(path, read_as("a".repeat(LARGE_FILE_LINE_BYTES))));
        }
        assert_eq!(shell.asks_to_load().len(), 2);
    }

    #[test]
    fn a_question_about_loading_again_does_not_stand_for_opening_the_file() {
        // By another path a changed file is not found in its tab (ADR-0221). The
        // question to load that tab again opens nothing, so opening asks its own.
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        std::fs::write(&path, "a".repeat(LARGE_FILE_LINE_BYTES)).expect("change the file");
        let id = shell.core.active_doc().id;
        update_and_finish(&mut shell, Message::ReloadChangedFile(id));
        assert_eq!(queued(&shell), [&path]);

        let other = dir.path().join("sub/../a.txt");
        drop_file(&mut shell, &other);
        assert_eq!(queued(&shell), [&other, &path]);

        // The other way round, the question about opening it does not stand for loading
        // its tab again.
        let load = shell.asks_to_load()[1].id;
        let _ = shell.update(Message::LoadCancelled(load));
        update_and_finish(&mut shell, Message::ReloadChangedFile(id));
        assert_eq!(queued(&shell), [&path, &other]);
    }

    #[test]
    fn a_file_that_is_open_but_can_no_longer_be_read_goes_to_its_tab_too() {
        let (mut shell, _) = Shell::new();
        let gone = Path::new("/definitely/not/here.txt");
        let id = open_file(&mut shell, gone.to_str().expect("a UTF-8 path"), "text");
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::FileDropped(gone.to_path_buf()));
        assert_eq!(shell.core.active_doc().id, id, "its tab is the active one");
        assert_eq!(shell.error, None);
        // If it was being read a second time, the failure changes nothing in the tab.
        let _ = shell.update(file_read(gone, core::io::read_file_bytes(gone)));
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.core.active_doc().content(), "text");
    }

    #[test]
    fn dropping_a_directory_is_skipped_not_opened() {
        // A folder that is dropped cannot be read. That must show an error, open no tab
        // and never panic.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, dir.path());
        assert_eq!(shell.core.docs.len(), 1, "still just the blank tab");
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(shell.error.is_some(), "the skip is surfaced");
    }

    #[test]
    fn dropping_a_binary_file_opens_it() {
        // Every file opens, also one that holds no text (ADR-0034).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("program");
        std::fs::write(&path, b"\x7FELF\0\xFF").expect("write bytes");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        assert!(shell.error.is_none());
        assert_eq!(shell.core.active_doc().title(), "program");
        assert!(shell.active_editor().text().starts_with("\x7FELF\0"));
    }

    #[test]
    fn rapid_repeated_drops_stay_well_behaved() {
        // Many files dropped one after the other (#42) must all open, without a panic
        // and without losing a tab.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        for i in 0..40 {
            let path = dir.path().join(format!("f{i}.txt"));
            std::fs::write(&path, format!("line {i}\n")).expect("seed");
            drop_file(&mut shell, &path);
        }
        assert_eq!(shell.core.docs.len(), 40);
        assert!(shell.error.is_none());
    }

    // ---- The About panel and its links (#40) ----

    #[test]
    fn about_button_toggles_the_panel() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.about_open());
        let _ = shell.update(Message::ToggleAbout);
        assert!(shell.core.about_open());
        let _ = shell.update(Message::ToggleAbout);
        assert!(!shell.core.about_open());
        // Close works too, and the view can be built with the panel open.
        let _ = shell.update(Message::ToggleAbout);
        let _ = shell.view();
        let _ = shell.update(Message::CloseAbout);
        assert!(!shell.core.about_open());
    }

    #[test]
    fn only_a_safe_link_starts_a_task_and_none_changes_the_document() {
        // The browser would start when the task is run. This only looks whether there
        // is one, so nothing opens in a test.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("body")));
        for url in [HOMEPAGE_URL, LICENSE_URL, ISSUES_URL] {
            let task = shell.update(Message::OpenLink(url.to_string()));
            assert_eq!(task.units(), 1, "accepts {url}");
        }
        let task = shell.update(Message::OpenLink("javascript:alert(1)".to_string()));
        assert_eq!(task.units(), 0, "refuses an unsafe link");
        let _ = shell.update(Message::LinkOpened);
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().content().trim_end(), "body");
        assert!(shell.error.is_none());
    }

    #[test]
    fn about_version_is_resolved_from_the_workspace_version() {
        // `build.rs` puts the version of `[workspace.package]` into the app when it is
        // built, so the About panel needs no network.
        assert_eq!(
            env!("NOTEPAD_EXTRA_VERSION"),
            env!("CARGO_PKG_VERSION"),
            "the version in the About panel, unless this was built with another one in the \
             environment variable NOTEPAD_EXTRA_VERSION"
        );
    }

    /// The man page and the AppStream metainfo have to name the version of the crate,
    /// which comes from `[workspace.package]` (#99). So this fails if somebody raises
    /// the version in `Cargo.toml` but not in those files. That is how the metadata of
    /// 0.4.0 came to be out of date.
    #[test]
    fn shipped_metadata_matches_the_crate_version() {
        let version = env!("CARGO_PKG_VERSION");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");

        let metainfo = std::fs::read_to_string(
            root.join("packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml"),
        )
        .expect("read metainfo.xml");
        assert!(
            metainfo.contains(&format!(r#"<release version="{version}""#)),
            "metainfo.xml has no <release> entry for {version} — bump it with the version"
        );

        let man = std::fs::read_to_string(root.join("packaging/linux/notepad-extra.1"))
            .expect("read man page");
        assert!(
            man.contains(&format!("notepad-extra {version}")),
            "man page .TH line is not at {version} — bump it with the version"
        );
    }

    /// winit, softbuffer and rfd open some libraries only while the app runs. The tools
    /// that work out what a package depends on cannot see those, so both packages name
    /// them by hand (ADR-0087). If one is missing, the app can be installed but never
    /// starts (#186).
    ///
    /// Each row is one library: what opens it, its Debian package, and its soname, by
    /// which the rpm asks for it (ADR-0088). The packaging smoke tests show that the
    /// list has everything a start needs. This test makes sure that both packages have
    /// the whole list, without building them. For libdbus-1 it is the only check,
    /// because that library is opened only for the first file dialog.
    #[test]
    fn both_linux_packages_declare_every_library_opened_at_runtime() {
        const OPENED_AT_RUNTIME: &[(&str, &str, &str)] = &[
            ("winit", "libx11-6", "libX11.so.6"),
            ("winit", "libx11-xcb1", "libX11-xcb.so.1"),
            ("winit", "libxcb1", "libxcb.so.1"),
            ("winit", "libxcursor1", "libXcursor.so.1"),
            ("winit", "libxi6", "libXi.so.6"),
            ("winit", "libxkbcommon0", "libxkbcommon.so.0"),
            ("winit", "libxkbcommon-x11-0", "libxkbcommon-x11.so.0"),
            ("winit", "libwayland-client0", "libwayland-client.so.0"),
            ("rfd", "libdbus-1-3", "libdbus-1.so.3"),
        ];

        let manifest = include_str!("../Cargo.toml");
        use std::collections::BTreeSet;
        let deb: BTreeSet<&str> = manifest
            .lines()
            .find_map(|line| line.strip_prefix("depends = \""))
            .and_then(|list| list.strip_suffix('"'))
            .expect("[package.metadata.deb] has a one-line `depends`")
            .split(", ")
            .collect();
        let rpm: BTreeSet<&str> = manifest
            .split("[package.metadata.generate-rpm.requires]")
            .nth(1)
            .expect("[package.metadata.generate-rpm.requires] exists")
            .lines()
            .take_while(|line| !line.starts_with('['))
            .filter_map(|line| line.split_once(" = "))
            .map(|(name, _version)| name.trim_matches('"'))
            .collect();

        // Besides the libraries there are only `$auto`, for what cargo-deb finds by
        // itself, and the font configuration, whose files the app reads. Anything else
        // is left over, or is a name that only some of the distributions know.
        let packages = OPENED_AT_RUNTIME.iter().map(|(_, debian, _)| *debian);
        let expected = packages.chain(["$auto", "libfontconfig1"]).collect();
        assert_eq!(deb, expected, "the deb's `depends`");
        // How rpm writes the soname of a 64-bit library, on x86_64 and aarch64.
        let sonames = OPENED_AT_RUNTIME.iter().map(|(_, _, soname)| soname);
        let sonames: Vec<_> = sonames.map(|name| format!("{name}()(64bit)")).collect();
        let sonames = sonames.iter().map(String::as_str);
        let expected = sonames.chain(["fontconfig"]).collect();
        assert_eq!(rpm, expected, "the rpm's `requires`");
    }

    /// Every package describes the app in the same words (#194). `cargo deb` and
    /// `cargo generate-rpm` use the description of the crate as the summary of the
    /// package, so it has to be about the app and not about this crate's place in the
    /// code.
    #[test]
    fn every_package_describes_the_app_in_the_same_words() {
        let manifest = include_str!("../Cargo.toml");
        let desktop_entry =
            include_str!("../../../packaging/linux/io.github.PierreFouquet.NotepadExtra.desktop");
        let metainfo = include_str!(
            "../../../packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml"
        );
        let installer = include_str!("../wix/main.wxs");
        // The .deb and the .rpm use the description itself.
        let summary = env!("CARGO_PKG_DESCRIPTION");
        for (what, text, expected) in [
            ("menu entry", desktop_entry, format!("Comment={summary}")),
            (
                "AppStream",
                metainfo,
                format!("<summary>{summary}</summary>"),
            ),
            (
                "Windows shortcut",
                installer,
                format!("Description=\"{summary}\""),
            ),
            (
                "Windows installer",
                installer,
                "Description=\"Notepad Extra — small, fast, fully offline text and code editor\""
                    .to_string(),
            ),
            // A wrong encoding would garble that dash.
            (
                "Windows installer",
                installer,
                r#"<?xml version="1.0" encoding="utf-8"?>"#.to_string(),
            ),
        ] {
            assert!(
                text.lines().any(|line| line.trim() == expected),
                "{what}: no line {expected:?}"
            );
        }

        // "200+ languages" has to be true, and the same everywhere.
        let text = manifest.split("\nextended-description = ").nth(1).unwrap();
        let claimed: usize = text
            .split('+')
            .find_map(|text| text.rsplit(' ').next()?.parse().ok())
            .expect("no number before a \"+\"");
        let languages = notepad_syntax::syntax_set().syntaxes().len();
        assert!(
            (claimed..claimed + 100).contains(&languages),
            "{claimed}+ languages, but there are {languages}"
        );
        let plus = format!("{claimed}+ languages");
        for (what, text, expected) in [
            ("AppStream", metainfo, &plus),
            ("README", include_str!("../../../README.md"), &plus),
            (
                "man page",
                include_str!("../../../packaging/linux/notepad-extra.1"),
                &format!("over {claimed} languages"),
            ),
        ] {
            assert!(text.contains(expected), "{what}: no {expected:?}");
            let counts = text.matches("+ languages").count();
            assert_eq!(
                counts,
                text.matches(&plus).count(),
                "{what}: another number of languages"
            );
        }
    }

    /// The GPL wants whoever gets a package to get the licence too (#198), and so do most
    /// licences of what is built into the app (#204). The portable .exe is a single file:
    /// there the About panel links to our own, and the others are still missing.
    #[test]
    fn every_package_carries_the_licences() {
        let manifest = include_str!("../Cargo.toml");
        for (what, text, expected) in [
            (".deb", manifest, r#"license-file = ["../../LICENSE""#),
            (
                ".rpm",
                manifest,
                r#"{ source = "LICENSE", dest = "/usr/share/licenses/"#,
            ),
            (
                "AppImage",
                include_str!("../../../packaging/appimage/build-appimage.sh"),
                r#"install -Dm644 "$ROOT/LICENSE" "#,
            ),
            (
                ".dmg",
                include_str!("../../../packaging/build-macos.sh"),
                r#"cp "$ROOT/LICENSE" "#,
            ),
            (
                ".msi",
                include_str!("../wix/main.wxs"),
                r#"Source="..\..\LICENSE""#,
            ),
        ] {
            assert!(text.contains(expected), "{what}: no {expected}");
            // The line for the other licences is the one for ours with another file.
            let third_party = match what {
                ".deb" => r#"["../../packaging/THIRD-PARTY-LICENSES.txt""#,
                ".rpm" => r#"{ source = "packaging/THIRD-PARTY-LICENSES.txt""#,
                "AppImage" => r#"install -Dm644 "$ROOT/packaging/THIRD-PARTY-LICENSES.txt" "#,
                ".dmg" => r#"cp "$ROOT/packaging/THIRD-PARTY-LICENSES.txt" "#,
                _ => r#"Source="..\..\packaging\THIRD-PARTY-LICENSES.txt""#,
            };
            assert!(text.contains(third_party), "{what}: no {third_party}");
        }
        assert!(
            include_str!("../wix/main.wxs").contains(r#"<ComponentRef Id="ThirdPartyLicenses"/>"#),
            ".msi: the file of the licences is in no feature, so it is not installed"
        );
        assert!(
            manifest.contains("are in THIRD-PARTY-LICENSES.txt, next to this file."),
            ".deb: its copyright file does not name the file of the licences"
        );
    }

    /// The package tests take an app for crashed by what it wrote to stderr. Each of them
    /// has to look for what the app writes (#276). The two for Linux share one file.
    #[test]
    fn the_package_tests_look_for_what_the_app_writes_when_it_fails() {
        let pattern = format!("panicked at|^{}", crate::failure::PREFIX);
        for (script, text, expected) in [
            (
                "smoke-common.sh",
                include_str!("../../../packaging/smoke-common.sh"),
                format!("\nCRASH='{pattern}'\n"),
            ),
            (
                "smoke-linux.sh",
                include_str!("../../../packaging/smoke-linux.sh"),
                r#"grep -qE "$CRASH" "$WORK/app.log""#.into(),
            ),
            (
                "smoke-desktop.sh",
                include_str!("../../../packaging/smoke-desktop.sh"),
                r#"grep -qE "$CRASH" "$HOME/app.log""#.into(),
            ),
            (
                "smoke-macos.sh",
                include_str!("../../../packaging/smoke-macos.sh"),
                format!(r#"grep -qE '{pattern}' "$WORK/stderr""#),
            ),
            (
                "smoke-windows.ps1",
                include_str!("../../../packaging/smoke-windows.ps1"),
                format!(r#"Select-String "{pattern}""#),
            ),
        ] {
            assert!(text.contains(&expected), "{script}: no {expected:?}");
        }
    }

    /// A failed package test on Linux prints all lines of the Wayland protocol, which say how
    /// far the app got (#591), and below them the last lines that the app wrote itself.
    #[cfg(unix)]
    #[test]
    fn a_failed_package_test_shows_how_far_the_app_got() {
        use std::io::Write as _;
        use std::process::{Command, Stdio};

        let end_of_log = |log: &str| {
            let mut bash = Command::new("bash")
                .args(["-euo", "pipefail", "-c", ". \"$0\"; end_of_log"])
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../packaging/smoke-common.sh"
                ))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut stdin = bash.stdin.take().unwrap();
            stdin.write_all(log.as_bytes()).unwrap();
            drop(stdin);
            let output = bash.wait_with_output().unwrap();
            assert!(output.status.success(), "{log:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        // Both forms of the time that libwayland writes.
        let protocol = "[ 209545.766]  -> xdg_toplevel#15.set_app_id(\"a\")\n\
                        [12:34:56.789012] wl_registry#2.global(1, \"wl_compositor\", 5)\n"
            .repeat(20);
        let lines = |numbers: std::ops::RangeInclusive<u32>| -> String {
            numbers.map(|n| format!("line {n}\n")).collect()
        };
        assert_eq!(end_of_log(&protocol), protocol);
        assert_eq!(end_of_log("one\n\ntwo\n"), "one\ntwo\n");
        assert_eq!(
            end_of_log(&format!("{}\n{protocol}{}", lines(1..=25), lines(26..=30))),
            protocol.clone() + &lines(11..=30)
        );

        for (script, text) in [
            (
                "smoke-linux.sh",
                include_str!("../../../packaging/smoke-linux.sh"),
            ),
            (
                "smoke-desktop.sh",
                include_str!("../../../packaging/smoke-desktop.sh"),
            ),
        ] {
            assert!(text.contains("end_of_log "), "{script} prints no log");
        }
    }

    /// The scripts install the packaging tools in the versions that
    /// `packaging/tool-versions.env` names (#145, ADR-0085). Nothing in the packaging
    /// scripts or the workflows installs one of them in another way.
    #[test]
    fn the_packaging_tools_are_installed_at_their_pinned_versions() {
        const TOOLS: [&str; 4] = [
            "cargo-bundle",
            "cargo-deb",
            "cargo-generate-rpm",
            "cargo-wix",
        ];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let versions = std::fs::read_to_string(root.join("packaging/tool-versions.env")).unwrap();
        let mut installed = Vec::new();
        for folder in ["packaging", "packaging/appimage", ".github/workflows"] {
            for file in std::fs::read_dir(root.join(folder)).unwrap() {
                let file = file.unwrap().path();
                let extension = file.extension().and_then(|extension| extension.to_str());
                if !matches!(extension, Some("sh" | "ps1" | "yml")) {
                    continue;
                }
                // The commands themselves say `cargo deb` and so on, without the
                // hyphen. So a line of code with the name of a tool is one that
                // installs it.
                let script = std::fs::read_to_string(&file).unwrap();
                for line in script.lines().map(str::trim) {
                    let Some(tool) = TOOLS.iter().find(|tool| line.contains(**tool)) else {
                        continue;
                    };
                    if line.starts_with('#') {
                        continue;
                    }
                    let variable = tool.to_uppercase().replace('-', "_");
                    let pinned =
                        |version| format!("cargo install {tool} --version {version} --locked");
                    assert!(
                        line == pinned(format!("\"${variable}\"")) // bash
                            || line == pinned(format!("$tools.{variable}")), // PowerShell
                        "{}: not the pinned version: {line}",
                        file.display()
                    );
                    installed.push(*tool);
                    let pin = versions
                        .lines()
                        .find_map(|line| line.strip_prefix(&format!("{variable}=")))
                        .unwrap_or_else(|| panic!("tool-versions.env lacks {variable}"));
                    // With an operator in front, such as ^, cargo would choose the
                    // version.
                    let numbers: Vec<_> = pin.split('.').map(str::parse::<u32>).collect();
                    assert!(
                        numbers.len() == 3 && numbers.iter().all(Result::is_ok),
                        "{variable} is not exact: {pin}"
                    );
                }
            }
        }
        installed.sort_unstable();
        assert_eq!(installed, TOOLS);
    }

    /// GitHub switches a workflow with a `schedule` off after two quiet months, and its
    /// checks on pull requests with it (#301, ADR-0109).
    #[test]
    fn a_workflow_that_runs_on_pull_requests_has_no_schedule() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
        let mut scheduled = 0;
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap().path();
            let yaml = std::fs::read_to_string(&file).unwrap();
            let has = |key: &str| yaml.lines().any(|line| line.trim().starts_with(key));
            if has("schedule:") {
                scheduled += 1;
                assert!(!has("pull_request"), "{}", file.display());
            }
        }
        assert!(scheduled > 0, "no weekly workflow was looked at");
    }

    /// What users download has to come from the machines on which pull requests test the
    /// packages (#275, ADR-0182). For each system this compares every machine that the two
    /// build jobs name, and their time limits.
    #[test]
    fn both_workflows_build_on_the_same_machines() {
        let workflows =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
        let build_job = |file: &str, job: &str| {
            let yaml = without_comments(&std::fs::read_to_string(workflows.join(file)).unwrap());
            let mut machines = std::collections::BTreeSet::new();
            let mut time_limit = None;
            // The lines of the job, up to the next key that is indented as little as its name.
            for line in yaml
                .lines()
                .skip_while(|line| *line != format!("  {job}:"))
                .skip(1)
                .take_while(|line| line.is_empty() || line.starts_with("   "))
            {
                // Four spaces in front: the limit of the job, not the one of a step.
                if let Some(minutes) = line.strip_prefix("    timeout-minutes:") {
                    time_limit = Some(minutes.trim().to_owned());
                }
                // A machine is named like `ubuntu-22.04-arm` or `macos-latest`.
                for word in line.split(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c))) {
                    let named = ["ubuntu-", "windows-", "macos-"]
                        .iter()
                        .any(|system| word.len() > system.len() && word.starts_with(system));
                    if named {
                        machines.insert(word.to_owned());
                    }
                }
            }
            assert_eq!(
                machines.len(),
                2,
                "{file}, {job}: one machine for each chip, not {machines:?}"
            );
            assert!(time_limit.is_some(), "{file}, {job}: no time limit");
            (machines, time_limit)
        };
        for (released, tested) in [
            ("publish-linux", "linux-build"),
            ("publish-macos", "macos-build"),
            ("publish-windows", "windows-build"),
        ] {
            assert_eq!(
                build_job("release.yml", released),
                build_job("packaging.yml", tested),
                "{released} in release.yml and {tested} in packaging.yml differ"
            );
        }
    }

    /// The released exe must start on a Windows without the Visual C++ Redistributable
    /// (#184, ADR-0074). The setting for that is in `.cargo/config.toml`. A `RUSTFLAGS`
    /// variable, or moving the file, turns it off without any message.
    #[cfg(all(windows, target_env = "msvc"))]
    #[test]
    fn the_windows_exe_carries_its_own_c_runtime() {
        let static_runtime = cfg!(target_feature = "crt-static");
        assert!(
            static_runtime,
            "the C runtime is linked dynamically, so the exe needs VCRUNTIME140.dll"
        );
    }

    /// The lines of a workflow without its comments.
    fn without_comments(yaml: &str) -> String {
        yaml.lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| [line.split(" #").next().unwrap_or(line).trim_end(), "\n"])
            .collect()
    }

    /// The oldest supported version of each system, its floor, is written down once, in
    /// `packaging/support-floors.toml`, and copied by hand to the places that need it
    /// (#135, ADR-0078). Those are the bundle metadata for macOS
    /// (`LSMinimumSystemVersion`), the launch condition of the `.msi`, the Linux build
    /// runner, the README and the download table in the release notes. This fails when
    /// one of them differs from the file.
    ///
    /// The file is read with a very small parser. It accepts only `key = "string"`
    /// lines and comments (ADR-0082).
    #[test]
    fn declared_os_floors_match_the_support_floors_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        // Two checks below include a line end, so they also fail if Git for Windows has
        // written the files with CRLF (`.gitattributes`, #308; how to cure that: AGENTS.md §6).
        let read = |rel: &str| {
            std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
        };

        let floors_file = read("packaging/support-floors.toml");
        let floors: std::collections::BTreeMap<&str, &str> = floors_file
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let (key, value) = line.split_once('=').unwrap_or_else(|| {
                    panic!("support-floors.toml: not a `key = \"value\"` line: {line:?}")
                });
                let value = value
                    .trim()
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .filter(|v| !v.contains('"'))
                    .unwrap_or_else(|| {
                        panic!(
                            "support-floors.toml: `{}` must be one plain quoted string with no \
                             trailing comment (keep the file flat): {line:?}",
                            key.trim()
                        )
                    });
                (key.trim(), value)
            })
            .collect();
        let floor = |key: &str| {
            *floors
                .get(key)
                .unwrap_or_else(|| panic!("support-floors.toml lacks `{key}`"))
        };

        // Each floor has the date on which its vendor ends support, a date to review
        // it, and a source. Dates are written YYYY-MM-DD, or YYYY-MM if the vendor has
        // not named a day.
        let is_iso_date = |s: &str| {
            let digits = |part: &str, len: usize| {
                part.len() == len && part.bytes().all(|b| b.is_ascii_digit())
            };
            match s.split('-').collect::<Vec<_>>().as_slice() {
                [year, month] => digits(year, 4) && digits(month, 2),
                [year, month, day] => digits(year, 4) && digits(month, 2) && digits(day, 2),
                _ => false,
            }
        };
        for platform in [
            "macos",
            "windows",
            "debian",
            "ubuntu",
            "fedora",
            "opensuse_leap",
        ] {
            for suffix in ["support_ends", "next_review"] {
                let key = format!("{platform}_{suffix}");
                let value = floor(&key);
                assert!(is_iso_date(value), "{key} = {value:?} is not an ISO date");
            }
            let source = floor(&format!("{platform}_source"));
            assert!(
                source.starts_with("https://"),
                "{platform}_source = {source:?} is not a URL"
            );
        }
        assert!(is_iso_date(floor("linux_glibc_next_review")));

        // packaging.yml starts the packages on the releases in these lists (#190). They
        // hold every supported release, the oldest first. So when a floor is raised,
        // the old release has to leave the list too.
        for (releases, oldest) in [
            (
                "macos_releases",
                floor("macos_min_version").trim_end_matches(".0"),
            ),
            ("debian_releases", floor("debian_min")),
            ("ubuntu_releases", floor("ubuntu_min")),
            ("fedora_releases", floor("fedora_min")),
            ("opensuse_leap_releases", floor("opensuse_leap_min")),
        ] {
            assert_eq!(
                floor(releases).split(' ').next(),
                Some(oldest),
                "`{releases}` in support-floors.toml must start with the floor"
            );
        }
        let packaging = read(".github/workflows/packaging.yml");
        for line in [
            "bash packaging/smoke-matrix.sh --self-test",
            r#"matrix="$(bash packaging/smoke-matrix.sh)""#,
            "include: ${{ fromJson(needs.releases.outputs.systems) }}",
            "include: ${{ fromJson(needs.releases.outputs.desktops) }}",
            "include: ${{ fromJson(needs.releases.outputs.macos) }}",
        ] {
            assert!(
                packaging
                    .lines()
                    .any(|found| found.trim().starts_with(line)),
                "packaging.yml no longer takes its systems from packaging/smoke-matrix.sh: no {line:?}"
            );
        }

        // macOS: the `.app` gets its LSMinimumSystemVersion from cargo-bundle's
        // `minimum_system_version`. That is in the `[package.metadata.bundle.osx]`
        // table of this crate's manifest, and only that table counts.
        let macos = floor("macos_min_version");
        let cargo_toml = read("crates/iced/Cargo.toml");
        let osx_table = cargo_toml
            .split_once("[package.metadata.bundle.osx]")
            .map(|(_, rest)| rest.split("\n[").next().unwrap_or(rest))
            .expect("Cargo.toml has a [package.metadata.bundle.osx] table");
        let declared = osx_table
            .lines()
            .find_map(|line| line.trim().strip_prefix("minimum_system_version"))
            .and_then(|rest| rest.trim().strip_prefix('='))
            .map(|value| value.trim().trim_matches('"'))
            .expect("[package.metadata.bundle.osx] sets minimum_system_version");
        assert_eq!(
            declared, macos,
            "Cargo.toml [package.metadata.bundle.osx] minimum_system_version must equal \
             macos_min_version in packaging/support-floors.toml"
        );

        // Windows: the launch condition of the `.msi` names the build number in one
        // place only, where it compares it, as a number, with the WINDOWSBUILD
        // property. Its message names the Windows version.
        let build = floor("windows_min_build");
        let windows = format!("Windows {}", floor("windows_min_version"));
        let wxs = read("crates/iced/wix/main.wxs");
        let gates = wxs.matches(&format!("WINDOWSBUILD >= {build}")).count()
            + wxs.matches(&format!("WINDOWSBUILD &gt;= {build}")).count();
        assert_eq!(
            gates, 1,
            "wix/main.wxs must gate on `WINDOWSBUILD >= {build}` (windows_min_build) exactly once"
        );
        assert!(
            wxs.contains(&windows),
            "the .msi refusal message in wix/main.wxs must name the floor {windows:?}"
        );

        // Linux: the glibc of the build runner is the oldest one that the packages work
        // with, so the two change together (ADR-0086). Both workflows have to build on the
        // oldest supported Ubuntu.
        let ubuntu = floor("ubuntu_min");
        let glibc = floor("linux_min_glibc");
        for (workflow, runners) in [
            (
                ".github/workflows/packaging.yml",
                format!(
                    "          - {{ arch: x86_64, runner: ubuntu-{ubuntu} }}\n          \
                     - {{ arch: aarch64, runner: ubuntu-{ubuntu}-arm }}\n"
                ),
            ),
            (
                ".github/workflows/release.yml",
                format!("        platform: [\"ubuntu-{ubuntu}\", \"ubuntu-{ubuntu}-arm\"]\n"),
            ),
        ] {
            assert!(
                without_comments(&read(workflow)).contains(&runners),
                "{workflow} no longer builds on the ubuntu_min that the floors file names: {runners:?}"
            );
        }

        // Docs: the README names every floor. The download table at the end of the
        // release notes names the three that people need to choose a file.
        let macos_major = macos.split('.').next().unwrap_or(macos);
        let macos_named = format!("macOS {macos_major} ({})", floor("macos_min_name"));
        let readme = read("README.md");
        // The README's table of released files says which systems each file is for.
        for row in [
            format!(
                "Debian {}+ / Ubuntu {ubuntu}+ (deb), Fedora {}+ / openSUSE Leap {}+ (rpm), \
                 **any distro** with glibc {glibc}+ (AppImage) |",
                floor("debian_min"),
                floor("fedora_min"),
                floor("opensuse_leap_min")
            ),
            format!("| `.dmg` | {macos_named}+ "),
            format!("| `.msi` / portable `.exe` | {windows}+ (build {build} "),
        ] {
            assert!(
                readme.contains(&row),
                "README.md's table of released files does not say {row:?}"
            );
        }
        // Its Supported OS table gives each floor with its end and its review date, as
        // they are in the file. A YYYY-MM date is written "Sep 2027" there.
        let as_written = |date: &str| match date.split('-').collect::<Vec<_>>().as_slice() {
            [year, month] => {
                const MONTHS: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                let month: usize = month.parse().expect("a numeric month");
                format!("{} {year}", MONTHS[month - 1])
            }
            _ => date.to_owned(),
        };
        let table = readme
            .split_once("| Platform | Minimum | Vendor support ends | Next review |")
            .map(|(_, rest)| rest.split("\n\n").next().unwrap_or(rest))
            .expect("README.md has its Supported OS table");
        for (platform, minimum, ends, review) in [
            (
                "macOS",
                format!("{macos_named}+ "),
                "macos_support_ends",
                "macos_next_review",
            ),
            (
                "Windows",
                format!("{windows}+ (build {build}) "),
                "windows_support_ends",
                "windows_next_review",
            ),
            (
                "Debian",
                format!("Debian {}", floor("debian_min")),
                "debian_support_ends",
                "debian_next_review",
            ),
            (
                "Ubuntu",
                format!("Ubuntu {ubuntu} LTS"),
                "ubuntu_support_ends",
                "ubuntu_next_review",
            ),
            (
                "Fedora",
                format!("Fedora {}", floor("fedora_min")),
                "fedora_support_ends",
                "fedora_next_review",
            ),
            (
                "openSUSE",
                format!("Leap {}", floor("opensuse_leap_min")),
                "opensuse_leap_support_ends",
                "opensuse_leap_next_review",
            ),
            (
                "any Linux",
                format!("glibc {glibc} "),
                "ubuntu_support_ends",
                "linux_glibc_next_review",
            ),
        ] {
            let cells: Vec<&str> = table
                .lines()
                .find(|line| line.starts_with(&format!("| {platform} |")))
                .unwrap_or_else(|| panic!("README.md's Supported OS table has no {platform} row"))
                .split('|')
                .map(str::trim)
                .collect();
            assert_eq!(cells.len(), 6, "README.md's {platform} row has four cells");
            // The text after a floor says how it is enforced.
            assert!(
                cells[2].starts_with(&minimum) && (minimum.ends_with(' ') || cells[2] == minimum),
                "README.md's {platform} row gives {:?} where packaging/support-floors.toml has \
                 {minimum:?}",
                cells[2]
            );
            for (cell, key) in [(cells[3], ends), (cells[4], review)] {
                let date = as_written(floor(key));
                assert!(
                    cell.starts_with(&date),
                    "README.md's {platform} row gives {cell:?} where packaging/support-floors.toml's \
                     `{key}` is {date:?}"
                );
            }
        }
        let downloads = read(".github/release-downloads.md");
        let glibc_named = format!("glibc {glibc} or newer");
        for needle in [&macos_named, &windows, &glibc_named] {
            assert!(
                downloads.contains(needle),
                ".github/release-downloads.md does not state the floor {needle:?}"
            );
        }
    }

    #[test]
    fn config_path_lands_in_a_per_user_notepad_extra_dir() {
        // On every system the settings are in `.../notepad-extra/preferences.json`, in
        // a folder of the user. (In CI there is always a HOME or an APPDATA.)
        let path = config_path().expect("a config path in the test environment");
        assert_eq!(path.file_name().unwrap(), "preferences.json");
        assert_eq!(path.parent().unwrap().file_name().unwrap(), "notepad-extra");
    }

    // ---- External-change watch (#51) ----

    /// A fingerprint for a file that another program has changed. It is different from
    /// any that [`open_file`] leaves.
    fn changed_meta() -> DiskMeta {
        DiskMeta {
            modified: None,
            len: 4242,
            hash: 0xDEAD_BEEF,
        }
    }

    /// The fingerprint of a file that is being written.
    fn half_written() -> DiskMeta {
        DiskMeta {
            len: 1,
            ..changed_meta()
        }
    }

    /// The file of document `id` was checked after a report of the watch, and `meta` is
    /// its fingerprint.
    fn checked(shell: &mut Shell, id: TabId, meta: Option<DiskMeta>) {
        let doc = shell.core.docs.iter().find(|d| d.id == id);
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            path: doc.and_then(|doc| doc.path.clone()).unwrap_or_default(),
            base: doc.and_then(|doc| doc.disk_meta().copied()),
            meta: meta.ok_or(GONE),
        });
    }

    #[test]
    fn a_file_saved_in_another_encoding_by_another_program_survives_reload_and_save() {
        // Regression (#287): `Reload` showed U+FFFD for the `é`, and the next save wrote
        // that into the file. A file with a very long line is read by `Load anyway`.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        for tail in [String::new(), "a".repeat(LARGE_FILE_LINE_BYTES)] {
            std::fs::write(&path, "café").expect("write the file");
            let (mut shell, _) = Shell::new();
            drop_file(&mut shell, &path);
            let latin = [b"caf\xe9 cr\xe8me", tail.as_bytes()].concat();
            std::fs::write(&path, &latin).expect("change the file");
            let id = shell.core.active_doc().id;
            update_and_finish(&mut shell, Message::ReloadChangedFile(id));
            if !tail.is_empty() {
                let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
            }
            assert!(shell.core.active_doc().content() == format!("café crème{tail}"));
            assert_eq!(shell.status().encoding, "Windows-1252");

            let _ = shell.update(Message::Edit(paste("!")));
            update_and_finish(&mut shell, Message::Save);
            let saved = std::fs::read(&path).expect("read the file");
            assert!(saved == [b"!", latin.as_slice()].concat());
        }
    }

    #[test]
    fn a_reload_after_an_encoding_was_chosen_but_not_saved_shows_the_file() {
        // Regression (#213): the UTF-8 file was read as UTF-16.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("abc.txt");
        std::fs::write(&path, "abc").expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        let _ = shell.update(Message::SetEncoding("UTF-16 LE".to_string()));
        std::fs::write(&path, "abcd").expect("change the file");
        let id = shell.core.active_doc().id;
        update_and_finish(&mut shell, Message::ReloadChangedFile(id));
        let doc = shell.core.active_doc();
        assert_eq!((doc.content(), doc.dirty()), ("abcd", false));
        assert_eq!(shell.status().encoding, "UTF-8");
    }

    #[test]
    fn a_reload_keeps_the_encoding_the_file_was_reopened_in() {
        // Letters of ASCII look like UTF-8, so recognising the encoding again would lose
        // the choice.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("plain.txt");
        std::fs::write(&path, "plain").expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        update_and_finish(&mut shell, Message::ReopenAs("ISO-8859-2".to_string()));
        std::fs::write(&path, "changed").expect("change the file");
        let id = shell.core.active_doc().id;
        update_and_finish(&mut shell, Message::ReloadChangedFile(id));
        assert_eq!(shell.core.active_doc().content(), "changed");
        assert_eq!(shell.status().encoding, "ISO-8859-2");
    }

    #[test]
    fn a_disk_change_arms_the_reload_bar_for_a_clean_tab() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        // The file has been read and hashed, and this is the result.
        checked(&mut shell, id, Some(changed_meta()));
        assert!(matches!(
            shell.core.active_doc().disk_status,
            DiskStatus::Modified(_)
        ));
        let _ = shell.view(); // the disk-changed bar can be built
    }

    #[test]
    fn a_deleted_file_marks_the_tab_gone_and_keeps_the_text() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, None);
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "hello",
            "the buffer is kept in memory when the source file is gone"
        );
        let _ = shell.view(); // the bar for a deleted file can be built
    }

    #[test]
    fn every_tab_with_the_file_is_told_about_a_change() {
        // Regression (#209): the search stopped at the first tab with that path, and the
        // other one overwrote the change without asking. Two tabs get the same file by
        // `Save As`.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let name = path.to_str().expect("a UTF-8 path");
        let (mut shell, _) = Shell::new();
        let first = open_file(&mut shell, name, "hello");
        let other = open_file(&mut shell, "/tmp/other.txt", "hello");
        let _ = shell.update(Message::NewTab);
        let second = shell.core.active_doc().id;
        let disk = shell.core.docs[0]
            .disk_meta()
            .copied()
            .expect("a fingerprint");
        saved(&mut shell, second, name, disk);

        check_file(&mut shell, &path);
        let told: Vec<TabId> = shell
            .core
            .docs
            .iter()
            .filter(|d| d.disk_status.is_announced())
            .map(|d| d.id)
            .collect();
        assert_eq!(told, [first, second], "both tabs are told, and not {other}");
    }

    #[test]
    fn keep_mine_dismisses_the_disk_changed_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(keep(&shell));
        assert!(!shell.announces_disk_change());
    }

    /// `first.txt` and `second.txt` have unsaved edits, and another program has changed
    /// both. The bar is drawn for `second.txt`, but when the app gets `answer` to it, the
    /// other tab is the active one. This checks that the other tab is left alone, and
    /// returns the document of `second.txt`.
    fn answer_after_a_tab_switch(answer: impl Fn(&Shell) -> Message) -> core::Document {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        for name in ["first.txt", "second.txt"] {
            let path = dir.path().join(name);
            std::fs::write(&path, "old").expect("seed the file");
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
            let _ = shell.update(Message::Edit(paste("mine, ")));
            std::fs::write(&path, format!("{name}, changed")).expect("change the file");
            check_file(&mut shell, &path);
        }
        let answer = answer(&shell);

        let _ = shell.update(Message::TabSelected(0));
        let results = finish(shell.update(answer));
        deliver(&mut shell, results);

        let first = shell.core.active_doc();
        assert_eq!(
            (first.title().into_owned(), first.content()),
            ("first.txt".into(), "mine, old")
        );
        assert!(first.disk_status.is_announced());
        assert_eq!(shell.active_editor().text(), "mine, old");
        shell.core.docs[1].clone()
    }

    #[test]
    fn reload_is_for_the_file_that_the_bar_names() {
        // Regression (#393): the active tab lost its unsaved text.
        let second = answer_after_a_tab_switch(|shell| {
            Message::ReloadChangedFile(shell.core.active_doc().id)
        });
        assert_eq!(second.content(), "second.txt, changed");
        assert!(!second.disk_status.is_announced());
    }

    #[test]
    fn keep_mine_is_for_the_file_that_the_bar_names() {
        // Regression (#393): the bar of the active tab went away instead.
        let second = answer_after_a_tab_switch(keep);
        assert_eq!(second.content(), "mine, old");
        assert!(!second.disk_status.is_announced());
    }

    /// Regression (#305). The file is deleted, or is there again, at the moment of the click.
    #[test]
    fn keep_mine_is_for_what_the_bar_said() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let changed = |shell: &mut Shell, id| {
            std::fs::write(&path, "changed").expect("change the file");
            checked(shell, id, Some(changed_meta()));
        };
        let deleted = |shell: &mut Shell, id| {
            std::fs::remove_file(&path).expect("delete the file");
            checked(shell, id, None);
        };
        type Happens<'a> = &'a dyn Fn(&mut Shell, TabId);
        let ways: [[Happens; 2]; 2] = [[&changed, &deleted], [&deleted, &changed]];
        for [before, then] in ways {
            let (mut shell, _) = Shell::new();
            std::fs::write(&path, "old").expect("seed the file");
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
            before(&mut shell, id);
            let late = keep(&shell);
            then(&mut shell, id);
            let _ = shell.update(late);
            assert!(shell.announces_disk_change(), "nobody has read that");
            let _ = shell.update(keep(&shell));
            assert!(!shell.announces_disk_change());
        }

        // The bar still says the same if the file has only changed once more.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
        changed(&mut shell, id);
        let (early, said) = (keep(&shell), shell.core.active_doc().disk_status);
        checked(&mut shell, id, Some(half_written()));
        assert_ne!(shell.core.active_doc().disk_status, said);
        let _ = shell.update(early);
        assert!(!shell.announces_disk_change());
    }

    #[test]
    fn save_as_in_the_bar_is_for_the_file_that_the_bar_names() {
        // Regression (#447): the user picked a name, and the text of the active tab was saved
        // under it.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/first.txt", "first");
        let second = open_file(&mut shell, "/tmp/second.txt", "second");
        let _ = shell.update(Message::TabSelected(0));
        let task = shell.update(Message::SaveTabAs(second));
        assert_eq!(task.units(), 1, "the file picker opens");
        let _ = shell.update(close_tab(&shell, 1));
        let task = shell.update(Message::SaveTabAs(second));
        assert_eq!(task.units(), 0, "no file picker for the active tab");
    }

    #[test]
    fn our_own_save_is_not_mistaken_for_an_external_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "hello").unwrap();
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.clone()));
        let _ = shell.update(Message::Edit(paste("oh ")));
        // In this encoding the file has other bytes than the text in the app.
        let _ = shell.update(Message::SetEncoding("UTF-16 LE".into()));
        // The write is done, and the tab remembers the file as it is now...
        update_and_finish(&mut shell, Message::Save);
        let saved = watch::fingerprint(&path, &std::fs::read(&path).unwrap());
        assert_eq!(shell.core.active_doc().disk_meta(), Some(&saved));
        // ...and then the watcher reports our own write. That must change nothing and
        // show no bar.
        update_and_finish(&mut shell, watched(&path));
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    /// A save can put a new file in the place of the old one (ADR-0236). The tab has to
    /// remember the new one, also if the file was opened through a link.
    #[cfg(unix)]
    #[test]
    fn a_check_after_our_own_save_finds_nothing_new() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        let link = dir.path().join("link.txt");
        std::fs::write(&file, "old").expect("seed the file");
        std::os::unix::fs::symlink(&file, &link).expect("link to the file");
        for path in [file, link] {
            let (mut shell, _) = Shell::new();
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
            let encoding = shell.core.active_doc().encoding;
            // Not as long as "old". Both writes can get the same time, and then only the length
            // tells them apart (#583).
            let text = "newer".to_string();
            let _ = shell.update(Message::SavePicked {
                id,
                path: Some(path.clone()),
            });
            let saved = write_document(id, path.clone(), text, core::EndOfLine::Lf, encoding, None);
            let _ = shell.update(saved);
            // The watcher reports the save. There is nothing to read or to announce.
            let check = shell.update(watched(&path));
            assert_eq!(check.units(), 0);
            assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        }
    }

    #[test]
    fn saving_over_a_changed_file_raises_then_cancels_the_overwrite_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        // The user has unsaved edits, and then the file changes on disk.
        let _ = shell.update(Message::Edit(paste(" world")));
        assert!(shell.core.active_doc().dirty());
        checked(&mut shell, id, Some(changed_meta()));
        // Ctrl+S now asks before it writes over the newer file.
        let _ = shell.update(Message::Save);
        assert!(
            shell.asks_to_overwrite().is_some(),
            "a stale save arms the overwrite bar rather than writing"
        );
        assert!(!offers_reload(&shell), "one card about the file is enough");
        // Cancel does not write. The text and the file stay as they are.
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        assert!(shell.asks_to_overwrite().is_none());
        assert!(offers_reload(&shell));
        assert!(
            shell.core.active_doc().dirty(),
            "the buffer keeps its unsaved edits"
        );
    }

    /// Opens a file with an unsaved edit in it, which another program has then changed.
    fn open_edited_and_changed(shell: &mut Shell, path: &str) -> TabId {
        let id = open_file(shell, path, "hello");
        let _ = shell.update(Message::Edit(paste("!")));
        checked(shell, id, Some(changed_meta()));
        id
    }

    /// The document that the overwrite bar is about, if it is shown.
    fn overwrite_question(shell: &Shell) -> Option<TabId> {
        shell.asks_to_overwrite()
    }

    /// The path of document `id`.
    fn path_of(shell: &Shell, id: TabId) -> PathBuf {
        let doc = shell.core.docs.iter().find(|d| d.id == id);
        let path = doc.and_then(|doc| doc.path.clone());
        path.expect("an open document with a file")
    }

    /// The write of document `id` is done.
    fn written(shell: &mut Shell, id: TabId) {
        let path = path_of(shell, id);
        saved(shell, id, path.to_str().unwrap(), changed_meta());
    }

    /// The write of document `id` is done, and it was this `text`.
    fn written_as(shell: &mut Shell, id: TabId, text: &str) {
        let _ = shell.update(file_saved(id, path_of(shell, id), text, Ok(changed_meta())));
    }

    /// The write of document `id` has failed.
    fn write_failed(shell: &mut Shell, id: TabId) {
        let _ = shell.update(file_saved(
            id,
            path_of(shell, id),
            String::new(),
            Err(NotSaved::Failed("disk full".into())),
        ));
    }

    fn is_open(shell: &Shell, id: TabId) -> bool {
        shell.core.docs.iter().any(|d| d.id == id)
    }

    /// Answers the overwrite question that is open now.
    fn answer_overwrite(shell: &mut Shell, choice: OverwriteChoice) -> Task<Message> {
        let id = overwrite_question(shell).expect("an open question");
        shell.update(Message::OverwriteChoiceMade { id, choice })
    }

    fn offers_reload(shell: &Shell) -> bool {
        iced_test::simulator(shell.view()).find("Reload").is_ok()
    }

    #[test]
    fn reload_is_not_offered_while_quitting_waits_for_a_write() {
        // The second click of a double click on Overwrite must not press Reload for
        // the active tab and throw its text away (#207).
        let (mut shell, _) = Shell::new();
        let first = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        open_edited_and_changed(&mut shell, "/tmp/second.txt");
        assert!(offers_reload(&shell));
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert!(!offers_reload(&shell));
        // The app stays open if the write fails, and the bar is back.
        write_failed(&mut shell, first);
        assert!(offers_reload(&shell));
    }

    #[test]
    fn reload_is_not_offered_while_another_tab_waits_for_its_write_to_close() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        open_edited_and_changed(&mut shell, "/tmp/second.txt");
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert!(!offers_reload(&shell));
        write_failed(&mut shell, id);
        assert!(offers_reload(&shell));
        // The same when the file picker is closed without a choice.
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = answer_overwrite(&mut shell, OverwriteChoice::SaveAs);
        assert!(!offers_reload(&shell));
        let _ = shell.update(Message::SavePicked { id, path: None });
        assert!(offers_reload(&shell));
    }

    #[test]
    fn reload_is_not_offered_while_the_tab_is_being_saved() {
        // Regression (#334): the second click of a double click on Overwrite pressed
        // Reload, and what the user had saved was in neither the tab nor the file.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "from another program").expect("a file");
        let name = path.to_str().unwrap();
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, name);
        let _ = shell.update(Message::NewTab);
        let second = shell.core.active_doc().id;
        saved(&mut shell, second, name, changed_meta());
        let _ = shell.update(Message::TabSelected(0));
        assert!(offers_reload(&shell));
        let _ = shell.update(Message::Save);
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert!(!offers_reload(&shell));
        // Another tab with the file does hear of the change.
        let _ = shell.update(Message::TabSelected(1));
        assert!(!offers_reload(&shell));
        check_file(&mut shell, &path);
        assert!(offers_reload(&shell));
        // If the write fails, the file can be anything, and the bar is back.
        let _ = shell.update(Message::TabSelected(0));
        write_failed(&mut shell, id);
        assert!(offers_reload(&shell));
    }

    #[test]
    fn the_file_is_looked_at_after_a_save_and_not_during_it() {
        // On some drives the window would stand still until the write is done (#353). This
        // file does not exist, so one look is enough to see that it is gone.
        for result in [
            Ok(changed_meta()),
            Err(NotSaved::Failed("disk full".into())),
        ] {
            let (mut shell, _) = Shell::new();
            let path = tempfile::tempdir().expect("tempdir").path().join("a.txt");
            let id = open_file(&mut shell, path.to_str().unwrap(), "one");
            let status = |shell: &Shell| shell.core.active_doc().disk_status;
            let _ = shell.update(Message::Save);
            check_file(&mut shell, &path);
            assert_eq!(status(&shell), DiskStatus::InSync);
            let done = file_saved(id, path, "one", result);
            update_and_finish(&mut shell, done);
            assert_eq!(
                status(&shell),
                DiskStatus::Gone {
                    answered: false,
                    look: GONE
                }
            );
        }
    }

    #[test]
    fn what_another_program_writes_during_a_save_is_announced_after_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let [old, new] = ["old.txt", "new.txt"].map(|name| dir.path().join(name));
        for path in [&old, &new] {
            for (on_disk, is_change) in [("one", false), ("from another program", true)] {
                let (mut shell, _) = Shell::new();
                let id = open_file(&mut shell, old.to_str().unwrap(), "one");
                // "Save", or "Save As" if this is the new file.
                let _ = shell.update(Message::SavePicked {
                    id,
                    path: Some(path.clone()),
                });
                std::fs::write(path, on_disk).expect("a file");
                let done = file_saved(
                    id,
                    path.clone(),
                    "one",
                    Ok(DiskMeta {
                        modified: None,
                        ..watch::fingerprint(path, b"one")
                    }),
                );
                update_and_finish(&mut shell, done);
                assert_eq!(offers_reload(&shell), is_change);
            }
        }
    }

    #[test]
    fn the_app_closes_before_it_looks_at_the_saved_file() {
        // What was typed during that look was gone, because the core had already decided
        // to close the app.
        use iced_test::futures::futures::{StreamExt, executor::block_on};
        use iced_test::runtime::{Action, task::into_stream};
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "from another program").expect("a file");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().unwrap(), "one");
        let _ = shell.update(Message::Save);
        let _ = shell.update(Message::QuitRequested);
        let task = shell.update(file_saved(id, path, "one", Ok(changed_meta())));
        let mut work = into_stream(task).expect("a window to close");
        assert!(matches!(block_on(work.next()), Some(Action::Window(_))));
        let look = block_on(work.next());
        let is_look = |action| matches!(action, Action::Output(Message::DiskEvent { .. }));
        assert!(look.is_some_and(is_look));
    }

    #[test]
    fn a_check_that_ends_after_a_save_does_not_announce_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (on_disk, is_change) in [("one", false), ("from another program", true)] {
            // A file that is not there yet, so that `base` and `disk` always differ.
            let path = dir.path().join(format!("{is_change}.txt"));
            let (mut shell, _) = Shell::new();
            let id = open_file(&mut shell, path.to_str().unwrap(), "one");
            // The check began during the save, with what the tab remembered then.
            let base = shell.core.active_doc().disk_meta().copied();
            std::fs::write(&path, "one").expect("a file");
            let disk = watch::fingerprint(&path, b"one");
            saved(&mut shell, id, path.to_str().unwrap(), disk);
            std::fs::write(&path, on_disk).expect("a file");
            let result = Message::DiskChangeObserved {
                id,
                path: path.clone(),
                base,
                meta: Ok(half_written()),
            };
            update_and_finish(&mut shell, result);
            assert_eq!(offers_reload(&shell), is_change);
        }
    }

    #[test]
    fn the_question_about_quitting_counts_again_when_a_save_ends() {
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "hello");
            let _ = shell.update(Message::Edit(paste("!")));
            let _ = shell.update(Message::Save);
            id
        });
        let _ = shell.update(Message::QuitRequested);
        assert_eq!(shell.asks_to_quit(), Some(vec![first, second]));
        written(&mut shell, first);
        assert_eq!(shell.asks_to_quit(), Some(vec![second]));
        written(&mut shell, second);
        assert_eq!(shell.asks_to_quit(), None);
    }

    #[test]
    fn an_answer_to_a_question_that_is_gone_does_nothing() {
        // iced may handle a finished write before a click on the bar as it was drawn
        // before that write. The bar is then about the next file.
        let (mut shell, _) = Shell::new();
        let first = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        let second = open_edited_and_changed(&mut shell, "/tmp/second.txt");
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        written(&mut shell, first);
        assert_eq!(overwrite_question(&shell), Some(second));
        let task = shell.update(Message::OverwriteChoiceMade {
            id: first,
            choice: OverwriteChoice::Overwrite,
        });
        assert_eq!(task.units(), 0, "nothing is written");
        assert_eq!(overwrite_question(&shell), Some(second));
    }

    #[test]
    fn the_overwrite_question_goes_away_with_its_tab_and_quitting_goes_on() {
        // Regression (#313): the question stayed, and the app asked about nothing more.
        let close = |shell: &mut Shell, id| {
            let choice = CloseChoice::Discard;
            update_and_finish(shell, Message::CloseChoiceMade { id, choice })
        };
        let (mut shell, _) = Shell::new();
        let first = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        let second = open_edited_and_changed(&mut shell, "/tmp/second.txt");
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        assert_eq!(overwrite_question(&shell), Some(first));
        assert!(!close(&mut shell, first), "the second file is not saved");
        assert_eq!(overwrite_question(&shell), Some(second));
        // What is typed now is asked about after that.
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("typed later")));
        assert!(!close(&mut shell, second));
        assert_eq!(overwrite_question(&shell), None);
        assert_eq!(shell.asks_to_quit(), Some(vec![shell.core.active_doc().id]));

        // Without another file, the app closes.
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        assert!(close(&mut shell, id));
    }

    #[test]
    fn saving_the_file_that_is_being_asked_about_does_not_call_off_its_close() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = shell.update(Message::Save);
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        written(&mut shell, id);
        assert!(!is_open(&shell, id));
    }

    #[test]
    fn a_closed_file_picker_leaves_the_question_that_came_up_meanwhile() {
        // Regression (#575): the tab has the loaded text, so only the question keeps it
        // open.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::SaveTabAs(id));
        let _ = shell.update(Message::Save);
        let _ = shell.update(Message::SavePicked { id, path: None });
        assert_eq!(overwrite_question(&shell), Some(id));
        assert!(shell.core.is_unsaved(id));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        assert!(!shell.core.is_unsaved(id));
    }

    #[test]
    fn a_closed_file_picker_calls_off_closing_and_quitting_although_the_question_stays() {
        // Regression (#575): the tab closed, and the app quit, although the picker had
        // been closed without a choice.
        for quits in [false, true] {
            let (mut shell, _) = Shell::new();
            let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
            if quits {
                let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
            } else {
                let choice = CloseChoice::Save;
                let _ = shell.update(Message::CloseChoiceMade { id, choice });
            }
            let _ = answer_overwrite(&mut shell, OverwriteChoice::SaveAs);
            let _ = shell.update(Message::Save);
            let _ = shell.update(Message::SavePicked { id, path: None });
            assert!(!shell.core.closing_waits_for_save(), "quits: {quits}");
            assert_eq!(overwrite_question(&shell), Some(id));
        }
    }

    #[test]
    fn a_closed_file_picker_ends_the_wait_of_its_tab_while_another_tab_is_asked_about() {
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "hello");
            checked(&mut shell, id, Some(changed_meta()));
            let _ = shell.update(Message::Save);
            id
        });
        let _ = shell.update(Message::SaveTabAs(second));
        let _ = shell.update(Message::SavePicked {
            id: second,
            path: None,
        });
        assert_eq!(shell.core.unsaved(), [first]);
    }

    #[test]
    fn the_message_about_a_changed_file_offers_save_as_while_the_app_asks_about_overwriting() {
        // Regression (#575): beside the question about quitting it offered "Reload" as if
        // nothing could be lost.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "mine");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Save);
        let _ = shell.update(Message::QuitRequested);
        let mut ui = iced_test::simulator(shell.view());
        let says = "\u{201c}a.txt\u{201d} changed on disk, and you have unsaved edits.";
        assert!(ui.find(says).is_ok());
        assert!(ui.find("Save As\u{2026}").is_ok());
    }

    #[test]
    fn reopening_asks_while_the_app_asks_about_overwriting_the_file() {
        // Regression (#575): the loaded text, which the user has just wanted to save, was
        // replaced without a word.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Save);
        let _ = shell.update(reload_result(id, "/tmp/note.txt", "other", false));
        assert_eq!(shell.asks_to_load().len(), 1);
        assert_eq!(shell.core.active_doc().content(), "hello");
    }

    #[test]
    fn a_save_of_another_file_that_ends_leaves_the_question_about_overwriting() {
        // Regression (#575): the question went without an answer, the app quit, and the
        // newer text was in neither file.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "old");
        let _ = shell.update(Message::Edit(paste("1")));
        let _ = shell.update(Message::Save); // slow
        let _ = shell.update(Message::Edit(paste("2")));
        saved(&mut shell, id, "/tmp/b.txt", changed_meta());
        let theirs = DiskMeta {
            hash: 1,
            ..changed_meta()
        };
        checked(&mut shell, id, Some(theirs));
        let _ = shell.update(Message::Save);
        assert_eq!(overwrite_question(&shell), Some(id));
        let _ = shell.update(file_saved(id, "/tmp/a.txt", "1old", Ok(changed_meta())));
        assert_eq!(overwrite_question(&shell), Some(id));
        assert!(shell.core.is_unsaved(id));
    }

    #[test]
    fn cancelling_the_overwrite_question_calls_off_the_close_that_waits_for_it() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        assert_eq!(overwrite_question(&shell), Some(id));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        // A later save is an ordinary one again and closes nothing.
        written(&mut shell, id);
        assert!(is_open(&shell, id));
    }

    #[test]
    fn save_as_in_the_overwrite_question_is_about_the_file_it_names() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let _ = shell.update(Message::Save);
        open_file(&mut shell, "/tmp/active.txt", "another tab");
        // Save As in the toolbar is about the active tab, so the question stays.
        let _ = shell.update(Message::SaveAs);
        assert_eq!(overwrite_question(&shell), Some(id));
        // The one in the question asks for a place for the tab it names. There is no such tab
        // here, so there is nothing to ask for, although another tab is active.
        shell.ask(
            Question::Overwrite(PendingOverwrite {
                id: id + 100,
                title: "closed.txt".into(),
                path: None,
                look: None,
            }),
            false,
        );
        let task = answer_overwrite(&mut shell, OverwriteChoice::SaveAs);
        assert_eq!(task.units(), 0, "no file picker for the active tab");
    }

    #[test]
    fn save_as_in_the_toolbar_takes_the_place_of_the_question_about_its_tab() {
        let (mut shell, _) = Shell::new();
        open_edited_and_changed(&mut shell, "/tmp/note.txt");
        let _ = shell.update(Message::Save);
        let task = shell.update(Message::SaveAs);
        assert_eq!(task.units(), 1, "the file picker opens");
        assert_eq!(overwrite_question(&shell), None);
    }

    /// Opens a file with a BOM and a byte that is not valid UTF-8 (#214).
    fn open_unreadable(shell: &mut Shell, path: &str) -> TabId {
        let _ = shell.update(file_read(path, read_as(b"\xEF\xBB\xBFa\xFFb\n")));
        shell.core.active_doc().id
    }

    /// Whether the window shows exactly this text somewhere.
    fn shows(shell: &Shell, text: &str) -> bool {
        iced_test::simulator(shell.view()).find(text).is_ok()
    }

    #[test]
    fn a_file_with_unreadable_bytes_says_so_and_asks_before_a_save() {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        assert!(shows(
            &shell,
            "Error: Parts of \u{201c}old.txt\u{201d} could not be read and show as \u{FFFD}. If the \
             encoding is wrong, close this message and choose another one under \
             \u{201c}Reopen as\u{2026}\u{201d}."
        ));
        let _ = shell.update(Message::Save);
        assert!(shows(
            &shell,
            "Parts of \u{201c}old.txt\u{201d} could not be read. Overwrite it and lose them?"
        ));
        let task = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        assert_eq!(task.units(), 0, "nothing is written");
        let _ = shell.update(Message::Save);
        assert_eq!(overwrite_question(&shell), Some(id));
        let task = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert_eq!(task.units(), 1, "the file is written");
        // One more save waits for the first one, and its answer holds for both (#353).
        assert_eq!(shell.update(Message::Save).units(), 0);
        assert_eq!(overwrite_question(&shell), None);
        written(&mut shell, id);
        assert_eq!(shell.update(Message::Save).units(), 1, "and again");
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn one_question_names_both_reasons_not_to_overwrite_a_file() {
        for kept in [false, true] {
            both_reasons_in_one_question(kept);
        }
    }

    /// `kept` is whether the user answers "Keep mine" before the save.
    fn both_reasons_in_one_question(kept: bool) {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        checked(&mut shell, id, Some(changed_meta()));
        // The message about the bytes does not take the place of this one.
        assert!(shell.error.is_some());
        assert!(shows(&shell, "\u{201c}old.txt\u{201d} changed on disk."));
        if kept {
            let _ = shell.update(keep(&shell));
        }
        let _ = shell.update(Message::Save);
        assert!(shows(
            &shell,
            "\u{201c}old.txt\u{201d} changed on disk since you opened it, and parts of it could \
             not be read. Overwrite it?"
        ));
        let task = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert_eq!(task.units(), 1, "one answer is enough");
        written(&mut shell, id);
        // Only the change on disk is left when all bytes could be read.
        let _ = shell.update(reload_result(id, "/tmp/old.txt", "ab", true));
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Save);
        assert!(shows(
            &shell,
            "\u{201c}old.txt\u{201d} changed on disk since you opened it. Overwrite it?"
        ));
    }

    #[test]
    fn reading_a_file_again_takes_back_the_question_about_overwriting_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("old.txt");
        std::fs::write(&path, "all of it").expect("seed the file");
        let path = path.to_str().expect("UTF-8");
        for disk in [true, false] {
            for open in [open_unreadable, open_edited_and_changed] {
                let (mut shell, _) = Shell::new();
                let id = open(&mut shell, path);
                let lossy = shell.core.active_doc().lossy();
                let step = format!("disk = {disk}, lossy = {lossy}");
                let _ = shell.update(Message::Edit(paste("!")));
                let choice = CloseChoice::Save;
                let _ = shell.update(Message::CloseChoiceMade { id, choice });
                assert_eq!(overwrite_question(&shell), Some(id), "{step}");
                // Another file that is read does not matter.
                open_file(&mut shell, "/tmp/other.txt", "other");
                assert_eq!(overwrite_question(&shell), Some(id), "{step}");
                let _ = shell.update(reload_result(id, path, "all of it", disk));
                if !disk {
                    // "Reopen as…" asks first, because of the unsaved changes (#212).
                    assert_eq!(shell.questions.len(), 2, "{step}");
                    let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
                }
                assert!(shell.questions.is_empty(), "{step}");
                // The tab no longer waits for a save to close.
                written(&mut shell, id);
                assert!(is_open(&shell, id), "{step}");
            }
        }
    }

    #[test]
    fn reading_another_file_again_leaves_the_overwrite_question() {
        let (mut shell, _) = Shell::new();
        let other = open_file(&mut shell, "/tmp/other.txt", "other");
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Save);
        for disk in [true, false] {
            let _ = shell.update(reload_result(other, "/tmp/other.txt", "other again", disk));
            assert_eq!(overwrite_question(&shell), Some(id), "disk = {disk}");
        }
    }

    #[test]
    fn a_refused_reopen_leaves_the_overwrite_question() {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Save);
        let strict = core::Decode::Strict(core::FileEncoding::default());
        let _ = shell.update(file_read_again(
            id,
            "/tmp/old.txt",
            strict,
            read_as(b"a\xFFb"),
        ));
        assert!(shell.error.is_some());
        assert_eq!(overwrite_question(&shell), Some(id));
    }

    #[test]
    fn the_overwrite_question_says_what_is_true_of_its_own_file_and_not_of_the_active_tab() {
        let (mut shell, _) = Shell::new();
        open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::Save);
        open_file(&mut shell, "/tmp/active.txt", "another tab");
        assert!(shows(
            &shell,
            "Parts of \u{201c}old.txt\u{201d} could not be read. Overwrite it and lose them?"
        ));
    }

    #[test]
    fn a_finished_save_takes_back_the_question_of_a_second_save() {
        // Ctrl+S comes while the file picker of `Save As` is still open, and then the user
        // picks the same file there. The question must not stay and say that another
        // program has changed it.
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/old.txt");
        let other = open_file(&mut shell, "/tmp/other.txt", "other");
        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::SaveAs);
        let _ = shell.update(Message::Save);
        let path = Some(PathBuf::from("/tmp/old.txt"));
        let _ = shell.update(Message::SavePicked { id, path });
        assert_eq!(overwrite_question(&shell), Some(id));
        // The save of another file has nothing to do with it.
        let _ = shell.update(Message::TabSelected(1));
        let _ = shell.update(Message::Save);
        written(&mut shell, other);
        assert_eq!(overwrite_question(&shell), Some(id));
        written(&mut shell, id);
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn a_finished_save_as_takes_back_the_question_about_the_old_file() {
        let (mut shell, _) = Shell::new();
        let id = open_unreadable(&mut shell, "/tmp/old.txt");
        let _ = shell.update(Message::SaveAs);
        let _ = shell.update(Message::Save);
        let path = Some(PathBuf::from("/tmp/new.txt"));
        let _ = shell.update(Message::SavePicked { id, path });
        assert_eq!(overwrite_question(&shell), Some(id));
        saved(&mut shell, id, "/tmp/new.txt", changed_meta());
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn a_close_or_quit_goes_on_when_a_finished_save_takes_back_its_question() {
        use iced_test::futures::futures::executor::block_on_stream;
        // The user closes the tab or quits while the file picker of `Save As` is open, is
        // asked about overwriting, and then picks another file. Without newer text the tab
        // closes when the write is done. With newer text the app asks about that.
        for quit in [false, true] {
            for newer in [false, true] {
                let (mut shell, _) = Shell::new();
                let id = open_unreadable(&mut shell, "/tmp/old.txt");
                let _ = shell.update(Message::Edit(paste("first ")));
                let content = shell.core.active_doc().content().to_string();
                let _ = shell.update(Message::SaveAs);
                let _ = shell.update(if quit {
                    Message::QuitChoiceMade(QuitChoice::SaveAll)
                } else {
                    let choice = CloseChoice::Save;
                    Message::CloseChoiceMade { id, choice }
                });
                let path = Some(PathBuf::from("/tmp/new.txt"));
                let _ = shell.update(Message::SavePicked { id, path });
                if newer {
                    let _ = shell.update(Message::Edit(paste("second ")));
                }
                assert_eq!(overwrite_question(&shell), Some(id));
                let task = shell.update(Message::Saved {
                    id,
                    path: PathBuf::from("/tmp/new.txt"),
                    content,
                    encoding: shell.core.active_doc().encoding,
                    result: Ok(changed_meta()),
                });
                let step = format!("quit = {quit}, newer = {newer}");
                assert_eq!(overwrite_question(&shell), None, "{step}");
                assert_eq!(shell.asks_to_quit().is_some(), quit && newer, "{step}");
                assert_eq!(shell.asks_to_close().is_some(), !quit && newer, "{step}");
                assert_eq!(is_open(&shell, id), quit || newer, "{step}");
                // Quitting closes the window before anything else happens.
                let actions = iced_test::runtime::task::into_stream(task).expect("a task");
                let first = block_on_stream(actions).next();
                let closes = matches!(first, Some(iced_test::runtime::Action::Window(_)));
                assert_eq!(closes, quit && !newer, "{step}");
            }
        }
    }

    #[test]
    fn save_as_onto_the_same_file_by_another_path_asks_too() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("old.txt");
        let bytes = b"\xEF\xBB\xBFa\xFFb";
        std::fs::write(&path, bytes).expect("seed the file");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let mut others = vec!["old.txt", "sub/../old.txt"];
        #[cfg(unix)]
        std::os::unix::fs::symlink("old.txt", dir.path().join("link.txt")).expect("a link");
        if cfg!(unix) {
            others.push("link.txt");
        }
        let (mut shell, _) = Shell::new();
        // The picker never gives this path. A start from a terminal, with only the name
        // of the file, has the same effect.
        let own = dir.path().join("sub/../sub/../old.txt");
        let id = open_unreadable(&mut shell, own.to_str().expect("UTF-8"));
        for other in others {
            let picked = Some(dir.path().join(other));
            let task = shell.update(Message::SavePicked { id, path: picked });
            finish(task); // it only looks at the file
            let now = std::fs::read(&path).expect("read the file");
            assert_eq!(now, bytes, "{other}: nothing is written");
            assert_eq!(overwrite_question(&shell), Some(id), "{other}");
            let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        }
        // Other files are written at once: a new one, and one with the same bytes.
        std::fs::copy(&path, dir.path().join("copy.txt")).expect("a copy");
        for other in ["new.txt", "copy.txt"] {
            let picked = Some(dir.path().join(other));
            let task = shell.update(Message::SavePicked { id, path: picked });
            assert_eq!(task.units(), 1, "{other} is written");
            assert_eq!(overwrite_question(&shell), None, "{other}");
        }
        // Also when the tab's own file is gone and the new one does not exist yet.
        std::fs::remove_file(&path).expect("delete the file");
        let picked = Some(dir.path().join("rescued.txt"));
        let task = shell.update(Message::SavePicked { id, path: picked });
        assert_eq!(task.units(), 1, "the new file is written");
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn save_as_compares_only_with_the_file_of_its_own_tab() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        let [a, b] = ["a.txt", "b.txt"].map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, b"\xEF\xBB\xBFa\xFFb").expect("seed the file");
            open_unreadable(&mut shell, path.to_str().expect("UTF-8"))
        });
        // Neither of them is active, as when their tab waits to close or the app to quit.
        open_file(&mut shell, "/tmp/active.txt", "another tab");
        for (id, name) in [(a, "a.txt"), (b, "b.txt")] {
            let path = Some(dir.path().join("sub/..").join(name));
            let _ = shell.update(Message::SavePicked { id, path });
            assert_eq!(overwrite_question(&shell), Some(id), "{name}");
            let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        }
    }

    #[test]
    fn save_as_gives_a_file_that_could_be_read_the_name_that_was_picked() {
        use iced_test::futures::futures::{StreamExt, executor::block_on};
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let own = dir.path().join("note.txt");
        std::fs::write(&own, "text").expect("seed the file");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, own.to_str().expect("UTF-8"), "text");
        let picked = dir.path().join("sub/../note.txt");
        let task = shell.update(Message::SavePicked {
            id,
            path: Some(picked.clone()),
        });
        let mut stream = iced_test::runtime::task::into_stream(task).expect("a write");
        let Some(iced_test::runtime::Action::Output(done)) = block_on(stream.next()) else {
            panic!("the write reports back");
        };
        let _ = shell.update(done);
        assert_eq!(shell.core.active_doc().path, Some(picked));
    }

    #[test]
    fn a_reload_can_find_bytes_that_the_tab_could_not_have_before() {
        // Another program has written the file only up to the middle of a letter (#387).
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "\u{fc} caf\u{e9}");
        assert!(shell.error.is_none());
        let read = |decode| {
            let bytes = read_as(b"\xC3\xBC caf\xC3");
            file_read_again(id, "/tmp/note.txt", decode, bytes)
        };
        let utf_8 = core::FileEncoding::default();
        let _ = shell.update(read(core::Decode::Keep(utf_8)));
        assert_eq!(shell.core.active_doc().content(), "\u{fc} caf\u{FFFD}");
        assert!(shell.error.is_some());
        let _ = shell.update(Message::Save);
        assert_eq!(overwrite_question(&shell), Some(id));
        // "Reopen as…" with an encoding that has all of the bytes ends it.
        let latin = core::FileEncoding::from_label("Windows-1252").unwrap();
        let _ = shell.update(read(core::Decode::Strict(latin)));
        assert_eq!(shell.core.active_doc().content(), "Ã¼ cafÃ");
        assert!(shell.error.is_none());
        assert_eq!(shell.update(Message::Save).units(), 1);
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn an_in_sync_save_never_raises_the_overwrite_bar() {
        // A save must not ask anything if the file has not changed on disk.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Save);
        assert!(
            shell.asks_to_overwrite().is_none(),
            "a normal save writes straight through"
        );
    }

    /// The watcher reports `path`. If the app reads the file because of that, this returns
    /// the message with the result, which the app has not got yet.
    fn start_check(shell: &mut Shell, path: &Path) -> Vec<Message> {
        finish(shell.update(watched(path)))
    }

    /// The app gets `messages`.
    fn deliver(shell: &mut Shell, messages: Vec<Message>) {
        for message in messages {
            let _ = shell.update(message);
        }
    }

    /// The watcher reports `path`, and the app checks the file.
    fn check_file(shell: &mut Shell, path: &Path) {
        let result = start_check(shell, path);
        deliver(shell, result);
    }

    /// Another program writes `content` to `path`, and the file gets the time `modified`.
    fn write_with_time(path: &Path, content: &str, modified: std::time::SystemTime) {
        std::fs::write(path, content).expect("write the file");
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(modified))
            .expect("set its time");
    }

    #[test]
    fn a_file_moved_away_and_back_is_no_longer_announced() {
        // Regression (#232): the file has its old time and size again, so the check left
        // it alone, and with it the announcement. The next save then asked whether to
        // overwrite.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let elsewhere = dir.path().join("c.txt");
        std::fs::write(&path, "hello").expect("seed the file");
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");

        std::fs::rename(&path, &elsewhere).expect("move it away");
        check_file(&mut shell, &path);
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);

        std::fs::rename(&elsewhere, &path).expect("move it back");
        check_file(&mut shell, &path);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Save);
        assert!(shell.asks_to_overwrite().is_none(), "the save asks nothing");
    }

    #[test]
    fn keep_in_editor_ends_when_the_file_is_there_again() {
        // The file gets its old time and size back (#278), so only its content shows
        // whether there is something to announce. If it is then deleted again, that is new.
        let old_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        for (content, different) in [("hello", false), ("jello", true)] {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            write_with_time(&path, "hello", old_time);
            let (mut shell, _) = Shell::new();
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            let announced_by_check = |shell: &mut Shell| {
                check_file(shell, &path);
                shell.core.active_doc().disk_status.is_announced()
            };

            std::fs::remove_file(&path).expect("delete the file");
            assert!(announced_by_check(&mut shell));
            let _ = shell.update(keep(&shell));
            assert!(!announced_by_check(&mut shell), "still gone");

            write_with_time(&path, content, old_time);
            assert_eq!(announced_by_check(&mut shell), different, "{content}");
            std::fs::remove_file(&path).expect("delete it again");
            assert!(announced_by_check(&mut shell), "gone again after {content}");
        }
    }

    #[test]
    fn an_announcement_goes_away_only_when_the_file_has_its_old_content_back() {
        // Regression (#232). The time and the size alone do not tell: `jello` has those of
        // `hello`, and the next save would overwrite it without asking.
        let old_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        let new_time = old_time + std::time::Duration::from_secs(60);
        for deleted in [false, true] {
            for (content, time) in [
                ("hello", old_time),
                ("hello", new_time),
                ("jello", old_time),
                ("jello", new_time),
            ] {
                let dir = tempfile::tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                write_with_time(&path, "hello", old_time);
                let (mut shell, _) = Shell::new();
                open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
                // The tab has unsaved edits, and another one is selected.
                let _ = shell.update(Message::Edit(paste("mine, ")));
                let _ = shell.update(Message::NewTab);

                if deleted {
                    std::fs::remove_file(&path).expect("delete the file");
                } else {
                    write_with_time(&path, "changed", new_time);
                }
                check_file(&mut shell, &path);
                assert_ne!(shell.core.docs[0].disk_status, DiskStatus::InSync);

                write_with_time(&path, content, time);
                check_file(&mut shell, &path);
                assert_eq!(
                    shell.core.docs[0].disk_status == DiskStatus::InSync,
                    content == "hello",
                    "deleted before: {deleted}, now {content:?} with the time {time:?}"
                );
                assert_eq!(shell.core.docs[0].content(), "mine, hello");
            }
        }
    }

    #[test]
    fn a_slow_check_does_not_take_back_a_newer_announcement() {
        // The file is back, and the app reads it. That takes so long that the file changes
        // again before the result is there. At no moment may a save overwrite the change
        // without asking.
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        for (back_at, deleted) in [(1000, false), (1000, true), (1060, false), (1060, true)] {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            write_with_time(&path, "hello", time(1000));
            let (mut shell, _) = Shell::new();
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);

            write_with_time(&path, "hello", time(back_at));
            let slow = start_check(&mut shell, &path);
            if deleted {
                std::fs::remove_file(&path).expect("delete it again");
            } else {
                write_with_time(&path, "jello", time(1120));
            }
            let mut results = start_check(&mut shell, &path);
            results.extend(slow);
            while let Some(result) = results.pop() {
                results.extend(finish(shell.update(result)));
                assert_ne!(
                    shell.core.active_doc().disk_status,
                    DiskStatus::InSync,
                    "back at {back_at}, deleted again: {deleted}"
                );
            }
        }
    }

    #[test]
    fn a_slow_check_does_not_announce_a_change_that_is_gone_again() {
        // While the app reads the changed file, the old one is moved back, with its old time
        // and size. That is nothing new for the tab, but the result of the read is out of date.
        let (mut shell, path, dir) = open_a_real_file();
        let old = dir.path().join("old.txt");
        std::fs::rename(&path, &old).expect("move the file away");
        std::fs::write(&path, "changed").expect("write another one");
        let slow = start_check(&mut shell, &path);
        std::fs::rename(&old, &path).expect("move the file back");
        check_file(&mut shell, &path);
        for result in slow {
            update_and_finish(&mut shell, result);
        }
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    /// A tab with a file that holds `hello`. The file is deleted with the `TempDir`.
    fn open_a_real_file() -> (Shell, PathBuf, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "hello").expect("seed the file");
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        (shell, path, dir)
    }

    #[test]
    fn a_slow_check_does_not_bring_a_deleted_file_back() {
        // The file is changed and then deleted while the app still reads it. When the result
        // is there at last, the tab knows that the file is gone, and the user may have
        // answered that long ago (#278).
        for answered in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            std::fs::write(&path, "changed").expect("change the file");
            let slow = start_check(&mut shell, &path);
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);
            if answered {
                let _ = shell.update(keep(&shell));
            }
            deliver(&mut shell, slow);
            let gone = DiskStatus::Gone {
                answered,
                look: GONE,
            };
            assert_eq!(shell.core.active_doc().disk_status, gone);
        }
    }

    #[test]
    fn a_file_that_is_back_only_while_it_is_read_stays_gone() {
        // The file is gone, comes back with another text and is deleted again, and only then
        // the app has read it. The message changed to "changed on disk", for good, and the
        // answer was lost.
        for answered in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);
            if answered {
                let _ = shell.update(keep(&shell));
            }
            std::fs::write(&path, "changed").expect("another file");
            let slow = start_check(&mut shell, &path);
            std::fs::remove_file(&path).expect("delete it again");
            check_file(&mut shell, &path);
            deliver(&mut shell, slow);
            let gone = DiskStatus::Gone {
                answered,
                look: GONE,
            };
            assert_eq!(shell.core.active_doc().disk_status, gone);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_is_back_is_announced_although_the_drive_fails_after_that() {
        // The user has answered that the file is gone, so without the message a save would
        // write over the new one. A link to itself stands in for a drive that fails.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));
        std::fs::write(&path, "changed").expect("another file");
        let slow = start_check(&mut shell, &path);
        std::fs::remove_file(&path).expect("make room for the link");
        std::os::unix::fs::symlink(&path, &path).expect("a link to itself");
        deliver(&mut shell, slow);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    /// The file is deleted, and the user answers "Keep in editor". Then `path` leads to
    /// something that cannot be read. That is announced, but only once, and a save asks
    /// because it could write over it.
    fn announced_once_if_it_cannot_be_read(put_there: impl Fn(&Path)) {
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));

        put_there(&path);
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
        // Regression (#431): the answer did not hold.
        let _ = shell.update(keep(&shell));
        check_file(&mut shell, &path);
        assert!(!shell.core.active_doc().disk_status.is_announced());
        let _ = shell.update(Message::Save);
        assert!(shell.asks_to_overwrite().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_looked_at_is_announced() {
        // The app cannot tell whether the file is there again, as on a drive that no longer
        // answers. A link to itself stands in for that: looking at it fails, even for root.
        announced_once_if_it_cannot_be_read(|path| {
            std::os::unix::fs::symlink(path, path).expect("a link to itself");
        });
    }

    #[test]
    fn a_file_that_is_back_but_cannot_be_read_is_announced() {
        // A save would overwrite it (#278). A folder of that name stands in for such a file:
        // it is there, and reading it fails, even for root.
        announced_once_if_it_cannot_be_read(|path| {
            std::fs::create_dir(path).expect("something that cannot be read");
        });
    }

    #[test]
    fn another_file_that_cannot_be_read_either_is_announced_again() {
        // The answer is about the file that was there then (#431). A folder of that name stands
        // in for a file that cannot be read, and its time changes with what is put into it.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        std::fs::create_dir(&path).expect("something that cannot be read");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));
        check_file(&mut shell, &path);
        assert!(!shell.core.active_doc().disk_status.is_announced());

        // The clock for the time of a folder can stand still for up to 16 ms.
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(path.join("b.txt"), "b").expect("change its time");
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_file_that_can_be_read_again_is_announced() {
        // After "Keep in editor" for a file that cannot be read, another program allows the app
        // to read it. That changes neither its time nor its size.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let doc = shell.core.active_doc();
        let refused = Message::DiskChangeObserved {
            id: doc.id,
            path: path.clone(),
            base: doc.disk_meta().copied(),
            meta: Err(core::io::look_of(std::fs::metadata(&path))),
        };
        let _ = shell.update(refused);
        let _ = shell.update(keep(&shell));
        assert!(!shell.core.active_doc().disk_status.is_announced());

        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_file_that_is_back_is_announced_although_it_goes_on_changing() {
        // Each result is out of date when it arrives, as with a new log on a slow drive.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));

        std::fs::write(&path, "line 1\n").expect("a new file");
        let slow = start_check(&mut shell, &path);
        std::fs::write(&path, "line 1\nline 2\n").expect("one more line");
        deliver(&mut shell, slow);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn an_announcement_stays_if_the_file_is_gone_before_the_check_ends() {
        // The file has its old content back and is then deleted while the app reads it.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        check_file(&mut shell, &path);
        std::fs::write(&path, "hello").expect("change it back");
        let slow = start_check(&mut shell, &path);
        std::fs::remove_file(&path).expect("delete the file");
        deliver(&mut shell, slow);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_file_is_not_read_again_until_it_changes_again() {
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_with_time(&path, "hello", time(1000));
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        let reads = start_check(&mut shell, &path).len();
        assert_eq!(reads, 0, "nothing is announced");

        write_with_time(&path, "changed", time(1060));
        check_file(&mut shell, &path);
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        let reads = start_check(&mut shell, &path).len();
        assert_eq!(reads, 0, "the change is announced");
    }

    #[test]
    fn a_growing_file_is_read_once_and_not_for_each_new_line() {
        // Regression (#309): a log of 8 MB was read again for each line, for as long as the
        // message was shown, and also after "Keep mine".
        for answered in [false, true] {
            let (mut shell, path, dir) = open_a_real_file();
            std::fs::write(&path, "hello\n1").expect("a line");
            let read = start_check(&mut shell, &path);
            assert_eq!(read.len(), 1);
            deliver(&mut shell, read);
            assert!(shell.core.active_doc().disk_status.is_announced());
            if answered {
                let _ = shell.update(keep(&shell));
            }
            for lines in ["hello\n1\n2", "hello\n1\n2\n3", ""] {
                std::fs::write(&path, lines).expect("another line");
                let reads = start_check(&mut shell, &path).len();
                assert_eq!(reads, 0, "{lines:?}, answered: {answered}");
            }
            // The tab still knows its file by another path.
            let folder = dir.path().join("in");
            std::fs::create_dir(&folder).expect("a folder");
            drop_file(&mut shell, &folder.join("..").join("a.txt"));
            assert_eq!(shell.core.docs.len(), 1, "one tab for the file");
            // With the size of the loaded text, it can have its old content back.
            std::fs::write(&path, "hello").expect("the old content");
            check_file(&mut shell, &path);
            let status = shell.core.active_doc().disk_status;
            assert_eq!(status, DiskStatus::InSync, "answered: {answered}");
        }
    }

    #[test]
    fn a_kept_file_that_has_its_old_size_again_is_read_only_once() {
        // After "Keep mine" for a longer file, it can have its old content back when it has the
        // old size. If it does not, it need not be read at each report (#309).
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "hello, longer").expect("change the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));
        std::fs::write(&path, "jello").expect("the old size, but another text");
        for reads in [1, 0] {
            let read = start_check(&mut shell, &path);
            assert_eq!(read.len(), reads);
            deliver(&mut shell, read);
        }
    }

    #[test]
    fn a_file_that_is_being_read_is_looked_at_again_only_after_that() {
        // Regression (#309): on a slow drive a file was read many times at once.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let slow = start_check(&mut shell, &path);
        assert_eq!(slow.len(), 1);
        write_with_time(&path, "hello", std::time::SystemTime::UNIX_EPOCH);
        for _ in 0..3 {
            assert!(start_check(&mut shell, &path).is_empty(), "read twice");
        }
        // The first read says that the file has changed, and that is no longer so.
        for result in slow {
            update_and_finish(&mut shell, result);
        }
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        std::fs::write(&path, "changed").expect("change the file");
        assert_eq!(start_check(&mut shell, &path).len(), 1, "checked as before");
    }

    #[test]
    fn a_read_that_never_ends_is_no_obstacle_for_the_next_file_of_the_tab() {
        // The text on a drive that no longer answers is saved to another one. There, changes
        // have to be noticed, and the old file does not matter any more.
        let (mut shell, path, dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let hangs = start_check(&mut shell, &path);
        let id = shell.core.active_doc().id;
        let other = dir.path().join("other.txt");
        let to = Some(other.clone());
        update_and_finish(&mut shell, Message::SavePicked { id, path: to });
        assert_eq!(shell.core.active_doc().path, Some(other.clone()));

        std::fs::write(&other, "changed").expect("change the new file");
        check_file(&mut shell, &other);
        assert!(shell.core.active_doc().disk_status.is_announced());
        for result in hangs {
            assert!(finish(shell.update(result)).is_empty(), "nothing to read");
        }
        let status = shell.core.active_doc().disk_status;
        assert!(status.is_announced(), "the old file has no say in that");

        // If the tab gets the old file again, that is looked at like any other.
        let to = Some(path.clone());
        update_and_finish(&mut shell, Message::SavePicked { id, path: to });
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        std::fs::write(&path, "changed again").expect("change the old file");
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_yet_does_not_hold_up_the_others() {
        // A pipe that nobody writes to stands in for a file on a drive that hangs (#309). It
        // comes between the look at the file and the read.
        let (mut shell, slow, dir) = open_a_real_file();
        let other = dir.path().join("other.txt");
        std::fs::write(&other, "changed").expect("write the other file");
        open_file(&mut shell, other.to_str().expect("a UTF-8 path"), "hello");
        std::fs::write(&slow, "changed").expect("change the file");
        let report = first_message_of_a_new_watch(&shell);
        std::fs::remove_file(&slow).expect("take the file away");
        let made = std::process::Command::new("mkfifo").arg(&slow).status();
        assert!(made.expect("mkfifo").success());

        // The slow read ends after ten seconds at the latest, so a failure is no hang.
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let end_of_the_read = std::thread::spawn(move || {
            let _ = wait.recv_timeout(std::time::Duration::from_secs(10));
            std::fs::write(&slow, "at last").expect("let the read end");
        });
        // Like iced's window, this thread starts the reads and asks for what they found.
        let mut found = results(shell.update(report));
        let first = found.next();
        drop(done);
        assert_eq!(found.count(), 1, "the slow one");
        end_of_the_read.join().expect("write into the pipe");
        let Some(Message::DiskChangeObserved { path, .. }) = first else {
            panic!("no result: {first:?}");
        };
        assert_eq!(path, other, "the other file waits");
    }

    #[test]
    fn a_change_during_a_reload_stays_announced() {
        // The file changes again after `Reload` has read it, but before the app has the
        // text. The tab then remembers the time of `count 3` with the hash of `count 2`, so
        // time and size say that nothing has happened (#232).
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_with_time(&path, "count 1", time(1000));
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "count 1");
        write_with_time(&path, "count 2", time(1060));
        check_file(&mut shell, &path);

        let id = shell.core.active_doc().id;
        let reload = Message::ReloadChangedFile(id);
        let reloaded = finish(shell.update(reload));
        write_with_time(&path, "count 3", time(1120));
        let checked = start_check(&mut shell, &path);
        deliver(&mut shell, reloaded);
        for result in checked {
            update_and_finish(&mut shell, result);
        }
        assert_eq!(shell.core.active_doc().content(), "count 2");
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        check_file(&mut shell, &path);
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_change_that_keeps_the_size_is_announced_even_if_the_file_is_just_being_loaded() {
        // Regression (#384): the tab remembered the time of `count 3` with the content of
        // `count 2`. So nothing was announced, and a save overwrote it without asking.
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        type Load = fn(&Shell, &Path) -> Message;
        let loads: [(&str, Load); 3] = [
            ("opening", |_, path| Message::FileDropped(path.into())),
            ("Reload", |shell, _| {
                Message::ReloadChangedFile(shell.core.active_doc().id)
            }),
            ("Reopen as", |_, _| Message::ReopenAs("Windows-1252".into())),
        ];
        for (what, load) in loads {
            // The watch reports the change before or after the app has the text.
            for reported_before in [false, true] {
                let dir = tempfile::tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                write_with_time(&path, "count 1", time(1000));
                let (mut shell, _) = Shell::new();
                if what != "opening" {
                    drop_file(&mut shell, &path);
                }
                write_with_time(&path, "count 2", time(1060));
                let read = finish(shell.update(load(&shell, &path)));
                write_with_time(&path, "count 3", time(1120));
                if reported_before {
                    check_file(&mut shell, &path);
                }
                for message in read {
                    update_and_finish(&mut shell, message);
                }
                if what == "opening" {
                    start_watch(&mut shell);
                } else if !reported_before {
                    check_file(&mut shell, &path);
                }
                let doc = shell.core.active_doc();
                assert_eq!(doc.content(), "count 2", "{what}");
                assert!(
                    doc.disk_status.is_announced(),
                    "{what}, reported before: {reported_before}"
                );
            }
        }
    }

    /// A watch over the files of `shell` starts. Its messages arrive in the channel.
    fn messages_of_a_new_watch(shell: &Shell) -> std::sync::mpsc::Receiver<Message> {
        use iced::futures::executor::block_on_stream;
        let worker = watch_worker(&shell.watched);
        let (sender, messages) = std::sync::mpsc::channel();
        std::thread::spawn(move || block_on_stream(worker).try_for_each(|m| sender.send(m).ok()));
        messages
    }

    /// The first message of a new watch over the files of `shell`. Nothing has to happen to
    /// them for it. The limit is much longer than needed, for slow machines.
    fn first_message_of_a_new_watch(shell: &Shell) -> Message {
        messages_of_a_new_watch(shell)
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a new watch reports something at once")
    }

    /// A watch over the files of `shell` starts, and the app checks what it has to.
    fn start_watch(shell: &mut Shell) {
        let first = first_message_of_a_new_watch(shell);
        let results = finish(shell.update(first));
        deliver(shell, results);
    }

    #[test]
    fn a_change_right_before_a_new_watch_is_announced() {
        // Regression (#343): the old watch ended before it had reported the change, the new
        // one did not know about it, and the next save overwrote it without asking.
        type Act = fn(&mut Shell, &Path);
        let acts: [(&str, Act); 3] = [
            ("closing a tab", |shell, _| {
                let _ = shell.update(close_tab(shell, 1));
            }),
            ("opening a file", |shell, dir| {
                let path = dir.join("new.txt");
                std::fs::write(&path, "new").expect("write the file");
                open_file(shell, path.to_str().expect("a UTF-8 path"), "new");
            }),
            ("saving under a new name", |shell, dir| {
                let id = shell.core.docs[1].id;
                let path = Some(dir.join("new.txt"));
                let saved = finish(shell.update(Message::SavePicked { id, path }));
                deliver(shell, saved);
            }),
        ];
        for (what, act) in acts {
            for deleted in [false, true] {
                let (mut shell, path, dir) = open_a_real_file();
                let other = dir.path().join("other.txt");
                std::fs::write(&other, "other").expect("seed the file");
                open_file(&mut shell, other.to_str().expect("a UTF-8 path"), "other");
                let old_watch = Arc::clone(&shell.watched);

                if deleted {
                    std::fs::remove_file(&path).expect("delete the file");
                } else {
                    std::fs::write(&path, "changed").expect("change the file");
                }
                act(&mut shell, dir.path());
                assert_ne!(old_watch, shell.watched, "{what} starts a new watch");
                start_watch(&mut shell);

                let announced = |doc: &core::Document| doc.disk_status.is_announced();
                let others = &shell.core.docs[1..];
                assert!(!others.iter().any(announced), "only one after {what}");
                let _ = shell.update(Message::TabSelected(0));
                let _ = shell.update(Message::Edit(paste("mine, ")));
                let _ = shell.update(Message::Save);
                assert!(
                    shell.asks_to_overwrite().is_some(),
                    "a save asks after {what} (deleted: {deleted})"
                );
            }
        }
    }

    #[test]
    fn a_change_while_the_file_is_loaded_is_announced() {
        // Regression (#343): the watch over a file only starts when its text is in the tab.
        // For a very large file that takes seconds.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "changed").expect("change the file");
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        start_watch(&mut shell);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[cfg(unix)]
    #[test]
    fn save_as_onto_a_link_is_announced_for_the_file_behind_it() {
        // Regression (#343): the tab of `a.txt` said nothing, and its next save overwrote
        // what the other tab had written.
        let (mut shell, path, dir) = open_a_real_file();
        let link = dir.path().join("link.txt");
        std::os::unix::fs::symlink(&path, &link).expect("symlink link.txt -> a.txt");
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("second")));
        let id = shell.core.active_doc().id;
        let path = Some(link);
        let saved = finish(shell.update(Message::SavePicked { id, path }));
        deliver(&mut shell, saved);
        start_watch(&mut shell);

        let announced = shell.core.docs.iter().map(|d| d.disk_status.is_announced());
        assert_eq!(announced.collect::<Vec<_>>(), [true, false]);
    }

    /// What there is to read in the file at `path`.
    fn text_in(path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    #[test]
    fn a_save_asks_about_a_change_that_the_watch_has_not_reported() {
        // Regression (#211, #385, #521): the save wrote over the text of the other program, or
        // made a second copy of the file where it was before, and nobody was asked.
        type Act = fn(&Path, &Path);
        type Start = fn(TabId) -> Vec<Message>;
        let acts: [(&str, Act); 5] = [
            ("writes it", |path, _| {
                std::fs::write(path, "their text").expect("change the file");
            }),
            ("replaces it", |path, other| {
                std::fs::write(other, "their text").expect("write a new file");
                std::fs::rename(other, path).expect("put it there");
            }),
            ("deletes it", |path, _| {
                std::fs::remove_file(path).expect("delete the file");
            }),
            ("moves its folder", |path, other| {
                std::fs::rename(path.parent().expect("its folder"), other).expect("move it");
            }),
            ("puts another folder there", |path, other| {
                let folder = path.parent().expect("its folder");
                std::fs::rename(folder, other).expect("move it");
                std::fs::create_dir(folder).expect("make another one");
                std::fs::write(path, "their text").expect("with such a file");
            }),
        ];
        let starts: [(&str, Start); 3] = [
            ("Save", |_| vec![Message::Save]),
            ("closing the tab", |id| {
                let choice = CloseChoice::Save;
                vec![
                    Message::TabClosed(id),
                    Message::CloseChoiceMade { id, choice },
                ]
            }),
            ("Save all", |_| {
                vec![
                    Message::QuitRequested,
                    Message::QuitChoiceMade(QuitChoice::SaveAll),
                ]
            }),
        ];
        for ((act, change), (start, messages)) in acts
            .into_iter()
            .flat_map(|act| starts.map(|start| (act, start)))
        {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("folder").join("a.txt");
            std::fs::create_dir(dir.path().join("folder")).expect("make the folder");
            std::fs::write(&path, "hello").expect("seed the file");
            let (mut shell, _) = Shell::new();
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            let _ = shell.update(Message::Edit(paste("mine, ")));
            change(&path, &dir.path().join("other"));
            let theirs = text_in(&path);

            for message in messages(id) {
                assert!(!update_and_finish(&mut shell, message), "{act}, {start}");
            }
            assert_eq!(overwrite_question(&shell), Some(id), "{act}, {start}");
            assert_eq!(text_in(&path), theirs, "{act}, {start}");
            let doc = shell.core.active_doc();
            assert!(doc.dirty() && doc.disk_status.is_announced());
            assert_eq!(shell.error, None);

            let choice = OverwriteChoice::Overwrite;
            let has_ended =
                update_and_finish(&mut shell, Message::OverwriteChoiceMade { id, choice });
            assert_eq!(text_in(&path).as_deref(), Some("mine, hello"), "{act}");
            assert_eq!(has_ended, start == "Save all", "{act}");
            let is_open = shell.core.docs.iter().any(|doc| doc.id == id);
            assert_eq!(is_open, start != "closing the tab", "{act}, {start}");
        }
    }

    #[test]
    fn overwrite_is_about_the_file_as_it_was_when_the_question_came_up() {
        for (grows_again, is_reported) in [(false, false), (true, false), (true, true)] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let choice = OverwriteChoice::Overwrite;
            let overwrite = || Message::OverwriteChoiceMade { id, choice };
            let _ = shell.update(Message::Edit(paste("mine, ")));
            // A log grows, and the app does not read it again for each new line (#309). After
            // "Keep mine", one question is enough all the same.
            std::fs::write(&path, "line 1, line 2").expect("change the file");
            check_file(&mut shell, &path);
            let _ = shell.update(keep(&shell));
            std::fs::write(&path, "line 1, line 2, line 3").expect("change the file");
            update_and_finish(&mut shell, Message::Save);
            assert_eq!(overwrite_question(&shell), Some(id));
            if grows_again {
                // That happens while the user thinks about the answer.
                let longer = "line 1, line 2, line 3, line 4";
                std::fs::write(&path, longer).expect("change the file");
                if is_reported {
                    update_and_finish(&mut shell, watched(&path));
                }
                update_and_finish(&mut shell, overwrite());
                assert_eq!(overwrite_question(&shell), Some(id), "a new version");
                assert_eq!(text_in(&path).as_deref(), Some(longer));
            }
            update_and_finish(&mut shell, overwrite());
            assert_eq!(overwrite_question(&shell), None);
            assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
        }
    }

    #[test]
    fn a_file_that_the_user_has_kept_in_the_editor_is_written_without_a_question() {
        for is_back in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);
            let _ = shell.update(keep(&shell));
            if is_back {
                // Nobody has said that this may be written over.
                std::fs::write(&path, "their text").expect("write a new file");
            }
            update_and_finish(&mut shell, Message::Save);
            let (question, text) = match is_back {
                true => (Some(id), "their text"),
                false => (None, "hello"),
            };
            assert_eq!(overwrite_question(&shell), question);
            assert_eq!(text_in(&path).as_deref(), Some(text));
        }
    }

    #[test]
    fn a_saved_text_whose_tab_is_closed_is_shown_in_a_new_tab() {
        for fails in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            let save = shell.update(Message::Save);
            let _ = shell.update(close_tab(&shell, 0));
            let choice = CloseChoice::Discard;
            let _ = shell.update(Message::CloseChoiceMade { id, choice });
            std::fs::write(&path, "their text").expect("change the file");
            for mut message in finish(save) {
                if fails && let Message::Saved { result, .. } = &mut message {
                    *result = Err(NotSaved::Failed("disk full".into()));
                }
                update_and_finish(&mut shell, message);
            }
            assert_eq!(text_in(&path).as_deref(), Some("their text"));
            assert!(shell.error.is_some());
            let tabs = shell.core.docs.iter();
            let tabs: Vec<_> = tabs
                .map(|d| (d.title(), d.dirty(), shell.editors[&d.id].text()))
                .collect();
            let shown = |text: &str| text.to_string();
            assert_eq!(
                tabs,
                [
                    ("Untitled".into(), false, shown("")),
                    ("Untitled".into(), true, shown("mine, hello")),
                ]
            );
        }
    }

    #[test]
    fn the_question_about_quitting_counts_a_text_that_comes_back() {
        let (mut shell, path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let save = shell.update(Message::Save);
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("another text")));
        let _ = shell.update(close_tab(&shell, 0));
        let choice = CloseChoice::Discard;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = shell.update(Message::QuitRequested);
        assert_eq!(shell.asks_to_quit().as_ref().map(Vec::len), Some(1));
        // The save ends while the user thinks about the answer.
        std::fs::write(&path, "their text").expect("change the file");
        for message in finish(save) {
            update_and_finish(&mut shell, message);
        }
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.asks_to_quit(), Some(shell.core.unsaved()));
        assert_eq!(shell.core.unsaved().len(), 2);
    }

    #[test]
    fn the_question_about_quitting_never_speaks_of_no_document() {
        let (mut shell, _path, _dir) = open_a_real_file();
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let save = shell.update(Message::Save);
        let _ = shell.update(Message::QuitRequested);
        assert!(shell.asks_to_quit().is_some());
        // The save works while the question is open, and nothing is unsaved any more.
        for message in finish(save) {
            update_and_finish(&mut shell, message);
        }
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.asks_to_quit(), None);
    }

    #[test]
    fn the_apps_own_saves_are_no_reason_to_ask() {
        let (mut shell, path, _dir) = open_a_real_file();
        // One save after the other, and the second one has waited for the first.
        let _ = shell.update(Message::Edit(paste("1 ")));
        let first = shell.update(Message::Save);
        let _ = shell.update(Message::Edit(paste("2 ")));
        let _ = shell.update(Message::Save);
        for message in finish(first) {
            update_and_finish(&mut shell, message);
        }
        assert_eq!(text_in(&path).as_deref(), Some("1 2 hello"));
        // Some drives round the time, or change it when the file is closed.
        let rounded = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        write_with_time(&path, "1 2 hello", rounded);
        let _ = shell.update(Message::Edit(paste("3 ")));
        update_and_finish(&mut shell, Message::Save);
        assert_eq!(overwrite_question(&shell), None);
        assert_eq!(text_in(&path).as_deref(), Some("1 2 3 hello"));
    }

    #[test]
    fn a_tab_asks_once_about_the_save_of_another_tab() {
        // The question is open when that save ends, or waits behind another one.
        for waits in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let first = shell.core.active_doc().id;
            let _ = shell.update(Message::NewTab);
            let _ = shell.update(Message::Edit(paste("a second tab")));
            let id = shell.core.active_doc().id;
            let picked = Some(path.clone());
            update_and_finish(&mut shell, Message::SavePicked { id, path: picked });
            // It saves once more, and the first tab asks before that is done.
            let _ = shell.update(Message::Edit(paste("!")));
            let slow = shell.update(Message::Save);
            let _ = shell.update(Message::TabSelected(0));
            update_and_finish(&mut shell, Message::Save);
            assert_eq!(overwrite_question(&shell), Some(first));
            if waits {
                let _ = shell.update(file_read(
                    "/tmp/a.log",
                    read_as("x\n".repeat(LARGE_FILE_LINES)),
                ));
            }
            let ended = finish(slow);
            assert_eq!(text_in(&path).as_deref(), Some("a second tab!"));
            deliver(&mut shell, ended);
            if waits {
                let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
            }
            let (id, choice) = (first, OverwriteChoice::Overwrite);
            update_and_finish(&mut shell, Message::OverwriteChoiceMade { id, choice });
            assert_eq!(overwrite_question(&shell), None);
            assert_eq!(text_in(&path).as_deref(), Some("hello"));
        }
    }

    #[test]
    fn a_question_that_waits_is_about_the_file_as_it_was_when_it_came_up() {
        for changes_again in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            std::fs::write(&path, "their text").expect("change the file");
            check_file(&mut shell, &path);
            // Nobody has reported this version yet.
            std::fs::write(&path, "their newer text").expect("change the file");
            // Another question comes before the app has looked at the file.
            let look = shell.update(Message::Save);
            let _ = shell.update(file_read(
                "/tmp/a.log",
                read_as("x\n".repeat(LARGE_FILE_LINES)),
            ));
            let look = finish(look);
            deliver(&mut shell, look);
            if changes_again {
                std::fs::write(&path, "their newest text").expect("change the file");
            }
            let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
            let choice = OverwriteChoice::Overwrite;
            update_and_finish(&mut shell, Message::OverwriteChoiceMade { id, choice });
            let (question, text) = match changes_again {
                true => (Some(id), "their newest text"),
                false => (None, "mine, hello"),
            };
            assert_eq!(overwrite_question(&shell), question);
            assert_eq!(text_in(&path).as_deref(), Some(text));
        }
    }

    #[test]
    fn save_all_asks_again_if_the_file_changes_while_its_question_is_open() {
        // The other file is written, or the save finds that it has changed too.
        for other_has_changed in [false, true] {
            let (mut shell, path, dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            std::fs::write(&path, "their text").expect("change the file");
            update_and_finish(&mut shell, Message::Save);
            let other = dir.path().join("b.txt");
            std::fs::write(&other, "other").expect("make another file");
            drop_file(&mut shell, &other);
            let _ = shell.update(Message::Edit(paste("an")));
            if other_has_changed {
                std::fs::write(&other, "their other text").expect("change the file");
            }
            let slow = finish(shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll)));
            // The user reads this question, and nothing on the screen changes from now on.
            assert_eq!(overwrite_question(&shell), Some(id));
            std::fs::write(&path, "their newer text").expect("change the file");
            // Now "Save all" comes to the file and asks the same.
            for message in slow {
                update_and_finish(&mut shell, message);
            }
            assert_eq!(overwrite_question(&shell), Some(id));
            let choice = OverwriteChoice::Overwrite;
            let overwrite = Message::OverwriteChoiceMade { id, choice };
            assert!(!update_and_finish(&mut shell, overwrite.clone()));
            assert_eq!(text_in(&path).as_deref(), Some("their newer text"));
            assert_eq!(overwrite_question(&shell), Some(id), "a new version");
            let closes = update_and_finish(&mut shell, overwrite);
            assert_eq!(closes, !other_has_changed);
            assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
        }
    }

    #[test]
    fn the_question_about_closing_a_tab_has_the_name_that_the_tab_has_now() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/old.txt", "text");
        let _ = shell.update(Message::Edit(paste("1 ")));
        let _ = shell.update(Message::TabClosed(id));
        let path = Some("/tmp/new.txt".into());
        let _ = shell.update(Message::SavePicked { id, path });
        // Something is typed before the file is written.
        let _ = shell.update(Message::Edit(paste("2 ")));
        saved(&mut shell, id, "/tmp/new.txt", changed_meta());
        assert_eq!(shell.asks_to_close(), Some(id));
        let says = "\u{201c}new.txt\u{201d} has unsaved changes.";
        assert!(iced_test::simulator(shell.view()).find(says).is_ok());
    }

    #[test]
    fn a_save_of_another_file_does_not_touch_an_open_question() {
        let (mut shell, path, dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("mine, ")));
        std::fs::write(&path, "their text").expect("change the file");
        let other = dir.path().join("b.txt");
        std::fs::write(&other, "other").expect("make another file");
        open_file(&mut shell, other.to_str().expect("a UTF-8 path"), "other");
        let _ = shell.update(Message::Edit(paste("an")));
        let slow = finish(shell.update(Message::Save));
        let _ = shell.update(Message::TabSelected(0));
        update_and_finish(&mut shell, Message::Save);
        assert_eq!(overwrite_question(&shell), Some(id));
        deliver(&mut shell, slow);
        assert_eq!(text_in(&other).as_deref(), Some("another"));
        let choice = OverwriteChoice::Overwrite;
        update_and_finish(&mut shell, Message::OverwriteChoiceMade { id, choice });
        assert_eq!(overwrite_question(&shell), None, "one answer is enough");
        assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
    }

    #[test]
    fn a_save_through_another_name_of_the_file_is_not_lost() {
        // The app takes these for two files (#465), so the first tab has not heard of it.
        let (mut shell, path, dir) = open_a_real_file();
        let name = dir.path().join("b.txt");
        std::fs::hard_link(&path, &name).expect("give it a second name");
        let first = shell.core.active_doc().id;
        open_file(&mut shell, name.to_str().expect("a UTF-8 path"), "hello");
        let _ = shell.update(Message::Edit(paste("mine, ")));
        update_and_finish(&mut shell, Message::Save);
        assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
        let _ = shell.update(Message::TabSelected(0));
        update_and_finish(&mut shell, Message::Save);
        assert_eq!(overwrite_question(&shell), Some(first));
        assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
    }

    /// A tab with a real file that another program changes too. What the app does in the
    /// background is done at once, but it hears of the results later. The watch reports each
    /// change once.
    struct SharedFile {
        shell: Shell,
        id: TabId,
        path: PathBuf,
        _dir: tempfile::TempDir,
        /// What the tab has loaded or saved last, and the time of the file then.
        known: String,
        known_time: std::time::SystemTime,
        /// What was in the file when the question about overwriting came up.
        asked_about: Option<String>,
        /// Whether the watch has something to report.
        touched: bool,
        /// What the app has not heard of yet.
        results: Vec<Message>,
        /// Whether the file was loaded again during a save. Then the tab does not have that
        /// text any more.
        is_replaced: bool,
    }

    impl SharedFile {
        fn on_disk(&self) -> Option<String> {
            std::fs::read_to_string(&self.path).ok()
        }

        /// The app gets `message`. `agreed` is whether the user has agreed to overwrite the
        /// file. That is about what was in it when the question came up. Nothing else may be
        /// lost, whether the watch has reported it or not (#211).
        fn send(&mut self, message: Message, agreed: bool) {
            let can_ask = matches!(message, Message::Save | Message::Saved { .. });
            if let Message::FileRead { result, .. } = &message {
                let (disk, bytes) = result.as_ref().expect("the bytes of the file");
                self.known = String::from_utf8(bytes.clone()).expect("UTF-8");
                self.known_time = disk.modified.expect("a time");
                self.is_replaced = self.shell.core.is_being_saved(self.id);
            }
            let not_written = match &message {
                Message::Saved {
                    content,
                    result: Err(_),
                    ..
                } => Some(content.clone()),
                _ => None,
            };
            let before = self.on_disk();
            let look = core::io::look_of(std::fs::metadata(&self.path));
            let results = finish(self.shell.update(message));
            self.results.extend(results);
            self.touched |= look != core::io::look_of(std::fs::metadata(&self.path));
            let after = self.on_disk();
            if after != before {
                let known = before.as_ref().is_none_or(|text| *text == self.known);
                let agreed = agreed && before == self.asked_about;
                assert!(known || agreed, "{before:?} was lost");
                self.known = after.expect("the app deletes nothing");
                let file = std::fs::metadata(&self.path).expect("the saved file");
                self.known_time = file.modified().expect("a time");
            }
            if can_ask && overwrite_question(&self.shell).is_some() {
                self.asked_about = self.on_disk();
            }
            if let Some(text) = not_written {
                let core = &self.shell.core;
                let has_it = |doc: &core::Document| {
                    doc.id == self.id && !self.is_replaced || doc.dirty() && doc.content() == text
                };
                let is_kept = core.docs.iter().any(has_it) || core.is_being_saved(self.id);
                assert!(is_kept, "{text:?} was saved and is lost");
            }
        }

        /// The watch looks at the file, if anything has happened to it. The app hears of that
        /// later.
        fn report(&mut self) {
            if std::mem::take(&mut self.touched) {
                self.results.push(watched(&self.path));
            }
        }

        /// The app hears of one of the results. What was seen of the file comes in order.
        fn hear(&mut self, index: usize) {
            let is_look = |m: &Message| matches!(m, Message::DiskEvent { .. });
            let first = self.results.iter().position(is_look);
            let index = match first {
                Some(first) if is_look(&self.results[index]) => first,
                _ => index,
            };
            let result = self.results.remove(index);
            self.send(result, false);
        }

        /// The app hears of everything. Then the tab says what there is to say about the file.
        fn catch_up(&mut self) {
            while !self.results.is_empty() || self.touched {
                self.report();
                self.hear(0);
            }
            let (doc, on_disk) = (self.shell.core.active_doc(), self.on_disk());
            let status = doc.disk_status;
            let Some(on_disk) = on_disk else {
                let is_noted = matches!(status, DiskStatus::Gone { .. } | DiskStatus::Kept(_));
                assert!(is_noted, "the file is gone, but {status:?}");
                return;
            };
            let is_other = on_disk != self.known;
            assert_eq!(status.save_asks(), is_other, "{on_disk:?}: {status:?}");
            if !doc.dirty() && !status.is_announced() {
                assert_eq!(doc.content(), on_disk, "the tab counts as saved");
            }
        }
    }

    proptest::proptest! {
        /// The user and another program change one file, in any order, and the app hears of
        /// everything late (#211, #232, #278, #309, #329, #334, #384, #404).
        #[test]
        fn no_content_of_another_program_is_lost_in_any_order(
            steps in proptest::collection::vec(0u8..20, 0..60),
            end in 0u8..4,
        ) {
            let (shell, path, dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let known_time = std::fs::metadata(&path).and_then(|file| file.modified());
            let mut file = SharedFile {
                shell,
                id,
                path,
                _dir: dir,
                known: "hello".into(),
                known_time: known_time.expect("a time"),
                asked_about: None,
                touched: false,
                results: Vec::new(),
                is_replaced: false,
            };
            for (n, step) in steps.into_iter().enumerate() {
                let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(n as u64);
                let is_loading = file.results.iter().any(|m| matches!(m, Message::FileRead { .. }));
                let is_saving = file.shell.core.is_being_saved(id);
                match step {
                    // The other program writes something new, with the size of the known content
                    // or with another one, or it writes the known content again.
                    0..=3 => {
                        let (text, time) = match step {
                            0 => (format!("{n:0>0$}", file.known.len()), time),
                            1 => (format!("something longer {n}"), time),
                            2 => (file.known.clone(), time),
                            _ => (file.known.clone(), file.known_time),
                        };
                        write_with_time(&file.path, &text, time);
                        file.touched = true;
                    }
                    4 => {
                        let _ = std::fs::remove_file(&file.path);
                        file.touched = true;
                    }
                    5 | 6 => file.report(),
                    7..=10 if !file.results.is_empty() => file.hear(n % file.results.len()),
                    11 => file.catch_up(),
                    12 => file.send(keep(&file.shell), false),
                    // Text that is typed or saved during a Reload can be lost (#323).
                    13 if !is_loading => file.send(Message::Edit(paste("mine ")), false),
                    14 if !is_loading => file.send(Message::Undo, false),
                    15 if !is_loading => file.send(Message::Save, false),
                    16 if !is_loading && overwrite_question(&file.shell).is_some() => {
                        let choice = OverwriteChoice::Overwrite;
                        file.send(Message::OverwriteChoiceMade { id, choice }, true);
                    }
                    17 => {
                        let choice = OverwriteChoice::Cancel;
                        file.send(Message::OverwriteChoiceMade { id, choice }, false);
                    }
                    18 | 19 if !is_saving && file.on_disk().is_some() => {
                        file.send(Message::ReloadChangedFile(id), false);
                    }
                    _ => {}
                }
            }
            // The user closes the tab with "Don't Save" or loads the file again, and saves may
            // still be running. Or the user saves once more.
            match end {
                0 => {
                    let choice = CloseChoice::Discard;
                    file.send(Message::TabClosed(id), false);
                    file.send(Message::CloseChoiceMade { id, choice }, false);
                }
                1 if file.on_disk().is_some() => {
                    file.send(Message::ReloadChangedFile(id), false);
                    file.hear(file.results.len() - 1);
                }
                _ => {
                    file.catch_up();
                    file.send(Message::Save, false);
                    file.catch_up();
                }
            }
            while !file.results.is_empty() {
                file.hear(0);
            }
        }
    }

    /// Whether the active tab gets to `wanted` with what the watch reports, within twenty
    /// seconds. The other program does `change` again every second, because on macOS a report
    /// can still be about the file as it was before (#324).
    fn watch_until(
        shell: &mut Shell,
        messages: &std::sync::mpsc::Receiver<Message>,
        change: impl Fn(),
        wanted: impl Fn(DiskStatus) -> bool,
    ) -> bool {
        (0..20).any(|_| {
            change();
            if let Ok(message) = messages.recv_timeout(std::time::Duration::from_secs(1)) {
                let results = finish(shell.update(message));
                deliver(shell, results);
            }
            wanted(shell.core.active_doc().disk_status)
        })
    }

    /// A watch over the files of `shell` starts, and its first look finds nothing new.
    fn watch_in_sync(shell: &mut Shell) -> std::sync::mpsc::Receiver<Message> {
        let messages = messages_of_a_new_watch(shell);
        let limit = std::time::Duration::from_secs(10);
        let first = messages.recv_timeout(limit).expect("the first look");
        let results = finish(shell.update(first));
        assert!(results.is_empty(), "nothing has changed yet");
        messages
    }

    #[test]
    fn a_watch_goes_on_after_its_first_look() {
        let (mut shell, path, _dir) = open_a_real_file();
        let messages = watch_in_sync(&mut shell);
        // If the watch had ended, new ones would start all the time, each with a first look.
        // On macOS a late event can still lead to a report (#324).
        let second = std::time::Duration::from_secs(1);
        let more = std::iter::from_fn(|| messages.recv_timeout(second).ok());
        assert!(
            more.take(10).count() < 10,
            "nothing happens, but the app looks"
        );

        let change = || std::fs::write(&path, "changed").expect("change the file");
        assert!(
            watch_until(&mut shell, &messages, change, |now| now.is_announced()),
            "a change after the first look is announced"
        );
    }

    #[test]
    fn a_folder_that_was_deleted_and_made_again_is_watched_again() {
        // Regression (#414): `git checkout` of a branch without the folder, and back. The new
        // folder was not watched, so the next change was overwritten without a question.
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("in");
        let path = folder.join("a.txt");
        let make = || {
            // On Windows the old folder can stay for a moment, until its watch has ended.
            let made = (0..100).any(|_| {
                std::fs::create_dir(&folder).is_ok() || {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    false
                }
            });
            assert!(made, "make the folder");
            std::fs::write(&path, "hello").expect("write the file");
        };
        make();
        // The folder is back before the app has seen that it was gone, or long after that.
        for seen in [false, true] {
            let (mut shell, _) = Shell::new();
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            let messages = watch_in_sync(&mut shell);
            // The clock for the time of a folder can stand still for up to 16 ms. A folder made
            // again before it goes on can look like the old one.
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::remove_dir_all(&folder).expect("delete the folder");
            if seen {
                let gone = |now| matches!(now, DiskStatus::Gone { .. });
                assert!(watch_until(&mut shell, &messages, || (), gone), "gone");
            }
            make();
            let in_sync = |now| now == DiskStatus::InSync;
            assert!(watch_until(&mut shell, &messages, || (), in_sync), "back");

            // The first change may still be found by the report that the folder was deleted.
            for content in ["changed", "changed again"] {
                let change = || std::fs::write(&path, content).expect("change the file");
                assert!(
                    watch_until(&mut shell, &messages, change, |now| now.is_announced()),
                    "{content} (the app saw that the folder was gone: {seen})"
                );
                let id = shell.core.active_doc().id;
                update_and_finish(&mut shell, Message::ReloadChangedFile(id));
            }
            std::fs::write(&path, "hello").expect("the old content again");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_on_a_drive_that_is_back_is_not_overwritten_after_keep_in_editor() {
        // Regression (#414): a drive is mounted on a folder that stays when the drive is gone.
        // Nothing reports that the drive is back, and a save overwrote what another computer
        // had written. Here the folder above changes its name, which is not reported either.
        let dir = tempfile::tempdir().expect("tempdir");
        let [mounted, drive] = ["mounted", "drive"].map(|name| dir.path().join(name));
        for top in [&mounted, &drive] {
            std::fs::create_dir_all(top.join("in")).expect("make the folders");
        }
        std::fs::write(drive.join("in/a.txt"), "theirs").expect("write the file");
        let path = mounted.join("in/a.txt");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");

        let messages = messages_of_a_new_watch(&shell);
        let gone = |now| matches!(now, DiskStatus::Gone { .. });
        assert!(watch_until(&mut shell, &messages, || (), gone), "gone");
        let _ = shell.update(keep(&shell));
        // By then the app has looked at all folders again.
        std::thread::sleep(watch::POLL_INTERVAL * 3 / 2);
        std::fs::rename(&mounted, dir.path().join("empty")).expect("make room");
        std::fs::rename(&drive, &mounted).expect("the drive is back");
        let announced = |now: DiskStatus| now.is_announced();
        assert!(watch_until(&mut shell, &messages, || (), announced));

        let _ = shell.update(Message::Edit(paste("mine, ")));
        let saved = finish(shell.update(Message::Save));
        deliver(&mut shell, saved);
        assert_eq!(overwrite_question(&shell), Some(id));
        let text = std::fs::read_to_string(&path).expect("read the file");
        assert_eq!(text, "theirs");
    }

    #[cfg(unix)]
    #[test]
    fn the_file_that_a_link_leads_to_later_is_watched() {
        // Regression (#355): after the link was pointed at a file in a third folder, changes to
        // that file were not noticed. If a folder on the way was the link, not even the new
        // file was, and never if it had the same time and size.
        for (open, link, target, file) in [
            ("home/a.txt", "home/a.txt", "../NAME/a.txt", "NAME/a.txt"),
            ("home/now/a.txt", "home/now", "../NAME", "NAME/a.txt"),
            ("home/a.txt", "home/a.txt", "NAME.txt", "home/NAME.txt"),
        ] {
            let dir = tempfile::tempdir().expect("tempdir");
            for folder in ["home", "one", "two"] {
                std::fs::create_dir(dir.path().join(folder)).expect("make a folder");
            }
            let file = |name: &str| dir.path().join(file.replace("NAME", name));
            for name in ["one", "two"] {
                write_with_time(&file(name), name, std::time::UNIX_EPOCH);
            }
            let link = dir.path().join(link);
            let lead_to = |name: &str| {
                let _ = std::fs::remove_file(&link);
                let target = target.replace("NAME", name);
                std::os::unix::fs::symlink(target, &link).expect("make the link");
            };

            lead_to("one");
            let (mut shell, _) = Shell::new();
            let path = dir.path().join(open);
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "one");
            let messages = watch_in_sync(&mut shell);
            lead_to("two");
            assert!(
                watch_until(&mut shell, &messages, || (), |now| now.is_announced()),
                "{open} is another file now"
            );
            let reloaded = finish(shell.update(Message::ReloadChangedFile(id)));
            deliver(&mut shell, reloaded);
            assert_eq!(shell.core.active_doc().content(), "two");

            let change = || std::fs::write(file("two"), "changed").expect("change the file");
            assert!(
                watch_until(&mut shell, &messages, change, |now| now.is_announced()),
                "a change to the new file behind {open} is announced"
            );
            // Only the first look of a watch reads files whose time and size are the same.
            let second = std::time::Duration::from_secs(1);
            let as_usual = (0..20).any(|_| {
                change();
                let report = messages.recv_timeout(second);
                matches!(
                    report,
                    Ok(Message::DiskEvent {
                        may_be_others: false,
                        ..
                    })
                )
            });
            assert!(as_usual, "each report reads all files");
        }
    }

    #[test]
    fn a_new_watch_does_not_repeat_what_was_answered() {
        type Change = fn(&Path);
        let changes: [(&str, Change); 2] = [
            ("Keep mine", |path| {
                std::fs::write(path, "changed").expect("change the file")
            }),
            ("Keep in editor", |path| {
                std::fs::remove_file(path).expect("delete the file")
            }),
        ];
        for (answer, change) in changes {
            let (mut shell, path, _dir) = open_a_real_file();
            change(&path);
            start_watch(&mut shell);
            assert!(shell.core.active_doc().disk_status.is_announced());
            let _ = shell.update(keep(&shell));
            start_watch(&mut shell);
            let status = shell.core.active_doc().disk_status;
            assert!(!status.is_announced(), "{answer} holds");
        }
    }

    #[test]
    fn every_changed_file_is_announced() {
        // All open files change at once, as after switching to another branch in Git.
        let (mut shell, first, dir) = open_a_real_file();
        let second = dir.path().join("b.txt");
        open_file(&mut shell, second.to_str().expect("a UTF-8 path"), "hello");
        std::fs::write(&first, "changed").expect("change the file");
        std::fs::write(&second, "changed").expect("change the other file");
        start_watch(&mut shell);
        assert!(shell.core.docs.iter().all(|d| d.disk_status.is_announced()));
    }

    #[test]
    fn a_change_that_keeps_the_size_is_announced() {
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_with_time(&path, "hello", time(1000));
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        write_with_time(&path, "jello", time(1060));
        start_watch(&mut shell);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_new_watch_does_not_announce_our_own_save() {
        // The new watch looks at the file while the app is still writing it. The save is done
        // before the app hears of that, or before the check that follows has read the file.
        for checked in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let _ = shell.update(Message::Edit(paste("!")));
            let saved = finish(shell.update(Message::Save));
            std::fs::write(&path, "!h").expect("the part that is written so far");
            let first = first_message_of_a_new_watch(&shell);
            std::fs::write(&path, "!hello").expect("the rest of it");
            let late = if checked {
                let check = shell.update(first);
                deliver(&mut shell, saved);
                finish(check)
            } else {
                deliver(&mut shell, saved);
                finish(shell.update(first))
            };
            deliver(&mut shell, late);
            let status = shell.core.active_doc().disk_status;
            assert_eq!(status, DiskStatus::InSync, "checked before: {checked}");
        }
    }

    #[test]
    fn a_save_after_the_look_ends_the_message_that_the_file_is_gone() {
        // The watch finds the file gone, but it is back at once, and the app has saved it before
        // it hears of that. So it announces a file that is there. The save itself leads to the
        // next check, and that ends the mistake.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        let gone = first_message_of_a_new_watch(&shell);
        std::fs::write(&path, "hello").expect("make it again");
        let _ = shell.update(Message::Edit(paste("!")));
        let saved = finish(shell.update(Message::Save));
        deliver(&mut shell, saved);
        let _ = shell.update(gone);
        check_file(&mut shell, &path);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_report_does_not_make_the_window_wait_for_the_drive() {
        // On a drive that no longer answers, one look can take a minute (#424). So the
        // window's thread goes by what the watch has seen. Here the file is not like that any
        // more, so another look would come to something else.
        let (mut shell, path, _dir) = open_a_real_file();
        let as_known = first_message_of_a_new_watch(&shell);
        std::fs::write(&path, "changed").expect("change the file");
        let changed = first_message_of_a_new_watch(&shell);
        std::fs::remove_file(&path).expect("delete the file");
        let gone = first_message_of_a_new_watch(&shell);

        assert!(finish(shell.update(as_known)).is_empty(), "no check");
        let _check = shell.update(changed);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        std::fs::write(&path, "hello").expect("the file is back");
        let _ = shell.update(gone);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_new_watch_announces_nothing_for_a_pipe_or_a_system_file_that_stays_the_same() {
        // `notepad-extra <(git diff)` opens a pipe, which is empty once it has been read. The
        // size of a file such as `/proc/version` is 0, whatever is in it.
        use std::io::Write;
        use std::os::fd::AsRawFd;
        let (reader, mut writer) = std::io::pipe().expect("a pipe");
        writer.write_all(b"hello").expect("write into the pipe");
        drop(writer);
        for path in [
            format!("/dev/fd/{}", reader.as_raw_fd()),
            "/proc/version".to_string(),
        ] {
            let (mut shell, _) = Shell::new();
            let opened = PathBuf::from(&path);
            let result = core::io::read_file_bytes(&opened);
            let _ = shell.update(file_read(opened, result));
            assert!(!shell.core.active_doc().content().is_empty());
            start_watch(&mut shell);
            // A watch that had to start again reads the files (#355), but not a pipe.
            let again = Message::DiskEvent {
                looks: watch::look_at(vec![path.clone().into()]),
                may_be_others: true,
            };
            let results = finish(shell.update(again));
            deliver(&mut shell, results);
            assert!(
                !shell.core.active_doc().disk_status.is_announced(),
                "{path}"
            );
        }
    }

    #[test]
    fn the_watch_set_tracks_open_titled_tabs() {
        let (mut shell, _) = Shell::new();
        // The first tab has no file, so there is nothing to watch and no watcher runs.
        assert!(shell.watched.is_empty());
        open_file(&mut shell, "/tmp/a.txt", "a");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
        // With a second file the list is longer. iced tells the subscriptions apart by
        // this list, so it starts a new watcher for both files.
        let _ = shell.update(file_read("/tmp/b.txt", read_as(b"b")));
        assert_eq!(
            &shell.watched[..],
            [PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );
    }

    #[test]
    fn the_watched_set_is_shared_until_a_tab_changes_it() {
        // iced asks for `subscription()` after every update (#126). While the open
        // files stay the same, the list has to be the very same `Arc`. As soon as they
        // change, there has to be a new one with the new files.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/a.txt", "a");
        let before = Arc::clone(&shell.watched);
        let _ = shell.update(Message::Edit(paste("more")));
        let _ = shell.update(Message::NewTab); // untitled: nothing new to watch
        assert!(
            Arc::ptr_eq(&before, &shell.watched),
            "an edit and an untitled tab leave the watched set untouched: no rebuild"
        );
        let _ = shell.update(file_read("/tmp/b.txt", read_as(b"b")));
        assert!(
            !Arc::ptr_eq(&before, &shell.watched),
            "a new titled tab re-keys the watch"
        );
        assert_eq!(
            &shell.watched[..],
            [PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );
        // Closing `b.txt` (tab 2, which has no unsaved changes, so nothing asks) makes
        // the list shorter again. `a.txt` is still open, with its edits.
        let _ = shell.update(close_tab(&shell, 2));
        assert_eq!(shell.core.docs.len(), 2, "the clean tab closed");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
    }

    mod questions {
        //! The window asks one question at a time (#305, ADR-0275).
        use super::*;
        use proptest::prelude::*;

        /// The questions that wait for an answer, in short. The window shows the first one.
        fn asked(shell: &Shell) -> Vec<String> {
            let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
            let in_short = |question: &Question| match question {
                Question::Close(id) => format!("close {}", shell.title_of(*id)),
                Question::Quit(_) => "quit".to_string(),
                Question::Load(load) if load.file.tab.is_none() => {
                    format!("open {}", name(&load.file.path))
                }
                Question::Load(load) if load.scan.is_none() => {
                    format!("reopen {}", name(&load.file.path))
                }
                Question::Load(load) => format!("load {}", name(&load.file.path)),
                Question::Overwrite(save) => format!("overwrite {}", save.title),
            };
            shell.questions.iter().map(in_short).collect()
        }

        /// The user presses this button in the question that the window shows.
        enum Answer {
            /// `Save`, `Save all`, `Overwrite`, `Open anyway` or `Load anyway`.
            Yes,
            /// `Don’t Save` or `Discard all`, and `Cancel` where there is no such button.
            No,
            Cancel,
        }

        fn answer(shell: &Shell, answer: Answer) -> Message {
            match shell.questions.front().expect("a question") {
                Question::Close(id) => Message::CloseChoiceMade {
                    id: *id,
                    choice: match answer {
                        Answer::Yes => CloseChoice::Save,
                        Answer::No => CloseChoice::Discard,
                        Answer::Cancel => CloseChoice::Cancel,
                    },
                },
                Question::Quit(unsaved) => Message::QuitChoiceMade(match answer {
                    Answer::Yes => QuitChoice::SaveAll,
                    Answer::No => QuitChoice::DiscardAll {
                        counted: unsaved.clone(),
                    },
                    Answer::Cancel => QuitChoice::Cancel,
                }),
                Question::Load(load) => match answer {
                    Answer::Yes => Message::LoadConfirmed(load.id),
                    Answer::No | Answer::Cancel => Message::LoadCancelled(load.id),
                },
                Question::Overwrite(save) => Message::OverwriteChoiceMade {
                    id: save.id,
                    choice: match answer {
                        Answer::Yes => OverwriteChoice::Overwrite,
                        Answer::No | Answer::Cancel => OverwriteChoice::Cancel,
                    },
                },
            }
        }

        fn answers(shell: &mut Shell, by: Answer) {
            let message = answer(shell, by);
            let _ = shell.update(message);
        }

        /// A window with these files, each with an edit and changed by another program.
        fn with_changed_files<const N: usize>(names: [&str; N]) -> (Shell, [TabId; N]) {
            let (mut shell, _) = Shell::new();
            let ids =
                names.map(|name| open_edited_and_changed(&mut shell, &format!("/tmp/{name}")));
            (shell, ids)
        }

        fn select(shell: &mut Shell, id: TabId) {
            let index = shell.core.docs.iter().position(|doc| doc.id == id);
            let _ = shell.update(Message::TabSelected(index.expect("an open tab")));
        }

        /// `Reopen as…` has read the file of tab `id`.
        fn reopened(shell: &Shell, id: TabId) -> Message {
            reload_result(id, path_of(shell, id).to_str().unwrap(), "text", false)
        }

        fn large(name: &str) -> Message {
            file_read(
                format!("/tmp/{name}"),
                read_as("x\n".repeat(LARGE_FILE_LINES)),
            )
        }

        /// Tab `id` is closed with `Save`, and nothing asks about its file.
        fn closes_and_saves(shell: &mut Shell, id: TabId) {
            let choice = CloseChoice::Save;
            let _ = shell.update(Message::TabClosed(id));
            let _ = shell.update(Message::CloseChoiceMade { id, choice });
        }

        #[test]
        fn what_the_user_asks_for_comes_first_and_the_open_question_comes_back() {
            let (mut shell, [a, b]) = with_changed_files(["a.txt", "b.txt"]);
            let steps = [
                (Message::Save, "overwrite b.txt"),
                (Message::TabClosed(a), "close a.txt"),
                (Message::QuitRequested, "quit"),
                (large("one.log"), "open one.log"),
                (reopened(&shell, b), "reopen b.txt"),
                (large("two.log"), "open two.log"),
                (Message::TabClosed(b), "close b.txt"),
            ];
            let mut all = vec![];
            for (message, question) in steps {
                let _ = shell.update(message);
                all.insert(0, question);
                assert_eq!(asked(&shell), all);
            }
            // Each question is there once, although the user asks for the same again.
            for (message, question) in [
                (Message::QuitRequested, "quit"),
                (large("one.log"), "open one.log"),
            ] {
                let _ = shell.update(message);
                all.retain(|other| *other != question);
                all.insert(0, question);
                assert_eq!(asked(&shell), all);
            }

            // The window shows only the first one.
            let mut ui = iced_test::simulator(shell.view());
            assert!(ui.find("Open anyway").is_ok());
            for button in ["Discard all", "Don’t Save", "Load anyway", "Overwrite"] {
                assert!(ui.find(button).is_err(), "{button}");
            }
            drop(ui);
            while !all.is_empty() {
                answers(&mut shell, Answer::Cancel);
                all.remove(0);
                assert_eq!(asked(&shell), all);
            }
        }

        #[test]
        fn saving_another_changed_file_does_not_cancel_the_first_question() {
            let (mut shell, [first, _]) = with_changed_files(["first.txt", "second.txt"]);
            closes_and_saves(&mut shell, first);
            let _ = shell.update(Message::Save);
            assert_eq!(
                asked(&shell),
                ["overwrite second.txt", "overwrite first.txt"]
            );
            answers(&mut shell, Answer::Cancel);
            assert_eq!(asked(&shell), ["overwrite first.txt"]);
            answers(&mut shell, Answer::Yes);
            written(&mut shell, first);
            assert!(!is_open(&shell, first), "it still closes");
        }

        #[test]
        fn a_question_that_comes_up_by_itself_waits_for_the_answer_to_the_open_one() {
            // The tab was edited while it was saved for closing.
            let (mut shell, _) = Shell::new();
            let [slow, other] = ["/tmp/slow.txt", "/tmp/other.txt"].map(|path| {
                let id = open_file(&mut shell, path, "text");
                let _ = shell.update(Message::Edit(paste("!")));
                id
            });
            closes_and_saves(&mut shell, slow);
            select(&mut shell, slow);
            let _ = shell.update(Message::Edit(paste("typed later")));
            let _ = shell.update(Message::TabClosed(other));
            written_as(&mut shell, slow, "!text");
            assert_eq!(asked(&shell), ["close other.txt", "close slow.txt"]);
            answers(&mut shell, Answer::No);
            assert_eq!(asked(&shell), ["close slow.txt"]);
            answers(&mut shell, Answer::No);
            assert!(!is_open(&shell, slow) && !is_open(&shell, other));

            // "Save all" goes on with the next changed file, and quitting asks once more.
            let (mut shell, [first, second]) = with_changed_files(["first.txt", "second.txt"]);
            let _ = shell.update(Message::QuitRequested);
            answers(&mut shell, Answer::Yes);
            answers(&mut shell, Answer::Yes);
            let _ = shell.update(large("large.log"));
            written(&mut shell, first);
            assert_eq!(asked(&shell), ["open large.log", "overwrite second.txt"]);
            answers(&mut shell, Answer::Cancel);
            answers(&mut shell, Answer::Yes);
            select(&mut shell, first);
            let _ = shell.update(Message::Edit(paste("typed later")));
            let _ = shell.update(large("large.log"));
            written(&mut shell, second);
            assert_eq!(asked(&shell), ["open large.log", "quit"]);
            answers(&mut shell, Answer::Cancel);
            assert_eq!(shell.asks_to_quit(), Some(vec![first]));
        }

        /// The question comes from the user's own save, and only later because the file is looked
        /// at right before it is written (ADR-0271).
        #[test]
        fn a_save_that_finds_a_changed_file_asks_at_once() {
            let (mut shell, _) = Shell::new();
            let [a, b] = ["/tmp/a.txt", "/tmp/b.txt"].map(|path| {
                let id = open_file(&mut shell, path, "text");
                let _ = shell.update(Message::Edit(paste("!")));
                id
            });
            let _ = shell.update(Message::TabClosed(a));
            let _ = shell.update(Message::Save);
            let _ = shell.update(file_saved(
                b,
                path_of(&shell, b),
                "!text",
                Err(NotSaved::Changed(Ok(changed_meta()))),
            ));
            assert_eq!(asked(&shell), ["overwrite b.txt", "close a.txt"]);
        }

        #[test]
        fn a_question_that_comes_up_again_by_itself_stays_where_it_is() {
            let (mut shell, [first, second]) = with_changed_files(["first.txt", "second.txt"]);
            let _ = shell.update(large("large.log"));
            let _ = shell.update(Message::Save);
            let _ = shell.update(Message::QuitRequested);
            answers(&mut shell, Answer::Yes);
            let all = [
                "overwrite first.txt",
                "overwrite second.txt",
                "open large.log",
            ];
            assert_eq!(asked(&shell), all);
            answers(&mut shell, Answer::Yes);
            // Now "Save all" asks about the second file too.
            written(&mut shell, first);
            assert_eq!(asked(&shell), all[1..]);
            assert!(shell.core.is_unsaved(second));
        }

        #[test]
        fn a_question_that_waits_goes_away_when_it_has_no_point_any_more() {
            type Ends = fn(&mut Shell, TabId);
            let closes: Ends = |shell, id| {
                let _ = shell.update(Message::CloseChoiceMade {
                    id,
                    choice: CloseChoice::Discard,
                });
            };
            let is_saved: Ends = |shell, id| written(shell, id);
            let is_read: Ends = |shell, id| {
                let path = path_of(shell, id);
                let _ = shell.update(reload_result(id, path.to_str().unwrap(), "new", true));
            };
            for (what, ends, left) in [
                ("its tab is closed", closes, &["open large.log"][..]),
                ("its tab is saved", is_saved, &["open large.log"]),
                ("its file is read again", is_read, &["open large.log"]),
            ] {
                let (mut shell, [id]) = with_changed_files(["a.txt"]);
                for message in [
                    Message::Save,
                    Message::QuitRequested,
                    Message::TabClosed(id),
                    reopened(&shell, id),
                    large("large.log"),
                ] {
                    let _ = shell.update(message);
                }
                assert_eq!(asked(&shell).len(), 5);
                ends(&mut shell, id);
                assert_eq!(asked(&shell), left, "{what}");
            }
        }

        #[test]
        fn a_question_about_closing_or_quitting_that_waits_goes_away_with_undo() {
            let (mut shell, [id]) = with_changed_files(["a.txt"]);
            let _ = shell.update(Message::QuitRequested);
            let _ = shell.update(Message::TabClosed(id));
            let _ = shell.update(reopened(&shell, id));
            let _ = shell.update(large("large.log"));
            assert_eq!(asked(&shell).len(), 4);
            select(&mut shell, id);
            let _ = shell.update(Message::Undo);
            assert_eq!(asked(&shell), ["open large.log"]);
        }

        #[test]
        fn undo_takes_no_question_away_while_the_app_asks_about_overwriting() {
            let (mut shell, [id]) = with_changed_files(["a.txt"]);
            for message in [
                Message::Save,
                Message::QuitRequested,
                Message::TabClosed(id),
                reopened(&shell, id),
            ] {
                let _ = shell.update(message);
            }
            let all = ["reopen a.txt", "close a.txt", "quit", "overwrite a.txt"];
            assert_eq!(asked(&shell), all);
            select(&mut shell, id);
            let _ = shell.update(Message::Undo);
            assert_eq!(asked(&shell), all);
        }

        #[test]
        fn a_question_about_overwriting_hides_the_message_about_the_file_only_while_it_is_shown() {
            let (mut shell, _) = with_changed_files(["a.txt"]);
            let _ = shell.update(Message::Save);
            assert!(!shell.announces_disk_change());
            let _ = shell.update(large("large.log"));
            assert_eq!(asked(&shell), ["open large.log", "overwrite a.txt"]);
            assert!(shell.announces_disk_change());
        }

        #[test]
        fn a_question_that_gets_its_turn_closes_an_open_menu() {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste("text")));
            let id = shell.core.active_doc().id;
            let _ = shell.update(large("large.log"));
            let _ = shell.update(Message::TabClosed(id));
            let _ = shell.update(Message::ContextMenuOpened);
            // Undo takes the changes back.
            let _ = shell.update(Message::Undo);
            assert_eq!(asked(&shell), ["open large.log"]);
            assert!(shell.context_menu.is_none());

            // The next one can be of the same kind.
            let (mut shell, [first, second]) = with_changed_files(["first.txt", "second.txt"]);
            let _ = shell.update(Message::TabClosed(first));
            let _ = shell.update(Message::TabClosed(second));
            let _ = shell.update(Message::ContextMenuOpened);
            let _ = shell.update(Message::Undo);
            assert_eq!(asked(&shell), ["close first.txt"]);
            assert!(shell.context_menu.is_none());
        }

        #[test]
        fn a_file_that_the_user_opens_or_loads_is_asked_about_first() {
            let (mut shell, [a]) = with_changed_files(["a.txt"]);
            for (message, all) in [
                (large("one.log"), &["open one.log"][..]),
                // One after the other, as when several are dropped.
                (large("two.log"), &["open one.log", "open two.log"]),
                (large("one.log"), &["open one.log", "open two.log"]),
                (
                    reopened(&shell, a),
                    &["reopen a.txt", "open one.log", "open two.log"],
                ),
                (
                    large("two.log"),
                    &["open two.log", "reopen a.txt", "open one.log"],
                ),
                (
                    large("three.log"),
                    &[
                        "open two.log",
                        "open three.log",
                        "reopen a.txt",
                        "open one.log",
                    ],
                ),
            ] {
                let _ = shell.update(message);
                assert_eq!(asked(&shell), all);
            }
            // Only the large ones are counted as such.
            let says = load_prompt(shell.asks_to_load()[0], false, 2);
            assert!(says.ends_with("2 more large files are waiting."));
            assert!(iced_test::simulator(shell.view()).find(says).is_ok());
        }

        const FILES: [&str; 3] = ["a.txt", "b.txt", "c.txt"];

        /// A window with three files, and what is outside of it in the random test below.
        struct World {
            shell: Shell,
            dir: tempfile::TempDir,
            /// What the app has read and written, but has not heard of yet.
            results: Vec<Message>,
            /// The tabs that the user wants to close, and whether they want to quit. Whatever may
            /// call that off takes it back here.
            closing: HashSet<TabId>,
            quits: bool,
            has_quit: bool,
        }

        impl World {
            fn new() -> Self {
                let dir = tempfile::tempdir().expect("a folder");
                let (mut shell, _) = Shell::new();
                for path in FILES.map(|name| dir.path().join(name)) {
                    std::fs::write(&path, "text").expect("a file");
                    drop_file(&mut shell, &path);
                }
                World {
                    shell,
                    dir,
                    results: vec![],
                    closing: HashSet::new(),
                    quits: false,
                    has_quit: false,
                }
            }

            /// Something has happened to tab `id` that can call off closing it, and quitting.
            fn may_stay_open(&mut self, id: TabId) {
                self.closing.remove(&id);
                self.quits = false;
            }

            /// Hand `message` to the app. The questions may only change as ADR-0275 says.
            fn send(&mut self, message: Message) -> Result<(), TestCaseError> {
                let sent: String = format!("{message:?}").chars().take(80).collect();
                // The user has not just asked for something that may need an answer.
                let by_itself = matches!(
                    message,
                    Message::Saved { result: Ok(_), .. }
                        | Message::Edit(_)
                        | Message::Undo
                        | Message::TabSelected(_)
                        | Message::DiskEvent { .. }
                        | Message::DiskChangeObserved { .. }
                );
                let (mut is_answer, mut opened, mut held_back) = (false, None, None);
                // The tab whose file has been read or written.
                let mut tab = None;
                match &message {
                    Message::TabClosed(id) => {
                        self.closing.insert(*id);
                    }
                    Message::CloseChoiceMade { id, choice } => {
                        is_answer = true;
                        if let CloseChoice::Cancel = choice {
                            self.closing.remove(id);
                        }
                    }
                    Message::QuitRequested => self.quits = true,
                    Message::QuitChoiceMade(choice) => {
                        is_answer = true;
                        match choice {
                            QuitChoice::SaveAll => {}
                            QuitChoice::DiscardAll { .. } => self.closing.clear(),
                            QuitChoice::Cancel => self.quits = false,
                        }
                    }
                    Message::OverwriteChoiceMade { id, choice } => {
                        is_answer = true;
                        if let OverwriteChoice::Cancel = choice {
                            self.may_stay_open(*id);
                        }
                    }
                    Message::LoadCancelled(_) => is_answer = true,
                    Message::LoadConfirmed(_) => {
                        is_answer = true;
                        tab = self.shell.asks_to_load()[0].file.tab;
                        self.closing.retain(|id| Some(*id) != tab);
                        self.quits = false;
                    }
                    Message::FileRead { file, .. } => {
                        match file.tab {
                            Some(id) => {
                                tab = file.tab;
                                self.closing.remove(&id);
                            }
                            None => {
                                opened = file.path.file_name().map(|name| name.to_owned());
                                // If it has a tab by now, that one stays open (#409).
                                let core = &self.shell.core;
                                if let Some(index) = core.tab_of(&file.path) {
                                    self.closing.remove(&core.docs[index].id);
                                }
                            }
                        }
                        self.quits = false;
                    }
                    Message::FileDropped(_) => {
                        self.closing.clear();
                        self.quits = false;
                    }
                    Message::Saved { id, result, .. } => match result {
                        Ok(_) => tab = Some(*id),
                        Err(NotSaved::Changed(_)) => held_back = Some(*id),
                        Err(NotSaved::Failed(_)) => self.may_stay_open(*id),
                    },
                    _ => {}
                }
                let title = |id| {
                    let doc = self.shell.core.docs.iter().find(|doc| Some(doc.id) == id);
                    doc.map(|doc| doc.title().into_owned())
                };
                let of_file = title(tab);

                let before = asked(&self.shell);
                let task = self.shell.update(message);
                let after = asked(&self.shell);
                let core = &self.shell.core;
                let parts = |question: &String| {
                    let (kind, name) = question.split_once(' ').unwrap_or((question, ""));
                    (kind.to_string(), name.to_string())
                };
                let has_no_point = |question: &String| {
                    let (kind, name) = parts(question);
                    // Several tabs can be called "Untitled".
                    let mut docs = core.docs.iter().filter(|doc| doc.title() == name);
                    match kind.as_str() {
                        "quit" => core.unsaved().is_empty(),
                        "close" => !docs.any(|doc| doc.dirty()),
                        "reopen" => !docs.any(|doc| doc.loses_changes_if_read_again()),
                        "load" | "overwrite" => docs.next().is_none(),
                        _ => false,
                    }
                };
                for question in &after {
                    prop_assert!(!has_no_point(question), "{question} stays after {sent}");
                }
                // Until the answer, the tab needs a question before it closes (#575).
                for question in &self.shell.questions {
                    if let Question::Overwrite(save) = question {
                        let id = save.id;
                        let is_covered = core.is_unsaved(id) || core.is_being_saved(id);
                        prop_assert!(is_covered, "{} can close after {sent}", save.title);
                    }
                }
                // The other way round, no tab waits for a question that is not there. There is no
                // file picker here, which could take the place of one.
                for doc in core.docs.iter().filter(|doc| doc.asks_to_overwrite()) {
                    let is_it =
                        |q: &Question| matches!(q, Question::Overwrite(save) if save.id == doc.id);
                    let is_asked = self.shell.questions.iter().any(is_it);
                    prop_assert!(
                        is_asked,
                        "{} waits for no question after {sent}",
                        doc.title()
                    );
                }
                for question in before.iter().filter(|q| !after.contains(q)) {
                    if is_answer && *question == before[0] {
                        continue;
                    }
                    let (kind, name) = parts(question);
                    let is_of_file = of_file.as_ref() == Some(&name) && kind != "close";
                    let may_go = is_of_file || has_no_point(question);
                    prop_assert!(may_go, "{question} is lost after {sent}");
                    // Nobody has to answer it any more, so nothing closes because of it.
                    match kind.as_str() {
                        "quit" => self.quits = false,
                        "close" => {
                            for doc in core.docs.iter().filter(|doc| doc.title() == name) {
                                self.closing.remove(&doc.id);
                            }
                        }
                        _ => {}
                    }
                }

                let is_new = |question: &&String| !before.contains(question);
                let mut expected = before.clone();
                expected.retain(|question| after.contains(question));
                let new = after.iter().find(is_new);
                let opened = opened.map(|name| format!("open {}", name.display()));
                if by_itself {
                    expected.extend(after.iter().filter(is_new).cloned());
                } else if let Some(file) = opened.filter(|file| after.contains(file)) {
                    // Several files that are opened one after the other keep their order.
                    let is_file = |question: &&String| question.starts_with("open");
                    let files = expected.iter().take_while(is_file).count();
                    if !expected[..files].contains(&file) {
                        expected.retain(|question| *question != file);
                        expected.insert(files, file);
                    }
                } else if let Some(wanted) = new.or(after.first()) {
                    // It comes first, and can have been there already.
                    expected.retain(|question| question != wanted);
                    expected.insert(0, wanted.clone());
                }
                prop_assert_eq!(&after, &expected, "after {}", sent);

                if let Some(id) = held_back
                    && self.shell.error.is_some()
                {
                    self.may_stay_open(id); // there was no tab to ask about any more
                }
                self.run(task);
                // A text whose save has failed can come back in a tab of its own (ADR-0274). The
                // user does not want it. To save it, a real file picker would open.
                let docs = &self.shell.core.docs;
                if let Some(doc) = docs.iter().find(|doc| doc.path.is_none() && doc.dirty())
                    && self.shell.asks_to_close() != Some(doc.id)
                {
                    let (id, choice) = (doc.id, CloseChoice::Discard);
                    self.send(Message::TabClosed(id))?;
                    self.send(Message::CloseChoiceMade { id, choice })?;
                }
                Ok(())
            }

            /// Do what the app has asked for. It hears of the result later. This must never be a
            /// file picker, which would open on the screen.
            fn run(&mut self, task: Task<Message>) {
                use iced_test::futures::futures::executor::block_on_stream;
                use iced_test::runtime::{Action, task::into_stream, window};
                for action in into_stream(task).into_iter().flat_map(block_on_stream) {
                    match action {
                        Action::Output(message) => {
                            let picks = matches!(message, Message::SavePicked { .. });
                            assert!(!picks, "a file picker was asked for");
                            self.results.push(message);
                        }
                        Action::Window(window::Action::GetLatest(answer)) => {
                            let _ = answer.send(Some(iced::window::Id::unique()));
                        }
                        Action::Window(window::Action::Close(_)) => self.has_quit = true,
                        _ => {}
                    }
                }
            }

            /// One thing that the user, the drives or other programs do.
            fn step(&mut self, n: usize, kind: u8, file: usize) -> Result<(), TestCaseError> {
                let path = self.dir.path().join(FILES[file]);
                let core = &self.shell.core;
                let doc = &core.docs[file.min(core.docs.len() - 1)];
                let (id, active) = (doc.id, core.active_doc());
                let message = match kind {
                    0..=3 => Message::TabSelected(file),
                    4..=7 if active.path.is_some() => Message::Edit(paste(&format!("{n} "))),
                    8 => Message::Undo,
                    9..=11 if active.path.is_some() => Message::Save,
                    12..=14 => {
                        let question = format!("close {}", doc.title());
                        let asks = doc.dirty();
                        self.send(Message::TabClosed(id))?;
                        let is_first = asked(&self.shell).first() == Some(&question);
                        prop_assert!(is_first || !asks, "{} is not asked", question);
                        return Ok(());
                    }
                    15 | 16 => {
                        let asks = !core.unsaved().is_empty();
                        self.send(Message::QuitRequested)?;
                        prop_assert!(self.shell.asks_to_quit().is_some() || !asks);
                        return Ok(());
                    }
                    17..=22 if !self.shell.questions.is_empty() => {
                        let by = [Answer::Yes, Answer::No, Answer::Cancel];
                        let by = by.into_iter().nth(file).expect("an answer");
                        answer(&self.shell, by)
                    }
                    23 | 24 => {
                        std::fs::write(&path, format!("other {n}")).expect("a file");
                        return Ok(());
                    }
                    25 | 26 => watched(&path),
                    27..=32 if !self.results.is_empty() => {
                        self.results.remove(n % self.results.len())
                    }
                    33 => {
                        for result in &mut self.results {
                            if let Message::Saved { result, .. } = result {
                                *result = Err(NotSaved::Failed("disk full".into()));
                            }
                        }
                        return Ok(());
                    }
                    34 | 35 => large(["one.log", "two.log", "three.log"][file]),
                    36 if doc.path.is_some() => {
                        let path = path_of(&self.shell, id);
                        let text = "x\n".repeat(LARGE_FILE_LINES);
                        reload_result(id, path.to_str().unwrap(), &text, true)
                    }
                    37 if active.path.is_some() => Message::ReopenAs("UTF-8".into()),
                    38 if doc.disk_status.is_announced() => Message::ReloadChangedFile(id),
                    39 => Message::FileDropped(path),
                    _ => return Ok(()),
                };
                self.send(message)
            }

            /// The user says yes to everything until nothing is left to answer, and every save
            /// works.
            fn finish(&mut self) -> Result<(), TestCaseError> {
                for _ in 0..1000 {
                    let next = if self.has_quit {
                        return Ok(());
                    } else if !self.shell.questions.is_empty() {
                        answer(&self.shell, Answer::Yes)
                    } else if !self.results.is_empty() {
                        self.results.remove(0)
                    } else {
                        return Ok(());
                    };
                    self.send(next)?;
                }
                Err(TestCaseError::fail("it never ends"))
            }
        }

        /// What happens in the random test. Often a question comes up by itself soon while another
        /// one is open.
        fn steps() -> impl Strategy<Value = Vec<(u8, usize)>> {
            let type_in = |file| [(0, file), (4, 0)];
            // `a.txt` is edited while it is saved for closing.
            let closes = [
                &type_in(0)[..],
                &[(12, 0), (17, 0)],
                &type_in(0),
                &type_in(1),
                &[(12, 1)],
            ];
            // `a.txt` and `b.txt` have changed, and "Save all" has asked about the first.
            let changes = |file| [(23, file), (25, file), (27, 0)];
            let saves_all = [
                &type_in(0)[..],
                &changes(0),
                &type_in(1),
                &changes(1),
                &[(15, 0), (17, 0), (17, 0)],
                &type_in(2),
                &[(12, 2)],
            ];
            let start = prop_oneof![
                Just(vec![]),
                Just(closes.concat()),
                Just(saves_all.concat()),
            ];
            let steps = proptest::collection::vec((0u8..40, 0usize..3), 0..60);
            (start, steps).prop_map(|(start, steps)| [start, steps].concat())
        }

        proptest! {
            /// Whatever is asked and answered in any order while files are read and written: no
            /// question goes away without an answer while it has a point, only what the user does
            /// brings another one to the front, and each gets its turn. In the end every tab that
            /// should close is closed, and the app has quit if it should.
            #[test]
            fn every_question_gets_its_turn(steps in steps()) {
                let mut world = World::new();
                for (n, (kind, file)) in steps.into_iter().enumerate() {
                    world.step(n, kind, file)?;
                    if world.has_quit {
                        return Ok(());
                    }
                }
                world.finish()?;
                if world.has_quit {
                    return Ok(());
                }
                prop_assert!(!world.quits, "quitting is forgotten");
                prop_assert!(!world.shell.core.closing_waits_for_save(), "something waits");
                let stays = world.closing.iter().find(|id| is_open(&world.shell, **id));
                prop_assert_eq!(stays, None, "closing is forgotten");
            }
        }
    }
}

/// Tests that click and type in the real `view` (#70, ADR-0108). iced's
/// [`Simulator`](iced_test::Simulator) builds it with the software renderer, without a
/// window or a GPU. It finds widgets by the text on them, clicks and types, and returns
/// the [`Message`]s that come out. Each test gives those to [`Shell::update`]. Because
/// the widgets are found by their *text*, the tests run unchanged on Linux, macOS and
/// Windows (no reference images).
///
/// Every test has to **fail if the widget it names is broken**. If the widget is not
/// there, `click` or `find` returns an error, and the `expect` below panics. If it
/// sends the wrong message or none, nothing changes, and the check after it fails.
#[cfg(test)]
mod ui_tests {
    use super::tests::{
        GONE, close_tab, file_read, file_read_again, keep, read_as, update_and_finish, watched,
    };
    use super::*;
    use iced::window;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::{Simulator, simulator};
    use std::time::{Duration, Instant};

    /// The same window after its questions were on the screen for long enough to be answered
    /// (#305).
    fn after_the_pause(mut ui: Simulator<'_, Message>) -> Simulator<'_, Message> {
        let start = Instant::now();
        for ms in [0, 10, 510, 520] {
            let frame = window::Event::RedrawRequested(start + Duration::from_millis(ms));
            let _ = ui.simulate([iced::Event::Window(frame)]);
        }
        ui
    }

    /// The file of the active tab was checked after a report of the watch, and `meta` is
    /// its fingerprint.
    fn checked(shell: &Shell, meta: Option<DiskMeta>) -> Message {
        let doc = shell.core.active_doc();
        Message::DiskChangeObserved {
            id: doc.id,
            path: doc.path.clone().expect("a file"),
            base: doc.disk_meta().copied(),
            meta: meta.ok_or(GONE),
        }
    }

    // `send` and `send_and_finish` take the messages and not the simulator: `ui` borrows
    // `shell` through `shell.view()`, so one call could not take both.
    // `ui.into_messages()` uses up the simulator. That ends the borrow, and then `shell`
    // can be changed. So the messages have to be the first argument.

    /// Gives each of `messages` to the shell.
    fn send(messages: impl IntoIterator<Item = Message>, shell: &mut Shell) {
        for message in messages {
            let _ = shell.update(message);
        }
    }

    /// The same with [`update_and_finish`]. Returns whether the app has ended.
    fn send_and_finish(messages: impl IntoIterator<Item = Message>, shell: &mut Shell) -> bool {
        messages.into_iter().fold(false, |ended, message| {
            ended | update_and_finish(shell, message)
        })
    }

    #[test]
    fn clicking_new_opens_a_second_tab() {
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.docs.len(), 1, "starts with one tab");

        let mut ui = simulator(shell.view());
        ui.click("New").expect("the New toolbar button");
        send(ui.into_messages(), &mut shell);

        assert_eq!(shell.core.docs.len(), 2, "New opened a second tab");
    }

    /// Type a letter into the tab at `index`.
    fn type_into(shell: &mut Shell, index: usize) {
        let _ = shell.update(Message::TabSelected(index));
        let letter = text_editor::Edit::Insert('x');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(letter)));
    }

    /// Regression (#448): the number was the one from the moment the app asked.
    #[test]
    fn the_question_about_quitting_says_how_many_documents_are_unsaved_now() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::NewTab);
        type_into(&mut shell, 1);
        let shows = |shell: &Shell, text: &str| simulator(shell.view()).find(text).is_ok();
        let _ = shell.update(Message::QuitRequested);
        assert!(shows(&shell, "1 unsaved document."));
        type_into(&mut shell, 0);
        assert!(shows(&shell, "2 unsaved documents."));
        let _ = shell.update(Message::Undo);
        assert!(shows(&shell, "1 unsaved document."));
        // With the last one, the question goes away for good.
        let _ = shell.update(Message::TabSelected(1));
        let _ = shell.update(Message::Undo);
        assert!(!shows(&shell, "Discard all"));
        type_into(&mut shell, 1);
        assert!(!shows(&shell, "Discard all"));
    }

    /// Regression (#448): in a busy app, a click can come before the new number is drawn.
    /// The number alone would not do: here it is 1 both times.
    #[test]
    fn discard_all_does_not_drop_what_the_question_had_not_counted() {
        for takes_back in [false, true] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::NewTab);
            type_into(&mut shell, 1);
            let _ = shell.update(Message::QuitRequested);
            let click = |shell: &Shell| {
                let mut ui = after_the_pause(simulator(shell.view()));
                ui.click("Discard all").expect("Discard all");
                let messages: Vec<Message> = ui.into_messages().collect();
                messages
            };
            let messages = click(&shell);
            type_into(&mut shell, 0);
            if takes_back {
                let _ = shell.update(Message::TabSelected(1));
                let _ = shell.update(Message::Undo);
            }
            for message in messages {
                assert!(!update_and_finish(&mut shell, message), "it asks again");
            }
            // The next answer is about all that is unsaved.
            let messages = click(&shell);
            let mut ends = messages.into_iter();
            assert!(ends.any(|message| update_and_finish(&mut shell, message)));
        }
    }

    /// Regression (#575): the tab has the loaded text, so it closed at once, and the text
    /// that the user had just wanted to save was gone.
    #[test]
    fn a_tab_does_not_close_while_the_window_asks_about_overwriting_its_file() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/a.txt", read_as("mine")));
        let changed = DiskMeta {
            hash: 1,
            ..watch::fingerprint(Path::new(""), b"other")
        };
        let message = checked(&shell, Some(changed));
        let _ = shell.update(message);
        let click = |shell: &mut Shell, button: &str| {
            let mut ui = after_the_pause(simulator(shell.view()));
            ui.click(button).expect(button);
            for message in ui.into_messages().collect::<Vec<_>>() {
                assert!(!update_and_finish(shell, message), "the app closed");
            }
        };
        let shows = |shell: &Shell, text: &str| simulator(shell.view()).find(text).is_ok();
        let question = "\u{201c}a.txt\u{201d} changed on disk since you opened it. Overwrite it?";
        assert!(shows(&shell, "a.txt"));
        // Not through `click`: the look at the file that follows would report it as gone.
        let mut ui = simulator(shell.view());
        ui.click("Save").expect("Save in the toolbar");
        for message in ui.into_messages().collect::<Vec<_>>() {
            let _ = shell.update(message);
        }
        assert!(shows(&shell, question));
        assert!(shows(&shell, "a.txt \u{2022}"));

        click(&mut shell, "\u{00d7}");
        assert!(shows(&shell, "\u{201c}a.txt\u{201d} has unsaved changes."));
        click(&mut shell, "Cancel");
        let _ = shell.update(Message::QuitRequested);
        assert!(shows(&shell, "1 unsaved document."));
        click(&mut shell, "Cancel");
        assert!(shows(&shell, question));

        // After "Cancel" all is as it was before "Save".
        click(&mut shell, "Cancel");
        assert!(shows(&shell, "a.txt"));
        click(&mut shell, "\u{00d7}");
        assert!(shows(&shell, "Untitled"), "the tab has closed");
    }

    #[test]
    fn clicking_the_in_tab_close_glyph_closes_a_clean_tab() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::NewTab); // two clean tabs
        assert_eq!(shell.core.docs.len(), 2);

        let mut ui = simulator(shell.view());
        // The first `×` in the view is the one that closes the first tab.
        ui.click("\u{00d7}").expect("an in-tab close glyph");
        send(ui.into_messages(), &mut shell);

        assert_eq!(shell.core.docs.len(), 1, "the close glyph closed a tab");
    }

    #[test]
    fn find_button_reveals_the_find_bar() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open, "find starts closed");

        let mut ui = simulator(shell.view());
        ui.click("Find").expect("the Find toolbar button");
        send(ui.into_messages(), &mut shell);
        assert!(shell.core.find.open, "Find opened the bar");

        // Build the view again. Now the find and replace bar is there.
        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Replace").is_ok(),
            "the find/replace bar should be visible once open"
        );
    }

    /// The three inputs of the find bar must have the ids that Ctrl+F, Ctrl+H and
    /// Ctrl+G set the focus with (#128). If an `.id(...)` is renamed or missing, there
    /// is no error anywhere. The shortcut opens the bar, and the caret just stays in
    /// the editor. So look for each id in the real view.
    #[test]
    fn find_bar_inputs_carry_the_ids_the_accelerators_focus() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open, "Ctrl+F opened the bar");

        let mut ui = simulator(shell.view());
        for field in [FindField::Find, FindField::Replace, FindField::GoTo] {
            assert!(
                ui.find(iced_test::selector::id(field.id())).is_ok(),
                "no widget carries {field:?}'s id — its accelerator cannot focus it"
            );
        }
    }

    /// The three fields must have *different* ids. If two had the same one, the test
    /// above would still find both, but Ctrl+H or Ctrl+G would go to the wrong field.
    #[test]
    fn each_find_field_has_its_own_id() {
        let ids = [
            FindField::Find.id(),
            FindField::Replace.id(),
            FindField::GoTo.id(),
        ];
        let unique: HashSet<_> = ids.iter().cloned().collect();
        assert_eq!(unique.len(), ids.len(), "find-bar ids must be distinct");
    }

    #[test]
    fn the_button_in_the_about_panel_shows_the_licences_in_a_tab() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let mut ui = simulator(shell.view());
        ui.click("Third-party licenses").expect("the button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert!(!shell.core.about_open(), "the panel is closed");
        let doc = shell.core.active_doc();
        assert_eq!(doc.title(), "THIRD-PARTY-LICENSES.txt");
        assert!(
            doc.content() == licences::text(),
            "the text of the licences"
        );
        assert!(!doc.dirty());
        assert!(
            shell.active_editor().text() == doc.content(),
            "the editor shows it"
        );
        let mut ui = simulator(shell.view());
        ui.find("THIRD-PARTY-LICENSES.txt").expect("the tab");
    }

    /// The app has no smallest size. So the buttons have to be whole in every window
    /// that is wide enough for the widest one of them.
    #[test]
    fn the_buttons_of_the_about_panel_wrap_in_a_narrow_window() {
        use iced::{Rectangle, Size};

        const BUTTONS: [&str; 5] = [
            "Homepage",
            "License",
            "Third-party licenses",
            "Report an issue",
            "Close",
        ];
        /// The padding of the panel, and that of a button beside its text.
        const AROUND_A_TEXT: f32 = 16.0 + 10.0;
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let texts_at = |shell: &mut Shell, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let size = Size::new(width, 768.0);
            let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
            BUTTONS.map(|label| ui.find(label).expect(label).bounds())
        };

        let natural = texts_at(&mut shell, 4000.0);
        assert!(
            natural.windows(2).all(|pair| pair[0].y == pair[1].y),
            "a wide window has one row: {natural:?}"
        );
        let widest = natural.iter().map(|text| text.width).fold(0.0, f32::max);
        let narrowest_fit = (widest + 2.0 * AROUND_A_TEXT).ceil() as u32;
        // A row that does not wrap squeezes a button in every window that is too narrow for
        // it, so wide steps find that.
        for width in (narrowest_fit..=800).step_by(40) {
            let width = width as f32;
            let texts: [Rectangle; 5] = texts_at(&mut shell, width);
            for ((label, text), wide) in BUTTONS.iter().zip(texts).zip(natural) {
                assert!(
                    (text.width - wide.width).abs() < 0.5
                        && (text.height - wide.height).abs() < 0.5,
                    "{label} on a {width} px window: squeezed to {text:?}"
                );
                assert!(
                    text.x >= AROUND_A_TEXT - 0.5
                        && text.x + text.width <= width - AROUND_A_TEXT + 0.5,
                    "{label} on a {width} px window: at {text:?}, past the edge"
                );
            }
        }
    }

    #[test]
    fn clicking_about_opens_the_centred_modal() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.about_open(), "about starts closed");

        let mut ui = simulator(shell.view());
        ui.click("About").expect("the About toolbar button");
        send(ui.into_messages(), &mut shell);
        assert!(shell.core.about_open(), "About opened the panel");

        // Build the view again. Now the buttons with the links are there.
        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Homepage").is_ok(),
            "the About modal should be visible once open"
        );
    }

    /// So that the version can be pointed at, and a click that misses a button does no harm.
    #[test]
    fn a_click_on_the_about_panel_leaves_it_open() {
        use iced::mouse::Button;

        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let mut ui = simulator(shell.view());
        let licence = ui.find(LICENSE).expect("the licence").bounds();
        let close = ui.find("Close").expect("Close").bounds();
        for button in [Button::Left, Button::Right] {
            // The empty space is to the right of the licence, which is a short line.
            for place in [licence.center(), Point::new(close.x, licence.center_y())] {
                click_with(&mut ui, place, button);
            }
        }
        let messages = sent(ui);
        assert!(messages.is_empty(), "a click on the panel: {messages:?}");

        let mut ui = simulator(shell.view());
        click_at(&mut ui, Point::new(close.x + close.width + 40.0, close.y));
        let messages = sent(ui);
        assert!(
            matches!(messages[..], [Message::CloseAbout]),
            "a click beside the panel: {messages:?}"
        );
    }

    fn wheel(y: f32) -> iced::Event {
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y },
        })
    }

    /// Ctrl, or Cmd on a Mac, is pressed and stays down.
    fn hold_ctrl() -> iced::Event {
        use iced::keyboard::{Event, Modifiers};
        iced::Event::Keyboard(Event::ModifiersChanged(Modifiers::COMMAND))
    }

    /// With Ctrl held, iced's `pick_list` picks the next entry when the wheel is turned
    /// over it (#219). This goes over the whole window with the find bar open, so it finds
    /// every dropdown in the bars that is not made with `dropdown`, also one that is added
    /// later. One in a panel needs a test of its own.
    #[test]
    fn ctrl_and_the_wheel_only_ever_scroll() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));

        let mut ui = simulator(shell.view());
        let _ = ui.simulate([hold_ctrl()]);
        // The window is 1024×768, and every dropdown is wider and higher than one step.
        for y in (0..768).step_by(10) {
            for x in (0..1024).step_by(40) {
                ui.point_at(Point::new(x as f32, y as f32));
                let _ = ui.simulate([wheel(1.0), wheel(-1.0)]);
            }
        }
        for message in ui.into_messages() {
            assert!(
                matches!(
                    message,
                    Message::ScrollNudge | Message::Edit(text_editor::Action::Scroll { .. })
                ),
                "the wheel sent {message:?}"
            );
        }
    }

    /// A place on the dropdown behind `label`.
    fn dropdown_at(ui: &mut Simulator<'_, Message>, label: &str) -> Point {
        let label = ui.find(label).expect("the label").bounds();
        Point::new(label.x + label.width + 40.0, label.center_y())
    }

    /// The window follows the pointer itself, so [`Simulator::point_at`] is not enough.
    fn move_to(ui: &mut Simulator<'_, Message>, at: Point) {
        ui.point_at(at);
        let moved = iced::mouse::Event::CursorMoved { position: at };
        let _ = ui.simulate([iced::Event::Mouse(moved)]);
    }

    /// Move the pointer to `at` and click. A list picks what was last moved over.
    fn click_at(ui: &mut Simulator<'_, Message>, at: Point) {
        click_with(ui, at, iced::mouse::Button::Left);
    }

    fn click_with(ui: &mut Simulator<'_, Message>, at: Point, button: iced::mouse::Button) {
        use iced::mouse::Event::{ButtonPressed, ButtonReleased};

        move_to(ui, at);
        let _ =
            ui.simulate([ButtonPressed(button), ButtonReleased(button)].map(iced::Event::Mouse));
    }

    /// The wheel is kept from a closed dropdown (#219), but the open list still scrolls,
    /// with and without Ctrl.
    #[test]
    fn a_click_opens_a_dropdown_and_the_wheel_scrolls_its_list() {
        let (shell, _) = Shell::new();
        // Open the list of languages, send it `events`, and pick what is then under the
        // pointer.
        let picked_after = |events: Vec<iced::Event>| {
            let mut ui = simulator(shell.view());
            let dropdown = dropdown_at(&mut ui, "Language:");
            click_at(&mut ui, dropdown);
            let in_the_list = Point::new(dropdown.x, dropdown.y + 200.0);
            move_to(&mut ui, in_the_list);
            let _ = ui.simulate(events);
            click_at(&mut ui, in_the_list);
            match sent(ui).pop() {
                Some(Message::SetLanguage(name)) => name,
                other => panic!("nothing was picked from the list: {other:?}"),
            }
        };

        let unscrolled = picked_after(vec![]);
        let scrolled = picked_after(vec![wheel(-3.0)]);
        assert_ne!(scrolled, unscrolled, "the wheel scrolls the list");
        let with_ctrl = picked_after(vec![hold_ctrl(), wheel(-3.0)]);
        assert_eq!(with_ctrl, scrolled, "Ctrl makes no difference to it");
    }

    /// Whatever is under the pointer does not get the click that closes the list, with either
    /// button (#292). The next click, on `New`, is an ordinary one again. After one on the
    /// text, it waits for the text's report of where the pointer is, so it sends nothing here.
    #[test]
    fn a_click_beside_an_open_dropdown_only_closes_it() {
        use iced::mouse::Button;

        let shell = shell_with_ten_files();
        let mut ui = simulator(shell.view());
        let dropdowns = [
            ("Text ops\u{2026}", dropdown_at(&mut ui, "Find")),
            ("Editor font:", dropdown_at(&mut ui, "Editor font:")),
            ("UI font:", dropdown_at(&mut ui, "UI font:")),
            ("Language:", dropdown_at(&mut ui, "Language:")),
            ("the encoding", dropdown_at(&mut ui, "LF")),
            // The last one in the status bar, which ends 12 px before the window does.
            (
                "Reopen as\u{2026}",
                Point::new(970.0, dropdown_at(&mut ui, "LF").y),
            ),
        ];
        // No list covers one of these places.
        let mut places = vec![
            dropdowns[1],
            dropdowns[2],
            ("the text", Point::new(660.0, 620.0)),
        ];
        for label in ["New", "Wrap", "file-0.txt"] {
            places.push((label, ui.find(label).expect(label).bounds().center()));
        }
        let new = ui.find("New").expect("New").bounds().center();

        for (dropdown, on_it) in dropdowns {
            for &(what, place) in &places {
                for button in [Button::Left, Button::Right] {
                    let mut ui = simulator(shell.view());
                    click_at(&mut ui, on_it);
                    click_with(&mut ui, place, button);
                    click_at(&mut ui, new);
                    let messages = sent(ui);
                    let expected = match messages[..] {
                        [Message::NewTab] => what != "the text",
                        [] => what == "the text",
                        _ => false,
                    };
                    assert!(
                        expected,
                        "{dropdown} was open, then a click on {what} ({button:?}) and one on New, \
                         which should send only NewTab: {messages:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_wheel_does_not_scroll_the_text_beside_an_open_dropdown() {
        let (shell, _) = Shell::new();
        let mut ui = simulator(shell.view());
        let dropdown = dropdown_at(&mut ui, "Editor font:");
        click_at(&mut ui, dropdown);
        move_to(&mut ui, Point::new(700.0, 600.0));
        let _ = ui.simulate([wheel(-3.0)]);
        let messages = sent(ui);
        assert!(messages.is_empty(), "the wheel sent {messages:?}");
    }

    /// It opens no list, chooses nothing and does not close the list either. So the left button
    /// can still choose an entry.
    #[test]
    fn a_right_click_on_a_dropdown_or_its_list_does_nothing() {
        use iced::mouse::Button::{Left, Right};

        let (shell, _) = Shell::new();
        for on_the_list in [false, true] {
            let mut ui = simulator(shell.view());
            let dropdown = dropdown_at(&mut ui, "Language:");
            // Without the list, this is the text, and a click there sends a message too.
            let entry = Point::new(dropdown.x, dropdown.y + 200.0);
            let (what, clicks) = if on_the_list {
                ("the list", [(dropdown, Left), (entry, Right)])
            } else {
                ("the dropdown", [(dropdown, Right), (dropdown, Left)])
            };
            for (place, button) in clicks {
                click_with(&mut ui, place, button);
            }
            click_at(&mut ui, entry);
            let messages = sent(ui);
            assert!(
                matches!(messages[..], [Message::SetLanguage(_)]),
                "a right-click on {what}, and only the left click after it should choose a \
                 language: {messages:?}"
            );
        }
    }

    /// The pointer is a hand over the open list, and an arrow over everything beside it.
    #[test]
    fn the_pointer_is_a_hand_over_an_open_list_and_an_arrow_beside_it() {
        use iced::mouse::{Button::Left, Cursor, Event, Interaction};
        use iced_test::runtime::user_interface::State;

        let (shell, _) = Shell::new();
        let mut ui = simulator(shell.view());
        let dropdown = dropdown_at(&mut ui, "Editor font:");
        let first_entry = Point::new(dropdown.x, dropdown.y + 28.0);
        let text = Point::new(700.0, 600.0);

        let mut renderer = iced::Renderer::new(iced::Font::MONOSPACE, iced::Pixels(16.0));
        let mut ui = UserInterface::build(
            shell.view(),
            iced::Size::new(1024.0, 768.0),
            Cache::default(),
            &mut renderer,
        );
        let mut pointer_after = |event, at| {
            let (state, _) = ui.update(
                &[iced::Event::Mouse(event)],
                Cursor::Available(at),
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Vec::new(),
            );
            match state {
                State::Updated {
                    mouse_interaction, ..
                } => mouse_interaction,
                State::Outdated => panic!("nothing here changes the widgets"),
            }
        };
        let moved = |position| Event::CursorMoved { position };

        assert_eq!(
            pointer_after(moved(text), text),
            Interaction::Text,
            "closed"
        );
        pointer_after(moved(dropdown), dropdown);
        pointer_after(Event::ButtonPressed(Left), dropdown);
        assert_eq!(
            [first_entry, text].map(|at| pointer_after(moved(at), at)),
            [Interaction::Pointer, Interaction::Idle],
            "over the first entry, and beside the list"
        );
    }

    // ---- The right-click menu and the list of tabs (#291) ----

    /// Ten files, so that some are only in the list of tabs, and the find bar.
    fn shell_with_ten_files() -> Shell {
        let (mut shell, _) = Shell::new();
        for i in 0..10 {
            let _ = shell.update(file_read(format!("/tmp/file-{i}.txt"), read_as(b"text")));
        }
        let _ = shell.update(Message::OpenFind(FindField::Find));
        shell
    }

    /// What was sent, without the place of the pointer over the text.
    fn sent(ui: Simulator<'_, Message>) -> Vec<Message> {
        ui.into_messages()
            .filter(|message| !matches!(message, Message::EditorCursorMoved(_)))
            .collect()
    }

    /// Whatever is under the pointer does not get the click, with either button. On a busy
    /// machine two clicks can come in one go, before the menu is gone. It stays closed.
    #[test]
    fn a_click_beside_an_open_menu_only_closes_it() {
        use iced::mouse::{Button, Event::ButtonPressed, Event::ButtonReleased};

        let mut shell = shell_with_ten_files();
        let more = format!("\u{25be} {} more", shell.tab_split().overflow.len());
        let mut ui = simulator(shell.view());
        let mut places = Vec::new();
        for label in ["New", "Wrap", "file-0.txt", "\u{00d7}", "Next", "LF", &more] {
            places.push((label, ui.find(label).expect(label).bounds().center()));
        }
        places.push(("a dropdown", dropdown_at(&mut ui, "Language:")));
        places.push(("the text", Point::new(400.0, 600.0)));
        drop(ui);
        for open in [Message::ContextMenuOpened, Message::ToggleTabsMenu] {
            for &(what, place) in &places {
                for button in [Button::Left, Button::Right] {
                    let _ = shell.update(open.clone());
                    let mut ui = simulator(shell.view());
                    move_to(&mut ui, place);
                    let click = [ButtonPressed(button), ButtonReleased(button)];
                    let _ =
                        ui.simulate([click, click].concat().into_iter().map(iced::Event::Mouse));
                    let messages = sent(ui);
                    let context =
                        format!("{open:?}, then two clicks on {what} ({button:?}): {messages:?}");
                    assert!(
                        matches!(
                            messages[..],
                            [Message::MenusDismissed, Message::MenusDismissed]
                        ),
                        "{context}"
                    );
                    send(messages, &mut shell);
                    assert!(
                        shell.context_menu.is_none() && !shell.tabs_menu_open,
                        "{context}"
                    );
                }
            }
        }
    }

    /// The same goes for the open About panel (#388).
    #[test]
    fn the_wheel_does_not_scroll_the_text_beside_an_open_menu() {
        let mut shell = shell_with_ten_files();
        let sent_by_the_wheel = |shell: &Shell| {
            let mut ui = simulator(shell.view());
            move_to(&mut ui, Point::new(400.0, 600.0));
            let _ = ui.simulate([wheel(-3.0)]);
            sent(ui)
        };

        let without_a_menu = sent_by_the_wheel(&shell);
        assert!(
            matches!(
                without_a_menu[..],
                [Message::Edit(text_editor::Action::Scroll { .. })]
            ),
            "{without_a_menu:?}"
        );
        for (open, close) in [
            (Message::ContextMenuOpened, Message::MenusDismissed),
            (Message::ToggleTabsMenu, Message::MenusDismissed),
            (Message::ToggleAbout, Message::CloseAbout),
        ] {
            let _ = shell.update(open.clone());
            let messages = sent_by_the_wheel(&shell);
            assert!(messages.is_empty(), "{open:?}: {messages:?}");
            let _ = shell.update(close);
        }
    }

    #[test]
    fn the_wheel_scrolls_a_long_list_of_tabs() {
        let mut shell = shell_with_ten_files();
        for _ in 0..10 {
            let _ = shell.update(Message::NewTab);
        }
        let hidden = shell.tab_split().overflow[0];
        let _ = shell.update(Message::ToggleTabsMenu);
        // Choose what is at the place of the first entry after the `events`.
        let chosen_after = |events: Vec<iced::Event>| {
            let mut ui = simulator(shell.view());
            let name = format!("file-{hidden}.txt");
            let entry = ui.find(name.as_str()).expect("the entry").bounds();
            move_to(&mut ui, entry.center());
            let _ = ui.simulate(events);
            click_at(&mut ui, entry.center());
            match sent(ui)[..] {
                [Message::TabSelected(tab)] => tab,
                ref other => panic!("{other:?}"),
            }
        };
        assert_eq!(chosen_after(vec![]), hidden);
        assert!(chosen_after(vec![wheel(-3.0)]) > hidden);
    }

    /// The entries are above the layer that closes the menu, also when the menu opens in
    /// the very corner of the text.
    #[test]
    fn a_click_on_an_entry_of_an_open_menu_chooses_it() {
        let mut shell = shell_with_ten_files();
        for pointer in [Point::ORIGIN, Point::new(300.0, 200.0)] {
            let _ = shell.update(Message::EditorCursorMoved(pointer));
            let _ = shell.update(Message::ContextMenuOpened);
            let mut ui = simulator(shell.view());
            // `find` says where the entry was before the menu was moved to the pointer.
            let entry = ui.find("Select All").expect("the entry").bounds();
            click_at(&mut ui, entry.center() + (pointer - Point::ORIGIN));
            let messages = sent(ui);
            assert!(
                matches!(messages[..], [Message::ContextSelectAll]),
                "{pointer:?}: {messages:?}"
            );
            let _ = shell.update(Message::ContextSelectAll);
        }

        let hidden = shell.tab_split().overflow[1];
        let _ = shell.update(Message::ToggleTabsMenu);
        let name = format!("file-{hidden}.txt");
        let entry = simulator(shell.view()).find(name.as_str());
        let entry = entry.expect("the entry").bounds();
        let after_a_click_at = |place| {
            let mut ui = simulator(shell.view());
            click_at(&mut ui, place);
            sent(ui)
        };
        let messages = after_a_click_at(entry.center());
        assert!(
            matches!(messages[..], [Message::TabSelected(tab)] if tab == hidden),
            "{messages:?}"
        );
        // The `×` is at the right end of the list, which is 260 px wide and ends 8 px
        // before the window does.
        let messages = after_a_click_at(Point::new(1024.0 - 8.0 - 20.0, entry.center_y()));
        assert!(
            matches!(messages[..], [Message::TabClosed(tab)] if tab == shell.core.docs[hidden].id),
            "{messages:?}"
        );
    }

    /// It begins at the pointer. If there is not enough room, it ends there, and if there is
    /// not enough on that side either, it begins at the edge of the window (#230).
    #[test]
    fn the_right_click_menu_is_not_cut_off_at_the_edge_of_the_window() {
        use iced::Size;

        fn window(shell: &Shell, width: f32) -> Simulator<'_, Message> {
            let size = Size::new(width, 768.0);
            Simulator::with_size(iced::Settings::default(), size, shell.view())
        }

        let (mut shell, _) = Shell::new();
        // The width of the window, the pointer in it, and where a menu of this size begins.
        type Begins = fn(Size) -> (f32, f32);
        let cases: [(f32, (f32, f32), Begins); 5] = [
            (1024.0, (400.0, 300.0), |_| (400.0, 300.0)),
            (1024.0, (1000.0, 300.0), |menu| (1000.0 - menu.width, 300.0)),
            (1024.0, (400.0, 700.0), |menu| (400.0, 700.0 - menu.height)),
            (1024.0, (1000.0, 700.0), |menu| {
                (1000.0 - menu.width, 700.0 - menu.height)
            }),
            (300.0, (150.0, 600.0), |_| (0.0, 600.0)),
        ];
        for (width, pointer, begins) in cases {
            let _ = shell.update(Message::WindowResized(width));
            let text = window(&shell, width)
                .find(iced_test::selector::id(keyboard::TEXT))
                .expect("the text")
                .bounds();
            let in_the_text = Point::new(pointer.0 - text.x, pointer.1 - text.y);
            let _ = shell.update(Message::EditorCursorMoved(in_the_text));
            let _ = shell.update(Message::ContextMenuOpened);

            // `find` says where the entries were before the menu was moved, in the corner of
            // the text. The menu goes on below the last one as far as above the first one.
            let [first, last] = ["Cut", "Select All"].map(|entry| {
                let mut ui = window(&shell, width);
                ui.find(entry).expect(entry).bounds()
            });
            let margin = first.y - text.y;
            let menu = Size::new(160.0, last.y + last.height + margin - text.y);
            let (x, y) = begins(menu);
            let end = Point::new(x, y) + Vector::new(menu.width, menu.height);
            // The entries end 4 px from the edge of the menu.
            let corner = Vector::new(5.0, 5.0);
            let messages = [Point::new(x, y) + corner, end - corner].map(|place| {
                let mut ui = window(&shell, width);
                click_at(&mut ui, place);
                sent(ui)
            });
            assert!(
                matches!(
                    [&messages[0][..], &messages[1][..]],
                    [[Message::ContextCut], [Message::ContextSelectAll]]
                ),
                "the pointer at {pointer:?} in a window {width} wide: {messages:?}"
            );
            let _ = shell.update(Message::MenusDismissed);
        }
    }

    /// The menu is never higher than the text area (#230).
    #[test]
    fn the_right_click_menu_scrolls_in_a_low_window() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ContextMenuOpened);
        // Room for about two of the four entries.
        let low = iced::Size::new(1024.0, 300.0);
        let mut ui = Simulator::with_size(iced::Settings::default(), low, shell.view());
        let first = ui.find("Cut").expect("Cut").bounds().center();
        move_to(&mut ui, first);
        let _ = ui.simulate([wheel(-9.0)]);
        click_at(&mut ui, first + Vector::new(0.0, 40.0));
        let messages = sent(ui);
        assert!(
            matches!(messages[..], [Message::ContextSelectAll]),
            "{messages:?}"
        );
    }

    /// Otherwise the menu would take the first click on an answer, lie on top of a file that
    /// was dropped, or be out of sight in a smaller window and still take a click.
    #[test]
    fn a_question_an_error_a_drag_or_a_resize_closes_an_open_menu() {
        let read = |result| file_read("/tmp/other.txt", result);
        let back = tempfile::NamedTempFile::new().expect("a file that is there again");
        for open in [Message::ContextMenuOpened, Message::ToggleTabsMenu] {
            let mut shell = shell_with_ten_files();
            let unsaved = shell.tab_split().overflow[0];
            let _ = shell.update(Message::TabSelected(unsaved));
            let _ = shell.update(Message::Edit(text_editor::Action::Edit(
                text_editor::Edit::Insert('x'),
            )));
            let _ = shell.update(file_read(back.path(), read_as(b"text")));
            let changed = DiskMeta {
                modified: None,
                len: 9,
                hash: 9,
            };
            // `Keep in editor` for a file that is gone. When it is back, that is announced.
            let _ = shell.update(checked(&shell, None));
            let _ = shell.update(keep(&shell));
            for (what, message) in [
                ("closing a tab", close_tab(&shell, unsaved)),
                ("quitting", Message::QuitRequested),
                ("another program", checked(&shell, Some(changed))),
                ("overwriting", Message::Save),
                (
                    "a large file",
                    read(read_as("x\n".repeat(LARGE_FILE_LINES))),
                ),
                ("an error", read(Err("it is gone".into()))),
                ("a file dragged over the window", Message::FilesHovered),
                ("a new size of the window", Message::WindowResized(640.0)),
            ] {
                let _ = shell.update(open.clone());
                let _ = shell.update(message);
                assert!(
                    shell.context_menu.is_none() && !shell.tabs_menu_open,
                    "{open:?}, then {what}"
                );
            }
        }
    }

    /// So that several tabs can be closed one after the other. When the last one is gone, no
    /// list is left that could take a click.
    #[test]
    fn closing_a_saved_tab_in_the_list_leaves_the_list_open() {
        let mut shell = shell_with_ten_files();
        let _ = shell.update(Message::ToggleTabsMenu);
        while let Some(&hidden) = shell.tab_split().overflow.first() {
            assert!(shell.tabs_menu_open);
            let _ = shell.update(close_tab(&shell, hidden));
        }

        let mut ui = simulator(shell.view());
        let _ = ui.click("New").expect("New");
        let messages = sent(ui);
        assert!(matches!(messages[..], [Message::NewTab]), "{messages:?}");
    }

    /// iced forgets the state of a widget that gets another place in the tree of widgets.
    #[test]
    fn a_field_keeps_the_keyboard_when_a_menu_opens_and_closes() {
        use iced::advanced::widget::operation::{Operation, Outcome, black_box, focusable};

        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let mut renderer = iced::Renderer::new(iced::Font::MONOSPACE, iced::Pixels(16.0));
        let mut cache = Cache::default();
        let mut operate = |shell: &Shell, operation: &mut dyn Operation| {
            let mut ui = UserInterface::build(
                shell.view(),
                iced::Size::new(1024.0, 768.0),
                std::mem::take(&mut cache),
                &mut renderer,
            );
            ui.operate(&renderer, operation);
            cache = ui.into_cache();
        };

        operate(&shell, &mut focusable::focus(FindField::Find.id()));
        for message in [Message::ContextMenuOpened, Message::MenusDismissed] {
            let _ = shell.update(message.clone());
            let mut look = focusable::is_focused(FindField::Find.id());
            operate(&shell, &mut black_box(&mut look));
            assert!(matches!(look.finish(), Outcome::Some(true)), "{message:?}");
        }
    }

    #[test]
    fn typing_in_the_editor_marks_the_document_dirty() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.active_doc().dirty(), "starts clean");

        let mut ui = simulator(shell.view());
        let _ = ui.typewrite("hello");
        send(ui.into_messages(), &mut shell);

        assert!(
            shell.core.active_doc().dirty(),
            "typing into the editor marks the document dirty"
        );
    }

    #[test]
    fn a_text_operation_after_a_double_or_triple_click_changes_what_is_selected() {
        // Real clicks (#220). Below the text, a click goes to the end of the last line.
        for (clicks, want) in [(2, "first\nhello AGAIN"), (3, "first\nHELLO AGAIN")] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(file_read("/tmp/hello.txt", read_as(b"first\nhello again")));
            let mut ui = simulator(shell.view());
            ui.point_at(Point::new(400.0, 400.0)); // in the editor, as above
            for _ in 0..clicks {
                let _ = ui.simulate(simulator::click());
            }
            send(ui.into_messages(), &mut shell);
            let _ = shell.update(Message::SelectTextOp("UPPERCASE".into()));
            assert_eq!(shell.core.active_doc().content(), want, "{clicks} clicks");
        }
    }

    #[test]
    fn typing_a_paragraph_separator_then_hebrew_lays_out() {
        // The same as #149, but typed through the real key handler: U+2029 is not a
        // control character for the editor's filter, so it can be typed. With a
        // right-to-left letter after it, cosmic-text used to panic at the next layout.
        let (mut shell, _) = Shell::new();
        let mut ui = simulator(shell.view());
        let _ = ui.typewrite("abc\u{2029}\u{5e9}");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.core.active_doc().content(), "abc\u{2029}\u{5e9}");
        assert_eq!(shell.active_editor().text(), "abc\u{2029}\u{5e9}");
        let _ui = simulator(shell.view()); // lays out the typed line
    }

    // ---- Opening large files, with real clicks (#102) ----
    // These use the bar as a user would: a file that is really too large makes it
    // appear, and a real click on one of its buttons answers. If the bar does not
    // appear any more, `find` and `click` fail. If a button sends no message any more,
    // the check after it fails.

    #[test]
    fn large_file_bar_cancel_button_loads_nothing() {
        // A file with exactly as many lines as the limit (50,000) makes the bar appear.
        // The user cancels, so the text is never shaped and the test stays fast,
        // although the limit and the Cancel button are the real ones.
        let (mut shell, _) = Shell::new();
        let big = "x\n".repeat(LARGE_FILE_LINES);
        let _ = shell.update(file_read("/tmp/huge.log", read_as(big)));
        assert!(
            !shell.asks_to_load().is_empty(),
            "the big file armed the bar"
        );

        let mut ui = after_the_pause(simulator(shell.view()));
        // Both buttons have to be there.
        assert!(
            ui.find("Open anyway").is_ok(),
            "the confirm bar offers an Open anyway button"
        );
        ui.click("Cancel").expect("the large-file Cancel button");
        send(ui.into_messages(), &mut shell);

        assert!(shell.asks_to_load().is_empty(), "Cancel dismissed the bar");
        assert_eq!(shell.core.docs.len(), 1, "nothing was opened");
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "the editor stays empty after cancelling"
        );
    }

    #[test]
    fn large_file_bar_open_anyway_button_loads_the_file() {
        // A single huge line is over a limit too, the one for its length. Unlike 50,000
        // lines, it is shaped quickly. So a real click on Open anyway can load the file
        // here, which would take many seconds with 50,000 lines in a debug build.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("oneline.txt");
        let long = "a".repeat(LARGE_FILE_LINE_BYTES);
        std::fs::write(&path, &long).expect("write the file");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as(long)));
        assert!(
            !shell.asks_to_load().is_empty(),
            "the long line armed the bar"
        );

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Open anyway")
            .expect("the large-file Open anyway button");
        send(ui.into_messages(), &mut shell);

        assert!(
            shell.asks_to_load().is_empty(),
            "Open anyway dismissed the bar"
        );
        assert_eq!(
            shell.active_editor().text().trim_end().len(),
            LARGE_FILE_LINE_BYTES,
            "Open anyway loaded the whole line into the editor"
        );
    }

    #[test]
    fn large_file_bar_shows_the_file_its_buttons_answer_for() {
        // The buttons answer for the first file that waits. So the bar has to name that
        // one, and say how many others there are (#148).
        let (mut shell, _) = Shell::new();
        for (path, big) in [
            ("/tmp/huge.log", "x\n".repeat(LARGE_FILE_LINES)),
            ("/tmp/oneline.txt", "a".repeat(LARGE_FILE_LINE_BYTES)),
        ] {
            let _ = shell.update(file_read(path, read_as(big)));
        }
        let front = load_prompt(shell.asks_to_load()[0], false, 1);
        let back = load_prompt(shell.asks_to_load()[1], false, 1);
        let mut ui = simulator(shell.view());
        assert!(
            ui.find(front.as_str()).is_ok(),
            "the bar names the front file"
        );
        assert!(ui.find(back.as_str()).is_err(), "not the one behind it");
    }

    #[test]
    fn large_file_bar_offers_the_next_queued_file_after_cancel() {
        // Two large files at once (#148). After a click on Cancel for the first, the
        // bar has to come back for the second, and its Open anyway has to load that
        // one.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("oneline.txt");
        let long = "a".repeat(LARGE_FILE_LINE_BYTES);
        std::fs::write(&path, &long).expect("write the file");
        let (mut shell, _) = Shell::new();
        for (path, big) in [
            (Path::new("/tmp/huge.log"), "x\n".repeat(LARGE_FILE_LINES)),
            (&path, long),
        ] {
            let _ = shell.update(file_read(path, read_as(big)));
        }

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the first file's Cancel button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.core.docs.len(), 1, "the first file was not opened");

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Open anyway")
            .expect("the bar is back for the second file");
        send(ui.into_messages(), &mut shell);
        assert!(shell.asks_to_load().is_empty(), "nothing left waiting");
        assert_eq!(shell.core.active_doc().title(), "oneline.txt");
    }

    // ---- "Reopen as…" with unsaved changes (#212) ----

    /// A shell with an unsaved edit in its only tab, after "Reopen as…" has read its file
    /// again and found `text` in it.
    fn shell_asking_to_reopen(path: &str, text: String) -> Shell {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as(b"hello")));
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(
            text_editor::Edit::Insert('x'),
        )));
        let id = shell.core.active_doc().id;
        let strict = core::Decode::Strict(core::FileEncoding::default());
        let _ = shell.update(file_read_again(id, path, strict, read_as(text)));
        shell
    }

    #[test]
    fn the_question_before_reopening_says_what_is_lost_and_its_buttons_answer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "hello").expect("write the file");
        for (answer, text) in [("Cancel", "xhello"), ("Load anyway", "hello")] {
            let mut shell = shell_asking_to_reopen(path.to_str().unwrap(), "hello".to_string());
            let mut ui = after_the_pause(simulator(shell.view()));
            let prompt = "\u{201c}note.txt\u{201d} has unsaved changes. Loading it again will \
                          lose them.";
            let question = ui.find(prompt).expect("the question").bounds();
            let button = ui.click(answer).expect("the button").bounds();
            assert_eq!(button.y, question.y, "it is beside the text");
            send(ui.into_messages(), &mut shell);
            assert_eq!(shell.core.active_doc().content(), text, "{answer}");
            assert_eq!(shell.active_editor().text(), text, "{answer}");
            let mut ui = simulator(shell.view());
            assert!(ui.find("Load anyway").is_err(), "the question is gone");
        }
    }

    #[test]
    fn a_double_click_in_the_list_of_reopen_as_does_not_answer_the_question() {
        // The first click picks an encoding, and the question can be there before the
        // second. In a window this low, the list reaches as high up as the answers. They
        // are not under it, because they are not at the right edge. In a window that is only
        // just wide enough for the question they are, and only the pause helps (#305).
        let click_at = |ui: &mut iced_test::Simulator<'_, Message>, at: Point| {
            ui.point_at(at);
            // A list picks what the pointer last moved over.
            let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })]);
            let _ = ui.simulate(simulator::click());
        };
        for text in ["hello".to_string(), "a".repeat(LARGE_FILE_LINE_BYTES)] {
            let shell = shell_asking_to_reopen("/tmp/note.txt", text);
            let window = || {
                let size = iced::Size::new(1024.0, 420.0);
                iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view())
            };
            let mut ui = window();
            let answers = ui.find("Load anyway").expect("the button").bounds();
            for x in (880..1010).step_by(20) {
                let entry = Point::new(x as f32, answers.center_y());
                let mut ui = window();
                click_at(&mut ui, Point::new(940.0, 402.0)); // opens the list
                click_at(&mut ui, entry);
                assert!(
                    ui.into_messages()
                        .any(|m| matches!(m, Message::ReopenAs(_))),
                    "there is an entry at {entry:?}"
                );
                let mut ui = after_the_pause(window());
                click_at(&mut ui, entry);
                for message in ui.into_messages() {
                    assert!(
                        !matches!(
                            message,
                            Message::LoadConfirmed(_) | Message::LoadCancelled(_)
                        ),
                        "the second click at {entry:?} answers: {message:?}"
                    );
                }
            }
        }
    }

    // ---- External-change watch (#51) ----

    /// A shell with a tab whose file, the one at `path`, has changed on disk, so that
    /// `view` shows the disk-changed bar with real buttons.
    fn shell_with_disk_change(path: &str) -> (Shell, TabId) {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as(b"hello")));
        let changed = DiskMeta {
            modified: None,
            len: 9,
            hash: 9,
        };
        let _ = shell.update(checked(&shell, Some(changed)));
        let id = shell.core.active_doc().id;
        (shell, id)
    }

    #[test]
    fn disk_changed_bar_keep_mine_button_dismisses_it() {
        // Regression (#329): the bar came back with the next line in a log.
        let (mut shell, _) = shell_with_disk_change("/tmp/note.log");
        let mut ui = after_the_pause(simulator(shell.view()));
        // The bar has to be there, with both choices.
        assert!(
            ui.find("Reload").is_ok(),
            "the disk-changed bar offers Reload"
        );
        ui.click("Keep mine").expect("the Keep mine button");
        send(ui.into_messages(), &mut shell);
        for len in [9, 10, 11] {
            let grown = DiskMeta {
                modified: None,
                len,
                hash: len,
            };
            let _ = shell.update(checked(&shell, Some(grown)));
            assert!(simulator(shell.view()).find("Reload").is_err());
        }

        let _ = shell.update(Message::Save);
        assert!(shell.asks_to_overwrite().is_some(), "the save asks");
    }

    #[test]
    fn deleted_file_bar_keep_in_editor_button_dismisses_it() {
        // Regression (#278): the bar came back with the next change in the folder.
        // The file must really not be there, so it is one in an empty folder.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(dir.path().join("a.txt"), read_as(b"hello")));
        let _ = shell.update(checked(&shell, None));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Keep in editor")
            .expect("the Keep in editor button");
        send(ui.into_messages(), &mut shell);
        let _ = shell.update(checked(&shell, None));
        assert!(simulator(shell.view()).find("Keep in editor").is_err());

        let _ = shell.update(Message::Save);
        assert!(shell.asks_to_overwrite().is_none(), "the save asks nothing");
    }

    #[test]
    fn disk_changed_bar_buttons_answer_for_the_file_that_the_bar_names() {
        // Every button of the three bars, in each of two tabs (#393, #447).
        let answers_to = |shell: &Shell, buttons: Vec<(&str, Message)>| {
            for (label, answer) in buttons {
                let mut ui = after_the_pause(simulator(shell.view()));
                ui.click(label).expect(label);
                let messages: Vec<Message> = ui.into_messages().collect();
                assert_eq!(format!("{messages:?}"), format!("{:?}", [answer]));
            }
        };
        let (mut shell, _) = Shell::new();
        for path in ["/tmp/first.txt", "/tmp/second.txt"] {
            let _ = shell.update(file_read(path, read_as(b"hello")));
        }
        for tab in [0, 1] {
            let _ = shell.update(Message::TabSelected(tab));
            let id = shell.core.docs[tab].id;
            let reload = || Message::ReloadChangedFile(id);
            let save_as = ("Save As\u{2026}", Message::SaveTabAs(id));

            let changed = DiskMeta {
                modified: None,
                len: 9,
                hash: 9,
            };
            let _ = shell.update(checked(&shell, Some(changed)));
            answers_to(
                &shell,
                vec![("Reload", reload()), ("Keep mine", keep(&shell))],
            );

            let typed = text_editor::Edit::Insert('!');
            let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
            answers_to(
                &shell,
                vec![
                    ("Reload", reload()),
                    ("Keep mine", keep(&shell)),
                    save_as.clone(),
                ],
            );

            let _ = shell.update(checked(&shell, None));
            answers_to(&shell, vec![save_as, ("Keep in editor", keep(&shell))]);
        }
    }

    /// [`shell_with_disk_change`] after Reload was chosen and the file turned out to be
    /// large (#236). Only a test that says yes needs a real file at `path`.
    fn shell_asking_to_reload(path: &str) -> Shell {
        let (mut shell, id) = shell_with_disk_change(path);
        let _ = shell.update(file_read_again(
            id,
            path,
            core::Decode::Keep(core::FileEncoding::default()),
            read_as("a".repeat(LARGE_FILE_LINE_BYTES)),
        ));
        shell
    }

    #[test]
    fn cancelling_the_reload_of_a_large_file_keeps_the_text_and_the_announcement() {
        let mut shell = shell_asking_to_reload("/tmp/note.txt");
        let mut ui = after_the_pause(simulator(shell.view()));
        assert!(
            ui.find("Reload").is_err(),
            "the question takes the place of the announcement"
        );
        ui.click("Cancel").expect("the large-file Cancel button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text(), "hello");
        assert_eq!(shell.core.active_doc().content(), "hello");
        let mut ui = simulator(shell.view());
        assert!(ui.find("Load anyway").is_err(), "the question is gone");
        assert!(ui.find("Reload").is_ok(), "the announcement is back");
    }

    #[test]
    fn load_anyway_button_reloads_a_large_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "a".repeat(LARGE_FILE_LINE_BYTES)).expect("write the file");
        let mut shell = shell_asking_to_reload(path.to_str().unwrap());
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Load anyway").expect("the Load anyway button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text().len(), LARGE_FILE_LINE_BYTES);
        let mut ui = simulator(shell.view());
        assert!(ui.find("Load anyway").is_err(), "the question is gone");
        assert!(ui.find("Reload").is_err(), "and so is the announcement");
    }

    #[test]
    fn load_anyway_for_a_deleted_file_shows_the_error_and_the_announcement() {
        // The file is deleted while the question waits (#210), and the watch reports it.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_asking_to_reload(path.to_str().unwrap());
        let _ = shell.update(checked(&shell, None));
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Load anyway").expect("the Load anyway button");
        send(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text(), "hello");
        let error = format!("Error: {}", shell.error.as_ref().expect("an error"));
        let mut ui = simulator(shell.view());
        assert!(ui.find("Load anyway").is_err(), "the question is gone");
        assert!(ui.find(error.as_str()).is_ok(), "the error is shown");
        assert!(
            ui.find("Keep in editor").is_ok(),
            "the announcement says that the file was deleted"
        );
    }

    #[test]
    fn the_question_about_another_tab_warns_about_its_edits_and_hides_no_announcement() {
        // The app asks about note.txt, while other.txt is active and has changed too.
        let mut shell = shell_asking_to_reload("/tmp/note.txt");
        let _ = shell.update(file_read("/tmp/other.txt", read_as(b"other")));
        let _ = shell.update(checked(&shell, None));
        let warns = |shell: &Shell| {
            let prompt = load_prompt(shell.asks_to_load()[0], true, 0);
            simulator(shell.view()).find(prompt.as_str()).is_ok()
        };
        assert!(!warns(&shell), "nothing would be lost yet");

        let _ = shell.update(Message::TabSelected(0));
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(
            text_editor::Edit::Insert('x'),
        )));
        let _ = shell.update(Message::TabSelected(1));
        assert!(warns(&shell), "the edit in note.txt would be lost");
        assert!(
            simulator(shell.view()).find("Keep in editor").is_ok(),
            "the announcement for other.txt stays"
        );
    }

    #[test]
    fn disk_changed_bar_reload_button_loads_the_file_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "old").expect("seed file");
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.clone()));
        // Another program changes the file, and the watcher reports that. One byte is
        // not valid UTF-8. The file still has to load, as it would when opened.
        std::fs::write(&path, b"changed \xFF").expect("change the file");
        update_and_finish(&mut shell, watched(&path));
        assert_eq!(shell.active_editor().text(), "old", "nobody has asked yet");

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Reload").expect("the Reload button");
        send_and_finish(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text(), "changed ÿ");
        // The next change has to be noticed as well, so the tab remembers this one.
        let doc = shell.core.active_doc();
        assert_eq!(doc.disk_status, DiskStatus::InSync);
        assert_eq!(doc.disk_meta().map(|disk| disk.len), Some(9));
    }

    /// A shell that asks whether to write "ours" over the file at `path`, in which
    /// another program has put "theirs".
    fn shell_with_overwrite_question(path: &Path) -> Shell {
        std::fs::write(path, "ours").expect("seed file");
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.to_path_buf()));
        std::fs::write(path, "theirs").expect("change the file");
        let theirs = watch::fingerprint(path, b"theirs");
        let _ = shell.update(checked(&shell, Some(theirs)));
        update_and_finish(&mut shell, Message::Save);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "theirs");
        shell
    }

    #[test]
    fn overwrite_bar_cancel_button_abandons_the_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_overwrite_question(&path);
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the overwrite Cancel button");
        send_and_finish(ui.into_messages(), &mut shell);
        assert!(shell.asks_to_overwrite().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs");
    }

    #[test]
    fn overwrite_bar_save_as_button_is_about_the_file_it_names() {
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        shell.ask(
            Question::Overwrite(PendingOverwrite {
                id,
                title: "note.txt".into(),
                path: None,
                look: None,
            }),
            false,
        );

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Save As\u{2026}").expect("the Save As… button");
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            matches!(
                messages[..],
                [Message::OverwriteChoiceMade {
                    id: named,
                    choice: OverwriteChoice::SaveAs,
                }] if named == id
            ),
            "not the message for the active tab, got {messages:?}"
        );
    }

    #[test]
    fn overwrite_bar_overwrite_button_writes_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_overwrite_question(&path);
        // The question stays about its file when another tab is active.
        let other = dir.path().join("other.txt");
        std::fs::write(&other, "other").expect("seed file");
        update_and_finish(&mut shell, Message::FileDropped(other));
        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Overwrite").expect("the Overwrite button");
        send_and_finish(ui.into_messages(), &mut shell);
        assert!(shell.asks_to_overwrite().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ours");
    }

    // ---- Buttons, messages and window sizes (#442) ----

    /// A shell with an unsaved edit in the file at `path`, which holds `hello`.
    fn shell_with_an_unsaved_file(path: &Path) -> Shell {
        std::fs::write(path, "hello").expect("seed file");
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.to_path_buf()));
        let typed = text_editor::Edit::Insert('x');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
        shell
    }

    #[test]
    fn save_in_the_question_about_closing_writes_the_file_and_closes_the_tab() {
        use iced_test::selector::Candidate;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(close_tab(&shell, 0));

        let mut ui = after_the_pause(simulator(shell.view()));
        // The toolbar has a `Save` too. It comes first, so the last one is in the question.
        let mut save = Point::ORIGIN;
        let _ = ui.find(|found: Candidate<'_>| {
            if let Candidate::Text {
                content, bounds, ..
            } = found
                && content == "Save"
            {
                save = bounds.center();
            }
            None::<()>
        });
        click_at(&mut ui, save);
        send_and_finish(sent(ui), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xhello");
        assert_eq!(
            shell.core.active_doc().title(),
            "Untitled",
            "the tab closed"
        );
    }

    #[test]
    fn cancel_in_the_question_about_closing_keeps_the_tab_and_its_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(close_tab(&shell, 0));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the Cancel button");
        send_and_finish(ui.into_messages(), &mut shell);

        assert!(shell.asks_to_close().is_none(), "the question is gone");
        assert_eq!(shell.core.active_doc().content(), "xhello");
        assert!(shell.core.active_doc().dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }

    #[test]
    fn save_all_in_the_question_about_quitting_writes_the_file_and_quits() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(Message::QuitRequested);

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Save all").expect("the Save all button");
        let ended = send_and_finish(ui.into_messages(), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xhello");
        assert!(ended, "the app quit");
    }

    #[test]
    fn cancel_in_the_question_about_quitting_keeps_the_app_and_the_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        let _ = shell.update(Message::QuitRequested);

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Cancel").expect("the Cancel button");
        let ended = send_and_finish(ui.into_messages(), &mut shell);

        assert!(!ended, "the app goes on");
        assert!(shell.asks_to_quit().is_none(), "the question is gone");
        assert_eq!(shell.core.active_doc().content(), "xhello");
        assert!(shell.core.active_doc().dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }

    #[test]
    fn save_in_the_toolbar_writes_the_file_and_leaves_the_caret() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);

        let mut ui = simulator(shell.view());
        ui.click("Save").expect("the Save toolbar button");
        send_and_finish(ui.into_messages(), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xhello");
        assert_eq!(shell.status().column, 2, "the caret is still behind the x");
    }

    #[test]
    fn a_save_that_the_encoding_refuses_says_so_in_the_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        // Windows-1252 has no way to write a Cyrillic letter.
        let typed = text_editor::Edit::Insert('\u{44b}');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
        let _ = shell.update(Message::SetEncoding("Windows-1252".to_string()));
        update_and_finish(&mut shell, Message::Save);

        let error = format!("Error: {}", shell.error.as_ref().expect("an error"));
        assert!(simulator(shell.view()).find(error.as_str()).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }

    #[test]
    fn the_tabs_follow_the_size_of_the_window_and_more_lists_the_others() {
        let mut shell = shell_with_ten_files();
        let shows = |shell: &Shell, label: &str| {
            let size = iced::Size::new(shell.window_width, 768.0);
            let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
            ui.find(label).is_ok()
        };
        assert!(!shows(&shell, "file-7.txt"), "at first there is no room");
        let _ = shell.update(Message::WindowResized(4000.0));
        assert!(shows(&shell, "file-7.txt"), "a wide window has every tab");

        let _ = shell.update(Message::WindowResized(600.0));
        assert!(!shows(&shell, "file-2.txt"), "a narrow one does not");

        let more = format!("\u{25be} {} more", shell.tab_split().overflow.len());
        let size = iced::Size::new(600.0, 768.0);
        let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
        ui.click(more.as_str()).expect("the button");
        send(ui.into_messages(), &mut shell);
        assert!(shows(&shell, "file-2.txt"), "the menu lists it");
    }

    #[test]
    fn the_status_bar_is_right_immediately_after_the_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.rs");
        std::fs::write(&path, "fn a() {}\n// b\n").expect("write the file");
        let (shell, _) = Shell::boot_with(core::Preferences::default(), vec![path]);
        let mut ui = simulator(shell.view());
        assert!(ui.find("3 lines").is_ok(), "the lines of the file");
        assert!(ui.find("Rust").is_ok(), "and its language");
    }

    /// The zoom buttons start inside the outline around them, and the ones at its ends
    /// follow its round corners. Otherwise they cover it (#253).
    #[test]
    fn the_zoom_buttons_leave_their_outline_visible() {
        use iced::widget::button::Status;
        use iced_test::selector::Candidate;

        let t = theme::LIGHT;
        let outline = theme::segment_group(t)(&iced::Theme::Light).border;

        // Goes through all widgets and keeps the boxes: the outline is the first one, and
        // the row of buttons in it the second.
        let mut boxes = Vec::new();
        let (shell, _) = Shell::new();
        let _ = simulator(shell.zoom_group(shell.ui_font(), t)).find(|found: Candidate<'_>| {
            if let Candidate::Container { bounds, .. } = found {
                boxes.push(bounds);
            }
            None::<()>
        });
        let inset = boxes[1].position() - boxes[0].position();
        assert_eq!(inset, iced::Vector::new(outline.width, outline.width));

        let corners = border::left(theme::SEGMENT_CORNER);
        let button = theme::segment(t, corners)(&iced::Theme::Light, Status::Active);
        let inside = border::left(outline.radius.top_left - outline.width);
        assert_eq!(button.border.radius, inside);
    }

    #[test]
    fn a_narrow_window_shows_every_answer_of_the_overwrite_question() {
        // The answers used to be squeezed or pushed over the edge (#214).
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        shell.ask(
            Question::Overwrite(PendingOverwrite {
                id,
                title: "a file with quite a long name, as they often are.txt".into(),
                path: None,
                look: None,
            }),
            false,
        );
        let bounds = |width: f32, answer: &str| {
            let size = iced::Size::new(width, 700.0);
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
            ui.find(answer).expect("the answer").bounds()
        };
        for answer in ["Overwrite", "Save As\u{2026}", "Cancel"] {
            let natural = bounds(4000.0, answer).width;
            let narrow = bounds(600.0, answer);
            assert!(
                (narrow.width - natural).abs() < 0.5 && narrow.x + narrow.width < 600.0,
                "{answer} needs {natural} px and is at {narrow:?}"
            );
        }
    }

    #[test]
    fn a_long_error_leaves_room_for_its_close_button() {
        // The text used to take the place of the `×` (#214).
        let (mut shell, _) = Shell::new();
        // Short words fill each line nearly to its end.
        let error = "a ".repeat(200);
        shell.error = Some(error.clone());
        let size = iced::Size::new(600.0, 700.0);
        let ui = iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
        let mut ui = after_the_pause(ui);
        let shown = format!("Error: {error}");
        let text = ui.find(shown.as_str()).expect("the error").bounds();
        // The middle of the `×`: 12 px of padding, and half of the button.
        ui.point_at(iced::Point::new(600.0 - 12.0 - 15.0, text.center_y()));
        let _ = ui.simulate(iced_test::simulator::click());
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            matches!(messages[..], [Message::DismissError]),
            "a click on the `×` closes the error, got {messages:?}"
        );
    }

    #[test]
    fn the_controls_bar_wraps_a_picker_instead_of_squeezing_it_off_the_edge() {
        // The controls bar used to wrap by estimated widths, which were too small
        // (ADR-0056). In windows 542 to 626 px and 858 to 1038 px wide, its last unit
        // was squeezed: at the default 1024 px, the Language unit got 391 of its 406 px
        // (#169). In every window that has room for the widest unit, each unit has to
        // be as wide as in a wide window, and must not reach into the padding of the
        // bar.
        use iced::{Rectangle, Size};
        use iced_test::selector;

        const BAR_PADDING_X: f32 = 8.0;
        let units_at = |shell: &mut Shell, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                Size::new(width, 768.0),
                shell.view(),
            );
            CONTROLS_UNIT_IDS
                .iter()
                .map(|id| {
                    ui.find(selector::id(*id))
                        .unwrap_or_else(|e| panic!("{id}: {e:?}"))
                        .bounds()
                })
                .collect::<Vec<Rectangle>>()
        };

        let (mut shell, _) = Shell::new();
        let natural = units_at(&mut shell, 4000.0);
        assert!(
            natural.windows(2).all(|pair| pair[0].y == pair[1].y),
            "a wide window holds the whole bar on one row: {natural:?}"
        );
        let widest = natural.iter().map(|unit| unit.width).fold(0.0, f32::max);
        let narrowest_fit = (widest + 2.0 * BAR_PADDING_X).ceil() as u32;
        // In steps of 4 px. The narrowest range of widths in which a unit was squeezed,
        // 612 to 626 px (the UI font unit), is 15 px wide.
        for width in (narrowest_fit..=1400).step_by(4) {
            let width = width as f32;
            let units = units_at(&mut shell, width);
            for ((id, unit), wide) in CONTROLS_UNIT_IDS.iter().zip(&units).zip(&natural) {
                assert!(
                    (unit.width - wide.width).abs() < 0.5,
                    "{id} on a {width} px window: squeezed to {} px of its {} px",
                    unit.width,
                    wide.width
                );
                assert!(
                    unit.x + unit.width <= width - BAR_PADDING_X + 0.5,
                    "{id} on a {width} px window: ends at {} px, past the bar's edge",
                    unit.x + unit.width
                );
            }
        }
    }
}
