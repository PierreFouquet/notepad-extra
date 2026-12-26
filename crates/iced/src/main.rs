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
//! buffer is only rebuilt when the core loads another text into the document (open,
//! reload, reopen): see [`Shell::sync_editor_cache`]. Undo, redo, replace and the text
//! operations change the buffer in place: see [`Shell::apply_edit_to_buffer`] (#137,
//! ADR-0026).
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
    Column, Row, Space, button, column, container, mouse_area, pick_list, row, scrollable, stack,
    text, text_input,
};
use iced::{Element, Fill, Length, Point, Subscription, Task};
use notepad_core as core;
use notepad_core::{DiskMeta, DiskStatus, Effect, FindOption, TabId};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::ErrorKind;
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

// The app's own look (#70, ADR-0053): the colours, and the styles of the buttons,
// panels, inputs and dropdowns that `view` draws.
mod theme;

// A leftover Wayland display that would keep the app from starting on X11 (#192).
#[cfg(target_os = "linux")]
mod display;

// A failed start or a crash, shown to the user in a native dialog (#187).
mod failure;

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
    // Each file named on the command line opens in its own tab (#92). The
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
///
/// A drag reports that files are over the window, that they left it again, or that they
/// were dropped. Hovering and dropping are reported **once per file**, so several files
/// send several messages.
///
/// A [`Message::QuitRequested`] does not close the window yet, because
/// [`window_settings`] sets `exit_on_close_request` to `false`. The core first looks
/// for unsaved changes. `_status` and `_id` do not matter: no widget takes a drag, and
/// there is only one window.
fn on_window_event(
    event: iced::Event,
    _status: iced::event::Status,
    _id: iced::window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Window(iced::window::Event::FileHovered(_)) => Some(Message::FilesHovered),
        iced::Event::Window(iced::window::Event::FilesHoveredLeft) => {
            Some(Message::FilesHoveredLeft)
        }
        iced::Event::Window(iced::window::Event::FileDropped(path)) => {
            Some(Message::FileDropped(path))
        }
        iced::Event::Window(iced::window::Event::CloseRequested) => Some(Message::QuitRequested),
        // The tab strip needs the width to know which tabs fit (#70).
        iced::Event::Window(iced::window::Event::Resized(size)) => {
            Some(Message::WindowResized(size.width))
        }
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
/// the focus.
///
/// * **F3 / Shift+F3**: find the next / previous match.
/// * **Escape**: close the About panel or the find bar. [`Shell::dispatch`] looks which
///   is open.
/// * Ctrl or Cmd with another key: see [`command_shortcut`].
///
/// Shortcuts are carried out from here only (ADR-0160). This cannot keep the editor,
/// when it has the focus, from also typing the character: Ctrl+= would type "=".
/// [`editor_key_binding`] prevents that.
fn on_key(key: iced::keyboard::Key, modifiers: iced::keyboard::Modifiers) -> Option<Message> {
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
    command_shortcut(&key, modifiers)
}

/// The shortcuts made of Ctrl or Cmd and a character (#39). [`on_key`] carries them
/// out. [`editor_key_binding`] looks at the same table to keep the editor from typing
/// the character.
///
/// * **Ctrl/Cmd+N / O / S**: new, open, save. **Shift** with `S` is save as.
/// * **Ctrl/Cmd+Z / Ctrl/Cmd+Shift+Z / Ctrl/Cmd+Y**: undo, redo, redo.
/// * **Ctrl/Cmd+F / H / G**: open the find bar with the caret in the find, replace or
///   go-to-line field (#128, ADR-0164).
/// * **Ctrl/Cmd+ = / + / - / _ / 0**: zoom in, in, out, out, back to normal.
/// * **Ctrl/Cmd+Q**: quit, but ask about unsaved changes first (#69).
///
/// [`iced::keyboard::Modifiers::command`] is Cmd (⌘) on macOS and Ctrl elsewhere, so
/// one table is enough. `key` is the key as it is without Shift, not iced's
/// `modified_key`. Everything else gives `None`: ordinary typing, and the editor's own
/// Ctrl+C/V/X/A.
fn command_shortcut(
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    use iced::keyboard::Key;

    if !modifiers.command() {
        return None;
    }
    let Key::Character(c) = key.as_ref() else {
        return None;
    };
    match c.to_ascii_lowercase().as_str() {
        "n" => Some(Message::NewTab),
        "o" => Some(Message::Open),
        "s" => Some(if modifiers.shift() {
            Message::SaveAs
        } else {
            Message::Save
        }),
        "z" => Some(if modifiers.shift() {
            Message::Redo
        } else {
            Message::Undo
        }),
        "y" => Some(Message::Redo),
        "f" => Some(Message::OpenFind(FindField::Find)),
        "h" => Some(Message::OpenFind(FindField::Replace)),
        "g" => Some(Message::OpenFind(FindField::GoTo)),
        "=" | "+" => Some(Message::ZoomIn),
        "-" | "_" => Some(Message::ZoomOut),
        "0" => Some(Message::ZoomReset),
        // Quit, after asking about unsaved changes (#69). macOS needs this one: its ⌘Q
        // can end the app without a `CloseRequested` event for the window. On Linux and
        // Windows it does the same as ✕.
        "q" => Some(Message::QuitRequested),
        _ => None,
    }
}

/// What a key press does in the editor (#39). We only change one thing: the editor must
/// not type the character of a shortcut, because [`on_key`] already sends that
/// shortcut's message (ADR-0160). For such a key ([`command_shortcut`]) this returns an
/// empty `Binding::Sequence`, so the widget takes the key and does nothing with it. All
/// other keys do what they always do in the widget: typing, moving, copy and paste
/// ([`text_editor::Binding::from_key_press`]).
fn editor_key_binding(key_press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    if matches!(key_press.status, text_editor::Status::Focused { .. })
        && command_shortcut(&key_press.key, key_press.modifiers).is_some()
    {
        // Take the key and do nothing. `on_key` sends the message.
        return Some(text_editor::Binding::Sequence(Vec::new()));
    }
    text_editor::Binding::from_key_press(key_press)
}

/// Turn an event into a message, if the shell has one for it. Key presses go to
/// [`on_key`] (#39), the mouse wheel becomes [`Message::ScrollNudge`], and the rest
/// goes to [`on_window_event`] (#42, #69, #70). This is a function and not a closure
/// because `iced::event::listen_with` only takes a plain function.
fn on_event(
    event: iced::Event,
    status: iced::event::Status,
    id: iced::window::Id,
) -> Option<Message> {
    match &event {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            on_key(key.clone(), *modifiers)
        }
        // An open dropdown sends no message when it is scrolled, so `update` would not
        // run and old rows would stay on screen (ADR-0072). Turn every wheel scroll
        // into a message.
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled { .. }) => Some(Message::ScrollNudge),
        _ => on_window_event(event, status, id),
    }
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
                    let report = Message::DiskEvent(looks.unwrap_or_default());
                    if output.send(report).await.is_err() {
                        return; // the app is gone
                    }
                }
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
    TabClosed(usize),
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
    /// A file that should be opened has been read. The result is the raw bytes, and the
    /// encoding is detected from them ([`core::encoding::decode_owned`], #50). It takes
    /// the bytes by value, so a UTF-8 file is not copied (#126). An error only means
    /// that the file could not be read: it is missing, it is a folder, or access is
    /// denied. A file that is binary or not UTF-8 is no error, it opens as well as it
    /// can (ADR-0034).
    FileRead {
        path: PathBuf,
        result: Result<Vec<u8>, String>,
    },
    /// The user chose to open a large file anyway (#102). It is the first one waiting
    /// in [`Shell::confirm_large_open`], and it loads like any other file. The next one
    /// waiting then gets the bar (#148). The number is the [`PendingLargeOpen::id`] of
    /// the file that the bar showed. So a second click, made while a long load blocks
    /// the app, does not answer for the next file.
    LargeOpenConfirmed(u64),
    /// The user chose not to open a large file (#102): drop the first one waiting and
    /// leave the tabs as they are. The next one waiting then gets the bar (#148). The
    /// number is the id of the file that the bar showed, as above.
    LargeOpenCancelled(u64),
    /// The file of document `id` was read again to *reopen* it in an encoding the user
    /// picked ([`Message::ReopenAs`]). Its bytes have to be valid in that encoding
    /// ([`core::encoding::decode_strict_owned`]). If they are not, the buffer stays as
    /// it is and the error banner says so (ADR-0037). The banner also shows a read
    /// error.
    FileReloaded {
        id: TabId,
        encoding: core::FileEncoding,
        result: Result<Vec<u8>, String>,
    },
    /// The "save as" dialog for document `id` was closed (`None` = cancelled).
    SavePicked {
        id: TabId,
        path: Option<PathBuf>,
    },
    /// A write to disk finished for document `id`.
    Saved {
        id: TabId,
        path: PathBuf,
        /// `Ok` is the fingerprint of the bytes just written (#51). From now on the
        /// file on disk is compared with it. `Err` says why the write failed.
        result: Result<DiskMeta, String>,
    },

    // ---- External-change watch (#51) ----
    /// The watcher ([`watch`]) reports that these open files may have changed on disk, and
    /// how they look. It waits a moment, so that a burst of changes gives one report. When
    /// it starts, it reports all files. A file whose time and size are still those its tab
    /// remembers is left alone. One that has changed is read, and
    /// [`Message::DiskChangeObserved`] has the result.
    DiskEvent(HashMap<PathBuf, watch::Look>),
    /// A changed file has been read and hashed in the background. `meta` is its new
    /// fingerprint, or `None` if it is gone or cannot be read. The core decides what
    /// that means: our own write, only a new time, or a real change.
    DiskChangeObserved {
        id: TabId,
        meta: Option<DiskMeta>,
    },
    /// The file of document `id` was read again because it changed on disk
    /// ([`Effect::ReloadFile`]). Unlike a reopen ([`Message::FileReloaded`]) this
    /// cannot fail because of the bytes. Those that do not fit the tab's encoding are
    /// replaced ([`core::encoding::decode_with_owned`], ADR-0037). The error banner
    /// shows a read error.
    DiskReloaded {
        id: TabId,
        encoding: core::FileEncoding,
        result: Result<Vec<u8>, String>,
    },
    /// "Reload" on the bar for a file that changed on disk (#51): load the file of
    /// this document again and lose its unsaved edits.
    ReloadChangedFile(TabId),
    /// "Keep mine" or "Keep in editor" on the same bar (#51): keep the text of this
    /// document and close the bar. The tab now remembers the file as it is on disk, so
    /// the same change is not reported again.
    KeepMyChanges(TabId),
    /// "Overwrite" on the bar for a save over a changed file (#51): write over the
    /// newer file after all.
    OverwriteConfirmed,
    /// "Cancel" on the same bar (#51): do not write. The text and the file both stay as
    /// they are.
    OverwriteCancelled,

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
    /// Close the context menu, because the user clicked somewhere else.
    ContextMenuDismissed,
    /// Copy the selection to the clipboard and close the menu. Without a selection,
    /// only close it.
    ContextCopy,
    /// Cut: copy the selection to the clipboard, delete it and close the menu. The
    /// deletion is an ordinary edit, so it can be undone.
    ContextCut,
    /// Paste: start to read the clipboard and close the menu. The text comes with
    /// [`Message::ContextPasteReady`].
    ContextPaste,
    /// The clipboard has been read for a paste from the menu. `None` or an empty text
    /// does nothing. Otherwise it goes the same way as Ctrl+V, so it is one step to
    /// undo.
    ContextPasteReady(Option<String>),
    /// Select the whole text and close the menu.
    ContextSelectAll,

    // ---- Find / Replace / Go-to-line (#33) ----
    /// Show or hide the find / replace bar.
    ToggleFind,
    /// Open the find and replace bar and put the caret in the field that [`FindField`]
    /// names (#39, #128). Ctrl+F, Ctrl+H and Ctrl+G all send this (ADR-0164).
    ///
    /// If the bar is open already, only the caret moves: Ctrl+H goes to the replacement
    /// field, and a second Ctrl+F does not close the bar.
    OpenFind(FindField),
    /// Close the find / replace bar.
    CloseFind,
    /// The search pattern input changed.
    FindQueryChanged(String),
    /// The replacement input changed.
    ReplaceQueryChanged(String),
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

    // ---- Character encoding selection (#50/#59/#103) ----
    /// The encoding picker in the status bar chose a label. That always *converts*
    /// ([`core::Message::SetEncoding`]): the tab counts as changed, and the next save
    /// writes the new encoding, unless characters would be lost. The file is not read
    /// again (ADR-0038). The core ignores a label it does not know.
    SetEncoding(String),
    /// The "Reopen as…" picker chose a label: read the active tab's file again in that
    /// encoding, because the detected one was wrong. The bytes have to be valid in it
    /// ([`core::Message::ReopenAs`], [`Effect::ReadFileAs`]). The core ignores this for
    /// a tab without a file, and a label it does not know.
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
#[derive(Debug, Clone, Copy)]
enum QuitChoice {
    /// Save every dirty document, then quit.
    SaveAll,
    /// Discard every unsaved change and quit.
    DiscardAll,
    /// Keep the app open.
    Cancel,
}

/// A document that waits for the user's answer to "close with unsaved changes?" (#31).
/// The question is a bar in the window, not a native dialog (ADR-0007).
#[derive(Debug, Clone)]
struct PendingClose {
    id: TabId,
    title: String,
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

/// A decoded file that waits for the user's answer to "this file is large, open it
/// anyway?" (#102). It holds the text, so a yes loads it without reading the file
/// again. The question is a bar in the window (ADR-0007).
#[derive(Debug, Clone)]
struct PendingLargeOpen {
    /// A different number for each waiting file, so that an answer only counts for the
    /// file it was given for (#148). The bar for the next file appears in the same
    /// place with the same buttons. Without the id, a second click during the seconds
    /// the first file takes to load would answer for a file the user never saw.
    id: u64,
    path: PathBuf,
    content: String,
    encoding: core::FileEncoding,
    /// What was measured: the number of lines for the prompt, and whether lone `\r`s
    /// are what made the long line (#148).
    scan: LargeFileScan,
    /// The file's fingerprint from when it was read (#51). If the user says yes, the
    /// tab remembers it, as with any other file.
    disk: Option<DiskMeta>,
}

/// What [`large_file_scan`] measured in a text that is over one of the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LargeFileScan {
    /// The lines the editor will show. A line ends at `\n`, at `\r\n` or at a lone
    /// `\r`, because cosmic-text ends a line there too. So a file from classic Mac OS
    /// (CR only) counts with its real number of lines, not as one (#148).
    lines: usize,
    /// A line is over the limit, but only for the core. The core ends lines at `\n`
    /// alone, so for it lone `\r`s join lines that are short in the editor (#148).
    cr_joined: bool,
}

/// Which editor buffer [`Shell::apply_core`] rebuilds from the core's text after a
/// message (#143). Usually none, because the text came from the editor. A few messages
/// put another text into one document in the core. Then that document's buffer has to
/// follow, and it need not be the one of the active tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resync {
    /// Nothing to build: the text came from the editor, or did not change.
    No,
    /// The active document: the message has just opened it or replaced its text.
    Active,
    /// This document: a reload or reopen, whose file may only arrive after the user has
    /// switched to another tab.
    Doc(TabId),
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

/// Replace the text from `start` to `removed_end` in the buffer with `inserted`. Then
/// put the caret and the selection back where they were in the text around it (#137,
/// ADR-0026). After undo, redo and replacing one match, the core's
/// [`Effect::RevealRange`] then moves the caret on purpose. Replacing all matches and
/// text operations on the whole document send none. The view only scrolls to keep a
/// caret in sight that has moved, so if the caret was on screen, the view stays where
/// it is.
///
/// Both positions are those from before the edit. `start` is the same afterwards, since
/// nothing before it changes, and the editor leaves the caret at the end of the
/// inserted text.
fn splice_buffer(
    content: &mut text_editor::Content,
    start: Position,
    removed_end: Position,
    inserted: String,
) {
    let before = content.cursor();
    content.move_to(Cursor {
        position: removed_end,
        selection: (removed_end != start).then_some(start),
    });
    content.perform(text_editor::Action::Edit(if inserted.is_empty() {
        text_editor::Edit::Delete
    } else {
        text_editor::Edit::Paste(Arc::new(inserted))
    }));
    let inserted_end = content.cursor().position;
    let key = |p: Position| (p.line, p.column);
    let shift = |p: Position| {
        if key(p) <= key(start) {
            p // before the edit, or right at its start
        } else if key(p) < key(removed_end) {
            inserted_end // the caret was inside the replaced text
        } else if p.line == removed_end.line {
            Position {
                line: inserted_end.line,
                column: inserted_end.column + (p.column - removed_end.column),
            }
        } else {
            Position {
                line: p.line - removed_end.line + inserted_end.line,
                column: p.column,
            }
        }
    };
    // If a selection would now begin at the caret, drop it instead of keeping an empty
    // one. With an empty selection the next Backspace deletes nothing. A selection from
    // a double or triple click also ends up here, because it reports the clicked place
    // as both ends.
    let position = shift(before.position);
    content.move_to(Cursor {
        position,
        selection: before
            .selection
            .map(shift)
            .filter(|&anchor| anchor != position),
    });
}

/// A document whose save waits for an answer (#51, ADR-0130). The file has changed on
/// disk since we loaded or saved it, so the core sent [`Effect::ConfirmOverwrite`]
/// instead of writing. The question is a bar in the window, like [`PendingClose`].
#[derive(Debug, Clone)]
struct PendingOverwrite {
    id: TabId,
    title: String,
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
            lines,
            cr_joined: long_line && longest_shown < LARGE_FILE_LINE_BYTES,
        },
    )
}

/// What the bar for a large file says (#102, ADR-0048): which limit the file is over,
/// in words the user knows, and what opening it costs. With many lines it gives the
/// lines and the size, and if only the size is over the limit, the size. One huge line
/// is called that, because "1 lines" would mislead. If the core sees a huge line only
/// because the line endings are lone `\r`s, the text says so, whichever limit the file
/// is over (#148). `waiting` is the number of large files that come after this one.
fn large_open_prompt(pending: &PendingLargeOpen, waiting: usize) -> String {
    let name = pending.path.file_name().map_or_else(
        || pending.path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let bytes = pending.content.len();
    // In MiB, like the limit `LARGE_FILE_BYTES`.
    let size = format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0));
    let scan = pending.scan;
    // On screen this is many short lines. Only the core has one long one.
    const CR: &str =
        "uses classic Mac OS (CR) line endings, which are edited as one very long line";
    let scale = if scan.lines >= LARGE_FILE_LINES {
        format!("has {} lines ({size})", scan.lines)
    } else if bytes >= LARGE_FILE_BYTES {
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
    let queue = match waiting {
        0 => String::new(),
        1 => " 1 more large file is waiting.".to_string(),
        n => format!(" {n} more large files are waiting."),
    };
    format!(
        "\u{201c}{name}\u{201d} {scale}{cr}. Opening it may take a while and, for the largest files, use several GB of memory.{queue}"
    )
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
    /// `None` when the caret touches no bracket.
    bracket: Option<BracketHighlight>,
}

impl Readouts {
    /// Work out both for `doc` and its editor buffer. This needs no renderer, so tests
    /// can call it. The widget counts in lines and byte columns, the core in bytes.
    /// [`doc_offset`] turns the caret into what [`core::status()`] and
    /// [`core::brackets::match_at`] take, and [`editor_position`] turns the brackets
    /// back. With the document's line index that is O(1) and O(log n) (#126), but not
    /// if the text holds a `\r` (#153).
    fn of(doc: &core::Document, editor: &text_editor::Content) -> Self {
        let cursor = editor.cursor();
        let caret = doc_offset(doc, editor, cursor.position);
        let anchor = cursor.selection.map(|a| doc_offset(doc, editor, a));
        let to_pos = |off: usize| editor_position(doc, editor, off, Round::Back);
        Readouts {
            status: core::status(doc, caret, anchor),
            bracket: core::brackets::match_at(doc.content(), caret).map(|m| BracketHighlight {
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
    /// The tab that waits for an answer before it closes, if any (#31). [`Shell::view`]
    /// shows the bar for it.
    confirm_close: Option<PendingClose>,
    /// How many documents are unsaved while *quitting* waits for an answer (#69), or
    /// `None` if nobody wants to quit. The number comes from the core's
    /// [`Effect::ConfirmQuit`], and [`Shell::view`] shows the bar for it.
    confirm_quit: Option<usize>,
    /// Large files that wait for the user's answer (#102), the oldest first.
    /// [`Shell::view`] shows the bar for the first one. Each holds its decoded text, so
    /// opening it does not read the file again. There can be several, from one drop or
    /// from the command line (#148, ADR-0048). An answer takes the first one out, and
    /// the next one gets the bar.
    confirm_large_open: VecDeque<PendingLargeOpen>,
    /// The id for the next file in [`Shell::confirm_large_open`] (#148).
    next_large_open_id: u64,
    /// The save that waits for an answer because the file has changed on disk, if any
    /// (#51). The core sent [`Effect::ConfirmOverwrite`] instead of writing, and
    /// [`Shell::view`] shows the bar for it.
    confirm_overwrite: Option<PendingOverwrite>,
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
    /// Flipped by [`Shell::update`], and read by [`Shell::app_style`] to change the
    /// background colour by 1/255. Without it, parts of the window can show old
    /// content. It looks useless and is not: ADR-0072.
    repaint_nudge: bool,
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

    /// Open the files from the command line, one tab each (#92). The `.desktop` entry's
    /// `Exec=notepad-extra %F` and the man page's `FILE…` promise it. Each file goes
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
                let result = core::io::read_file_bytes(&path);
                self.dispatch(Message::FileRead { path, result })
            })
            .collect();
        Task::batch(tasks)
    }

    fn new() -> (Self, Task<Message>) {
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
                confirm_close: None,
                confirm_quit: None,
                confirm_large_open: VecDeque::new(),
                next_large_open_id: 0,
                confirm_overwrite: None,
                drag_hover: false,
                context_menu: None,
                cursor_in_editor: Point::ORIGIN,
                prefs_writing: false,
                pending_prefs: None,
                repaint_nudge: false,
                scroll_settle: 0,
                // iced's default window is 1024×768. The first `Resized` event brings
                // the real width (#70).
                window_width: 1024.0,
                tabs_menu_open: false,
                readouts,
                // The first document has no file, so there is nothing to watch yet.
                watched: Arc::from(Vec::new()),
            },
            Task::none(),
        )
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    /// Where every message from iced comes in. After [`Shell::dispatch`] has handled
    /// it, [`Shell::repaint_nudge`] is flipped, so that the next frame redraws the
    /// whole window (ADR-0072), and the [`Readouts`] for that frame are refreshed
    /// (#126, ADR-0162).
    ///
    /// Two messages get neither. [`Message::EditorCursorMoved`] comes with *every*
    /// movement of the pointer over the editor and only notes where it is (#97 item 3).
    /// [`Message::WindowResized`] only notes the width, and iced redraws the window
    /// after a resize anyway. Neither can move the caret or change a document.
    ///
    /// The scroll messages ([`Message::ScrollNudge`], [`Message::ScrollSettle`] and the
    /// widget's `Scroll` action) cannot do that either, so they do not refresh the
    /// readouts. But they are there to redraw the window, so they do flip the nudge.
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
        let task = self.dispatch(message);
        if changes_state {
            self.repaint_nudge = !self.repaint_nudge;
        }
        if moves_caret_or_text {
            self.refresh_readouts();
        }
        task
    }

    /// The colours of the interface (#70) for the current [`core::ThemeMode`].
    /// Everything in [`Shell::view`] that we style ourselves takes them from here.
    /// [`Shell::theme`] has the same colours for the rest.
    fn tokens(&self) -> theme::Tokens {
        tokens_for(self.core.theme())
    }

    /// The background of the window, in the colour `app_bg` like the interface on it
    /// (#70). When [`Shell::repaint_nudge`] is set, it is 1/255 off. Nobody can see
    /// that, but it makes iced redraw the whole window (ADR-0072).
    fn app_style(&self, theme: &iced::Theme) -> iced::theme::Style {
        use iced::theme::Base;
        let mut style = theme.base();
        style.background_color = self.tokens().app_bg;
        if self.repaint_nudge {
            style.background_color.b = (style.background_color.b - 1.0 / 255.0).max(0.0);
        }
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
        app_theme(self.core.theme())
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
            Message::NewTab => self.apply_core(core::Message::NewTab, Resync::Active),
            Message::Open => self.apply_core(core::Message::OpenRequested, Resync::No),
            Message::Save => self.apply_core(core::Message::SaveRequested, Resync::No),
            Message::SaveAs => {
                // Save As writes to another path, so a question about overwriting the
                // old file no longer matters (#51).
                self.confirm_overwrite = None;
                self.apply_core(core::Message::SaveAsRequested, Resync::No)
            }
            // Undo and redo change the text in the core. It returns the exact edit
            // (`Effect::ApplyEdit`), and the shell makes the same edit in the buffer
            // (#137). The toolbar sends these, and Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y
            // (#39).
            Message::Undo => self.apply_core(core::Message::Undo, Resync::No),
            Message::Redo => self.apply_core(core::Message::Redo, Resync::No),
            // `Resync::No`: this tab's buffer is kept, so its caret and its scroll
            // position are still there (#94).
            Message::TabSelected(i) => {
                // The tab may have been chosen in the overflow menu, so close that. The
                // tab is now the active one and so has a place on the strip (#70).
                self.tabs_menu_open = false;
                self.apply_core(core::Message::TabSelected(i), Resync::No)
            }
            // `Resync::No`: when a tab closes, another one becomes active and keeps its
            // own buffer, caret and scroll position (see `sync_editor_cache`). A tab
            // with unsaved changes does not close yet, there is only a question
            // (`ConfirmClose`). Until the user answers, the caret must not move.
            Message::TabClosed(i) => self.apply_core(core::Message::TabClosed(i), Resync::No),
            Message::CloseChoiceMade { id, choice } => {
                self.confirm_close = None;
                match choice {
                    CloseChoice::Save => {
                        self.apply_core(core::Message::TabCloseSave(id), Resync::No)
                    }
                    CloseChoice::Discard => {
                        self.apply_core(core::Message::TabCloseDiscard(id), Resync::No)
                    }
                    CloseChoice::Cancel => Task::none(),
                }
            }

            // Quitting (#69). If nothing is unsaved, the core lets the app close at
            // once. Otherwise it sends `ConfirmQuit`, the shell shows the quit bar, and
            // the answer goes back to the core.
            Message::QuitRequested => self.apply_core(core::Message::QuitRequested, Resync::No),
            Message::QuitChoiceMade(choice) => {
                self.confirm_quit = None;
                match choice {
                    QuitChoice::SaveAll => self.apply_core(core::Message::QuitSaveAll, Resync::No),
                    QuitChoice::DiscardAll => {
                        self.apply_core(core::Message::QuitDiscardAll, Resync::No)
                    }
                    QuitChoice::Cancel => Task::none(),
                }
            }

            Message::Edit(action) => {
                // Moving the caret or selecting must not reach the core. Only a real
                // edit changes the text, and perhaps the dirty flag.
                let is_edit = action.is_edit();
                self.active_editor_mut().perform(action);
                if is_edit {
                    // A real edit closes the error banner, and the status bar (Ln/Col,
                    // …) is back (#97 item 7, ADR-0166).
                    self.error = None;
                    let text = self.active_editor().text();
                    // This text comes from the editor, so its buffer must not be built
                    // again.
                    self.apply_core(core::Message::Edited(text), Resync::No)
                } else {
                    Task::none()
                }
            }

            // A file that was picked and one that was dropped go the same way: read in
            // the background, then `FileRead`. If the read fails, because the file is
            // missing or is a folder, that shows the error and opens no tab. #42 wants
            // that for a dropped folder. Binary files do open (ADR-0034).
            Message::OpenPicked(Some(path)) => Self::read_into_tab(path),
            Message::OpenPicked(None) => Task::none(),
            Message::FileDropped(path) => {
                // The files have been dropped, so hide the overlay. With several files
                // this comes once for each, which does no harm.
                self.drag_hover = false;
                Self::read_into_tab(path)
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

            Message::FileRead { path, result } => match result {
                Ok(bytes) => {
                    self.error = None;
                    // Take the fingerprint now, while the bytes are here. So the tab
                    // knows from the start what to compare a change on disk with (#51),
                    // and the file is read only once. This has to come first, because
                    // the decoding below uses up the bytes.
                    let disk = Some(watch::fingerprint(&path, &bytes));
                    // Detect the encoding from the bytes (#50). A file that is binary
                    // or not UTF-8 opens too (#59, ADR-0034). The bytes are handed
                    // over, so valid UTF-8, the usual case, becomes the text without
                    // being copied (#126).
                    let (content, encoding) = core::encoding::decode_owned(bytes);
                    // A large file (#102, ADR-0048): put the decoded text aside and ask
                    // first. `LargeOpenConfirmed` then loads it. It waits behind those
                    // already there (#148).
                    if let Some(scan) = large_file_scan(&content) {
                        let id = self.next_large_open_id;
                        self.next_large_open_id += 1;
                        self.confirm_large_open.push_back(PendingLargeOpen {
                            id,
                            path,
                            content,
                            encoding,
                            scan,
                            disk,
                        });
                        return Task::none();
                    }
                    self.apply_core(
                        core::Message::FileLoaded {
                            path,
                            content,
                            encoding,
                            disk,
                        },
                        Resync::Active,
                    )
                }
                Err(e) => {
                    self.error = Some(e);
                    Task::none()
                }
            },

            // The user wants the large file (#102): load the text that was put aside,
            // like that of any other file. This is the first one waiting, and only if
            // the answer was meant for it. The others keep their turn.
            Message::LargeOpenConfirmed(id) => match self.take_large_open(id) {
                Some(pending) => self.apply_core(
                    core::Message::FileLoaded {
                        path: pending.path,
                        content: pending.content,
                        encoding: pending.encoding,
                        disk: pending.disk,
                    },
                    Resync::Active,
                ),
                None => Task::none(),
            },

            // The user does not want the large file (#102): drop it and open nothing.
            // The user is still asked about the others that wait (#148).
            Message::LargeOpenCancelled(id) => {
                self.take_large_open(id);
                Task::none()
            }

            // A reopen (#50): the tab's file has been read again. If its bytes are
            // valid in the chosen encoding, they replace the tab's text. If not, the
            // error banner says so and the buffer stays as it is (ADR-0037).
            Message::FileReloaded {
                id,
                encoding,
                result,
            } => match result {
                // The fingerprint (#51) comes *before* the decoding, which takes the
                // bytes over so that a valid UTF-8 file becomes the text without being
                // copied (#126).
                Ok(bytes) => {
                    let disk = self.disk_fingerprint(id, &bytes);
                    match core::encoding::decode_strict_owned(bytes, encoding) {
                        Ok((content, encoding)) => {
                            self.error = None;
                            self.apply_core(
                                core::Message::FileReloaded {
                                    id,
                                    content,
                                    encoding,
                                    disk,
                                },
                                Resync::Doc(id),
                            )
                        }
                        Err(e) => {
                            self.error = Some(e);
                            Task::none()
                        }
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    Task::none()
                }
            },

            // The file changed on disk and is loaded again (#51). Bytes that do not fit
            // the tab's encoding are replaced, so this cannot fail the way a reopen can
            // (ADR-0037). The next change is then compared with the new fingerprint.
            Message::DiskReloaded {
                id,
                encoding,
                result,
            } => match result {
                Ok(bytes) => {
                    self.error = None;
                    // The fingerprint first (#51), because the decoding takes the bytes
                    // over, so that UTF-8 is not copied (#126).
                    let disk = self.disk_fingerprint(id, &bytes);
                    let (content, encoding) = core::encoding::decode_with_owned(bytes, encoding);
                    self.apply_core(
                        core::Message::FileReloaded {
                            id,
                            content,
                            encoding,
                            disk,
                        },
                        Resync::Doc(id),
                    )
                }
                Err(e) => {
                    self.error = Some(e);
                    Task::none()
                }
            },

            Message::SavePicked {
                id,
                path: Some(path),
            } => self.apply_core(core::Message::SavePathChosen { id, path }, Resync::No),
            // The save dialog was cancelled. The core has to know, so that it forgets a
            // "save before closing". Otherwise a later, unrelated save would close the
            // tab (#31).
            Message::SavePicked { id, path: None } => {
                self.apply_core(core::Message::SaveAbandoned { id }, Resync::No)
            }

            Message::Saved { id, path, result } => match result {
                // The write has taken the fingerprint of the bytes it wrote (#51). The
                // tab remembers it, so our own save is never taken for a change by
                // another program (ADR-0044).
                Ok(disk) => {
                    self.error = None;
                    self.apply_core(
                        core::Message::FileSaved {
                            id,
                            path,
                            disk: Some(disk),
                        },
                        Resync::No,
                    )
                }
                Err(e) => {
                    self.error = Some(e);
                    // The write failed. Here too the core has to forget a close that
                    // waits for it (#31).
                    self.apply_core(core::Message::SaveAbandoned { id }, Resync::No)
                }
            },

            // ---- External-change watch (#51) ----
            // The watch has looked at these open files. Those that are not as their tab
            // remembers them are read, or reported to the core at once if they are gone.
            Message::DiskEvent(looks) => {
                // Copy what is needed from the tabs. `self.core` must not be borrowed any
                // more when `apply_core` is called below.
                let docs = self.core.docs.iter();
                let changed: Vec<(TabId, PathBuf, watch::Look)> = docs
                    .filter_map(|doc| {
                        let (path, look) = looks.get_key_value(doc.path.as_ref()?)?;
                        let nothing_new = match *look {
                            // Same time and same size: nothing has happened (ADR-0044), and
                            // the file, which may be large, does not have to be read.
                            Ok((modified, len)) => doc.disk_meta().is_some_and(|known| {
                                known.modified == modified && known.len == len
                            }),
                            // Still not there, and the tab knows that already, so an answer
                            // to it holds (#278).
                            Err(e) => {
                                e == ErrorKind::NotFound
                                    && matches!(doc.disk_status, DiskStatus::Gone { .. })
                            }
                        };
                        (!nothing_new).then(|| (doc.id, path.clone(), *look))
                    })
                    .collect();
                // One task after the other. If one in a batch has nothing to do, iced can read
                // the file of another on this thread (#424).
                let mut checks = Task::none();
                for (id, path, look) in changed {
                    checks = checks.chain(match look {
                        // Gone, or the app cannot tell. Then the file may be there, and a
                        // save would overwrite it. There is nothing to hash.
                        Err(_) => {
                            let message = core::Message::DiskChanged { id, meta: None };
                            self.apply_core(message, Resync::No)
                        }
                        // Changed, or there again: hash it in the background, then report.
                        Ok((modified, _)) => Task::perform(
                            async move {
                                std::fs::read(&path).ok().map(|bytes| DiskMeta {
                                    // From before the read. If the file changes while it is
                                    // read, the next look then sees another time.
                                    modified,
                                    // Of what was read. The app itself may have saved the
                                    // file since the look, and for files such as
                                    // `/proc/version` the system says 0.
                                    len: bytes.len() as u64,
                                    hash: watch::hash_bytes(&bytes),
                                })
                            },
                            move |meta| Message::DiskChangeObserved { id, meta },
                        ),
                    });
                }
                checks
            }
            Message::DiskChangeObserved { id, meta } => {
                // The file can have changed again since the check began. That newer change has
                // a check of its own, which may already be done. So this result is dropped if
                // it says that the file is as the tab knows it when it no longer is (ADR-0044),
                // or if the file is still missing and the tab knows that already (#278). Only
                // one look at the file, because on a drive that no longer answers it can take a
                // minute (#424).
                if let Some(doc) = self.core.docs.iter().find(|d| d.id == id)
                    && let Some(path) = &doc.path
                    && match meta.filter(|read| doc.file_is_unchanged(read)) {
                        Some(read) => !std::fs::metadata(path).is_ok_and(|now| {
                            now.len() == read.len && now.modified().ok() == read.modified
                        }),
                        None => {
                            matches!(doc.disk_status, DiskStatus::Gone { .. })
                                && std::fs::metadata(path)
                                    .is_err_and(|e| e.kind() == ErrorKind::NotFound)
                        }
                    }
                {
                    return Task::none();
                }
                self.apply_core(core::Message::DiskChanged { id, meta }, Resync::No)
            }
            // "Reload" on the disk-changed bar: lose the edits and take the file from
            // disk.
            Message::ReloadChangedFile(id) => {
                self.apply_core(core::Message::ReloadFromDisk { id }, Resync::No)
            }
            // "Keep mine" or "Keep in editor" on the same bar: keep the text, close the
            // bar and remember the file as it is on disk now.
            Message::KeepMyChanges(id) => {
                self.apply_core(core::Message::KeepMine { id }, Resync::No)
            }
            // "Overwrite" on the stale-save bar: do the write that was held back.
            Message::OverwriteConfirmed => match self.confirm_overwrite.take() {
                Some(pending) => self.apply_core(
                    core::Message::OverwriteConfirmed { id: pending.id },
                    Resync::No,
                ),
                None => Task::none(),
            },
            // "Cancel" on the same bar: do not write, and change nothing.
            Message::OverwriteCancelled => {
                self.confirm_overwrite = None;
                Task::none()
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

            // The tab strip needs the width to know which tabs fit (#70). Nothing else
            // to do, because iced redraws the window after a resize anyway.
            Message::WindowResized(width) => {
                self.window_width = width;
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
            Message::ContextMenuDismissed => {
                self.context_menu = None;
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
            // Paste: read the clipboard in the background. The text comes with
            // `ContextPasteReady`.
            Message::ContextPaste => {
                self.context_menu = None;
                iced::clipboard::read().map(Message::ContextPasteReady)
            }
            // Send the text the same way as Ctrl+V, so that it is one step to undo. If
            // the clipboard is empty or cannot be read, there is nothing to paste.
            Message::ContextPasteReady(Some(text)) if !text.is_empty() => {
                self.dispatch(Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Paste(std::sync::Arc::new(text)),
                )))
            }
            Message::ContextPasteReady(_) => Task::none(),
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
                    self.apply_core(core::Message::FindClosed, Resync::No)
                } else {
                    Task::batch([
                        self.open_find(),
                        iced::widget::operation::focus(FindField::Find.id()),
                    ])
                }
            }
            // Open the bar if it is not open yet (#39, ADR-0164), and set the focus in
            // any case (#128). The focus comes *after* the opening, because the field
            // has to be there first.
            Message::OpenFind(field) => {
                let open = if self.core.find.open {
                    Task::none()
                } else {
                    self.open_find()
                };
                Task::batch([open, iced::widget::operation::focus(field.id())])
            }
            Message::CloseFind => self.apply_core(core::Message::FindClosed, Resync::No),
            Message::FindQueryChanged(q) => {
                self.apply_core(core::Message::FindQueryChanged(q), Resync::No)
            }
            Message::ReplaceQueryChanged(r) => {
                self.apply_core(core::Message::ReplaceTextChanged(r), Resync::No)
            }
            Message::FindNext => self.apply_core(core::Message::FindNext, Resync::No),
            Message::FindPrev => self.apply_core(core::Message::FindPrev, Resync::No),
            // The core replaces the text. Its `ApplyEdit` makes the same change in the
            // buffer (#137). After a single replace, its `RevealRange` then selects the
            // next match, or the new text if there is none.
            Message::ReplaceOne => self.apply_core(core::Message::ReplaceNext, Resync::No),
            Message::ReplaceAll => self.apply_core(core::Message::ReplaceAll, Resync::No),
            Message::ToggleOption(option) => {
                self.apply_core(core::Message::FindOptionToggled(option), Resync::No)
            }
            Message::GoToInputChanged(s) => {
                self.goto_input = s;
                Task::none()
            }
            Message::GoToSubmit => match self.goto_input.trim().parse::<usize>() {
                Ok(line) => self.apply_core(core::Message::GoToLine(line), Resync::No),
                Err(_) => Task::none(), // not a number: do nothing
            },

            // Zooming only changes the font size that `view` reads. The text stays the
            // same, so `Resync::No`.
            Message::ZoomIn => self.apply_core(core::Message::ZoomIn, Resync::No),
            Message::ZoomOut => self.apply_core(core::Message::ZoomOut, Resync::No),
            Message::ZoomReset => self.apply_core(core::Message::ZoomReset, Resync::No),
            Message::ToggleWordWrap => self.apply_core(core::Message::ToggleWordWrap, Resync::No),
            // Line numbers are only a setting that `view` reads. The text stays the
            // same, so `Resync::No`.
            Message::ToggleLineNumbers => {
                self.apply_core(core::Message::ToggleLineNumbers, Resync::No)
            }
            // The same goes for the theme. The editor colours the text again because
            // the `theme` in the highlighter's `Settings` has changed (#36).
            Message::ToggleTheme => self.apply_core(core::Message::ToggleTheme, Resync::No),
            Message::SetEditorFont(family) => {
                self.apply_core(core::Message::SetEditorFont(family), Resync::No)
            }
            Message::SetUiFont(family) => {
                self.apply_core(core::Message::SetUiFont(family), Resync::No)
            }

            // The language picker (#32). "Auto-detect" gives up the user's own choice,
            // a group heading does nothing, and any other label sets that language. It
            // applies to this tab only, and the text stays the same.
            Message::SetLanguage(label) => {
                if is_group_header(&label) {
                    Task::none()
                } else {
                    let choice = (label != AUTO_DETECT_LABEL).then_some(label);
                    self.apply_core(core::Message::SetLanguage(choice), Resync::No)
                }
            }

            // Line and text operations (#54). A group heading or an unknown label does
            // nothing. The core changes the selection, or the whole text if there is
            // none. Its `ApplyEdit` makes the same change in the buffer (#137), and a
            // real selection is selected again afterwards.
            Message::SelectTextOp(label) => match textop_from_label(&label) {
                Some(op) => self.apply_core(
                    core::Message::TextOperation {
                        op,
                        selection: self.selection_range(),
                    },
                    Resync::No,
                ),
                None => Task::none(),
            },

            // The encoding picker (#50, #59, #103) always *converts* (ADR-0038): the
            // tab counts as changed, and the next save writes the new encoding, unless
            // characters would be lost. The core ignores a label it does not know.
            Message::SetEncoding(label) => {
                self.apply_core(core::Message::SetEncoding(label), Resync::No)
            }
            // "Reopen as…" (#50, ADR-0038): read the file again in the chosen encoding,
            // because the detected one was wrong. Its bytes have to be valid in it. The
            // core sends `ReadFileAs` for a tab with a file and does nothing for one
            // without.
            Message::ReopenAs(label) => self.apply_core(core::Message::ReopenAs(label), Resync::No),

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
                self.apply_core(msg, Resync::No)
            }
            Message::CloseAbout => self.apply_core(core::Message::AboutClosed, Resync::No),
            // The core decides whether the URL is safe to open. If not, it returns no
            // effect, so the system never gets to see it.
            Message::OpenLink(url) => self.apply_core(core::Message::OpenUrl(url), Resync::No),
            // The link has been opened, or could not be. Either way there is nothing to
            // do (see `Message::LinkOpened`).
            Message::LinkOpened => Task::none(),

            // Escape (#39) closes the About panel, or else the find bar, if one of them
            // is open. The editor also gives up the focus on Escape, which does no
            // harm.
            Message::Escape => {
                if self.core.about_open() {
                    self.apply_core(core::Message::AboutClosed, Resync::No)
                } else if self.core.find.open {
                    self.apply_core(core::Message::FindClosed, Resync::No)
                } else {
                    Task::none()
                }
            }
        }
    }

    /// Read `path` in the background and send its bytes as [`Message::FileRead`]. A
    /// file from the open dialog ([`Message::OpenPicked`]) and a dropped one
    /// ([`Message::FileDropped`], #42) both come this way. If the file cannot be read
    /// (missing, a folder, no permission), `FileRead` shows the error and opens no tab.
    /// What is in the file is never an error here: its encoding is detected when the
    /// bytes arrive (#50).
    fn read_into_tab(path: PathBuf) -> Task<Message> {
        let for_msg = path.clone();
        Task::perform(
            async move { core::io::read_file_bytes(&path) },
            move |result| Message::FileRead {
                path: for_msg.clone(),
                result,
            },
        )
    }

    /// What the shell listens to all the time. All events of the window and the
    /// keyboard, for the shortcuts (#39) and for dropped files (#42), become messages
    /// in [`on_event`]. The watch reports open files that change on disk (#51).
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

    /// The fingerprint of document `id`'s file, from the `bytes` that were just read
    /// (#51). `None` if the tab has no file.
    fn disk_fingerprint(&self, id: TabId, bytes: &[u8]) -> Option<DiskMeta> {
        self.core
            .docs
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.path.as_ref())
            .map(|path| watch::fingerprint(path, bytes))
    }

    /// Give a message to the core and carry out every [`Effect`] it returns. `resync`
    /// says which editor buffer to build again because the message replaced its
    /// document's text in the core (see [`Resync`]). For `Edited` it has to be
    /// [`Resync::No`]: that text *came from* the editor and must not be written over
    /// it.
    fn apply_core(&mut self, msg: core::Message, resync: Resync) -> Task<Message> {
        let effects = core::update(&mut self.core, msg);
        self.sync_editor_cache(resync);
        self.refresh_watched();
        let tasks: Vec<Task<Message>> = effects.into_iter().map(|e| self.run_effect(e)).collect();
        Task::batch(tasks)
    }

    /// Take the first waiting large file, if `id` is its id (#148, ADR-0048). The bar
    /// only ever shows the first one, so an answer with another id is an old one: a
    /// click from before the bar moved on, most likely while the file before it was
    /// loading and the app did not react. It is ignored.
    fn take_large_open(&mut self, id: u64) -> Option<PendingLargeOpen> {
        if self.confirm_large_open.front()?.id == id {
            self.confirm_large_open.pop_front()
        } else {
            None
        }
    }

    /// Bring the editor buffers in line with the core's documents (#94, ADR-0041), in
    /// three steps. The first two are skipped if there is already one buffer for each
    /// document (#126).
    ///
    /// 1. **Remove** the buffers of closed tabs, so that they do not pile up.
    /// 2. **Create** a buffer for each tab that has none, from its document's text: a
    ///    new tab, an opened file, the first document. A tab that has a buffer keeps
    ///    it, with its caret and scroll position, even when it becomes the active one.
    /// 3. **Build again** the buffer that `resync` names, because the core has replaced
    ///    that document's text (a new tab, a load, a reload or a reopen). Mostly this
    ///    is the active tab. A reload or a reopen names its own document, because its
    ///    file may arrive after the user has switched to another tab. If the active
    ///    buffer were built instead, the reloaded tab would keep its old text (#143).
    ///
    /// Undo, redo, replace and the text operations need no step 3. They reach the
    /// buffer as an exact edit ([`Shell::apply_edit_to_buffer`], #137). Neither does
    /// `Edited`, whose text *came from* the editor.
    fn sync_editor_cache(&mut self, resync: Resync) {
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
            // 1. Remove the buffers of closed tabs.
            let live: HashSet<TabId> = self.core.docs.iter().map(|d| d.id).collect();
            self.editors.retain(|id, _| live.contains(id));

            // 2. Create a buffer for each tab that has none.
            for doc in &self.core.docs {
                self.editors
                    .entry(doc.id)
                    .or_insert_with(|| text_editor::Content::with_text(doc.content()));
            }
        }

        // 3. Build the buffer again for the document whose text was replaced, if it is
        //    still open. A reload may arrive after its tab was closed.
        let target = match resync {
            Resync::No => None,
            Resync::Active => Some(self.core.active_doc().id),
            Resync::Doc(id) => Some(id),
        };
        if let Some(doc) = target.and_then(|id| self.core.docs.iter().find(|d| d.id == id)) {
            self.editors
                .insert(doc.id, text_editor::Content::with_text(doc.content()));
        }
    }

    /// Make the edit that the core has made to document `id` (undo, redo, replace, a
    /// text operation) in that tab's editor buffer too (#137, ADR-0026).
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

    /// Open the find bar. If text within one line is selected, it becomes the search
    /// text (#97 item 1). A selection over several lines, or none, leaves the field as
    /// it is. Opening the bar never moves the caret in the editor (item 2, ADR-0129).
    fn open_find(&mut self) -> Task<Message> {
        let msg = match self
            .active_editor()
            .selection()
            .filter(|sel| !sel.is_empty() && !sel.contains('\n'))
        {
            Some(sel) => core::Message::FindOpenedWith(sel),
            None => core::Message::FindOpened,
        };
        self.apply_core(msg, Resync::No)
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
            prefs_write_task(prefs)
        }
    }

    /// Carry out one [`Effect`] from the core.
    fn run_effect(&mut self, effect: Effect) -> Task<Message> {
        match effect {
            Effect::SetTitle { title, dirty } => {
                self.title = format_title(&title, dirty);
                Task::none()
            }
            Effect::PickOpenPath => Task::perform(pick_open(), Message::OpenPicked),
            Effect::ReadFile(path) => Self::read_into_tab(path),
            // A reopen (#50): read the tab's file again in the background.
            // `Message::FileReloaded` then decodes it, if its bytes are valid in the
            // chosen encoding.
            Effect::ReadFileAs { id, path, encoding } => Task::perform(
                async move { core::io::read_file_bytes(&path) },
                move |result| Message::FileReloaded {
                    id,
                    encoding,
                    result,
                },
            ),
            // The file changed on disk (#51): read it again in the background.
            // `Message::DiskReloaded` then decodes it, whatever its bytes are, and
            // replaces the tab's text.
            Effect::ReloadFile { id, path, encoding } => Task::perform(
                async move { core::io::read_file_bytes(&path) },
                move |result| Message::DiskReloaded {
                    id,
                    encoding,
                    result,
                },
            ),
            Effect::PickSavePath { id } => {
                Task::perform(pick_save(), move |path| Message::SavePicked { id, path })
            }
            Effect::WriteFile {
                id,
                path,
                content,
                encoding,
            } => {
                let for_msg = path.clone();
                Task::perform(
                    // Encode first (#50). If the encoding does not have one of the
                    // characters, `encode_for_save` returns an error, which arrives
                    // with `Message::Saved`. Nothing is written then, and the file
                    // stays as it is (#103, ADR-0036). Otherwise exactly these bytes
                    // are written, with the BOM and the code page that were chosen.
                    async move {
                        let bytes = core::encoding::encode_for_save(&content, encoding)?;
                        core::io::write_file_bytes(&path, &bytes)?;
                        // The fingerprint of what was just written (#51). The watcher
                        // will also report our own write, and with this the app sees
                        // that nothing new is there (ADR-0044).
                        Ok(watch::fingerprint(&path, &bytes))
                    },
                    move |result| Message::Saved {
                        id,
                        path: for_msg.clone(),
                        result,
                    },
                )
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
            // lines (#153).
            Effect::RevealRange { start, end } => {
                let doc = self.core.active_doc();
                let editor = self.active_editor();
                let cursor = Cursor {
                    position: editor_position(doc, editor, end, Round::Forward),
                    selection: (start != end)
                        .then(|| editor_position(doc, editor, start, Round::Back)),
                };
                self.active_editor_mut().move_to(cursor);
                Task::none()
            }
            // Ask about unsaved changes with a bar in the window (see
            // [`PendingClose`]). Its buttons send a [`Message::CloseChoiceMade`].
            Effect::ConfirmClose { id, title } => {
                self.confirm_close = Some(PendingClose { id, title });
                Task::none()
            }
            // Ask before quitting with a bar in the window (#69, ADR-0171). Its buttons
            // send a [`Message::QuitChoiceMade`].
            Effect::ConfirmQuit { dirty } => {
                self.confirm_quit = Some(dirty);
                Task::none()
            }
            // Ask before writing over a changed file, with a bar in the window (#51,
            // ADR-0130).
            Effect::ConfirmOverwrite { id, title } => {
                self.confirm_overwrite = Some(PendingOverwrite { id, title });
                Task::none()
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

    /// The two ends of the selection in the editor as byte offsets, first the anchor
    /// and then the caret, or `None` if nothing is selected. A text operation (#54)
    /// works on this range. The core puts the ends in order, and widens the range or
    /// cuts it off where needed.
    fn selection_range(&self) -> Option<(usize, usize)> {
        let doc = self.core.active_doc();
        let editor = self.active_editor();
        let cursor = editor.cursor();
        let caret = doc_offset(doc, editor, cursor.position);
        let anchor = cursor.selection.map(|a| doc_offset(doc, editor, a))?;
        Some((anchor, caret))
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

    /// The font of the interface (#61), from the setting `ui_font`. `view` and its
    /// parts put it on every widget, so that a newly picked font shows at once. iced
    /// cannot change its default font while the app runs.
    fn ui_font(&self) -> iced::Font {
        fonts::resolve(self.core.ui_font())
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
        let seg = |label: String, msg: Message| {
            button(text(label).font(ui))
                .style(theme::segment(t))
                .padding([4, 9])
                .on_press(msg)
        };
        container(
            row![
                seg("A\u{2212}".to_owned(), Message::ZoomOut),
                seg(format!("{} pt", self.core.font_size()), Message::ZoomReset),
                seg("A+".to_owned(), Message::ZoomIn),
            ]
            .spacing(0),
        )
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
    /// is the borrowed title, so no new string is needed (#126).
    fn tab_widget<'a>(
        i: usize,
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
                    .on_press(Message::TabClosed(i)),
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
                // `dirty()` only reads a flag (#126). Only the marker needs a new
                // string.
                if doc.dirty() {
                    Cow::Owned(format!("{} \u{2022}", doc.title()))
                } else {
                    Cow::Borrowed(doc.title())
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
            // with unsaved changes is a real `String` clone (#126).
            tabs = tabs.push(Self::tab_widget(
                i,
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
    /// card has a fixed width and cuts off longer names. If all tabs fit, this returns
    /// an empty element: after the window was made wider, the menu can still count as
    /// open.
    fn tabs_overflow_menu<'a>(
        &'a self,
        ui: iced::Font,
        t: theme::Tokens,
        split: &TabSplit<'a>,
    ) -> Element<'a, Message> {
        if split.overflow.is_empty() {
            return Space::new().into();
        }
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
                        .on_press(Message::TabClosed(i)),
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
        // Fill the whole area of the editor and put the card in its top right corner, a
        // few pixels in, so that it hangs below the `▾ N more` button. The area around
        // the card is see-through and takes no clicks. So a click beside the card
        // reaches the layer behind it, which closes the menu.
        container(card)
            .width(Fill)
            .height(Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Top)
            .padding(iced::Padding {
                top: 4.0,
                right: 8.0,
                bottom: 0.0,
                left: 0.0,
            })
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
        let theme_label = if self.core.theme() == core::ThemeMode::Dark {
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
                pick_list(textop_options(), None::<String>, Message::SelectTextOp)
                    .placeholder(TEXT_OPS_PLACEHOLDER)
                    .style(theme::picker(t))
                    .menu_style(theme::picker_menu(t))
                    .font(ui)
                    .text_size(14)
                    .into(),
            ),
        ];
        let view_items: Vec<(f32, Element<'_, Message>)> = vec![
            // Zoom (#35): smaller, back to the normal size, larger, as one control.
            (ZOOM_W, self.zoom_group(ui, t)),
            (
                // Word wrap (#34), in the accent colour while it is on.
                bw(4),
                button(text("Wrap").font(ui))
                    .style(theme::toggle(t, self.core.word_wrap()))
                    .on_press(Message::ToggleWordWrap)
                    .into(),
            ),
            (
                // Line numbers (#41), in the accent colour while they show.
                bw(1),
                button(text("#").font(ui))
                    .style(theme::toggle(t, self.core.show_line_numbers()))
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
            .on_action(Message::Edit)
            // Keeps the editor from typing the character of a shortcut. `on_key`
            // carries the shortcut out (ADR-0160).
            .key_binding(editor_key_binding)
            .font(fonts::resolve(self.core.editor_font()))
            .size(f32::from(self.core.font_size()))
            .wrapping(if self.core.word_wrap() {
                Wrapping::Word
            } else {
                Wrapping::None
            })
            // Line numbers follow the setting (#41). The current line and matching
            // brackets are always highlighted.
            .line_numbers(self.core.show_line_numbers())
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
                    theme: self.core.theme(),
                },
                highlight::to_format,
            )
            // The editor itself is in the colours of the interface too (#70). It has no
            // border, because a line along its top edge would separate it from the
            // active tab, which is `app_bg` too (ADR-0054). Where the highlighter gives
            // a colour, that is used instead of `value`. The line numbers and the tint
            // of the current line are mixed from `value`.
            .style(move |_theme, _status| text_editor::Style {
                background: iced::Background::Color(t.app_bg),
                border: iced::Border {
                    color: iced::Color::TRANSPARENT,
                    width: 0.0,
                    radius: 0.0.into(),
                },
                placeholder: t.text_muted,
                value: t.text,
                selection: t.accent,
            })
            .height(Fill);

        // A right-click on the editor opens a cut/copy/paste/select-all menu (#97 item
        // 3, ADR-0161). The editor widget ignores the right button, so the `mouse_area`
        // around it can catch the click.
        let editor = mouse_area(editor).on_right_press(Message::ContextMenuOpened);
        let editor: Element<'_, Message> = match self.context_menu {
            // The menu is open: float it over a see-through layer that covers the
            // editor. A click beside the menu lands on that layer and closes the menu.
            // The layer keeps the click to itself, so the caret in the editor stays
            // where it is. While the menu is open nobody needs to know where the
            // pointer is, so there is no `on_move` here.
            Some(anchor) => stack![
                editor,
                mouse_area(container(text("")).width(Fill).height(Fill))
                    .on_press(Message::ContextMenuDismissed)
                    .on_right_press(Message::ContextMenuDismissed),
                self.context_menu_card(ui, anchor),
            ]
            .into(),
            // The menu is closed: follow the pointer, so that the next right-click
            // knows where to open it. `update` does not repaint for this.
            None => editor.on_move(Message::EditorCursorMoved).into(),
        };
        // The tab overflow menu, while it is open (#70, ADR-0055). It floats over the
        // top right corner of the editor. The editor begins right under the tab strip,
        // unless a bar is open between them, so this corner is just below the
        // `▾ N more` button and no offset has to be worked out. As with the context
        // menu, a see-through layer behind the menu closes it on a click beside it.
        let editor: Element<'_, Message> = if self.tabs_menu_open && !split.overflow.is_empty() {
            stack![
                editor,
                mouse_area(container(text("")).width(Fill).height(Fill))
                    .on_press(Message::ToggleTabsMenu)
                    .on_right_press(Message::ToggleTabsMenu),
                self.tabs_overflow_menu(ui, t, &split),
            ]
            .into()
        } else {
            editor
        };

        let status: Element<'_, Message> = match &self.error {
            // A read or save error takes the place of the status bar, with a `×` to
            // close it (#97 item 7, ADR-0166). An edit closes it too (see
            // `Message::Edit` in `dispatch`).
            Some(e) => row![
                text(format!("Error: {e}")).font(ui),
                Space::new().width(Fill),
                button(text("\u{00d7}").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::DismissError),
            ]
            .spacing(16)
            .align_y(iced::Alignment::Center)
            .into(),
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
                    pick_list(encoding_options(), Some(&s.encoding), Message::SetEncoding)
                        .style(theme::picker(t))
                        .menu_style(theme::picker_menu(t))
                        .font(ui)
                        .text_size(14),
                    pick_list(encoding_options(), None::<String>, Message::ReopenAs)
                        .placeholder("Reopen as…")
                        .style(theme::picker(t))
                        .menu_style(theme::picker_menu(t))
                        .font(ui)
                        .text_size(14),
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
            pick_list(
                families,
                Some(self.core.editor_font().to_string()),
                Message::SetEditorFont,
            )
            .style(theme::picker(t))
            .menu_style(theme::picker_menu(t))
            .font(ui)
            .text_size(14)
            // A fixed width, so that a font with a long name does not make the picker
            // wider and crowd the bar.
            .width(Length::Fixed(200.0)),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let ui_font_unit = row![
            text("UI font:").font(ui),
            pick_list(
                families,
                Some(self.core.ui_font().to_string()),
                Message::SetUiFont,
            )
            .style(theme::picker(t))
            .menu_style(theme::picker_menu(t))
            .font(ui)
            .text_size(14)
            .width(Length::Fixed(200.0)),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let language_unit = row![
            text("Language:").font(ui),
            pick_list(
                language_options(),
                Some(language_selection),
                Message::SetLanguage
            )
            .style(theme::picker(t))
            .menu_style(theme::picker_menu(t))
            .font(ui)
            .text_size(14),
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
        let mut layout = column![toolbar, controls, chrome_sep, tabs]
            .width(Fill)
            .height(Fill);
        if self.confirm_close.is_some() {
            layout = layout.push(self.confirm_bar());
        }
        if self.confirm_quit.is_some() {
            layout = layout.push(self.quit_confirm_bar());
        }
        if !self.confirm_large_open.is_empty() {
            layout = layout.push(self.large_open_confirm_bar());
        }
        // The bars for files that changed on disk (#51). The question about a save over
        // a changed file takes the place of the bar for the active tab. It can be about
        // another tab (#218).
        if self.confirm_overwrite.is_some() {
            layout = layout.push(self.overwrite_confirm_bar());
        } else if self.core.active_doc().disk_status.is_announced() {
            layout = layout.push(self.disk_change_bar());
        }
        if self.core.find.open {
            layout = layout.push(self.find_bar());
        }
        let content = layout.push(editor).push(
            container(status)
                .width(Fill)
                .padding([4, 12])
                .style(theme::status_bar(t)),
        );

        // The About panel (#40), in the middle of the window. The layer behind it dims
        // the rest and closes the panel on a click beside it. The panel is not part of
        // the column, so it covers the editor instead of pushing it down.
        let content: Element<'_, Message> = if self.core.about_open() {
            stack![
                content,
                mouse_area(
                    container(Space::new())
                        .width(Fill)
                        .height(Fill)
                        .style(theme::bar(t.overlay)),
                )
                .on_press(Message::CloseAbout)
                .on_right_press(Message::CloseAbout),
                self.about_panel(),
            ]
            .into()
        } else {
            content.into()
        };

        // While a file is dragged over the window, show the "drop to open" overlay on
        // top of everything (#42).
        if self.drag_hover {
            stack![content, Self::drop_overlay(ui, t)].into()
        } else {
            content
        }
    }

    /// The bar that asks "close with unsaved changes?" (#31, ADR-0007). Its buttons,
    /// Save, Don't Save and Cancel, send a [`CloseChoice`] with the id of the document.
    /// So the right tab closes, even if the tabs have moved meanwhile.
    fn confirm_bar(&self) -> Element<'_, Message> {
        let Some(pending) = &self.confirm_close else {
            return row![].into(); // `view` only calls this while the question is open
        };
        let id = pending.id;
        let ui = self.ui_font();
        let t = self.tokens();
        let prompt = format!("\u{201c}{}\u{201d} has unsaved changes.", pending.title);
        container(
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
        .style(theme::card(t))
        .into()
    }

    /// The bar that asks before quitting with unsaved changes (#69, ADR-0171). It is
    /// like [`Shell::confirm_bar`], but for all documents. Its buttons, Save all,
    /// Discard all and Cancel, send a [`QuitChoice`].
    fn quit_confirm_bar(&self) -> Element<'_, Message> {
        let Some(dirty) = self.confirm_quit else {
            return row![].into(); // `view` only calls this while the question is open
        };
        let ui = self.ui_font();
        let t = self.tokens();
        let noun = if dirty == 1 { "document" } else { "documents" };
        let prompt = format!("{dirty} unsaved {noun}.");
        container(
            row![
                text(prompt).font(ui),
                button(text("Save all").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::SaveAll)),
                button(text("Discard all").font(ui))
                    .style(theme::danger(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::DiscardAll)),
                button(text("Cancel").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::QuitChoiceMade(QuitChoice::Cancel)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        )
        .padding(10)
        .style(theme::card(t))
        .into()
    }

    /// The bar that asks "this file is large, open it anyway?" (#102, ADR-0048).
    fn large_open_confirm_bar(&self) -> Element<'_, Message> {
        let Some(pending) = self.confirm_large_open.front() else {
            return row![].into(); // `view` only calls this while a file waits
        };
        let ui = self.ui_font();
        let t = self.tokens();
        let prompt = large_open_prompt(pending, self.confirm_large_open.len() - 1);
        container(
            row![
                // This text is longer than in the other bars, because it names the
                // limit and the cost. It gets the rest of the width and wraps, so that
                // it does not push the buttons out of the window.
                text(prompt).font(ui).width(Fill),
                button(text("Open anyway").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::LargeOpenConfirmed(pending.id)),
                button(text("Cancel").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::LargeOpenCancelled(pending.id)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        )
        .padding(10)
        .style(theme::card(t))
        .into()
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
            DiskStatus::InSync | DiskStatus::Gone { answered: true } => return row![].into(),
            DiskStatus::Gone { answered: false } => row![
                text(format!(
                    "\u{201c}{name}\u{201d} was deleted or moved on disk. Your text is kept here."
                ))
                .font(ui),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::SaveAs),
                button(text("Keep in editor").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::KeepMyChanges(id)),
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
                    .on_press(Message::KeepMyChanges(id)),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::SaveAs),
            ],
            // No unsaved edits: Reload loses nothing, so it is the main button.
            DiskStatus::Modified(_) => row![
                text(format!("\u{201c}{name}\u{201d} changed on disk.")).font(ui),
                button(text("Reload").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::ReloadChangedFile(id)),
                button(text("Keep mine").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::KeepMyChanges(id)),
            ],
        };
        container(inner.spacing(8).align_y(iced::Alignment::Center))
            .padding(10)
            .style(theme::card(t))
            .into()
    }

    /// The bar that asks before a save writes over a file that has changed on disk
    /// since we loaded or saved it (#51, ADR-0130). Overwrite writes anyway, Save As
    /// writes to another file, and Cancel does not write.
    fn overwrite_confirm_bar(&self) -> Element<'_, Message> {
        let Some(pending) = &self.confirm_overwrite else {
            return row![].into(); // `view` only calls this while the question is open
        };
        let ui = self.ui_font();
        let t = self.tokens();
        let prompt = format!(
            "\u{201c}{}\u{201d} changed on disk since you opened it. Overwrite it?",
            pending.title
        );
        container(
            row![
                text(prompt).font(ui),
                button(text("Overwrite").font(ui))
                    .style(theme::danger(t))
                    .on_press(Message::OverwriteConfirmed),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::SaveAs),
                button(text("Cancel").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::OverwriteCancelled),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        )
        .padding(10)
        .style(theme::card(t))
        .into()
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
    /// editor's top left corner. Each button does its action and closes the menu. A
    /// `stack` puts all layers in the same top left corner, so padding moves the card
    /// to its place.
    fn context_menu_card(&self, ui: iced::Font, anchor: Point) -> Element<'_, Message> {
        let t = self.tokens();
        let item = |label: &'static str, msg: Message| {
            button(text(label).font(ui))
                .style(theme::ghost(t))
                .width(Fill)
                .on_press(msg)
        };
        let card = container(
            column![
                item("Cut", Message::ContextCut),
                item("Copy", Message::ContextCopy),
                item("Paste", Message::ContextPaste),
                item("Select All", Message::ContextSelectAll),
            ]
            .spacing(2),
        )
        .padding(4)
        .width(Length::Fixed(160.0))
        .style(theme::card(t));
        // Move the card to the pointer with padding at the top and on the left.
        // `on_move` reports a place inside the editor, so neither is negative. After a
        // click close to the right or the bottom edge, the card can reach beyond it.
        container(card)
            .padding(iced::Padding {
                top: anchor.y,
                left: anchor.x,
                right: 0.0,
                bottom: 0.0,
            })
            .into()
    }

    /// The About panel (#40): the name and version of the app, its licence and the
    /// links of the project. The version is `NOTEPAD_EXTRA_VERSION`, which `build.rs`
    /// takes from `[workspace.package]`, so it needs no network. A link sends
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
                    button(text("Report an issue").font(ui))
                        .style(theme::ghost(t))
                        .on_press(Message::OpenLink(ISSUES_URL.to_string())),
                    button(text("Close").font(ui))
                        .style(theme::accent(t))
                        .on_press(Message::CloseAbout),
                ]
                .spacing(8),
            ]
            .spacing(8),
        )
        .padding(16)
        .style(theme::card(t));
        // In the middle of the window. `view` puts a layer behind it that dims the rest
        // and closes the panel on a click beside it (#40).
        container(card).center(Fill).into()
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
    format_title(doc.title(), doc.dirty())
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

/// Write the settings to their file in the background (#38). They go to a temporary
/// file first, which then takes the place of the real one. So a crash cannot leave half
/// a file, which would reset all settings (#96, ADR-0052).
///
/// [`Message::PreferencesSaved`] always has to come, even if there is no folder
/// for settings or the write has failed (ADR-0051). Without it, no other write would
/// ever start. Only [`Shell::queue_prefs_write`] calls this, so only one write runs at
/// a time.
fn prefs_write_task(prefs: core::Preferences) -> Task<Message> {
    match config_path() {
        Some(path) => {
            let json = prefs.to_json();
            Task::perform(
                async move { core::io::write_file_atomic(&path, &json) },
                |_| Message::PreferencesSaved,
            )
        }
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
    match core::io::read_file(path) {
        Ok(text) => core::Preferences::from_json(&text),
        Err(_) => core::Preferences::default(),
    }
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

    fn paste(s: &str) -> text_editor::Action {
        text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(s.to_string())))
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
        // Without files on the command line, there is just the blank tab (#92).
        let (shell, _) = Shell::boot_with(core::Preferences::default(), Vec::new());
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
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/new.py"),
            result: Ok(DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            }),
        });
        assert_eq!(shell.title, "new.py — Notepad Extra");

        // Another edit brings the marker back, and undoing it takes the marker away
        // again, because that is the saved text. So the title follows `dirty()` both
        // ways.
        let _ = shell.update(Message::Edit(paste("!")));
        assert!(shell.title.starts_with("\u{2022} "));
        let _ = shell.update(Message::Undo);
        assert!(!shell.core.active_doc().dirty());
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/greeting.txt"),
            result: Ok("hello".as_bytes().to_vec()),
        });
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
        // is done (#96, ADR-0052). Nothing runs the `Task`s here, so no real settings
        // file is touched.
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
        let _ = shell.run_effect(Effect::SavePreferences(a));
        assert!(shell.prefs_writing);
        assert!(shell.pending_prefs.is_none());

        // Two more while that runs. They start no write, and only the *latest* is kept.
        let _ = shell.run_effect(Effect::SavePreferences(b));
        let _ = shell.run_effect(Effect::SavePreferences(c.clone()));
        assert_eq!(shell.pending_prefs.as_ref(), Some(&c));

        // The write is done. Now the one that was kept is written, and nothing waits
        // any more.
        let _ = shell.update(Message::PreferencesSaved);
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
        // "•" may be a new string. The `Cow` variant tells which it is.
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/hello.rs"),
            result: Ok("fn main() {}\n".as_bytes().to_vec()),
        });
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/abc\u{2029}\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt"),
            result: Ok(text.as_bytes().to_vec()),
        });
        assert!(shell.error.is_none());
        assert_eq!(shell.core.active_doc().content(), text);
        assert_eq!(shell.active_editor().text(), text);
        let _ui = iced_test::simulator(shell.view());
    }

    #[test]
    fn a_failed_read_surfaces_an_error_without_touching_docs() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/nope"),
            result: Err("boom".to_string()),
        });
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.error.as_deref(), Some("boom"));
    }

    #[test]
    fn a_real_edit_clears_the_error_banner_but_a_cursor_move_does_not() {
        // The error banner covers the status bar. The next *real* edit closes it, so
        // that Ln/Col and the rest are back. Only moving the caret leaves it open (#97
        // item 7).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/nope"),
            result: Err("boom".to_string()),
        });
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/nope"),
            result: Err("boom".to_string()),
        });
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
            Message::ContextMenuDismissed,
            Message::ContextCopy,
            Message::ContextCut,
            Message::ContextPaste,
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
        let _ = shell.update(Message::ContextMenuDismissed);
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
        let _ = shell.update(Message::ContextPasteReady(Some("END".to_string())));
        assert_eq!(shell.active_editor().text().trim_end(), "start END");
        // The core has the same text as the widget. Without that, the paste could not
        // be undone.
        assert_eq!(shell.core.active_doc().content().trim_end(), "start END");

        let before = shell.active_editor().text();
        let _ = shell.update(Message::ContextPasteReady(None));
        let _ = shell.update(Message::ContextPasteReady(Some(String::new())));
        assert_eq!(
            shell.active_editor().text(),
            before,
            "an empty paste is a no-op"
        );
    }

    #[test]
    fn context_cut_deletes_the_selection_while_copy_leaves_it() {
        // Cut deletes the selected text. (It also copies it, but the clipboard is a
        // `Task` that cannot be checked here.) Copy leaves the text alone. If nothing
        // is selected, Cut must do nothing. Above all it must not delete the character
        // at the caret.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keepcut")));

        // Nothing selected: Cut must not change the text.
        let _ = shell.update(Message::ContextCut);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "cut with no selection is a no-op"
        );

        // With a selection, Copy leaves the text as it is.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let _ = shell.update(Message::ContextCopy);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "copy leaves the buffer"
        );

        // With a selection, Cut removes it.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let _ = shell.update(Message::ContextCut);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "cut deletes the selection"
        );
    }

    #[test]
    fn switching_tabs_swaps_the_editor_buffer() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/a.txt"),
            result: Ok("aaa".as_bytes().to_vec()),
        });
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
        shell
            .editors
            .insert(u64::MAX, text_editor::Content::with_text("ghost"));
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
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/new.py"),
            result: Ok(DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            }),
        });
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.core.active_doc().language(), "Python");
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
        let _ = shell.update(Message::TabClosed(0));
        // The tab is still there, and the bar asks first.
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.confirm_close.is_some());
    }

    #[test]
    fn closing_a_clean_tab_removes_it_without_asking() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/a.txt"),
            result: Ok("aaa".as_bytes().to_vec()),
        }); // doc 0, clean
        let _ = shell.update(Message::NewTab); // doc 1, pristine blank, active
        let _ = shell.update(Message::TabClosed(0)); // close the clean loaded tab
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.confirm_close.is_none());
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
        let _ = shell.update(Message::TabClosed(1));
        assert_eq!(shell.core.active, 0, "focus falls back to the survivor");
        assert!(shell.confirm_close.is_none());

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
        let _ = shell.update(Message::TabClosed(0));
        assert!(shell.confirm_close.is_some());
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Cancel,
        });
        assert!(shell.confirm_close.is_none());
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.core.active_doc().dirty());
        assert_eq!(shell.active_editor().text().trim_end(), "stay");
    }

    #[test]
    fn discarding_via_the_shell_removes_the_tab_and_resyncs_the_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/keep.txt"),
            result: Ok("keep".as_bytes().to_vec()),
        }); // doc 0, clean
        let _ = shell.update(Message::NewTab); // doc 1, active
        let _ = shell.update(Message::Edit(paste("throwaway"))); // doc 1 dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::TabClosed(1)); // asks
        assert!(shell.confirm_close.is_some());
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Discard,
        });
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.confirm_close.is_none());
        // The editor now shows the document that is left.
        assert_eq!(shell.active_editor().text().trim_end(), "keep");
    }

    #[test]
    fn saving_via_the_shell_closes_the_tab_after_the_write_lands() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/doc.txt"),
            result: Ok("orig".as_bytes().to_vec()),
        }); // doc 0, clean, titled
        let _ = shell.update(Message::NewTab); // doc 1 (blank), active
        let _ = shell.update(Message::Edit(paste("second"))); // doc 1 content
        let _ = shell.update(Message::TabSelected(0)); // focus doc 0
        let _ = shell.update(Message::Edit(paste("edited"))); // doc 0 dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::TabClosed(0)); // asks
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        });
        // The tab stays open until the write has finished.
        assert_eq!(shell.core.docs.len(), 2);
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/doc.txt"),
            result: Ok(DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            }),
        });
        assert_eq!(shell.core.docs.len(), 1);
        // The editor now shows the second tab, the one that is left.
        assert_eq!(shell.active_editor().text().trim_end(), "second");
    }

    #[test]
    fn cancelling_the_save_picker_during_close_does_not_close_later() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("scratch"))); // untitled, dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::TabClosed(0)); // asks
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        }); // → save picker
        let _ = shell.update(Message::SavePicked { id, path: None }); // user cancels
        assert_eq!(shell.core.docs.len(), 1); // still open
        // A later save of the same tab must not close it by surprise.
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/x.txt"),
            result: Ok(DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            }),
        });
        assert_eq!(shell.core.docs.len(), 1);
    }

    // ---- Opening large files (#102) ----
    // These test that the app asks first (ADR-0048). They must never let a huge text
    // reach the editor: shaping about 200,000 lines takes about 65 s in a debug build
    // (#102), and 50,000 lines a quarter of that. So loading is tested with a small
    // text that waits, and asking with a big one that is only counted, never shaped.

    /// A text of `lines` lines, each `line_bytes` bytes long including its `\n`.
    fn lines_of(lines: usize, line_bytes: usize) -> String {
        format!("{}\n", "a".repeat(line_bytes - 1)).repeat(lines)
    }

    /// What the scan returns for a text of `lines` lines, if no line is long only
    /// because of `\r`.
    fn scan(lines: usize) -> LargeFileScan {
        LargeFileScan {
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/huge.log"),
            result: Ok(big.into_bytes()),
        });
        // The text waits for the answer. Nothing is loaded or shaped.
        let pending = shell
            .confirm_large_open
            .front()
            .expect("a many-line file arms the confirm bar");
        assert_eq!(pending.scan.lines, LARGE_FILE_LINES);
        assert_eq!(
            large_open_prompt(pending, 0),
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/wide.csv"),
            result: Ok(wide.into_bytes()),
        });
        let pending = shell
            .confirm_large_open
            .front()
            .expect("a many-megabyte file arms the confirm bar");
        assert_eq!(pending.scan.lines, 40_000);
        assert!(
            pending.scan.lines < LARGE_FILE_LINES,
            "the line gate did not trip"
        );
        assert_eq!(
            large_open_prompt(pending, 0),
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/oneline.txt"),
            result: Ok(long.into_bytes()),
        });
        let pending = shell
            .confirm_large_open
            .front()
            .expect("an enormous single line arms the confirm bar");
        assert_eq!(pending.scan.lines, 1);
        assert_eq!(
            large_open_prompt(pending, 0),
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
            Some(scan(LARGE_FILE_LINES))
        );

        // The missing bytes on the last line, which is still short, and as many lines
        // as before. This reaches the limit for the size.
        let pad = LARGE_FILE_BYTES - under.len();
        assert!(pad + line_bytes < LARGE_FILE_LINE_BYTES);
        let heavier = format!("{}{}\n", &under[..under.len() - 1], "b".repeat(pad));
        assert_eq!(heavier.len(), LARGE_FILE_BYTES);
        assert_eq!(heavier.lines().count(), under_lines);
        assert_eq!(large_file_scan(&heavier), Some(scan(under_lines)));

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
        assert_eq!(large_file_scan(&stretched), Some(scan(under_lines - 2_999)));
    }

    #[test]
    fn an_ordinary_file_opens_without_asking() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/small.txt"),
            result: Ok("just a few lines\nnothing huge\n".as_bytes().to_vec()),
        });
        assert!(
            shell.confirm_large_open.is_empty(),
            "no prompt for a small file"
        );
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "just a few lines\nnothing huge"
        );
    }

    #[test]
    fn confirming_a_large_open_loads_the_stashed_buffer() {
        // This only tests the answer. The text that waits is a *small* one, because it
        // is really loaded and shaped here. It stands for a huge one.
        let (mut shell, _) = Shell::new();
        shell.confirm_large_open.push_back(PendingLargeOpen {
            id: 0,
            path: PathBuf::from("/tmp/huge.log"),
            content: "loaded at last".to_string(),
            encoding: core::FileEncoding::default(),
            scan: scan(LARGE_FILE_LINES),
            disk: None,
        });
        let _ = shell.update(Message::LargeOpenConfirmed(front_id(&shell)));
        assert!(
            shell.confirm_large_open.is_empty(),
            "confirming clears the bar"
        );
        assert_eq!(shell.active_editor().text().trim_end(), "loaded at last");
        assert_eq!(shell.core.active_doc().title(), "huge.log");
    }

    #[test]
    fn cancelling_a_large_open_loads_nothing() {
        let (mut shell, _) = Shell::new();
        shell.confirm_large_open.push_back(PendingLargeOpen {
            id: 0,
            path: PathBuf::from("/tmp/huge.log"),
            content: "never loaded".to_string(),
            encoding: core::FileEncoding::default(),
            scan: scan(LARGE_FILE_LINES),
            disk: None,
        });
        let _ = shell.update(Message::LargeOpenCancelled(front_id(&shell)));
        assert!(
            shell.confirm_large_open.is_empty(),
            "cancelling clears the bar"
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "nothing was loaded"
        );
    }

    /// Reads a file at `path` that is over a limit, with the text `big`. The text is
    /// only counted and never shaped, unless the test then opens the file.
    fn read_gated(shell: &mut Shell, path: &str, big: String) {
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from(path),
            result: Ok(big.into_bytes()),
        });
    }

    /// The id of the file that the large-file bar shows, which is the one its buttons
    /// answer for.
    fn front_id(shell: &Shell) -> u64 {
        shell
            .confirm_large_open
            .front()
            .expect("a file is waiting")
            .id
    }

    /// The files that wait for an answer, in their order.
    fn queued(shell: &Shell) -> Vec<&Path> {
        shell
            .confirm_large_open
            .iter()
            .map(|p| p.path.as_path())
            .collect()
    }

    #[test]
    fn a_second_gated_file_waits_behind_the_first_instead_of_replacing_it() {
        // Two large files that come together, from one drop or from the command line.
        // The second one must not take the place of the first, because then the first
        // would neither open nor be mentioned (#148).
        let (mut shell, _) = Shell::new();
        read_gated(&mut shell, "/tmp/many.log", "x\n".repeat(LARGE_FILE_LINES));
        read_gated(
            &mut shell,
            "/tmp/wide.txt",
            "a".repeat(LARGE_FILE_LINE_BYTES),
        );
        assert_eq!(
            queued(&shell),
            [Path::new("/tmp/many.log"), Path::new("/tmp/wide.txt")]
        );

        // Cancel drops only the first file. The second one gets the bar.
        let _ = shell.update(Message::LargeOpenCancelled(front_id(&shell)));
        assert_eq!(queued(&shell), [Path::new("/tmp/wide.txt")]);
        assert_eq!(shell.core.docs.len(), 1, "nothing was opened");
        let _ = shell.view(); // the bar can be built for the second file

        // Now the second file is opened. The first was never loaded.
        let _ = shell.update(Message::LargeOpenConfirmed(front_id(&shell)));
        assert!(shell.confirm_large_open.is_empty());
        assert_eq!(shell.core.active_doc().title(), "wide.txt");
        assert_eq!(shell.core.docs.len(), 1, "it reused the blank tab");
    }

    #[test]
    fn opening_one_gated_file_still_offers_the_next() {
        let (mut shell, _) = Shell::new();
        read_gated(
            &mut shell,
            "/tmp/wide.txt",
            "a".repeat(LARGE_FILE_LINE_BYTES),
        );
        read_gated(&mut shell, "/tmp/many.log", "x\n".repeat(LARGE_FILE_LINES));
        let _ = shell.update(Message::LargeOpenConfirmed(front_id(&shell)));
        assert_eq!(shell.core.active_doc().title(), "wide.txt");
        assert_eq!(
            queued(&shell),
            [Path::new("/tmp/many.log")],
            "the second file is still offered after the first opens"
        );
        let _ = shell.update(Message::LargeOpenCancelled(front_id(&shell)));
        assert!(shell.confirm_large_open.is_empty());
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
            assert_eq!(
                large_file_scan(&line.repeat(LARGE_FILE_LINES)),
                Some(scan(LARGE_FILE_LINES)),
                "{ending:?}: a final line ending does not start another line"
            );
            assert_eq!(
                large_file_scan(&format!("{}x", line.repeat(LARGE_FILE_LINES - 1))),
                Some(scan(LARGE_FILE_LINES)),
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
        assert_eq!(
            large_file_scan(&pair.repeat(LARGE_FILE_LINES / 2)),
            Some(scan(LARGE_FILE_LINES))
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
        read_gated(&mut shell, "/tmp/mac.txt", mac);
        let pending = shell.confirm_large_open.front().expect("gated");
        assert_eq!(pending.scan.lines, LARGE_FILE_LINES);
        assert_eq!(
            large_open_prompt(pending, 0),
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
        read_gated(&mut shell, "/tmp/mac.txt", mac);
        let pending = shell.confirm_large_open.front().expect("gated");
        assert_eq!(pending.scan.lines, 45_000);
        assert!(pending.scan.cr_joined);
        assert_eq!(
            large_open_prompt(pending, 0),
            "\u{201c}mac.txt\u{201d} uses classic Mac OS (CR) line endings, which are edited \
             as one very long line. Opening it may take a while and, for the largest files, \
             use several GB of memory."
        );
        let _ = shell.view(); // the bar can be built, here with the CR text
    }

    #[test]
    fn an_answer_for_a_file_the_bar_no_longer_shows_is_ignored() {
        // An answer carries the id of the file that the bar showed (#148). A click made
        // while the first file loads arrives when the bar already shows the second one,
        // in the same place and with the same buttons. It must not answer for the
        // second file.
        let (mut shell, _) = Shell::new();
        let long = "a".repeat(LARGE_FILE_LINE_BYTES);
        read_gated(&mut shell, "/tmp/first.txt", long.clone());
        read_gated(&mut shell, "/tmp/second.txt", long);
        let first = front_id(&shell);
        let _ = shell.update(Message::LargeOpenConfirmed(first));
        assert_eq!(shell.core.active_doc().title(), "first.txt");

        // The same click again, and then a late Cancel. Both name the first file.
        let _ = shell.update(Message::LargeOpenConfirmed(first));
        let _ = shell.update(Message::LargeOpenCancelled(first));
        assert_eq!(queued(&shell), [Path::new("/tmp/second.txt")]);
        assert_eq!(shell.core.docs.len(), 1, "the second file was not opened");

        let _ = shell.update(Message::LargeOpenCancelled(front_id(&shell)));
        assert!(shell.confirm_large_open.is_empty());
    }

    #[test]
    fn the_prompt_says_how_many_more_large_files_are_waiting() {
        // The bar comes back for each waiting file. The first one says so, so that this
        // surprises nobody (#148).
        let pending = PendingLargeOpen {
            id: 0,
            path: PathBuf::from("/tmp/huge.log"),
            content: String::new(),
            encoding: core::FileEncoding::default(),
            scan: scan(LARGE_FILE_LINES),
            disk: None,
        };
        let base = "\u{201c}huge.log\u{201d} has 50000 lines (0.0 MiB). Opening it may take a \
                    while and, for the largest files, use several GB of memory.";
        assert_eq!(large_open_prompt(&pending, 0), base);
        assert_eq!(
            large_open_prompt(&pending, 1),
            format!("{base} 1 more large file is waiting.")
        );
        assert_eq!(
            large_open_prompt(&pending, 2),
            format!("{base} 2 more large files are waiting.")
        );
    }

    #[test]
    fn a_cr_joined_file_over_the_size_gate_still_warns_about_the_long_line() {
        // 42,000 lines of 200 bytes that end in a lone `\r`: below the limit for the
        // lines, over the one for the size, and a single line of 8 MB for the core. The
        // prompt begins with the size, but it also has to name the line endings,
        // because they are what makes every key press slow.
        let (mut shell, _) = Shell::new();
        read_gated(
            &mut shell,
            "/tmp/mac.txt",
            format!("{}\r", "a".repeat(199)).repeat(42_000),
        );
        let pending = shell.confirm_large_open.front().expect("gated");
        assert_eq!(pending.scan.lines, 42_000);
        assert_eq!(
            large_open_prompt(pending, 0),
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
                lines: 2,
                cr_joined: true,
            })
        );
        // A line that is long on screen as well stays "a very long line", even if there
        // are lone `\r`s elsewhere in the file.
        let long = "c".repeat(LARGE_FILE_LINE_BYTES);
        assert_eq!(large_file_scan(&format!("a\rb\n{long}")), Some(scan(3)));
        assert_eq!(large_file_scan(&format!("a\r{long}")), Some(scan(2)));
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
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;
        let close = iced::Event::Window(iced::window::Event::CloseRequested);
        assert!(matches!(
            on_window_event(close, status, id),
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
        let _ = shell.update(Message::QuitRequested);
        // The app stays open. The quit bar shows, with the number of unsaved documents.
        assert_eq!(shell.confirm_quit, Some(1));
        assert_eq!(shell.core.docs.len(), 1);
        let _ = shell.view(); // the quit bar can be built
    }

    #[test]
    fn quitting_clean_exits_without_a_prompt() {
        // Without unsaved changes, the app quits at once and shows no bar. The core
        // returns `Quit`, and `run_effect` closes the window. A test without a window
        // cannot see that, so this checks that nothing *asks*, which is the difference
        // between a clean tab and a changed one.
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.active_doc().dirty());
        let _ = shell.update(Message::QuitRequested);
        assert!(
            shell.confirm_quit.is_none(),
            "a clean quit raises no prompt"
        );
    }

    #[test]
    fn the_quit_bar_counts_every_unsaved_document() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one"))); // doc 0 dirty
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("two"))); // doc 1 dirty
        let _ = shell.update(Message::QuitRequested);
        assert_eq!(shell.confirm_quit, Some(2), "both unsaved docs are counted");
        let _ = shell.view();
    }

    #[test]
    fn cancelling_quit_keeps_the_app_and_clears_the_prompt() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("stay")));
        let _ = shell.update(Message::QuitRequested);
        assert!(shell.confirm_quit.is_some());
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::Cancel));
        assert!(shell.confirm_quit.is_none());
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.core.active_doc().dirty(), "the doc keeps its changes");
        assert_eq!(shell.active_editor().text().trim_end(), "stay");
    }

    #[test]
    fn discarding_all_on_quit_dismisses_the_prompt() {
        // Discard all closes the bar and sends the core a `QuitDiscardAll`. It returns
        // `Quit`, which closes the window. A test without a window cannot see that, so
        // this checks that the bar is gone and that nothing panics on the way.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("throwaway")));
        let _ = shell.update(Message::QuitRequested);
        assert!(shell.confirm_quit.is_some());
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::DiscardAll));
        assert!(shell.confirm_quit.is_none());
    }

    #[test]
    fn saving_all_on_quit_writes_each_dirty_doc() {
        // Save all closes the bar and starts the writes. When a write is done, which
        // the test has to report itself, the document counts as saved. The core's tests
        // cover the `Quit` at the end.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/doc.txt"),
            result: Ok("orig".as_bytes().to_vec()),
        }); // doc 0: clean, titled
        let _ = shell.update(Message::Edit(paste("edited"))); // doc 0 dirty
        let id = shell.core.active_doc().id;

        let _ = shell.update(Message::QuitRequested);
        assert_eq!(shell.confirm_quit, Some(1));
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        assert!(shell.confirm_quit.is_none());

        // No write runs in this test, so report its result here, as the app would get
        // it.
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/doc.txt"),
            result: Ok(DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            }),
        });
        assert!(
            !shell.core.active_doc().dirty(),
            "the save-all write landed and cleaned the doc"
        );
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
        let _ = shell.update(Message::SavePicked { id, path: None }); // user cancels
        assert_eq!(shell.core.docs.len(), 1, "still open");
        assert!(shell.core.active_doc().dirty(), "the changes are kept");
        // A later save of the same tab must not end the app by surprise.
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/x.txt"),
            result: Ok(DiskMeta {
                modified: None,
                len: 0,
                hash: 0,
            }),
        });
        assert_eq!(shell.core.docs.len(), 1);
    }

    #[test]
    fn the_quit_effect_issues_an_exit_without_panicking() {
        // The `Quit` effect returns the task that closes the window. That task cannot
        // run without a window, but this at least runs the code that makes it
        // (`request_exit`).
        let (mut shell, _) = Shell::new();
        let _ = shell.run_effect(Effect::Quit);
        // Without this, `run` would take the end for a lost connection (#187).
        assert!(EXIT_REQUESTED.load(Ordering::Relaxed));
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
        assert_eq!(shell.core.active_doc().content(), "a\nb");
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

    #[test]
    fn status_reflects_language_eol_and_encoding_after_load() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.rs"),
            result: Ok("fn main() {}\r\nok\r\n".as_bytes().to_vec()),
        });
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/u16.txt"),
            result: Ok(bytes),
        });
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/win.txt"),
            result: Ok(bytes),
        });
        assert!(
            shell.error.is_none(),
            "a non-UTF-8 file opens, never errors"
        );
        assert!(!shell.core.active_doc().content().is_empty());
    }

    #[test]
    fn reloading_bytes_redecodes_the_active_tab_under_the_chosen_encoding() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.txt"),
            result: Ok("plain".as_bytes().to_vec()),
        });
        let id = shell.core.active_doc().id;
        // A reopen as Windows-1252, where 0x97 is the long dash. `FileReloaded` decodes
        // the bytes in that encoding and replaces the text.
        let _ = shell.update(Message::FileReloaded {
            id,
            encoding: core::FileEncoding::from_label("Windows-1252").unwrap(),
            result: Ok(vec![b'a', 0x97, b'b']),
        });
        assert_eq!(shell.core.active_doc().content(), "a—b");
        assert_eq!(shell.status().encoding, "Windows-1252");
    }

    // ---- Edits by the core, made in the buffer in place (#137) ----

    /// A buffer that holds `text`, with the caret at `caret` and, if there is an
    /// `anchor`, a selection that starts there.
    fn buffer_at(
        text: &str,
        caret: (usize, usize),
        anchor: Option<(usize, usize)>,
    ) -> text_editor::Content {
        let mut content = text_editor::Content::with_text(text);
        let pos = |(line, column)| Position { line, column };
        content.move_to(Cursor {
            position: pos(caret),
            selection: anchor.map(pos),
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
            let mut content = text_editor::Content::with_text(text);
            let (line, column) = core::find::line_col_of(&expected, edit.at);
            let start = Position { line, column };
            let removed_end = end_of(start, &edit.removed);
            splice_buffer(&mut content, start, removed_end, edit.inserted.clone());
            assert_eq!(content.text(), expected, "{edit:?} on {text:?}");
        }
    }

    #[test]
    fn splicing_an_edit_keeps_the_caret_where_it_was_relative_to_the_text() {
        // An edit somewhere else must leave the user's caret and selection at the same
        // place in the text. Replace-all and text operations on the whole document send
        // no reveal, so this is where the caret, and with it the view, ends up.
        let text = "abc\ndef\nghi";
        // "bc\nd" at (0, 1) becomes "XY", which gives "aXYef\nghi".
        let check = |caret, anchor, want: ((usize, usize), Option<(usize, usize)>)| {
            let mut content = buffer_at(text, caret, anchor);
            let at = |line, column| Position { line, column };
            splice_buffer(&mut content, at(0, 1), at(1, 1), "XY".to_string());
            assert_eq!(
                caret_of(&content),
                want,
                "caret {caret:?} anchor {anchor:?}"
            );
        };
        // Before the edit: nothing moves.
        check((0, 0), None, ((0, 0), None));
        check((0, 1), None, ((0, 1), None)); // right at its start
        // Inside the replaced text: goes to the end of the inserted text.
        check((0, 2), None, ((0, 3), None));
        check((1, 0), None, ((0, 3), None));
        // At its end or after it on the same line: moves along with the text.
        check((1, 1), None, ((0, 3), None)); // right at its end
        check((1, 3), None, ((0, 5), None));
        // On a later line: only the line number moves.
        check((2, 2), None, ((1, 2), None));
        // A selection: both ends move like that.
        check((2, 3), Some((0, 0)), ((1, 3), Some((0, 0))));
    }

    #[test]
    fn splicing_an_edit_drops_a_word_or_line_selection_instead_of_leaving_an_empty_one() {
        // A selection from a double or triple click reports the clicked place as both
        // the caret and the anchor. Put back like that, it would be an empty selection,
        // and the next Backspace would delete nothing. Replace-all and text operations
        // on the whole document send no reveal, so the user would be left with it.
        for select in [
            text_editor::Action::SelectWord,
            text_editor::Action::SelectLine,
        ] {
            let mut content = buffer_at("foo bar\nbaz", (0, 1), None);
            content.perform(select.clone());
            assert!(content.selection().is_some_and(|s| s.starts_with("foo")));
            let at = |line, column| Position { line, column };
            splice_buffer(&mut content, at(1, 0), at(1, 3), "BAZ".to_string());
            assert_eq!(caret_of(&content), ((0, 1), None), "{select:?}");
            content.perform(text_editor::Action::Edit(text_editor::Edit::Backspace));
            assert_eq!(content.text(), "oo bar\nBAZ", "{select:?}");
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
            let mut content = text_editor::Content::with_text(text);
            let (start, removed_end, inserted) = cr_edit_span(&content, &expected, edit.clone());
            splice_buffer(&mut content, start, removed_end, inserted);
            assert_eq!(content.text(), expected, "{edit:?} on {text:?}");
        }

        // The buffer's lines depend on how the text was typed, and not only on the
        // text. Enter at the start of "b" leaves `\r` and `\n` as two line endings. So
        // offset 2 begins a line here. If the buffer were built from "a\r\nb", offset 2
        // would be inside one `\r\n`.
        let mut content = buffer_at("a\rb", (1, 0), None);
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
        // The edit in place (#137) works for text with a `\r` too (#153). Replace-all
        // sends no reveal, so the caret keeps its place in the text. A buffer that is
        // built again would have it at the top.
        for (text, query, replacement, replaced, caret_after) in [
            ("one\rtwo\nthree", "three", "3", "one\rtwo\n3", (2, 1)),
            ("one\r\ntwo", "\n", " ", "one\r two", (1, 4)),
            // This leaves no `\r` in the document. The edit is still made in place.
            ("one\r\ntwo", "\r", "", "one\ntwo", (1, 3)),
        ] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste(text)));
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/classic-mac.txt"),
            result: Ok(b"one\rtwo\rthree".to_vec()),
        });
        assert_eq!(shell.active_editor().line_count(), 3);
        shell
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
        // Go to line 2 of "a\n\rb". For the core, line 2 begins between the `\n` and
        // the `\r` of one `\n\r`, where the caret cannot be. A caret goes forward, to
        // the line that begins there (#153).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("a\n\rb")));
        assert_eq!(shell.active_editor().line_count(), 2);
        let _ = shell.update(Message::GoToInputChanged("2".into()));
        let _ = shell.update(Message::GoToSubmit);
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
        let _ = shell.update(Message::Edit(paste("one\r\ntwo")));
        let _ = shell.update(Message::FindQueryChanged("\n".into()));
        let _ = shell.update(Message::FindNext);
        assert_eq!(caret_of(shell.active_editor()), ((1, 0), Some((0, 3))));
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
        // Cost pin (#137). When the buffer is built again, cosmic-text shapes every
        // line for each undo. That took about 1.1 s per Ctrl+Z, for 20,000 lines in a
        // release build and for 10,000 lines in this debug one. The 200 steps below
        // took 218 s that way and take about 1.3 s in place. The bound is about ten
        // times away from both.
        let text: String = (0..10_000).map(|i| format!("line number {i}\n")).collect();
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/ten-thousand.txt"),
            result: Ok(text.into_bytes()),
        });
        let _ = shell.update(Message::Edit(paste("edited ")));
        let started = std::time::Instant::now();
        for _ in 0..100 {
            let _ = shell.update(Message::Undo);
            let _ = shell.update(Message::Redo);
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(20),
            "100 undo/redo round trips took {elapsed:?}"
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
        use super::*;
        use proptest::prelude::*;

        #[derive(Debug, Clone)]
        enum Op {
            Type(String),
            Move(text_editor::Motion),
            Select(text_editor::Motion),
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
            ]
        }

        fn run(shell: &mut Shell, op: Op) {
            let messages = match op {
                Op::Type(s) => vec![Message::Edit(paste(&s))],
                Op::Move(m) => vec![Message::Edit(text_editor::Action::Move(m))],
                Op::Select(m) => vec![Message::Edit(text_editor::Action::Select(m))],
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
            };
            for message in messages {
                let _ = shell.update(message);
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]
            #[test]
            fn the_buffer_always_holds_the_documents_text(ops in prop::collection::vec(op(), 1..24)) {
                let (mut shell, _) = Shell::new();
                for op in ops {
                    let shown = format!("{op:?}");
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
                    prop_assert_eq!(
                        editor_position(doc, editor, offset, Round::Forward),
                        caret,
                        "after {}", shown
                    );
                }
            }
        }
    }

    /// The result of a reload or a reopen for tab `id`, as the reading in the
    /// background delivers it.
    fn reload_result(id: TabId, bytes: &str, disk: bool) -> Message {
        let encoding = core::FileEncoding::default();
        let result = Ok(bytes.as_bytes().to_vec());
        if disk {
            Message::DiskReloaded {
                id,
                encoding,
                result,
            }
        } else {
            Message::FileReloaded {
                id,
                encoding,
                result,
            }
        }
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
            let _ = shell.update(Message::FileRead {
                path: PathBuf::from("/tmp/a.txt"),
                result: Ok(b"old a".to_vec()),
            });
            let a = shell.core.active_doc().id;
            let _ = shell.update(Message::NewTab);
            let _ = shell.update(Message::Edit(paste("bbb\nccc")));
            let b_caret = shell.active_editor().cursor().position;
            assert_eq!((b_caret.line, b_caret.column), (1, 3));

            let _ = shell.update(reload_result(a, "new a", disk));
            assert_eq!(shell.core.docs[0].content(), "new a", "disk = {disk}");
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
    fn a_reload_for_a_tab_closed_meanwhile_touches_no_buffer() {
        // The tab was closed before its file arrived. The core ignores the file, and no
        // buffer is built for it or in place of another.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/a.txt"),
            result: Ok(b"a".to_vec()),
        });
        let a = shell.core.active_doc().id;
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("b")));
        let _ = shell.update(Message::TabClosed(0));
        assert_eq!(shell.core.docs.len(), 1);
        let caret = shell.active_editor().cursor().position;
        assert_eq!((caret.line, caret.column), (0, 1));
        let _ = shell.update(reload_result(a, "late", true));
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

    #[test]
    fn reloading_bytes_invalid_in_the_chosen_encoding_is_blocked() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.txt"),
            result: Ok("plain".as_bytes().to_vec()),
        });
        let id = shell.core.active_doc().id;
        // A reopen as UTF-16 LE with an odd number of bytes, which cannot be valid.
        // `decode_strict_owned` refuses them, so the banner says so and the buffer
        // stays as it is. A save that would lose characters is stopped in the same way.
        let _ = shell.update(Message::FileReloaded {
            id,
            encoding: core::FileEncoding::from_label("UTF-16 LE").unwrap(),
            result: Ok(vec![0x00, 0x01, 0x02]),
        });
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
        let _ = shell.update(Message::SetEncoding("nonsense".to_string()));
        assert_eq!(shell.status().encoding, "UTF-8");
        assert!(!shell.core.active_doc().dirty());
    }

    // ---- Language selection (#32) ----

    #[test]
    fn set_language_message_pins_then_reverts_and_status_follows() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.rs"),
            result: Ok("fn main() {}\n".as_bytes().to_vec()),
        });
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/Cargo.toml"),
            result: Ok("[package]\nname = \"x\"\n".as_bytes().to_vec()),
        });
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
    fn updates_flip_the_repaint_nudge_except_cursor_tracking() {
        // Every message flips the nudge, which makes that frame redraw the whole
        // window. The exceptions are pointer movements and resizing (ADR-0072).
        let (mut shell, _) = Shell::new();
        let base = shell.repaint_nudge;

        // Opening a file flips it.
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.rs"),
            result: Ok("fn main() {}\n".as_bytes().to_vec()),
        });
        assert_ne!(
            shell.repaint_nudge, base,
            "opening a file must flip the nudge"
        );
        let after_open = shell.repaint_nudge;

        // So does a message that has nothing to do with the file or its language.
        let _ = shell.update(Message::ToggleWordWrap);
        assert_ne!(
            shell.repaint_nudge, after_open,
            "every painting update must flip the nudge, not just language changes"
        );
        let after_toggle = shell.repaint_nudge;

        // A movement of the pointer changes nothing on screen and comes all the time,
        // so it must *not* flip the nudge (#97 item 3, ADR-0072). It cannot move the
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
            "cursor tracking must not flip the nudge"
        );
        assert_eq!(
            shell.status(),
            &cached,
            "cursor tracking must not refresh the readouts"
        );

        // Choosing a language flips the nudge again, and refreshes the readouts with
        // the caret as it is now.
        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_ne!(shell.repaint_nudge, after_toggle);
        assert_eq!(
            (shell.status().column, shell.status().language),
            (4, "Python"),
            "a painting update refreshes the readouts"
        );

        // The nudged background is a different colour, so `present` in iced sees a
        // change and redraws the whole window.
        let plain = Shell {
            repaint_nudge: false,
            ..Shell::new().0
        }
        .app_style(&iced::Theme::Light);
        let nudged = Shell {
            repaint_nudge: true,
            ..Shell::new().0
        }
        .app_style(&iced::Theme::Light);
        assert_ne!(
            plain.background_color, nudged.background_color,
            "the nudge must change the clear colour"
        );
    }

    #[test]
    fn plain_text_selection_disables_highlighting_label() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.rs"),
            result: Ok("fn main() {}\n".as_bytes().to_vec()),
        });
        let _ = shell.update(Message::SetLanguage(notepad_syntax::PLAIN_TEXT.to_string()));
        assert_eq!(shell.core.active_doc().language(), "Plain Text");
    }

    #[test]
    fn selecting_a_group_header_is_inert() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.rs"),
            result: Ok("code".as_bytes().to_vec()),
        });
        let _ = shell.update(Message::SetLanguage(group_header("Popular")));
        assert_eq!(
            shell.core.active_doc().language(),
            "Rust",
            "a separator must not change the language"
        );
        assert_eq!(shell.core.active_doc().manual_lang, None);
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
        // The picker and `textop_from_label` must agree: every entry that is not a
        // heading gives a `TextOp`, and every heading gives `None`.
        for label in textop_options() {
            if is_group_header(label) {
                assert!(
                    textop_from_label(label).is_none(),
                    "header should be inert: {label:?}"
                );
            } else {
                assert!(
                    textop_from_label(label).is_some(),
                    "action label has no op: {label:?}"
                );
            }
        }
        // An unknown label does nothing and does not panic.
        assert!(textop_from_label("not a real op").is_none());
        // One label as an example, with the operation that belongs to it.
        assert_eq!(
            textop_from_label("Sort Lines A→Z"),
            Some(core::TextOp::SortLines {
                descending: false,
                case_insensitive: false,
            })
        );
    }

    #[test]
    fn zoom_messages_change_the_core_font_size_without_touching_the_buffer() {
        // Zooming only changes the font size in the core (#35). The editor buffer must
        // not be built again or emptied, so text that was typed is still there
        // afterwards.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        let base = shell.core.font_size();

        let _ = shell.update(Message::ZoomIn);
        assert_eq!(shell.core.font_size(), base + 1);
        let _ = shell.update(Message::ZoomReset);
        assert_eq!(shell.core.font_size(), core::State::DEFAULT_FONT_SIZE);

        // The text and the dirty flag are as before.
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn wrap_toggle_flips_core_state_without_touching_the_buffer() {
        // The Wrap button only changes the setting in the core (#34). As with zooming,
        // the text that was typed has to stay.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(!shell.core.word_wrap(), "starts off");

        let _ = shell.update(Message::ToggleWordWrap);
        assert!(shell.core.word_wrap());
        let _ = shell.update(Message::ToggleWordWrap);
        assert!(!shell.core.word_wrap());

        // The text and the dirty flag are as before, and the view can be built with and
        // without word wrap.
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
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
        assert!(shell.core.show_line_numbers(), "starts on");

        let _ = shell.update(Message::ToggleLineNumbers);
        assert!(!shell.core.show_line_numbers());
        let _ = shell.view(); // the view without line numbers can be built
        let _ = shell.update(Message::ToggleLineNumbers);
        assert!(shell.core.show_line_numbers());
        let _ = shell.view(); // the view with line numbers can be built

        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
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

        assert_eq!(shell.core.theme(), core::ThemeMode::Light, "starts light");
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
        assert_eq!(shell.core.theme(), core::ThemeMode::Dark);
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
        assert_eq!(shell.core.theme(), core::ThemeMode::Light);
        assert_eq!(shell.theme().palette().background, theme::LIGHT.app_bg);

        // The text and the dirty flag are as before.
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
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

        // Session 1: the user changes the zoom, the word wrap and the fonts. They are
        // saved as `Effect::SavePreferences` does it, with the same JSON.
        let (mut session1, _) = Shell::new();
        let _ = session1.update(Message::ToggleWordWrap);
        let _ = session1.update(Message::ZoomIn);
        let _ = session1.update(Message::ZoomIn);
        let _ = session1.update(Message::SetEditorFont("Fira Code".into()));
        let _ = session1.update(Message::SetUiFont("Inter".into()));
        let saved_size = session1.core.font_size();
        assert_ne!(
            saved_size,
            core::State::DEFAULT_FONT_SIZE,
            "zoom actually moved"
        );
        core::io::write_file(&path, &session1.core.preferences().to_json())
            .expect("persist preferences");

        // Session 2, after the "restart": a new shell loads that file as `boot_with`
        // does, and has to have the saved settings, not the defaults.
        let (mut session2, _) = Shell::new();
        session2
            .core
            .apply_preferences(&load_preferences_from(&path));
        assert_eq!(session2.core.font_size(), saved_size, "zoom restored");
        assert!(session2.core.word_wrap(), "word-wrap restored");
        assert_eq!(
            session2.core.editor_font(),
            "Fira Code",
            "editor font restored"
        );
        assert_eq!(session2.core.ui_font(), "Inter", "UI font restored");
    }

    #[test]
    fn font_pickers_change_the_core_fonts_independently() {
        // Each picker changes its own setting and leaves the other alone. Both start
        // with the built-in font.
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.editor_font(), fonts::BUNDLED_FAMILY);
        assert_eq!(shell.core.ui_font(), fonts::BUNDLED_FAMILY);

        let _ = shell.update(Message::SetEditorFont("Iosevka".into()));
        assert_eq!(shell.core.editor_font(), "Iosevka");
        assert_eq!(
            shell.core.ui_font(),
            fonts::BUNDLED_FAMILY,
            "UI font untouched by the editor picker"
        );

        let _ = shell.update(Message::SetUiFont("Noto Sans".into()));
        assert_eq!(shell.core.ui_font(), "Noto Sans");
        assert_eq!(shell.core.editor_font(), "Iosevka", "editor font untouched");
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
        assert_eq!(shell.core.font_size(), core::State::DEFAULT_FONT_SIZE);
        assert!(!shell.core.word_wrap());
    }

    #[test]
    fn a_corrupt_config_loads_defaults_without_panicking() {
        // A broken settings file, for example one that was cut off, must not keep the
        // app from starting. It starts with the defaults.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        core::io::write_file(&path, "{ this is not valid json").expect("write junk");

        let (mut shell, _) = Shell::new();
        shell.core.apply_preferences(&load_preferences_from(&path));
        assert_eq!(shell.core.font_size(), core::State::DEFAULT_FONT_SIZE);
        assert!(!shell.core.word_wrap());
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

    // ---- Keyboard shortcuts (#39) ----

    use iced::keyboard::key::Named;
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

    /// A [`text_editor::KeyPress`] with `key` and `modifiers`, as the widget gives it
    /// to [`editor_key_binding`]. `focused` says whether the editor has the focus,
    /// which that function looks at.
    fn key_press(key: Key, modifiers: Modifiers, focused: bool) -> text_editor::KeyPress {
        // When a character is really typed, `text` holds it, and the widget makes its
        // `Insert` from that. So fill it in here too.
        let text = match &key {
            Key::Character(c) => Some(c.clone()),
            _ => None,
        };
        text_editor::KeyPress {
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            modifiers,
            text,
            status: if focused {
                text_editor::Status::Focused { is_hovered: false }
            } else {
                text_editor::Status::Active
            },
        }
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

    #[test]
    fn editor_key_binding_suppresses_accelerator_insertion_only_while_focused() {
        use text_editor::Binding;

        // For the key of a shortcut (Ctrl+=, Ctrl+S, …), an editor with the focus gives
        // an empty `Sequence`. The widget *takes* the key, so nothing is typed (#39),
        // and does nothing with it. `on_key` sends the message (ADR-0160).
        for c in ["=", "s", "n", "0"] {
            match editor_key_binding(key_press(ch(c), cmd(), true)) {
                Some(Binding::Sequence(seq)) => assert!(
                    seq.is_empty(),
                    "Ctrl+{c} must be a no-op consume, not run sub-bindings"
                ),
                other => {
                    panic!("Ctrl+{c} should be suppressed by an empty Sequence, got {other:?}")
                }
            }
        }

        // Without the focus it takes no key. It returns what the widget does by
        // default, and that is nothing without the focus. So the key is left for the
        // widget that *does* have the focus.
        assert!(!matches!(
            editor_key_binding(key_press(ch("="), cmd(), false)),
            Some(Binding::Sequence(_))
        ));

        // Plain typing goes to the default, an `Insert`, and is never held back.
        assert!(matches!(
            editor_key_binding(key_press(ch("a"), Modifiers::empty(), true)),
            Some(Binding::Insert('a'))
        ));

        // Ctrl+C is the editor's own: the default, `Copy`, applies.
        assert!(matches!(
            editor_key_binding(key_press(ch("c"), cmd(), true)),
            Some(Binding::Copy)
        ));
    }

    #[test]
    fn on_event_routes_key_presses_and_falls_back_to_window_events() {
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;

        // A key press goes through the table of shortcuts (Ctrl+S is Save).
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
        assert!(matches!(on_event(key, status, id), Some(Message::Save)));

        // An event that is not from the keyboard still reaches `on_window_event`, here
        // a dropped file.
        let dropped = iced::Event::Window(iced::window::Event::FileDropped("/tmp/x.txt".into()));
        assert!(matches!(
            on_event(dropped, status, id),
            Some(Message::FileDropped(_))
        ));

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

    /// Drops the file at `path` onto the shell. In the app, `Message::FileDropped`
    /// calls `read_into_tab`, which reads the file in the background and sends a
    /// `FileRead`. Nothing runs in the background here, so this reads the file with the
    /// same `read_file_bytes` and sends the `FileRead` itself.
    fn drop_file(shell: &mut Shell, path: &Path) {
        // The drop message itself has to work without a panic. The task it returns
        // cannot run here, so send the bytes by hand.
        let _ = shell.update(Message::FileDropped(path.to_path_buf()));
        let result = core::io::read_file_bytes(path);
        let _ = shell.update(Message::FileRead {
            path: path.to_path_buf(),
            result,
        });
    }

    #[test]
    fn on_window_event_maps_each_drag_phase() {
        // Each part of a drag gives its own message: a file is over the window, the
        // drag has left it, a file was dropped. Window events that do not matter give
        // nothing.
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;

        let hovered = iced::Event::Window(iced::window::Event::FileHovered("/tmp/x.txt".into()));
        assert!(matches!(
            on_window_event(hovered, status, id),
            Some(Message::FilesHovered)
        ));
        let left = iced::Event::Window(iced::window::Event::FilesHoveredLeft);
        assert!(matches!(
            on_window_event(left, status, id),
            Some(Message::FilesHoveredLeft)
        ));
        let dropped = iced::Event::Window(iced::window::Event::FileDropped("/tmp/x.txt".into()));
        assert!(matches!(
            on_window_event(dropped, status, id),
            Some(Message::FileDropped(p)) if p == Path::new("/tmp/x.txt")
        ));
        // A window event that does not matter gives nothing.
        let other = iced::Event::Window(iced::window::Event::Unfocused);
        assert!(on_window_event(other, status, id).is_none());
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

        // `update` flips the nudge for it, so the next frame redraws the whole window.
        let (mut shell, _) = Shell::new();
        let before = shell.repaint_nudge;
        let _ = shell.update(Message::ScrollNudge);
        assert_ne!(shell.repaint_nudge, before);
        // A few more frames after the scroll do the same: while the counter is not 0,
        // `subscription` sends a `ScrollSettle` with each frame.
        assert!(shell.scroll_settle > 0, "scroll arms the settle window");
        // Each of them flips the nudge again and counts down. At 0 the app only redraws
        // when something happens.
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
            core::io::write_file(&path, body).expect("seed file");
            drop_file(&mut shell, &path);
        }
        assert_eq!(shell.core.docs.len(), files.len());
        assert!(shell.error.is_none());
        assert_eq!(shell.core.active_doc().title(), "c.md");
        assert_eq!(shell.active_editor().text().trim_end_matches('\n'), "# cee");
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
    fn dropping_missing_or_binary_files_is_skipped() {
        // A path that does not exist opens no tab and shows an error (#42). A binary
        // file does open (ADR-0034). It takes the blank tab, so there is still one tab.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();

        drop_file(&mut shell, &dir.path().join("gone.txt")); // does not exist
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.error.is_some());

        let binary = dir.path().join("blob.bin");
        std::fs::write(&binary, [0xFF, 0xFE, 0x00, 0x01]).expect("write bytes");
        drop_file(&mut shell, &binary);
        assert_eq!(shell.core.docs.len(), 1, "binary never becomes a tab");
    }

    #[test]
    fn rapid_repeated_drops_stay_well_behaved() {
        // Many files dropped one after the other (#42) must all open, without a panic
        // and without losing a tab.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        for i in 0..40 {
            let path = dir.path().join(format!("f{i}.txt"));
            core::io::write_file(&path, &format!("line {i}\n")).expect("seed");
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
    fn opening_a_link_is_harmless_to_the_document() {
        // A link must never change the text or the tabs, whatever its URL is. The core
        // checks the URL and the shell only passes it on. This tries the links of the
        // app and one that is not safe. No browser starts in a test.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("body")));
        for url in [HOMEPAGE_URL, LICENSE_URL, ISSUES_URL] {
            // Every link in the About panel is an https URL that the core accepts.
            assert!(core::io::is_safe_external_url(url), "safe link: {url}");
            let _ = shell.update(Message::OpenLink(url.to_string()));
        }
        let _ = shell.update(Message::OpenLink("javascript:alert(1)".to_string()));
        let _ = shell.update(Message::LinkOpened);
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().content().trim_end(), "body");
        assert!(shell.error.is_none());
    }

    #[test]
    fn about_version_is_resolved_from_the_workspace_version() {
        // `build.rs` puts the version of `[workspace.package]` into the app when it is
        // built, so the About panel needs no network. It has to be a plain version
        // number with dots.
        let version = env!("NOTEPAD_EXTRA_VERSION");
        assert!(!version.is_empty(), "a version is always resolved");
        assert!(
            !version.starts_with('v'),
            "a Cargo version carries no leading `v`: {version:?}"
        );
        assert!(
            version.contains('.') && version.chars().next().is_some_and(|c| c.is_ascii_digit()),
            "looks like a dotted version: {version:?}"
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

    /// The GPL wants whoever gets a package to get the licence too (#198). The portable
    /// .exe is a single file, so there the About panel links to the text.
    #[test]
    fn every_package_carries_the_licence() {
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
        // Git gives text files CRLF line endings on Windows, and one check below spans
        // two lines.
        let read = |rel: &str| {
            std::fs::read_to_string(root.join(rel))
                .unwrap_or_else(|e| panic!("read {rel}: {e}"))
                .replace("\r\n", "\n")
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
        // with, so the two change together. Both workflows have to build on the oldest
        // supported Ubuntu and name its glibc.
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
            let yaml = read(workflow);
            for needle in [runners, format!("glibc {glibc}")] {
                assert!(
                    yaml.contains(&needle),
                    "{workflow} no longer builds on the glibc baseline {needle:?} the floors file names"
                );
            }
        }
        // release.yml says on which distributions that glibc is enough.
        let release = read(".github/workflows/release.yml");
        let distros = release
            .split_once("any supported distro (")
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(list, _)| list)
            .expect("release.yml names the distros its glibc covers: `any supported distro (…)`");
        assert_eq!(
            distros,
            format!(
                "Debian {}, Ubuntu {ubuntu}, Fedora {}, Leap {}",
                floor("debian_min"),
                floor("fedora_min"),
                floor("opensuse_leap_min")
            ),
            "release.yml's distro list must match packaging/support-floors.toml"
        );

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

    /// Opens a file with this content in a tab, with the `FileRead` that the app would
    /// send. The tab then has a fingerprint to compare a change on disk with.
    fn open_file(shell: &mut Shell, path: &str, content: &str) -> TabId {
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from(path),
            result: Ok(content.as_bytes().to_vec()),
        });
        shell.core.active_doc().id
    }

    /// A fingerprint for a file that another program has changed. It is different from
    /// any that [`open_file`] leaves.
    fn changed_meta() -> DiskMeta {
        DiskMeta {
            modified: None,
            len: 4242,
            hash: 0xDEAD_BEEF,
        }
    }

    #[test]
    fn a_disk_change_arms_the_reload_bar_for_a_clean_tab() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        // The file has been read and hashed, and this is the result.
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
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
        let _ = shell.update(Message::DiskChangeObserved { id, meta: None });
        let gone = DiskStatus::Gone { answered: false };
        assert_eq!(shell.core.active_doc().disk_status, gone);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "hello",
            "the buffer is kept in memory when the source file is gone"
        );
        let _ = shell.view(); // the bar for a deleted file can be built
    }

    #[test]
    fn keep_mine_dismisses_the_disk_changed_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
        let _ = shell.update(Message::KeepMyChanges(id));
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    /// `first.txt` and `second.txt` have unsaved edits, and another program has changed
    /// both. The bar is drawn for `second.txt`, but when the app gets `answer` to it, the
    /// other tab is the active one. This checks that the other tab is left alone, and
    /// returns the document of `second.txt`.
    fn answer_after_a_tab_switch(answer: impl Fn(TabId) -> Message) -> core::Document {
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
        let second = shell.core.active_doc().id;

        let _ = shell.update(Message::TabSelected(0));
        let results = finish(shell.update(answer(second)));
        deliver(&mut shell, results);

        let first = shell.core.active_doc();
        assert_eq!((first.title(), first.content()), ("first.txt", "mine, old"));
        assert!(first.disk_status.is_announced());
        assert_eq!(shell.active_editor().text(), "mine, old");
        shell.core.docs[1].clone()
    }

    #[test]
    fn reload_is_for_the_file_that_the_bar_names() {
        // Regression (#393): the active tab lost its unsaved text.
        let second = answer_after_a_tab_switch(Message::ReloadChangedFile);
        assert_eq!(second.content(), "second.txt, changed");
        assert!(!second.disk_status.is_announced());
    }

    #[test]
    fn keep_mine_is_for_the_file_that_the_bar_names() {
        // Regression (#393): the bar of the active tab went away instead.
        let second = answer_after_a_tab_switch(Message::KeepMyChanges);
        assert_eq!(second.content(), "mine, old");
        assert!(!second.disk_status.is_announced());
    }

    #[test]
    fn our_own_save_is_not_mistaken_for_an_external_change() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        // The write is done and reports its new fingerprint...
        let saved = DiskMeta {
            modified: None,
            len: 5,
            hash: 777,
        };
        let _ = shell.update(Message::Saved {
            id,
            path: PathBuf::from("/tmp/note.txt"),
            result: Ok(saved),
        });
        // ...and then the watcher reports our own write, with that same fingerprint.
        // That must change nothing and show no bar.
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(saved),
        });
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn saving_over_a_changed_file_raises_then_cancels_the_overwrite_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        // The user has unsaved edits, and then the file changes on disk.
        let _ = shell.update(Message::Edit(paste(" world")));
        assert!(shell.core.active_doc().dirty());
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
        // Ctrl+S now asks before it writes over the newer file.
        let _ = shell.update(Message::Save);
        assert!(
            shell.confirm_overwrite.is_some(),
            "a stale save arms the overwrite bar rather than writing"
        );
        let _ = shell.view();
        // Cancel does not write. The text and the file stay as they are.
        let _ = shell.update(Message::OverwriteCancelled);
        assert!(shell.confirm_overwrite.is_none());
        assert!(
            shell.core.active_doc().dirty(),
            "the buffer keeps its unsaved edits"
        );
    }

    #[test]
    fn confirming_the_overwrite_clears_the_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
        let _ = shell.update(Message::Save);
        assert!(shell.confirm_overwrite.is_some());
        let _ = shell.update(Message::OverwriteConfirmed);
        assert!(
            shell.confirm_overwrite.is_none(),
            "confirming clears the bar and issues the write"
        );
    }

    #[test]
    fn an_in_sync_save_never_raises_the_overwrite_bar() {
        // A save must not ask anything if the file has not changed on disk.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Save);
        assert!(
            shell.confirm_overwrite.is_none(),
            "a normal save writes straight through"
        );
    }

    /// Do the work that `task` has in the background, such as reading a file, and return
    /// the messages about its results.
    fn finish(task: Task<Message>) -> Vec<Message> {
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task::into_stream};
        into_stream(task)
            .into_iter()
            .flat_map(block_on_stream)
            .filter_map(|action| match action {
                Action::Output(message) => Some(message),
                _ => None,
            })
            .collect()
    }

    /// The watcher reports `path`. If the app reads the file because of that, this returns
    /// the message with the result, which the app has not got yet.
    fn start_check(shell: &mut Shell, path: &Path) -> Vec<Message> {
        let looks = watch::look_at(vec![path.to_path_buf()]);
        finish(shell.update(Message::DiskEvent(looks)))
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
        let gone = DiskStatus::Gone { answered: false };
        assert_eq!(shell.core.active_doc().disk_status, gone);

        std::fs::rename(&elsewhere, &path).expect("move it back");
        check_file(&mut shell, &path);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Save);
        assert!(shell.confirm_overwrite.is_none(), "the save asks nothing");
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
            let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));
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
        // without asking, whichever of the two checks ends first.
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        for (back_at, deleted, newer_first) in [
            (1000, false, false),
            (1000, false, true),
            (1000, true, false),
            (1060, false, false),
            (1060, false, true),
            (1060, true, false),
        ] {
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
            let newer = start_check(&mut shell, &path);
            let results = if newer_first {
                [newer, slow]
            } else {
                [slow, newer]
            };
            for result in results {
                deliver(&mut shell, result);
                assert_ne!(
                    shell.core.active_doc().disk_status,
                    DiskStatus::InSync,
                    "back at {back_at}, deleted again: {deleted}, newer first: {newer_first}"
                );
            }
        }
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
                let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));
            }
            deliver(&mut shell, slow);
            let gone = DiskStatus::Gone { answered };
            assert_eq!(shell.core.active_doc().disk_status, gone);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_looked_at_is_announced() {
        // The app cannot tell whether the file is there again, as on a drive that no longer
        // answers. A link to itself stands in for that: looking at it fails, even for root.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        std::os::unix::fs::symlink(&path, &path).expect("a link to itself");

        let id = shell.core.active_doc().id;
        for (what, report) in [
            ("an event", Message::DiskEvent(watch::look_at(vec![path]))),
            (
                "a failed check",
                Message::DiskChangeObserved { id, meta: None },
            ),
        ] {
            let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));
            let _ = shell.update(report);
            assert!(
                shell.core.active_doc().disk_status.is_announced(),
                "{what} is not announced"
            );
        }
    }

    #[test]
    fn a_file_that_is_back_but_cannot_be_read_is_announced() {
        // A save would overwrite it (#278). A folder of that name stands in for such a file:
        // it is there, and reading it fails, even for root.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));

        std::fs::create_dir(&path).expect("something that cannot be read");
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_file_that_is_back_is_announced_although_it_goes_on_changing() {
        // Each result is out of date when it arrives, as with a new log on a slow drive.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));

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
        deliver(&mut shell, checked);
        assert_eq!(shell.core.active_doc().content(), "count 2");
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        check_file(&mut shell, &path);
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn our_own_save_is_not_announced_beyond_the_next_check() {
        // Regression (#232): on a slow drive, a check that began during a save can end
        // after it. Its result is about a file that was only half written (#328), and no
        // later check took the announcement back.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "hello").expect("seed the file");
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");

        let _ = shell.update(Message::Edit(paste("!")));
        let save = shell.update(Message::Save);
        std::fs::write(&path, "!h").expect("the part that is written so far");
        let late = start_check(&mut shell, &path);
        deliver(&mut shell, finish(save));
        deliver(&mut shell, late);
        assert!(!shell.core.active_doc().dirty(), "the save is done");
        // This announcement is a mistake (#328). Once that is fixed, this test can go.
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        check_file(&mut shell, &path);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    /// A watch over the files of `shell` starts. Its messages arrive in the channel.
    fn messages_of_a_new_watch(shell: &Shell) -> std::sync::mpsc::Receiver<Message> {
        use iced::futures::executor::block_on_stream;
        let worker = watch_worker(&shell.watched);
        let (sender, messages) = std::sync::mpsc::channel();
        std::thread::spawn(move || block_on_stream(worker).try_for_each(|m| sender.send(m)));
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
                let _ = shell.update(Message::TabClosed(1));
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
                    shell.confirm_overwrite.is_some(),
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
                let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));
            }
            std::fs::write(&path, "hello").expect("the old content again");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_file_that_a_link_leads_to_later_is_watched() {
        // Regression (#355): after the link was pointed at a file in a third folder, changes to
        // that file were not noticed. If a folder on the way was the link, not even the new
        // file was.
        for (open, link, rest) in [("a.txt", "a.txt", "a.txt"), ("now/a.txt", "now", "")] {
            let dir = tempfile::tempdir().expect("tempdir");
            let file = |folder: &str| dir.path().join(folder).join("a.txt");
            for folder in ["home", "one", "two"] {
                std::fs::create_dir(dir.path().join(folder)).expect("make a folder");
            }
            std::fs::write(file("one"), "one").expect("write a file");
            std::fs::write(file("two"), "the second").expect("write the other file");
            let link = dir.path().join("home").join(link);
            let lead_to = |folder: &str| {
                let _ = std::fs::remove_file(&link);
                let target = Path::new("..").join(folder).join(rest);
                std::os::unix::fs::symlink(target, &link).expect("make the link");
            };

            lead_to("one");
            let (mut shell, _) = Shell::new();
            let path = dir.path().join("home").join(open);
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "one");
            let messages = watch_in_sync(&mut shell);
            lead_to("two");
            assert!(
                watch_until(&mut shell, &messages, || (), |now| now.is_announced()),
                "{open} is another file now"
            );
            let reloaded = finish(shell.update(Message::ReloadChangedFile(id)));
            deliver(&mut shell, reloaded);
            assert_eq!(shell.core.active_doc().content(), "the second");

            let change = || std::fs::write(file("two"), "changed").expect("change the file");
            assert!(
                watch_until(&mut shell, &messages, change, |now| now.is_announced()),
                "a change to the new file behind {open} is announced"
            );
        }
    }

    #[test]
    fn both_tabs_of_a_file_are_told_about_a_change() {
        let (mut shell, path, _dir) = open_a_real_file();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        std::fs::write(&path, "changed").expect("change the file");
        check_file(&mut shell, &path);
        assert_eq!(shell.core.docs.len(), 2);
        assert!(shell.core.docs.iter().all(|d| d.disk_status.is_announced()));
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
            let _ = shell.update(Message::KeepMyChanges(shell.core.active_doc().id));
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
            let save = shell.update(Message::Save);
            std::fs::write(&path, "!h").expect("the part that is written so far");
            let first = first_message_of_a_new_watch(&shell);
            let late = if checked {
                let check = shell.update(first);
                deliver(&mut shell, finish(save));
                finish(check)
            } else {
                deliver(&mut shell, finish(save));
                finish(shell.update(first))
            };
            deliver(&mut shell, late);
            let status = shell.core.active_doc().disk_status;
            assert_eq!(status, DiskStatus::InSync, "checked before: {checked}");
        }
    }

    #[test]
    fn a_save_after_the_look_ends_the_message_that_the_file_is_gone() {
        // The watch finds the file gone, and the app has written it again before it hears of
        // that. So it announces a file that is there. The save itself leads to the next
        // check, and that ends the mistake.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        let gone = first_message_of_a_new_watch(&shell);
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

    #[test]
    fn a_report_does_not_make_the_window_wait_for_a_changed_file() {
        // iced asks a task for its result once on the window's thread. The file must not be
        // read then, even if the next one is gone and leaves nothing to read.
        use iced::futures::{FutureExt, StreamExt};
        let (mut shell, changed, dir) = open_a_real_file();
        std::fs::write(&changed, "changed").expect("change the file");
        let gone = dir.path().join("gone.txt");
        open_file(&mut shell, gone.to_str().expect("a UTF-8 path"), "hello");

        let first = first_message_of_a_new_watch(&shell);
        let task = shell.update(first);
        let mut results = iced_test::runtime::task::into_stream(task).expect("a check");
        assert!(results.next().now_or_never().is_none(), "read at once");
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
            let result = std::fs::read(&path).map_err(|e| e.to_string());
            let opened = PathBuf::from(&path);
            let _ = shell.update(Message::FileRead {
                path: opened,
                result,
            });
            assert!(!shell.core.active_doc().content().is_empty());
            start_watch(&mut shell);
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/b.txt"),
            result: Ok(b"b".to_vec()),
        });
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/b.txt"),
            result: Ok(b"b".to_vec()),
        });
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
        let _ = shell.update(Message::TabClosed(2));
        assert_eq!(shell.core.docs.len(), 2, "the clean tab closed");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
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
    use super::*;
    use iced_test::simulator;

    // Each test has its own loop that gives the messages to `update`, and there is no
    // helper like `drain(&mut shell, ui)` for it. `ui` borrows `shell` through
    // `shell.view()`, so one call could not take both. `ui.into_messages()` uses up the
    // simulator. That ends the borrow, and then `shell` can be changed.

    #[test]
    fn clicking_new_opens_a_second_tab() {
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.docs.len(), 1, "starts with one tab");

        let mut ui = simulator(shell.view());
        ui.click("New").expect("the New toolbar button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }

        assert_eq!(shell.core.docs.len(), 2, "New opened a second tab");
    }

    #[test]
    fn clicking_the_in_tab_close_glyph_closes_a_clean_tab() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::NewTab); // two clean tabs
        assert_eq!(shell.core.docs.len(), 2);

        let mut ui = simulator(shell.view());
        // The first `×` in the view is the one that closes the first tab.
        ui.click("\u{00d7}").expect("an in-tab close glyph");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }

        assert_eq!(shell.core.docs.len(), 1, "the close glyph closed a tab");
    }

    #[test]
    fn find_button_reveals_the_find_bar() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open, "find starts closed");

        let mut ui = simulator(shell.view());
        ui.click("Find").expect("the Find toolbar button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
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
    fn clicking_about_opens_the_centred_modal() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.about_open(), "about starts closed");

        let mut ui = simulator(shell.view());
        ui.click("About").expect("the About toolbar button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert!(shell.core.about_open(), "About opened the panel");

        // Build the view again. Now the buttons with the links are there.
        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Homepage").is_ok(),
            "the About modal should be visible once open"
        );
    }

    #[test]
    fn typing_in_the_editor_marks_the_document_dirty() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.active_doc().dirty(), "starts clean");

        let mut ui = simulator(shell.view());
        // Click into the editor to give it the focus. In the default window of 1024×768
        // the bars above it end at about 110px, and the status bar begins at about
        // 740px, so (400, 400) is in the editor. The `mouse_area` around it has no
        // `on_press`, so the click goes through to the editor.
        ui.point_at(Point::new(400.0, 400.0));
        let _ = ui.simulate(simulator::click());
        let _ = ui.typewrite("hello");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }

        assert!(
            shell.core.active_doc().dirty(),
            "typing into the editor marks the document dirty"
        );
    }

    #[test]
    fn typing_a_paragraph_separator_then_hebrew_lays_out() {
        // The same as #149, but typed through the real key handler: U+2029 is not a
        // control character for the editor's filter, so it can be typed. With a
        // right-to-left letter after it, cosmic-text used to panic at the next layout.
        let (mut shell, _) = Shell::new();
        let mut ui = simulator(shell.view());
        ui.point_at(Point::new(400.0, 400.0)); // focus the editor, as above
        let _ = ui.simulate(simulator::click());
        let _ = ui.typewrite("abc\u{2029}\u{5e9}");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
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
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/huge.log"),
            result: Ok(big.into_bytes()),
        });
        assert!(
            !shell.confirm_large_open.is_empty(),
            "the big file armed the bar"
        );

        let mut ui = simulator(shell.view());
        // Both buttons have to be there.
        assert!(
            ui.find("Open anyway").is_ok(),
            "the confirm bar offers an Open anyway button"
        );
        ui.click("Cancel").expect("the large-file Cancel button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }

        assert!(
            shell.confirm_large_open.is_empty(),
            "Cancel dismissed the bar"
        );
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
        let (mut shell, _) = Shell::new();
        let long = "a".repeat(LARGE_FILE_LINE_BYTES);
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/oneline.txt"),
            result: Ok(long.into_bytes()),
        });
        assert!(
            !shell.confirm_large_open.is_empty(),
            "the long line armed the bar"
        );

        let mut ui = simulator(shell.view());
        ui.click("Open anyway")
            .expect("the large-file Open anyway button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }

        assert!(
            shell.confirm_large_open.is_empty(),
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
            let _ = shell.update(Message::FileRead {
                path: PathBuf::from(path),
                result: Ok(big.into_bytes()),
            });
        }
        let front = large_open_prompt(&shell.confirm_large_open[0], 1);
        let back = large_open_prompt(&shell.confirm_large_open[1], 1);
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
        let (mut shell, _) = Shell::new();
        for (path, big) in [
            ("/tmp/huge.log", "x\n".repeat(LARGE_FILE_LINES)),
            ("/tmp/oneline.txt", "a".repeat(LARGE_FILE_LINE_BYTES)),
        ] {
            let _ = shell.update(Message::FileRead {
                path: PathBuf::from(path),
                result: Ok(big.into_bytes()),
            });
        }

        let mut ui = simulator(shell.view());
        ui.click("Cancel").expect("the first file's Cancel button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert_eq!(shell.core.docs.len(), 1, "the first file was not opened");

        let mut ui = simulator(shell.view());
        ui.click("Open anyway")
            .expect("the bar is back for the second file");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert!(shell.confirm_large_open.is_empty(), "nothing left waiting");
        assert_eq!(shell.core.active_doc().title(), "oneline.txt");
    }

    // ---- External-change watch (#51) ----

    /// A shell with a tab whose file has changed on disk, so that `view` shows the
    /// disk-changed bar with real buttons.
    fn shell_with_disk_change() -> (Shell, TabId) {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/note.txt"),
            result: Ok(b"hello".to_vec()),
        });
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(DiskMeta {
                modified: None,
                len: 9,
                hash: 9,
            }),
        });
        (shell, id)
    }

    #[test]
    fn disk_changed_bar_keep_mine_button_dismisses_it() {
        let (mut shell, _) = shell_with_disk_change();
        assert!(matches!(
            shell.core.active_doc().disk_status,
            DiskStatus::Modified(_)
        ));

        let mut ui = simulator(shell.view());
        // The bar has to be there, with both choices.
        assert!(
            ui.find("Reload").is_ok(),
            "the disk-changed bar offers Reload"
        );
        ui.click("Keep mine").expect("the Keep mine button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert_eq!(
            shell.core.active_doc().disk_status,
            DiskStatus::InSync,
            "Keep mine dismissed the bar"
        );
    }

    #[test]
    fn deleted_file_bar_keep_in_editor_button_dismisses_it() {
        // Regression (#278): the bar came back with the next change in the folder.
        // The file must really not be there, so it is one in an empty folder.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: dir.path().join("a.txt"),
            result: Ok(b"hello".to_vec()),
        });
        let id = shell.core.active_doc().id;
        let gone = || Message::DiskChangeObserved { id, meta: None };
        let _ = shell.update(gone());

        let mut ui = simulator(shell.view());
        ui.click("Keep in editor")
            .expect("the Keep in editor button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        let _ = shell.update(gone());
        assert!(simulator(shell.view()).find("Keep in editor").is_err());

        let _ = shell.update(Message::Save);
        assert!(shell.confirm_overwrite.is_none(), "the save asks nothing");
    }

    #[test]
    fn disk_changed_bar_buttons_answer_for_the_file_that_the_bar_names() {
        // Every button of the three bars except `Save As…` (#447), in each of two tabs (#393).
        let answers_to = |shell: &Shell, buttons: Vec<(&str, Message)>| {
            for (label, answer) in buttons {
                let mut ui = simulator(shell.view());
                ui.click(label).expect(label);
                let messages: Vec<Message> = ui.into_messages().collect();
                assert_eq!(format!("{messages:?}"), format!("{:?}", [answer]));
            }
        };
        let (mut shell, _) = Shell::new();
        for path in ["/tmp/first.txt", "/tmp/second.txt"] {
            let _ = shell.update(Message::FileRead {
                path: PathBuf::from(path),
                result: Ok(b"hello".to_vec()),
            });
        }
        for tab in [0, 1] {
            let _ = shell.update(Message::TabSelected(tab));
            let id = shell.core.docs[tab].id;
            let reload = || Message::ReloadChangedFile(id);
            let keep = || Message::KeepMyChanges(id);

            let changed = DiskMeta {
                modified: None,
                len: 9,
                hash: 9,
            };
            let _ = shell.update(Message::DiskChangeObserved {
                id,
                meta: Some(changed),
            });
            answers_to(&shell, vec![("Reload", reload()), ("Keep mine", keep())]);

            let typed = text_editor::Edit::Insert('!');
            let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
            answers_to(&shell, vec![("Reload", reload()), ("Keep mine", keep())]);

            let _ = shell.update(Message::DiskChangeObserved { id, meta: None });
            answers_to(&shell, vec![("Keep in editor", keep())]);
        }
    }

    #[test]
    fn overwrite_bar_cancel_button_abandons_the_write() {
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        // Make the bar appear as `Effect::ConfirmOverwrite` would.
        shell.confirm_overwrite = Some(PendingOverwrite {
            id,
            title: "note.txt".into(),
        });

        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Overwrite").is_ok(),
            "the stale-save bar offers Overwrite"
        );
        ui.click("Cancel").expect("the overwrite Cancel button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert!(
            shell.confirm_overwrite.is_none(),
            "Cancel abandoned the write and cleared the bar"
        );
    }

    #[test]
    fn overwrite_bar_overwrite_button_clears_the_bar() {
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        shell.confirm_overwrite = Some(PendingOverwrite {
            id,
            title: "note.txt".into(),
        });

        let mut ui = simulator(shell.view());
        ui.click("Overwrite").expect("the Overwrite button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert!(
            shell.confirm_overwrite.is_none(),
            "Overwrite issued the write and cleared the bar"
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
        use iced_test::{Simulator, selector};

        const BAR_PADDING_X: f32 = 8.0;
        // Load the built-in font, which is the default for the interface. Then the
        // widths do not depend on the fonts of the machine. iced has one font system
        // for the whole process, so loading them for the first Simulator is enough.
        let with_fonts = iced::Settings {
            fonts: fonts::BUNDLED_FONT_FACES
                .iter()
                .map(|face| Cow::Borrowed(*face))
                .collect(),
            ..iced::Settings::default()
        };
        let units_at = |shell: &mut Shell, settings: iced::Settings, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let mut ui = Simulator::with_size(settings, Size::new(width, 768.0), shell.view());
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
        let natural = units_at(&mut shell, with_fonts, 4000.0);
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
            let units = units_at(&mut shell, iced::Settings::default(), width);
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
