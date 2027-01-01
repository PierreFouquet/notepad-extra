//! Notices when another program changes a file that is open here (#51).
//!
//! [`spawn_watch`] tells the shell which open files may have changed, and [`look_at`] looks at
//! their time and size. What then happens is decided in [`notepad_core`].
//!
//! One save sets off several events, because many programs write a temporary file first
//! and then rename it. They are collected, so that the shell checks a file only once.

use notepad_core::{self as core, Look};
use notify::{
    Config, ErrorKind, Event, EventKind, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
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
/// separate thread. A missing folder is looked for just as often (ADR-0045).
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Keeps the open files watched for as long as it lives. Dropping it ends the watch.
///
/// The system's own watcher takes every folder it can. A folder it refuses because of a
/// limit (`ErrorKind::MaxFilesWatch`) is polled instead, for as long as this lives
/// (#171), and its changes are reported up to [`POLL_INTERVAL`] later. If the system's
/// watcher cannot start, all folders are polled (#175). When the set of open files or
/// their folders change, a new `Watchers` is made, which tries the system's watcher
/// again. Why: ADR-0046.
pub struct Watchers<W = RecommendedWatcher> {
    _native: Option<W>,
    _poll: Option<PollWatcher>,
}

/// Look at the files at `paths`, without pipes and devices ([`core::io::look_at`]).
///
/// On a drive that no longer answers this can take a minute, so it must run neither on the
/// window's thread nor on one of iced's own (#424).
pub fn look_at(paths: Vec<PathBuf>) -> HashMap<PathBuf, Look> {
    let look = |path: PathBuf| core::io::look_at(&path).map(|look| (path, look));
    paths.into_iter().filter_map(look).collect()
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
        .filter_map(|dir| by_dir.get(&canonical(dir)))
        .flatten()
        .collect();
    files.into_iter().cloned().collect()
}

/// `dir` with all links resolved, or as it is written if that fails, for example because it
/// no longer exists.
///
/// One folder can be written in different ways: through a link, with `..`, or on macOS as
/// `/var` and `/private/var`. The folders of the open files and those of the events both go
/// through this function, so the same folder always has the same name.
fn canonical(dir: &Path) -> PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
}

/// Tells a folder from another one that has the same name later: its number on the drive
/// and when it was made.
type FolderId = ((u64, u64), Option<SystemTime>);

/// The [`FolderId`] of the folder at `dir`, or `None` if nothing is there.
fn folder_id(dir: &Path) -> Option<FolderId> {
    let folder = std::fs::metadata(dir).ok()?;
    // ext4 gives the number of a deleted folder to the next one, and some drives do not know
    // when a folder was made. So neither is enough alone.
    #[cfg(unix)]
    let number = {
        use std::os::unix::fs::MetadataExt;
        (folder.dev(), folder.ino())
    };
    #[cfg(not(unix))]
    let number = (0, 0); // Safe code cannot ask Windows for it.
    Some((number, folder.created().ok()))
}

/// Where the file at a path really is.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    /// The folders that decide it, each with its [`folder_id`]: for each link on the way, the
    /// folder that this link is in, and last the one that the file is in. A folder can be
    /// missing.
    folders: Vec<(Option<FolderId>, PathBuf)>,
    /// The name of the file in the last of them.
    name: Option<OsString>,
}

/// The [`Place`] of the file at `path`. A link in the root folder, such as `/tmp` on macOS,
/// does not count (ADR-0045).
fn place_of(path: &Path) -> Place {
    let mut path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut dirs = Vec::new();
    // Links can lead in a circle. Linux gives up after 40 too.
    for _ in 0..40 {
        // `last` is the one nearest to the root. The others can be behind it.
        let links = path
            .ancestors()
            .filter_map(|part| Some((part, part.read_link().ok()?)));
        let Some((link, target)) = links.last() else {
            dirs.extend(path.parent().map(canonical));
            break;
        };
        dirs.extend(
            link.parent()
                .map(canonical)
                .filter(|dir| dir.parent().is_some()),
        );
        let rest = path.components().skip(link.components().count());
        let led_to = link.with_file_name(target);
        path = led_to.components().chain(rest).collect();
    }
    let with_id = |dir: PathBuf| (folder_id(&dir), dir);
    Place {
        folders: dirs.into_iter().map(with_id).collect(),
        name: path.file_name().map(OsString::from),
    }
}

/// Add the folders that `event` is about to `dirs_hit`, as they are written there: those that
/// hold one of its paths, and the watched ones among these paths. If the system has lost
/// events, that can be any watched folder (#402).
///
/// This runs for every write in a watched folder, which can be hundreds of thousands a
/// second. So it must not ask the disk about the folder (#330).
fn note_touched_dirs(
    dirs_hit: &mut HashSet<PathBuf>,
    event: Event,
    by_dir: &HashMap<PathBuf, Vec<PathBuf>>,
) {
    if event.need_rescan() {
        dirs_hit.extend(by_dir.keys().cloned());
    }
    for path in event.paths {
        if let Some(dir) = path.parent()
            && !dirs_hit.contains(dir)
        {
            dirs_hit.insert(dir.to_path_buf());
        }
        if by_dir.contains_key(&path) {
            dirs_hit.insert(path);
        }
    }
}

/// The function that notify calls for every event and error. It sends them on.
fn forward_to(
    raw_tx: Sender<notify::Result<Event>>,
) -> impl FnMut(notify::Result<Event>) + Send + 'static {
    move |res: notify::Result<Event>| {
        // Opening and reading a file must not count. The shell reads a file to
        // check it, so each check would lead to the next one, without end.
        if matches!(&res, Ok(event) if matches!(event.kind, EventKind::Access(_))) {
            return;
        }
        // This fails only when nobody is waiting for events any more.
        let _ = raw_tx.send(res);
    }
}

/// Watch `dirs` with `watcher`, without their subfolders, and return those it refused:
/// first those over a limit, for [`poll_dirs`], then those that it may not read. A folder
/// that cannot be watched for another reason, because it is gone, is left out, but
/// [`spawn_watch`] says when it is there again.
fn watch_dirs<'a, W: Watcher>(
    watcher: &mut W,
    dirs: impl IntoIterator<Item = &'a PathBuf>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut over_limit, mut not_allowed) = (Vec::new(), Vec::new());
    for dir in dirs {
        if let Err(err) = watcher.watch(dir, RecursiveMode::NonRecursive) {
            match err.kind {
                ErrorKind::MaxFilesWatch => over_limit.push(dir.clone()),
                ErrorKind::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    not_allowed.push(dir.clone());
                }
                _ => {}
            }
        }
    }
    (over_limit, not_allowed)
}

/// A [`PollWatcher`] that looks through `dirs` every [`POLL_INTERVAL`]. `None` if there
/// are none or if it cannot start. In that case changes in them are not noticed.
fn poll_dirs(dirs: &[PathBuf], raw_tx: Sender<notify::Result<Event>>) -> Option<PollWatcher> {
    if dirs.is_empty() {
        return None;
    }
    let config = Config::default().with_poll_interval(POLL_INTERVAL);
    // The poller's errors are about one entry that it could not read, and it goes on.
    let mut forward = forward_to(raw_tx);
    let events_only = move |res: notify::Result<Event>| {
        if res.is_ok() {
            forward(res);
        }
    };
    let mut poll = PollWatcher::new(events_only, config).ok()?;
    for dir in dirs {
        let _ = poll.watch(dir, RecursiveMode::NonRecursive);
    }
    Some(poll)
}

/// Watch `files` for changes by other programs.
///
/// In a folder that the app may enter but not list, a file is only looked at every
/// [`POLL_INTERVAL`], and counts as changed when its time or size does (#522).
///
/// The receiver gets lists of files that **may** have changed, by the paths given here.
/// A list holds every file of a folder in which something happened, so the caller has to
/// check them itself (ADR-0045). Files that were only read do not appear. A link also
/// counts as a file of the folder it leads to.
///
/// The receiver ends [`POLL_INTERVAL`] after the system's watcher says that watching failed
/// (#506). It also ends when a file is in another place: its folder is missing, is there again or
/// was made anew, or a link leads somewhere else. It also ends when a file is there that was
/// missing at the start, although nothing was reported (#414). What happened last is then not
/// reported, so the caller has to start a new watch and check all files. Another file can have
/// the same time and size, so it has to read them.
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
    // Where the open files are now. The folders have their links resolved, so that events
    // can be compared with them (see [`canonical`]). The files keep the paths under
    // which they were opened, because the shell knows them by those.
    let mut places = HashMap::new();
    let mut by_dir: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for file in files {
        let place = place_of(&file);
        for (_, dir) in &place.folders {
            by_dir.entry(dir.clone()).or_default().push(file.clone());
        }
        places.insert(file, place);
    }

    // Both watchers send their events through this.
    let (raw_tx, raw_rx) = std::sync::mpsc::channel();
    // Poll what the system's watcher refuses because of a limit (#171), or everything if
    // it cannot start (#175).
    let mut native = W::new(forward_to(raw_tx.clone()), Config::default()).ok();
    let (to_poll, not_allowed) = match native.as_mut() {
        Some(native) => watch_dirs(native, by_dir.keys()),
        None => (by_dir.keys().cloned().collect(), Vec::new()),
    };
    let poll = poll_dirs(&to_poll, raw_tx);
    if native.is_none() && poll.is_none() {
        return None;
    }

    let (batch_tx, batch_rx) = iced::futures::channel::mpsc::unbounded::<Vec<PathBuf>>();

    // A folder that may be entered but not listed cannot be watched or polled (#522). Only the
    // time and size of its files tell whether they have changed.
    let look = |file: &Path| core::io::look_of(std::fs::metadata(file));
    let in_those = not_allowed.iter().flat_map(|dir| &by_dir[dir]);
    let mut unlisted: HashMap<PathBuf, Look> =
        in_those.map(|file| (file.clone(), look(file))).collect();

    // Nothing reports that a missing folder is there again, or that a drive was mounted on a
    // folder that stays. So this thread looks for the files that are missing now. If one went
    // away right before the watch began, it is among them. It is not the thread below, because
    // a drive that is gone can take a minute to say so, and the reports must not wait for that.
    let mut missing = places.clone();
    missing.retain(|file, _| !file.exists());
    let lookout = batch_tx.clone();
    std::thread::spawn(move || {
        while !(missing.is_empty() && unlisted.is_empty()) && !lookout.is_closed() {
            std::thread::sleep(POLL_INTERVAL);
            if missing
                .iter()
                .any(|(file, then)| file.exists() || place_of(file) != *then)
            {
                lookout.close_channel();
            }
            let changed: Vec<PathBuf> = unlisted
                .iter_mut()
                .filter_map(|(file, then)| {
                    let now = look(file);
                    (std::mem::replace(then, now) != now).then(|| file.clone())
                })
                .collect();
            if !changed.is_empty() {
                // This fails only when nobody is waiting for reports any more.
                let _ = lookout.unbounded_send(changed);
            }
        }
    });

    // This thread collects the events until it is quiet, or until it has waited long
    // enough, and then sends the files they may concern. It ends when the `Watchers` or
    // the receiver are dropped, or when one of these files is in another place now.
    std::thread::spawn(move || {
        while let Ok(first) = raw_rx.recv() {
            let started = Instant::now();
            let mut dirs_hit = HashSet::new();
            let mut is_over = false;
            // Whether the system's watcher still works after `result`.
            let mut note = |result: notify::Result<Event>| {
                let Ok(event) = result else {
                    return false;
                };
                // The deleted folder can be there again and look the same, because some drives
                // give it the old number and do not know when it was made. On macOS such an
                // event can be from before the watch (#324), but the drives there know the time.
                is_over |= cfg!(target_os = "linux")
                    && event.kind.is_remove()
                    && event.paths.iter().any(|path| by_dir.contains_key(path));
                note_touched_dirs(&mut dirs_hit, event, &by_dir);
                true
            };
            let mut works = note(first);
            // This stops when nothing happens for `WATCH_DEBOUNCE`, when it has gone on
            // for `WATCH_DEBOUNCE_MAX`, or when the watchers are gone.
            while works
                && started.elapsed() < WATCH_DEBOUNCE_MAX
                && let Ok(more) = raw_rx.recv_timeout(WATCH_DEBOUNCE)
            {
                works = note(more);
            }
            if !works {
                // Not at once, or a watch that fails right away would start again and again.
                std::thread::sleep(POLL_INTERVAL);
                break;
            }
            let hits = files_in_touched_dirs(&dirs_hit, &by_dir);
            if is_over || hits.iter().any(|file| place_of(file) != places[file]) {
                break;
            }
            if !hits.is_empty() && batch_tx.unbounded_send(hits).is_err() {
                break; // The receiver was dropped.
            }
        }
        batch_tx.close_channel();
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
        by_dir.insert(PathBuf::from("/t"), vec![PathBuf::from("/t/link.md")]);
        by_dir.insert(
            PathBuf::from("/other"),
            vec![PathBuf::from("/other/note.txt")],
        );

        let mut dirs_hit = HashSet::new();
        let event_for = |path: &str| Event::new(EventKind::Any).add_path(path.into());
        // `link.md` is a link to `target.md`, so a write to it is reported like this.
        note_touched_dirs(&mut dirs_hit, event_for("/t/target.md"), &by_dir);
        // An event in a folder that is not watched does not count.
        note_touched_dirs(&mut dirs_hit, event_for("/elsewhere/x.txt"), &by_dir);

        // The result is the file that is open, not the one in the event.
        assert_eq!(
            files_in_touched_dirs(&dirs_hit, &by_dir),
            vec![PathBuf::from("/t/link.md")]
        );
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
            "a real modification to a watched file should be reported"
        );
    }

    /// The open file is a link (`link.md` to `real.md`) and another program writes `real.md`,
    /// in the same folder or in another one (#277). The event names `real.md`, but the change
    /// has to be reported for `link.md`.
    #[cfg(unix)]
    #[test]
    fn a_write_through_a_symlink_target_still_reports_the_open_file() {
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
                "editing a symlink's target must report the path of the link that was opened \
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

    /// Whether `rx` closes within `wait`.
    fn closes(
        rx: &mut iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
        wait: Duration,
    ) -> bool {
        use iced::futures::channel::mpsc::TryRecvError;
        let deadline = Instant::now() + wait;
        loop {
            match rx.try_recv() {
                Err(TryRecvError::Closed) => break true,
                _ if Instant::now() >= deadline => break false,
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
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

        /// The system says that watching has failed.
        fn fail(&mut self) {
            let gone = std::io::Error::other("the network name is no longer available");
            self.0.handle_event(Err(notify::Error::io(gone)));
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

    /// If too much happens at once, the system throws events away and says so with an event
    /// that names no file, or on macOS only a folder. Then every open file may have changed.
    #[test]
    fn lost_events_lead_to_a_report_of_every_file() {
        let dirs = [(); 2].map(|()| tempfile::tempdir().expect("tempdir"));
        let (files, canonical) = seed_files(&dirs);
        let lost = Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        for event in [lost.clone(), lost.add_path(canonical[0].clone())] {
            let (mut rx, mut watchers) =
                spawn_watch_with::<ByHand>(files.clone()).expect("the watchers");
            let native = watchers._native.as_mut().expect("the native watcher");
            native.0.handle_event(Ok(event.clone()));
            let seen = batch_where(&mut rx, WATCH_DEBOUNCE_MAX * 5, |paths| {
                files.iter().all(|file| paths.contains(file))
            });
            assert!(seen, "after {event:?}");
        }
    }

    /// The app reads a file to check it. If that counted, each check would lead to the next.
    #[test]
    fn reading_a_file_is_not_a_change() {
        use notify::event::{AccessKind, AccessMode};
        let (tx, rx) = std::sync::mpsc::channel();
        let mut forward = forward_to(tx);
        // What Linux reports when a file is opened to be read.
        let read = EventKind::Access(AccessKind::Open(AccessMode::Any));
        for (kind, file) in [(read, "read.txt"), (EventKind::Any, "written.txt")] {
            forward(Ok(Event::new(kind).add_path(file.into())));
        }
        let events = rx.try_iter().map(|event| event.expect("no error"));
        let passed_on: Vec<PathBuf> = events.flat_map(|event| event.paths).collect();
        assert_eq!(passed_on, [PathBuf::from("written.txt")]);
    }

    /// An event does not make the app ask the disk what its folder is called, because there
    /// can be hundreds of thousands a second (#330). The folder stays as the event writes it,
    /// here through a link, and is looked up for the report.
    #[cfg(unix)]
    #[test]
    fn a_folder_is_looked_up_for_the_report_and_not_for_each_event() {
        let dirs = [(); 2].map(|()| tempfile::tempdir().expect("tempdir"));
        let link = dirs[1].path().join("link");
        std::os::unix::fs::symlink(dirs[0].path(), &link).expect("a link to the folder");
        let open = dirs[0].path().join("a.txt");
        let by_dir = HashMap::from([(canonical(dirs[0].path()), vec![open.clone()])]);

        let mut dirs_hit = HashSet::new();
        for name in ["one.log", "two.log"] {
            let event = Event::new(EventKind::Any).add_path(link.join(name));
            note_touched_dirs(&mut dirs_hit, event, &by_dir);
        }
        assert_eq!(dirs_hit, HashSet::from([link]));
        assert_eq!(files_in_touched_dirs(&dirs_hit, &by_dir), [open]);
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
                "a change should be reported while {} is written all the time",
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

    /// For a file in an ordinary place, only its own folder is watched. That is also so if it
    /// was opened by a path from the current folder, as on the command line.
    #[test]
    fn a_file_without_links_has_one_folder() {
        let here = std::env::current_dir().expect("the current folder");
        let here = here.canonicalize().expect("its real path");
        for path in [Path::new("Cargo.toml"), &here.join("src/../Cargo.toml")] {
            let folders = place_of(path).folders;
            assert_eq!(folders, [(folder_id(&here), here.clone())]);
            assert_ne!(folders[0].0, None);
        }
    }

    /// For a file behind links, the folder of each link is watched too (#355). Each case has
    /// the links as name and target, the path that is open, and the folders for it.
    #[cfg(unix)]
    #[test]
    fn a_file_behind_links_also_has_the_folder_of_each_link() {
        type Case<'a> = (&'a [(&'a str, &'a str)], &'a str, &'a [&'a str]);
        let cases: [Case; 7] = [
            // The file is a link, or a link to a link, or a link to a folder leads to it.
            (&[("a/l", "../b/f")], "a/l", &["a", "b"]),
            (
                &[("a/l", "../b/m"), ("b/m", "ROOT/c/f")],
                "a/l",
                &["a", "b", "c"],
            ),
            (&[("a/l", "../b/c/")], "a/l/d/f", &["a", "b/c/d"]),
            // A link in a folder that is itself behind a link.
            (
                &[("a/l", "../b"), ("b/m", "ROOT/c/f")],
                "a/l/m",
                &["a", "b", "c"],
            ),
            // One link in the path of another.
            (
                &[("a/l", "../b/m/c"), ("b/m", "../c")],
                "a/l/f",
                &["a", "b", "c/c"],
            ),
            // The file is not there, or not even its folder.
            (&[("a/l", "../b/none")], "a/l", &["a", "b"]),
            (&[("a/l", "ROOT/none/f")], "a/l", &["a", "none"]),
        ];
        for (links, open, wanted) in cases {
            let dir = tempfile::tempdir().expect("tempdir");
            let root = dir.path().canonicalize().expect("its real path");
            for folder in ["a", "b/c/d", "c/c"] {
                std::fs::create_dir_all(root.join(folder)).expect("make a folder");
            }
            for (link, target) in links {
                let target = target.replace("ROOT", root.to_str().expect("a UTF-8 path"));
                std::os::unix::fs::symlink(target, root.join(link)).expect("make a link");
            }
            let folders = place_of(&root.join(open)).folders;
            let wanted = wanted.iter().map(|folder| root.join(folder));
            let wanted: Vec<_> = wanted.map(|dir| (folder_id(&dir), dir)).collect();
            assert_eq!(folders, wanted, "{links:?}");
            let missing = folders.iter().any(|(id, _)| id.is_none());
            assert_eq!(missing, links[0].1.contains("none/"), "{links:?}");
        }
    }

    /// Links that lead in a circle do not stop the app.
    #[cfg(unix)]
    #[test]
    fn links_in_a_circle_come_to_an_end() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (link, target) in [("a", "b"), ("b", "a/x")] {
            std::os::unix::fs::symlink(target, dir.path().join(link)).expect("make a link");
        }
        assert!(!place_of(&dir.path().join("a")).folders.is_empty());
    }

    /// The root folder is not watched because of a link in it, such as `/bin` on Linux and
    /// `/etc` on macOS.
    #[cfg(unix)]
    #[test]
    fn a_link_in_the_root_folder_does_not_count() {
        for path in ["/bin/sh", "/etc/hosts"] {
            let root = Path::new("/");
            let folders = place_of(Path::new(path)).folders;
            assert!(!folders.is_empty(), "{path}");
            assert!(folders.iter().all(|(_, dir)| dir != root), "{path}");
        }
    }

    /// A folder that was deleted and made again is another one, although it has the same name
    /// (#414). The time has to say so alone, because on ext4 the number can be the same too.
    ///
    /// The drive with the temporary folders has to know when a folder was made. An ext4 with
    /// inodes of 128 bytes does not, and `a_watch_ends_when_its_folder_is_deleted` covers it.
    #[test]
    fn a_folder_that_was_made_again_is_another_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("in");
        std::fs::create_dir(&folder).expect("make the folder");
        let before = folder_id(&folder).expect("an id");
        // What happens in a folder does not make it another one.
        std::fs::write(folder.join("a.txt"), "hello").expect("write a file");
        assert_eq!(folder_id(&folder), Some(before));

        // The clock for the time of a folder can stand still for up to 16 ms.
        std::thread::sleep(Duration::from_millis(50));
        std::fs::remove_dir_all(&folder).expect("delete the folder");
        assert_eq!(folder_id(&folder), None);
        std::fs::create_dir(&folder).expect("make it again");
        assert_ne!(folder_id(&folder).expect("an id").1, before.1);
    }

    /// Two folders can be made at the same moment, for example when an archive is unpacked.
    /// If one then takes the place of the other, that is noticed by its number.
    #[cfg(target_os = "linux")]
    #[test]
    fn two_folders_made_at_the_same_moment_are_not_the_same() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folders: Vec<PathBuf> = (0..1000).map(|n| dir.path().join(n.to_string())).collect();
        for folder in &folders {
            std::fs::create_dir(folder).expect("make a folder");
        }
        let ids: Vec<_> = folders.iter().map(|dir| folder_id(dir)).collect();
        let made: HashSet<_> = ids.iter().map(|id| id.expect("an id").1).collect();
        assert!(
            made.len() < ids.len(),
            "the clock is too good for this test"
        );
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    }

    /// A watch over a file in the returned folder and one in a folder that stays missing. It
    /// has gone on for long enough to have looked for the missing one.
    fn watch_for_a_while<W: Watcher>() -> (
        tempfile::TempDir,
        PathBuf,
        iced::futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>,
        Watchers<W>,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().canonicalize().expect("its real path").join("in");
        std::fs::create_dir(&folder).expect("make the folder");
        std::fs::write(folder.join("a.txt"), "hello").expect("write the file");
        let files = vec![folder.join("a.txt"), dir.path().join("missing/b.txt")];
        let (mut rx, watchers) = spawn_watch_with::<W>(files).expect("the watchers");
        assert!(!closes(&mut rx, POLL_INTERVAL * 3 / 2), "all is well");
        (dir, folder, rx, watchers)
    }

    /// The watch ends when its folder was deleted and made again, even if the only event is
    /// one about the folder itself, because its files had been deleted before (#414). Without
    /// an event, nobody looks there if the file was there when the watch began.
    ///
    /// This too needs a drive that knows when a folder was made.
    #[test]
    fn a_watch_ends_when_its_folder_was_made_again() {
        // A slow machine can stretch any pause, so one good try is enough.
        let quiet_before_the_event = (0..5).any(|_| {
            let (_dir, folder, mut rx, mut watchers) = watch_for_a_while::<ByHand>();
            std::fs::remove_dir_all(&folder).expect("delete the folder");
            std::fs::create_dir(&folder).expect("make it again");
            let quiet = !closes(&mut rx, POLL_INTERVAL * 3 / 2);
            let native = watchers._native.as_mut().expect("the native watcher");
            native.event_for(&folder);
            assert!(closes(&mut rx, POLL_INTERVAL * 5), "after the event");
            quiet
        });
        assert!(quiet_before_the_event);
    }

    /// The watch ends when its folder is deleted, even if the one that is there after that
    /// looks the same (#414). A deleted file in it does not end the watch.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_watch_ends_when_its_folder_is_deleted() {
        let dirs = [tempfile::tempdir().expect("tempdir")];
        let (files, canonical) = seed_files(&dirs);
        let (file, folder) = (canonical[0].join("a.log"), canonical[0].clone());
        for (deleted, ends) in [(vec![file.clone()], false), (vec![file, folder], true)] {
            let (mut rx, mut watchers) =
                spawn_watch_with::<ByHand>(files.clone()).expect("the watchers");
            let native = watchers._native.as_mut().expect("the native watcher");
            for path in &deleted {
                let event = Event::new(EventKind::Remove(notify::event::RemoveKind::Any));
                native.0.handle_event(Ok(event.add_path(path.clone())));
            }
            // It ends after 0.3 s. The long wait is for slow machines.
            let wait = if ends {
                POLL_INTERVAL * 5
            } else {
                POLL_INTERVAL * 3 / 2
            };
            assert_eq!(closes(&mut rx, wait), ends, "{deleted:?}");
        }
    }

    /// The watch also ends if its folder is polled, because the system's watcher cannot start.
    #[test]
    fn a_polled_watch_ends_when_its_folder_is_deleted() {
        let (_dir, folder, mut rx, _watchers) = watch_for_a_while::<Unstartable>();
        // The file goes first, so the only event after that is about the folder itself.
        let file = folder.join("a.txt");
        std::fs::remove_file(&file).expect("delete the file");
        assert!(batch_names(&mut rx, &file, POLL_INTERVAL * 5));
        std::fs::remove_dir(&folder).expect("delete the folder");
        assert!(closes(&mut rx, POLL_INTERVAL * 5));
    }

    /// If the folder of an open file is missing, the watch ends once it is there again. No
    /// event says so, and another folder that is never quiet does not hold this up.
    #[test]
    fn a_watch_ends_when_a_missing_folder_is_back() {
        let dirs = [(); 2].map(|()| tempfile::tempdir().expect("tempdir"));
        let (mut files, _) = seed_files(&dirs);
        let missing = dirs[0].path().join("in");
        files.push(missing.join("a.txt"));
        let (mut rx, mut watchers) = spawn_watch_with::<ByHand>(files.clone()).expect("a watch");
        let native = watchers._native.as_mut().expect("the native watcher");
        let mut closes_within = |wait: Duration| {
            let deadline = Instant::now() + wait;
            while Instant::now() < deadline {
                native.event_for(&files[1]);
                if closes(&mut rx, Duration::from_millis(20)) {
                    return true;
                }
            }
            false
        };
        assert!(!closes_within(POLL_INTERVAL * 2), "it is still missing");
        std::fs::create_dir(&missing).expect("make the folder");
        assert!(closes_within(POLL_INTERVAL * 5), "it is back");
    }

    /// A file that was missing when the watch began can be there again without an event, for
    /// example because its drive was mounted. The watch ends then, however late that is (#414).
    #[test]
    fn a_watch_ends_when_a_missing_file_is_back_without_an_event() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        let (mut rx, _watchers) =
            spawn_watch_with::<ByHand>(vec![file.clone()]).expect("the watchers");
        assert!(!closes(&mut rx, POLL_INTERVAL * 2), "it is still missing");
        std::fs::write(&file, "hello").expect("write the file");
        assert!(closes(&mut rx, POLL_INTERVAL * 5), "it is back");
    }

    /// The same goes for a link that is there all the time, if the file that it leads to was
    /// missing.
    #[cfg(unix)]
    #[test]
    fn a_watch_ends_when_the_file_behind_a_link_is_back_without_an_event() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (link, file) = (dir.path().join("link.txt"), dir.path().join("a.txt"));
        std::os::unix::fs::symlink(&file, &link).expect("symlink link.txt -> a.txt");
        let (mut rx, _watchers) = spawn_watch_with::<ByHand>(vec![link]).expect("the watchers");
        assert!(!closes(&mut rx, POLL_INTERVAL * 2), "it is still missing");
        std::fs::write(&file, "hello").expect("write the file");
        assert!(closes(&mut rx, POLL_INTERVAL * 5), "it is back");
    }

    /// While a folder is missing, a thread looks for it. It ends with the watch. Otherwise
    /// each new watch would leave one behind that looks for ever.
    #[cfg(target_os = "linux")]
    #[test]
    fn nobody_looks_for_a_missing_folder_after_the_watch() {
        let name = "watch::tests::nobody_looks_for_a_missing_folder_after_the_watch";
        if !crate::test_support::alone(name) {
            return; // it counts the threads, so no other test may run
        }
        let threads = || std::fs::read_dir("/proc/self/task").expect("the threads");
        let before = threads().count();
        let dir = tempfile::tempdir().expect("tempdir");
        let files = vec![dir.path().join("missing/a.txt")];
        let watch = spawn_watch_with::<ByHand>(files).expect("a watch");
        assert!(threads().count() > before);
        drop(watch);
        let deadline = Instant::now() + POLL_INTERVAL * 5;
        while threads().count() > before {
            assert!(Instant::now() < deadline, "a thread goes on");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Windows says so when a network share has gone away, and its watch of the folder ends
    /// with that (#506). The new watch does not start at once, or one that fails right away
    /// would start again and again.
    #[test]
    fn a_watch_ends_when_the_system_says_that_it_failed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "hello").expect("write the file");
        let (mut rx, mut watchers) = spawn_watch_with::<ByHand>(vec![file]).expect("the watchers");
        let failed = Instant::now();
        watchers
            ._native
            .as_mut()
            .expect("the system's watcher")
            .fail();
        assert!(closes(&mut rx, POLL_INTERVAL * 5), "the watch goes on");
        assert!(failed.elapsed() >= POLL_INTERVAL, "it ended at once");
    }

    /// The poller cannot list this folder, says so each time, and goes on with the others. A new
    /// watch would not help, so this is not the end of the watch.
    #[cfg(unix)]
    #[test]
    fn an_error_of_the_poller_does_not_end_the_watch() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "hello").expect("write the file");
        let mode = |mode| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(mode));
        mode(0o311).expect("a folder that may not be listed");
        let (mut rx, _watchers) = spawn_watch_with::<Unstartable>(vec![file]).expect("the watch");
        let ended = closes(&mut rx, POLL_INTERVAL * 3);
        mode(0o755).expect("so that it can be deleted");
        assert!(!ended);
    }

    /// Stands in for a system's watcher that may not read any folder.
    struct NotAllowed(#[expect(dead_code)] Box<dyn notify::EventHandler>);

    impl Watcher for NotAllowed {
        fn new<F: notify::EventHandler>(handler: F, _: Config) -> notify::Result<Self> {
            // The watch would end if nobody could send it an event.
            Ok(Self(Box::new(handler)))
        }
        fn watch(&mut self, _: &Path, _: RecursiveMode) -> notify::Result<()> {
            let refused = std::io::ErrorKind::PermissionDenied;
            Err(notify::Error::io(refused.into()))
        }
        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            Ok(())
        }
        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// The system's watcher and the poller both have to list a folder. So the app looks at the
    /// files in one that it may only enter (#522).
    #[test]
    fn a_file_in_a_folder_that_may_not_be_listed_is_looked_at() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "hello").expect("write the file");
        let (mut rx, _watchers) =
            spawn_watch_with::<NotAllowed>(vec![file.clone()]).expect("the watchers");
        let any = |_: &[PathBuf]| true;
        assert!(!batch_where(&mut rx, POLL_INTERVAL * 2, any), "no change");

        for text in ["another", "one more text"] {
            std::fs::write(&file, text).expect("change the file");
            assert!(batch_names(&mut rx, &file, POLL_INTERVAL * 5), "{text}");
        }
        std::fs::remove_file(&file).expect("delete the file");
        assert!(batch_names(&mut rx, &file, POLL_INTERVAL * 5), "deleted");
        std::fs::write(&file, "back").expect("make it again");
        assert!(batch_names(&mut rx, &file, POLL_INTERVAL * 5), "back");
    }

    /// The same with the system's own watcher and a folder with the mode `311`.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_change_is_reported_in_a_folder_with_the_mode_311() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "hello").expect("write the file");
        let mode = |mode| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(mode));
        mode(0o311).expect("a folder that may not be listed");
        let (mut rx, _watchers) = spawn_watch(vec![file.clone()]).expect("the watchers");
        std::fs::write(&file, "another text").expect("change the file");
        let seen = batch_names(&mut rx, &file, POLL_INTERVAL * 5);
        mode(0o755).expect("so that it can be deleted");
        assert!(seen);
    }

    /// Stands in for a system's watcher whose folders are deleted right before it can watch
    /// them.
    struct TooLate(#[expect(dead_code)] ByHand);

    impl Watcher for TooLate {
        fn new<F: notify::EventHandler>(handler: F, config: Config) -> notify::Result<Self> {
            ByHand::new(handler, config).map(Self)
        }
        fn watch(&mut self, path: &Path, _: RecursiveMode) -> notify::Result<()> {
            std::fs::remove_dir_all(path).expect("delete the folder");
            Err(notify::Error::path_not_found())
        }
        fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
            Ok(())
        }
        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// A folder can go away after the app has looked where the files are and before the watch
    /// over it begins. No event says so either.
    #[test]
    fn a_watch_ends_when_a_folder_went_away_before_it_began() {
        let dirs = [tempfile::tempdir().expect("tempdir")];
        let (files, _) = seed_files(&dirs);
        let (mut rx, _watchers) = spawn_watch_with::<TooLate>(files).expect("the watchers");
        assert!(closes(&mut rx, POLL_INTERVAL * 5));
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
        let (refused, not_allowed) = watch_dirs(&mut native, &dirs);
        assert!(not_allowed.is_empty());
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
            .map(|f| canonical(f.parent().expect("a parent")))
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
            "a change in a directory refused at the watch limit should be found by polling"
        );
    }

    /// A change is still noticed if the system's watcher cannot start (#175).
    #[test]
    fn a_change_is_found_by_polling_when_the_native_watcher_cannot_start() {
        assert!(
            a_change_surfaces_with::<Unstartable>(),
            "a change should be found by polling when the native watcher cannot start"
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
        closes(&mut rx, POLL_INTERVAL * 5)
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
