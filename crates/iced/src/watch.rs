//! Filesystem-watch plumbing for the external-change feature (#51).
//!
//! The pure reload/conflict *decision* logic lives in [`notepad_core`]; this
//! module is the edge that turns real `notify` filesystem events into the shell's
//! [`crate::Message::DiskEvent`]s. It bridges `notify`'s callback thread to an
//! async stream and coalesces bursts — an editor's temp-file + rename save (and
//! our own [`notepad_core::io`] atomic write) fires several events in a rush —
//! into one debounced batch per file, so a save never triggers a reload storm.
//!
//! Nothing here decides anything: it only reports *which* watched files changed.
//! The core compares fingerprints and owns the reload/conflict state machine.

use notepad_core::DiskMeta;
use notify::{
    Config, ErrorKind, Event, EventKind, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

/// How long the filesystem must go quiet before a change batch is emitted. An
/// atomic save (write temp, then rename over the target) fires a burst of
/// create/modify/rename/remove events; coalescing them within this window turns
/// the burst into a single "it changed" rather than a reload flurry.
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(300);

/// How often [`PollWatcher`] rescans a directory the native watcher refused, or
/// every watched directory when the native watcher could not start (see
/// [`Watchers`]). An external edit there surfaces within about this long plus
/// [`WATCH_DEBOUNCE`]; each scan lists the directory and stats its entries, on the
/// poller's own thread.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// The live watchers behind one watched set. Holding it keeps the watch running;
/// dropping it stops every watcher in it.
///
/// The platform's native watcher takes every directory it can. A directory it
/// refuses because a watch limit is reached (`ErrorKind::MaxFilesWatch`) is polled
/// instead (#171), so it still reports changes, a little later. notify 9 caps the
/// FSEvents stream roots of a whole macOS process at a twelfth of the soft
/// `RLIMIT_NOFILE`: 21 roots under the usual soft limit of 256, each watched
/// directory being one root. The cap counts every live watcher, and when the
/// watched set changes, iced may start the new subscription before it drops the
/// old one, so the old watcher's roots can count against the new one's. On Linux,
/// inotify's per-user watch limit (`max_user_watches`) reports the same error kind.
///
/// A refused directory stays polled for as long as this `Watchers` lives: nothing
/// retries it natively once the old watcher frees its roots, as that would need a
/// timer. So after a change of the watched set near the cap, some directories
/// report changes up to [`POLL_INTERVAL`] later than the rest until the set
/// changes again, but none goes unwatched.
///
/// When the native watcher cannot be created at all, the poller takes every
/// directory (#175). On Linux this happens once the user's inotify instances
/// reach `fs.inotify.max_user_instances` (128 by default, a limit shared with
/// every program the user runs): notify's inotify backend opens its instance
/// (`inotify_init1`) when it is created, and that fails with EMFILE. Every
/// change of the watched set builds a new `Watchers`, which tries the native
/// watcher again.
pub struct Watchers<W = RecommendedWatcher> {
    _native: Option<W>,
    _poll: Option<PollWatcher>,
}

/// Fingerprint bytes already in hand (just read, or about to be written) together
/// with `path`'s mtime and length, forming the [`DiskMeta`] baseline the core
/// compares against. The `hash` is the authority on content; mtime/len are the
/// shell's cheap gate before it bothers to re-hash on a watch event.
pub fn fingerprint(path: &Path, bytes: &[u8]) -> DiskMeta {
    DiskMeta {
        modified: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
        len: bytes.len() as u64,
        hash: hash_bytes(bytes),
    }
}

/// A stable hash of `bytes` (std `DefaultHasher`). Not cryptographic — it only
/// distinguishes "same content" from "changed content", so a collision could at
/// worst miss a change, never corrupt data.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Given the directories an event burst touched, return the watched files that
/// live in them — our *own* stored paths, so the shell always matches and re-stats
/// them. Matching by directory (not by exact event path) is what makes the watch
/// robust: an atomic rename writes a temp file, and a symlinked open file (e.g.
/// `CLAUDE.md -> AGENTS.md`) is written under its *target's* name — both land in
/// the watched directory under a name that isn't the one we opened, yet both must
/// still trigger a re-check of the file we hold open.
fn files_in_touched_dirs(
    dirs_hit: &HashSet<PathBuf>,
    by_dir: &HashMap<PathBuf, Vec<PathBuf>>,
) -> Vec<PathBuf> {
    dirs_hit
        .iter()
        .flat_map(|d| by_dir.get(d).into_iter().flatten().cloned())
        .collect()
}

/// A path's parent directory in canonical form (symlinks resolved), falling back
/// to the plain parent when it can't be canonicalized (e.g. it no longer exists).
///
/// Canonicalising keeps both sides of the match in one form. Each directory is
/// keyed and watched under its canonical path, so files opened through different
/// spellings of it (a symlinked directory, `..`, macOS's `/var` for
/// `/private/var`) share one watch. An event path's parent, canonicalised the same
/// way, finds that key whichever form the watcher reports it in.
fn canonical_parent(p: &Path) -> Option<PathBuf> {
    p.parent().map(|parent| {
        parent
            .canonicalize()
            .unwrap_or_else(|_| parent.to_path_buf())
    })
}

/// Record which *watched* directories an event burst touched (an event path whose
/// canonical parent is a directory we watch), so [`files_in_touched_dirs`] can map
/// them back to the open files to re-check.
fn note_touched_dirs(
    dirs_hit: &mut HashSet<PathBuf>,
    paths: Vec<PathBuf>,
    by_dir: &HashMap<PathBuf, Vec<PathBuf>>,
) {
    for p in paths {
        if let Some(dir) = canonical_parent(&p)
            && by_dir.contains_key(&dir)
        {
            dirs_hit.insert(dir);
        }
    }
}

/// notify's event handler: forward each event's paths to the debounce thread.
fn forward_to(raw_tx: Sender<Vec<PathBuf>>) -> impl FnMut(notify::Result<Event>) + Send + 'static {
    move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            // Ignore access-only events (open / read / close-without-write): the
            // shell reads a file to fingerprint it, which would otherwise re-arm
            // the watch in an endless feedback loop.
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            // Sending fails only once the debounce thread has exited (its receiver
            // dropped), which is exactly when we no longer care — ignore the error.
            let _ = raw_tx.send(event.paths);
        }
    }
}

/// Watch each of `dirs` with `watcher`, non-recursively, and return the ones it
/// refused because a watch limit is reached, for [`poll_dirs`] to take over. Any
/// other failure stays best-effort: a directory that cannot be watched at all (it
/// vanished, no permission) simply reports no changes for the files under it.
fn watch_dirs<'a, W: Watcher>(
    watcher: &mut W,
    dirs: impl IntoIterator<Item = &'a PathBuf>,
) -> Vec<PathBuf> {
    dirs.into_iter()
        .filter(|dir| {
            matches!(
                watcher.watch(dir, RecursiveMode::NonRecursive),
                Err(err) if matches!(err.kind, ErrorKind::MaxFilesWatch)
            )
        })
        .cloned()
        .collect()
}

/// A [`PollWatcher`] over `dirs`, rescanning every [`POLL_INTERVAL`]: `None` when
/// there are none, or when it cannot start (those directories then report no
/// changes).
fn poll_dirs(dirs: &[PathBuf], raw_tx: Sender<Vec<PathBuf>>) -> Option<PollWatcher> {
    if dirs.is_empty() {
        return None;
    }
    let config = Config::default().with_poll_interval(POLL_INTERVAL);
    let mut poll = PollWatcher::new(forward_to(raw_tx), config).ok()?;
    for dir in dirs {
        let _ = poll.watch(dir, RecursiveMode::NonRecursive);
    }
    Some(poll)
}

/// Start watching `files`. Returns a receiver of debounced change batches (each a
/// non-empty set of the *open* files whose directory saw activity) and the live
/// [`Watchers`], which the caller **must keep alive** for as long as it wants
/// events; dropping them stops the watch and lets the debounce thread exit. `None`
/// only if no watcher could start: neither the native one nor the poller that
/// stands in for it (#175).
///
/// Each file's **parent directory** is watched (non-recursive), not the file node,
/// and events are mapped back to open files by directory (see
/// [`files_in_touched_dirs`]) — so atomic rename-replaces, deletes, and writes to
/// a symlink's target are all caught, and the shell then re-stats the file it
/// actually holds open. Access-only events (open/read/close-without-write) are
/// ignored so the shell's own fingerprint reads don't feed back as fresh changes.
pub fn spawn_watch(
    files: Vec<PathBuf>,
) -> Option<(
    iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
    Watchers,
)> {
    spawn_watch_with::<RecommendedWatcher>(files)
}

/// [`spawn_watch`] with the native watcher as a parameter, so a test can stand in
/// one that is already at its watch limit, or one that cannot start.
fn spawn_watch_with<W: Watcher>(
    files: Vec<PathBuf>,
) -> Option<(
    iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
    Watchers<W>,
)> {
    // Group the watched files by the (canonical) directory we'll watch for each.
    // Keying by the canonical directory — and watching it — keeps the watch and
    // the event paths in the same path form on every backend (see
    // [`canonical_parent`]); the stored values stay the *original* opened paths,
    // which is what the shell holds tabs and baselines for.
    let mut by_dir: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for f in &files {
        if let Some(dir) = canonical_parent(f) {
            by_dir.entry(dir).or_default().push(f.clone());
        }
    }

    // The watchers' callback threads → a std channel of raw event paths.
    let (raw_tx, raw_rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    // The poller takes the directories the native watcher refuses at a watch
    // limit (#171), and every directory when the native watcher cannot start at
    // all (#175).
    let mut native = W::new(forward_to(raw_tx.clone()), Config::default()).ok();
    let to_poll = match native.as_mut() {
        Some(native) => watch_dirs(native, by_dir.keys()),
        None => by_dir.keys().cloned().collect(),
    };
    let poll = poll_dirs(&to_poll, raw_tx);
    if native.is_none() && poll.is_none() {
        return None;
    }

    // Debounce thread: coalesce a burst into one batch after a quiet window, then
    // emit the open files whose directory saw activity. It exits when either
    // channel closes — the watchers are dropped (raw side disconnects) or the
    // subscription is torn down (the batch receiver is dropped).
    let (batch_tx, batch_rx) = iced::futures::channel::mpsc::unbounded::<Vec<PathBuf>>();
    std::thread::spawn(move || {
        while let Ok(first) = raw_rx.recv() {
            let mut dirs_hit = HashSet::new();
            note_touched_dirs(&mut dirs_hit, first, &by_dir);
            // Keep draining until the filesystem goes quiet for a full window (a
            // `Timeout`) or the watcher goes away (`Disconnected`); either ends the
            // `while let`.
            while let Ok(more) = raw_rx.recv_timeout(WATCH_DEBOUNCE) {
                note_touched_dirs(&mut dirs_hit, more, &by_dir);
            }
            let hits = files_in_touched_dirs(&dirs_hit, &by_dir);
            if !hits.is_empty() && batch_tx.unbounded_send(hits).is_err() {
                break; // the subscription was torn down; stop.
            }
        }
    });

    Some((
        batch_rx,
        Watchers {
            _native: native,
            _poll: poll,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An event on *any* file in a watched directory — including a sibling that we
    /// did not open, such as a symlink's target (`CLAUDE.md -> AGENTS.md`) or an
    /// atomic-save temp file — maps back to the open file(s) in that directory.
    #[test]
    fn a_sibling_change_maps_back_to_the_open_file_in_that_dir() {
        let mut by_dir: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        by_dir.insert(PathBuf::from("/t"), vec![PathBuf::from("/t/CLAUDE.md")]);
        by_dir.insert(
            PathBuf::from("/other"),
            vec![PathBuf::from("/other/note.txt")],
        );

        let mut dirs_hit = HashSet::new();
        // The real write lands on the symlink target `AGENTS.md`, a sibling we
        // never opened — but it shares the watched directory.
        note_touched_dirs(&mut dirs_hit, vec![PathBuf::from("/t/AGENTS.md")], &by_dir);
        // An event in a directory we don't watch is ignored.
        note_touched_dirs(
            &mut dirs_hit,
            vec![PathBuf::from("/elsewhere/x.txt")],
            &by_dir,
        );

        assert_eq!(dirs_hit, [PathBuf::from("/t")].into_iter().collect());
        // We re-check the file we actually opened, not the sibling event path.
        assert_eq!(
            files_in_touched_dirs(&dirs_hit, &by_dir),
            vec![PathBuf::from("/t/CLAUDE.md")]
        );
    }

    #[test]
    fn fingerprint_same_bytes_same_hash_and_len() {
        // Same content hashes identically (the touch-vs-edit distinction); the
        // path need not exist — `modified` just falls back to `None`.
        let a = fingerprint(Path::new("/does/not/exist"), b"hello");
        let b = fingerprint(Path::new("/nor/this"), b"hello");
        assert_eq!(a.hash, b.hash);
        assert_eq!(a.len, 5);
        assert_ne!(a.hash, fingerprint(Path::new("/x"), b"hello!").hash);
    }

    /// End-to-end over the real filesystem: a modification to a watched file must
    /// surface as a debounced batch naming that file. Exercises the actual
    /// `notify` backend, the parent-directory watch, the debounce thread and the
    /// watched-set filter together.
    #[test]
    fn spawn_watch_reports_a_real_modification() {
        use std::io::Write;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("watched.txt");
        std::fs::write(&path, b"initial").expect("seed the file");

        // Start watching *after* seeding, so only the modification below is seen.
        let (mut rx, _watcher) = spawn_watch(vec![path.clone()]).expect("a watcher");

        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b" more"))
            .expect("append to the watched file");

        // Poll for a batch mentioning our file. Generous deadline: a real inotify
        // event plus the 300ms debounce window, kept robust on slow CI.
        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut seen = false;
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(paths) if paths.contains(&path) => {
                    seen = true;
                    break;
                }
                Ok(_) => {} // some other batch; keep waiting
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryRecvError::Closed) => break,
            }
        }
        assert!(
            seen,
            "a real modification to a watched file should surface as a batch"
        );
    }

    /// The exact regression that shipped broken first: the open file is a symlink
    /// (`link.md -> real.md`) and the editor writes the *target*. Watching by
    /// directory and re-emitting the opened path must still surface it — matching
    /// the event's own path (`real.md`) against the opened path (`link.md`) would
    /// miss it, which is why the bar never appeared.
    #[cfg(unix)]
    #[test]
    fn a_write_through_a_symlink_target_still_surfaces_the_open_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let real = dir.path().join("real.md");
        let link = dir.path().join("link.md");
        std::fs::write(&real, b"initial").expect("seed the real file");
        std::os::unix::fs::symlink(&real, &link).expect("symlink link.md -> real.md");

        // We open the *symlink*, as the user opened `CLAUDE.md -> AGENTS.md`.
        let (mut rx, _watcher) = spawn_watch(vec![link.clone()]).expect("a watcher");

        // The editor writes the target `real.md` — a sibling we never named.
        std::fs::write(&real, b"initial + external edit").expect("write the target");

        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut seen = false;
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                // The batch names the file we *opened* (the symlink), not the event
                // path — that is what the shell holds a tab and a baseline for.
                Ok(paths) if paths.contains(&link) => {
                    seen = true;
                    break;
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryRecvError::Closed) => break,
            }
        }
        assert!(
            seen,
            "editing a symlink's target must surface the opened symlink path"
        );
    }

    /// Dropping the watcher stops the watch: after it is gone, a later change
    /// produces no further batches and the channel winds down.
    #[test]
    fn dropping_the_watcher_stops_events() {
        use std::io::Write;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("watched.txt");
        std::fs::write(&path, b"initial").expect("seed the file");

        let (mut rx, watcher) = spawn_watch(vec![path.clone()]).expect("a watcher");
        drop(watcher); // stop watching

        // Give the teardown a moment, then change the file.
        std::thread::sleep(Duration::from_millis(100));
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b" more"))
            .expect("append after dropping the watcher");

        // No batch naming the file should arrive; the channel closes once the
        // debounce thread notices the raw side is gone.
        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(paths) => assert!(
                    !paths.contains(&path),
                    "no events should arrive after the watcher is dropped"
                ),
                Err(TryRecvError::Closed) => break, // clean shutdown we expect
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    /// A native watcher whose watch budget is already spent: it refuses every
    /// directory with `MaxFilesWatch`, as FSEvents does once a process's stream
    /// roots reach a twelfth of its soft `RLIMIT_NOFILE` (#171).
    struct AtLimit;

    impl Watcher for AtLimit {
        fn new<F: notify::EventHandler>(_: F, _: Config) -> notify::Result<Self> {
            Ok(Self)
        }
        fn watch(&mut self, _: &Path, _: RecursiveMode) -> notify::Result<()> {
            Err(notify::Error::new(ErrorKind::MaxFilesWatch))
        }
        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            Ok(())
        }
        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// A native watcher that cannot start at all, as notify's inotify backend
    /// cannot once the user's inotify instances reach
    /// `fs.inotify.max_user_instances`: its `inotify_init1` fails with EMFILE (#175).
    struct Unstartable;

    impl Watcher for Unstartable {
        fn new<F: notify::EventHandler>(_: F, _: Config) -> notify::Result<Self> {
            Err(notify::Error::io(std::io::Error::other(
                "too many inotify instances",
            )))
        }
        fn watch(&mut self, _: &Path, _: RecursiveMode) -> notify::Result<()> {
            unreachable!("a watcher that never started is never asked to watch")
        }
        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            unreachable!("a watcher that never started is never asked to unwatch")
        }
        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// A native watcher with room for `ROOM` directories, refusing the rest with
    /// `MaxFilesWatch`. A directory named `gone` fails the way a vanished one does.
    struct Budget<const ROOM: usize> {
        watched: Vec<PathBuf>,
    }

    impl<const ROOM: usize> Watcher for Budget<ROOM> {
        fn new<F: notify::EventHandler>(_: F, _: Config) -> notify::Result<Self> {
            Ok(Self {
                watched: Vec::new(),
            })
        }
        fn watch(&mut self, path: &Path, _: RecursiveMode) -> notify::Result<()> {
            if path.ends_with("gone") {
                return Err(notify::Error::path_not_found());
            }
            if self.watched.len() == ROOM {
                return Err(notify::Error::new(ErrorKind::MaxFilesWatch));
            }
            self.watched.push(path.to_path_buf());
            Ok(())
        }
        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            Ok(())
        }
        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// Whether a batch naming `path` arrives on `rx` within `wait`.
    fn batch_names(
        rx: &mut iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
        path: &Path,
        wait: Duration,
    ) -> bool {
        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + wait;
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(paths) if paths.iter().any(|p| p == path) => return true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryRecvError::Closed) => return false,
            }
        }
        false
    }

    /// The native watcher keeps every directory it accepts, and only the ones it
    /// refuses at its watch limit go to the poller (#171). A directory that fails
    /// for another reason stays unwatched: polling a vanished directory would
    /// fail too.
    #[test]
    fn only_directories_refused_at_a_watch_limit_go_to_the_poller() {
        let dirs: Vec<PathBuf> = ["/a", "/gone", "/b", "/c", "/d"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let mut native = Budget::<2> {
            watched: Vec::new(),
        };
        let refused = watch_dirs(&mut native, &dirs);
        assert_eq!(native.watched, [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert_eq!(refused, [PathBuf::from("/c"), PathBuf::from("/d")]);
    }

    /// A seeded `watched.txt` in each of `dirs`, and those directories in the
    /// canonical form `spawn_watch` watches them under, sorted.
    fn seed_files(dirs: &[tempfile::TempDir]) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let files: Vec<PathBuf> = dirs
            .iter()
            .map(|dir| {
                let path = dir.path().join("watched.txt");
                std::fs::write(&path, b"initial").expect("seed the file");
                path
            })
            .collect();
        let mut canonical: Vec<PathBuf> = files
            .iter()
            .map(|f| canonical_parent(f).expect("a parent"))
            .collect();
        canonical.sort();
        (files, canonical)
    }

    /// The directories `poll` rescans, sorted.
    fn polled_dirs(poll: &PollWatcher) -> Vec<PathBuf> {
        let mut polled: Vec<PathBuf> = poll
            .watched_paths()
            .expect("the poller lists its paths")
            .into_iter()
            .map(|watched| watched.path)
            .collect();
        polled.sort();
        polled
    }

    /// `spawn_watch` hands the poller exactly the directories the native watcher
    /// refused, and starts no poller when it refused none (#171): polling every
    /// watched directory, or always, would rescan directories the native watcher
    /// already covers.
    #[test]
    fn the_poller_watches_only_the_directories_the_native_watcher_refused() {
        let dirs = [
            tempfile::tempdir().expect("tempdir"),
            tempfile::tempdir().expect("tempdir"),
        ];
        let (files, canonical) = seed_files(&dirs);

        // Room for one of the two directories: the other is refused and polled.
        let (_rx, watchers) = spawn_watch_with::<Budget<1>>(files.clone()).expect("the watchers");
        let native = &watchers
            ._native
            .as_ref()
            .expect("the native watcher started")
            .watched;
        let polled = polled_dirs(
            watchers
                ._poll
                .as_ref()
                .expect("a poller for the refused directory"),
        );
        assert_eq!(native.len(), 1, "the native watcher keeps one directory");
        assert_eq!(polled.len(), 1, "the poller takes only the refused one");
        let mut both = [native[0].clone(), polled[0].clone()];
        both.sort();
        assert_eq!(
            both.as_slice(),
            canonical.as_slice(),
            "together they cover both directories"
        );

        // Room for both: nothing is refused, so no poller runs.
        let (_rx, watchers) = spawn_watch_with::<Budget<2>>(files).expect("the watchers");
        let mut native = watchers
            ._native
            .as_ref()
            .expect("the native watcher started")
            .watched
            .clone();
        native.sort();
        assert_eq!(
            native, canonical,
            "the native watcher keeps both directories"
        );
        assert!(
            watchers._poll.is_none(),
            "no poller starts when the native watcher takes every directory"
        );
    }

    /// When the native watcher cannot start at all, the poller takes every
    /// watched directory (#175), instead of `spawn_watch` giving up and leaving
    /// every open file unwatched.
    #[test]
    fn every_directory_is_polled_when_the_native_watcher_cannot_start() {
        let dirs = [
            tempfile::tempdir().expect("tempdir"),
            tempfile::tempdir().expect("tempdir"),
        ];
        let (files, canonical) = seed_files(&dirs);

        let (_rx, watchers) =
            spawn_watch_with::<Unstartable>(files).expect("the poll fallback starts");
        assert!(watchers._native.is_none(), "no native watcher started");
        assert_eq!(
            polled_dirs(watchers._poll.as_ref().expect("a poller")),
            canonical,
            "the poller takes every watched directory"
        );
    }

    /// Whether an append to a file watched with `W` as the native watcher
    /// surfaces as a batch naming it, over the real filesystem.
    fn a_change_surfaces_with<W: Watcher>() -> bool {
        use std::io::Write;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("watched.txt");
        std::fs::write(&path, b"initial").expect("seed the file");

        let (mut rx, _watchers) = spawn_watch_with::<W>(vec![path.clone()]).expect("the watchers");

        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b" more"))
            .expect("append to the watched file");

        // One poll interval plus the debounce window, with room for a slow runner.
        batch_names(&mut rx, &path, POLL_INTERVAL * 5)
    }

    /// The #171 regression, over the real filesystem: a directory the native
    /// watcher refuses at its watch limit still reports a change to a file in it,
    /// through the poll fallback. Without the fallback it reported nothing.
    #[test]
    fn a_directory_refused_at_the_native_watch_limit_is_polled_instead() {
        assert!(
            a_change_surfaces_with::<AtLimit>(),
            "a change in a directory refused at the watch limit should surface by polling"
        );
    }

    /// The #175 regression, over the real filesystem: when the native watcher
    /// cannot start at all, a change to a watched file still surfaces, through
    /// the poll fallback. Before, `spawn_watch` gave up and nothing was watched.
    #[test]
    fn a_change_surfaces_by_polling_when_the_native_watcher_cannot_start() {
        assert!(
            a_change_surfaces_with::<Unstartable>(),
            "a change should surface by polling when the native watcher cannot start"
        );
    }

    /// Whether the batch channel closes once the watchers built with `W` as the
    /// native watcher are dropped.
    fn dropping_the_watchers_closes_the_channel<W: Watcher>() -> bool {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("watched.txt");
        std::fs::write(&path, b"initial").expect("seed the file");

        let (mut rx, watchers) = spawn_watch_with::<W>(vec![path.clone()]).expect("the watchers");
        drop(watchers);

        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + POLL_INTERVAL * 5;
        loop {
            match rx.try_recv() {
                Err(TryRecvError::Closed) => break true,
                _ if std::time::Instant::now() >= deadline => break false,
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    /// Dropping the watchers stops the poll fallback too, whether it covers the
    /// directories refused at a watch limit (#171) or every directory because the
    /// native watcher could not start (#175): the debounce thread sees every
    /// sender gone and closes the batch channel.
    #[test]
    fn dropping_the_watchers_stops_the_poll_fallback() {
        assert!(
            dropping_the_watchers_closes_the_channel::<AtLimit>(),
            "the batch channel should close once the watchers are dropped"
        );
        assert!(
            dropping_the_watchers_closes_the_channel::<Unstartable>(),
            "the batch channel should close once the poll-only watchers are dropped"
        );
    }
}
