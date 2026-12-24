//! The thin iced render shell (#28).
//!
//! All application behaviour lives in [`notepad_core`]'s pure
//! `update(State, Message) -> Vec<Effect>`. This shell does only two things:
//!
//! 1. **`view`** — render the current [`core::State`] as an iced widget tree.
//! 2. **execute [`Effect`]s** — turn the core's returned effects into real side
//!    effects (native dialogs via `rfd`, file I/O via [`core::io`], the window
//!    title), feeding results back in as fresh core messages.
//!
//! The editor's own text lives in a per-tab cache of [`text_editor::Content`]
//! buffers, one per document, keyed by [`TabId`] (#94). The active tab's buffer
//! is the one on screen; switching tabs simply shows a different cached buffer,
//! so each tab's caret and scroll position survive the switch. A buffer is
//! rebuilt from `core` only when the core replaces that document's text (a
//! load, reload or reopen) — see [`Shell::sync_editor_cache`]. A rewrite (undo,
//! redo, replace, a text operation) is spliced into the existing buffer
//! instead — see [`Shell::apply_edit_to_buffer`] (#137).
//! Because the shell never decides *what* happens (only *how* the effects run),
//! it stays untestable-window-free: [`Shell::apply_core`] and friends are
//! exercised headlessly (see the tests below), matching the epic's DoD.
#![forbid(unsafe_code)]
// A release build is a window, not a command: without this, Windows opens a
// terminal next to the editor, and closing that terminal kills the app past the
// unsaved-changes guard (#185). Debug builds keep the console, for `eprintln!` and
// panic messages during development, and so do the tests, which print their results.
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
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

// Vendored copy of iced 0.14's `text_editor`, extended with a visible vertical
// scrollbar (#34) — the stock widget renders none and exposes no scroll offset.
// The free `text_editor` fn and `Cursor`/`Position` mirror iced's own so the
// rest of the shell is unchanged.
mod text_editor;
use text_editor::{BracketHighlight, Cursor, Position, text_editor};

// Font bundling + family resolution (#61): embeds the one guaranteed family and
// resolves picker/pref family names (bundled or OS-installed) to `iced::Font`.
mod fonts;

// Syntax highlighting (#32): a fancy-regex syntect `Highlighter` plugged into the
// editor via the vendored widget's `highlight_with`, keyed by the active tab's
// effective language. Deliberately not iced's onig-backed `iced_highlighter`.
mod highlight;
use highlight::SyntectHighlighter;

// Custom chrome theme (#70): the palette colour tokens plus the button / container
// / input / pick-list style helpers the shell's `view` uses to paint every widget.
// The whole modernisation is a `view`-layer change — `notepad_core` and every
// `Message`/`Effect` are untouched.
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

// External-change watch (#51): the `notify` filesystem watcher bridged to a
// debounced stream of `Message::DiskEvent`s. The reload/conflict *decision* logic
// lives in `notepad_core`; this module is only the edge that reports which watched
// files changed on disk.
mod watch;

/// The Linux Wayland app-id / X11 `WM_CLASS`, matching the basename of
/// `packaging/linux/io.github.PierreFouquet.NotepadExtra.desktop` and its
/// `StartupWMClass` (#95). Wayland compositors resolve the dock/taskbar icon
/// and window grouping by matching this against the `.desktop` file name (they
/// ignore runtime window icons entirely, so the embedded `icons/icon.png`
/// can't help there), and Flatpak (#91) requires it to equal the Flatpak app
/// id. Without it, winit defaults the app-id to the binary name.
#[cfg(target_os = "linux")]
const APPLICATION_ID: &str = "io.github.PierreFouquet.NotepadExtra";

/// The window settings for the app. Kept a named helper rather than an inline
/// literal so the close-guard invariant (`exit_on_close_request: false`, #69) is
/// unit-testable — `main`'s builder chain itself can't be driven headlessly, and
/// this is exactly the setting that, if lost, makes the OS ✕ silently discard
/// unsaved tabs.
fn window_settings() -> iced::window::Settings {
    #[allow(unused_mut)] // mutated only in the Linux-gated block below
    let mut settings = iced::window::Settings {
        icon: window_icon(),
        // Hold the OS window-close / quit so a dirty tab isn't discarded silently
        // (#69): with this off, a close request arrives as `window::Event::CloseRequested`
        // (mapped to `Message::QuitRequested`) instead of exiting, and the shell
        // drives the actual close via `request_exit` once the core says it is safe.
        // This must live *inside* the `Settings` passed to `.window(..)` — that
        // builder replaces the whole struct, so a separate `.exit_on_close_request`
        // call before it would be clobbered back to the default.
        exit_on_close_request: false,
        ..iced::window::Settings::default()
    };
    // `platform_specific` is a different struct per target OS, so the app-id
    // assignment only exists on Linux — macOS and Windows resolve the app
    // identity from the bundle / executable instead (#95).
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
    // Register the one bundled family (#61) so the app renders offline. Read the
    // saved preferences once and use them for both the app-wide `default_font`
    // first-paint baseline and the shell's initial state (#96) — `boot_with`
    // takes the snapshot rather than re-reading the file. `view` then threads both
    // the editor and UI fonts onto their widgets, so a picker change takes effect
    // live within the session.
    let prefs = load_preferences();
    let ui_default = fonts::resolve(&prefs.ui_font);
    // `FILE…` arguments open one tab each at startup (#92): the `.desktop`
    // entry's `Exec=notepad-extra %F` and the man page promise exactly this.
    // Collected once here; `boot_with` does the opening so it stays headless-
    // testable with synthetic argv.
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
    for face in fonts::BUNDLED_FONT_FACES {
        app = app.font(*face);
    }
    app.run()?;
    // When the Wayland compositor ends the connection, because it is gone or because it
    // rejects something the app did, winit returns an error. iced drops that and returns
    // as after a normal exit, so the window would vanish without a word (#187).
    #[cfg(target_os = "linux")]
    assert!(
        EXIT_REQUESTED.load(Ordering::Relaxed),
        "the connection to the display was lost"
    );
    Ok(())
}

/// Whether the app has asked for its own end, through [`request_exit`].
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Map raw window events to shell messages for the drag-and-drop subscription
/// (#42) and the window-close guard (#69). We track the three drag phases the
/// toolkit reports: a file *hovering* over the window (raise the drop overlay),
/// the cursor *leaving* with the files (drop it), and a file *dropped* (open it).
/// Files are delivered **one path per event** — so hovering or dropping several
/// fires these once each. A `CloseRequested` (title-bar ✕, `Alt+F4`, …) becomes a
/// [`Message::QuitRequested`]: because `main` sets `exit_on_close_request(false)`,
/// that request no longer closes the window on its own — the guard decides. `status`
/// and `window::Id` are irrelevant (a drag is never captured by a widget, and there
/// is a single window, closed via `window::latest`), so they are ignored. Kept a
/// free `fn` (not a closure) because `iced::event::listen_with` takes a plain
/// function pointer, and pure so the mapping is unit-testable without a runtime.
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
        // Track the width so the tab strip can decide when tabs overflow (#70).
        iced::Event::Window(iced::window::Event::Resized(size)) => {
            Some(Message::WindowResized(size.width))
        }
        _ => None,
    }
}

/// Close the sole application window, ending the iced `application` (#69). Called
/// once the core says it is safe to exit — nothing was unsaved, the user discarded,
/// or every save-before-quit landed. `window::latest` avoids threading a window id
/// through the deferred save-all path, and `Task::<Option<_>>::and_then` runs the
/// close only when a window exists (there always is one). iced 0.14 has no
/// `iced::exit()`, so closing the last window *is* the process exit.
fn request_exit() -> Task<Message> {
    EXIT_REQUESTED.store(true, Ordering::Relaxed);
    iced::window::latest().and_then(iced::window::close)
}

/// Map a key press to a shell [`Message`] for the global keyboard-shortcut
/// subscription (#39). Pure and unit-testable, like [`on_window_event`]. Handles
/// both the named-key shortcuts and the Ctrl/Cmd character accelerators so every
/// shortcut works from any focus (and immediately after launch, before the editor
/// is clicked).
///
/// * **F3 / Shift+F3** — find next / previous.
/// * **Escape** — dismiss the About panel or find bar (resolved against live
///   state in [`Shell::dispatch`]).
/// * the [`command_shortcut`] table — Ctrl/Cmd+N/O/S/Z/… .
///
/// A passive subscription can't stop the *focused* editor from also inserting the
/// character an accelerator is built from (Ctrl+= would type "="), so
/// [`editor_key_binding`] suppresses that insertion in the widget; this stays the
/// single place a shortcut's message is published.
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

/// The Ctrl/Cmd **character** accelerator table (#39), shared by the global
/// [`on_key`] subscription (which publishes the message) and [`editor_key_binding`]
/// (which suppresses the matching character insertion in the focused editor). The
/// table covers the app's global shortcuts:
///
/// * **Ctrl/Cmd+N / O / S** — new / open / save (**+Shift** on `S` = save as).
/// * **Ctrl/Cmd+Z / Ctrl/Cmd+Shift+Z / Ctrl/Cmd+Y** — undo / redo.
/// * **Ctrl/Cmd+F / H / G** — open the find bar and focus its find, replace or
///   go-to-line field respectively (#128). The three fields share one bar, so the
///   accelerators differ only in which one they put the caret in.
/// * **Ctrl/Cmd+ = / + / - / _ / 0** — zoom in / out / reset.
/// * **Ctrl/Cmd+Q** — quit through the unsaved-changes guard (#69).
///
/// The "command" key is Ctrl elsewhere and ⌘ on macOS ([`iced::keyboard::Modifiers::command`]),
/// so one table serves every platform. We read the unmodified `key` plus the
/// modifier bits (not the shifted `modified_key`) so the match is layout
/// independent. Anything else — plain typing, or the editor's own Ctrl+C/V/X/A —
/// maps to `None`.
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
        // Ctrl+Q / ⌘Q — quit through the unsaved-changes guard (#69). This is the
        // explicit path for macOS, whose ⌘Q app-termination can bypass the window
        // `CloseRequested` event; on Linux / Windows it is a keyboard alias for ✕.
        "q" => Some(Message::QuitRequested),
        _ => None,
    }
}

/// The editor's key-binding closure (#39). Its sole job is to stop the *focused*
/// editor from typing the character behind a Ctrl/Cmd accelerator: [`on_key`]
/// already publishes the message from the global subscription (from any focus),
/// but the focused editor would still insert e.g. "=" for Ctrl+=. When the editor
/// is focused and the key is one of our accelerators ([`command_shortcut`]), we
/// return an empty `Binding::Sequence`, which the widget *consumes* (so nothing is
/// inserted) while doing nothing itself — keeping the subscription the single
/// place the message is published, with no double-fire. Every other key defers to
/// the widget's stock [`text_editor::Binding::from_key_press`] (typing, motions,
/// copy/paste, …).
fn editor_key_binding(key_press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    if matches!(key_press.status, text_editor::Status::Focused { .. })
        && command_shortcut(&key_press.key, key_press.modifiers).is_some()
    {
        // Consume the key without acting; `on_key` publishes the message globally.
        return Some(text_editor::Binding::Sequence(Vec::new()));
    }
    text_editor::Binding::from_key_press(key_press)
}

/// Route a raw runtime event to a shell message for the passive subscription:
/// keyboard shortcuts go through [`on_key`] (#39), every other event through the
/// drag-and-drop window mapper ([`on_window_event`], #42). The focused editor's
/// stray character insertion is suppressed separately (see [`editor_key_binding`]).
fn on_event(
    event: iced::Event,
    status: iced::event::Status,
    id: iced::window::Id,
) -> Option<Message> {
    match &event {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            on_key(key.clone(), *modifiers)
        }
        // A wheel scroll — over the editor or inside an open `pick_list` menu —
        // produces no widget message, so without this the repaint nudge never
        // fires for it and the frame takes iced's stale partial-damage path,
        // leaving duplicated rows behind while scrolling a font / language
        // dropdown on the software renderer. Turn every scroll into a message so
        // `update` forces a full redraw (see [`Message::ScrollNudge`]).
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled { .. }) => Some(Message::ScrollNudge),
        _ => on_window_event(event, status, id),
    }
}

/// The external-change watch subscription worker (#51): bridge the `notify`
/// filesystem watcher (via [`watch::spawn_watch`]) to a stream of debounced
/// [`Message::DiskEvent`] batches. A plain `fn` with no captures, as
/// `Subscription::run_with` requires — the watched set arrives through `files`,
/// which also keys the subscription's identity.
// `run_with` demands `fn(&D)`; `D` is the shell's shared `Arc<[PathBuf]>` (#126),
// which hashes by content, so the key semantics are unchanged. Its `S` must be a
// single type, so the returned stream is boxed rather than an `impl Stream` that
// (under the 2024 capture rules) would borrow the `&D` lifetime.
fn watch_worker(
    files: &Arc<[PathBuf]>,
) -> std::pin::Pin<Box<dyn iced::futures::Stream<Item = Message> + Send>> {
    use iced::futures::channel::mpsc::Sender;
    use iced::futures::{SinkExt, StreamExt};
    // The watcher wants an owned list. This runs once per *change* of the
    // watched set, not once per subscription poll, so the copy is fine.
    let files = files.to_vec();
    Box::pin(iced::stream::channel(
        16,
        move |mut output: Sender<Message>| async move {
            let Some((mut batches, watchers)) = watch::spawn_watch(files) else {
                // No watcher could start, neither the native one nor the poller
                // that stands in for it (#175): idle forever rather than ending
                // the stream (iced would treat an ended stream as done and not
                // restart it until the watched set — the key — changes).
                std::future::pending::<()>().await;
                return;
            };
            while let Some(paths) = batches.next().await {
                if output.send(Message::DiskEvent(paths)).await.is_err() {
                    break; // the application side went away
                }
            }
            // Keep the watchers (the native one if it started, and any poll
            // fallback, #171 / #175) alive for the whole loop; drop them here
            // (and on stream cancellation), stopping the watch and letting its
            // debounce thread exit.
            drop(watchers);
        },
    ))
}

/// The window / taskbar icon, decoded from the embedded `icons/icon.png` (#66).
///
/// The PNG travels *inside* the binary via `include_bytes!`, so the icon needs
/// no external file at runtime (portable, single source of truth). iced's
/// `from_file_data` needs its `image` feature — off under our
/// `default-features = false` build — so we decode to RGBA with the `png` crate
/// (already in `Cargo.lock`) and hand raw pixels to `window::icon::from_rgba`.
///
/// Returns `None` (icon-less, never a panic) if the asset can't be decoded or
/// isn't 8-bit RGBA, so a bad icon can never take the window down.
///
/// Platform note: this sets the icon on **Linux** (WM / taskbar) and **Windows**
/// (titlebar / taskbar). **macOS ignores runtime window icons** — its dock icon
/// comes from the `.app` bundle's `.icns` at packaging time (#43).
fn window_icon() -> Option<iced::window::Icon> {
    static PNG: &[u8] = include_bytes!("../../../icons/icon.png");

    // png 0.18's `Decoder` needs `BufRead + Seek`; a `Cursor` over the embedded
    // bytes provides both.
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

/// Shell-level messages: direct user intents, editor actions, and the results of
/// the asynchronous effects the core asked us to run.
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
    /// The OS window-close / app-quit was requested — title-bar ✕, `Alt+F4`,
    /// `Ctrl+Q` / `Cmd+Q` (#69). Routed through the core's unsaved-changes guard,
    /// which either exits at once or asks via the quit-all confirm bar.
    QuitRequested,
    /// The user answered the quit-with-unsaved prompt (#69).
    QuitChoiceMade(QuitChoice),
    /// The `text_editor` widget produced an action (typing, cursor move, …).
    Edit(text_editor::Action),
    /// The open dialog resolved (`None` = cancelled).
    OpenPicked(Option<PathBuf>),
    /// A file was dragged and dropped onto the window (#42). Read it and open it
    /// in a tab, exactly as the open picker does — the toolkit fires this once
    /// per dropped path, so many files simply produce many of these.
    FileDropped(PathBuf),
    /// A dragged file is hovering over the window (#42): raise the "drop to open"
    /// overlay so the user knows a drop will land.
    FilesHovered,
    /// The drag left the window without dropping (#42): lower the overlay.
    FilesHoveredLeft,
    /// A chosen file finished loading from disk. The result is the raw bytes so
    /// the encoding is auto-detected here ([`core::encoding::decode_owned`], #50,
    /// which takes the buffer by value so a UTF-8 file is never copied, #126); a
    /// read error still carries only the I/O failure (missing / directory /
    /// permission) — a binary or non-UTF-8 file reads back fine and opens lossily.
    FileRead {
        path: PathBuf,
        result: Result<Vec<u8>, String>,
    },
    /// The user chose to open a large file anyway, past the confirm bar (#102):
    /// load the first buffer queued in [`Shell::confirm_large_open`] as usual.
    /// The next queued file, if any, then takes the bar (#148). Carries the
    /// [`PendingLargeOpen::id`] of the file the bar showed, so a click queued
    /// behind a long load cannot land on the next file's prompt.
    LargeOpenConfirmed(u64),
    /// The user declined to open a large file (#102): drop the first queued
    /// buffer and leave the current tabs untouched. The next queued file, if
    /// any, then takes the bar (#148). Carries the shown file's id, as above.
    LargeOpenCancelled(u64),
    /// Document `id` was re-read for a *reopen* under a user-chosen encoding
    /// ([`Message::ReopenAs`]). The raw bytes are *strictly* re-decoded here with
    /// [`core::encoding::decode_strict_owned`]: if they are not valid in that encoding
    /// the reopen is refused (banner set, buffer untouched), mirroring how a lossy
    /// save is blocked. A read error is likewise surfaced in the banner.
    FileReloaded {
        id: TabId,
        encoding: core::FileEncoding,
        result: Result<Vec<u8>, String>,
    },
    /// The "save as" dialog resolved for document `id` (`None` = cancelled).
    SavePicked {
        id: TabId,
        path: Option<PathBuf>,
    },
    /// A write to disk finished for document `id`.
    Saved {
        id: TabId,
        path: PathBuf,
        /// `Ok` carries the fingerprint of the bytes just written (#51), which
        /// becomes the tab's new on-disk baseline; `Err` is the write failure.
        result: Result<DiskMeta, String>,
    },

    // ---- External-change watch (#51) ----
    /// The filesystem watch ([`watch`]) reported that these watched paths changed
    /// on disk — debounced and filtered to open files. Each is checked against its
    /// tab's baseline; unchanged ones are dropped, real changes become a
    /// [`core::Message::DiskChanged`].
    DiskEvent(Vec<PathBuf>),
    /// The off-thread stat + hash of a changed file finished: `meta` is its fresh
    /// fingerprint, or `None` if it is gone / unreadable. Fed straight to the core,
    /// which decides whether it is our own write, a touch, or a real change.
    DiskChangeObserved {
        id: TabId,
        meta: Option<DiskMeta>,
    },
    /// Document `id` was re-read for a *reload from disk* after an external change
    /// ([`Effect::ReloadFile`]). Unlike the strict [`Message::FileReloaded`] reopen,
    /// the bytes are decoded *tolerantly* under the tab's encoding
    /// ([`core::encoding::decode_with_owned`]) — a reload reopens the file as-is, it must
    /// not fail on bytes that don't fit. A read error is surfaced in the banner.
    DiskReloaded {
        id: TabId,
        encoding: core::FileEncoding,
        result: Result<Vec<u8>, String>,
    },
    /// The disk-changed bar's "Reload" button (#51): reload the active tab from
    /// disk, discarding unsaved edits.
    ReloadChangedFile,
    /// The disk-changed bar's "Keep mine" / "Keep in editor" button (#51): keep the
    /// active tab's buffer and dismiss the bar, adopting the disk state as the new
    /// baseline so the same change stops prompting.
    KeepMyChanges,
    /// The stale-save bar's "Overwrite" button (#51): write over the newer disk
    /// copy after all.
    OverwriteConfirmed,
    /// The stale-save bar's "Cancel" button (#51): abandon the write, leaving both
    /// the buffer and the disk file untouched.
    OverwriteCancelled,

    /// Dismiss the read/save error banner (#97 item 7), so the status row
    /// (Ln/Col, …) it hid comes back without waiting for a later operation. The
    /// next real edit clears it too; this is the `×` for when there's no edit.
    DismissError,

    /// A mouse-wheel scroll happened somewhere — the editor, or an open
    /// `pick_list` menu. Carries no data and changes no state: its only job is to
    /// *be* a message, so [`Shell::update`] flips the repaint nudge and the frame
    /// takes the full-surface redraw path. A scrolling overlay emits no message
    /// of its own, so on the software renderer its partial-damage frames leave
    /// stale, "bunched" duplicate rows behind — the font / language dropdown
    /// symptom. See [`Shell::repaint_nudge`] for the underlying iced limitation.
    ScrollNudge,
    /// A per-frame tick, live only for the few frames after a scroll (see
    /// [`Shell::scroll_settle`]). Each one flips the repaint nudge so a guaranteed
    /// full repaint lands right after the gesture — clearing the last scroll
    /// step's stale frame — then the counter decays and the tick stops.
    ScrollSettle,

    /// The window was resized; remember the new width so the tab strip knows how
    /// much room it has and can collapse overflowing tabs into the `▾` dropdown
    /// (#70). Like [`Message::EditorCursorMoved`] it only records geometry and
    /// paints nothing itself, so [`Shell::update`] skips the repaint nudge for it —
    /// a resize already forces iced to relayout and repaint the frame.
    WindowResized(f32),

    /// Show or hide the tab-overflow menu — the `▾ N more` control that lists the
    /// tabs collapsed off the strip when they don't all fit (#70).
    ToggleTabsMenu,

    // ---- Editor context menu (#97 item 3) ----
    /// The pointer moved over the editor; remember where so the context menu can
    /// open at the cursor. Published on every motion (the only way iced surfaces
    /// the pointer position to the shell), so its handler is kept trivial and
    /// [`Shell::update`] skips the repaint nudge for it — see there.
    EditorCursorMoved(Point),
    /// Right-click on the editor: show the minimal cut/copy/paste/select-all
    /// menu the vendored `text_editor` lacks, at
    /// the last tracked cursor position.
    ContextMenuOpened,
    /// Dismiss the context menu — an action was chosen, or the user clicked away.
    ContextMenuDismissed,
    /// Copy the current selection to the clipboard, then dismiss. A no-op (bar
    /// the dismiss) when nothing is selected.
    ContextCopy,
    /// Copy the selection to the clipboard and delete it (cut), then dismiss.
    /// The delete rides the normal edit path, so it joins the undo history.
    ContextCut,
    /// Read the clipboard for a paste, then dismiss. The read is async, so it
    /// hands off to [`Message::ContextPasteReady`].
    ContextPaste,
    /// The clipboard read for a context-menu paste resolved (`None`/empty = do
    /// nothing). Routes through the same `Edit(Paste …)` path Ctrl+V uses, so it
    /// lands as one undoable edit.
    ContextPasteReady(Option<String>),
    /// Select the whole buffer from the menu, then dismiss.
    ContextSelectAll,

    // ---- Find / Replace / Go-to-line (#33) ----
    /// Show or hide the find / replace bar.
    ToggleFind,
    /// Open the find / replace bar and focus one of its fields (#39, #128). The
    /// Ctrl+F / Ctrl+H / Ctrl+G accelerators all route here — the bar shows the
    /// find, replace and go-to fields together, so one "open" serves all three —
    /// and the [`FindField`] says which one takes the caret.
    ///
    /// Opening is idempotent (a repeated Ctrl+F never toggles the bar shut), but
    /// the *focus* applies every time, so Ctrl+H on an already-open bar still
    /// moves the caret to the replacement field.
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
    /// The go-to-line input changed (shell-local until submitted).
    GoToInputChanged(String),
    /// Jump to the line typed in the go-to input.
    GoToSubmit,

    // ---- Editor zoom / font size (#35) ----
    /// Enlarge / shrink / reset the editor font. Driven by the toolbar zoom group
    /// and the Ctrl+ = / + / - / _ / 0 accelerators (#39).
    ZoomIn,
    ZoomOut,
    ZoomReset,

    // ---- Word wrap (#34) ----
    /// Toggle soft word-wrap. Toolbar-driven, with no key accelerator (#39 binds
    /// none for it).
    ToggleWordWrap,

    // ---- Line numbers (#41) ----
    /// Toggle the line-number gutter. Toolbar-driven, no key accelerator (see
    /// [`Message::ToggleWordWrap`]).
    ToggleLineNumbers,

    // ---- Light / Dark theme (#36) ----
    /// Toggle the UI theme between light and dark. Toolbar-driven, no key
    /// accelerator (see [`Message::ToggleWordWrap`]).
    ToggleTheme,

    // ---- Font family selection (#61) ----
    /// The editor-font picker chose a family (bundled or OS-installed).
    SetEditorFont(String),
    /// The UI-font picker chose a family. Applied live to the chrome (via the
    /// font threaded through `view`) and persisted immediately.
    SetUiFont(String),

    // ---- Language selection (#32) ----
    /// The language picker chose an entry. The special [`AUTO_DETECT`] label maps
    /// to the core's "clear override" (`None`); a group-header separator is inert
    /// (mapped to no change); anything else pins that syntax on the active tab.
    SetLanguage(String),

    // ---- Line & text operations (#54) ----
    /// The line/text-ops picker chose an entry. The label maps to a
    /// [`core::TextOp`] via [`textop_from_label`]; a group-header separator (or
    /// any unknown label) is inert. The op runs on the editor's live selection,
    /// else the whole document, in one undo-able step.
    SelectTextOp(String),

    // ---- Character encoding selection (#50/#59/#103) ----
    /// The status-bar encoding picker chose a label — always a *convert*
    /// ([`core::Message::SetEncoding`]): set the tab's save encoding, mark it
    /// dirty, and re-encode on the next Save (a lossy save is blocked). It never
    /// re-reads the file. An unknown label is ignored by the core.
    SetEncoding(String),
    /// The "Reopen as…" picker chose a label — re-read the active tab's file and
    /// *strictly* re-decode it under that encoding ([`core::Message::ReopenAs`]),
    /// recovering from a wrong auto-detect. Emits [`Effect::ReadFileAs`] for a
    /// titled tab; an untitled buffer or unknown label is ignored by the core.
    ReopenAs(String),

    // ---- Preferences persistence (#38) ----
    /// A preferences write finished. The result is intentionally ignored: a
    /// failure to persist a setting must never interrupt editing (see the core's
    /// `Effect::SavePreferences`).
    PreferencesSaved,

    // ---- About dialog + external links (#40) ----
    /// Show or hide the About panel.
    ToggleAbout,
    /// Close the About panel.
    CloseAbout,
    /// Open an About-panel link in the user's browser. The core vets the URL and
    /// only then asks us to open it (see `core::Message::OpenUrl`).
    OpenLink(String),
    /// An external-link open finished. The result is intentionally ignored: the
    /// app stays offline and a failed hand-off to the OS handler must not
    /// interrupt editing (mirrors `PreferencesSaved`).
    LinkOpened,

    // ---- Keyboard shortcuts (#39) ----
    /// The Escape key: contextually dismiss the top-most transient panel — the
    /// About panel first, then the find bar. A no-op when neither is open. The
    /// remaining accelerators reuse
    /// the existing intents (New, Save, Undo, …); only Escape needs the current
    /// state to decide what it means, so only it gets its own message.
    Escape,
}

/// Which field of the find bar an "open find" targets (#128).
///
/// `Ctrl+F` / `Ctrl+H` / `Ctrl+G` all reveal the *same* bar — it shows find,
/// replace and go-to-line together — so they differ only in which field ends up
/// focused. Without that focus the shortcut opens a bar you then have to click
/// into before you can type, which is what made the accelerators feel broken.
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
    /// This field's stable widget id. Used twice: to tag the `text_input` in
    /// [`Shell::find_bar`], and to aim a focus operation at it from `dispatch`.
    /// Both sides go through here so a renamed id can't desync them.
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

/// The user's answer to the quit-with-unsaved prompt (#69) — the whole-app
/// analogue of [`CloseChoice`].
#[derive(Debug, Clone, Copy)]
enum QuitChoice {
    /// Save every dirty document, then quit.
    SaveAll,
    /// Discard every unsaved change and quit.
    DiscardAll,
    /// Keep the app open.
    Cancel,
}

/// A document awaiting the user's answer to "close with unsaved changes?" (#31).
/// Rendered as an in-app bar rather than a native dialog: the `xdg-portal`
/// backend exposes no message dialog, and an in-app modal keeps the app fully
/// offline and headlessly testable.
#[derive(Debug, Clone)]
struct PendingClose {
    id: TabId,
    title: String,
}

/// Above this many lines, opening a file first asks the user to confirm (#102).
/// The vendored `text_editor` shapes *every line of the buffer* when the content
/// is loaded and relayouts every shaped line again on the first `update` — a
/// cost inherent to the widget (cosmic-text's `Buffer` is whole-document, with
/// a laid-out glyph run per line), so this gate is the shell's only lever.
/// Measured in a release build on 60-byte lines (#126's audit): 20k lines
/// (1.2 MB) take 0.67 s + 0.45 s and +750 MB of resident memory; 50k lines
/// (3 MB) 1.7 s + 1.3 s and +1.9 GB; 200k lines (12 MB) 6.5 s + 4.6 s and
/// +7.5 GB — about 56 µs and 37 KB of RSS per line. Scrolling and editing the
/// shaped buffer stay cheap; the whole cost is paid at open and kept resident.
/// 50k lines is where the pause reaches several seconds and the memory passes
/// 2 GB, so that is where asking first is worth the interruption.
const LARGE_FILE_LINES: usize = 50_000;
/// Above this many decoded bytes in total, opening also asks first (#102,
/// #126). The shaping cost above grows with glyphs, not just lines: a 100k-line
/// file of 500-byte lines is 50 MB and would pass the line gate while costing
/// several times what the 50k × 60-byte file does. 8 MiB sits between the 3 MB
/// that trips the line gate and the 12 MB measured at 200k lines.
const LARGE_FILE_BYTES: usize = 8 * 1024 * 1024;
/// Above this many bytes on a single line, opening also asks first (#102). A
/// lone enormous line shapes *fast* to open (one shaped line), but then every
/// later edit reshapes the whole line — ~245 µs/char at 1M vs ~4 µs on a normal
/// line — so a very long line is gated for the interaction cost, not open time.
/// It also bounds the core's per-edit word recount over the touched line
/// (`Document::splice`, #126), which is why the line is measured the way the
/// core splits lines: at `\n` only, so lone `\r`s do not shorten it (#148).
const LARGE_FILE_LINE_BYTES: usize = 500_000;

/// A freshly decoded buffer awaiting the user's "this file is large, open it
/// anyway?" answer (#102). Holds the already-decoded content so accepting is a
/// plain load with no second read. Rendered as an in-app bar, not a native
/// dialog, for the same reasons as [`PendingClose`].
#[derive(Debug, Clone)]
struct PendingLargeOpen {
    /// Unique per queued file, so an answer names the file it was given for
    /// (#148). The bar comes back in the same place with the same buttons for
    /// the next file, so without it a second click queued during the first
    /// file's multi-second load would answer for a file the user never saw.
    id: u64,
    path: PathBuf,
    content: String,
    encoding: core::FileEncoding,
    /// What the gate measured: the line count the prompt shows, and whether
    /// lone `\r`s are what made the long line (#148).
    scan: LargeFileScan,
    /// The file's fingerprint at read time (#51), threaded through so accepting the
    /// large open records the same external-change baseline a normal open would.
    disk: Option<DiskMeta>,
}

/// What [`large_file_scan`] measured in a buffer that crossed a large-file gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LargeFileScan {
    /// The lines the editor will show. A line ends at `\n`, at `\r\n` or at a
    /// lone `\r`, because cosmic-text breaks buffer lines at a lone `\r` too.
    /// That makes a classic Mac OS (CR-only) file count as its real number of
    /// lines, not as one (#148).
    lines: usize,
    /// The long-line gate tripped on a line that is long only to the core: the
    /// core breaks lines at `\n` alone, so lone `\r`s join lines that the editor
    /// shows as short ones (#148).
    cr_joined: bool,
}

/// Which editor buffer [`Shell::apply_core`] rebuilds from the core's text
/// after a message (#143). Most messages leave the text where the editor put
/// it; a few rewrite one document's text in the core, and that document's
/// buffer, not "whichever tab is active", is the one to rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resync {
    /// Nothing to rebuild: the text came from the editor, or did not change.
    No,
    /// The active document, which the message itself rewrote or just opened.
    Active,
    /// This document: a reload or reopen, whose file read may finish after the
    /// user has switched to another tab.
    Doc(TabId),
}

/// The (line, byte column) just past `text` when it starts at `start`, in the
/// `\n`-line terms the core and the buffer share for text with no `\r`.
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

/// Which way [`editor_position`] moves an offset that falls inside a two-byte
/// line ending (`\r\n`, `\n\r`), where no cursor can stand (#153).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Round {
    /// To the end of the line's text: a selection's start, so the selection
    /// still covers the offset.
    Back,
    /// To the start of the next line: a selection's end, or a caret.
    Forward,
}

/// The editor position of byte `offset` of `doc`'s text, where `editor` is
/// the buffer holding that text. Without a `\r`, the editor's lines are the
/// document's `\n`-lines, and the line index converts in O(log n) (#126).
/// With one, they are not: the editor also breaks lines at `\r`, in a way that
/// depends on its edit history. A conversion through the line index then put
/// the caret past a line's end, and the next keystroke panicked inside
/// cosmic-text, so the position comes from the buffer's own lines instead, in
/// O(lines) (#153).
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

/// The byte offset in `doc`'s text of `position` in `editor`, the buffer
/// holding that text: [`editor_position`]'s inverse, through the same two
/// paths (#153).
fn doc_offset(doc: &core::Document, editor: &text_editor::Content, position: Position) -> usize {
    if doc.has_cr() {
        editor.offset_of(position)
    } else {
        doc.offset_at(position.line, position.column)
    }
}

/// Where an edit lies in a buffer still holding the text from before it, for
/// text with a `\r` (#153): the edit's start, the end of the text it removes,
/// and the text to insert there. Both positions come from the buffer's own
/// lines ([`text_editor::Content::position_of`]), whose breaks at `\r` the
/// core's line index does not know.
///
/// The core's byte diff can end an edit between the two bytes of a `\r\n` or
/// `\n\r` ending, where no cursor can stand. The span then widens to the whole
/// ending, and the ending's bytes that the edit keeps join the inserted text
/// on that side. They are read from `text`, the core's text after the edit:
/// nothing before `edit.at` or after the inserted text changed.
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

/// Replace the text from `start` to `removed_end` in the buffer with
/// `inserted`, then put the user's caret and selection back where they were
/// relative to the text around them (#137). The core's
/// [`Effect::RevealRange`] that follows undo, redo and replace-next then moves
/// the caret on purpose; replace-all and whole-document text operations send
/// none, so an edit elsewhere leaves the caret where the user had it. The
/// editor scrolls only to keep a moved caret in view, so a caret that was on
/// screen keeps the view still too.
///
/// Both positions are in the buffer's coordinates before the edit. `start`
/// is the same after it, since nothing before it changes, and the end of the
/// inserted text is where the editor leaves the caret.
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
            p // at or before the edit, including exactly at its start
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
    // A selection whose anchor lands on the caret is dropped, not restored as
    // an empty one. A double- or triple-click selection reports its click
    // point as both ends, and an empty selection makes the next Backspace
    // delete nothing.
    let position = shift(before.position);
    content.move_to(Cursor {
        position,
        selection: before
            .selection
            .map(shift)
            .filter(|&anchor| anchor != position),
    });
}

/// A document whose Save is waiting on the stale-save overwrite prompt (#51): the
/// file changed on disk since we loaded/saved it, so the core raised
/// [`Effect::ConfirmOverwrite`] rather than clobbering the newer copy. Rendered as
/// an in-app bar, like [`PendingClose`].
#[derive(Debug, Clone)]
struct PendingOverwrite {
    id: TabId,
    title: String,
}

/// Measure a freshly decoded buffer against the large-file thresholds (#102) in
/// a single pass. Returns `Some` when opening should confirm first — the line
/// count crosses [`LARGE_FILE_LINES`], the total size [`LARGE_FILE_BYTES`] or
/// the longest single line [`LARGE_FILE_LINE_BYTES`] — otherwise `None` to open
/// straight away. The line count is always measured, even when the size alone
/// decides, because the prompt shows it.
///
/// Two line splits, because the two gates guard different costs (#148). The
/// line gate stands for the editor's shaping cost, so it counts the lines the
/// editor shows: [`str::lines`] breaks at `\n` and `\r\n`, and a lone `\r` is
/// split out below. The long-line gate also bounds the core's per-edit recount,
/// so it measures the core's lines, which break at `\n` only. The buffer is not
/// normalised yet; `str::lines` already drops the `\r` of a `\r\n`, so the
/// lengths match the core's normalised text.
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
        // A final lone `\r` ends the last line, the way a final `\n` does,
        // rather than starting an empty one: drop the empty piece `split` left.
        if content.ends_with('\r') {
            lines -= 1;
        }
    } else {
        // LF text, the common case: one split, so the second per-line search
        // above is skipped (one memchr over the buffer decides).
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

/// The sentence the large-file bar shows (#102): which threshold the file
/// crossed, in the user's terms, and what accepting costs. A many-line file
/// reports its line count and size, a file that tripped on size alone its size,
/// and a lone enormous line — which trips on byte length, not line count, so
/// "1 lines" would mislead — is described as such. When lone `\r` line endings
/// are what make the core see one enormous line, the prompt says so whichever
/// gate tripped: those files cost the most per keystroke (#148). The memory
/// warning is the measured one (#126): the largest files cost gigabytes of
/// resident memory to shape, not just a pause. `waiting` counts the gated
/// files queued behind this one, so the bar coming back for the next file is
/// expected rather than a surprise (#148).
fn large_open_prompt(pending: &PendingLargeOpen, waiting: usize) -> String {
    let name = pending.path.file_name().map_or_else(
        || pending.path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let bytes = pending.content.len();
    // Binary units, labelled as such: the size gate is `LARGE_FILE_BYTES` in MiB.
    let size = format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0));
    let scan = pending.scan;
    // On screen a CR-joined line is many short ones; the cost is the core's.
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

/// The caret-dependent readouts [`Shell::view`] shows, computed **once per state
/// change** and only *read* per frame (#126).
///
/// `view` is rebuilt after every message batch — every keystroke, every scroll
/// step and every pointer movement over the editor (the shell tracks the pointer
/// for the context menu, so motion alone is a message) — and used to derive the
/// status bar and the bracket highlight afresh each time. (The 500 ms caret
/// blink is a redraw of the existing widget tree: it re-runs the widgets'
/// `draw`/`layout`, not `view`.) The status bar itself is cheap now (the document
/// caches its totals and line index), but [`core::brackets::match_at`] walks the
/// text from the caret to its partner — the rest of the document for an
/// unmatched opener — so merely moving the mouse across a document with a stray
/// `(` re-scanned the whole buffer on every motion event.
///
/// Both inputs change only inside [`Shell::dispatch`]: the caret moves only
/// through `Content::perform` / `move_to` there (an `Edit` action, a reveal, a
/// go-to-line, a context-menu action), and the document, active tab, language
/// and encoding only through `apply_core`. So [`Shell::update`] refreshes this
/// after every message that can move either, skips the two that cannot (pointer
/// motion and resizes, see there), and `view` reads the stored values.
#[derive(Debug, Clone, PartialEq)]
struct Readouts {
    /// What the status bar shows for the active document (#37/#55).
    status: core::StatusBar,
    /// The bracket pair next to the caret (#41), in the widget's coordinates, or
    /// `None` when the caret touches no bracket.
    bracket: Option<BracketHighlight>,
}

impl Readouts {
    /// Derive both readouts from `doc` and its editor buffer. Headless-testable:
    /// `text_editor::Content::cursor()` needs no renderer. The widget speaks in
    /// `(line, byte-column)`; [`doc_offset`] turns that into the byte offsets
    /// the core's [`core::status`] and [`core::brackets::match_at`] expect, and
    /// [`editor_position`] maps the matched brackets back. Both go through the
    /// document's line index, O(1) and O(log n) (#126), unless the text holds a
    /// `\r` (#153). The one caret conversion is shared by both readouts.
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

/// One frame's tab-strip layout (#70): each tab's display name and the split of
/// tab indices into those shown inline and those collapsed behind `▾ N more`.
/// Computed once per [`Shell::view`] and handed to both [`Shell::tab_strip`] and
/// [`Shell::tabs_overflow_menu`], which used to build their own copies — with a
/// third in `view` for the overflow check, so every tab name was allocated three
/// times per frame (#126). A clean tab's name borrows the document's title; only
/// a dirty tab, whose name carries the "•" marker, allocates.
struct TabSplit<'a> {
    /// Each tab's display name, by tab index.
    names: Vec<Cow<'a, str>>,
    /// The tabs shown inline on the strip, in order.
    visible: Vec<usize>,
    /// The tabs collapsed into the overflow menu, in order.
    overflow: Vec<usize>,
}

/// The whole shell: the pure core plus the per-tab editor buffers, window title,
/// the last error surfaced in the status bar, and the go-to-line input's text.
struct Shell {
    core: core::State,
    /// Per-tab editor buffers, keyed by [`TabId`] (#94). Each tab keeps its own
    /// [`text_editor::Content`], so switching tabs restores that tab's caret
    /// *and* scroll offset instead of resetting to the top: the scroll lives
    /// inside `Content`'s cosmic-text buffer, so only a preserved `Content`
    /// brings it back. [`Shell::sync_editor_cache`] keeps the map's keys in
    /// lockstep with `core.docs`, so the active tab's buffer is always present —
    /// which is what lets [`Shell::active_editor`] unwrap the lookup.
    editors: HashMap<TabId, text_editor::Content>,
    title: String,
    error: Option<String>,
    /// Go-to-line field text; parsed to a line number only on submit. The rest
    /// of the find state lives in the pure core.
    goto_input: String,
    /// The tab whose close is awaiting confirmation, if any (#31); drives the
    /// in-app confirm bar in [`Shell::view`].
    confirm_close: Option<PendingClose>,
    /// The dirty-document count while a *quit* awaits confirmation, if any (#69);
    /// drives the quit-all confirm bar in [`Shell::view`]. `Some(n)` means the
    /// core raised [`Effect::ConfirmQuit`] for `n` unsaved documents; `None` means
    /// no quit is pending. The whole-app analogue of `confirm_close`.
    confirm_quit: Option<usize>,
    /// Large files awaiting the user's "open it anyway?" answer (#102), oldest
    /// first; the front one drives the in-app large-file confirm bar in
    /// [`Shell::view`]. Each holds its already-decoded buffer so accepting loads
    /// it without re-reading disk. A queue, not a slot: a multi-file drop or
    /// several command-line paths can gate more than one file at once, and a
    /// second must not silently replace the first (#148). Answering pops the
    /// front, and the next file takes the bar.
    confirm_large_open: VecDeque<PendingLargeOpen>,
    /// The id the next gated file gets in [`Shell::confirm_large_open`] (#148).
    next_large_open_id: u64,
    /// A Save awaiting the stale-save overwrite prompt (#51), if any; drives the
    /// in-app overwrite bar in [`Shell::view`]. `Some` means the file changed on
    /// disk and the core raised [`Effect::ConfirmOverwrite`] instead of writing.
    confirm_overwrite: Option<PendingOverwrite>,
    /// Whether a file drag is currently hovering over the window (#42); drives the
    /// "drop to open" overlay in [`Shell::view`].
    drag_hover: bool,
    /// Where the editor's right-click context menu is showing, if at all (#97
    /// item 3) — `Some(anchor)` while up, `None` while hidden. The vendored
    /// `text_editor` offers no right-click cut/copy/paste/select-all, so the
    /// shell draws a minimal menu at the cursor. The anchor
    /// is editor-relative (the offset `on_move` reports), so [`Shell::view`] can
    /// place the card without knowing the editor's on-screen origin.
    context_menu: Option<Point>,
    /// The last pointer position over the editor (editor-relative), tracked so a
    /// right-click can open the menu where the cursor is. iced only surfaces the
    /// pointer via `mouse_area::on_move`, which fires on every motion — so
    /// updating this is deliberately the one message [`Shell::update`] does not
    /// repaint for (it changes no pixels; nudging would repaint the whole window
    /// on every mouse move, the churn the `repaint_nudge` workaround fights).
    cursor_in_editor: Point,
    /// Whether a preferences write is currently in flight (#96). At most one runs
    /// at a time; a change arriving while one is in flight is held in
    /// [`Shell::pending_prefs`] rather than racing a second concurrent write.
    prefs_writing: bool,
    /// The latest preferences snapshot waiting to be written, if a write is
    /// already in flight (#96). Only the *newest* is kept — a burst of changes
    /// (holding Ctrl+"+") collapses to one follow-up write of the final state,
    /// so an older snapshot can never be the last one persisted.
    pending_prefs: Option<core::Preferences>,
    /// A one-bit flag flipped on *every* `update` call, read by [`Shell::app_style`]
    /// to force a full-window repaint on that frame. This works around an iced
    /// 0.14 software-renderer damage limitation: the `tiny-skia`/`softbuffer`
    /// compositor diffs each frame's layers against a buffer-age-indexed history
    /// to compute a minimal damage rectangle, and on Wayland that history goes
    /// stale under fast, continuous updates (e.g. every keystroke while typing),
    /// producing visible tearing as the partial redraw lands on a buffer whose
    /// prior contents don't match what was diffed against. The `pick_list` label
    /// garbling this originally worked around (a programmatic label change with no
    /// pointer event over the widget leaves stale glyph halves on screen) is the
    /// same class of bug. Nudging the background colour by 1/255 makes iced's
    /// `present` see a changed clear-colour every frame and always take the
    /// full-surface redraw path, trading the partial-damage optimisation (cheap
    /// for this app's small window) for correctness. Same class of bug as the
    /// vendored `text_editor`'s repaint gotcha.
    repaint_nudge: bool,
    /// Frames still owed a forced full repaint after a scroll. The nudge above
    /// only fires on an `update`, so the *last* wheel step of a gesture — with no
    /// message behind it — can leave the software renderer's stale partial-damage
    /// frame on screen until the next unrelated event ("clears, but not right
    /// away"). While this is non-zero, [`Shell::subscription`] drives a
    /// `window::frames` tick that emits [`Message::ScrollSettle`], so a couple of
    /// guaranteed full repaints land right after the gesture; it then decays to 0
    /// and the per-frame subscription drops, keeping the app idle-quiet.
    scroll_settle: u8,
    /// The current window width in logical pixels (#70), tracked from
    /// `window::Event::Resized`. The tab strip reads it to decide when the tabs
    /// overflow their strip and collapse the extras into a `▾` dropdown — `view`
    /// has no other way to learn the available width, and because the chrome bars
    /// span the whole window, the window width *is* the strip width. Seeded to the
    /// default window width until the first resize event lands.
    window_width: f32,
    /// Whether the tab-overflow menu is open (#70) — the `▾ N more` control on the
    /// tab strip lists the tabs that don't fit; this drives its card in `view`.
    /// Shell-only chrome, like [`Shell::drag_hover`]; selecting a tab closes it.
    tabs_menu_open: bool,
    /// The status-bar and bracket-highlight readouts for the active document,
    /// refreshed once per state change by [`Shell::update`] and only *read* by
    /// [`Shell::view`] (#126) — see [`Readouts`] for why `view` must not derive
    /// them itself. Always in step with the active editor's caret: nothing moves
    /// that caret outside `dispatch`, and `update` refreshes after `dispatch`.
    readouts: Readouts,
    /// The sorted, de-duplicated set of files the external-change watch covers
    /// (#51) — every titled tab's path. This *is* the identity key of
    /// [`Shell::watch_subscription`]: when it changes (a tab opened, closed, or
    /// saved-as), iced rebuilds the watcher over the new set, so the watch always
    /// tracks exactly the open files and no watch outlives its tab. Refreshed by
    /// [`Shell::apply_core`] only when the set actually changes, so the
    /// subscription poll iced makes after every update hands over an `Arc` clone
    /// instead of re-collecting, cloning and sorting every tab's path (#126).
    watched: Arc<[PathBuf]>,
}

impl Shell {
    /// The real startup path used by `main`: build the default shell, then apply
    /// the preferences already loaded from disk (#38). `main` reads the file once
    /// — for the first-paint UI font *and* here — and passes the snapshot in, so
    /// startup no longer reads the config twice (#96). `files` are the `FILE`
    /// arguments from the command line (#92). Kept separate from [`Shell::new`]
    /// so the headless tests get a deterministic default shell that never reads
    /// the user's real config.
    fn boot_with(prefs: core::Preferences, files: Vec<PathBuf>) -> (Self, Task<Message>) {
        let (mut shell, task) = Self::new();
        // Font size / word-wrap are read live from the core by `view`, so simply
        // applying the loaded prefs is enough — no editor rebuild needed.
        shell.core.apply_preferences(&prefs);
        let open = shell.open_startup_files(files);
        // The startup files landed through `dispatch`, not `update`, so refresh
        // the readouts that `update` would have (#126): the first frame must show
        // the focused file's status, not the blank tab's.
        shell.refresh_readouts();
        (shell, Task::batch([task, open]))
    }

    /// Open the files passed on the command line, one tab each (#92) — the
    /// `Exec=notepad-extra %F` desktop entry and the man page's `FILE…` promise.
    /// Each path lands through the same [`Message::FileRead`] arm a dropped file
    /// uses (#42), so an unreadable path (missing, directory, permission) is
    /// skipped without opening a tab, with the error surfaced in the status bar.
    /// A launcher-injected token — an empty argument, or a `-…` switch such as
    /// the `-psn_0_NNNNN` macOS hands a Finder-launched `.app` — is filtered out
    /// first ([`arg_names_a_file`]) so it never reads as a bogus missing file and
    /// raises a spurious "file not found" error on an ordinary first launch.
    /// The reads are deliberately *synchronous*: the window is not up yet, and
    /// dispatching the results in argv order is what guarantees the tabs appear
    /// in argument order with the **last** file focused — a `Task` per file
    /// would land in whatever order the reads complete. (Finder on macOS hands
    /// files over as Apple open-file events rather than argv; that path is a
    /// documented follow-up — argv still covers the terminal and `open --args`.)
    fn open_startup_files(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let tasks: Vec<Task<Message>> = paths
            .into_iter()
            // Drop launcher-injected non-file tokens before reading, so an
            // ordinary launch never raises a spurious error (see the fn's docs).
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
        // Seed the cache with the initial document's buffer so `active_editor`
        // has a value to return before the first `apply_core` runs (#94).
        let mut editors = HashMap::new();
        editors.insert(
            core.active_doc().id,
            text_editor::Content::with_text(core.active_doc().content()),
        );
        let title = window_title(&core);
        // Seed the readouts for the blank document so the first frame — drawn
        // before any `update` — already has values to show (#126).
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
                // iced's default window is 1024×768; the first `Resized` event
                // corrects this to the real width almost immediately (#70).
                window_width: 1024.0,
                tabs_menu_open: false,
                readouts,
                // The initial document is untitled: nothing to watch yet.
                watched: Arc::from(Vec::new()),
            },
            Task::none(),
        )
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    /// The iced entry point. Dispatches the message, then flips
    /// [`Shell::repaint_nudge`] so the next frame forces a full repaint — see the
    /// field's docs for the underlying iced damage limitation this dodges (#32) —
    /// and refreshes the cached [`Readouts`] that frame will show (#126).
    ///
    /// The exceptions are [`Message::EditorCursorMoved`], which only records the
    /// pointer position for the context-menu anchor (#97 item 3) and paints
    /// nothing, and [`Message::WindowResized`], which records geometry the resize
    /// itself already repaints. The first arrives on *every* pointer motion over
    /// the editor, so nudging it would force a full-window software repaint on
    /// each one — the very churn the nudge exists to avoid. Neither can move the
    /// caret or touch a document, so neither can stale the readouts, and both
    /// skip the nudge and the refresh. The scroll messages ([`Message::ScrollNudge`],
    /// [`Message::ScrollSettle`] and the widget's `Scroll` action) are the other
    /// way round: they exist to repaint, so they keep the nudge, but they cannot
    /// move the caret either, so they skip the refresh — otherwise one wheel tick
    /// would run the bracket scan up to five times, three of them per frame.
    /// Every other message is a potential state change and does both.
    fn update(&mut self, message: Message) -> Task<Message> {
        let changes_state = !matches!(
            message,
            Message::EditorCursorMoved(_) | Message::WindowResized(_)
        );
        // Scrolling needs the nudge (that is what `ScrollNudge` and the
        // `ScrollSettle` frames exist for) but moves no caret and touches no
        // document, so the readouts stay valid. One wheel tick is a `Scroll`
        // action, a nudge and three settle frames; refreshing on each would run
        // the bracket scan — O(document) for an unmatched opener — up to five
        // times per tick, three of them once per frame (#126).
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

    /// The active chrome colour tokens (#70), selected by the core's light/dark
    /// [`core::ThemeMode`]. The single source of truth for every hand-styled
    /// widget in [`Shell::view`]; [`Shell::theme`] derives the coarse `iced::Theme`
    /// from the same choice for the widgets we don't hand-style.
    fn tokens(&self) -> theme::Tokens {
        tokens_for(self.core.theme())
    }

    /// The application background style. Painted from the token `app_bg` (#70) so
    /// the window backdrop matches the custom chrome; when [`Shell::repaint_nudge`]
    /// is set it nudges the clear colour imperceptibly to force iced's software
    /// compositor into a full redraw (see the field's docs).
    fn app_style(&self, theme: &iced::Theme) -> iced::theme::Style {
        use iced::theme::Base;
        let mut style = theme.base();
        style.background_color = self.tokens().app_bg;
        if self.repaint_nudge {
            style.background_color.b = (style.background_color.b - 1.0 / 255.0).max(0.0);
        }
        style
    }

    /// The active `iced::Theme` for the whole app (#36/#70), a custom theme carrying
    /// the [`tokens`](Self::tokens)' palette so the widgets the shell does *not*
    /// hand-style (pick-list menus, the editor's internal gutter / active-line /
    /// selection) still land in the right colours. iced reads this every frame, so a
    /// theme toggle repaints the chrome; the editor's syntect highlight theme is
    /// paired separately in [`Shell::view`] via the same `ThemeMode`.
    ///
    /// A clone of a theme built once per mode ([`app_theme`]): `iced::Theme`'s
    /// custom variant is an `Arc`, so the per-frame cost is one reference-count
    /// bump instead of a `String`, an `Arc` and a full extended-palette
    /// generation (#126).
    fn theme(&self) -> iced::Theme {
        app_theme(self.core.theme())
    }

    /// The active tab's editor buffer. Its key is present by invariant:
    /// [`Shell::sync_editor_cache`] inserts a buffer for every document in
    /// `core.docs` on every `apply_core`, and the active document is always one
    /// of them — so the lookup can't miss (#94).
    fn active_editor(&self) -> &text_editor::Content {
        self.editors
            .get(&self.core.active_doc().id)
            .expect("active tab has an editor buffer")
    }

    /// The active tab's editor buffer, mutably. Present by the same invariant as
    /// [`Shell::active_editor`]. `id` is copied out first so the immutable read
    /// of `core` doesn't overlap the mutable borrow of `editors`.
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
                // A Save-As writes to a freshly-picked path, so any pending
                // stale-save overwrite prompt for the old file is moot (#51).
                self.confirm_overwrite = None;
                self.apply_core(core::Message::SaveAsRequested, Resync::No)
            }
            // Undo/redo rewrite the text in the core, which hands back the exact
            // edit (`Effect::ApplyEdit`) for the shell to apply to the buffer in
            // place (#137). Reached from the toolbar and the Ctrl+Z /
            // Ctrl+Shift+Z / Ctrl+Y accelerators (#39).
            Message::Undo => self.apply_core(core::Message::Undo, Resync::No),
            Message::Redo => self.apply_core(core::Message::Redo, Resync::No),
            // `Resync::No`: the per-tab cache already holds this tab's buffer, so
            // selecting it shows that tab's own caret and scroll instead of
            // rebuilding at the top — the crux of #94. (A first-ever selection of
            // a tab that has no cached buffer is covered by `sync_editor_cache`'s
            // lazy create.)
            Message::TabSelected(i) => {
                // Selecting a tab (including from the overflow menu) dismisses that
                // menu — the chosen tab is now active and kept inline (#70).
                self.tabs_menu_open = false;
                self.apply_core(core::Message::TabSelected(i), Resync::No)
            }
            // `Resync::No`: closing a clean tab (or a save-then-close) makes another
            // tab active, which keeps its own cached buffer, caret and scroll (see
            // `sync_editor_cache`); a *dirty* tab only yields a `ConfirmClose`, so
            // the editor must be left untouched (no caret jump) until the user
            // answers.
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

            // Quit / window-close guard (#69). The request routes through the core,
            // which either exits at once (nothing dirty) or raises `ConfirmQuit` for
            // the shell to show the quit-all bar; the answer maps back to the core.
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
                // Cursor moves / selection must not touch the core; only real
                // edits change the buffer and (maybe) the dirty flag.
                let is_edit = action.is_edit();
                self.active_editor_mut().perform(action);
                if is_edit {
                    // A real edit means the user has moved on: clear any stale
                    // read/save error so the status row (Ln/Col, …) returns
                    // instead of staying hidden behind the banner (#97 item 7).
                    self.error = None;
                    let text = self.active_editor().text();
                    // The editor owns the text now — don't clobber it by resyncing.
                    self.apply_core(core::Message::Edited(text), Resync::No)
                } else {
                    Task::none()
                }
            }

            // A picked or dropped file takes the same path: read it off-thread,
            // then land the bytes as `FileRead`. `FileRead`'s error arm already
            // skips a failed read (missing / directory / non-UTF-8) without
            // opening a tab, which is exactly the drag-and-drop skip behaviour
            // the #42 test focus asks for — so a dropped directory or binary is
            // handled for free.
            Message::OpenPicked(Some(path)) => Self::read_into_tab(path),
            Message::OpenPicked(None) => Task::none(),
            Message::FileDropped(path) => {
                // The drop lands the files, so the hover is over — lower the
                // overlay. (A multi-file drop fires one `FileDropped` each; each
                // simply re-clears the already-cleared flag.)
                self.drag_hover = false;
                Self::read_into_tab(path)
            }
            // Drag hover phases (#42): raise the overlay while a file is over the
            // window, lower it if the drag leaves without dropping.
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
                    // Fingerprint the file now, while we hold its bytes, so the
                    // external-change watch has a baseline from the moment the tab
                    // opens (#51) — no second read. This goes first: the decode
                    // below consumes the buffer.
                    let disk = Some(watch::fingerprint(&path, &bytes));
                    // Auto-detect the encoding from the raw bytes (#50); a binary
                    // or non-UTF-8 file decodes lossily rather than erroring (#59).
                    // By value, so the common case — valid UTF-8 — becomes the
                    // buffer `String` with no copy at all (#126).
                    let (content, encoding) = core::encoding::decode_owned(bytes);
                    // Large-file guard (#102): the vendored editor shapes every
                    // line up front, so a huge file is slow to open. Stash the
                    // decoded buffer and ask before loading rather than freezing
                    // the UI unexpectedly; `LargeOpenConfirmed` finishes the load.
                    // Queued behind any file already waiting (#148).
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

            // The user accepted the large-file confirm bar (#102): load the
            // buffer stashed at read time, exactly as the non-large path would.
            // Only the front of the queue, and only if the answer was given for
            // it; the next waiting file keeps its turn.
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

            // The user declined (#102): drop the front buffer, open nothing.
            // Any other waiting file is still offered (#148).
            Message::LargeOpenCancelled(id) => {
                self.take_large_open(id);
                Task::none()
            }

            // A reopen (#50): the tab's bytes were re-read; *strictly* re-decode
            // them under the picked encoding. If the bytes aren't valid in it the
            // reopen is refused (banner set, buffer untouched), the same way a
            // lossy save is blocked; otherwise replace that tab's buffer.
            Message::FileReloaded {
                id,
                encoding,
                result,
            } => match result {
                // Fingerprint the file for the external-change baseline (#51)
                // *before* the strict re-decode, which takes the bytes by value so
                // a valid UTF-8 reopen is the buffer itself, uncopied (#126).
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

            // A reload from disk after an external change (#51): decode the bytes
            // *tolerantly* under the tab's encoding (a reload reopens the file as
            // it now is, so it must never fail the way a strict reopen can) and
            // fingerprint the fresh file as the new baseline.
            Message::DiskReloaded {
                id,
                encoding,
                result,
            } => match result {
                Ok(bytes) => {
                    self.error = None;
                    // Fingerprint first (#51): the decode consumes the buffer so a
                    // UTF-8 reload is never copied (#126).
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
            // A cancelled save picker: tell the core so any "save before closing"
            // is dropped rather than left to fire on a later, unrelated save (#31).
            Message::SavePicked { id, path: None } => {
                self.apply_core(core::Message::SaveAbandoned { id }, Resync::No)
            }

            Message::Saved { id, path, result } => match result {
                // The write's own task fingerprinted the bytes it wrote (#51), so
                // this becomes the new baseline and our own save is never mistaken
                // for an external change.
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
                    // The write failed: likewise drop any pending close (#31).
                    self.apply_core(core::Message::SaveAbandoned { id }, Resync::No)
                }
            },

            // ---- External-change watch (#51) ----
            // The watch reported changes to these open files. For each, do the
            // cheap stat gate against the tab's baseline; a real change (or a gone
            // file) turns into a `core::Message::DiskChanged`.
            Message::DiskEvent(paths) => {
                // Resolve the affected tabs first, copying out id + baseline so we
                // no longer borrow `self.core` when we call `apply_core` below.
                let targets: Vec<(TabId, Option<DiskMeta>, PathBuf)> = paths
                    .into_iter()
                    .filter_map(|path| {
                        self.core
                            .docs
                            .iter()
                            .find(|d| d.path.as_deref() == Some(path.as_path()))
                            .map(|d| (d.id, d.disk_meta().copied(), path))
                    })
                    .collect();
                let mut tasks = Vec::new();
                for (id, baseline, path) in targets {
                    match std::fs::metadata(&path) {
                        // Gone / unreadable — report it at once (no bytes to hash).
                        Err(_) => {
                            tasks.push(self.apply_core(
                                core::Message::DiskChanged { id, meta: None },
                                Resync::No,
                            ))
                        }
                        Ok(md) => {
                            let len = md.len();
                            let modified = md.modified().ok();
                            // Cheap gate: an unchanged mtime+len is no content
                            // change to report — skip the (possibly large) re-read.
                            if baseline.is_some_and(|b| b.len == len && b.modified == modified) {
                                continue;
                            }
                            // Changed (or no baseline): hash off-thread, then report.
                            let p = path.clone();
                            tasks.push(Task::perform(
                                async move {
                                    std::fs::read(&p).ok().map(|bytes| DiskMeta {
                                        modified,
                                        len,
                                        hash: watch::hash_bytes(&bytes),
                                    })
                                },
                                move |meta| Message::DiskChangeObserved { id, meta },
                            ));
                        }
                    }
                }
                Task::batch(tasks)
            }
            Message::DiskChangeObserved { id, meta } => {
                self.apply_core(core::Message::DiskChanged { id, meta }, Resync::No)
            }
            // The disk-changed bar's "Reload" (discard my edits, take the disk copy).
            Message::ReloadChangedFile => {
                let id = self.core.active_doc().id;
                self.apply_core(core::Message::ReloadFromDisk { id }, Resync::No)
            }
            // The disk-changed bar's "Keep mine" / "Keep in editor" (dismiss, adopt
            // the disk state as baseline, keep the buffer).
            Message::KeepMyChanges => {
                let id = self.core.active_doc().id;
                self.apply_core(core::Message::KeepMine { id }, Resync::No)
            }
            // The stale-save bar's "Overwrite" — proceed with the held-back write.
            Message::OverwriteConfirmed => match self.confirm_overwrite.take() {
                Some(pending) => self.apply_core(
                    core::Message::OverwriteConfirmed { id: pending.id },
                    Resync::No,
                ),
                None => Task::none(),
            },
            // The stale-save bar's "Cancel" — abandon the write, touch nothing.
            Message::OverwriteCancelled => {
                self.confirm_overwrite = None;
                Task::none()
            }

            // Clear the error banner on demand (#97 item 7). No core round-trip:
            // the error slot is shell-only chrome, so dropping it just re-reveals
            // the status row on the next frame.
            Message::DismissError => {
                self.error = None;
                Task::none()
            }

            // Rendering-only: `update` flips the repaint nudge for this frame, and
            // arming the settle counter keeps a couple more full repaints coming
            // right after the gesture so the last scroll step can't strand a stale
            // frame (see `scroll_settle`). No state to touch beyond that.
            Message::ScrollNudge => {
                self.scroll_settle = 3;
                Task::none()
            }
            // A settle-window frame tick: `update` already flipped the nudge for a
            // full repaint; here we just count the window down toward idle.
            Message::ScrollSettle => {
                self.scroll_settle = self.scroll_settle.saturating_sub(1);
                Task::none()
            }

            // Record the window width for the tab strip's overflow decision (#70).
            // Pure geometry, no core round-trip and no repaint nudge (see the
            // variant docs) — the resize itself already repaints.
            Message::WindowResized(width) => {
                self.window_width = width;
                Task::none()
            }

            // Show / hide the tab-overflow menu (#70). Pure shell chrome, like the
            // About / find toggles — no core round-trip.
            Message::ToggleTabsMenu => {
                self.tabs_menu_open = !self.tabs_menu_open;
                Task::none()
            }

            // ---- Editor context menu (#97 item 3) ----
            // Track the pointer so a right-click can open the menu where the
            // cursor is. Trivial by design — and the one message `update` does
            // not repaint for (see there).
            Message::EditorCursorMoved(pos) => {
                self.cursor_in_editor = pos;
                Task::none()
            }
            // Right-click raises the menu at the tracked cursor; a later action
            // or an outside click (the dismiss backdrop) lowers it. Both are
            // shell-only chrome.
            Message::ContextMenuOpened => {
                self.context_menu = Some(self.cursor_in_editor);
                Task::none()
            }
            Message::ContextMenuDismissed => {
                self.context_menu = None;
                Task::none()
            }
            // Copy the selection to the clipboard (a runtime `Task`, no Cargo
            // dep). Nothing selected → nothing to copy; just close the menu.
            Message::ContextCopy => {
                self.context_menu = None;
                match self.active_editor().selection() {
                    Some(sel) if !sel.is_empty() => iced::clipboard::write(sel),
                    _ => Task::none(),
                }
            }
            // Cut = copy, then delete the selection. The delete rides the normal
            // `Edit` path (below), so it clears any error banner and joins the
            // undo history exactly like a typed deletion. No selection → no-op.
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
            // Paste reads the clipboard off-thread; the bytes come back as
            // `ContextPasteReady`.
            Message::ContextPaste => {
                self.context_menu = None;
                iced::clipboard::read().map(Message::ContextPasteReady)
            }
            // Route the pasted text through the same `Edit(Paste …)` an editor
            // Ctrl+V produces, so it lands as one undoable edit via the core.
            // An empty / unavailable clipboard is simply nothing to paste.
            Message::ContextPasteReady(Some(text)) if !text.is_empty() => {
                self.dispatch(Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Paste(std::sync::Arc::new(text)),
                )))
            }
            Message::ContextPasteReady(_) => Task::none(),
            // Select All is a pure selection move (not an edit), so it reuses the
            // widget's own `SelectAll` through the shared `Edit` path.
            Message::ContextSelectAll => {
                self.context_menu = None;
                self.dispatch(Message::Edit(text_editor::Action::SelectAll))
            }

            // ---- Find / Replace / Go-to-line (#33) ----
            // The toolbar button toggles rather than opens, but the *opening* half
            // focuses the query field just as Ctrl+F does (#128) — clicking "Find"
            // and still having to click the box would be the same papercut.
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
            // Idempotent open (#39): only ask the core to open if it isn't already,
            // so a repeated Ctrl+F never toggles the bar shut. The focus (#128) is
            // unconditional, though — Ctrl+H on an already-open bar should still
            // move the caret to the replacement field — and is chained *after* the
            // open so the widget exists to receive it.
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
            // Replaces rewrite the text in the core; its `ApplyEdit` updates the
            // buffer in place before its `RevealRange` selects the result (#137).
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
                Err(_) => Task::none(), // ignore non-numeric input, never panic
            },

            // Zoom changes only the app-wide font size the view reads; it never
            // rewrites the buffer, so `Resync::No` leaves the editor untouched.
            Message::ZoomIn => self.apply_core(core::Message::ZoomIn, Resync::No),
            Message::ZoomOut => self.apply_core(core::Message::ZoomOut, Resync::No),
            Message::ZoomReset => self.apply_core(core::Message::ZoomReset, Resync::No),
            Message::ToggleWordWrap => self.apply_core(core::Message::ToggleWordWrap, Resync::No),
            // The gutter is a view-only preference the editor reads from
            // `show_line_numbers()`; it never rewrites the buffer, so `Resync::No`.
            Message::ToggleLineNumbers => {
                self.apply_core(core::Message::ToggleLineNumbers, Resync::No)
            }
            // Theme is a view-only preference read from `theme()`; it never
            // rewrites the buffer, so `Resync::No`. The editor re-highlights
            // because its highlighter `Settings.theme` changes (#36).
            Message::ToggleTheme => self.apply_core(core::Message::ToggleTheme, Resync::No),
            Message::SetEditorFont(family) => {
                self.apply_core(core::Message::SetEditorFont(family), Resync::No)
            }
            Message::SetUiFont(family) => {
                self.apply_core(core::Message::SetUiFont(family), Resync::No)
            }

            // Language selection (#32). Map the picker label to a core choice:
            // "Auto-detect" clears the override, a group-header separator is inert,
            // any other label pins that syntax. Per-tab, no content resync.
            Message::SetLanguage(label) => {
                if is_group_header(&label) {
                    Task::none()
                } else {
                    let choice = (label != AUTO_DETECT_LABEL).then_some(label);
                    self.apply_core(core::Message::SetLanguage(choice), Resync::No)
                }
            }

            // Line & text operations (#54): map the picked label to a `TextOp`
            // (a header / unknown label is inert), read the editor's live
            // selection, and dispatch. The core's `ApplyEdit` rewrites the buffer
            // in place (#137) and re-selects the transformed span for a real
            // selection.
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

            // Encoding selection (#50/#59/#103): always a *convert* — set the tab's
            // save encoding, mark it dirty, and re-encode on the next Save (a lossy
            // save is blocked). The core ignores an unknown label.
            Message::SetEncoding(label) => {
                self.apply_core(core::Message::SetEncoding(label), Resync::No)
            }
            // "Reopen as…" (#50): re-read the file's bytes and strictly re-decode
            // them under the chosen encoding, recovering from a wrong auto-detect.
            // The core emits `ReadFileAs` for a titled tab and ignores an untitled one.
            Message::ReopenAs(label) => self.apply_core(core::Message::ReopenAs(label), Resync::No),

            // The preferences write landed (#38). Its result is deliberately
            // swallowed so a failed save never disrupts editing. Clear the
            // in-flight flag and, if changes arrived while it ran, write the
            // latest coalesced snapshot now (#96).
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
            // The core decides whether the URL is safe to open; an unsafe one
            // yields no effect, so nothing reaches the OS handler.
            Message::OpenLink(url) => self.apply_core(core::Message::OpenUrl(url), Resync::No),
            // The external open finished; its result is swallowed (see the doc on
            // `Message::LinkOpened`).
            Message::LinkOpened => Task::none(),

            // Escape (#39): dismiss the top-most transient panel, About first then
            // the find bar; a no-op otherwise. The
            // vendored editor separately unfocuses on Escape, which is harmless.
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

    /// Read `path` off-thread and land the bytes as [`Message::FileRead`]. The
    /// single reader shared by the open picker (`Effect::ReadFile`) and drag-and-
    /// drop (`Message::FileDropped`, #42): both a chosen and a dropped file open
    /// the very same way, and `FileRead`'s error arm skips a failed read (missing
    /// / directory / permission) without opening a tab. Reads raw bytes so the
    /// encoding is detected on arrival (#50); content is never a read error.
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

    /// Passive subscriptions: global keyboard shortcuts (#39) and drag-and-drop
    /// file opening (#42), surfaced as raw runtime events and mapped to shell
    /// messages by [`on_event`] (which fans out to [`on_key`] / [`on_window_event`]),
    /// plus the external-change filesystem watch (#51).
    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            iced::event::listen_with(on_event),
            self.watch_subscription(),
        ];
        // While settling after a scroll, tick every frame so each one forces a
        // full repaint (see `scroll_settle`); once the counter hits 0 this
        // subscription drops and the app goes back to redrawing only on demand.
        if self.scroll_settle > 0 {
            subs.push(iced::window::frames().map(|_| Message::ScrollSettle));
        }
        Subscription::batch(subs)
    }

    /// A filesystem watch over every titled tab's file (#51). Keyed by the sorted
    /// set of watched files, so opening, closing, saving-as or renaming a tab
    /// re-keys the subscription and iced tears down the old watcher and builds a
    /// new one — which is what keeps watch handles from leaking across tab churn.
    /// An empty set (only untitled tabs) runs no watcher at all. The key is the
    /// cached [`Shell::watched`] `Arc`: it hashes by content, so the identity
    /// semantics are unchanged, but the per-poll cost is one reference-count bump
    /// rather than a rebuild of the whole set (#126).
    fn watch_subscription(&self) -> Subscription<Message> {
        if self.watched.is_empty() {
            Subscription::none()
        } else {
            Subscription::run_with(Arc::clone(&self.watched), watch_worker)
        }
    }

    /// Bring [`Shell::watched`] up to date with the documents' paths (#51/#126):
    /// collect every titled tab's path *by reference*, sort and de-duplicate, and
    /// only when that differs from the current set allocate a new shared slice.
    /// So the steady state — any message that opens, closes or renames no tab —
    /// costs a handful of path compares and a small scratch `Vec` of references,
    /// and the subscription key stays the very same `Arc`.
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

    /// Fingerprint document `id`'s file from `bytes` already in hand (#51). `None`
    /// if the tab has no path — nothing on disk to baseline against.
    fn disk_fingerprint(&self, id: TabId, bytes: &[u8]) -> Option<DiskMeta> {
        self.core
            .docs
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.path.as_ref())
            .map(|path| watch::fingerprint(path, bytes))
    }

    /// Feed one message through the pure core, run every [`Effect`] it returns,
    /// and rebuild an editor buffer from the core when the message rewrote that
    /// document's text underneath it. `resync` names which buffer (see
    /// [`Resync`]): [`Resync::No`] for `Edited`, whose text *came from* the
    /// editor and must not be overwritten.
    fn apply_core(&mut self, msg: core::Message, resync: Resync) -> Task<Message> {
        let effects = core::update(&mut self.core, msg);
        self.sync_editor_cache(resync);
        self.refresh_watched();
        let tasks: Vec<Task<Message>> = effects.into_iter().map(|e| self.run_effect(e)).collect();
        Task::batch(tasks)
    }

    /// Pop the front of the large-file queue if `id` names it (#148). The bar
    /// only ever shows the front, so an answer for any other id is stale: a
    /// click made before the bar moved on to the next file, typically while
    /// the previous file's load froze the UI. It is dropped rather than
    /// applied to a file whose prompt the user has not seen.
    fn take_large_open(&mut self, id: u64) -> Option<PendingLargeOpen> {
        if self.confirm_large_open.front()?.id == id {
            self.confirm_large_open.pop_front()
        } else {
            None
        }
    }

    /// Reconcile the per-tab editor cache with the core's documents after an
    /// update (#94), in three passes — the first two skipped when the cache's
    /// keys already mirror the documents exactly (#126):
    ///
    /// 1. **Prune** buffers whose tab has closed, so the map can't grow without
    ///    bound as tabs open and close.
    /// 2. **Create** a buffer for any tab that lacks one — a `NewTab`, an opened
    ///    file, the initial document — seeded from that document's text. A tab
    ///    that already owns a buffer keeps it, caret and scroll intact: that is
    ///    the whole point of the cache, and why a plain tab switch passes
    ///    [`Resync::No`].
    /// 3. **Rebuild** the one buffer `resync` names, the document whose text the
    ///    core replaced out from under the editor (a new tab, a load, a reload
    ///    or a reopen). Undo, redo, replace and the text operations are not
    ///    rebuilt: they reach the buffer as an exact edit
    ///    ([`Shell::apply_edit_to_buffer`], #137). That is the active tab's buffer for most messages, but a
    ///    reload or reopen names its own document: its file read can finish
    ///    after the user has switched tabs, and rebuilding the active buffer
    ///    instead left the reloaded tab showing stale text (#143). `Edited`
    ///    passes [`Resync::No`]: its text *came from* the editor.
    ///
    /// Note there is no longer an "active document changed → rebuild" branch: a
    /// changed active document that already owns a buffer is deliberately left
    /// untouched, so a save-before-close (#31) that moves onto the surviving tab
    /// — like any tab switch — restores that tab's remembered caret rather than
    /// jumping to the top.
    fn sync_editor_cache(&mut self, resync: Resync) {
        // Fast path (#126): the cache already holds exactly the live documents —
        // the same count, and every document's id present (ids are unique, so
        // that is a bijection) — which is every update but a tab open or close.
        // Then passes 1 and 2 have nothing to do and the `HashSet` pass 1 needs
        // is never built; this runs on *every* message that reaches the core,
        // including each keystroke.
        let in_step = self.editors.len() == self.core.docs.len()
            && self
                .core
                .docs
                .iter()
                .all(|d| self.editors.contains_key(&d.id));
        if !in_step {
            // 1. Prune buffers for tabs that no longer exist.
            let live: HashSet<TabId> = self.core.docs.iter().map(|d| d.id).collect();
            self.editors.retain(|id, _| live.contains(id));

            // 2. Lazily create a buffer for any tab that lacks one.
            for doc in &self.core.docs {
                self.editors
                    .entry(doc.id)
                    .or_insert_with(|| text_editor::Content::with_text(doc.content()));
            }
        }

        // 3. Rebuild the buffer of the document the core rewrote, if it is
        //    still open (a reload for a tab closed meanwhile rewrites nothing).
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

    /// Apply a rewrite the core made to document `id` (undo, redo, replace, a
    /// text operation) to that tab's editor buffer in place (#137). Rebuilding
    /// the buffer from the whole text made cosmic-text reshape every line,
    /// about 1.1 s per Ctrl+Z at 20k lines, and threw away the scroll position;
    /// an in-place edit reshapes only the lines it touches.
    ///
    /// The buffer still holds the text from before the edit. If that text has
    /// no `\r`, its lines are the core's `\n`-lines, so the line index finds
    /// the edit's start in O(log n) and the removed text itself gives the end.
    /// That holds exactly when neither the document now nor the removed text
    /// holds a `\r`: the cached flag plus a scan of the removed text, O(edit).
    /// Otherwise both ends come from the buffer's own lines ([`cr_edit_span`],
    /// #153).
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

    /// Open the find bar, seeding the query from a single-line selection (#97
    /// item 1): a selection with no newline
    /// prefills the field, while a multi-line or empty selection opens it as-is.
    /// Either way opening never moves the caret (item 2) — the core recounts but
    /// leaves the search until Enter / Find Next.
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

    /// Queue a preferences snapshot for persistence, serialising and coalescing
    /// concurrent writes (#96). At most one write is ever in flight: if one is
    /// already running, the snapshot is stashed in [`Shell::pending_prefs`]
    /// (replacing any earlier stash, so only the newest survives) and written
    /// once the current one lands — see [`Message::PreferencesSaved`]. This keeps
    /// a rapid burst of changes (holding Ctrl+"+") from racing several
    /// out-of-order writes, where an older snapshot could win the disk.
    fn queue_prefs_write(&mut self, prefs: core::Preferences) -> Task<Message> {
        if self.prefs_writing {
            self.pending_prefs = Some(prefs); // coalesce: keep only the latest
            Task::none()
        } else {
            self.prefs_writing = true;
            prefs_write_task(prefs)
        }
    }

    /// Turn one core [`Effect`] into a real side effect.
    fn run_effect(&mut self, effect: Effect) -> Task<Message> {
        match effect {
            Effect::SetTitle { title, dirty } => {
                self.title = format_title(&title, dirty);
                Task::none()
            }
            Effect::PickOpenPath => Task::perform(pick_open(), Message::OpenPicked),
            Effect::ReadFile(path) => Self::read_into_tab(path),
            // A reopen (#50): re-read the tab's bytes off-thread and strictly
            // re-decode them under the chosen encoding on arrival
            // (`Message::FileReloaded`).
            Effect::ReadFileAs { id, path, encoding } => Task::perform(
                async move { core::io::read_file_bytes(&path) },
                move |result| Message::FileReloaded {
                    id,
                    encoding,
                    result,
                },
            ),
            // Reload a file changed on disk (#51): re-read its bytes off-thread;
            // `Message::DiskReloaded` decodes them tolerantly and replaces the tab.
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
                    // Encode for the target encoding first (#50): an unrepresentable
                    // character makes `encode_for_save` return `Err`, which flows to
                    // the `Message::Saved` error arm and blocks the write, leaving the
                    // file untouched (#103's defined lossy-save policy). On success the
                    // encoded bytes are written verbatim, so the BOM and code page land
                    // exactly as chosen.
                    async move {
                        let bytes = core::encoding::encode_for_save(&content, encoding)?;
                        core::io::write_file_bytes(&path, &bytes)?;
                        // Fingerprint what we just wrote (#51): this is the new
                        // on-disk baseline, so the watch event our own write
                        // triggers reads as a no-op rather than a false change.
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
            // Turn a byte range into an editor selection (or a bare caret when
            // empty, e.g. go-to-line). The core hands us offsets on the same
            // canonical text the editor holds; `editor_position` converts them
            // to the (line, byte-column) the widget's cursor speaks, through
            // the document's line index without rescanning the text (#126), or
            // through the buffer's own lines when the text holds a `\r` (#153).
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
            // Surface the close-with-unsaved prompt as an in-app bar (see
            // [`PendingClose`]); the buttons feed back a [`Message::CloseChoiceMade`].
            Effect::ConfirmClose { id, title } => {
                self.confirm_close = Some(PendingClose { id, title });
                Task::none()
            }
            // Surface the quit-with-unsaved prompt as the in-app quit-all bar (#69);
            // the buttons feed back a [`Message::QuitChoiceMade`]. Same rationale as
            // `ConfirmClose` — an in-app bar, not a native dialog, keeps the app
            // offline and headlessly testable.
            Effect::ConfirmQuit { dirty } => {
                self.confirm_quit = Some(dirty);
                Task::none()
            }
            // Surface the stale-save prompt as the in-app overwrite bar (#51): the
            // file changed on disk since we loaded/saved it, so warn before
            // clobbering the newer copy. Same in-app-bar rationale as `ConfirmClose`.
            Effect::ConfirmOverwrite { id, title } => {
                self.confirm_overwrite = Some(PendingOverwrite { id, title });
                Task::none()
            }
            // The core says it is safe to exit (#69): close the sole window, which
            // ends the iced `application`. `window::latest` avoids threading a
            // window id through the deferred save-all-then-quit path, and there is
            // no `iced::exit()` in iced 0.14.
            Effect::Quit => request_exit(),
            // Persist preferences to the config file off the UI thread (#38),
            // coalescing concurrent writes so a burst never persists a stale
            // snapshot (#96) — see [`Shell::queue_prefs_write`].
            Effect::SavePreferences(prefs) => self.queue_prefs_write(prefs),
            // Hand an About-panel link to the OS's browser off the UI thread
            // (#40). The core already vetted the URL; `open_external` re-checks
            // and spawns the handler detached. The result is dropped — the app
            // stays offline and a failed hand-off never interrupts editing.
            Effect::OpenUrl(url) => {
                Task::perform(async move { core::io::open_external(&url) }, |_| {
                    Message::LinkOpened
                })
            }
        }
    }

    /// The status-bar readout for the active document (#37/#55): the value
    /// [`Shell::update`] cached after the last state change, derived from the
    /// pure core plus the editor widget's caret/selection by [`Readouts::of`].
    /// A field read, so `view` may call it on every frame (#126).
    fn status(&self) -> &core::StatusBar {
        &self.readouts.status
    }

    /// The editor's live selection as a byte range `[start, end)`, or `None`
    /// when nothing is selected. Mirrors [`Shell::status`]'s caret/anchor read
    /// (no renderer needed, so it stays headless-testable) and is what a line/
    /// text operation (#54) is scoped to — the core widens or clamps it.
    fn selection_range(&self) -> Option<(usize, usize)> {
        let doc = self.core.active_doc();
        let editor = self.active_editor();
        let cursor = editor.cursor();
        let caret = doc_offset(doc, editor, cursor.position);
        let anchor = cursor.selection.map(|a| doc_offset(doc, editor, a))?;
        Some((anchor, caret))
    }

    /// The bracket pair to highlight for the active document (#41): cached
    /// alongside the status, see [`Shell::status`] and [`Readouts`]. A field read,
    /// where it used to be a bracket scan per frame (#126).
    fn active_bracket(&self) -> Option<BracketHighlight> {
        self.readouts.bracket
    }

    /// Recompute [`Shell::readouts`] from the active document and its editor
    /// buffer (#126). Called by [`Shell::update`] after every message that can
    /// move the caret or change the document, and by [`Shell::boot_with`], whose
    /// startup files land through `dispatch` directly.
    fn refresh_readouts(&mut self) {
        self.readouts = Readouts::of(self.core.active_doc(), self.active_editor());
    }

    /// The UI-chrome font as an [`iced::Font`] (#61), resolved from the persisted
    /// `ui_font` preference. Threaded onto every chrome widget in `view` and the
    /// sub-panels so the UI-font picker applies live (there is no runtime-mutable
    /// app-wide default font in iced).
    fn ui_font(&self) -> iced::Font {
        fonts::resolve(self.core.ui_font())
    }

    /// The label the language picker shows selected (#32): the active tab's
    /// effective language, so auto-detection is reflected (a `.toml` reads "TOML")
    /// and a manual override reads as itself. Always an entry in
    /// [`language_options`], so the `pick_list` renders it as the current choice.
    fn language_picker_selection(&self) -> String {
        self.core.active_doc().language().to_string()
    }

    /// The segmented zoom control (`A− │ A │ A+`, #35) as one Chrome-style group:
    /// three square-cornered [`theme::segment`] cells butting together inside a
    /// single rounded, clipped [`theme::segment_group`] border. The middle cell
    /// shows the current point size and resets it (Ctrl+0, #39) when clicked —
    /// same messages the three toolbar buttons carried before, so behaviour is
    /// unchanged and only the grouping is new.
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

    /// One tab (#70): the 2px accent strip stacked over the body that carries the
    /// select button and the `×` close. Each tab is one visual unit — two buttons
    /// styled to read as a single tab (iced won't let a `button` nest an
    /// interactive child, so this is how the filename and its close stay together).
    /// The active tab is filled with `tab_active_bg`, which equals `app_bg`, so it
    /// folds into the editor rendered directly below; the strip on top is the
    /// Chrome cue. Pinned to `Shrink` width: `column!`/`push` widen a column to
    /// *enclose* its children, so the `Fill` accent strip would otherwise promote
    /// the whole tab to `Fill` — making every tab stretch to an equal share of the
    /// window (and squeezing the `×` off narrow tabs). Back at `Shrink`, tabs size
    /// to `label + ×` and pack left, while the strip still spans each tab's width
    /// via the flex cross-axis pass. `name` comes from the frame's [`TabSplit`]: a
    /// borrowed title for a clean tab, so the label costs no allocation (#126).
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

    /// Each tab's display name plus the split into inline and overflow index
    /// lists, as one [`TabSplit`] (#70). `view` can't measure text, so the widths
    /// are estimated from iced's default ~16px chrome text; the constants cover
    /// the body padding, both buttons' own padding, the `×`, and the row spacing,
    /// and are generous on purpose so the overflow control appears *before* a tab
    /// would clip. Computed once per frame by [`Shell::view`] and shared with
    /// [`Shell::tab_strip`] and [`Shell::tabs_overflow_menu`] so both agree on
    /// which tabs are collapsed (#126).
    fn tab_split(&self) -> TabSplit<'_> {
        let names: Vec<Cow<'_, str>> = self
            .core
            .docs
            .iter()
            .map(|doc| {
                // `dirty()` is an O(1) flag read (#126); only the marker allocates.
                if doc.dirty() {
                    Cow::Owned(format!("{} \u{2022}", doc.title()))
                } else {
                    Cow::Borrowed(doc.title())
                }
            })
            .collect();
        const GLYPH_W: f32 = 9.0;
        const TAB_CHROME_W: f32 = 70.0;
        // Reserved for the `▾ N more` control at the right end of the strip.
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

    /// The Chrome-style tab strip (#70): content-sized tabs packed from the left,
    /// with any that overflow the strip width collapsed behind a `▾ N more` button
    /// (rather than a scrollbar) that toggles [`Shell::tabs_overflow_menu`]. The
    /// active tab is always kept inline so it stays visible. The bar spans the full
    /// width in `tabs_bg`, which the active tab (`app_bg`) sits proud of.
    fn tab_strip<'a>(
        &'a self,
        ui: iced::Font,
        t: theme::Tokens,
        split: &TabSplit<'a>,
    ) -> Element<'a, Message> {
        let active = self.core.active;
        let mut tabs = row![].spacing(0);
        for &i in &split.visible {
            // Cloning a borrowed (clean) name is a pointer copy; only a dirty
            // tab's marked name is a real `String` clone (#126).
            tabs = tabs.push(Self::tab_widget(
                i,
                split.names[i].clone(),
                i == active,
                ui,
                t,
            ));
        }
        if !split.overflow.is_empty() {
            // Accent "on" look while the menu is open, matching the toolbar toggles.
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

    /// The tab-overflow menu (#70): a card listing every tab collapsed off the
    /// strip — each a select button plus its `×` close. Floated over the editor's
    /// top-right (see `view`), so it drops from under the `▾ N more` button and
    /// covers the editor body rather than displacing it. It sizes to a fixed,
    /// readable width and clips over-long names. Returns an empty element when
    /// nothing has overflowed, so a stale open flag (e.g. after the window was
    /// widened) renders nothing.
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
        // Cap the card height and scroll the list inside it, so a long overflow
        // list can't push the editor off-screen. A scroll *within the menu* is
        // fine — it's the tab strip itself that must not scroll. `ROW_H` is a
        // per-row height estimate; the cap is what actually bounds the card.
        const ROW_H: f32 = 34.0;
        const MAX_H: f32 = 360.0;
        let list_h = (split.overflow.len() as f32 * ROW_H).min(MAX_H);
        let card = container(scrollable(list).height(Length::Fixed(list_h)))
            .padding(6)
            .width(Length::Fixed(260.0))
            .clip(true)
            .style(theme::card(t));
        // Fill the editor area and pin the card to the top-right, a few px in from
        // the corner, so it floats from under the `▾ N more` button. The fill area
        // is transparent and non-interactive, so off-card clicks fall through to
        // the dismiss backdrop below it in the stack.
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
        // The UI-chrome font (#61), resolved from the persisted preference and
        // applied to every chrome widget below so the UI-font picker takes effect
        // *live* (iced has no app-wide runtime default font — each widget must
        // carry it). `Font` is `Copy`, so `ui` is threaded by value.
        let ui = self.ui_font();
        // Every chrome colour comes from the active theme's tokens (#70); `Tokens`
        // is `Copy`, so `t` threads into each `.style()` closure by value.
        let t = self.tokens();
        // Theme toggle (#36): the label names the theme you'll switch *to* —
        // clearer than a lit on/off state (which read as if "Dark" labelled the
        // current mode). The moon/sun glyphs are both in the bundled DejaVu Sans
        // Mono; a 🌙 emoji is not, so ☾ stands in for it.
        let theme_label = if self.core.theme() == core::ThemeMode::Dark {
            "\u{2600} Light" // ☀ — click to switch to light
        } else {
            "\u{263E} Dark" // ☾ — click to switch to dark
        };
        // Solid file-action buttons (New/Open/Save) vs. ghost utility buttons.
        // The toggles below swap to the accent "on" look (`theme::accent`) while
        // their feature is active.
        let tb = |label: &'static str| button(text(label).font(ui)).style(theme::btn(t));
        let gh = |label: &'static str| button(text(label).font(ui)).style(theme::ghost(t));
        // A thin vertical divider between toolbar groups.
        let sep = || {
            container(Space::new())
                .width(Length::Fixed(1.0))
                .height(Length::Fixed(20.0))
                .style(theme::bar(t.divider))
        };
        // The toolbar is two logical groups: the file/edit actions and the view
        // toggles. Each control is paired with an estimated width (the tab strip's
        // `GLYPH_W`-per-glyph style) so the bar can decide its layout: on a wide
        // window the classic single row with the view group pushed right; on a
        // narrow one, every control greedily wraps onto extra rows rather than
        // clipping off the edge — a smaller screen reflows automatically.
        const GLYPH_W: f32 = 9.5;
        const BTN_CHROME: f32 = 28.0;
        const SEP_W: f32 = 13.0;
        const ZOOM_W: f32 = 168.0; // the three-button "A− 16 pt A+" group
        const PICKER_CHROME: f32 = 46.0; // pick_list padding + the dropdown caret
        const SPACING: f32 = 6.0;
        let bw = |chars: usize| chars as f32 * GLYPH_W + BTN_CHROME;
        // The pick_list sizes to its widest option, not the placeholder.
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
                // Find toggle (#33): accent "on" while the find bar is open.
                bw(4),
                button(text("Find").font(ui))
                    .style(theme::toggle(t, self.core.find.open))
                    .on_press(Message::ToggleFind)
                    .into(),
            ),
            (
                // Line & text operations (#54): a placeholder-only picker (every
                // entry is an action) that runs the chosen op on the editor's
                // selection, else the whole document.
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
            // Zoom group (#35): shrink / reset-to-size / enlarge, as one control.
            (ZOOM_W, self.zoom_group(ui, t)),
            (
                // Word wrap toggle (#34): accent "on" while wrapping.
                bw(4),
                button(text("Wrap").font(ui))
                    .style(theme::toggle(t, self.core.word_wrap()))
                    .on_press(Message::ToggleWordWrap)
                    .into(),
            ),
            (
                // Line-number gutter toggle (#41): accent "on" while the gutter shows.
                bw(1),
                button(text("#").font(ui))
                    .style(theme::toggle(t, self.core.show_line_numbers()))
                    .on_press(Message::ToggleLineNumbers)
                    .into(),
            ),
            (
                // Theme toggle (#36): label names the theme you'll switch *to*.
                bw(theme_label.chars().count()),
                gh(theme_label).on_press(Message::ToggleTheme).into(),
            ),
            (
                // About panel toggle (#40): accent "on" while the panel shows.
                bw(5),
                button(text("About").font(ui))
                    .style(theme::toggle(t, self.core.about_open()))
                    .on_press(Message::ToggleAbout)
                    .into(),
            ),
        ];
        // Total on-one-line width of a group, including its inter-item spacing.
        let group_w = |items: &[(f32, Element<'_, Message>)]| -> f32 {
            items.iter().map(|(w, _)| *w).sum::<f32>()
                + SPACING * items.len().saturating_sub(1) as f32
        };
        // Fits on one line? Leave a little slack so it wraps just before it clips.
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

        // The tab names and the inline/overflow split, once per frame (#126):
        // shared by the strip, the overflow menu and its open check below.
        let split = self.tab_split();
        let tabs = self.tab_strip(ui, t, &split);

        let editor = text_editor(self.active_editor())
            .on_action(Message::Edit)
            // Keyboard shortcuts (#39): the character accelerators (Ctrl+S, Ctrl+=,
            // …) are handled here so the widget consumes the key rather than typing
            // its character; F3/Escape stay global (see `on_key`).
            .key_binding(editor_key_binding)
            .font(fonts::resolve(self.core.editor_font()))
            .size(f32::from(self.core.font_size()))
            .wrapping(if self.core.word_wrap() {
                Wrapping::Word
            } else {
                Wrapping::None
            })
            // Editor niceties (#41): the gutter follows the persisted toggle,
            // active-line and bracket matching are always on.
            .line_numbers(self.core.show_line_numbers())
            .active_line(true)
            .bracket_match(self.active_bracket())
            // Syntax highlighting (#32): our fancy-regex syntect highlighter, keyed
            // by the active tab's effective language. A "Plain Text" language
            // resolves to the plain-text syntax, so this one path also covers "no
            // highlighting" without changing the widget's type.
            .highlight_with::<SyntectHighlighter>(
                highlight::Settings {
                    syntax: self.core.active_doc().language(),
                    // Pair the editor's syntect theme with the UI theme (#36):
                    // light UI → GitHub-light, dark UI → Monokai.
                    theme: self.core.theme(),
                },
                highlight::to_format,
            )
            // Editor surface (#70): painted in the token palette so it matches the
            // chrome. Deliberately borderless — the active tab is `app_bg` too, so
            // a border along the editor's top edge would draw a line between the
            // tab and the editor and break the Chrome-style fold. Syntax
            // highlighting still overrides `value` per span; the gutter and
            // active-line tint come from the custom `iced::Theme` for free.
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

        // Right-click the editor for a minimal cut/copy/paste/select-all menu
        // (#97 item 3) — mouse-only editing the vendored editor lacks. The
        // vendored editor ignores the right button, so wrapping it lets the shell
        // catch the press and open the menu at the cursor.
        let editor = mouse_area(editor).on_right_press(Message::ContextMenuOpened);
        let editor: Element<'_, Message> = match self.context_menu {
            // Menu up: float it at its anchor over a full-area transparent
            // backdrop. Any click off the menu hits the backdrop and dismisses,
            // and because that `mouse_area` captures the press, the editor caret
            // stays put. No cursor tracking is needed while it's open, so drop
            // `on_move` here.
            Some(anchor) => stack![
                editor,
                mouse_area(container(text("")).width(Fill).height(Fill))
                    .on_press(Message::ContextMenuDismissed)
                    .on_right_press(Message::ContextMenuDismissed),
                self.context_menu_card(ui, anchor),
            ]
            .into(),
            // Menu down: track the pointer so the next right-click knows where
            // the cursor is (`update` skips the repaint nudge for this).
            None => editor.on_move(Message::EditorCursorMoved).into(),
        };
        // Float the tab-overflow menu over the editor's top-right while open (#70).
        // The editor's top edge sits directly under the tab strip, so its top-right
        // corner is right below the `▾ N more` button — floating here needs no
        // absolute offset. A full-area transparent backdrop dismisses on any
        // off-menu click (toggling the flag back off), like the context menu.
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
            // A read/save error takes the status row, but with a `×` to dismiss it
            // (#97 item 7) so Ln/Col etc. aren't hidden until some later operation
            // happens to succeed. Editing clears it too (see the `Edit` handler).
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
                // Left group: caret position first, then a selection count only
                // when there is one, then document size.
                //
                // The "Sel n" readout is deliberately a single selection shown
                // only when non-zero (#97 item 8): iced's editor has one selection,
                // and hiding the cell at 0 keeps the row quiet when nothing is
                // picked. `core::status` guarantees `selection == 0` for
                // an empty selection, which is exactly what this `> 0` gate relies on.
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
                // Right group: the language as a Mode pill,
                // the EOL, then the two encoding controls (#50). The first shows the
                // active document's encoding and *converts* to whatever the user
                // picks (re-encode on the next Save, lossy saves blocked); its label
                // is the selection even for an exotic auto-detected encoding outside
                // the list, so the readout never goes blank. The second is a "Reopen
                // as…" action that re-reads the file and strictly re-decodes it
                // (recovering a wrong auto-detect) — it holds no selection, so it
                // stays an action rather than a state readout.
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
                // Estimate both groups' widths to decide the layout: on a wide bar
                // they share one row with the right group pushed to the far edge;
                // when the window is too narrow, the right group (the encoding /
                // "Reopen as…" pickers) wraps onto its own line rather than clipping
                // off the edge. The status bar has ~24px of its own padding.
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

        // Font pickers (#61): the editor-buffer font and the UI-chrome font, each
        // a dropdown over the bundled family plus every OS-installed family. Both
        // apply live — the editor font on the editor widget, the UI font on every
        // chrome widget (including these pickers themselves).
        let families = fonts::available_families();
        // Language picker (#32): show the *effective* language as the selection —
        // the auto-detected syntax when the tab is on auto, or the manual override
        // — so opening a `.toml` makes the picker read "TOML". "Auto-detect" stays
        // in the list to clear an override. Every value `language()` can return is
        // present in `language_options()`, so the selection always resolves.
        let language_selection = self.language_picker_selection();
        // Secondary controls bar (#70): the editor-font, UI-font and language
        // pickers live on their own `toolbar_bg` bar placed *above* the tab strip,
        // so the tabs sit directly on top of the editor and the active tab can
        // fold into it (Phase C). Each picker is styled to match the chrome
        // (`theme::picker`) and opens a matching menu (`theme::picker_menu`).
        // Each "label + picker" is one wrappable unit so a label never separates
        // from its dropdown, and the bar reflows onto extra rows on a narrow
        // window rather than squeezing a picker against its edge. Unlike the
        // toolbar, it wraps on the units' laid-out widths (`Row::wrap`), not on
        // estimates: the language picker sizes to its longest entry and the UI
        // font is the user's choice, so no constant holds (#169).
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
            // Bound the width so a long system-font name can't balloon the
            // picker and crowd the bar; the selected name still shows and
            // the dropdown lists the full set.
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

        // Docked chrome (#70): no outer padding and no inter-row spacing, so the
        // toolbar and controls bars span edge-to-edge and stack flush, and the tab
        // strip sits directly on top of the editor — the adjacency the Chrome-style
        // active-tab fold relies on (Phase C). The controls bar goes *above* the
        // tabs for the same reason.
        //
        // The root column must still fill the window on both axes. Left at its
        // default `Shrink`, iced's flex layout hands the editor a wrap width equal
        // to the widest non-fill sibling (the toolbar) instead of the window width,
        // so `Wrapping::Word` never has a real boundary to wrap against and long
        // lines overflow with no way to scroll (#34).
        // A 1px separator under the chrome, dividing the toolbar / controls block
        // from the tab strip below (#70).
        let chrome_sep = container(Space::new())
            .width(Fill)
            .height(Length::Fixed(1.0))
            .style(theme::bar(t.toolbar_border));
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
        // External-change bars (#51). The stale-save overwrite prompt (raised by a
        // Save onto a changed file) takes precedence over the standing
        // disk-changed bar for the active tab — they concern the same file, so
        // showing both would just double up.
        if self.confirm_overwrite.is_some() {
            layout = layout.push(self.overwrite_confirm_bar());
        } else if self.core.active_doc().disk_status != DiskStatus::InSync {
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

        // About modal (#40): centered over the whole window behind a dimming
        // backdrop that dismisses on an off-card click. Floated (not pushed into
        // the column) so it overlays the editor instead of displacing it.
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

        // While a file drags over the window, float the "drop to open" overlay on
        // top of everything (#42); otherwise the plain layout.
        if self.drag_hover {
            stack![content, Self::drop_overlay(ui, t)].into()
        } else {
            content
        }
    }

    /// The in-app "close with unsaved changes?" bar, shown while a close awaits
    /// the user's answer (#31). Save / Don't Save / Cancel map to [`CloseChoice`]s
    /// carrying the document's stable id, so the right tab closes even if the tab
    /// order shifted while the bar was up.
    fn confirm_bar(&self) -> Element<'_, Message> {
        let Some(pending) = &self.confirm_close else {
            return row![].into(); // never rendered unless set; empty as a guard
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

    /// The in-app "quit with unsaved changes?" bar, shown while a quit awaits the
    /// user's answer (#69) — the whole-app analogue of [`Shell::confirm_bar`]. Save
    /// all / Discard all / Cancel map to [`QuitChoice`]s. Rendered as an in-app bar
    /// rather than a native dialog for the same reasons as `confirm_bar`: the
    /// `xdg-portal` backend exposes no message dialog, and an in-app modal keeps the
    /// app fully offline and headlessly testable.
    fn quit_confirm_bar(&self) -> Element<'_, Message> {
        let Some(dirty) = self.confirm_quit else {
            return row![].into(); // never rendered unless set; empty as a guard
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

    /// The in-app "this file is large — open anyway?" bar, shown while a big file
    /// awaits the user's answer (#102). The vendored editor shapes every line up
    /// front, so opening a many-line, many-megabyte or one-enormous-line file
    /// blocks the UI for seconds and holds gigabytes; this warns first and lets
    /// the user open it anyway or back out. Rendered as an in-app bar rather
    /// than a native dialog for the same reasons as [`Shell::confirm_bar`].
    fn large_open_confirm_bar(&self) -> Element<'_, Message> {
        let Some(pending) = self.confirm_large_open.front() else {
            return row![].into(); // never rendered unless set; empty as a guard
        };
        let ui = self.ui_font();
        let t = self.tokens();
        let prompt = large_open_prompt(pending, self.confirm_large_open.len() - 1);
        container(
            row![
                // The sentence names the threshold and the cost, so it is longer
                // than the other bars' prompts: let it take the remaining width
                // and wrap, rather than pushing the buttons off the window.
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

    /// The in-app "this file changed on disk" bar (#51), derived from the *active*
    /// tab's [`DiskStatus`]. Three shapes: a clean buffer offers Reload / Keep
    /// mine; a dirty buffer (a real conflict) makes Reload the destructive choice
    /// and adds Save As; a deleted/renamed file keeps the buffer and offers Save
    /// As / Keep. Rendered as an in-app bar for the same reasons as
    /// [`Shell::confirm_bar`]. Never lets a disk change silently discard edits.
    fn disk_change_bar(&self) -> Element<'_, Message> {
        let doc = self.core.active_doc();
        let ui = self.ui_font();
        let t = self.tokens();
        let name = doc.title();
        let inner = match doc.disk_status {
            // Not rendered unless changed; empty as a guard (view gates on this).
            DiskStatus::InSync => return row![].into(),
            DiskStatus::Gone => row![
                text(format!(
                    "\u{201c}{name}\u{201d} was deleted or moved on disk. Your text is kept here."
                ))
                .font(ui),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::SaveAs),
                button(text("Keep in editor").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::KeepMyChanges),
            ],
            // A real conflict: the buffer has unsaved edits, so Reload is the
            // destructive choice (danger) and Save As is offered as the way out.
            DiskStatus::Modified(_) if doc.dirty() => row![
                text(format!(
                    "\u{201c}{name}\u{201d} changed on disk, and you have unsaved edits."
                ))
                .font(ui),
                button(text("Reload").font(ui))
                    .style(theme::danger(t))
                    .on_press(Message::ReloadChangedFile),
                button(text("Keep mine").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::KeepMyChanges),
                button(text("Save As\u{2026}").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::SaveAs),
            ],
            // Clean buffer: reloading loses nothing, so Reload is the safe accent.
            DiskStatus::Modified(_) => row![
                text(format!("\u{201c}{name}\u{201d} changed on disk.")).font(ui),
                button(text("Reload").font(ui))
                    .style(theme::accent(t))
                    .on_press(Message::ReloadChangedFile),
                button(text("Keep mine").font(ui))
                    .style(theme::ghost(t))
                    .on_press(Message::KeepMyChanges),
            ],
        };
        container(inner.spacing(8).align_y(iced::Alignment::Center))
            .padding(10)
            .style(theme::card(t))
            .into()
    }

    /// The in-app stale-save overwrite bar (#51): the file changed on disk since
    /// we loaded/saved it and the user hit Save, so warn before clobbering the
    /// newer copy. Overwrite writes anyway; Save As writes elsewhere; Cancel
    /// abandons the write. Same in-app-bar rationale as [`Shell::confirm_bar`].
    fn overwrite_confirm_bar(&self) -> Element<'_, Message> {
        let Some(pending) = &self.confirm_overwrite else {
            return row![].into(); // never rendered unless set; empty as a guard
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

    /// The drag-and-drop hint overlay (#42), shown while a file is hovering over
    /// the window. A translucent full-window backdrop dims the editor and centres
    /// a "Drop files to open" card, so the user sees a drop will land. Purely
    /// visual — it captures no input and
    /// disappears the instant the drag drops or leaves.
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

    /// The editor's right-click context menu (#97 item 3): a minimal
    /// cut/copy/paste/select-all card floated at `anchor` (the editor-relative
    /// cursor position where the right-click landed). Each button performs its
    /// action and dismisses the menu. The card is offset from the stack's
    /// top-left with padding rather than absolute coordinates, since a `stack`
    /// simply lays each layer at its own origin.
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
        // Push the card to the cursor with left/top padding. `on_move` reports a
        // position within the editor bounds, so the offset is non-negative; a
        // right-click very near an edge can run the card past it, which is fine
        // for a minimal menu.
        container(card)
            .padding(iced::Padding {
                top: anchor.y,
                left: anchor.x,
                right: 0.0,
                bottom: 0.0,
            })
            .into()
    }

    /// The About panel (#40), shown while `core.about_open()`. Renders the app
    /// name, version, license, and the project links. The version is
    /// `NOTEPAD_EXTRA_VERSION`, resolved from the workspace `[workspace.package]`
    /// version at build time (see `build.rs`), so it needs no network.
    /// The links dispatch [`Message::OpenLink`]; the core vets each URL and only
    /// then asks the shell to hand it to the OS browser via
    /// [`core::io::open_external`] — the app never makes a network request itself.
    ///
    /// Rendered as an in-app panel rather than a native dialog, for the same
    /// reason as [`Shell::confirm_bar`]: the `xdg-portal` backend exposes no
    /// message dialog, and an in-app panel stays fully offline and headlessly
    /// testable.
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
        // Centre the card in the window; `view` floats this over a dimming backdrop
        // that dismisses on an off-card click (#40), so it reads as a modal dialog.
        container(card).center(Fill).into()
    }

    /// The find / replace / go-to bar, shown only while `find.open`. All state
    /// (query, replacement, options, match readout) lives in the pure core; this
    /// only renders it and maps widget events back to shell messages.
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

        // Show the find bar on the right (#70): wrap the card in a full-width
        // container that right-aligns it, a few px in from the edge. Still pushed
        // into the layout rather than floated — the behaviour to keep — just
        // anchored right instead of left.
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

/// Split tab indices into `(inline, overflow)` for the tab strip (#70). When the
/// tabs all fit in `avail`, every one is inline and nothing overflows. Otherwise
/// it greedily fills the strip from the left within `avail - reserve` (the
/// `reserve` leaves room for the `▾` dropdown), then guarantees the `active` tab
/// is inline — if `active` spilled into the overflow, the last inline tab is
/// dropped to make room for it. Kept a pure fn (widths in, index lists out) so the
/// overflow behaviour is unit-testable without a renderer or a real window.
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
    // Keep the active tab on screen: if it fell past the inline budget, evict the
    // last inline tab and show the active one in its place.
    if !visible.contains(&active) {
        visible.pop();
        visible.push(active);
    }
    let shown: HashSet<usize> = visible.iter().copied().collect();
    let overflow: Vec<usize> = (0..n).filter(|i| !shown.contains(i)).collect();
    (visible, overflow)
}

/// A search-option toggle button, showing the accent "on" look while the option
/// is on and the ghost look otherwise (#70). Takes the UI font (#61) and the
/// theme tokens so it matches the rest of the chrome.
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

/// The picker entry that clears a manual override and reverts to extension
/// auto-detection. Distinct from every syntax name so it round-trips cleanly.
const AUTO_DETECT_LABEL: &str = "Auto-detect";

/// Render a catalogue group name as an inert separator row in the flat picker.
fn group_header(name: &str) -> String {
    format!("──  {name}  ──")
}

/// Whether a picker label is a group-header separator (selecting it does nothing).
/// Uses the same lead-in `group_header` writes, which no syntax name starts with.
fn is_group_header(label: &str) -> bool {
    label.starts_with("──")
}

/// The flat language-picker entries, built once: "Auto-detect", "Plain Text", then
/// each catalogue group as an inert header followed by its languages. iced's
/// `pick_list` has no native option groups, so headers are rendered as (inert)
/// entries — good-enough parity with the old grouped `<optgroup>` dropdown.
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

/// The encoding-picker entries (#50), built once from the core's canonical list
/// so the shell and core never drift. `pick_list` wants owned `String`s, and the
/// status bar's selection is the active document's label, also a `String`.
fn encoding_options() -> &'static [String] {
    static OPTS: OnceLock<Vec<String>> = OnceLock::new();
    OPTS.get_or_init(|| {
        core::encoding::options()
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    })
}

/// Widget ids of the controls bar's three "label + picker" units, in bar order
/// (#169), so the Simulator tests can find where each unit was laid out.
const CONTROLS_UNIT_IDS: [&str; 3] = [
    "controls-editor-font",
    "controls-ui-font",
    "controls-language",
];

/// Greedily pack width-tagged chrome items into as many left-aligned rows as the
/// `available` width needs, so a toolbar reflows onto extra lines instead of
/// clipping controls off a narrow window (a smaller screen adjusts automatically).
/// Each item carries an *estimated* width — padded a little by the caller, the
/// same `GLYPH_W` style the tab strip uses — so a wrap lands just before a real
/// clip would. Everything fitting yields a single row.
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

/// The placeholder shown on the line/text-ops picker: it holds no persistent
/// selection (every entry is an action), so it reads as a menu, not a setting.
/// Kept short — the picker sizes to this text, and the toolbar is width-tight.
const TEXT_OPS_PLACEHOLDER: &str = "Text ops…";

/// The flat line/text-ops picker entries: inert group headers (rendered like the
/// language picker's, via [`group_header`]) interleaved with the action labels
/// [`textop_from_label`] recognises. Built once; `pick_list` wants owned
/// `String`s.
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

/// The widest [`textop_options`] label, in characters — what sizes the text-ops
/// `pick_list`, which grows to its widest option rather than its placeholder.
/// Counted once: `view` used to re-walk every label on every frame (#126).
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

/// Map a line/text-ops picker label to its [`core::TextOp`]. Returns `None` for
/// a group-header separator or any unrecognised label, so an inert row does
/// nothing. Kept next to [`textop_options`] so the two never drift.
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

/// The chrome colour tokens for `mode` (#70): the one mapping from the core's
/// light/dark [`core::ThemeMode`] to a [`theme::Tokens`] set, shared by
/// [`Shell::tokens`] and [`app_theme`] so the hand-styled chrome and the coarse
/// `iced::Theme` can never disagree about which palette is active.
fn tokens_for(mode: core::ThemeMode) -> theme::Tokens {
    match mode {
        core::ThemeMode::Light => theme::LIGHT,
        core::ThemeMode::Dark => theme::DARK,
    }
}

/// The app's custom `iced::Theme` for `mode` (#36/#70), built **once** per mode
/// and shared from then on (#126).
///
/// `iced::Theme::custom` allocates the name and an `Arc<Custom>` and runs
/// `palette::Extended::generate` — dozens of colour mixes covering every widget
/// state — and iced asks the application for its theme on every frame, so
/// building it per call paid all of that several times a second while idle.
/// Only two themes can ever exist (one per mode, from `const` tokens), so each
/// lives in a `OnceLock` and callers receive an `Arc` clone.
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
                // `Tokens` carries no distinct warning colour; the danger red
                // doubles for it (nothing in the chrome uses `warning`).
                warning: t.danger,
                danger: t.danger,
            },
        )
    })
    .clone()
}

/// The display name shown in the window title and the About panel (#40).
const APP_NAME: &str = "Notepad Extra";
/// The project license, shown in the About panel (matches the crate metadata and
/// the packaging `metainfo.xml`).
const LICENSE: &str = "GPL-3.0-or-later";
/// The project homepage, opened from the About panel (#40).
const HOMEPAGE_URL: &str = "https://github.com/PierreFouquet/notepad-extra";
/// The project issue tracker, opened from the About panel (#40).
const ISSUES_URL: &str = "https://github.com/PierreFouquet/notepad-extra/issues";
/// The full licence text (the repo's `LICENSE` file), opened from the About
/// panel (#40).
const LICENSE_URL: &str = "https://github.com/PierreFouquet/notepad-extra/blob/main/LICENSE";

/// Format the window title from a document `title` (basename or `Untitled`) and
/// its `dirty` flag: a leading "• " when dirty, then the app name appended. The
/// single source of the title format — used for the initial value
/// ([`window_title`]) and for every runtime [`Effect::SetTitle`], so the dirty
/// marker and app-name suffix survive past the first update (#93).
fn format_title(title: &str, dirty: bool) -> String {
    let dot = if dirty { "\u{2022} " } else { "" };
    format!("{dot}{title} — Notepad Extra")
}

/// The initial window title, formatted from the active document. Runtime updates
/// arrive via [`Effect::SetTitle`]; both go through [`format_title`].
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

/// Build the async task that persists one preferences snapshot to the config
/// file off the UI thread (#38), via an atomic temp-file + rename so a torn
/// write can't reset every setting to defaults (#96). With no config dir
/// resolvable there is nothing to persist, but the task still reports
/// [`Message::PreferencesSaved`] so the in-flight flag clears and any coalesced
/// snapshot isn't stranded. The write result is otherwise swallowed — a failed
/// save never interrupts editing. Serialised / coalesced by
/// [`Shell::queue_prefs_write`], so only one runs at a time.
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

/// Load the persisted preferences (#38), recovering to defaults on *any* failure
/// — no config dir, a missing / unreadable file, or corrupt JSON. Never errors,
/// so a bad config can never stop the app from starting.
/// Whether a command-line argument names a file the app should try to open, as
/// opposed to a token the launcher injected that must be ignored.
///
/// The app defines **no** command-line options, so a `-…` argument is never a
/// file — it is an artifact of how the process was started (macOS hands a
/// Finder-launched `.app` a `-psn_0_NNNNN` process-serial argument, for
/// example). An empty argument is likewise never a path. Filtering both keeps a
/// plain first launch from reading a non-file token and raising a spurious
/// "Failed to read file … (os error 2)" banner, while a genuinely missing file
/// the user named on the command line still surfaces its error. A real file
/// whose name begins with `-` stays openable via a `./-name` path.
fn arg_names_a_file(arg: &Path) -> bool {
    let arg = arg.as_os_str().to_string_lossy();
    !arg.is_empty() && !arg.starts_with('-')
}

fn load_preferences() -> core::Preferences {
    match config_path() {
        Some(path) => load_preferences_from(&path),
        None => core::Preferences::default(),
    }
}

/// Load preferences from a specific file, recovering to defaults if it can't be
/// read (missing / unreadable) — corrupt *contents* are handled inside
/// [`core::Preferences::from_json`]. Split out from [`load_preferences`] so the
/// save→reload round-trip is testable against a temp file, never the real config.
fn load_preferences_from(path: &Path) -> core::Preferences {
    match core::io::read_file(path) {
        Ok(text) => core::Preferences::from_json(&text),
        Err(_) => core::Preferences::default(),
    }
}

/// The preferences file path: `<per-user config dir>/notepad-extra/preferences.json`,
/// or `None` when no config dir can be found (preferences then don't persist,
/// rather than the app failing). Fully offline — a local path from the OS's
/// standard per-user config location, resolved from the environment with no
/// extra crate and no network. `write_file` creates the intermediate dirs.
fn config_path() -> Option<PathBuf> {
    let mut dir = config_dir()?;
    dir.push("notepad-extra");
    dir.push("preferences.json");
    Some(dir)
}

/// The OS per-user configuration directory.
///
/// * **Windows:** `%APPDATA%`.
/// * **macOS:** `$HOME/Library/Application Support`.
/// * **Linux/other:** `$XDG_CONFIG_HOME` (only if absolute, per the XDG spec),
///   else `$HOME/.config`.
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

/// The user's home directory from `$HOME`, or `None` if unset/empty. (Used only
/// off Windows, where `%APPDATA%` is the config root instead.)
#[cfg(not(target_os = "windows"))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    //! Headless smoke tests: the shell's wiring to the pure core, exercised with
    //! **no window and no GPU**. `view` needs a renderer so it is not driven
    //! here; `update`/`apply_core` are, which is where all the shell logic lives.
    use super::*;

    fn paste(s: &str) -> text_editor::Action {
        text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(s.to_string())))
    }

    #[test]
    fn window_icon_decodes_from_the_embedded_png() {
        // The bundled `icons/icon.png` must decode to a real RGBA icon (#66),
        // so the window never falls back to the generic cog.
        let icon = window_icon();
        assert!(icon.is_some(), "embedded icon.png should decode to an Icon");
    }

    #[test]
    fn starts_with_one_untitled_tab() {
        let (shell, _) = Shell::new();
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        // Boot title is fully formatted: name + app name, no dirty marker (#93).
        assert_eq!(shell.title, "Untitled — Notepad Extra");
        assert_eq!(shell.active_editor().text().trim_end(), "");
    }

    #[test]
    fn boot_with_no_files_keeps_the_single_untitled_tab() {
        // #92: an argv-less launch is the pre-existing startup, unchanged.
        let (shell, _) = Shell::boot_with(core::Preferences::default(), Vec::new());
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
    }

    #[test]
    fn boot_opens_cli_files_one_tab_each_and_focuses_the_last() {
        // #92: `notepad-extra a.txt b.rs` opens both, in argv order, with the
        // last one focused — the `.desktop` `%F` / man-page `FILE…` promise.
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.rs");
        std::fs::write(&a, "alpha").unwrap();
        std::fs::write(&b, "fn beta() {}").unwrap();

        let (shell, _) = Shell::boot_with(core::Preferences::default(), vec![a.clone(), b.clone()]);
        // The pristine blank boot tab is recycled by the first load, so two
        // files mean exactly two tabs.
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.core.docs[0].path.as_deref(), Some(a.as_path()));
        assert_eq!(shell.core.docs[1].path.as_deref(), Some(b.as_path()));
        assert_eq!(shell.core.active_doc().path.as_deref(), Some(b.as_path()));
        assert_eq!(shell.core.active_doc().content(), "fn beta() {}");
        // The editor buffer shows the focused file, and nothing is dirty.
        assert_eq!(shell.active_editor().text().trim_end(), "fn beta() {}");
        assert!(shell.core.docs.iter().all(|d| !d.dirty()));
        assert!(shell.title.contains("b.rs"), "title: {}", shell.title);
    }

    #[test]
    fn boot_skips_unreadable_cli_paths_and_surfaces_the_error() {
        // #92: bad paths (missing file, directory) open no tab — same skip
        // behaviour as a bad drag-and-drop (#42) — while good ones still open.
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
        // #92 adversarial: nothing readable on the command line must never
        // panic or strand the app — it starts as the plain untitled editor
        // with the error banner up.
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
        // Real paths are openable — including a `-`-named file passed explicitly
        // as `./-name`, and a Windows path.
        assert!(arg_names_a_file(Path::new("/home/u/notes.txt")));
        assert!(arg_names_a_file(Path::new("relative.md")));
        assert!(arg_names_a_file(Path::new("./-dash-but-explicit.txt")));
        assert!(arg_names_a_file(Path::new(r"C:\Users\u\notes.txt")));
        // Launcher artifacts are not: the macOS Finder process-serial argument,
        // a bare switch, and an empty token.
        assert!(!arg_names_a_file(Path::new("-psn_0_123456")));
        assert!(!arg_names_a_file(Path::new("-x")));
        assert!(!arg_names_a_file(Path::new("")));
    }

    #[test]
    fn boot_ignores_launcher_injected_args() {
        // Regression for the "Failed to read file … (os error 2)" banner on a
        // first launch: a Finder-style `-psn_…` (or any switch / empty) token
        // must not read as a missing file. The app starts as the plain untitled
        // editor with no error banner, exactly like a no-argument launch.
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
        // #93: the `•` and the "— Notepad Extra" suffix must survive past the
        // first runtime SetTitle, not just the boot value.
        let (mut shell, _) = Shell::new();

        // Editing crosses clean→dirty: the marker appears, the app name stays.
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

        // Saving clears dirty: the marker drops, the app name (and now the file
        // name) remain.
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

        // Editing again re-adds the marker; undoing back to the saved state drops
        // it — the title tracks `dirty()` both ways.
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
        // Select everything and delete it: back to the empty saved baseline.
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
        // #96: while one prefs write is in flight, further changes don't spawn
        // racing writes — only the newest snapshot is held, then written when the
        // current one lands. The returned Tasks are never polled here (no runtime),
        // so no real config file is touched.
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

        // First change: nothing in flight → start writing it.
        let _ = shell.run_effect(Effect::SavePreferences(a));
        assert!(shell.prefs_writing);
        assert!(shell.pending_prefs.is_none());

        // Two more while it's in flight: they don't start writes; only the *latest*
        // is kept pending.
        let _ = shell.run_effect(Effect::SavePreferences(b));
        let _ = shell.run_effect(Effect::SavePreferences(c.clone()));
        assert_eq!(shell.pending_prefs.as_ref(), Some(&c));

        // The in-flight write lands: the pending (latest) snapshot starts writing,
        // and the queue empties.
        let _ = shell.update(Message::PreferencesSaved);
        assert!(shell.prefs_writing);
        assert!(shell.pending_prefs.is_none());

        // That final write lands with nothing queued: back to idle.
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
        // Five equal 100px tabs in 250px of strip, reserving 40px for the `▾`
        // dropdown → a 210px inline budget, so exactly two tabs fit.
        let widths = [100.0_f32; 5];

        // Active is already inline: the first two show, the last three collapse.
        let (visible, overflow) = split_tabs_for_width(&widths, 250.0, 40.0, 0);
        assert_eq!(visible, vec![0, 1], "two 100px tabs fit the 210px budget");
        assert_eq!(
            overflow,
            vec![2, 3, 4],
            "the rest collapse into the dropdown"
        );

        // Active spilled past the budget: it must be pulled inline, evicting the
        // last inline tab (1) to make room — otherwise the active tab would be
        // invisible, the bug this guards against.
        let (visible, overflow) = split_tabs_for_width(&widths, 250.0, 40.0, 4);
        assert!(visible.contains(&4), "the active tab is always kept inline");
        assert_eq!(visible, vec![0, 4]);
        assert_eq!(overflow, vec![1, 2, 3]);

        // Everything fits: all inline, nothing in the dropdown.
        let (visible, overflow) = split_tabs_for_width(&widths, 10_000.0, 40.0, 3);
        assert_eq!(visible, vec![0, 1, 2, 3, 4]);
        assert!(overflow.is_empty(), "no dropdown when the tabs all fit");
    }

    #[test]
    fn tab_names_borrow_clean_titles_and_allocate_only_the_dirty_marker() {
        // `tab_split` runs once per frame (#126): a clean tab's name must be the
        // document's own title, borrowed, and only a dirty tab's "•"-marked name
        // may allocate — pinned through the `Cow` variants.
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
        // Both fit the default width: all inline, nothing collapsed.
        assert_eq!(split.visible, vec![0, 1]);
        assert!(split.overflow.is_empty());
    }

    #[test]
    fn the_widest_textop_label_matches_the_options() {
        // The toolbar sizes the text-ops picker from this once-counted width
        // (#126); it must be the real maximum over the picker's own options.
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
        // #149: one line holding left-to-right text, U+2029 PARAGRAPH SEPARATOR,
        // then Hebrew used to panic cosmic-text inside `Shell::update`, when the
        // tab's editor buffer was built. The same sequence in a file *name*
        // panicked the tab strip at the first `view`. Both now open and render,
        // and the editor holds exactly the core's text.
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
        // The error banner hides the status row; the next *real* edit clears it
        // so Ln/Col etc. come back, while a mere cursor move leaves it up
        // (#97 item 7).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/nope"),
            result: Err("boom".to_string()),
        });
        assert_eq!(shell.error.as_deref(), Some("boom"));

        // A cursor move is not an edit: the banner must stay put.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::Right,
        )));
        assert_eq!(
            shell.error.as_deref(),
            Some("boom"),
            "a non-edit action must not clear the banner"
        );

        // A real edit means the user has moved on: the banner clears.
        let _ = shell.update(Message::Edit(paste("typed")));
        assert!(shell.error.is_none(), "an edit clears the banner");
    }

    #[test]
    fn dismissing_the_error_restores_the_status_row_without_touching_the_doc() {
        // The `×` clears the banner on demand (#97 item 7) — no later operation
        // needed — and leaves the buffer untouched.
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
    // The menu overlay itself is mouse-driven and exempt from the #25 headless
    // standard, but its message handlers — the buffer edits and the shown/hidden
    // flag — are plain state transitions, so they get assertions here. The
    // clipboard reads/writes are runtime `Task`s (built, never run in these
    // tests), so nothing touches a real clipboard.

    #[test]
    fn right_click_opens_the_menu_and_every_action_closes_it() {
        // Right-click raises the menu; each action — and the dismiss backdrop —
        // lowers it again. Both are shell-only chrome (no core round-trip).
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
        // The menu anchors where the pointer is: the last `EditorCursorMoved`
        // position becomes the open anchor, so the card floats at the cursor
        // rather than a fixed corner (#97 item 3).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::EditorCursorMoved(Point::new(42.0, 17.0)));
        let _ = shell.update(Message::ContextMenuOpened);
        assert_eq!(shell.context_menu, Some(Point::new(42.0, 17.0)));

        // Tracking while the menu is hidden keeps moving the future anchor; once
        // reopened it follows the newer position.
        let _ = shell.update(Message::ContextMenuDismissed);
        let _ = shell.update(Message::EditorCursorMoved(Point::new(5.0, 90.0)));
        let _ = shell.update(Message::ContextMenuOpened);
        assert_eq!(shell.context_menu, Some(Point::new(5.0, 90.0)));
    }

    #[test]
    fn context_select_all_selects_the_whole_buffer() {
        // The menu's Select All reuses the widget's own `SelectAll`, so the
        // whole buffer ends up selected.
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
        // A resolved paste lands as one ordinary edit: it inserts at the caret
        // *and* reaches the core buffer (the `Edited` path), so it joins the undo
        // history like any typed text. An empty / unavailable clipboard is a
        // no-op.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("start ")));
        let _ = shell.update(Message::ContextPasteReady(Some("END".to_string())));
        assert_eq!(shell.active_editor().text().trim_end(), "start END");
        // It went *through the core*, not just the widget, so the core's buffer
        // matches — which is what keeps paste undoable.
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
        // Cut deletes the selected text (the copy half is a clipboard `Task` we
        // can't observe here); Copy leaves the buffer untouched. Crucially, with
        // nothing selected Cut is a no-op — it must never delete the character at
        // the caret.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keepcut")));

        // No selection: Cut must not touch the buffer.
        let _ = shell.update(Message::ContextCut);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "cut with no selection is a no-op"
        );

        // A selection + Copy leaves the buffer as-is.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let _ = shell.update(Message::ContextCopy);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "copy leaves the buffer"
        );

        // A selection + Cut removes it.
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
        // `sync_editor_cache` runs on every core round-trip (#126) and skips its
        // prune/create passes while the cache already mirrors `core.docs`. The
        // skip must be exact, so this stages each way the keys can drift and
        // checks the slow path still runs. Nothing in production drifts the
        // cache (the core is the only source of document ids), hence the staging.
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

        // An orphan (a buffer for no document) is pruned on the next round-trip.
        // `CloseFind` is a core no-op here, but it is a full `apply_core` pass.
        shell
            .editors
            .insert(u64::MAX, text_editor::Content::with_text("ghost"));
        let _ = shell.update(Message::CloseFind);
        assert_eq!(ids(&shell), vec![first, second], "an orphan is pruned");

        // A missing buffer is recreated from the document's text.
        shell.editors.remove(&first);
        let _ = shell.update(Message::CloseFind);
        assert_eq!(
            ids(&shell),
            vec![first, second],
            "a missing one is recreated"
        );

        // Same count, wrong key — an orphan standing in for a missing buffer. A
        // length-only gate would wrongly take the fast path here.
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
        // #94's headline: a tab switch restores that tab's own caret — and, held in
        // the same buffer, its scroll offset — rather than resetting to the top.
        let (mut shell, _) = Shell::new();
        // Park tab 0's caret at an interior spot: the end of a 3-line paste.
        let _ = shell.update(Message::Edit(paste("one\ntwo\nthree")));
        let parked = shell.active_editor().cursor();
        assert_eq!((parked.position.line, parked.position.column), (2, 5));

        // Detour through a second tab, typing there so its caret differs.
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::Edit(paste("elsewhere")));

        // Back to tab 0: its caret is exactly where we left it, not (0, 0).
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
        // #94: undo/redo rewrite the text out from under the editor. The shell
        // splices the edit into the buffer in place (#137), and the core's
        // `RevealRange` then lands the caret on the edit, so the user sees what
        // changed; verified here end-to-end.
        let (mut shell, _) = Shell::new();
        // Two separate steps: the first insert carries a newline, which closes the
        // typing run, so "edit" is its own undo step rather than coalesced in.
        let _ = shell.update(Message::Edit(paste("top\n")));
        let _ = shell.update(Message::Edit(paste("edit")));

        // Undo drops "edit"; the caret reveals where it happened (start of line 2),
        // never the document top.
        let _ = shell.update(Message::Undo);
        assert_eq!(shell.active_editor().text().trim_end(), "top");
        let undo = shell.active_editor().cursor();
        assert_eq!(
            (undo.position.line, undo.position.column),
            (1, 0),
            "undo reveals the edit site, not (0, 0)"
        );

        // Redo restores it; the caret lands at the end of the restored span.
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

    // ---- Close-with-unsaved guard wiring (#31) ----

    #[test]
    fn closing_a_dirty_tab_asks_before_removing_it() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("unsaved")));
        assert!(shell.core.active_doc().dirty());
        let _ = shell.update(Message::TabClosed(0));
        // Nothing removed; the in-app confirm bar is armed instead.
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
        // Closing the focused tab falls back to a surviving tab; that tab's editor
        // buffer must be exactly as it was left — caret and scroll intact — not
        // rebuilt at the top (#94).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep\nthis\ncaret")));
        let parked = shell.active_editor().cursor();
        assert_eq!((parked.position.line, parked.position.column), (2, 5));

        // A fresh blank tab takes focus, then we close it — pristine, so no prompt.
        let _ = shell.update(Message::NewTab);
        let _ = shell.update(Message::TabClosed(1));
        assert_eq!(shell.core.active, 0, "focus falls back to the survivor");
        assert!(shell.confirm_close.is_none());

        // The survivor's caret is untouched.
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
        // The editor resynced onto the surviving document.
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
        // Still open until the async write reports back.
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
        // The editor resynced onto the surviving second tab.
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
        // A later successful save of the same tab must NOT surprise-close it.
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

    // ---- Large-file open guard wiring (#102) ----
    // The vendored editor shapes every line up front, so a huge file is slow to
    // open and holds gigabytes (#126); these assert the confirm-first wiring.
    // They deliberately never let a huge buffer reach the editor — shaping
    // ~200k lines in a debug build is ~65 s (see #102), 50k lines a quarter of
    // that — so the *load* path is exercised through a small stashed buffer,
    // while the *trip* path uses a big string that is only counted, never shaped.

    /// A buffer of `lines` lines, each `line_bytes` bytes including its `\n`.
    fn lines_of(lines: usize, line_bytes: usize) -> String {
        format!("{}\n", "a".repeat(line_bytes - 1)).repeat(lines)
    }

    /// The scan of a gated buffer of `lines` lines with no CR-joined long line.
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
        // Short lines, so this is the *line* gate alone: 100 KB is far under the
        // size gate and no line comes near the long-line gate.
        assert!(big.len() < LARGE_FILE_BYTES);
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/huge.log"),
            result: Ok(big.into_bytes()),
        });
        // The buffer is stashed for confirmation; nothing is loaded or shaped.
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
        let _ = shell.view(); // the large-file bar builds (many-line phrasing)
    }

    #[test]
    fn opening_a_many_megabyte_file_asks_before_loading() {
        // Lines well under the line gate and each far under the long-line gate,
        // but 10 MiB in total: the *size* gate alone trips (#126 — shaping cost
        // follows glyphs, and 200k × 60 B measured 7.5 GB of resident memory).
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
        let _ = shell.view(); // the large-file bar builds (size phrasing)
    }

    #[test]
    fn opening_one_enormous_line_asks_before_loading() {
        // A lone long line is fast to *open* but slow to *edit*, so it is gated on
        // its byte length even though the line count is only 1 (#102) — and
        // 500 KB is under the size gate, so this is the long-line gate alone.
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
        let _ = shell.view(); // the large-file bar builds (long-line phrasing)
    }

    #[test]
    fn a_file_just_under_every_threshold_is_not_gated() {
        // One line, one byte and one long-line byte short of the three gates at
        // once — then each gate pushed over on its own, so a gate that is dropped
        // or compared with the wrong inequality shows up as the case that stops
        // tripping. (Measured through the gate function: actually shaping 50k
        // lines in a debug build would take tens of seconds.)
        let under_lines = LARGE_FILE_LINES - 1;
        let line_bytes = (LARGE_FILE_BYTES - 1) / under_lines; // 167 → 8.35 MB total
        let under = lines_of(under_lines, line_bytes);
        assert!(under.len() < LARGE_FILE_BYTES);
        assert_eq!(under.lines().count(), under_lines);
        assert_eq!(large_file_scan(&under), None, "just under all three: opens");

        // + one line → the line gate.
        let one_more_line = format!("{under}z\n");
        assert!(one_more_line.len() < LARGE_FILE_BYTES);
        assert_eq!(
            large_file_scan(&one_more_line),
            Some(scan(LARGE_FILE_LINES))
        );

        // + the missing bytes on the last line (still a short line, same line
        // count) → the size gate.
        let pad = LARGE_FILE_BYTES - under.len();
        assert!(pad + line_bytes < LARGE_FILE_LINE_BYTES);
        let heavier = format!("{}{}\n", &under[..under.len() - 1], "b".repeat(pad));
        assert_eq!(heavier.len(), LARGE_FILE_BYTES);
        assert_eq!(heavier.lines().count(), under_lines);
        assert_eq!(large_file_scan(&heavier), Some(scan(under_lines)));

        // The last 3 000 short lines swapped for one line at the long-line gate:
        // fewer lines and fewer bytes than `under`, so only that gate can trip.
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
        // Drive only the confirm handler: the pending holds a *small* buffer so
        // the load actually shapes it, standing in for the huge real one.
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

    /// A gated `FileRead` for `path`: `big` is counted, never shaped, unless the
    /// test confirms it.
    fn read_gated(shell: &mut Shell, path: &str, big: String) {
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from(path),
            result: Ok(big.into_bytes()),
        });
    }

    /// The id of the file the large-file bar shows: what its buttons answer for.
    fn front_id(shell: &Shell) -> u64 {
        shell
            .confirm_large_open
            .front()
            .expect("a file is waiting")
            .id
    }

    /// The paths waiting behind the large-file bar, front first.
    fn queued(shell: &Shell) -> Vec<&Path> {
        shell
            .confirm_large_open
            .iter()
            .map(|p| p.path.as_path())
            .collect()
    }

    #[test]
    fn a_second_gated_file_waits_behind_the_first_instead_of_replacing_it() {
        // Two gated files arriving together (a multi-file drop, or several
        // command-line paths): the second used to overwrite the first's slot, so
        // the first was neither opened nor mentioned (#148).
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

        // Cancelling the first drops only the first; the second takes the bar.
        let _ = shell.update(Message::LargeOpenCancelled(front_id(&shell)));
        assert_eq!(queued(&shell), [Path::new("/tmp/wide.txt")]);
        assert_eq!(shell.core.docs.len(), 1, "nothing was opened");
        let _ = shell.view(); // the bar now builds for the second file

        // Accepting it loads the second file. The first was never loaded.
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
        // cosmic-text breaks buffer lines at `\n`, `\r\n` and a lone `\r` alike,
        // so all three shapes of the same text cost the same to shape and count
        // the same (#148). Each case sits exactly on the line gate, so a count
        // that is off by one either way flips the result.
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
        // A lone `\r` right before a `\r\n` ends a line of its own: "x", then an
        // empty line.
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
        // A classic Mac OS file: 600 KB of 12-byte lines ended by lone `\r`s.
        // `str::lines` saw one 600 KB line, so the prompt said "has a very long
        // line"; it is 50 000 short lines on screen (#148).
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
        // Fewer lines than the line gate and under the size gate, but still a
        // single 540 KB line to the core, which breaks lines at `\n` only: every
        // keystroke would recount words over all of it (`Document::splice`). So
        // the long-line gate still trips, and the prompt names the cause rather
        // than "a very long line" the user cannot see (#148).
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
        let _ = shell.view(); // the bar builds with the CR phrasing
    }

    #[test]
    fn an_answer_for_a_file_the_bar_no_longer_shows_is_ignored() {
        // Answers carry the id of the file the bar showed (#148). A click queued
        // during the first file's load arrives after the bar has moved on to
        // the second file, in the same place with the same buttons, and must
        // not answer for it.
        let (mut shell, _) = Shell::new();
        let long = "a".repeat(LARGE_FILE_LINE_BYTES);
        read_gated(&mut shell, "/tmp/first.txt", long.clone());
        read_gated(&mut shell, "/tmp/second.txt", long);
        let first = front_id(&shell);
        let _ = shell.update(Message::LargeOpenConfirmed(first));
        assert_eq!(shell.core.active_doc().title(), "first.txt");

        // The same click again, and a stale Cancel: both name the first file.
        let _ = shell.update(Message::LargeOpenConfirmed(first));
        let _ = shell.update(Message::LargeOpenCancelled(first));
        assert_eq!(queued(&shell), [Path::new("/tmp/second.txt")]);
        assert_eq!(shell.core.docs.len(), 1, "the second file was not opened");

        let _ = shell.update(Message::LargeOpenCancelled(front_id(&shell)));
        assert!(shell.confirm_large_open.is_empty());
    }

    #[test]
    fn the_prompt_says_how_many_more_large_files_are_waiting() {
        // The bar comes back for each queued file; saying so up front makes that
        // expected rather than a surprise (#148).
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
        // 42 000 lines of 200 bytes ended by lone `\r`s: under the line gate,
        // over the size gate, and one 8 MB line to the core. The size phrasing
        // leads, and the CR cause, the worst per-keystroke case, still shows.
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
        // Two short on-screen lines joined by a lone `\r` into one long core line.
        assert_eq!(
            large_file_scan(&format!("{half}\r{half}")),
            Some(LargeFileScan {
                lines: 2,
                cr_joined: true,
            })
        );
        // A line that is long on screen too stays "a very long line", even when
        // lone `\r`s appear elsewhere in the file.
        let long = "c".repeat(LARGE_FILE_LINE_BYTES);
        assert_eq!(large_file_scan(&format!("a\rb\n{long}")), Some(scan(3)));
        assert_eq!(large_file_scan(&format!("a\r{long}")), Some(scan(2)));
    }

    // ---- Quit / window-close guard wiring (#69) ----

    #[test]
    fn the_window_holds_the_close_request_for_the_quit_guard() {
        // Regression guard (#69): the OS close request must NOT auto-exit — the
        // shell has to intercept it as `QuitRequested` so unsaved tabs can prompt.
        // If this flips back to `true` (e.g. a stray `.exit_on_close_request` call
        // clobbered by `.window(..)`, the original bug), closing the window with a
        // dirty tab silently discards it and no `CloseRequested` ever reaches us.
        assert!(
            !window_settings().exit_on_close_request,
            "the window must hold its close request for the unsaved-changes guard"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn window_settings_carry_the_desktop_entry_app_id() {
        // #95: the Wayland app_id / X11 WM_CLASS must equal the `.desktop` file's
        // basename (and its StartupWMClass) or compositors can't resolve the
        // launcher icon / grouping — and Flatpak (#91) requires the exact match.
        assert_eq!(
            window_settings().platform_specific.application_id,
            "io.github.PierreFouquet.NotepadExtra"
        );
    }

    #[test]
    fn close_request_and_ctrl_q_route_to_the_quit_guard() {
        // The window ✕ / Alt+F4 close request and the Ctrl/⌘+Q accelerator both
        // enter the unsaved-changes guard rather than exiting outright (#69).
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;
        let close = iced::Event::Window(iced::window::Event::CloseRequested);
        assert!(matches!(
            on_window_event(close, status, id),
            Some(Message::QuitRequested)
        ));
        // Ctrl/⌘+Q, regardless of the key's reported case…
        assert!(matches!(
            on_key(ch("q"), cmd()),
            Some(Message::QuitRequested)
        ));
        assert!(matches!(
            on_key(ch("Q"), cmd()),
            Some(Message::QuitRequested)
        ));
        // …but a bare "q" with no command modifier is just typing.
        assert!(on_key(ch("q"), Modifiers::empty()).is_none());
    }

    #[test]
    fn quitting_with_a_dirty_tab_asks_before_exiting() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("unsaved")));
        assert!(shell.core.active_doc().dirty());
        let _ = shell.update(Message::QuitRequested);
        // Nothing exits; the quit-all bar is armed with the unsaved count instead.
        assert_eq!(shell.confirm_quit, Some(1));
        assert_eq!(shell.core.docs.len(), 1);
        let _ = shell.view(); // the quit bar builds
    }

    #[test]
    fn quitting_clean_exits_without_a_prompt() {
        // A pristine window quits straight away — no bar, exactly as before the
        // guard existed. (The core emits `Quit`; `run_effect` issues the window
        // close, which can't be observed headlessly, so we assert the *absence* of
        // a prompt — the branch that distinguishes clean from dirty.)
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
        // Discard-all clears the bar and hands the core a `QuitDiscardAll`, which
        // emits `Quit` → the window close (unobservable headlessly). We assert the
        // prompt is gone and the path runs without panicking.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("throwaway")));
        let _ = shell.update(Message::QuitRequested);
        assert!(shell.confirm_quit.is_some());
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::DiscardAll));
        assert!(shell.confirm_quit.is_none());
    }

    #[test]
    fn saving_all_on_quit_writes_each_dirty_doc() {
        // Save-all clears the bar and kicks off the writes; when a write lands (fed
        // as the runtime would), the doc is marked saved — proof the save-all path
        // wrote it. The final `Quit` (window close) is exercised by the core tests.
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

        // The async write can't run headless; land its result as the runtime would.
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
        // Save-all on an untitled doc opens the Save-As picker; cancelling it aborts
        // the whole quit and leaves the app open with the tab intact (#69).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("scratch"))); // untitled, dirty
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::QuitRequested);
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll)); // → save picker
        let _ = shell.update(Message::SavePicked { id, path: None }); // user cancels
        assert_eq!(shell.core.docs.len(), 1, "still open");
        assert!(shell.core.active_doc().dirty(), "the changes are kept");
        // A later successful save of the same tab must NOT surprise-exit the app.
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
        // The `Quit` effect maps to the window-close task; exercise it directly so
        // the exit plumbing (`request_exit`) is covered even though the returned
        // task can't be driven headlessly.
        let (mut shell, _) = Shell::new();
        let _ = shell.run_effect(Effect::Quit);
        // Without this, `run` would take the end for a lost connection (#187).
        assert!(EXIT_REQUESTED.load(Ordering::Relaxed));
    }

    // ---- Find / Replace / Go-to-line wiring (#33) ----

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
        // The RevealRange effect actually selected the first match in the widget.
        assert_eq!(shell.active_editor().selection().as_deref(), Some("foo"));
        // Find Next moves the selection to the second occurrence.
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
        // The editor resynced and the selection landed on the next match.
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
        // #97 item 1: opening the bar seeds the field from a single-line
        // selection — and searches the whole buffer, not just the selected
        // occurrence. Build a partial "foo" selection with *no* prior query, so
        // the seeded field can only have come from the selection (not a residual
        // query left over from an earlier search).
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
        // The field was seeded purely from the selection...
        assert_eq!(shell.core.find.query, "foo");
        // ...and it counts every occurrence, not just the selected one.
        assert_eq!(shell.core.find.count, 2);
        // The seed filled the field but selected no new match (item 2).
        assert!(shell.core.find.current.is_none());
    }

    #[test]
    fn opening_find_ignores_a_multiline_selection() {
        // #97 item 1 prefills only from a *single-line* selection; a multi-line
        // selection opens the bar with an empty field.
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

    // ---- Status bar wiring (#37) ----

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
        // #97 item 8: with nothing selected the count is 0, so the view hides the
        // "Sel" cell (its `if s.selection > 0` gate). Only a real selection shows it.
        assert_eq!(shell.status().selection, 0);
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let s = shell.status();
        assert_eq!(s.selection, 5);
        // Cross-check against the widget's own selected text.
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

    // ---- Character encoding open / reopen / convert wiring (#50/#59/#103) ----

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
        // 0x92 (a Windows-1252 curly apostrophe) is not valid lone UTF-8, so the
        // file must still open rather than erroring or showing a hex dump (#59).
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
        // A reopen forcing Windows-1252: 0x97 is its em dash. The `FileReloaded`
        // arm force-decodes the re-read bytes and replaces the buffer.
        let _ = shell.update(Message::FileReloaded {
            id,
            encoding: core::FileEncoding::from_label("Windows-1252").unwrap(),
            result: Ok(vec![b'a', 0x97, b'b']),
        });
        assert_eq!(shell.core.active_doc().content(), "a—b");
        assert_eq!(shell.status().encoding, "Windows-1252");
    }

    // ---- Core rewrites applied to the buffer in place (#137) ----

    /// A buffer holding `text` with the caret at `caret` and, if given, the
    /// selection anchored at `anchor`.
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
        // Replace across lines, delete across lines, insert lines: the buffer
        // ends up holding exactly what the core's text does.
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
        // An edit elsewhere must not move the user's caret or selection
        // through the text: replace-all and whole-document text operations
        // send no reveal, so this is where their caret (and view) ends up.
        let text = "abc\ndef\nghi";
        // "bc\nd" at (0, 1) becomes "XY": "aXYef\nghi".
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
        // Before the edit: untouched.
        check((0, 0), None, ((0, 0), None));
        check((0, 1), None, ((0, 1), None)); // exactly at its start
        // Inside the replaced text: lands at the end of the inserted text.
        check((0, 2), None, ((0, 3), None));
        check((1, 0), None, ((0, 3), None));
        // At or after its end on the same line: shifted by the line change.
        check((1, 1), None, ((0, 3), None)); // exactly at its end
        check((1, 3), None, ((0, 5), None));
        // On a later line: only the line number moves.
        check((2, 2), None, ((1, 2), None));
        // A selection maps both ends.
        check((2, 3), Some((0, 0)), ((1, 3), Some((0, 0))));
    }

    #[test]
    fn splicing_an_edit_drops_a_word_or_line_selection_instead_of_leaving_an_empty_one() {
        // A double- or triple-click selection reports its click point as both
        // the caret and the anchor. Restored as is, it became an empty
        // selection, and the next Backspace deleted nothing. A replace-all or a
        // whole-document text operation sends no reveal, so this is the state
        // the user is left in.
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
        // #153: the editor breaks lines at a lone `\r` and takes `\r\n` and
        // `\n\r` as one ending each, so the edit's span comes from the buffer's
        // own lines. The core's diff can end an edit inside a two-byte ending,
        // where no cursor stands; the span widens to the whole ending.
        let cases = [
            // Lone CRs (a CR-only file): the edit is on the editor's line 2.
            ("one\rtwo\rthree", core_edit(8, "three", "3")),
            // Removes the `\n` of a `\r\n`: starts inside the ending.
            ("one\r\ntwo", core_edit(4, "\n", " ")),
            // Removes the `\r` of a `\r\n`: ends inside the ending.
            ("one\r\ntwo", core_edit(3, "\r", "")),
            // Inserts between the two bytes of a `\n\r`.
            ("a\n\rb", core_edit(2, "", "X")),
            // Starts inside one `\r\n` and ends inside the next.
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

        // The buffer's lines depend on its history, not only on its text.
        // Enter at the start of "b" leaves `\r` and `\n` as two endings, so
        // offset 2 starts a line here, where a fresh parse of "a\r\nb" finds it
        // inside one `\r\n` ending.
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
        // #153 lets #137's in-place edit cover text with a `\r` too: replace-all
        // sends no reveal, so the caret keeps its place in the text, where a
        // rebuild of the buffer put it back at the top.
        for (text, query, replacement, replaced, caret_after) in [
            ("one\rtwo\nthree", "three", "3", "one\rtwo\n3", (2, 1)),
            ("one\r\ntwo", "\n", " ", "one\r two", (1, 4)),
            // The document is CR-free after this one; the buffer still splices.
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

    /// A shell holding a CR-only file, the shape a classic Mac OS file keeps on
    /// load (#153): the core sees one line, the editor three.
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
        // #153: the reveal put the selection at (0, 8)..(0, 13) by the core's
        // `\n`-only lines, past the end of the editor's line "one", and the next
        // keystroke panicked inside cosmic-text.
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
        // #153: the selection's (1, 0)..(1, 3) went through the core's line
        // index, which has no line 1 here, and UPPERCASE rewrote "one" instead.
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
        // #153: the matched brackets were mapped back through the core's line
        // index, onto line 0 past the end of "one".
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
        // Go to line 2 of "a\n\rb": the core's line 2 starts between the `\n`
        // and the `\r` of one `\n\r` ending, where no cursor stands. A caret
        // rounds forward, onto the line the offset begins (#153).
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
        // Finding the `\n` of a `\r\n` reveals offsets 4..5, which start inside
        // the ending. The selection's start rounds back, so it covers the
        // match: the whole ending (#153).
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("one\r\ntwo")));
        let _ = shell.update(Message::FindQueryChanged("\n".into()));
        let _ = shell.update(Message::FindNext);
        assert_eq!(caret_of(shell.active_editor()), ((1, 0), Some((0, 3))));
    }

    #[test]
    fn a_redo_after_a_reveal_inserts_without_eating_the_revealed_selection() {
        // Found by `buffer_sync` (#137). Replace-next reveals the replacement
        // as a selection. The redo after it is a pure insertion, spliced in by
        // moving a bare caret to the edit and pasting, but the editor's
        // `move_to` kept the selection's anchor, so the paste replaced the
        // selected "\n" too: the buffer said " " while the core said "\n ".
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
        // A caret-only reveal (#137): the old anchor used to survive, so
        // go-to-line turned the selection into one running to the new line,
        // and the next keystroke replaced all of it.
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
        // Cost pin (#137). Rebuilding the buffer made cosmic-text reshape every
        // line on each undo: about 1.1 s per Ctrl+Z at 20k lines in a release
        // build, and about 1.1 s per step at 10k lines in this debug one, where
        // the 200 steps below took 218 s rebuilding and take about 1.3 s
        // spliced in place. The bound sits an order of magnitude from both.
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
        //! Invalidation pin for the in-place buffer edits (#137): after any
        //! sequence of typing, caret moves, undo / redo, replaces and text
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
            // Mostly ASCII, newlines, carriage returns and tabs, and some
            // multi-byte and right-to-left characters. The `\r`s make every
            // ending shape the editor knows (`\n`, `\r`, `\r\n`, `\n\r`), and
            // Enter and pastes beside them build buffers whose lines a fresh
            // parse of their text would not give (#153).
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
                    // The caret converts to an offset of the core's text that
                    // splits the caret's line where the caret does, and back
                    // to the same position (#153).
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

    /// A reload or reopen result for tab `id`, as both async paths deliver it.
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
        // #143: the read behind Reload-after-external-change (#51) or
        // Reopen-with-encoding (#50) can finish after the user switched tabs.
        // The core rewrote the reloaded tab A, but the shell rebuilt the active
        // tab B's buffer: B's caret jumped to the top, A kept its old text, and
        // the first keystroke in A sent that old text to the core, silently
        // undoing the reload.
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
        // The reloaded tab was closed before its read finished: the core
        // ignores the result, and no buffer is rebuilt in its place.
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
        // A reopen forcing UTF-16 LE on an odd number of bytes: those bytes are
        // not validly decodable, so `decode_strict` refuses and the reopen is
        // blocked — the banner names it and the buffer is left untouched, the same
        // way a lossy save is blocked.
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
        // The lone blank tab has no path, so picking an encoding *converts*: it
        // records the save encoding and marks the tab dirty for the next Save.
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
        let _ = shell.view(); // the highlighted view still builds

        // "Auto-detect" clears the override, back to the detected language.
        let _ = shell.update(Message::SetLanguage(AUTO_DETECT_LABEL.to_string()));
        assert_eq!(shell.core.active_doc().language(), "Rust");
        assert_eq!(shell.core.active_doc().manual_lang, None);
    }

    #[test]
    fn picker_shows_the_auto_detected_language() {
        let (mut shell, _) = Shell::new();
        // A fresh untitled buffer is unclassified → the picker reads "Plain Text".
        assert_eq!(shell.language_picker_selection(), "Plain Text");

        // Opening a file auto-detects it: the picker follows without any manual pick.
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
        // A manual override shows itself, and the selection is always a real option.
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
        // iced's software compositor diffs each frame's layers against a
        // buffer-age-indexed history to compute a minimal damage rectangle; under
        // fast continuous updates (e.g. every keystroke) that history goes stale
        // on Wayland, producing visible tearing. Flipping the nudge on every
        // `update` call forces a full redraw every frame instead, sidestepping the
        // partial-damage path entirely (see `Shell::repaint_nudge` / `app_style`).
        let (mut shell, _) = Shell::new();
        let base = shell.repaint_nudge;

        // Auto-detect on open changes the language → nudge flips.
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from("/tmp/x.rs"),
            result: Ok("fn main() {}\n".as_bytes().to_vec()),
        });
        assert_ne!(
            shell.repaint_nudge, base,
            "opening a file must flip the nudge"
        );
        let after_open = shell.repaint_nudge;

        // Even a message that doesn't change the language flips it — every
        // painting update forces a full redraw now, not just language changes.
        let _ = shell.update(Message::ToggleWordWrap);
        assert_ne!(
            shell.repaint_nudge, after_open,
            "every painting update must flip the nudge, not just language changes"
        );
        let after_toggle = shell.repaint_nudge;

        // The exception: cursor tracking for the context-menu anchor (#97 item 3)
        // paints nothing and arrives on every pointer motion, so it must NOT flip
        // the nudge — otherwise moving the mouse would repaint the whole window
        // continuously. The same exclusion governs the readout cache (#126):
        // pointer motion cannot move the caret, so it must not refresh the
        // readouts either — shown by moving the caret behind the cache first.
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

        // A manual pick changes it again → flips (from the unchanged state), and
        // being a state change it refreshes the readouts from the live caret.
        let _ = shell.update(Message::SetLanguage("Python".to_string()));
        assert_ne!(shell.repaint_nudge, after_toggle);
        assert_eq!(
            (shell.status().column, shell.status().language),
            (4, "Python"),
            "a painting update refreshes the readouts"
        );

        // The nudged background differs from the plain one, so `present` sees a
        // changed clear-colour and repaints the whole surface.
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
        // The picker and the label→op map must never drift: every non-header
        // entry resolves to a `TextOp`, and every header resolves to `None`.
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
        // An unknown label is inert rather than a panic.
        assert!(textop_from_label("not a real op").is_none());
        // A representative label resolves to the expected op.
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
        // The shell wires the zoom buttons straight through to the core (#35) and
        // must not resync/clear the editor: typed text survives a zoom.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        let base = shell.core.font_size();

        let _ = shell.update(Message::ZoomIn);
        assert_eq!(shell.core.font_size(), base + 1);
        let _ = shell.update(Message::ZoomReset);
        assert_eq!(shell.core.font_size(), core::State::DEFAULT_FONT_SIZE);

        // Zooming left the live buffer and its dirty flag alone.
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn wrap_toggle_flips_core_state_without_touching_the_buffer() {
        // The Wrap button routes straight through to the core (#34) and, like
        // zoom, must not resync/clear the editor: typed text survives a toggle.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(!shell.core.word_wrap(), "starts off");

        let _ = shell.update(Message::ToggleWordWrap);
        assert!(shell.core.word_wrap());
        let _ = shell.update(Message::ToggleWordWrap);
        assert!(!shell.core.word_wrap());

        // Toggling left the live buffer and its dirty flag alone, and the view
        // still renders in either wrap state.
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
        assert!(shell.core.active_doc().dirty());
        let _ = shell.view();
        let _ = shell.update(Message::ToggleWordWrap);
        let _ = shell.view();
    }

    // ---- Editor niceties (#41) ----

    #[test]
    fn line_numbers_toggle_flips_core_state_and_the_view_still_builds() {
        // The "#" button routes straight through to the core, like Wrap, and must
        // not resync/clear the editor. The gutter is on by default.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(shell.core.show_line_numbers(), "starts on");

        let _ = shell.update(Message::ToggleLineNumbers);
        assert!(!shell.core.show_line_numbers());
        let _ = shell.view(); // the gutter-off view builds
        let _ = shell.update(Message::ToggleLineNumbers);
        assert!(shell.core.show_line_numbers());
        let _ = shell.view(); // the gutter-on view builds

        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
        assert!(shell.core.active_doc().dirty());
    }

    // ---- Light / Dark theme (#36) ----

    #[test]
    fn theme_toggle_flips_core_and_maps_to_iced_theme() {
        // The Dark button routes straight through to the core, like Wrap, and must
        // not resync/clear the editor. Light by default; each toggle flips it, and
        // the shell's custom `iced::Theme` follows (#70): `theme()` rebuilds the
        // palette from the *matching* token set, so light must carry the `LIGHT`
        // tokens and dark the `DARK` ones. The view builds in either theme.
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
        let _ = shell.view(); // the light view builds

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
        // The mapping actually depends on the mode — a stuck or swapped `tokens()`
        // (light and dark yielding the same palette) fails right here.
        assert_ne!(dark.background, light.background, "dark and light differ");
        let _ = shell.view(); // the dark view builds

        let _ = shell.update(Message::ToggleTheme);
        assert_eq!(shell.core.theme(), core::ThemeMode::Light);
        assert_eq!(shell.theme().palette().background, theme::LIGHT.app_bg);

        // The toggle left the live buffer and its dirty flag untouched.
        assert_eq!(shell.active_editor().text().trim_end(), "keep me");
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn the_iced_theme_is_built_once_per_mode_and_shared_across_frames() {
        // iced asks for the theme on every frame (#126): each mode must come back
        // as a clone of one shared `Arc`, not a freshly generated palette per call.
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
        // Paste leaves the caret just after ')', so ')' (col 2) matches '(' (col 0).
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
        // The caret after the lone '(': it is highlighted, but has no partner.
        let b = shell
            .active_bracket()
            .expect("the lone bracket is highlighted");
        assert_eq!(b.here, Position { line: 0, column: 0 });
        assert_eq!(b.partner, None);
    }

    // ---- Per-update readout cache (#126) ----
    //
    // `view` reads the status bar and the bracket highlight from a cache that
    // `update` refreshes, instead of deriving them on every frame. These tests
    // pin both halves: the cache follows every kind of state change, and the two
    // messages excluded from the refresh really do leave it alone. The latter is
    // observed by moving the caret *behind the shell's back* — something no
    // production path does (every caret move arrives as a message through
    // `update`) — so a readout still showing the old caret is provably cached.

    #[test]
    fn pointer_tracking_and_resizes_do_not_recompute_the_readouts() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("ab(x)\nmore")));
        // The caret sits at the end of line 2, where no bracket is adjacent.
        assert_eq!((shell.status().line, shell.status().column), (2, 5));
        assert!(shell.active_bracket().is_none());
        // Park the *live* caret right after the ')' on line 1 — where the status
        // would read (1, 6) and a pair is adjacent — without telling the cache.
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
        // Scrolling repaints but moves no caret: a wheel tick's `Scroll` action,
        // the nudge it sends and the settle frames that follow all leave the
        // cache alone (#126) — they would otherwise run the bracket scan up to
        // five times per tick.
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

        // Any other message is a potential state change and refreshes the cache
        // from the live caret.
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

        // A caret-only action — not an edit, so the core never hears of it —
        // still refreshes the position.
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

        // An edit refreshes the totals, the caret and the bracket readout.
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

        // Undo rewrites the text and the shell splices it into the buffer: the
        // total goes back and the bracket readout clears.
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
        // Incremental find selects the first match through `Effect::RevealRange`,
        // which moves the editor caret inside `dispatch`.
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
        // The heart of #38: settings changed in one session must come back in the
        // next. This drives the *real* save + load path through an actual file —
        // only the config *location* is swapped for a temp dir so the test never
        // touches the user's real config.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notepad-extra").join("preferences.json");

        // --- Session 1: the user changes zoom and word-wrap. Persist them exactly
        // as the `Effect::SavePreferences` handler does (same JSON, same writer).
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

        // --- Session 2 ("restart"): a brand-new shell loads that file, exactly as
        // `boot` does, and must come up with the persisted settings — not defaults.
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
        // The two pickers drive independent core prefs; picking one leaves the
        // other untouched (both start at the bundled default).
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
        // "Restarting" with no config file yet (or after it was deleted) must
        // recover to the out-of-the-box defaults, never fail.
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
        // A truncated / garbage file on disk must not crash startup: load
        // recovers to defaults (the corrupt-recovery guarantee, end to end).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        core::io::write_file(&path, "{ this is not valid json").expect("write junk");

        let (mut shell, _) = Shell::new();
        shell.core.apply_preferences(&load_preferences_from(&path));
        assert_eq!(shell.core.font_size(), core::State::DEFAULT_FONT_SIZE);
        assert!(!shell.core.word_wrap());
    }

    // ---- File open / save wiring gap-fill (#29) ----

    #[test]
    fn cancelling_the_open_dialog_leaves_everything_untouched() {
        // A cancelled open picker (`OpenPicked(None)`) must be a clean no-op: no
        // new tab, no error, the live buffer preserved.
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

    /// A character key, as the runtime delivers it (unmodified logical key).
    fn ch(c: &str) -> Key {
        Key::Character(c.into())
    }

    /// The cross-platform "command" modifier (Ctrl elsewhere, ⌘ on macOS) so the
    /// tests exercise the same `command()` path the app sees on every platform.
    fn cmd() -> Modifiers {
        Modifiers::COMMAND
    }

    /// A focused-editor [`text_editor::KeyPress`] for `key` + `modifiers`, the way
    /// the widget hands one to [`editor_key_binding`]. `focused` toggles the
    /// status the closure gates on.
    fn key_press(key: Key, modifiers: Modifiers, focused: bool) -> text_editor::KeyPress {
        // Real typed characters carry their `text`; the widget's default binding
        // reads it to produce an `Insert`, so mirror that for character keys.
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
        // The core of #39: each Ctrl/Cmd letter maps to the matching editing
        // intent. `on_key`
        // publishes them from the global subscription (working from any focus).
        assert!(matches!(on_key(ch("n"), cmd()), Some(Message::NewTab)));
        assert!(matches!(on_key(ch("o"), cmd()), Some(Message::Open)));
        assert!(matches!(on_key(ch("s"), cmd()), Some(Message::Save)));
        assert!(matches!(on_key(ch("z"), cmd()), Some(Message::Undo)));
        assert!(matches!(on_key(ch("y"), cmd()), Some(Message::Redo)));
        // Find / Replace / Go-to all open the one shared bar, but each aims at its
        // own field (#128) — asserting the *field* too, so a regression that
        // collapsed all three back onto one target would fail here.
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
        // Shift promotes Save→Save As and Undo→Redo, and F3→Find Prev.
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
        // Ctrl+= and Ctrl++ both zoom in; Ctrl+- and Ctrl+_ both zoom out; Ctrl+0
        // resets. Each key's two glyphs are handled together.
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
        // The two named-key shortcuts fire on their own, no command modifier.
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
        // Some layouts deliver the shifted (upper-case) character; the mapping
        // lower-cases it, so Ctrl+Shift+S still resolves to Save As, not nothing.
        assert!(matches!(
            on_key(ch("S"), cmd() | Modifiers::SHIFT),
            Some(Message::SaveAs)
        ));
        assert!(matches!(on_key(ch("N"), cmd()), Some(Message::NewTab)));
    }

    #[test]
    fn plain_keys_and_unbound_accelerators_are_left_alone() {
        // Plain typing (no command modifier) is never intercepted, so the editor
        // still receives it.
        assert!(on_key(ch("n"), Modifiers::empty()).is_none());
        assert!(on_key(ch("a"), Modifiers::empty()).is_none());
        // The editor's own Ctrl+C/V/X/A bindings and any other unbound accelerator
        // map to nothing here, so the widget's default binding keeps them. (Ctrl+Q
        // is deliberately *not* in this set — it is the quit accelerator, #69.)
        for c in ["c", "v", "x", "a", "1"] {
            assert!(
                on_key(ch(c), cmd()).is_none(),
                "Ctrl+{c} is not a shell accelerator"
            );
        }
        // A non-character, non-shortcut named key is ignored too.
        assert!(on_key(Key::Named(Named::Enter), Modifiers::empty()).is_none());
    }

    #[test]
    fn editor_key_binding_suppresses_accelerator_insertion_only_while_focused() {
        use text_editor::Binding;

        // The insertion-bug fix (#39): a focused editor turns an accelerator key
        // (Ctrl+=, Ctrl+S, …) into an empty `Sequence`, which the widget *consumes*
        // (so nothing is typed) while doing nothing itself — `on_key` remains the
        // single place the message is published, so there is no double-fire.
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

        // Unfocused, the closure never suppresses — it defers to the default
        // binding (which is None for an unfocused editor), leaving the key for
        // whichever widget *is* focused.
        assert!(!matches!(
            editor_key_binding(key_press(ch("="), cmd(), false)),
            Some(Binding::Sequence(_))
        ));

        // A plain focused keystroke is left to the default binding (an Insert),
        // never suppressed.
        assert!(matches!(
            editor_key_binding(key_press(ch("a"), Modifiers::empty(), true)),
            Some(Binding::Insert('a'))
        ));

        // The editor's own Ctrl+C is deferred to the default (Copy), not ours.
        assert!(matches!(
            editor_key_binding(key_press(ch("c"), cmd(), true)),
            Some(Binding::Copy)
        ));
    }

    #[test]
    fn on_event_routes_key_presses_and_falls_back_to_window_events() {
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;

        // A key press is mapped through the shortcut table (Ctrl+S → Save).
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

        // A non-keyboard event still reaches the window mapper (drag-and-drop).
        let dropped = iced::Event::Window(iced::window::Event::FileDropped("/tmp/x.txt".into()));
        assert!(matches!(
            on_event(dropped, status, id),
            Some(Message::FileDropped(_))
        ));

        // A key *release* is not a shortcut trigger and maps to nothing.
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
        // Ctrl+F opens the bar; pressing it again must not toggle it shut (unlike
        // the toolbar's ToggleFind), so repeated accelerators keep it open.
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.find.open);
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open);
        let _ = shell.update(Message::OpenFind(FindField::Find));
        assert!(shell.core.find.open, "a second open keeps the bar up");
        // A different field's accelerator on an already-open bar likewise leaves
        // it open (it only re-aims the focus).
        let _ = shell.update(Message::OpenFind(FindField::Replace));
        assert!(shell.core.find.open, "Ctrl+H keeps the open bar up");
    }

    #[test]
    fn escape_dismisses_about_then_find_then_is_inert() {
        let (mut shell, _) = Shell::new();

        // Nothing open: Escape is a harmless no-op.
        let _ = shell.update(Message::Escape);
        assert!(!shell.core.about_open() && !shell.core.find.open);

        // With both open, Escape closes About first (About takes priority)…
        let _ = shell.update(Message::OpenFind(FindField::Find));
        let _ = shell.update(Message::ToggleAbout);
        assert!(shell.core.about_open() && shell.core.find.open);
        let _ = shell.update(Message::Escape);
        assert!(!shell.core.about_open(), "About closes first");
        assert!(shell.core.find.open, "the find bar is still up");

        // …then a second Escape closes the find bar.
        let _ = shell.update(Message::Escape);
        assert!(!shell.core.find.open, "the find bar closes next");
    }

    // ---- Drag-and-drop file open wiring (#42) ----

    /// Land a dropped `path` exactly as the runtime does: `Message::FileDropped`
    /// calls `read_into_tab`, which reads off-thread and re-enters as `FileRead`.
    /// The async read can't run under the headless test, so we perform the same
    /// real `read_file_bytes` here and feed its result straight into the shell —
    /// the faithful, synchronous equivalent of a completed drop.
    fn drop_file(shell: &mut Shell, path: &Path) {
        // Prove the drop message itself is accepted and routed without panicking
        // (it returns the read task we can't drive here), then land the bytes.
        let _ = shell.update(Message::FileDropped(path.to_path_buf()));
        let result = core::io::read_file_bytes(path);
        let _ = shell.update(Message::FileRead {
            path: path.to_path_buf(),
            result,
        });
    }

    #[test]
    fn on_window_event_maps_each_drag_phase() {
        // The subscription mapper turns each drag phase into its message — hover
        // raises the overlay, leave lowers it, drop opens the file — and ignores
        // unrelated window events.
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
        // An unrelated window event maps to nothing.
        let other = iced::Event::Window(iced::window::Event::Unfocused);
        assert!(on_window_event(other, status, id).is_none());
    }

    #[test]
    fn a_wheel_scroll_forces_a_full_repaint() {
        // A scroll carries no widget message, so the subscription turns it into a
        // ScrollNudge purely so `update` flips the repaint nudge — otherwise the
        // software renderer's partial-damage path leaves duplicated, "bunched"
        // rows behind when scrolling a font / language dropdown.
        let id = iced::window::Id::unique();
        let status = iced::event::Status::Ignored;
        let scroll = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 },
        });
        assert!(matches!(
            on_event(scroll, status, id),
            Some(Message::ScrollNudge)
        ));

        // Handling it flips the nudge, so the next frame takes the full redraw.
        let (mut shell, _) = Shell::new();
        let before = shell.repaint_nudge;
        let _ = shell.update(Message::ScrollNudge);
        assert_ne!(shell.repaint_nudge, before);
        // It also arms the settle window so a few more full repaints follow the
        // gesture (while armed, `subscription` drives a per-frame `ScrollSettle`).
        assert!(shell.scroll_settle > 0, "scroll arms the settle window");
        // Each settle tick flips the nudge (another full repaint) and counts down;
        // draining it returns the app to redraw-on-demand.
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
        // The overlay (#42) is up only while a file hovers: a hover raises it, a
        // leave lowers it, and an actual drop lowers it too (the drop consumes the
        // hover). The view renders in both states without panicking.
        let (mut shell, _) = Shell::new();
        assert!(!shell.drag_hover, "no overlay at rest");

        let _ = shell.update(Message::FilesHovered);
        assert!(shell.drag_hover, "hover raises the overlay");
        let _ = shell.view();

        let _ = shell.update(Message::FilesHoveredLeft);
        assert!(!shell.drag_hover, "leaving lowers it");

        // A drag that ends in a drop also lowers the overlay.
        let _ = shell.update(Message::FilesHovered);
        assert!(shell.drag_hover);
        let _ = shell.update(Message::FileDropped(PathBuf::from("/tmp/nope.txt")));
        assert!(!shell.drag_hover, "a drop lowers the overlay");
    }

    #[test]
    fn dropping_files_opens_a_tab_each() {
        // The core of #42: several files dropped onto a fresh window open in
        // their own tabs (the first reusing the pristine blank), each carrying
        // its own content, with the last one focused.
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
        // Dropping a folder must be quietly skipped (surfaced as a status error),
        // never opened as a document and never a panic — the read fails and the
        // `FileRead` error arm opens nothing.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, dir.path());
        assert_eq!(shell.core.docs.len(), 1, "still just the blank tab");
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(shell.error.is_some(), "the skip is surfaced");
    }

    #[test]
    fn dropping_missing_or_binary_files_is_skipped() {
        // A path that no longer exists and a non-UTF-8 (binary) file are both
        // bad-read cases: skipped without opening a tab, never a panic (#42).
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();

        drop_file(&mut shell, &dir.path().join("gone.txt")); // never existed
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.error.is_some());

        let binary = dir.path().join("blob.bin");
        std::fs::write(&binary, [0xFF, 0xFE, 0x00, 0x01]).expect("write bytes");
        drop_file(&mut shell, &binary);
        assert_eq!(shell.core.docs.len(), 1, "binary never becomes a tab");
    }

    #[test]
    fn rapid_repeated_drops_stay_well_behaved() {
        // Many files dropped back to back (the #42 stress case) must all open
        // without a panic or a lost tab.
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

    // ---- About dialog + external links wiring (#40) ----

    #[test]
    fn about_button_toggles_the_panel() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.about_open());
        let _ = shell.update(Message::ToggleAbout);
        assert!(shell.core.about_open());
        let _ = shell.update(Message::ToggleAbout);
        assert!(!shell.core.about_open());
        // Explicit close also clears it, and the panel renders while open.
        let _ = shell.update(Message::ToggleAbout);
        let _ = shell.view();
        let _ = shell.update(Message::CloseAbout);
        assert!(!shell.core.about_open());
    }

    #[test]
    fn opening_a_link_is_harmless_to_the_document() {
        // Whatever the link, dispatching it must never disturb the buffer or its
        // tabs (the core vets the URL; the shell only forwards it). We drive both
        // a safe and an unsafe URL to exercise the routing without launching a
        // real browser in the test.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("body")));
        for url in [HOMEPAGE_URL, LICENSE_URL, ISSUES_URL] {
            // Every About link is a safe https URL the core will accept.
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
        // The About panel's version is baked in at build time from the workspace
        // `[workspace.package]` version (see `build.rs`). Whatever resolved it, the
        // value must be a clean, offline, dotted version string.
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

    /// Guard against release-metadata drift (#99): the shipped man page and
    /// AppStream metainfo must both carry the current crate version — the workspace
    /// `[workspace.package]` version (`version.workspace = true`), the single source
    /// of truth. Bumping `Cargo.toml` but not these files (exactly how the 0.4.0
    /// metadata went stale) fails here.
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

    /// The libraries winit, softbuffer and rfd open at runtime are invisible to the
    /// tools that derive a package's dependencies, so both packages name them by
    /// hand, and one that is missing means an app that installs and never starts
    /// (#186). Each row is one library: what opens it, its Debian package and its
    /// soname, by which the rpm asks for it because package names differ between the
    /// rpm distributions (#191). The packaging smokes prove that the list has what a
    /// start needs; this keeps the two packages in step without building either, and is
    /// the only check on libdbus-1, which is opened for the first file dialog and not
    /// before.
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

        // Besides the libraries: what cargo-deb derives by itself, and the font
        // configuration, which the app reads as files. Anything else is a leftover, or a
        // name that only some of the distributions know.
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

    /// Every package introduces the app with the same words (#194). `cargo deb` and
    /// `cargo generate-rpm` show the crate's description as the package's summary, which
    /// was once a note about this crate's place in the code.
    #[test]
    fn every_package_describes_the_app_in_the_same_words() {
        let manifest = include_str!("../Cargo.toml");
        let desktop_entry =
            include_str!("../../../packaging/linux/io.github.PierreFouquet.NotepadExtra.desktop");
        let metainfo = include_str!(
            "../../../packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml"
        );
        let installer = include_str!("../wix/main.wxs");
        // The .deb and the .rpm show this one itself.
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
            // That dash is garbled by a wrong encoding.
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

        // "200+ languages" stays true, and the same everywhere.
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

    /// Whoever gets a package also gets the licence, which the GPL asks for (#198). The
    /// portable .exe is one bare file; its About panel links to the text.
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

    /// A new release of a packaging tool can break the build of a package on the day it
    /// comes out (#134), so the scripts install the versions that
    /// `packaging/tool-versions.env` names (#145), and nothing else in the packaging
    /// scripts or the workflows installs one of these tools.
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
                // The commands themselves say `cargo deb`, so a line of code with a tool's
                // name installs it.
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
                    // With an operator such as ^ in front, cargo would choose.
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

    /// The released exe must start on a Windows without the Visual C++
    /// Redistributable (#184). The setting lives in `.cargo/config.toml`, which a
    /// `RUSTFLAGS` variable or a moved file silently disables.
    #[cfg(all(windows, target_env = "msvc"))]
    #[test]
    fn the_windows_exe_carries_its_own_c_runtime() {
        let static_runtime = cfg!(target_feature = "crt-static");
        assert!(
            static_runtime,
            "the C runtime is linked dynamically, so the exe needs VCRUNTIME140.dll"
        );
    }

    /// Guard against supported-OS floor drift (#135). The policy is "vendor
    /// standard support only", so every floor moves on its vendor's dates; each is
    /// declared once, in `packaging/support-floors.toml`, and copied by hand into
    /// the places that enforce or state it: the macOS bundle metadata
    /// (`LSMinimumSystemVersion`), the `.msi` launch condition, the Linux build
    /// runner, the README and the release-notes download table. Those copies
    /// drift exactly the way the 0.4.0 version metadata did (#99), so editing any
    /// one of them without the others fails here.
    ///
    /// The floors file is read with a deliberately tiny flat parser (only
    /// `key = "string"` lines and comments) so this crate needs no TOML
    /// dependency; the parser rejects anything else, which keeps the file flat.
    #[test]
    fn declared_os_floors_match_the_support_floors_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        // Git checks text out with CRLF endings on Windows, and one check below spans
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

        // Every floor carries the date its vendor drops it, a review date (ISO:
        // YYYY-MM-DD, or YYYY-MM where the vendor has announced no day) and a source.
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

        // The lists packaging.yml starts the packages on (#190) hold every supported
        // release, oldest first, so a raised floor has to leave its list as well.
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

        // macOS: the `.app`'s LSMinimumSystemVersion is cargo-bundle's
        // `minimum_system_version`, read from the `[package.metadata.bundle.osx]`
        // table of this crate's manifest (and only from that table).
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

        // Windows: the `.msi` launch condition carries the build number in exactly
        // one place, as a numeric comparison against the WINDOWSBUILD property, and
        // its refusal message names the floor release.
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

        // Linux: the packages are linked on the runner whose glibc is the floor, so
        // the runner and the floor move together: both workflows must build on the
        // floor's Ubuntu release and name its glibc.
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
        // release.yml says which distro floors that glibc covers.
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

        // Docs: the README states every floor, and the download table appended to
        // each release's notes states the three that users pick a file by.
        let macos_major = macos.split('.').next().unwrap_or(macos);
        let macos_named = format!("macOS {macos_major} ({})", floor("macos_min_name"));
        let readme = read("README.md");
        // The README's table of released files says which systems each one covers.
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
        // Its Supported OS table gives each floor, its end and its review date as the file
        // records them; a YYYY-MM date reads "Sep 2027" there.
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
            // What follows a floor there says how it is enforced.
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
        // Whatever the platform, the file resolves (in CI there is always a HOME /
        // APPDATA) to `.../notepad-extra/preferences.json` — a stable, local,
        // per-user location. Fully offline: no network, just a filesystem path.
        let path = config_path().expect("a config path in the test environment");
        assert_eq!(path.file_name().unwrap(), "preferences.json");
        assert_eq!(path.parent().unwrap().file_name().unwrap(), "notepad-extra");
    }

    // ---- External-change watch (#51) ----

    /// Open a titled tab from bytes, exactly as the runtime's `FileRead` arm does,
    /// so the tab carries an on-disk fingerprint baseline the watch compares to.
    fn open_file(shell: &mut Shell, path: &str, content: &str) -> TabId {
        let _ = shell.update(Message::FileRead {
            path: PathBuf::from(path),
            result: Ok(content.as_bytes().to_vec()),
        });
        shell.core.active_doc().id
    }

    /// A fingerprint standing in for the async stat+hash result of a real external
    /// change — deliberately unlike anything [`open_file`] records.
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
        // The async stat+hash lands as `DiskChangeObserved`.
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
        assert!(matches!(
            shell.core.active_doc().disk_status,
            DiskStatus::Modified(_)
        ));
        let _ = shell.view(); // the disk-changed bar builds without panicking
    }

    #[test]
    fn a_deleted_file_marks_the_tab_gone_and_keeps_the_text() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::DiskChangeObserved { id, meta: None });
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::Gone);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "hello",
            "the buffer is kept in memory when the source file is gone"
        );
        let _ = shell.view(); // the "source gone" bar builds
    }

    #[test]
    fn keep_mine_dismisses_the_disk_changed_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
        let _ = shell.update(Message::KeepMyChanges);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn our_own_save_is_not_mistaken_for_an_external_change() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        // The write lands with a fresh fingerprint (as the WriteFile task reports)…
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
        // …then the watch event our own write triggered arrives with that same
        // fingerprint: it must fold to a no-op, not raise a bar.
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
        // Local edits, then the file changes on disk underneath us.
        let _ = shell.update(Message::Edit(paste(" world")));
        assert!(shell.core.active_doc().dirty());
        let _ = shell.update(Message::DiskChangeObserved {
            id,
            meta: Some(changed_meta()),
        });
        // Ctrl+S now warns instead of clobbering the newer disk copy.
        let _ = shell.update(Message::Save);
        assert!(
            shell.confirm_overwrite.is_some(),
            "a stale save arms the overwrite bar rather than writing"
        );
        let _ = shell.view();
        // Cancelling abandons the write, leaving both buffer and disk untouched.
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
        // Regression guard on the untouched save path.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/note.txt", "hello");
        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Save);
        assert!(
            shell.confirm_overwrite.is_none(),
            "a normal save writes straight through"
        );
    }

    #[test]
    fn the_watch_set_tracks_open_titled_tabs() {
        let (mut shell, _) = Shell::new();
        // A fresh untitled tab has nothing to watch — no watcher runs.
        assert!(shell.watched.is_empty());
        open_file(&mut shell, "/tmp/a.txt", "a");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
        // A second file grows the watched set (the subscription key), so iced
        // rebuilds the watcher over both — no watch outlives its tab.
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
        // iced polls `subscription()` after every update (#126): the watch key
        // must be the very same `Arc` while the open files don't change, and a
        // new one — with the new contents — as soon as they do.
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
        // Closing `b.txt` (tab 2, clean, so no prompt) shrinks the set again;
        // `a.txt` stays, edited and open.
        let _ = shell.update(Message::TabClosed(2));
        assert_eq!(shell.core.docs.len(), 2, "the clean tab closed");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
    }
}

/// Headless widget-tree interaction tests (#70) — the "Playwright equivalent" the
/// issue's plan calls for. iced 0.14's [`Simulator`](iced_test::Simulator) builds
/// the real `view` with the tiny-skia software renderer (no window, no GPU), finds
/// widgets by their visible text, synthesises clicks / keystrokes, and returns the
/// [`Message`]s they emit, which each test feeds back through [`Shell::update`] —
/// exercising `view` end-to-end. Selectors match on widget *text*, so these run
/// unchanged on Linux / macOS / Windows in CI (no fonts, no baselines).
///
/// Every test is written to **fail if the widget it names is broken**: a selector
/// that no longer resolves errors the `click`/`find` (the `expect`s below), and a
/// control wired to the wrong message — or to none — produces no state change, so
/// the follow-up assertion fails. This is the same "a test must fail when the
/// feature it names is broken" discipline the rest of the suite follows.
#[cfg(test)]
mod ui_tests {
    use super::*;
    use iced_test::simulator;

    // NB: each test inlines the "drain the produced messages back through
    // `update`" loop rather than calling a `drain(&mut shell, ui)` helper. `ui`
    // borrows `shell` (via `shell.view()`), so passing `&mut shell` *and* the
    // still-borrowing `ui` into one call would alias; `ui.into_messages()`
    // consumes the simulator first, ending that borrow, and only then is `shell`
    // free to be mutated.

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
        // The first `×` in the tree is the first tab's unified close button.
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

        // Rebuild the tree: the find/replace bar's controls are now present.
        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Replace").is_ok(),
            "the find/replace bar should be visible once open"
        );
    }

    /// The find bar's three inputs must carry the exact ids the Ctrl+F / Ctrl+H /
    /// Ctrl+G focus tasks aim at (#128). `Message::OpenFind` focuses by id, so a
    /// renamed or dropped `.id(...)` would silently leave the accelerator opening
    /// a bar with the caret still in the editor — the very bug this fixes, and one
    /// that produces no error anywhere. Resolving each id against the real widget
    /// tree pins both halves of the wiring together.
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

    /// The three fields must be *distinct* targets. A copy-paste slip that gave
    /// two fields the same id would still pass the lookup above (both resolve),
    /// while collapsing Ctrl+H or Ctrl+G onto the wrong box.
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

        // Rebuild the tree: the modal's link buttons are now present.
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
        // Focus the editor with a left click in its area — the toolbar / tabs sit
        // above (~110px) and the status bar below (~740px) in the 1024×768 default,
        // so (400, 400) lands in the editor. Its `mouse_area` wrapper sets no
        // `on_press`, so the left click passes through and focuses the editor.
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
        // #149, through the real key handler: U+2029 passes the editor's
        // control-character filter, so it can be typed. Followed by a
        // right-to-left letter, it used to panic cosmic-text at the next layout.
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
        let _ui = simulator(shell.view()); // lays the typed line out
    }

    // ---- Large-file open guard, through the real widget tree (#102) ----
    // These drive the confirm bar the same way a user would: a real oversized
    // file trips it, then a real click on the rendered button resolves it. They
    // fail if the guard regresses — if the threshold stops arming the bar the
    // `find`/`click` selectors error, and if a button loses its message the
    // follow-up state assertion fails.

    #[test]
    fn large_file_bar_cancel_button_loads_nothing() {
        // A file right at the line gate (50k lines) arms the bar; the buffer is
        // never shaped because the user cancels, so this stays fast while still
        // exercising the real threshold trip and the real Cancel button.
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
        // Both buttons must actually be present in the rendered tree.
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
        // A lone enormous line also trips the guard (on byte length, not line
        // count) and — unlike 50k separate lines — shapes cheaply once loaded,
        // so the real Open-anyway click can drive the whole accept-and-load path
        // without the many seconds a 50k-line debug shape would cost.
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
        // The buttons answer for the front of the queue, so the bar must name
        // that file, with the count of the others behind it (#148).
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
        // Two gated files at once (#148): clicking Cancel on the first must
        // bring the bar back for the second, and its Open anyway must load it.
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

    /// Open a titled tab from bytes, then mark it changed on disk, so `view`
    /// renders the disk-changed bar with real, clickable buttons.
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
        // The bar must actually be present with both choices.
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
    fn disk_changed_bar_reload_button_is_wired() {
        // The clean-buffer bar's Reload issues a reload of the active tab. The
        // actual re-read is async (off-thread), so we assert the button is present
        // and produces the reload message rather than the reloaded content.
        let (shell, _) = shell_with_disk_change();
        let mut ui = simulator(shell.view());
        ui.click("Reload").expect("the Reload button");
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Message::ReloadChangedFile)),
            "Reload emits ReloadChangedFile, got {messages:?}"
        );
    }

    #[test]
    fn overwrite_bar_cancel_button_abandons_the_write() {
        let (mut shell, _) = Shell::new();
        let id = shell.core.active_doc().id;
        // Arm the overwrite bar directly (as `Effect::ConfirmOverwrite` would).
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
        // #169: the controls bar wrapped on hard-coded width estimates, and the
        // Language unit's (240 px) was far below its laid-out width (≈406 px in
        // the bundled font, as the picker sizes to its longest language name).
        // On windows 542–626 px and 858–1038 px wide, a row the estimates
        // thought fit did not, and its last unit was squeezed: 391 of the
        // Language unit's 406 px at the default 1024 px. At every width the
        // widest unit fits in, each unit must keep the width it has on a wide
        // window and end inside the bar's padding.
        use iced::{Rectangle, Size};
        use iced_test::{Simulator, selector};

        const BAR_PADDING_X: f32 = 8.0;
        // Load the bundled family, which the default preferences pick for the
        // UI. The fonts load into iced's process-wide font system, so loading
        // them for the first Simulator is enough, and the widths do not depend
        // on the fonts the machine happens to have.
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
        // A 4 px step: the narrowest band the estimates squeezed a unit on,
        // 612–626 px (the UI-font unit), is 15 px wide.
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
