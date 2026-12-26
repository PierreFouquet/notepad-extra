//! Notices when another program changes a file that is open here (#51).
//!
//! [`spawn_watch`] tells the shell which open files may have changed, [`look_at`] looks at
//! their time and size, and [`fingerprint`] says how to recognise their content. What then
//! happens is decided in [`notepad_core`].
//!
//! One save sets off several events, because many programs write a temporary file first
//! and then rename it. They are collected, so that the shell checks a file only once.

use notepad_core::DiskMeta;
use notify::{
    Config, ErrorKind, Event, EventKind, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime};

/// How long all watched folders must be quiet before a change is reported. One save sets
/// off several events, and this makes one report of them (ADR-0045).
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(300);

/// The longest we wait for that quiet, more or less. If something keeps writing in a
/// watched folder, what has changed by then is reported all the same (ADR-0045).
pub const WATCH_DEBOUNCE_MAX: Duration = Duration::from_secs(2);

/// How often we look for changes in the folders that the system's watcher does not cover
/// (see [`Watchers`]). A change there is reported up to about this much later than
/// elsewhere. Each round lists these folders and reads the metadata of every entry, on a
/// separate thread.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Keeps the open files watched for as long as it lives. Dropping it ends the watch.
///
/// The system's own watcher takes every folder it can. A folder it refuses because of a
/// limit (`ErrorKind::MaxFilesWatch`) is polled instead, for as long as this lives
/// (#171), and its changes are reported up to [`POLL_INTERVAL`] later. If the system's
/// watcher cannot start, all folders are polled (#175). When the set of open files
/// changes, a new `Watchers` is made, which tries the system's watcher again. Why:
/// ADR-0046.
pub struct Watchers<W = RecommendedWatcher> {
    _native: Option<W>,
    _poll: Option<PollWatcher>,
}

/// The time and the size of a file, or why the app cannot look at it. The time is `None`
/// if the system gives none.
pub type Look = Result<(Option<SystemTime>, u64), std::io::ErrorKind>;

/// Look at the files at `paths`. A pipe is left out, because it cannot be read a second
/// time. A folder is not, because then the file itself is gone.
///
/// On a drive that no longer answers this can take a minute, so it must run neither on the
/// window's thread nor on one of iced's own (#424).
pub fn look_at(paths: Vec<PathBuf>) -> HashMap<PathBuf, Look> {
    let look = |path: PathBuf| match std::fs::metadata(&path) {
        Ok(md) if !md.is_file() && !md.is_dir() => None,
        Ok(md) => Some((path, Ok((md.modified().ok(), md.len())))),
        Err(e) => Some((path, Err(e.kind()))),
    };
    paths.into_iter().filter_map(look).collect()
}

/// What identifies a version of the file at `path`: a hash and the length of its `bytes`,
/// which the caller has at hand, and the file's time on the disk. The core compares these
/// (ADR-0044). Without a file at `path`, there is no time.
pub fn fingerprint(path: &Path, bytes: &[u8]) -> DiskMeta {
    DiskMeta {
        modified: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
        len: bytes.len() as u64,
        hash: hash_bytes(bytes),
    }
}

/// A hash of `bytes`, to see whether the content of a file has changed. It is not meant
/// for security. If two contents had the same hash, a change would go unnoticed, but no
/// file would be damaged.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// The open files in the folders `dirs_hit`, each once, by the paths under which they were
/// opened. The paths in the events do not help here. They can be those of a temporary file
/// or of a link's target (ADR-0045).
fn files_in_touched_dirs(
    dirs_hit: &HashSet<PathBuf>,
    by_dir: &HashMap<PathBuf, Vec<PathBuf>>,
) -> Vec<PathBuf> {
    let files: HashSet<&PathBuf> = dirs_hit
        .iter()
        .filter_map(|d| by_dir.get(d))
        .flatten()
        .collect();
    files.into_iter().cloned().collect()
}

/// The folder of `p` with all links resolved, or as it is written if that fails, for
/// example because it no longer exists.
///
/// One folder can be written in different ways: through a link, with `..`, or on macOS as
/// `/var` and `/private/var`. Both the open files and the events go through this
/// function, so the same folder always has the same name.
fn canonical_parent(p: &Path) -> Option<PathBuf> {
    p.parent().map(|parent| {
        parent
            .canonicalize()
            .unwrap_or_else(|_| parent.to_path_buf())
    })
}

/// Add the watched folders that hold one of `paths` to `dirs_hit`.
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

/// The function that notify calls for every event. It sends on the paths of the event.
fn forward_to(raw_tx: Sender<Vec<PathBuf>>) -> impl FnMut(notify::Result<Event>) + Send + 'static {
    move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            // Opening and reading a file must not count. The shell reads a file to
            // check it, so each check would lead to the next one, without end.
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            // This fails only when nobody is waiting for events any more.
            let _ = raw_tx.send(event.paths);
        }
    }
}

/// Watch `dirs` with `watcher`, without their subfolders, and return those it refused
/// because of a limit, for [`poll_dirs`]. A folder that cannot be watched for another
/// reason, because it is gone or not readable, is left out. Changes in it are not
/// noticed.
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

/// A [`PollWatcher`] that looks through `dirs` every [`POLL_INTERVAL`]. `None` if there
/// are none or if it cannot start. In that case changes in them are not noticed.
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

/// Watch `files` for changes by other programs.
///
/// The receiver gets lists of files that **may** have changed, by the paths given here.
/// A list holds every file of a folder in which something happened, so the caller has to
/// check them itself (ADR-0045). Files that were only read do not appear. A link also
/// counts as a file of the folder it led to when the watch started.
///
/// The caller must keep the [`Watchers`] for as long as it wants to hear of changes. The
/// result is `None` only if neither the system's watcher nor polling could start (#175).
pub fn spawn_watch(
    files: Vec<PathBuf>,
) -> Option<(
    iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
    Watchers,
)> {
    spawn_watch_with::<RecommendedWatcher>(files)
}

/// [`spawn_watch`] with the system's watcher as a parameter, so that a test can use one
/// that is at its limit or cannot start.
fn spawn_watch_with<W: Watcher>(
    files: Vec<PathBuf>,
) -> Option<(
    iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
    Watchers<W>,
)> {
    // The open files by folder. The folders have their links resolved, so that events can
    // be compared with them (see [`canonical_parent`]). The files keep the paths under
    // which they were opened, because the shell knows them by those.
    let mut by_dir: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for f in &files {
        let own_dir = canonical_parent(f);
        // If `f` is a link, other programs write the file behind it. That can be in
        // another folder, which is then watched as well (#277).
        let target_dir = f
            .canonicalize()
            .ok()
            .and_then(|target| target.parent().map(Path::to_path_buf))
            .filter(|target_dir| own_dir.as_ref() != Some(target_dir));
        for dir in own_dir.into_iter().chain(target_dir) {
            by_dir.entry(dir).or_default().push(f.clone());
        }
    }

    // Both watchers send the paths of their events through this.
    let (raw_tx, raw_rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    // Poll what the system's watcher refuses because of a limit (#171), or everything if
    // it cannot start (#175).
    let mut native = W::new(forward_to(raw_tx.clone()), Config::default()).ok();
    let to_poll = match native.as_mut() {
        Some(native) => watch_dirs(native, by_dir.keys()),
        None => by_dir.keys().cloned().collect(),
    };
    let poll = poll_dirs(&to_poll, raw_tx);
    if native.is_none() && poll.is_none() {
        return None;
    }

    // This thread collects the events until it is quiet, or until it has waited long
    // enough, and then sends the files they may concern. It ends when the `Watchers` or
    // the receiver are dropped.
    let (batch_tx, batch_rx) = iced::futures::channel::mpsc::unbounded::<Vec<PathBuf>>();
    std::thread::spawn(move || {
        while let Ok(first) = raw_rx.recv() {
            let started = Instant::now();
            let mut dirs_hit = HashSet::new();
            note_touched_dirs(&mut dirs_hit, first, &by_dir);
            // This stops when nothing happens for `WATCH_DEBOUNCE`, when it has gone on
            // for `WATCH_DEBOUNCE_MAX`, or when the watchers are gone.
            while started.elapsed() < WATCH_DEBOUNCE_MAX
                && let Ok(more) = raw_rx.recv_timeout(WATCH_DEBOUNCE)
            {
                note_touched_dirs(&mut dirs_hit, more, &by_dir);
            }
            let hits = files_in_touched_dirs(&dirs_hit, &by_dir);
            if !hits.is_empty() && batch_tx.unbounded_send(hits).is_err() {
                break; // The receiver was dropped.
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

    /// An event for any file in a folder leads to the open files in it. That can be a file
    /// that is not open itself, such as the target of a link or a temporary file.
    #[test]
    fn a_sibling_change_maps_back_to_the_open_file_in_that_dir() {
        let mut by_dir: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        by_dir.insert(PathBuf::from("/t"), vec![PathBuf::from("/t/CLAUDE.md")]);
        by_dir.insert(
            PathBuf::from("/other"),
            vec![PathBuf::from("/other/note.txt")],
        );

        let mut dirs_hit = HashSet::new();
        // `CLAUDE.md` is a link to `AGENTS.md`, so a write to it is reported like this.
        note_touched_dirs(&mut dirs_hit, vec![PathBuf::from("/t/AGENTS.md")], &by_dir);
        // An event in a folder that is not watched does not count.
        note_touched_dirs(
            &mut dirs_hit,
            vec![PathBuf::from("/elsewhere/x.txt")],
            &by_dir,
        );

        assert_eq!(dirs_hit, [PathBuf::from("/t")].into_iter().collect());
        // The result is the file that is open, not the one in the event.
        assert_eq!(
            files_in_touched_dirs(&dirs_hit, &by_dir),
            vec![PathBuf::from("/t/CLAUDE.md")]
        );
    }

    #[test]
    fn fingerprint_same_bytes_same_hash_and_len() {
        // The same content always has the same hash, so a file that was only touched is
        // not taken for a changed one. The files need not exist.
        let a = fingerprint(Path::new("/does/not/exist"), b"hello");
        let b = fingerprint(Path::new("/nor/this"), b"hello");
        assert_eq!(a.hash, b.hash);
        assert_eq!(a.len, 5);
        // Other content of the same length has another one.
        assert_ne!(a.hash, fingerprint(Path::new("/x"), b"jello").hash);
    }

    /// A folder with the files that `write` puts into it, and its parent, which deletes
    /// both when it is dropped.
    ///
    /// On macOS a new watch may still tell of writes from just before it began (#324).
    /// The folder had another name when `write` ran, and such a report has that name. So
    /// a report from this folder is about something that the test did later.
    ///
    /// macOS can also merge two writes to a file into one report, which then has the old name
    /// (#512). It does not if another file is written in between, so this writes one.
    fn folder_written_before(write: impl FnOnce(&Path)) -> (tempfile::TempDir, PathBuf) {
        let parent = tempfile::tempdir().expect("tempdir");
        let (old, new) = (parent.path().join("old"), parent.path().join("new"));
        std::fs::create_dir(&old).expect("create the folder");
        write(&old);
        std::fs::rename(&old, &new).expect("rename the folder");
        std::fs::write(parent.path().join("other"), b"other").expect("write another file");
        (parent, new)
    }

    /// A real change to a real file is reported, by the system's own watcher.
    #[test]
    fn spawn_watch_reports_a_real_modification() {
        use std::io::Write;
        let (_parent, dir) = folder_written_before(|dir| {
            std::fs::write(dir.join("watched.txt"), b"initial").expect("seed the file");
        });
        let path = dir.join("watched.txt");

        // Only the change below counts: see `folder_written_before`.
        let (mut rx, _watcher) = spawn_watch(vec![path.clone()]).expect("a watcher");

        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b" more"))
            .expect("append to the watched file");

        // This normally takes little more than the 300 ms of `WATCH_DEBOUNCE`. The limit
        // is much longer, for slow machines.
        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut seen = false;
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(paths) if paths.contains(&path) => {
                    seen = true;
                    break;
                }
                Ok(_) => {} // something else, so keep waiting
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryRecvError::Closed) => break,
            }
        }
        assert!(
            seen,
            "a real modification to a watched file should surface as a batch"
        );
    }

    /// The open file is a link (`link.md` to `real.md`) and another program writes `real.md`,
    /// in the same folder or in another one (#277). The event names `real.md`, but the change
    /// has to be reported for `link.md`.
    #[cfg(unix)]
    #[test]
    fn a_write_through_a_symlink_target_still_surfaces_the_open_file() {
        for other_folder in [false, true] {
            // Where the link points, from the folder that it is in.
            let target = ["real.md", "../there/real.md"][usize::from(other_folder)];
            let (_parent, dir) = folder_written_before(|dir| {
                let here = dir.join("here");
                std::fs::create_dir(&here).expect("create the folder of the link");
                std::fs::create_dir(dir.join("there")).expect("create the other folder");
                std::fs::write(here.join(target), b"initial").expect("seed the real file");
                std::os::unix::fs::symlink(target, here.join("link.md"))
                    .expect("symlink link.md -> real.md");
            });
            let here = dir.join("here");
            let (link, real) = (here.join("link.md"), here.join(target));

            // The link is open, and so is a file beside it. What happens in their folder is
            // reported for both, so a report for the link alone is about the other folder.
            let beside = here.join("beside.md");
            let (mut rx, _watcher) =
                spawn_watch(vec![link.clone(), beside.clone()]).expect("a watcher");

            // The other program writes the target.
            std::fs::write(&real, b"initial + external edit").expect("write the target");

            let seen = batch_where(&mut rx, Duration::from_secs(10), |paths| {
                // The path of the link, because the shell knows the tab by that.
                paths.contains(&link) && paths.contains(&beside) != other_folder
            });
            assert!(
                seen,
                "editing a symlink's target must surface the opened symlink path \
                 (target in another folder: {other_folder})"
            );
        }
    }

    /// Stands in for a system's watcher that has reached its limit and refuses every
    /// folder. On macOS that happens when the app watches a twelfth as many folders as it
    /// may have files open (#171, ADR-0046).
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

    /// Stands in for a system's watcher that cannot start. On Linux that happens when the
    /// user's programs already have as many of them as `fs.inotify.max_user_instances`
    /// allows (#175, ADR-0046).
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

    /// Stands in for a system's watcher that takes `ROOM` folders and refuses the rest
    /// because of its limit. A folder called `gone` fails like one that does not exist.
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

    /// Whether a report that `wanted` accepts arrives on `rx` within `wait`.
    fn batch_where(
        rx: &mut iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
        wait: Duration,
        wanted: impl Fn(&[PathBuf]) -> bool,
    ) -> bool {
        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = std::time::Instant::now() + wait;
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(paths) if wanted(&paths) => return true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryRecvError::Closed) => return false,
            }
        }
        false
    }

    /// Whether a change of `path` arrives on `rx` within `wait`.
    fn batch_names(
        rx: &mut iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
        path: &Path,
        wait: Duration,
    ) -> bool {
        batch_where(rx, wait, |paths| paths.iter().any(|p| p == path))
    }

    /// Stands in for a system's watcher in whose folders something happens when the test
    /// says so.
    struct ByHand(Box<dyn notify::EventHandler>);

    impl ByHand {
        /// Something happened to `path`.
        fn event_for(&mut self, path: &Path) {
            let event = Event::new(EventKind::Any).add_path(path.to_path_buf());
            self.0.handle_event(Ok(event));
        }
    }

    impl Watcher for ByHand {
        fn new<F: notify::EventHandler>(handler: F, _: Config) -> notify::Result<Self> {
            Ok(Self(Box::new(handler)))
        }
        fn watch(&mut self, _: &Path, _: RecursiveMode) -> notify::Result<()> {
            Ok(())
        }
        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            Ok(())
        }
        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// If something never stops writing in a watched folder, a change is reported all the
    /// same, both in that folder and in another one (#286).
    #[test]
    fn a_change_is_reported_while_a_folder_is_never_quiet() {
        let dirs = [
            tempfile::tempdir().expect("tempdir"),
            tempfile::tempdir().expect("tempdir"),
        ];
        let (files, _) = seed_files(&dirs);
        for busy in &dirs {
            let log = busy.path().join("busy.log");
            let (mut rx, mut watchers) =
                spawn_watch_with::<ByHand>(files.clone()).expect("the watchers");
            let native = watchers._native.as_mut().expect("the native watcher");

            native.event_for(&files[0]);
            // The log is written again after each short look, long before
            // `WATCH_DEBOUNCE` is over. The limit is much longer than needed, for slow
            // machines.
            let deadline = Instant::now() + WATCH_DEBOUNCE_MAX * 10;
            let mut seen = false;
            while !seen && Instant::now() < deadline {
                native.event_for(&log);
                seen = batch_names(&mut rx, &files[0], Duration::from_millis(20));
            }
            assert!(
                seen,
                "a change should surface while {} is written all the time",
                log.display()
            );
        }
    }

    /// The open file is a link to a file in another folder (#277). An event in the folder of
    /// the link is still reported, and one that concerns both folders makes one report that
    /// names the link once.
    #[cfg(unix)]
    #[test]
    fn a_link_is_reported_once_for_events_in_its_own_and_its_targets_folder() {
        use iced::futures::{StreamExt, executor::block_on};
        let dirs = [(); 2].map(|()| tempfile::tempdir().expect("tempdir"));
        let link = dirs[0].path().join("link.md");
        let target = dirs[1].path().join("target.md");
        std::fs::write(&target, b"initial").expect("seed the target");
        std::os::unix::fs::symlink(&target, &link).expect("symlink link.md -> target.md");

        let own = Event::new(EventKind::Any).add_path(link.clone());
        let both = own.clone().add_path(target);
        for event in [own, both] {
            let (rx, mut watchers) =
                spawn_watch_with::<ByHand>(vec![link.clone()]).expect("the watchers");
            let native = watchers._native.as_mut().expect("the native watcher");
            native.0.handle_event(Ok(event.clone()));
            // Without the watchers the channel closes, after the report still to come.
            drop(watchers);
            let reports: Vec<_> = block_on(rx.collect());
            assert_eq!(reports, [[link.clone()]], "after {event:?}");
        }
    }

    /// The events of one save make one report, and it does not wait for
    /// `WATCH_DEBOUNCE_MAX`.
    #[test]
    fn a_save_is_reported_once_and_soon() {
        let dirs = [tempfile::tempdir().expect("tempdir")];
        let (files, _) = seed_files(&dirs);
        // A slow machine can stretch any pause, so one good try is enough.
        let once_and_soon = (0..10).any(|_| {
            let (mut rx, mut watchers) =
                spawn_watch_with::<ByHand>(files.clone()).expect("the watchers");
            let native = watchers._native.as_mut().expect("the native watcher");
            for _ in 0..20 {
                native.event_for(&files[0]);
            }
            let soon = batch_names(&mut rx, &files[0], WATCH_DEBOUNCE_MAX);
            // Without the watchers the channel closes, after any reports still to come.
            drop(watchers);
            let again = batch_names(&mut rx, &files[0], WATCH_DEBOUNCE_MAX);
            soon && !again
        });
        assert!(
            once_and_soon,
            "twenty events in a row should make one report, soon after the last one"
        );
    }

    /// Only the folders that the system's watcher refuses because of its limit are
    /// returned for polling (#171). One that does not exist is not, because polling it
    /// would fail too.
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

    /// Write a file into each of `dirs`. Returns the files, and the folders by the names
    /// under which they are watched, sorted.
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

    /// The folders that `poll` looks through, sorted.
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

    /// Only the folders that the system's watcher refused are polled, and if it refused
    /// none, nothing is (#171). Polling the others as well would be wasted work.
    #[test]
    fn the_poller_watches_only_the_directories_the_native_watcher_refused() {
        let dirs = [
            tempfile::tempdir().expect("tempdir"),
            tempfile::tempdir().expect("tempdir"),
        ];
        let (files, canonical) = seed_files(&dirs);

        // Room for one of the two folders. The other one is polled.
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

        // Room for both, so nothing is polled.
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

    /// If the system's watcher cannot start, all folders are polled (#175).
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

    /// Whether a real change to a real file is reported if `W` stands in for the system's
    /// watcher.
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

        // One `POLL_INTERVAL` and one `WATCH_DEBOUNCE` would do. The rest is for slow
        // machines.
        batch_names(&mut rx, &path, POLL_INTERVAL * 5)
    }

    /// A change is still noticed in a folder that the system's watcher has refused
    /// because of its limit (#171).
    #[test]
    fn a_directory_refused_at_the_native_watch_limit_is_polled_instead() {
        assert!(
            a_change_surfaces_with::<AtLimit>(),
            "a change in a directory refused at the watch limit should surface by polling"
        );
    }

    /// A change is still noticed if the system's watcher cannot start (#175).
    #[test]
    fn a_change_surfaces_by_polling_when_the_native_watcher_cannot_start() {
        assert!(
            a_change_surfaces_with::<Unstartable>(),
            "a change should surface by polling when the native watcher cannot start"
        );
    }

    /// Whether the channel closes when the watchers are dropped, with `W` as the system's
    /// watcher. After that it cannot report anything. Until then a report may still come,
    /// for example of a write from before the drop: macOS tells of it a little later (#324).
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

    /// Dropping the system's own watcher ends the watch.
    #[test]
    fn dropping_the_watcher_stops_events() {
        assert!(
            dropping_the_watchers_closes_the_channel::<RecommendedWatcher>(),
            "the batch channel should close once the watcher is dropped"
        );
    }

    /// Dropping the watchers ends the polling too, whether of the folders that the
    /// system's watcher refused (#171) or of all of them (#175).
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
