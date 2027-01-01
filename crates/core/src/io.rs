//! Reading and writing files, and opening links. The shell calls these to carry out
//! an [`crate::Effect`]; `update` itself never does.

use crate::app::{DiskMeta, Expected, Look};
#[cfg(target_os = "linux")]
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};
#[cfg(windows)]
use winsafe::{SysResult, co};

/// Whether `url` may be handed to the system to open, for the links in the About
/// dialog (#40). It must be `https`, name a host and no user, and hold no spaces or
/// control characters (ADR-0009).
///
/// This only looks at the form of the URL. Never pass one that comes from a
/// document.
pub fn is_safe_external_url(url: &str) -> bool {
    const PREFIX: &str = "https://";
    let Some(rest) = url.strip_prefix(PREFIX) else {
        return false;
    };
    // No spaces or control characters anywhere.
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    // The host is everything up to the first '/', '?' or '#'. There must be one,
    // and it must not have an `@`: in `https://github.com@evil` the real host is
    // `evil`.
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@')
}

/// Read `path` as UTF-8 text. Any other content is an error. This is for the
/// preferences file. Documents are read with [`read_file_bytes`] and
/// `encoding::Decode`, so that every encoding opens (#50, #59).
pub fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("Failed to read file: {e}"))
}

/// Read the bytes of `path`, to open it as a document or to see whether it has changed
/// (#50, #59). The content is never an error, so a binary file opens too (ADR-0034). Only a
/// file that cannot be read is one, such as a missing file, a folder, or one without
/// permission.
///
/// The [`DiskMeta`] has the time and the size that the same file had before it was read. So
/// after a later change, a look finds another time or size (#384), unless the clock for the
/// times has not moved on and the size is the same (ADR-0044).
pub fn read_file_bytes(path: &Path) -> Result<(DiskMeta, Vec<u8>), String> {
    let read = || {
        let mut file = File::open(path)?;
        let before = file.metadata()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let disk = DiskMeta {
            modified: before.modified().ok(),
            len: before.len(),
            hash: hash_bytes(&bytes),
        };
        Ok((disk, bytes))
    };
    read().map_err(|e: io::Error| format!("Failed to read file: {e}"))
}

/// Read the file at `path` to see whether its content has changed (ADR-0044). If that fails,
/// the error is what there is to see of the file.
pub fn read_fingerprint(path: &Path) -> Result<DiskMeta, Look> {
    read_file_bytes(path)
        .map(|(disk, _)| disk)
        .map_err(|_| look_of(fs::metadata(path)))
}

/// Look at the file at `path`. `None` for a pipe or a device, because it cannot be read a
/// second time. A folder is not left out, because then the file itself is gone.
///
/// On a drive that no longer answers this can take a minute (#424).
pub fn look_at(path: &Path) -> Option<Look> {
    match fs::metadata(path) {
        Ok(file) if !file.is_file() && !file.is_dir() => None,
        file => Some(look_of(file)),
    }
}

/// The [`Look`] of a `file` that the system was asked about. A folder in its place is an
/// error, so an `Ok` is always a file that is there.
pub fn look_of(file: io::Result<fs::Metadata>) -> Look {
    match file {
        Ok(file) if file.is_dir() => Err(io::ErrorKind::IsADirectory),
        Ok(file) => Ok((file.modified().ok(), file.len())),
        Err(e) => Err(e.kind()),
    }
}

/// A hash of `bytes` and of their number, to see whether the content of a file has changed. It
/// is not meant for security. If two contents had the same hash, a change would go unnoticed,
/// but no file would be damaged.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Why the text of a document is not in its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotSaved {
    /// The file is not the [`Expected`] one, so it was left as it is. This is its fingerprint,
    /// or what there is to see of it if it is gone or cannot be read.
    Changed(Result<DiskMeta, Look>),
    /// Saving did not work, and this is the message for the user. The file can be cut off now.
    Failed(String),
    /// The same, after the app had started to write into the old file, so that holds only
    /// a part of the text now (#503). `what` says in a few words what went wrong.
    Partly { message: String, what: String },
}

impl NotSaved {
    /// For an `error` that came after the old file was emptied.
    fn partly(error: io::Error) -> Self {
        let what = match error.kind() {
            io::ErrorKind::StorageFull => "The disk is full".into(),
            _ => error.to_string(),
        };
        let message = save_failed(error);
        NotSaved::Partly { message, what }
    }
}

impl From<String> for NotSaved {
    fn from(message: String) -> Self {
        NotSaved::Failed(message)
    }
}

impl From<io::Error> for NotSaved {
    fn from(error: io::Error) -> Self {
        save_failed(error).into()
    }
}

/// Write the `bytes` of a document to `path`, and create missing folders. They come from
/// `encoding::encode_for_save`, which adds the BOM and refuses to lose characters. The
/// line endings must be put back before that (#50).
///
/// Right before the old text goes, this looks at the file once more. If it is not `expected`,
/// nothing is written (ADR-0271). `None` stands for any file.
///
/// On Linux and Windows, a new file takes the place of the one at `path`, so a full disk or a
/// crash leaves the old text whole. Where that would lose something, and on macOS, the
/// `bytes` are written into the old file (ADR-0236, ADR-0262). A link stays, and the file
/// behind it is saved. Either way, `Ok` means that the `bytes` are on the drive, except where the
/// system cannot wait for that, as with a pipe (ADR-0269). On Linux, so are the names of the file
/// and of each folder above it there. If the `bytes` went into an old file, an error of a folder
/// does not count (ADR-0264).
///
/// The [`DiskMeta`] has the time of the file that was written, not of one that has taken its
/// place since (#500). So a later look finds another time or size after such a change, unless the
/// clock for the times has not moved on and the size is the same (ADR-0044). Where the `bytes`
/// went into the old file, a change that another program makes right after that can still have the
/// time that is given here, on Windows also one during the wait for the drive. No system says
/// whose it is. On Windows and on network drives, that time can also change when the file is
/// closed.
pub fn write_file_bytes(
    path: &Path,
    bytes: &[u8],
    expected: Option<Expected>,
) -> Result<DiskMeta, NotSaved> {
    let modified = match swap_in(path, bytes, expected, wait_for_disk)? {
        Swap::Done(modified) => modified,
        Swap::NotDone => {
            check(path, expected, read_fingerprint)?;
            write_into(path, bytes, wait_for_disk)?
        }
    };
    Ok(DiskMeta {
        modified,
        len: bytes.len() as u64,
        hash: hash_bytes(bytes),
    })
}

/// The time of the last change of the `file` that the system was asked about, or `None` if it
/// gives none. A save does not fail for that.
fn time_of(file: io::Result<fs::Metadata>) -> Option<SystemTime> {
    file.and_then(|file| file.modified()).ok()
}

/// What [`swap_in`] has done.
#[derive(Debug, PartialEq)]
enum Swap {
    /// The new file is in place. This is its time.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))] // macOS never swaps
    Done(Option<SystemTime>),
    /// Nothing has changed.
    NotDone,
}

/// Write `bytes` into the file at `path`, and make it and missing folders. `wait` returns when
/// what was done to a file or a folder is on the disk. Returns the time of the file.
fn write_into(
    path: &Path,
    bytes: &[u8],
    wait: impl Fn(&File) -> io::Result<()>,
) -> Result<Option<SystemTime>, NotSaved> {
    #[cfg(target_os = "linux")]
    let is_new = !path.exists();
    create_parent(path)?;
    // A device or a pipe has no old text that could be cut off.
    let is_old = path.is_file();
    let mut file = File::create(path)?;
    let failed = |e: io::Error| {
        if is_old {
            NotSaved::partly(e)
        } else {
            e.into()
        }
    };
    file.write_all(bytes).map_err(failed)?;
    // Before the wait, or what another program writes during it could pass for this save (#500).
    // Windows may set the time only with the wait.
    let mut modified = time_of(file.metadata());
    wait(&file).map_err(failed)?;
    if cfg!(windows) {
        modified = time_of(file.metadata());
    }
    #[cfg(target_os = "linux")]
    {
        // Without these waits, FAT can lose a file that was saved. Each folder can be new too,
        // whoever has made it (ADR-0264). Only tried on Linux.
        let waited = path
            .canonicalize()
            .and_then(|path| wait_for_folders(&path, &wait));
        // Some drives answer this with an error each time, and no save would work there.
        if is_new {
            waited?;
        }
    }
    Ok(modified)
}

/// Wait until the name of the file at `path` is on its drive, and that of each folder above it
/// there. A folder that the user may not list cannot be waited for.
#[cfg(target_os = "linux")]
fn wait_for_folders(path: &Path, wait: impl Fn(&File) -> io::Result<()>) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    // A broken disk that a stick is mounted on can answer even this with an error, so that counts
    // as another drive.
    let drive = |folder: &Path| folder.metadata().map(|folder| folder.dev()).ok();
    let of_the_file = path.parent().and_then(drive);
    path.ancestors()
        .skip(1)
        .take_while(|folder| drive(folder) == of_the_file)
        .try_for_each(|folder| match File::open(folder) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(()),
            folder => wait(&folder?),
        })
}

/// Fails if the file at `path` is not the `expected` one (ADR-0271). `read` reads it, but only
/// if it is there and a look at it shows something else.
fn check(
    path: &Path,
    expected: Option<Expected>,
    read: impl Fn(&Path) -> Result<DiskMeta, Look>,
) -> Result<(), NotSaved> {
    let Some(mut expected) = expected else {
        return Ok(());
    };
    // Another program can change the file while it is being read, so a look has to come last. If
    // the file is only touched all the time, this must not go on for ever.
    for _ in 0..3 {
        let Some(look) = look_at(path) else {
            return Ok(());
        };
        if look == expected.look {
            return Ok(());
        }
        match look.map_err(Err).and_then(|_| read(path)) {
            Ok(found) if Some(found.hash) == expected.hash => expected.look = look,
            Err(found) if found == expected.look => {} // gone again, as the user knows
            found => return Err(NotSaved::Changed(found)),
        }
    }
    Err(io::Error::other("another program keeps changing it").into())
}

/// Write `content` to `path`, and create missing folders. A new file always takes the
/// place of the old one. If the app or the computer stops halfway, `path` holds either
/// the whole old content or the whole new one, never half of it. Only on a drive that
/// cannot be waited for, half of it can be left if the computer stops (ADR-0269). A link
/// stays, and the file behind it is replaced. If that is not possible, or if that file is
/// read-only, this fails (ADR-0236). Used for the preferences (ADR-0052). Documents need
/// [`write_file_bytes`], which keeps their permissions.
pub fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    create_parent(path)?;
    let write = || {
        let target = behind_link(path)?;
        let (temp, file) = new_file_beside(&target, &mut File::options())?;
        write_to_disk(file, content.as_bytes())?;
        fs::rename(&temp.0, &target)
    };
    write().map_err(save_failed)
}

/// The file that a new one has to take the place of: `path` itself, or the file behind it if it
/// is a link. That one is made here if it is missing, and stays empty if the save then fails.
fn behind_link(path: &Path) -> io::Result<PathBuf> {
    if !path.is_symlink() {
        return Ok(path.to_owned());
    }
    // Never a device or a pipe, which a new file would destroy. This has to come first, because
    // opening a pipe waits until another program reads from it.
    if path.metadata().is_ok_and(|file| !file.is_file()) {
        return Err(io::Error::other("the link does not lead to a file"));
    }
    // The system follows the link here, so this fails where it refuses to, as it can in `/tmp`,
    // which `canonicalize` would not notice. It also fails for a read-only file (ADR-0236).
    File::options().append(true).create(true).open(path)?;
    path.canonicalize()
}

fn create_parent(path: &Path) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .map_err(|e| format!("Failed to create dir: {e}"))
}

fn save_failed(e: io::Error) -> String {
    format!("Failed to save file: {e}")
}

/// Put a new file with `bytes` in the place of the `expected` one at `path`. [`Swap::NotDone`]
/// means that nothing has changed, because there is no file yet or because a new one would lose
/// something. Then `bytes` have to be written into `path` itself (ADR-0236). After an error the
/// file has the whole old text or the whole new one, and nothing may be written into it. `wait`
/// returns when what was done to a file or a folder is on the disk.
#[cfg(target_os = "linux")]
fn swap_in(
    path: &Path,
    bytes: &[u8],
    expected: Option<Expected>,
    wait: impl Fn(&File) -> io::Result<()>,
) -> Result<Swap, NotSaved> {
    use io::ErrorKind::{
        AlreadyExists, InvalidFilename, PermissionDenied, ReadOnlyFilesystem, ResourceBusy,
    };
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    // Only a new file is refused with these, and the old one can still be written into: the
    // folder is protected, the longer name is too long, or something is mounted on the file
    // itself, as in a container. Or somebody has mounted a FAT drive with the type `msdos`, which
    // knows only short names and cuts the longer one down to that of the old file. After any other
    // error, such as a full or a failing disk, the old text must not be emptied.
    const NO_NEW_FILE: [io::ErrorKind; 5] = [
        AlreadyExists,
        PermissionDenied,
        ReadOnlyFilesystem,
        InvalidFilename,
        ResourceBusy,
    ];

    // Another save can put its file here between these steps, or a link can be changed. Then
    // the opened file is not the one that was looked at, so look again. If a program replaces
    // the file all the time, this ends after 100 looks, and the save fails.
    let mut looks = 0;
    let (old, target, old_file) = loop {
        // `metadata` also fails for a link that the system refuses to follow, such as one
        // that another user has put into `/tmp`. `canonicalize` reads links itself, so it
        // would get past that refusal.
        let (Ok(old), Ok(target)) = (path.metadata(), path.canonicalize()) else {
            return Ok(Swap::NotDone);
        };
        // A device or a pipe, or a file with a second name (a hard link).
        if !old.is_file() || old.nlink() > 1 {
            return Ok(Swap::NotDone);
        }
        // Replacing a file does not need the right to write to it. Without this line, a
        // read-only file would be replaced.
        let old_file = File::options().write(true).open(&target)?;
        let opened = old_file.metadata()?;
        if (opened.dev(), opened.ino()) == (old.dev(), old.ino()) {
            break (old, target, old_file);
        }
        looks += 1;
        if looks == 100 {
            return Err(io::Error::other("another program keeps replacing it").into());
        }
    };
    // On a drive where a save never swaps, it needs no new file, nor the room for one.
    let Some(old_attributes) = attributes(&old_file) else {
        return Ok(Swap::NotDone);
    };
    // Without `mode`, somebody who may not read the old file could open the new one now and
    // read the text as soon as it is there.
    let (temp, mut file) = match new_file_beside(&target, File::options().mode(old.mode())) {
        Err(e) if NO_NEW_FILE.contains(&e.kind()) => return Ok(Swap::NotDone),
        created => created?,
    };
    let new = file.metadata()?;
    // On FAT, only the owner of the whole drive may set permissions, even to what they are.
    if new.mode() != old.mode() {
        match file.set_permissions(old.permissions()) {
            Err(e) if NO_NEW_FILE.contains(&e.kind()) => return Ok(Swap::NotDone),
            set => set?,
        }
    }
    if (new.uid(), new.gid()) != (old.uid(), old.gid()) || attributes(&file) != Some(old_attributes)
    {
        return Ok(Swap::NotDone);
    }
    file.write_all(bytes)?;
    // Before the swap, after which other programs can write to the file. A new name does not
    // change its time.
    let modified = time_of(file.metadata());
    wait(&file)?; // or the swap could get to the disk before the text
    // Not earlier: until here, another program can still change the file.
    check(path, expected, read_fingerprint)?;
    match fs::rename(&temp.0, &target) {
        Err(e) if NO_NEW_FILE.contains(&e.kind()) => return Ok(Swap::NotDone),
        renamed => renamed?,
    }
    // Without these waits, a power cut right after the save can bring the old text back. They come
    // in this order and while `old_file` is still open. The file is waited for even if that fails
    // for a folder, or FAT could lose both texts (ADR-0264).
    let folders_waited = wait_for_folders(&target, &wait);
    wait(&file)?;
    folders_waited?;
    Ok(Swap::Done(modified))
}

/// The extended attributes of a file by their names.
#[cfg(target_os = "linux")]
type Extended = BTreeMap<Vec<u8>, Vec<u8>>;

/// Whether `file` is encrypted, and its extended attributes, each with its value: access
/// lists, tags, security labels and the like, and for root also `trusted.*`. `None` if any of
/// this cannot be read, or if a save does not swap on this type of drive (ADR-0235, ADR-0241).
#[cfg(target_os = "linux")]
fn attributes(file: &File) -> Option<(bool, Extended)> {
    use rustix::fs::{AtFlags, StatxFlags, fgetxattr, flistxattr, fstatfs, statx};
    // The file systems on which a save may swap, by their numbers in `statfs`. What their lists
    // of attributes leave out is asked for below, or may be lost (ADR-0241). On others, a file
    // may have more, such as access rights from Windows (#407). Try one before you add it.
    const SWAPS: [u32; 9] = [
        0xef53,      // ext2, ext3 and ext4
        0x9123_683e, // btrfs
        0x5846_5342, // xfs
        0xf2f5_2010, // f2fs
        0xca45_1a4e, // bcachefs
        0x4d44,      // FAT
        0x2011_bab0, // exFAT
        0x0102_1994, // tmpfs
        0x794c_7630, // overlayfs
    ];

    let mut buffer = vec![0; 65536]; // Linux allows no longer list and no longer value
    fstatfs(file)
        .ok()
        .filter(|system| SWAPS.contains(&(system.f_type as u32)))?;
    // Encryption is not an extended attribute (#498). The types above that can encrypt single
    // files report the mark. Others may not, so look that up before you add one.
    let encrypted = is_encrypted(statx(file, "", AtFlags::EMPTY_PATH, StatxFlags::empty()))?;
    let len = flistxattr(file, &mut buffer).ok()?;
    let names = buffer[..len].to_vec();
    let list = names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| {
            let len = fgetxattr(file, name, &mut buffer).ok()?;
            Some((name.to_vec(), buffer[..len].to_vec()))
        })
        .collect::<Option<_>>()?;
    Some((encrypted, list))
}

/// Whether a file is encrypted, by the `answer` of `statx` about it. `None` if that is an error.
#[cfg(target_os = "linux")]
fn is_encrypted(answer: rustix::io::Result<rustix::fs::Statx>) -> Option<bool> {
    let marks = answer.ok()?.stx_attributes;
    Some(marks.contains(rustix::fs::StatxAttributes::ENCRYPTED))
}

/// The same for Windows, where a function of the system swaps the files. It gives the new one
/// the access rights, the creation time and the extra streams of the old one (ADR-0262).
#[cfg(windows)]
fn swap_in(
    path: &Path,
    bytes: &[u8],
    expected: Option<Expected>,
    wait: impl Fn(&File) -> io::Result<()>,
) -> Result<Swap, NotSaved> {
    swap_in_with(path, bytes, expected, wait, winsafe::ReplaceFile)
}

/// [`swap_in`] with the swap itself passed in, so that a test can let it fail. `replace` gets
/// the paths of the old file and of the new one, and the path at which it leaves the old one.
/// Without the last, a swap that stops halfway would lose the old file.
#[cfg(windows)]
fn swap_in_with(
    path: &Path,
    bytes: &[u8],
    expected: Option<Expected>,
    wait: impl Fn(&File) -> io::Result<()>,
    mut replace: impl FnMut(&str, &str, Option<&str>, co::REPLACEFILE) -> SysResult<()>,
) -> Result<Swap, NotSaved> {
    use co::{ERROR, REPLACEFILE};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    // Only a new file or the swap is refused with these, and the old file can still be written
    // into: the folder is protected, the longer name is too long, or another program has just
    // opened one of the two files. After any other error, such as a full or a failing disk, the
    // old text must not be emptied.
    const REFUSED: [ERROR; 7] = [
        ERROR::ACCESS_DENIED,
        ERROR::INVALID_NAME,
        ERROR::FILENAME_EXCED_RANGE,
        ERROR::SHARING_VIOLATION,
        ERROR::UNABLE_TO_REMOVE_REPLACED,
        ERROR::UNABLE_TO_MOVE_REPLACEMENT,
        ERROR::UNABLE_TO_MOVE_REPLACEMENT_2,
    ];
    let is_refusal = |e: &io::Error| {
        let mut codes = REFUSED.iter().map(|code| code.raw() as i32);
        codes.any(|code| e.raw_os_error() == Some(code))
    };

    let Some((target, attributes)) = replaceable(path) else {
        return Ok(Swap::NotDone);
    };
    // Until the swap, the new file has the access rights that the folder gives it. More people
    // may read it then than the old one, so nobody else can read it while it is written.
    let mut options = File::options();
    options.attributes(attributes);
    options.share_mode(co::FILE_SHARE::DELETE.raw()); // `may_delete` needs that
    let (temp, mut file) = match new_file_beside(Path::new(&target), &mut options) {
        Err(e) if is_refusal(&e) => return Ok(Swap::NotDone),
        created => created?,
    };
    // The attributes differ if the folder compresses every new file, for example, and the old
    // one is not compressed. The old file can also have rights of its own that let the user
    // delete it, but not the new one. Then that one stays, so it must not get the text.
    if file.metadata()?.file_attributes() != attributes || !may_delete(&temp.0) {
        return Ok(Swap::NotDone);
    }
    file.write_all(bytes)?;
    wait(&file)?; // or the swap could get to the drive before the text
    drop(file); // or Windows would not swap it
    // Only now is the time sure to be the final one. The new file still has its own name.
    let modified = time_of(fs::metadata(&temp.0));

    let backup = temp.0.with_extension("old");
    let [new, old] = [&temp.0, &backup].map(|path| path.to_string_lossy());
    let from_code = |code: ERROR| io::Error::from_raw_os_error(code.raw() as i32);
    // Until the swap, also between two tries, another program can change the file (ADR-0271).
    let mut looked = Ok(());
    let Err(error) = while_others_look(|| {
        looked = check(path, expected, read_fingerprint);
        if looked.is_err() {
            return Err(io::Error::other("the file has changed")); // ends the tries
        }
        replace(&target, &new, Some(&old), REPLACEFILE::default()).map_err(from_code)
    }) else {
        // The save has worked, even if the old file cannot be deleted.
        drop(TempFile(backup));
        // Without this wait, a power cut right after the save can bring the old text back.
        let wait_for_swap = || wait(&File::options().write(true).open(&target)?);
        return match while_others_look(wait_for_swap) {
            // Another program has the new file open and lets nobody write to it, but only who may
            // write can wait. The text is in the file, so that is no error (ADR-0262).
            Err(e) if is_refusal(&e) => Ok(Swap::Done(modified)),
            waited => Ok(waited.map(|()| Swap::Done(modified))?),
        };
    };
    // Windows renames the old file first and can stop right after that. So give the old file
    // its name back, unless another program has made a file there by now.
    let give_back = || winsafe::MoveFile(&old, &target).map_err(from_code);
    let name = |path: &Path| {
        let name = path.file_name().unwrap_or_default().display().to_string();
        crate::text::isolated(name.into()).into_owned()
    };
    if backup.exists() && while_others_look(give_back).is_err() {
        let message = format!("{error}. The old text is now in {}", name(&backup));
        return Err(io::Error::other(message).into());
    }
    // The new file takes up room that the text may need in the old one, or in the next new one.
    // Emptying it frees that even while another program has it open and lets nobody delete it.
    let emptied = while_others_look(|| File::create(&temp.0).map(drop));
    looked?;
    if !is_refusal(&error) {
        return Err(error.into());
    }
    // If that program does not let others write either, the old text has to stay (ADR-0272).
    emptied.map(|()| Swap::NotDone).map_err(|e| {
        let message = format!("{e}. The new text may still be in {}", name(&temp.0));
        io::Error::other(message).into()
    })
}

/// Whether the user has the right to delete the file at `path`. An administrator may be able to
/// delete it without that right, but Windows does not swap it then.
#[cfg(windows)]
fn may_delete(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;

    let delete = co::ACCESS_RIGHTS::DELETE.raw();
    File::options().access_mode(delete).open(path).is_ok()
}

/// The file behind `path`, with all links followed, and its attributes. `None` if a new file in
/// its place would lose something, or if this cannot be found out (ADR-0262).
#[cfg(windows)]
fn replaceable(path: &Path) -> Option<(String, u32)> {
    use co::FILE_ATTRIBUTE;

    let target = path.canonicalize().ok()?.into_os_string();
    let target = target.into_string().ok()?;
    let root = winsafe::GetVolumePathName(&target).ok()?;
    let (mut name, mut marks) = (String::new(), co::FILE_VOL::default());
    let root = Some(root.as_str());
    winsafe::GetVolumeInformation(root, None, None, None, Some(&mut marks), Some(&mut name))
        .ok()?;
    let is_known = is_ntfs_here(&name, marks, winsafe::GetDriveType(root));
    if !is_known || !may_delete(target.as_ref()) {
        return None;
    }
    // It is shared with nobody, so this fails if another program has the file open. After a
    // swap, that program would go on with the old one. It also fails if the user may not write
    // to the file, and replacing it might not need that right.
    let file = winsafe::File::open(&target, winsafe::FileAccess::ExistingRW).ok()?;
    let file = file.hfile().GetFileInformationByHandle().ok()?;
    let attributes = file.dwFileAttributes;
    // Any other attribute says that there is more to the file, for example that it is
    // compressed or stored elsewhere. An encrypted file may be open to more users than a new
    // one, which is encrypted for the user who saves.
    let usual = FILE_ATTRIBUTE::NORMAL
        | FILE_ATTRIBUTE::ARCHIVE
        | FILE_ATTRIBUTE::HIDDEN
        | FILE_ATTRIBUTE::SYSTEM
        | FILE_ATTRIBUTE::NOT_CONTENT_INDEXED;
    // With a second name (a hard link), the other one would keep the old text.
    let only_name = file.nNumberOfLinks == 1;
    if !only_name || attributes.has(!usual) {
        return None;
    }
    // Every new file has the mark for backup programs that it has changed. The old one may lack
    // it, and writing into it would set it.
    let attributes = attributes & !FILE_ATTRIBUTE::NORMAL | FILE_ATTRIBUTE::ARCHIVE;
    Some((target, attributes.raw()))
}

/// Whether a drive is an NTFS drive in or at this computer, by what Windows says about it. The
/// name is not enough, because a server can call its drive NTFS too, even one that runs Linux.
/// So can a program that provides a drive, but by default such a drive has no journal of all
/// changes. The journal is not enough either, because ReFS has one too.
#[cfg(windows)]
fn is_ntfs_here(name: &str, marks: co::FILE_VOL, kind: co::DRIVE) -> bool {
    let has_journal = marks.has(co::FILE_VOL::SUPPORTS_USN_JOURNAL);
    let is_here = [co::DRIVE::FIXED, co::DRIVE::REMOVABLE].contains(&kind);
    name == "NTFS" && has_journal && is_here
}

/// Always [`Swap::NotDone`]. On macOS a new file would lose tags and access rights, and the
/// standard library does not show them (ADR-0236).
#[cfg(not(any(target_os = "linux", windows)))]
fn swap_in(
    _: &Path,
    _: &[u8],
    _: Option<Expected>,
    _: impl Fn(&File) -> io::Result<()>,
) -> Result<Swap, NotSaved> {
    Ok(Swap::NotDone)
}

/// The path of a file that is removed when this goes out of scope. After it was renamed,
/// there is nothing left to remove.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = while_others_look(|| fs::remove_file(&self.0));
    }
}

/// Try `change` again for half a second as long as Windows refuses it because another program
/// has the file open. Some programs open every new file for a moment, such as a virus scanner.
fn while_others_look(mut change: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..20 {
        match change() {
            Err(e) if is_open_elsewhere(&e) => thread::sleep(Duration::from_millis(25)),
            done => return done,
        }
    }
    change()
}

/// Whether `error` is ERROR_SHARING_VIOLATION from Windows. Other systems rename and delete a
/// file that is open.
fn is_open_elsewhere(error: &io::Error) -> bool {
    error.raw_os_error() == Some(32)
}

/// Create an empty file that is to take the place of `path`. It is in the same folder,
/// because a file can only be renamed in one step within one file system. Its name has a
/// random number, so that two saves at the same time do not share it. If there is
/// anything under that name, even a link, this fails.
fn new_file_beside(path: &Path, options: &mut OpenOptions) -> io::Result<(TempFile, File)> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{:x}.tmp", RandomState::new().hash_one(())));
    let temp = path.with_file_name(name);
    let file = options.write(true).create_new(true).open(&temp)?;
    Ok((TempFile(temp), file))
}

/// Write `bytes` to `file` and wait until they are on the disk. Without the wait, a rename that
/// follows could get there before them, and nobody would hear that a network drive is full.
fn write_to_disk(mut file: File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    wait_for_disk(&file)
}

/// Wait until what was done to `file`, which can be a folder, is on the disk, unless the system
/// cannot wait for it (ADR-0269).
fn wait_for_disk(file: &File) -> io::Result<()> {
    waited(file.sync_all(), || ordinary_wait(file))
}

/// Whether the text is on the disk, if `strict` is what `sync_all` said. The `ordinary` wait
/// is asked for only if the system refused the strict one, because after a real error it could
/// succeed although the text is lost (ADR-0270).
fn waited(strict: io::Result<()>, ordinary: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    match strict {
        Err(e) if cannot_wait(&e) => match ordinary() {
            // Not `cannot_wait`, which lets EINVAL pass too. Here that can mean that a server
            // did not take the text.
            Err(e) if e.kind() == io::ErrorKind::Unsupported => Ok(()),
            answer => answer,
        },
        answer => answer,
    }
}

/// The ordinary wait of macOS. Network drives that refuse `sync_all`, which is stricter there,
/// know this one and say if they are full (ADR-0270).
#[cfg(target_os = "macos")]
fn ordinary_wait(file: &File) -> io::Result<()> {
    Ok(rustix::fs::fsync(file)?)
}

/// Always `Ok`. Only macOS has a second way to wait.
#[cfg(not(target_os = "macos"))]
fn ordinary_wait(_file: &File) -> io::Result<()> {
    Ok(())
}

/// Whether `error`, from `sync_all`, only says that the system cannot wait for this file. Any
/// other error means that the text may not be on the disk.
fn cannot_wait(error: &io::Error) -> bool {
    use io::ErrorKind::{InvalidInput, Unsupported};
    // Rust has no kind for the answers of some network drives: ERROR_INVALID_FUNCTION and
    // ERROR_NOT_SUPPORTED on Windows, ENOTTY on macOS.
    let others: &[i32] = if cfg!(windows) { &[1, 50] } else { &[25] };
    // Pipes and `/proc` on Linux, and Windows shares on macOS.
    matches!(error.kind(), InvalidInput | Unsupported)
        || error
            .raw_os_error()
            .is_some_and(|code| others.contains(&code))
}

/// The command that asks the system to open `url` in the user's browser, or `None`
/// if it is not a [safe URL](is_safe_external_url). The app itself never uses the
/// network (ADR-0009).
///
/// * **Windows:** `rundll32 url.dll,FileProtocolHandler <url>`
/// * **macOS:** `open <url>`
/// * **Linux and others:** `xdg-open <url>`
///
/// Separate from [`open_external`], so that it can be tested without starting
/// anything.
fn opener_argv(url: &str) -> Option<(&'static str, Vec<String>)> {
    if !is_safe_external_url(url) {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        Some((
            "rundll32.exe",
            vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        ))
    }
    #[cfg(target_os = "macos")]
    {
        Some(("open", vec![url.to_string()]))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Some(("xdg-open", vec![url.to_string()]))
    }
}

/// Open `url` in the user's browser, for the links in the About dialog (#40).
/// Anything but a [safe URL](is_safe_external_url) is refused, so it never reaches
/// the system. This does not wait for the browser, so a slow one does not hold up
/// the editor.
pub fn open_external(url: &str) -> Result<(), String> {
    open_external_with(url, spawn_detached)
}

/// [`open_external`] with the start of the program passed in, so that a test can
/// check the rest without opening a browser.
fn open_external_with(
    url: &str,
    spawn: impl FnOnce(&str, &[String]) -> Result<(), String>,
) -> Result<(), String> {
    let (program, args) =
        opener_argv(url).ok_or_else(|| format!("Refusing to open unsafe URL: {url}"))?;
    spawn(program, &args)
}

/// Start `program` without waiting for it, so a slow browser does not hold up the
/// editor. Returns an error if it cannot be started. Separate from
/// [`open_external`], so that a test can run a harmless command.
///
/// A separate thread waits for the program to end. Without that, every opened
/// link would leave a dead process (a zombie) behind on Unix until the app closes.
/// The programs that open links end almost at once, so the thread does too.
fn spawn_detached(program: &str, args: &[String]) -> Result<(), String> {
    let child = std::process::Command::new(program)
        .args(args)
        .spawn()
        .map_err(|e| format!("Failed to open link: {e}"))?;
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::time::SystemTime;
    use tempfile::tempdir;

    /// Save over whatever is at `path`.
    fn write_file_bytes(path: &Path, bytes: &[u8]) -> Result<(), NotSaved> {
        super::write_file_bytes(path, bytes, None).map(drop)
    }

    #[test]
    fn atomic_write_then_read_roundtrip_and_creates_dirs() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("cfg").join("preferences.json");
        write_file_atomic(&path, "{\"v\":1}").expect("write");
        assert_eq!(read_file(&path).expect("read"), "{\"v\":1}");
    }

    #[test]
    fn atomic_write_reports_an_error_when_the_temp_file_cannot_be_created() {
        // The name is as long as a name may be, so there is none for the temporary file,
        // whose name is longer.
        let dir = tempdir().expect("tempdir");
        assert!(write_file_atomic(&dir.path().join("a".repeat(255)), "data").is_err());
    }

    #[test]
    fn atomic_write_overwrites_and_leaves_no_temp() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        write_file_atomic(&path, "first").expect("w1");
        write_file_atomic(&path, "second").expect("w2");
        assert_eq!(read_file(&path).expect("read"), "second");
        // The temporary file was renamed and is gone.
        assert_eq!(names_in(dir.path()), ["preferences.json"]);
    }

    #[test]
    fn atomic_write_replaces_the_old_file_and_never_writes_into_it() {
        // Writing into the old file would leave half a file after a crash (#96). A
        // second name for it shows that it still holds the old content.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        let old = dir.path().join("old.json");
        fs::write(&path, "old").expect("seed file");
        fs::hard_link(&path, &old).expect("second name");
        write_file_atomic(&path, "new").expect("write");
        assert_eq!(read_file(&path).expect("read"), "new");
        assert_eq!(read_file(&old).expect("read"), "old");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_keeps_a_link_and_replaces_the_file_behind_it() {
        // Regression (#423): the new file took the place of the link.
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempdir().expect("tempdir");
        let (links, real) = (dir.path().join("links"), dir.path().join("real"));
        fs::create_dir(&links).expect("create a folder");
        fs::create_dir(&real).expect("create a folder");
        let file = real.join("p.json");
        let (first, second) = (dir.path().join("first"), links.join("second"));
        // Each link counts from its own folder.
        symlink("links/second", &first).expect("link to the second link");
        symlink("../real/p.json", &second).expect("link to the file");

        // There is no file at the end yet.
        write_file_atomic(&first, "old").expect("make the file through the links");
        let mut old = File::open(&file).expect("open it");
        // The new file has to be made beside the file, which can be on another drive than the
        // link. So the folder of the link is closed. Root may write there all the same.
        let lock = |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode));
        lock(0o555).expect("close the folder");
        write_file_atomic(&first, "new").expect("write");
        lock(0o755).expect("open the folder");

        assert_eq!(fs::read_to_string(&file).expect("read"), "new");
        let mut kept = String::new();
        old.read_to_string(&mut kept).expect("read the old file");
        assert_eq!(kept, "old", "written into the old file");
        let to = |link| fs::read_link(link).expect("a link");
        assert_eq!(to(&first), Path::new("links/second"));
        assert_eq!(to(&second), Path::new("../real/p.json"));
        assert_eq!(names_in(dir.path()), ["first", "links", "real"]);
        assert_eq!(names_in(&links), ["second"]);
        assert_eq!(names_in(&real), ["p.json"]);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_replaces_a_read_only_file_that_is_no_link() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("p.json");
        fs::write(&path, "old").expect("seed the file");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("lock it");
        write_file_atomic(&path, "new").expect("write");
        assert_eq!(fs::read_to_string(&path).expect("read"), "new");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_fails_for_a_link_that_leads_to_no_file_it_may_write() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempdir().expect("tempdir");
        let at = |name: &str| dir.path().join(name);
        fs::write(at("locked"), "old").expect("seed the file");
        fs::set_permissions(at("locked"), fs::Permissions::from_mode(0o444)).expect("lock it");
        let made = std::process::Command::new("mkfifo")
            .arg(at("pipe"))
            .status();
        assert!(made.expect("run mkfifo").success());
        for (link, to) in [("a", "locked"), ("b", "pipe"), ("c", "d"), ("d", "c")] {
            symlink(to, at(link)).expect("a link");
        }
        // Root may write to a read-only file.
        let may_write = File::options().write(true).open(at("locked")).is_ok();
        for link in ["a", "b", "c"].iter().skip(usize::from(may_write)) {
            // Opening the pipe would wait for a reader for ever.
            let (path, (done, result)) = (at(link), std::sync::mpsc::channel());
            thread::spawn(move || done.send(write_file_atomic(&path, "new")));
            let result = result.recv_timeout(Duration::from_secs(10));
            assert!(result.expect("the write does not end").is_err(), "{link}");
            assert!(at(link).is_symlink(), "{link}");
        }
        if !may_write {
            assert_eq!(fs::read_to_string(at("locked")).expect("read"), "old");
        }
        assert!(!at("pipe").is_file(), "the pipe was replaced");
        assert_eq!(names_in(dir.path()), ["a", "b", "c", "d", "locked", "pipe"]);
    }

    #[test]
    fn atomic_write_over_a_directory_errors_and_keeps_no_temp() {
        // A folder at `path` makes the rename fail. That must give an error, no
        // panic, and leave no temporary file.
        let dir = tempdir().expect("tempdir");
        let target = dir.path().join("preferences.json");
        fs::create_dir(&target).expect("make target a dir");
        assert!(write_file_atomic(&target, "data").is_err());
        assert_eq!(names_in(dir.path()), ["preferences.json"]);
    }

    #[test]
    fn read_missing_errors() {
        let dir = tempdir().expect("tempdir");
        assert!(read_file(&dir.path().join("nope.txt")).is_err());
    }

    #[test]
    fn read_file_as_utf8_still_errors_on_non_utf8() {
        // Text that is not UTF-8 stays an error here, because this reads the
        // preferences. Documents are read as bytes.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("binary.bin");
        fs::write(&path, [0xFF, 0xFE, 0x00, 0x01]).expect("write bytes");
        assert!(read_file(&path).is_err());
    }

    #[test]
    fn read_file_bytes_reads_arbitrary_bytes_back_never_errors_on_content() {
        // A binary file must open (#59). So reading its bytes returns them as they
        // are, where `read_file` would give an error.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("binary.bin");
        let bytes = [0xFF, 0xFE, 0x00, 0x01, 0x80, 0x9F];
        fs::write(&path, bytes).expect("write bytes");
        assert_eq!(read_file_bytes(&path).expect("read bytes").1, bytes);
    }

    #[test]
    fn read_file_bytes_still_errors_on_io_failure() {
        // A missing file and a folder are errors. The content never is.
        let dir = tempdir().expect("tempdir");
        assert!(read_file_bytes(&dir.path().join("nope.bin")).is_err());
        assert!(read_file_bytes(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_read_with_its_own_time_although_another_takes_its_place_all_the_time() {
        // Regression (#384): the tab remembered the time of one version with the hash of the
        // other. Then the other one was never noticed, and a save overwrote it.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let swap_in = |version: u64| {
            let new = dir.path().join("new.txt");
            fs::write(&new, format!("count {version}")).expect("a new version");
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(version);
            let file = File::options().write(true).open(&new).expect("open it");
            file.set_modified(time).expect("set its time");
            fs::rename(&new, &path).expect("put it in place");
        };
        swap_in(0);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                for version in 0..3000 {
                    swap_in(version % 2);
                }
            });
            while !writer.is_finished() {
                let (disk, bytes) = read_file_bytes(&path).expect("read a version");
                let time = disk
                    .modified
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
                let version = time.expect("a time").as_secs();
                assert_eq!(bytes, format!("count {version}").as_bytes());
                assert_eq!((disk.len, disk.hash), (7, hash_bytes(&bytes)));
            }
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_size_of_a_file_is_the_one_from_before_the_read() {
        // A line can be added while the file is read, and the time need not change with it. If
        // the size counted that line, a later look would find nothing new. The system says 0
        // for this file, so the two sizes differ here without another program.
        let (disk, bytes) = read_file_bytes(Path::new("/proc/version")).expect("read it");
        assert_eq!((disk.len, bytes.is_empty()), (0, false));
    }

    #[test]
    fn write_file_bytes_roundtrips_and_creates_dirs() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("doc.txt");
        let bytes = *b"\xEF\xBB\xBFhi\r\n\xFF"; // UTF-8 BOM + "hi" + a Windows line ending + junk
        write_file_bytes(&path, &bytes).expect("write");
        assert_eq!(fs::read(&path).expect("raw"), bytes);
    }

    #[test]
    fn a_save_gives_back_what_is_in_the_file_after_it() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        // A new file, then one that is replaced, then one that is written into.
        for text in ["new", "newer"] {
            let disk = super::write_file_bytes(&path, text.as_bytes(), None).expect("save");
            let found = read_fingerprint(&path).expect("read");
            assert_eq!((disk.len, disk.hash), (found.len, found.hash));
            assert!(disk.modified.is_some(), "{text}");
            // Windows can change the time when the file is closed.
            assert!(cfg!(windows) || disk.modified == found.modified, "{text}");
        }
        fs::hard_link(&path, dir.path().join("b.txt")).expect("a second name");
        let disk = super::write_file_bytes(&path, b"in place", None).expect("save");
        let found = read_fingerprint(&path).expect("read");
        assert_eq!((disk.len, disk.hash), (found.len, found.hash));
        assert!(disk.modified.is_some());
        assert!(cfg!(windows) || disk.modified == found.modified);
    }

    /// Another program writes a text of the same size into the file at `path`. The time that
    /// it gets is this one, which is not that of any save.
    #[cfg(unix)]
    fn another_program_writes(path: &Path) -> io::Result<()> {
        fs::write(path, "hers")?;
        let file = File::options().write(true).open(path)?;
        file.set_modified(SystemTime::UNIX_EPOCH)
    }

    #[test]
    fn a_save_into_an_old_file_that_fails_says_that_only_a_part_is_there() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let full = |_: &File| Err(io::ErrorKind::StorageFull.into());
        // There is no old file at first, so there is nothing to cut off.
        let new = write_into(&path, b"new", full);
        assert!(matches!(new, Err(NotSaved::Failed(_))), "{new:?}");
        let broken = |_: &File| Err(io::Error::other("it broke"));
        type Wait = fn(&File) -> io::Result<()>;
        let waits: [(Wait, &str); 2] = [(full, "The disk is full"), (broken, "it broke")];
        for (wait, expected) in waits {
            let failed = write_into(&path, b"longer", wait);
            let Err(NotSaved::Partly { message, what }) = failed else {
                panic!("the old file was written into: {failed:?}");
            };
            assert!(message.starts_with("Failed to save file: "), "{message}");
            assert_eq!(what, expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_save_into_a_file_gives_its_time_from_before_the_wait_for_the_drive() {
        // Regression (#500): what another program wrote meanwhile passed for the save.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        fs::write(&path, "old").expect("seed the file");
        let wait = |_: &File| another_program_writes(&path);
        let time = write_into(&path, b"mine", wait).expect("save");
        assert_eq!(fs::read(&path).expect("read"), b"hers");
        assert!(time.is_some_and(|time| time != SystemTime::UNIX_EPOCH));
    }

    #[test]
    fn the_same_bytes_have_the_same_hash_and_others_another() {
        // So a file that was only touched is not taken for a changed one.
        assert_eq!(hash_bytes(b"hello"), hash_bytes(&Vec::from("hello")));
        assert_ne!(hash_bytes(b"hello"), hash_bytes(b"jello"));
        assert_ne!(hash_bytes(b"hello"), hash_bytes(b"hello\0"));
    }

    #[test]
    fn write_file_bytes_reports_an_error_when_a_parent_cannot_be_created() {
        let dir = tempdir().expect("tempdir");
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "x").expect("seed a file");
        let path = blocked.join("nested").join("child.bin");
        assert!(write_file_bytes(&path, b"data").is_err());
    }

    #[test]
    fn write_file_bytes_reports_an_error_when_the_write_itself_fails() {
        // The folder exists, so none has to be created, but `path` is itself a
        // folder. Writing to it must give an error, not a panic.
        let dir = tempdir().expect("tempdir");
        assert!(write_file_bytes(dir.path(), b"data").is_err());
    }

    /// The names of everything in the folder `dir`, to see that nothing is left behind.
    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("list the folder")
            .map(|entry| entry.expect("an entry").file_name().into_string())
            .map(|name| name.expect("a UTF-8 name"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn saving_over_a_file_leaves_only_the_new_text() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        fs::write(&path, "a long old text").expect("seed the file");
        write_file_bytes(&path, b"new\r\n").expect("save");
        assert_eq!(fs::read(&path).expect("read"), b"new\r\n");
        assert_eq!(names_in(dir.path()), ["a.txt"]);
    }

    #[test]
    fn a_save_leaves_a_file_alone_that_is_not_the_expected_one() {
        // Regression (#211): the text of the other program was gone. A file with a second name
        // is written into, and any other one is replaced (ADR-0236).
        for has_second_name in [false, true] {
            let dir = tempdir().expect("tempdir");
            let (folder, other) = (dir.path().join("folder"), dir.path().join("other"));
            let path = folder.join("a.txt");
            fs::create_dir(&folder).expect("make the folder");
            fs::write(&path, "old").expect("seed the file");
            if has_second_name {
                fs::hard_link(&path, &other).expect("give it a second name");
            }
            let old = read_fingerprint(&path).expect("read it");
            let deleted = Expected {
                look: Err(io::ErrorKind::NotFound),
                hash: Some(old.hash),
            };
            let save = |expected| super::write_file_bytes(&path, b"mine", Some(expected)).map(drop);
            fs::write(&path, "theirs").expect("another program writes it");
            let theirs = read_fingerprint(&path);
            for expected in [old.into(), deleted] {
                assert_eq!(save(expected), Err(NotSaved::Changed(theirs)));
            }
            assert_eq!(fs::read(&path).expect("read"), b"theirs");
            assert_eq!(names_in(&folder), ["a.txt"]);

            // The folder gets another name, and the old one is not made again.
            let moved = dir.path().join("moved");
            fs::rename(&folder, &moved).expect("another program moves the folder");
            let not_there = read_fingerprint(&path);
            assert_eq!(not_there, Err(deleted.look));
            assert_eq!(save(old.into()), Err(NotSaved::Changed(not_there)));
            assert!(!folder.exists());
            assert_eq!(save(deleted), Ok(()), "the user knows that it is gone");
            assert_eq!(fs::read(&path).expect("read"), b"mine");
            assert_eq!(fs::read(moved.join("a.txt")).expect("read"), b"theirs");
        }
    }

    #[test]
    fn a_save_reads_the_file_only_if_a_look_shows_something_else() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let save = |expected| super::write_file_bytes(&path, b"new", Some(expected)).map(drop);
        fs::write(&path, "old").expect("seed the file");
        let old = Expected::from(read_fingerprint(&path).expect("read it"));
        // Some drives round the time or change it later. The content is still the same.
        let look = Ok((Some(SystemTime::UNIX_EPOCH), 3));
        assert_eq!(save(Expected { look, ..old }), Ok(()));
        // Only a read could show that this is another content.
        let new = Expected::from(read_fingerprint(&path).expect("read it"));
        assert_eq!(
            save(Expected {
                hash: Some(0),
                ..new
            }),
            Ok(())
        );
    }

    #[test]
    fn a_change_while_a_save_reads_the_file_is_noticed() {
        // A large file on a slow drive takes a while to read, and another program goes on.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        fs::write(&path, "old").expect("seed the file");
        let old = read_fingerprint(&path).expect("read it");
        let touch = |second| {
            let file = File::options().write(true).open(&path).expect("open it");
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(second);
            file.set_modified(time).expect("set its time");
        };
        let reads = Cell::new(0);
        // Check the file, and let another program do this right after each read of it.
        let check_while = |expected, change: &dyn Fn(u64)| {
            reads.set(0);
            check(&path, Some(expected), |path| {
                let found = read_fingerprint(path);
                reads.set(reads.get() + 1);
                assert!(reads.get() < 10, "it goes on for ever");
                change(reads.get());
                found
            })
        };
        touch(0);
        // The file is touched once more, and then it is quiet.
        let saved = check_while(old.into(), &|read| touch(read.min(1)));
        assert_eq!((saved, reads.get()), (Ok(()), 2));
        // It never gets quiet. The user hears of it, and the save does not go on for ever.
        let failed = check_while(old.into(), &|read| touch(read + 1));
        assert!(matches!(failed, Err(NotSaved::Failed(_))), "{failed:?}");
        assert_eq!(reads.get(), 3);
        // The other program writes something else.
        let changed = check_while(old.into(), &|read| {
            if read == 1 {
                fs::write(&path, "theirs").expect("write it");
            }
        });
        assert_eq!(changed, Err(NotSaved::Changed(read_fingerprint(&path))));

        // The user knows that the file is gone. It was back for a moment.
        let gone = Expected {
            look: Err(io::ErrorKind::NotFound),
            hash: Some(old.hash),
        };
        let deleted = check(&path, Some(gone), |path| {
            fs::remove_file(path).expect("delete it");
            read_fingerprint(path)
        });
        assert_eq!(deleted, Ok(()));
    }

    /// The numbers are those of the system that runs the test. One that means a refusal on
    /// another system is a real error here. Those are the last ones of each list.
    #[test]
    fn a_save_fails_unless_the_system_only_cannot_wait() {
        // Not for this file; full (twice), over the quota, broken, connection lost (twice);
        // the place on the disk is not found.
        #[cfg(windows)]
        let (refused, failed) = ([1, 50, 87], [112, 39, 1295, 1117, 59, 64, 25]);
        // ENOTTY, EINVAL, ENOTSUP, EOPNOTSUPP; ENOSPC, EDQUOT, EIO, ETIMEDOUT, ESTALE; EPERM,
        // ENETDOWN.
        #[cfg(target_os = "macos")]
        let (refused, failed) = ([25, 22, 45, 102], [28, 69, 5, 60, 70, 1, 50]);
        // EINVAL, ENOSYS, EOPNOTSUPP; ENOSPC, EDQUOT, EIO, ETIMEDOUT, ESTALE, EROFS; EPERM.
        #[cfg(not(any(windows, target_os = "macos")))]
        let (refused, failed) = ([22, 38, 95], [28, 122, 5, 110, 116, 30, 1]);
        for (codes, expected) in [(&refused[..], true), (&failed[..], false)] {
            for code in codes {
                let error = io::Error::from_raw_os_error(*code);
                assert_eq!(cannot_wait(&error), expected, "{error}");
            }
        }
    }

    #[test]
    fn a_change_is_tried_again_only_while_another_program_has_the_file_open() {
        const OPEN_ELSEWHERE: i32 = 32;
        const DISK_FULL: i32 = 112;
        // The error of each try, and the one that comes out.
        for (errors, expected) in [
            (vec![], None),
            (vec![OPEN_ELSEWHERE; 2], None),
            (vec![OPEN_ELSEWHERE, DISK_FULL], Some(DISK_FULL)),
            (vec![OPEN_ELSEWHERE; 21], Some(OPEN_ELSEWHERE)),
        ] {
            let mut left = errors.into_iter();
            let done = while_others_look(|| {
                let error = left.next().map(io::Error::from_raw_os_error);
                error.map_or(Ok(()), Err)
            });
            assert_eq!(done.err().and_then(|e| e.raw_os_error()), expected);
            assert_eq!(left.next(), None, "a try is missing");
        }
    }

    /// The two waits are only answers here, so this runs on every system. A drive on which
    /// macOS gives them needs a server.
    #[test]
    fn the_ordinary_wait_decides_only_if_the_strict_one_is_refused() {
        use io::ErrorKind::{InvalidInput, StorageFull, Unsupported};
        let cases = [
            // The strict wait, the ordinary one, and what the save says.
            (Err(InvalidInput), Ok(()), Ok(())),
            (Err(Unsupported), Err(StorageFull), Err(StorageFull)),
            (Err(Unsupported), Err(InvalidInput), Err(InvalidInput)),
            (Err(Unsupported), Err(Unsupported), Ok(())),
            (Err(StorageFull), Ok(()), Err(StorageFull)),
            (Ok(()), Err(StorageFull), Ok(())),
        ];
        for (strict, ordinary, expected) in cases {
            let answer = |wait: Result<(), io::ErrorKind>| wait.map_err(io::Error::from);
            let said = waited(answer(strict), || answer(ordinary)).map_err(|e| e.kind());
            assert_eq!(said, expected, "{strict:?}, then {ordinary:?}");
        }
    }

    /// macOS knows the ordinary wait for files, but not for pipes. For a pipe, `sync_all` would
    /// give another error than these two.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_ordinary_wait_asks_the_system() {
        use io::ErrorKind::{InvalidInput, Unsupported};
        let wait = |file| ordinary_wait(&file).map_err(|e| e.kind());
        assert_eq!(wait(tempfile::tempfile().expect("a file")), Ok(()));
        let (_reader, writer) = io::pipe().expect("a pipe");
        let answer = wait(File::from(std::os::fd::OwnedFd::from(writer)));
        // The first one until macOS 26.3, the second one since 26.4.
        let expected = [Err(Unsupported), Err(InvalidInput)];
        assert!(expected.contains(&answer), "{answer:?}");
    }

    /// How a save on Linux keeps what belongs to the old file (#216, ADR-0236).
    #[cfg(target_os = "linux")]
    mod replacing {
        use super::*;
        use rustix::fs::{AtFlags, OFlags, StatxAttributes, StatxFlags, XattrFlags};
        use rustix::fs::{getxattr, setxattr, statx};
        use rustix::io::Errno;
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, chown, symlink};
        use std::process::{Command, Output};
        use tempfile::{TempDir, tempdir_in};

        /// Like the usual `tempdir`, but always on a file system where a save can swap in a
        /// new file. In a container that builds packages, the usual folder may be on another.
        /// Then this takes `/dev/shm`, which is a tmpfs.
        fn tempdir() -> io::Result<TempDir> {
            let usual = std::env::temp_dir();
            let swaps = attributes(&File::open(&usual)?).is_some();
            tempdir_in(if swaps { &usual } else { Path::new("/dev/shm") })
        }

        /// What identifies the file at `path`. It is another one after it was replaced, and
        /// the same if the text was written into it.
        fn identity(path: &Path) -> u64 {
            fs::metadata(path).expect("metadata").ino()
        }

        /// A file with the old text. It stays open, so that a new file cannot get the
        /// number of the old one ([`identity`]) once that is gone.
        fn seed(path: &Path) -> File {
            fs::write(path, "old").expect("seed the file");
            File::open(path).expect("open it")
        }

        /// [`super::super::swap_in`], with only whether it has swapped.
        fn swap_in(
            path: &Path,
            bytes: &[u8],
            expected: Option<Expected>,
            wait: impl Fn(&File) -> io::Result<()>,
        ) -> Result<bool, NotSaved> {
            super::super::swap_in(path, bytes, expected, wait).map(|swap| swap != Swap::NotDone)
        }

        /// Where a test that was started by [`run_again`] saves to.
        const SAVE_TO: &str = "NOTEPAD_EXTRA_TEST_SAVE_TO";

        /// Run the test `name` again with a `limit`, which only a new process can have. A
        /// shell sets it first.
        fn run_again(name: &str, limit: &str, path: &Path) -> Output {
            let run = format!("{limit}; exec \"$0\" --exact io::tests::replacing::{name}");
            Command::new("sh")
                .arg("-c")
                .arg(run)
                .arg(std::env::current_exe().expect("the test program"))
                .env(SAVE_TO, path)
                .output()
                .expect("run the test again")
        }

        /// The disk is full, or the app is ended, in the middle of a save. A limit on the
        /// size of a file stands in for both: the system refuses the rest, or ends the
        /// program.
        #[test]
        fn a_save_that_ends_halfway_leaves_the_old_file_whole() {
            const NAME: &str = "a_save_that_ends_halfway_leaves_the_old_file_whole";
            const REFUSED: &str = "trap '' XFSZ";
            const ENDED: &str = "ulimit -c 0"; // and no core dump
            let save = |path: &Path, text: &str| {
                if path.ends_with("a.txt") {
                    write_file_bytes(path, text.as_bytes())
                } else {
                    Ok(write_file_atomic(path, text)?)
                }
            };
            if let Some(path) = std::env::var_os(SAVE_TO).map(PathBuf::from) {
                let text = "new text\n".repeat(1_500_000); // 13.5 MB
                let error = save(&path, &text).expect_err("the file is larger than allowed");
                let expected = io::Error::from(Errno::FBIG);
                assert_eq!(error, expected.into());
                return;
            }

            for name in ["a.txt", "preferences.json"] {
                for limit in [REFUSED, ENDED] {
                    let dir = tempdir().expect("tempdir");
                    let path = dir.path().join(name);
                    fs::write(&path, "the old text").expect("seed the file");
                    // 8 MB, in blocks of 512 bytes.
                    let output = run_again(NAME, &format!("{limit}; ulimit -f 16384"), &path);
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    assert_eq!(output.status.success(), limit == REFUSED, "{stdout}");
                    let old_text_left = fs::read(&path).expect("read") == b"the old text";
                    assert!(old_text_left, "{name}, {limit}");
                    // After an error nothing is left behind. After a crash there is the
                    // file that was being written.
                    let left = if limit == REFUSED { 1 } else { 2 };
                    assert_eq!(names_in(dir.path()).len(), left, "{name}, {limit}");

                    // What is left behind is not in the way of the next save.
                    let before = identity(&path);
                    assert_eq!(save(&path, "short"), Ok(()));
                    assert_ne!(identity(&path), before, "{name}, {limit}");
                }
            }
        }

        /// A program may only open so many files at once. At that limit, no new file can be
        /// made, or the folder cannot be opened after the swap. This stands in for a disk that
        /// fails.
        #[test]
        fn a_save_that_cannot_open_a_file_fails_and_leaves_a_whole_text() {
            const NAME: &str = "a_save_that_cannot_open_a_file_fails_and_leaves_a_whole_text";
            if let Some(path) = std::env::var_os(SAVE_TO).map(PathBuf::from) {
                let mut files: Vec<File> =
                    std::iter::from_fn(|| File::open("/dev/null").ok()).collect();
                // The old file can still be opened, and in the second case the new one too.
                let more = if path.ends_with("old") { 1 } else { 2 };
                files.truncate(files.len() - more);
                let saved = write_file_bytes(&path, b"new");
                drop(files);
                assert!(saved.is_err());
                return;
            }

            for text_left in ["old", "new"] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join(text_left);
                fs::write(&path, "old").expect("seed the file");
                let output = run_again(NAME, "ulimit -n 50", &path);
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(stdout.contains("1 passed"), "{stdout}");
                assert_eq!(fs::read_to_string(&path).expect("read"), text_left);
            }
        }

        /// Run `other` again and again until `saves`, in a second thread, is done.
        fn while_saving(other: impl Fn(), saves: impl FnOnce() + Send) {
            std::thread::scope(|scope| {
                let saving = scope.spawn(saves);
                while !saving.is_finished() {
                    other();
                }
            });
        }

        #[test]
        fn two_saves_at_once_do_not_mix() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let texts = ["a".repeat(1_000_000), "b".repeat(500_000)];
            fs::write(&path, &texts[0]).expect("seed the file");
            let save = |text: &str| write_file_bytes(&path, text.as_bytes()).expect("save");
            let read = || {
                let read = fs::read_to_string(&path).expect("read");
                assert!(texts.contains(&read), "a mix, or only a part");
            };
            while_saving(read, || {
                while_saving(
                    || save(&texts[0]),
                    || (0..100).for_each(|_| save(&texts[1])),
                );
            });
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        #[test]
        fn a_save_looks_again_if_a_link_is_changed_meanwhile() {
            // The system needs a moment for each of the folders, and the link is changed
            // meanwhile. No name can be longer than these two, so no new file can be made
            // beside them, and the save ends there. That makes it quick.
            let names = ["a", "b"].map(|letter| letter.repeat(255));
            let dir = tempdir().expect("tempdir");
            let folder = dir.path().join("folder/".repeat(50));
            fs::create_dir_all(&folder).expect("create the folders");
            for name in &names {
                File::create(folder.join(name)).expect("create the file");
            }
            let (link, other) = (folder.join("link"), folder.join("other"));
            symlink(&names[0], &link).expect("link to a file");
            let change_link = || {
                for name in &names {
                    symlink(name, &other).expect("link to a file");
                    fs::rename(&other, &link).expect("change the link");
                    // Without a pause, the link can change during each of the 100 looks.
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            };
            while_saving(change_link, || {
                for _ in 0..5_000 {
                    assert_eq!(swap_in(&link, b"", None, |_| Ok(())), Ok(false));
                }
            });
        }

        /// `/proc/self/fd` still leads to the old file when a new one has taken its place. So a
        /// save that also wrote into the file it was given would show here.
        #[test]
        fn a_save_that_swaps_leaves_the_old_file_alone() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let old = seed(&path);
            let given = format!("/proc/self/fd/{}", old.as_raw_fd());
            write_file_bytes(Path::new(&given), b"new").expect("save");
            assert_eq!(fs::read(&path).expect("read"), b"new");
            assert_eq!(fs::read(given).expect("read"), b"old");
        }

        /// `/proc/self/fd` leads to a file that is deleted, and names the path at which there
        /// is another one by now. So each time a save looks, it finds the one and opens the
        /// other.
        #[test]
        fn a_save_ends_if_it_finds_another_file_each_time_it_looks() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let deleted = seed(&path);
            fs::remove_file(&path).expect("delete the file");
            let other = dir.path().join("a.txt (deleted)");
            fs::write(&other, "old").expect("seed the other file");
            let path = PathBuf::from(format!("/proc/self/fd/{}", deleted.as_raw_fd()));
            assert!(write_file_bytes(&path, b"new").is_err());
            for path in [path, other] {
                assert_eq!(fs::read(path).expect("read"), b"old");
            }
        }

        #[test]
        fn a_new_file_with_the_old_permissions_takes_the_place_of_the_old_one() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            // A usual umask would take away the last one's right to write for all.
            for mode in [0o600, 0o640, 0o755, 0o666] {
                let _old = seed(&path);
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
                let before = identity(&path);
                write_file_bytes(&path, b"new").expect("save");
                assert_ne!(identity(&path), before);
                let after = fs::metadata(&path).expect("metadata");
                assert_eq!(after.permissions().mode() & 0o7777, mode);
                assert_eq!(fs::read(&path).expect("read"), b"new");
            }
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        #[test]
        fn a_link_stays_and_the_file_behind_it_is_replaced() {
            // `first` leads to `second`, and that to the file in another folder.
            let dir = tempdir().expect("tempdir");
            fs::create_dir(dir.path().join("real")).expect("create a folder");
            let file = dir.path().join("real").join("a.txt");
            let (first, second) = (dir.path().join("first"), dir.path().join("second"));
            symlink("second", &first).expect("link to the second link");
            symlink("real/a.txt", &second).expect("link to the file");

            // There is no file at the end yet.
            write_file_bytes(&first, b"old").expect("save a new file through the links");
            assert_eq!(fs::read(&file).expect("read"), b"old");

            let _old = File::open(&file).expect("open it");
            let before = identity(&file);
            write_file_bytes(&first, b"new").expect("save");
            assert_eq!(fs::read(&file).expect("read"), b"new");
            assert_ne!(identity(&file), before);
            assert_eq!(fs::read_link(&first).expect("a link"), Path::new("second"));
            assert_eq!(
                fs::read_link(&second).expect("a link"),
                Path::new("real/a.txt")
            );
            assert_eq!(names_in(dir.path()), ["first", "real", "second"]);
            assert_eq!(names_in(&dir.path().join("real")), ["a.txt"]);
        }

        /// The save has written into the old file, and nothing else is in its folder but
        /// the files `names`.
        fn check_written_in_place(path: &Path, names: &[&str]) {
            let before = identity(path);
            write_file_bytes(path, b"new").expect("save");
            assert_eq!(fs::read(path).expect("read"), b"new");
            assert_eq!(identity(path), before);
            assert_eq!(names_in(path.parent().expect("a folder")), names);
        }

        #[test]
        fn a_file_with_two_names_keeps_both() {
            let dir = tempdir().expect("tempdir");
            let (path, other) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
            let _old = seed(&path);
            fs::hard_link(&path, &other).expect("a second name");
            check_written_in_place(&path, &["a.txt", "b.txt"]);
            assert_eq!(fs::read(&other).expect("read"), b"new");
        }

        #[test]
        fn a_file_of_another_owner_or_group_keeps_it() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let _old = seed(&path);
            let owner = |path: &Path| {
                let metadata = fs::metadata(path).expect("metadata");
                (metadata.uid(), metadata.gid())
            };
            let (uid, gid) = owner(&path);
            let status = fs::read_to_string("/proc/self/status").expect("this process");
            let own_groups = status
                .lines()
                .find_map(|line| line.strip_prefix("Groups:"))
                .expect("the groups of this process");
            let groups = own_groups.split_whitespace().flat_map(str::parse);
            let others = groups.chain([gid + 1]).map(|group| (uid, group));
            for other in others.chain([(uid + 1, gid)]) {
                // Root may give the file to anyone, others only to a group they are in. If
                // this fails, the file keeps the owner it has. So only root checks that a
                // file of another owner is not replaced.
                let _ = chown(&path, Some(other.0), Some(other.1));
                let (before, old) = (identity(&path), owner(&path));
                write_file_bytes(&path, b"new").expect("save");
                assert_eq!(owner(&path), old);
                assert_eq!(identity(&path) != before, old == (uid, gid), "{old:?}");
            }
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        /// The access list `user::rw-,user:root:rw-,group::---,mask::rw-,other::---`, as
        /// Linux keeps it. Each entry is a kind, the rights and a user. The permissions of
        /// a file with this list are 0660, so without the list its group could read it.
        fn access_list() -> Vec<u8> {
            const NOBODY: u32 = u32::MAX;
            let mut list = 2_u32.to_le_bytes().to_vec(); // the version
            for (kind, rights, user) in [
                (1_u16, 6_u16, NOBODY),
                (2, 6, 0),
                (4, 0, NOBODY),
                (16, 6, NOBODY),
                (32, 0, NOBODY),
            ] {
                list.extend(kind.to_le_bytes());
                list.extend(rights.to_le_bytes());
                list.extend(user.to_le_bytes());
            }
            list
        }

        /// Give `path` the attribute `name`. The answer is `false` where the file system has
        /// no such thing, as on an older tmpfs. Then a save cannot lose it either.
        /// `--nocapture` shows whether that was so.
        fn set_attribute(path: &Path, name: &str, value: &[u8]) -> bool {
            let result = setxattr(path, name, value, XattrFlags::empty());
            println!("set {name}: {result:?}");
            assert!(matches!(result, Ok(()) | Err(Errno::OPNOTSUPP)));
            result.is_ok()
        }

        fn attribute(path: &Path, name: &str) -> Result<Vec<u8>, Errno> {
            let mut value = vec![0; 100];
            let len = getxattr(path, name, &mut value)?;
            value.truncate(len);
            Ok(value)
        }

        #[test]
        fn a_file_with_an_access_list_or_a_tag_keeps_it() {
            for (name, value) in [
                ("system.posix_acl_access", access_list()),
                ("user.xdg.tags", b"important".to_vec()),
            ] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                let _old = seed(&path);
                let has_it = set_attribute(&path, name, &value);
                let before = identity(&path);
                write_file_bytes(&path, b"new").expect("save");
                assert_eq!(identity(&path) == before, has_it);
                assert_eq!(attribute(&path, name) == Ok(value), has_it);
            }
        }

        #[test]
        fn a_file_with_a_tag_that_may_not_be_read_keeps_it() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let _old = seed(&path);
            let has_it = set_attribute(&path, "user.xdg.tags", b"important");
            let may =
                |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
            may(0o200); // write but not read, which root may do all the same
            write_file_bytes(&path, b"new").expect("save");
            may(0o600);
            assert_eq!(attribute(&path, "user.xdg.tags").is_ok(), has_it);
        }

        /// A folder can have an access list that every new file in it gets.
        #[test]
        fn a_file_is_replaced_only_if_a_new_one_gets_the_same_access_list() {
            const LIST: &str = "system.posix_acl_access";
            let dir = tempdir().expect("tempdir");
            let (older, newer) = (dir.path().join("older"), dir.path().join("newer"));
            let _old = seed(&older);
            let has_lists = set_attribute(dir.path(), "system.posix_acl_default", &access_list());
            let replaced = |path: &Path| {
                let before = identity(path);
                write_file_bytes(path, b"new").expect("save");
                identity(path) != before
            };

            // The file has no list, and a save must not give it one.
            assert_eq!(replaced(&older), !has_lists);
            assert!(attribute(&older, LIST).is_err());

            let _old = seed(&newer);
            let list = attribute(&newer, LIST);
            assert_eq!(list.is_ok(), has_lists);
            assert!(replaced(&newer));
            assert_eq!(attribute(&newer, LIST), list);

            let mut other = access_list();
            other[14] = 4; // root may only read
            set_attribute(&newer, LIST, &other);
            assert_eq!(replaced(&newer), !has_lists);
            assert_eq!(attribute(&newer, LIST) == Ok(other), has_lists);
            assert_eq!(names_in(dir.path()), ["newer", "older"]);
        }

        /// Only root can switch encryption on for a drive. So this takes the answer about an
        /// ordinary file and puts the marks into it.
        #[test]
        fn only_the_mark_for_encryption_makes_a_file_encrypted() {
            const ENCRYPTED: StatxAttributes = StatxAttributes::ENCRYPTED;
            let file = tempfile::tempfile().expect("a file");
            let mut answer =
                statx(&file, "", AtFlags::EMPTY_PATH, StatxFlags::empty()).expect("statx");
            let all = StatxAttributes::all();
            for (marks, encrypted) in [(all - ENCRYPTED, false), (ENCRYPTED, true), (all, true)] {
                answer.stx_attributes = marks;
                assert_eq!(is_encrypted(Ok(answer)), Some(encrypted), "{marks:?}");
            }
            assert_eq!(is_encrypted(Err(Errno::NOSYS)), None);
        }

        /// `/proc` is not on the list, and every Linux has it. This file holds the name of
        /// the thread that opens it.
        #[test]
        fn a_file_is_written_into_where_linux_may_not_show_all_it_has() {
            let path = Path::new("/proc/thread-self/comm");
            assert_eq!(attributes(&File::open(path).expect("open it")), None);
            write_file_bytes(path, b"new").expect("save");
            assert_eq!(fs::read(path).expect("read"), b"new\n");
        }

        #[test]
        fn a_file_is_saved_where_no_other_can_be_made_beside_it() {
            // The name is as long as a name may be, so there is no longer one for the
            // temporary file. Unlike a folder without the right to write, this also holds
            // for root.
            let dir = tempdir().expect("tempdir");
            let name = "a".repeat(255);
            let path = dir.path().join(&name);
            let _old = seed(&path);
            check_written_in_place(&path, &[&name]);
        }

        #[test]
        fn a_file_in_a_folder_without_the_right_to_write_is_saved() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let _old = seed(&path);
            let may_write =
                |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode));
            may_write(0o500).expect("chmod");
            let saved = write_file_bytes(&path, b"new");
            may_write(0o700).expect("chmod"); // or the folder could not be removed
            assert_eq!(saved, Ok(()));
            assert_eq!(fs::read(&path).expect("read"), b"new");
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        #[test]
        fn a_file_in_a_folder_that_may_not_be_listed_is_replaced() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let _old = seed(&path);
            let before = identity(&path);
            let may = |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode));
            may(0o300).expect("chmod");
            let saved = write_file_bytes(&path, b"new");
            may(0o700).expect("chmod"); // or the folder could not be removed
            assert_eq!(saved, Ok(()));
            assert_ne!(identity(&path), before);
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        #[test]
        fn a_read_only_file_is_not_replaced() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let _old = seed(&path);
            let read_only = fs::Permissions::from_mode(0o444);
            fs::set_permissions(&path, read_only).expect("chmod");
            // Root may write to it all the same.
            let is_root = File::options().write(true).open(&path).is_ok();
            assert_eq!(write_file_bytes(&path, b"new").is_ok(), is_root);
            let expected = if is_root { "new" } else { "old" };
            assert_eq!(fs::read_to_string(&path).expect("read"), expected);
            let after = fs::metadata(&path).expect("metadata");
            assert_eq!(after.permissions().mode() & 0o777, 0o444);
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        /// Regression (#528): after a power cut the old text could be back. A test cannot cut the
        /// power, so this looks at what is there each time the save waits.
        #[test]
        fn a_save_waits_for_the_text_and_then_for_the_swap() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let old = identity(&path);
            // FAT frees the old text when the last program closes the old file.
            let old_is_open = || {
                let mut open = fs::read_dir("/proc/self/fd").expect("the open files");
                open.any(|file| {
                    fs::metadata(file.expect("an entry").path()).is_ok_and(|f| f.ino() == old)
                })
            };
            let waits = RefCell::new(Vec::new());
            let wait = |file: &File| {
                let file = file.metadata()?;
                assert!(file.is_dir() || file.len() == 3, "the text is not whole");
                let text = fs::read_to_string(&path)?;
                waits.borrow_mut().push((file.ino(), text, old_is_open()));
                Ok(())
            };
            assert_eq!(swap_in(&path, b"new", None, wait), Ok(true));
            // The file, before it takes the place of the old one, then the folders and it again.
            let mut expected = it_and_its_folders(&path);
            expected.push(identity(&path));
            let expected: Vec<_> = expected
                .into_iter()
                .enumerate()
                .map(|(n, file)| (file, if n == 0 { "old" } else { "new" }.to_owned(), true))
                .collect();
            assert_eq!(waits.into_inner(), expected);
        }

        #[test]
        fn a_save_that_swaps_gives_the_time_of_the_new_file_from_before_the_swap() {
            // Regression (#500): what another program wrote during the waits after the swap
            // passed for the save.
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let wait = |_: &File| {
                if fs::read(&path)? == b"mine" {
                    another_program_writes(&path)?;
                }
                Ok(())
            };
            let time = super::super::swap_in(&path, b"mine", None, wait).expect("save");
            assert_eq!(fs::read(&path).expect("read"), b"hers");
            assert!(matches!(time, Swap::Done(Some(time)) if time != SystemTime::UNIX_EPOCH));
        }

        #[test]
        fn a_change_while_a_save_waits_for_the_disk_is_noticed() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let old = read_fingerprint(&path).expect("read it");
            let another_program_writes = |_: &File| fs::write(&path, "theirs");
            let saved = swap_in(&path, b"new", Some(old.into()), another_program_writes);
            assert_eq!(saved, Err(NotSaved::Changed(read_fingerprint(&path))));
            assert_eq!(fs::read_to_string(&path).expect("read"), "theirs");
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        #[test]
        fn an_error_of_any_wait_is_an_error_of_the_save_and_leaves_a_whole_text() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let last = it_and_its_folders(&path).len() + 1;
            // If the wait for a folder fails, the save still waits for the file.
            for (failing, all_waits, text_left) in
                [(1, 1, "old"), (2, 3, "new"), (last, last, "new")]
            {
                fs::write(&path, "old").expect("seed the file");
                let waits = Cell::new(0);
                let wait = |_: &File| {
                    waits.set(waits.get() + 1);
                    if waits.get() == failing {
                        return Err(Errno::IO.into());
                    }
                    Ok(())
                };
                let failed = Err(io::Error::from(Errno::IO).into());
                assert_eq!(swap_in(&path, b"new", None, wait), failed, "{failing}");
                assert_eq!(waits.get(), all_waits, "{failing}");
                assert_eq!(fs::read_to_string(&path).expect("read"), text_left);
                assert_eq!(names_in(dir.path()), ["a.txt"]);
            }
        }

        /// The name of the file is in the folder of the file, not in the one of the link.
        #[test]
        fn a_save_through_a_link_waits_for_the_folders_of_the_file() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("x/a.txt");
            fs::create_dir(dir.path().join("x")).expect("a folder");
            fs::write(&path, "old").expect("seed the file");
            let link = dir.path().join("link");
            symlink("x/a.txt", &link).expect("a link");
            let waits = RefCell::new(Vec::new());
            let wait = |file: &File| {
                waits.borrow_mut().push(file.metadata()?.ino());
                Ok(())
            };
            assert_eq!(swap_in(&link, b"new", None, wait), Ok(true));
            let mut expected = it_and_its_folders(&path);
            expected.push(identity(&path));
            assert_eq!(waits.into_inner(), expected);
        }

        /// The computer's own disk can be broken while a save to a stick works. `/dev/shm` is a
        /// drive of its own, as a stick is, but only a folder in some sandboxes for packages.
        #[test]
        fn a_save_waits_for_no_folder_of_another_drive() {
            let drive = Path::new("/dev/shm");
            let number = |folder: &Path| fs::metadata(folder).expect("metadata").dev();
            let is_a_drive = number(drive) != number(Path::new("/dev"));
            check_that_waiting_shows(is_a_drive);
            if !is_a_drive {
                return;
            }
            let dir = tempdir_in(drive).expect("tempdir");
            let path = dir.path().join("a.txt");
            let waits = waits_of(&path);
            assert_eq!(waits, [&path, dir.path(), drive].map(identity));
        }

        /// On overlay drives, a file can have another number than its folder (ADR-0264). Here it
        /// has none, because it is not there.
        #[test]
        fn the_number_of_the_file_does_not_decide_which_folders_are_waited_for() {
            let dir = tempdir().expect("tempdir");
            let waits = RefCell::new(Vec::new());
            let wait = |folder: &File| {
                waits.borrow_mut().push(folder.metadata()?.ino());
                Ok(())
            };
            let folder = dir.path().canonicalize().expect("its real path");
            wait_for_folders(&folder.join("a.txt"), wait).expect("wait");
            assert_eq!(waits.into_inner(), it_and_its_folders(&folder));
        }

        /// How many bytes this thread has thrown away before they were on a disk, for example
        /// by deleting a file. 0 if Linux does not count them.
        fn thrown_away() -> u64 {
            let counts = fs::read_to_string("/proc/thread-self/io").unwrap_or_default();
            counts
                .lines()
                .find_map(|line| line.strip_prefix("cancelled_write_bytes: "))
                .map_or(0, |bytes| bytes.parse().expect("a number"))
        }

        /// Save "new" into `path` and give the number of each file and folder that the save
        /// waits for, in their order.
        fn waits_of(path: &Path) -> Vec<u64> {
            let waits = RefCell::new(Vec::new());
            let wait = |file: &File| {
                let file = file.metadata()?;
                assert!(file.is_dir() || file.len() == 3, "the text is not whole");
                waits.borrow_mut().push(file.ino());
                Ok(())
            };
            assert_eq!(write_into(path, b"new", wait).map(drop), Ok(()));
            assert_eq!(fs::read_to_string(path).expect("read"), "new");
            waits.into_inner()
        }

        /// The file at `path` and the folders above it that may be listed, from the inside out.
        fn it_and_its_folders(path: &Path) -> Vec<u64> {
            let path = path.canonicalize().expect("its real path");
            let drive = |folder: &Path| fs::metadata(folder).expect("metadata").dev();
            let its = drive(path.parent().expect("its folder"));
            let folders = path.ancestors().skip(1).take_while(|f| drive(f) == its);
            let listed = folders.filter(|folder| File::open(folder).is_ok());
            std::iter::once(path.as_path())
                .chain(listed)
                .map(identity)
                .collect()
        }

        /// Regression (#552): on FAT, a new file could be gone after a stick was pulled out.
        #[test]
        fn a_new_file_waits_for_the_file_and_then_for_each_folder_above_it() {
            let dir = tempdir().expect("tempdir");
            // Another program, such as the file dialog, has just made `x`. The save makes `y`.
            fs::create_dir(dir.path().join("x")).expect("a folder");
            let path = dir.path().join("x/y/a.txt");
            let waits = waits_of(&path);
            assert_eq!(waits, it_and_its_folders(&path));
            assert!(waits.contains(&identity(dir.path())));
        }

        #[test]
        fn a_save_into_an_old_file_waits_for_the_folders_too_but_not_for_their_answer() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            assert_eq!(waits_of(&path), it_and_its_folders(&path));
            let no_folder = |file: &File| match file.metadata()?.is_dir() {
                true => Err(Errno::IO.into()),
                false => Ok(()),
            };
            assert_eq!(write_into(&path, b"new", no_folder).map(drop), Ok(()));
        }

        /// The name of the file is in the folder of the file, not in the one of the link.
        #[test]
        fn a_new_file_behind_a_link_waits_for_the_folder_of_the_file() {
            let dir = tempdir().expect("tempdir");
            let folder = dir.path().join("x");
            fs::create_dir(&folder).expect("a folder");
            let link = dir.path().join("link");
            symlink("x/a.txt", &link).expect("a link");
            let waits = waits_of(&link);
            assert_eq!(waits, it_and_its_folders(&folder.join("a.txt")));
        }

        /// As root, the folder can be opened all the same.
        #[test]
        fn a_new_file_in_a_folder_that_may_not_be_listed_is_saved() {
            let dir = tempdir().expect("tempdir");
            let folder = dir.path().join("x");
            fs::create_dir(&folder).expect("a folder");
            let allow = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode));
            allow(0o300).expect("take away the right to list it");
            let path = folder.join("y/a.txt");
            let waits = waits_of(&path);
            let expected = it_and_its_folders(&path);
            allow(0o700).expect("give it back");
            assert_eq!(waits, expected);
        }

        #[test]
        fn an_error_of_any_wait_of_a_new_file_is_an_error_of_the_save() {
            // The file, its new folder and the folder around that.
            for failing in 1..=3 {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("x/a.txt");
                let waits = Cell::new(0);
                let wait = |_: &File| {
                    waits.set(waits.get() + 1);
                    if waits.get() == failing {
                        return Err(Errno::IO.into());
                    }
                    Ok(())
                };
                let failed = Err(io::Error::from(Errno::IO).into());
                assert_eq!(write_into(&path, b"new", wait), failed, "{failing}");
                assert_eq!(waits.get(), failing);
            }
        }

        /// Some builds of packages switch waiting off or keep the test program in memory. A
        /// test of the waiting is blind there. It says so and passes, but not on GitHub, where
        /// changes are checked.
        fn check_that_waiting_shows(shows: bool) {
            println!("this test can see whether a save waits: {shows}");
            let may_be_blind = std::env::var_os("GITHUB_ACTIONS").is_none();
            assert!(shows || may_be_blind, "this test sees nothing here");
        }

        /// The usual folder for tests can be in memory, where there is no disk to wait for. The
        /// folder of the test program hardly ever is.
        fn tempdir_on_a_disk() -> TempDir {
            let program = std::env::current_exe().expect("the test program");
            tempdir_in(program.parent().expect("a folder")).expect("tempdir")
        }

        /// There is no old file here, so the save writes into `path` itself.
        #[test]
        fn a_save_that_does_not_swap_waits_for_the_disk() {
            let dir = tempdir_on_a_disk();
            let path = dir.path().join("a.txt");
            let text = [b'a'; 100_000];
            let not_on_the_disk_after = |save: &dyn Fn()| {
                // One count can miss them: Linux may have written them already, or a program
                // that another test starts still holds the file. So take the largest of many.
                let counts = (0..20).map(|_| {
                    save();
                    let before = thrown_away();
                    fs::remove_file(&path).expect("delete the file");
                    thrown_away() - before
                });
                counts.max().expect("20 counts")
            };
            let write = || fs::write(&path, text).expect("write");
            let write_and_wait = || {
                write();
                let file = File::open(&path).expect("open it");
                file.sync_all().expect("wait");
            };
            let without = not_on_the_disk_after(&write);
            let with = not_on_the_disk_after(&write_and_wait);
            check_that_waiting_shows(without > with);
            let save = || write_file_bytes(&path, &text).expect("save");
            assert_eq!(not_on_the_disk_after(&save), with);
        }

        /// How often this thread has stopped by itself, for example to wait for a disk.
        fn stops() -> u64 {
            let status = fs::read_to_string("/proc/thread-self/status").expect("this thread");
            let count = status
                .lines()
                .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"));
            count.map_or(0, |count| count.trim().parse().expect("a number"))
        }

        /// ext4 begins to write a file as soon as it takes the place of another one. So nothing
        /// is thrown away here, and this counts how often the save has to stop. If a save does not
        /// swap beside the test program, as in a home folder that is encrypted with eCryptfs, this
        /// takes `/var/tmp`.
        #[test]
        fn a_save_that_swaps_waits_for_the_disk() {
            let can_swap =
                |dir: &TempDir| File::open(dir.path()).is_ok_and(|dir| attributes(&dir).is_some());
            let beside = tempdir_on_a_disk();
            let other = || tempdir_in("/var/tmp").ok().filter(can_swap);
            let dir = if can_swap(&beside) {
                beside
            } else {
                other().unwrap_or(beside)
            };
            let path = dir.path().join("a.txt");
            let text = [b'a'; 100_000];
            fs::write(&path, "old").expect("seed the file");
            let swaps = swap_in(&path, &text, None, |_| Ok(())).expect("save");
            check_that_waiting_shows(swaps);
            if !swaps {
                return;
            }
            let stops_in = |save: &dyn Fn() -> Result<bool, NotSaved>| {
                // Something else can stop it too, so take the smallest of many counts.
                let counts = (0..20).map(|_| {
                    fs::write(&path, "old").expect("seed the file");
                    let before = stops();
                    save().expect("save");
                    stops() - before
                });
                counts.min().expect("20 counts")
            };
            let without = stops_in(&|| swap_in(&path, &text, None, |_| Ok(())));
            let with = stops_in(&|| swap_in(&path, &text, None, File::sync_all));
            check_that_waiting_shows(with > without);
            let saved = stops_in(&|| write_file_bytes(&path, &text).map(|_| true));
            println!("stops without a wait {without}, with it {with}, in a save {saved}");
            assert_eq!(saved > without, with > without);
        }

        /// Linux has this file so that programs can try what they do when a drive is full.
        #[test]
        fn a_save_to_a_full_drive_fails() {
            let saved = write_file_bytes(Path::new("/dev/full"), b"new");
            assert_eq!(saved, Err(io::Error::from(Errno::NOSPC).into()));
        }

        /// With `O_PATH`, a file is opened only to name it, so the system refuses to wait for
        /// it. It would refuse a write too, but there is nothing to write here.
        #[test]
        fn an_error_that_comes_while_waiting_is_an_error_of_the_save() {
            let dir = tempdir().expect("tempdir");
            let mut only_named = File::options();
            only_named
                .read(true)
                .custom_flags(OFlags::PATH.bits() as i32);
            let file = only_named.open(dir.path()).expect("open the folder");
            let waited = file.sync_all().map_err(|e| e.raw_os_error());
            check_that_waiting_shows(waited.is_err());
            let saved = write_to_disk(file, b"").map_err(|e| e.raw_os_error());
            assert_eq!(saved, waited);
        }

        #[test]
        fn a_pipe_is_written_to_and_stays() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("pipe");
            let made = Command::new("mkfifo").arg(&path).status();
            assert!(made.expect("run mkfifo").success());
            let reader = std::thread::spawn({
                let path = path.clone();
                move || fs::read(path).expect("read")
            });
            // Reading it once more would take the text of somebody else, or wait for ever.
            assert_eq!(look_at(&path), None);
            let read_before = Expected {
                look: Ok((None, 3)),
                hash: Some(0),
            };
            let saved = super::super::write_file_bytes(&path, b"new", Some(read_before));
            saved.expect("save");
            assert_eq!(reader.join().expect("the reader"), b"new");
            assert_eq!(names_in(dir.path()), ["pipe"]);
        }
    }

    /// How a save on Windows keeps what belongs to the old file (#397, ADR-0262).
    #[cfg(windows)]
    mod replacing_on_windows {
        use super::*;
        use co::{DISPOSITION, ERROR, FILE_ATTRIBUTE, FILE_SHARE, GENERIC};
        use std::io::Read;
        use std::os::windows::ffi::OsStringExt;
        use std::os::windows::fs::{FileTimesExt, OpenOptionsExt, symlink_file};
        use std::process::Command;

        /// [`super::super::swap_in_with`], with only whether it has swapped.
        fn swap_in_with(
            path: &Path,
            bytes: &[u8],
            expected: Option<Expected>,
            wait: impl Fn(&File) -> io::Result<()>,
            replace: impl FnMut(&str, &str, Option<&str>, co::REPLACEFILE) -> SysResult<()>,
        ) -> Result<bool, NotSaved> {
            super::super::swap_in_with(path, bytes, expected, wait, replace)
                .map(|swap| swap != Swap::NotDone)
        }

        /// What identifies the file at `path`. It is another one after it was replaced, and
        /// the same if the text was written into it.
        fn identity(path: &Path) -> u64 {
            let (file, _) = winsafe::HFILE::CreateFile(
                path.to_str().expect("a Unicode path"),
                GENERIC::READ,
                Some(FILE_SHARE::READ | FILE_SHARE::WRITE | FILE_SHARE::DELETE),
                None,
                DISPOSITION::OPEN_EXISTING,
                FILE_ATTRIBUTE::NORMAL,
                None,
                None,
                None,
            )
            .expect("open the file");
            let file = file.GetFileInformationByHandle().expect("information");
            file.nFileIndex()
        }

        fn attributes(path: &Path) -> FILE_ATTRIBUTE {
            winsafe::GetFileAttributes(path.to_str().expect("a Unicode path")).expect("attributes")
        }

        fn set_attributes(path: &Path, attributes: FILE_ATTRIBUTE) {
            let path = path.to_str().expect("a Unicode path");
            winsafe::SetFileAttributes(path, attributes).expect("set the attributes");
        }

        /// What one of the system's own programs prints.
        fn run(command: &mut Command) -> String {
            let output = command.output().expect("start the program");
            assert!(output.status.success(), "{command:?}: {output:?}");
            String::from_utf8_lossy(&output.stdout).into_owned()
        }

        /// Try until there is an answer. Another program, such as a virus scanner, can have a
        /// file open for a moment, and then a save does not swap.
        fn until_it_swaps<T>(mut attempt: impl FnMut() -> Option<T>) -> T {
            let answer = (0..100).find_map(|_| {
                let answer = attempt();
                if answer.is_none() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                answer
            });
            answer.expect("a swap. Is the folder for tests on a drive with NTFS?")
        }

        /// Save, and a new file has taken the place of the old one.
        fn check_replaced(path: &Path) {
            let before = identity(path);
            until_it_swaps(|| {
                write_file_bytes(path, b"new").expect("save");
                (identity(path) != before).then_some(())
            });
            assert_eq!(fs::read(path).expect("read"), b"new");
        }

        /// The save has written into the old file, and nothing else is in its folder but
        /// the files `names`.
        fn check_written_in_place(path: &Path, names: &[&str]) {
            let before = identity(path);
            write_file_bytes(path, b"new").expect("save");
            assert_eq!(fs::read(path).expect("read"), b"new");
            assert_eq!(identity(path), before);
            assert_eq!(names_in(path.parent().expect("a folder")), names);
        }

        #[test]
        fn a_new_file_takes_over_what_belongs_to_the_old_one() {
            const GUESTS_MAY_READ: &[&str] = &["/grant", "*S-1-5-32-546:(R)"];
            // The rights that the folder gives must not come back.
            const ONLY_EVERYONE: &[&str] = &["/inheritance:r", "/grant", "*S-1-1-0:(F)"];
            let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
            for rights in [GUESTS_MAY_READ, ONLY_EVERYONE] {
                let dir = tempdir().expect("tempdir");
                // As on a drive that is not searched. New files get this from their folder.
                set_attributes(dir.path(), FILE_ATTRIBUTE::NOT_CONTENT_INDEXED);
                let path = dir.path().join("a.txt");
                let stream = dir.path().join("a.txt:note");
                fs::write(&path, "old").expect("seed the file");
                fs::write(&stream, "in a stream").expect("write a stream");
                let times = fs::FileTimes::new().set_created(long_ago);
                let file = File::options().write(true).open(&path).expect("open it");
                file.set_times(times.set_modified(long_ago))
                    .expect("set the times");
                drop(file);
                run(Command::new("icacls").arg(&path).args(rights));
                let hidden = FILE_ATTRIBUTE::ARCHIVE | FILE_ATTRIBUTE::HIDDEN;
                let others = FILE_ATTRIBUTE::SYSTEM | FILE_ATTRIBUTE::NOT_CONTENT_INDEXED;
                set_attributes(&path, hidden | others);

                let belongings = || {
                    let created = fs::metadata(&path).expect("metadata").created();
                    (
                        run(Command::new("icacls").arg(&path)),
                        fs::read_to_string(&stream).expect("read the stream"),
                        created.expect("the time"),
                        attributes(&path),
                    )
                };
                let before = belongings();
                assert_eq!(before.2, long_ago);
                check_replaced(&path);
                assert_eq!(belongings(), before);
                let modified = fs::metadata(&path).expect("metadata").modified();
                assert!(modified.expect("the time") > long_ago);
                assert_eq!(names_in(dir.path()), ["a.txt"]);
            }
        }

        /// Whether there is a link now. Windows may ask for a right that not every user has.
        fn can_link(link: &Path, to: &str) -> bool {
            let made = symlink_file(to, link);
            if let Err(e) = &made {
                println!("this test sees too little without the right to make a link: {e}");
                assert!(std::env::var_os("GITHUB_ACTIONS").is_none());
            }
            made.is_ok()
        }

        #[test]
        fn a_link_stays_and_the_file_behind_it_is_replaced() {
            let dir = tempdir().expect("tempdir");
            fs::create_dir(dir.path().join("real")).expect("create a folder");
            let file = dir.path().join("real").join("a.txt");
            let link = dir.path().join("link");
            fs::write(&file, "old").expect("seed the file");
            if !can_link(&link, r"real\a.txt") {
                return;
            }
            let before = identity(&file);
            until_it_swaps(|| {
                write_file_bytes(&link, b"new").expect("save");
                (identity(&file) != before).then_some(())
            });
            assert_eq!(fs::read(&file).expect("read"), b"new");
            assert_eq!(
                fs::read_link(&link).expect("a link"),
                Path::new(r"real\a.txt")
            );
            assert_eq!(names_in(dir.path()), ["link", "real"]);
            assert_eq!(names_in(&dir.path().join("real")), ["a.txt"]);
        }

        #[test]
        fn a_link_to_the_settings_stays() {
            let dir = tempdir().expect("tempdir");
            let file = dir.path().join("p.json");
            let link = dir.path().join("link");
            if !can_link(&link, "p.json") {
                return;
            }
            // There is no file behind the link at first.
            for text in ["old", "new"] {
                write_file_atomic(&link, text).expect("write");
                assert_eq!(fs::read_to_string(&file).expect("read"), text);
                assert_eq!(fs::read_link(&link).expect("a link"), Path::new("p.json"));
            }
            assert_eq!(names_in(dir.path()), ["link", "p.json"]);
        }

        /// `a.txt:note` is a second text in `a.txt`. Windows does not swap it.
        #[test]
        fn a_save_to_an_extra_stream_leaves_the_file_itself_alone() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let stream = dir.path().join("a.txt:note");
            let link = dir.path().join("link");
            for given in [&stream, &link] {
                fs::write(&path, "the file").expect("seed the file");
                fs::write(&stream, "old").expect("write a stream");
                if given == &link && !can_link(&link, "a.txt:note") {
                    return;
                }
                let names = names_in(dir.path());
                // The new file is a stream here too, so the save itself changes the time of the
                // file. That must not look like a change by another program.
                let old = read_fingerprint(given).expect("read it");
                let saved = super::super::write_file_bytes(given, b"new", Some(old.into()));
                assert_eq!(saved.map(drop), Ok(()));
                assert_eq!(fs::read(&path).expect("read"), b"the file");
                assert_eq!(fs::read(&stream).expect("read"), b"new");
                assert_eq!(names_in(dir.path()), names);
            }
        }

        #[test]
        fn a_file_with_two_names_keeps_both() {
            let dir = tempdir().expect("tempdir");
            let (path, other) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
            fs::write(&path, "old").expect("seed the file");
            fs::hard_link(&path, &other).expect("a second name");
            check_written_in_place(&path, &["a.txt", "b.txt"]);
            assert_eq!(fs::read(&other).expect("read"), b"new");
        }

        /// If the other program lets others delete the file, Windows would swap it too. The
        /// program would then read the old text for ever.
        #[test]
        fn a_program_that_has_the_file_open_sees_the_new_text() {
            const READ_WRITE: u32 = 3;
            const READ_WRITE_DELETE: u32 = 7;
            for lets_others in [READ_WRITE, READ_WRITE_DELETE] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let mut options = File::options();
                options.read(true).share_mode(lets_others);
                let mut other = options.open(&path).expect("open it");
                check_written_in_place(&path, &["a.txt"]);
                let mut text = String::new();
                other.read_to_string(&mut text).expect("read");
                assert_eq!(text, "new");
            }
        }

        #[test]
        fn a_file_with_an_unusual_attribute_keeps_it() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            // A new file gets these too, so only a look at the old one finds the unusual one.
            set_attributes(&path, FILE_ATTRIBUTE::ARCHIVE | FILE_ATTRIBUTE::TEMPORARY);
            check_written_in_place(&path, &["a.txt"]);
            assert!(attributes(&path).has(FILE_ATTRIBUTE::TEMPORARY));

            run(Command::new("compact").arg("/C").arg(&path));
            assert!(attributes(&path).has(FILE_ATTRIBUTE::COMPRESSED));
            check_written_in_place(&path, &["a.txt"]);
            assert!(attributes(&path).has(FILE_ATTRIBUTE::COMPRESSED));
        }

        #[test]
        fn a_file_is_not_replaced_if_a_new_one_gets_other_attributes() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            // From now on, every new file in the folder is compressed.
            run(Command::new("compact").arg("/C").arg(dir.path()));
            assert!(!attributes(&path).has(FILE_ATTRIBUTE::COMPRESSED));
            check_written_in_place(&path, &["a.txt"]);
            assert!(!attributes(&path).has(FILE_ATTRIBUTE::COMPRESSED));
        }

        #[test]
        fn a_save_marks_the_file_for_backup_programs() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let before = identity(&path);
            until_it_swaps(|| {
                // As a backup program leaves it. A save that writes into the old file sets the
                // mark, so each one needs a file without it.
                set_attributes(&path, FILE_ATTRIBUTE::NORMAL);
                write_file_bytes(&path, b"new").expect("save");
                (identity(&path) != before).then_some(())
            });
            assert_eq!(attributes(&path), FILE_ATTRIBUTE::ARCHIVE);
        }

        #[test]
        fn a_file_is_saved_where_no_other_can_be_made_beside_it() {
            let dir = tempdir().expect("tempdir");
            // Written like this, a path may be longer than usual.
            let folder = dir.path().canonicalize().expect("the folder");
            // A name has at most 255 letters, and the other two files need 21 more than this one.
            for (len, fits) in [(234, true), (255, false)] {
                let name = "a".repeat(len);
                let path = folder.join(&name);
                fs::write(&path, "old").expect("seed the file");
                if fits {
                    check_replaced(&path);
                } else {
                    check_written_in_place(&path, &[&name]);
                }
                assert_eq!(names_in(&folder), [name]);
                fs::remove_file(&path).expect("make room for the next one");
            }
        }

        /// As in a folder where people may write files, but not delete them.
        #[test]
        fn nothing_is_left_behind_where_nobody_may_delete_files() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let deny = ["/deny", "*S-1-1-0:(OI)(CI)(DE,DC)"];
            run(Command::new("icacls").arg(dir.path()).args(deny));
            fs::write(&path, "old").expect("seed the file");
            assert!(!may_delete(&path));
            let never = |_: &str, _: &str, _: Option<&str>, _| panic!("there is a new file");
            let saved = swap_in_with(&path, b"new", None, wait_for_disk, never);
            assert_eq!(saved, Ok(false));
            check_written_in_place(&path, &["a.txt"]);
            // Or the folder could not be removed.
            let reset = ["/reset", "/T"];
            run(Command::new("icacls").arg(dir.path()).args(reset));
        }

        /// As for a file that was moved into such a folder with the rights that it had. The new
        /// file may stay there then, so it must be empty.
        #[test]
        fn a_file_is_saved_where_only_a_new_one_may_not_be_deleted() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let own_rights = ["/inheritance:r", "/grant", "*S-1-1-0:(F)"];
            run(Command::new("icacls").arg(&path).args(own_rights));
            let deny = ["/deny", "*S-1-1-0:(OI)(CI)(DE,DC)"];
            run(Command::new("icacls").arg(dir.path()).args(deny));
            assert!(may_delete(&path), "only a new file may not be deleted");
            let before = identity(&path);
            let never = |_: &str, _: &str, _: Option<&str>, _| panic!("it was written");
            let saved = swap_in_with(&path, b"new", None, wait_for_disk, never);
            assert_eq!(saved, Ok(false));
            write_file_bytes(&path, b"new").expect("save");
            assert_eq!(fs::read(&path).expect("read"), b"new");
            assert_eq!(identity(&path), before);
            for left in &names_in(dir.path())[1..] {
                let text = fs::read(dir.path().join(left)).expect("read");
                assert!(text.is_empty(), "{left} takes up room");
            }
            let reset = ["/reset", "/T"];
            run(Command::new("icacls").arg(dir.path()).args(reset));
        }

        /// Not by the mark "read-only", but by the access rights. To replace a file, the right
        /// to delete it is enough.
        #[test]
        fn a_file_that_the_user_may_only_read_is_not_replaced() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let deny = ["/deny", "*S-1-1-0:(WD)"];
            run(Command::new("icacls").arg(&path).args(deny));
            assert!(write_file_bytes(&path, b"new").is_err());
            assert_eq!(fs::read(&path).expect("read"), b"old");
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        #[test]
        fn a_file_in_a_folder_where_none_can_be_added_is_saved() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            // Nobody may add a file to the folder.
            let deny = ["/deny", "*S-1-1-0:(WD)"];
            run(Command::new("icacls").arg(dir.path()).args(deny));
            assert!(fs::write(dir.path().join("b.txt"), "").is_err());
            check_written_in_place(&path, &["a.txt"]);
        }

        #[test]
        fn a_read_only_file_is_not_replaced() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            set_attributes(&path, FILE_ATTRIBUTE::READONLY);
            assert!(write_file_bytes(&path, b"new").is_err());
            assert_eq!(fs::read(&path).expect("read"), b"old");
            assert!(attributes(&path).has(FILE_ATTRIBUTE::READONLY));
            assert_eq!(names_in(dir.path()), ["a.txt"]);
            set_attributes(&path, FILE_ATTRIBUTE::NORMAL); // or it could not be removed
        }

        #[test]
        fn only_an_ntfs_drive_in_or_at_the_computer_is_known_to_be_safe() {
            use co::{DRIVE, FILE_VOL};
            let journal = FILE_VOL::SUPPORTS_USN_JOURNAL;
            for (name, marks, kind, expected) in [
                ("NTFS", journal, DRIVE::FIXED, true),
                ("NTFS", journal, DRIVE::REMOVABLE, true),
                ("ReFS", journal, DRIVE::FIXED, false),
                ("NTFS", FILE_VOL::NAMED_STREAMS, DRIVE::FIXED, false),
                ("NTFS", journal, DRIVE::REMOTE, false),
            ] {
                let known = is_ntfs_here(name, marks, kind);
                assert_eq!(known, expected, "{name} {marks} {kind}");
            }
        }

        /// A server can say NTFS too. Every Windows can reach its own drives as if they were on
        /// a network, but only an administrator may do that.
        #[test]
        fn a_file_on_a_network_drive_is_not_replaced() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            let here = path.to_str().expect("a Unicode path");
            let there = PathBuf::from(format!(r"\\localhost\{}", here.replacen(':', "$", 1)));
            if let Err(e) = fs::metadata(&there) {
                println!("this test sees nothing without the right to use this drive: {e}");
                assert!(std::env::var_os("GITHUB_ACTIONS").is_none());
                return;
            }
            check_written_in_place(&there, &["a.txt"]);
        }

        /// Half of a character that takes two halves in UTF-16. Windows allows it in a name.
        #[test]
        fn a_file_whose_name_is_not_unicode_is_saved() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join(std::ffi::OsString::from_wide(&[0xD800]));
            fs::write(&path, "old").expect("seed the file");
            write_file_bytes(&path, b"new").expect("save");
            assert_eq!(fs::read(&path).expect("read"), b"new");
            assert_eq!(fs::read_dir(dir.path()).expect("list it").count(), 1);
        }

        /// Open a file like a program that lets others only read it, or also write it, but not
        /// rename or delete it.
        fn open_as_another(path: &str, lets_others: FILE_SHARE) -> File {
            let mut options = File::options();
            let file = options.read(true).share_mode(lets_others.raw()).open(path);
            file.expect("open it as another program")
        }

        fn close_soon(file: File) {
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(50));
                drop(file);
            });
        }

        /// Virus scanners and programs that copy a folder to a cloud open every new file.
        #[test]
        fn a_program_that_looks_at_every_new_file_only_delays_the_save() {
            let look = |path: &str| close_soon(open_as_another(path, FILE_SHARE::READ));
            for (when, swapped) in [
                ("before the swap", true),
                ("after the swap", true),
                ("the swap stops halfway", false),
                ("the swap is refused", false),
            ] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let looked = Cell::new(false);
                let saved = save_with(&path, None, |old, new, backup| {
                    let first = !looked.replace(true);
                    match when {
                        "the swap stops halfway" => {
                            fs::rename(old, backup).expect("rename the old file");
                            look(backup);
                            return Err(ERROR::UNABLE_TO_MOVE_REPLACEMENT_2);
                        }
                        "the swap is refused" => {
                            look(new);
                            return Err(ERROR::ACCESS_DENIED);
                        }
                        "before the swap" if first => look(new),
                        _ => {}
                    }
                    winsafe::ReplaceFile(old, new, Some(backup), co::REPLACEFILE::default())?;
                    if when == "after the swap" {
                        look(backup);
                    }
                    Ok(())
                });
                assert_eq!(saved.expect("save"), swapped, "{when}");
                let text = if swapped { b"new" } else { b"old" };
                assert_eq!(fs::read(&path).expect("read"), text, "{when}");
                assert_eq!(names_in(dir.path()), ["a.txt"], "{when}");
            }
        }

        /// Regression (#211): a save can try to swap for half a second. What another program
        /// writes in that time must not be lost (ADR-0271).
        #[test]
        fn a_change_between_two_tries_to_swap_is_noticed() {
            for changed in [true, false] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let old = read_fingerprint(&path).expect("read it");
                let tries = Cell::new(0);
                let saved = save_with(&path, Some(old.into()), |old, new, backup| {
                    tries.set(tries.get() + 1);
                    if tries.get() > 1 {
                        return winsafe::ReplaceFile(old, new, Some(backup), Default::default());
                    }
                    if changed {
                        fs::write(old, "theirs").expect("another program writes");
                    }
                    Err(ERROR::SHARING_VIOLATION)
                });
                let theirs = Err(NotSaved::Changed(read_fingerprint(&path)));
                assert_eq!(saved, if changed { theirs } else { Ok(true) });
                let text = fs::read_to_string(&path).expect("read");
                assert_eq!(text, if changed { "theirs" } else { "new" });
                assert_eq!(tries.get() == 1, changed, "{} tries", tries.get());
                assert_eq!(names_in(dir.path()), ["a.txt"]);
            }
        }

        /// The first look has to come after the wait, which can take long.
        #[test]
        fn a_change_while_a_save_waits_for_the_drive_is_noticed() {
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            let saved = until_it_swaps(|| {
                fs::write(&path, "old").expect("seed the file");
                let old = read_fingerprint(&path).expect("read it");
                let wait = |_: &File| fs::write(&path, "theirs");
                let never = |_: &str, _: &str, _: Option<&str>, _| panic!("it has changed");
                let saved = swap_in_with(&path, b"new", Some(old.into()), wait, never);
                (saved != Ok(false)).then_some(saved)
            });
            let theirs = NotSaved::Changed(read_fingerprint(&path));
            assert_eq!(saved, Err(theirs));
            assert_eq!(fs::read(&path).expect("read"), b"theirs");
            assert_eq!(names_in(dir.path()), ["a.txt"]);
        }

        /// Regression (#528): after a power cut the old text could be back. A test cannot cut the
        /// power, so this looks at what is there each time the save waits.
        #[test]
        fn a_save_waits_for_the_text_and_then_for_the_swap() {
            for (failing, all_waits, text_left) in [(0, 2, "new"), (1, 1, "older"), (2, 2, "new")] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                let waits = RefCell::new(Vec::new());
                let saved = until_it_swaps(|| {
                    fs::write(&path, "older").expect("seed the file");
                    waits.borrow_mut().clear();
                    let wait = |file: &File| {
                        file.sync_all()?; // this needs the right to write
                        let text = fs::read_to_string(&path)?;
                        waits.borrow_mut().push((file.metadata()?.len(), text));
                        if waits.borrow().len() == failing {
                            return Err(io::Error::from_raw_os_error(1117));
                        }
                        Ok(())
                    };
                    let saved = swap_in_with(&path, b"new", None, wait, winsafe::ReplaceFile);
                    (saved != Ok(false)).then_some(saved)
                });
                let expected = if failing == 0 {
                    Ok(true)
                } else {
                    Err(failed(1117))
                };
                assert_eq!(saved, expected);
                let all = [(3, "older".to_owned()), (3, "new".to_owned())];
                assert_eq!(waits.into_inner(), all[..all_waits]);
                assert_eq!(fs::read_to_string(&path).expect("read"), text_left);
                assert_eq!(names_in(dir.path()), ["a.txt"]);
            }
        }

        /// The swap has worked then, and the new text is on the drive.
        #[test]
        fn a_save_works_although_a_program_opens_the_file_right_after_the_swap() {
            for (lets_go, all_waits) in [(true, 2), (false, 1)] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let waits = Cell::new(0);
                let wait = |_: &File| {
                    waits.set(waits.get() + 1);
                    Ok(())
                };
                let held = RefCell::new(None);
                let saved = until_it_swaps(|| {
                    waits.set(0);
                    let saved = swap_in_with(&path, b"new", None, wait, |old, new, backup, how| {
                        winsafe::ReplaceFile(old, new, backup, how)?;
                        let file = open_as_another(old, FILE_SHARE::READ);
                        if lets_go {
                            close_soon(file);
                        } else {
                            held.replace(Some(file));
                        }
                        Ok(())
                    });
                    (saved != Ok(false)).then_some(saved)
                });
                assert_eq!(saved, Ok(true));
                assert_eq!(waits.get(), all_waits);
                assert_eq!(fs::read(&path).expect("read"), b"new");
            }
        }

        /// As long as the new file has a text, there might be no room for it in the old one.
        #[test]
        fn the_old_text_stays_unless_the_new_file_can_be_emptied() {
            let read_write = FILE_SHARE::READ | FILE_SHARE::WRITE;
            for (lets_others, left) in [(FILE_SHARE::READ, "new"), (read_write, "")] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let held = std::cell::OnceCell::new();
                let saved = save_with(&path, None, |old, new, backup| {
                    held.get_or_init(|| open_as_another(new, lets_others));
                    winsafe::ReplaceFile(old, new, Some(backup), co::REPLACEFILE::default())
                });
                assert_eq!(fs::read(&path).expect("read"), b"old");
                let names = names_in(dir.path());
                assert_eq!(names.len(), 2, "{names:?}");
                match saved {
                    Err(NotSaved::Failed(message)) if left == "new" => {
                        assert!(message.ends_with(&names[1]), "{message}");
                    }
                    saved => assert_eq!((saved, left), (Ok(false), "")),
                }
                let new = fs::read_to_string(dir.path().join(&names[1])).expect("read");
                assert_eq!(new, left);
            }
        }

        /// After these errors, no message names the new file. So no text must be left in it.
        #[test]
        fn a_new_file_that_stays_is_empty_after_any_error() {
            for changed in [true, false] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let old = read_fingerprint(&path).expect("read it");
                let held = std::cell::OnceCell::new();
                let saved = save_with(&path, Some(old.into()), |old, new, _| {
                    let read_write = FILE_SHARE::READ | FILE_SHARE::WRITE;
                    held.get_or_init(|| open_as_another(new, read_write));
                    if changed {
                        fs::write(old, "theirs").expect("another program writes");
                        return Err(ERROR::SHARING_VIOLATION);
                    }
                    Err(ERROR::IO_DEVICE)
                });
                let theirs = NotSaved::Changed(read_fingerprint(&path));
                assert_eq!(saved, Err(if changed { theirs } else { failed(1117) }));
                let names = names_in(dir.path());
                assert_eq!(names.len(), 2, "{names:?}");
                let new = fs::read_to_string(dir.path().join(&names[1])).expect("read");
                assert_eq!(new, "");
            }
        }

        /// A save of `new` over `path`, with `replace` in the place of Windows. Before that, the
        /// save has to wait for the whole text, or a power cut could leave a part of it.
        fn save_with(
            path: &Path,
            expected: Option<Expected>,
            replace: impl Fn(&str, &str, &str) -> SysResult<()>,
        ) -> Result<bool, NotSaved> {
            until_it_swaps(|| {
                let (waited, mut asked) = (Cell::new(false), false);
                let wait = |file: &File| {
                    waited.set(file.metadata()?.len() == 3);
                    Ok(())
                };
                let saved = swap_in_with(path, b"new", expected, wait, |old, new, backup, _| {
                    assert!(waited.get(), "the text may not be on the drive");
                    asked = true;
                    replace(old, new, backup.expect("a name for the old file"))
                });
                asked.then_some(saved)
            })
        }

        /// The error of a save after Windows has answered with `code`.
        fn failed(code: i32) -> NotSaved {
            io::Error::from_raw_os_error(code).into()
        }

        /// If the app or the computer stops before the swap, both files are there and whole.
        /// If the swap fails, the old one stays, and only a refusal lets the save write into
        /// it.
        #[test]
        fn until_the_swap_both_texts_are_whole() {
            for (error, expected) in [
                (ERROR::DISK_FULL, Err(112)),
                (ERROR::IO_DEVICE, Err(1117)),
                (ERROR::ACCESS_DENIED, Ok(false)),
                (ERROR::INVALID_NAME, Ok(false)),
                (ERROR::FILENAME_EXCED_RANGE, Ok(false)),
                (ERROR::SHARING_VIOLATION, Ok(false)),
                (ERROR::UNABLE_TO_REMOVE_REPLACED, Ok(false)),
                (ERROR::UNABLE_TO_MOVE_REPLACEMENT, Ok(false)),
            ] {
                let dir = tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                fs::write(&path, "old").expect("seed the file");
                let saved = save_with(&path, None, |old, new, backup| {
                    assert_eq!(fs::read(old).expect("read"), b"old");
                    assert_eq!(fs::read(new).expect("read"), b"new");
                    assert!(!Path::new(backup).exists());
                    Err(error)
                });
                assert_eq!(saved, expected.map_err(failed), "{error}");
                assert_eq!(fs::read(&path).expect("read"), b"old");
                assert_eq!(names_in(dir.path()), ["a.txt"]);
            }
        }

        /// Windows can rename the old file and then fail to give the new one its name.
        #[test]
        fn if_a_swap_stops_halfway_the_old_file_gets_its_name_back() {
            const HALFWAY: ERROR = ERROR::UNABLE_TO_MOVE_REPLACEMENT_2;
            let dir = tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            fs::write(&path, "old").expect("seed the file");
            for (error, expected) in [(HALFWAY, Ok(false)), (ERROR::IO_DEVICE, Err(1117))] {
                let saved = save_with(&path, None, |old, _, backup| {
                    fs::rename(old, backup).expect("rename the old file");
                    Err(error)
                });
                assert_eq!(saved, expected.map_err(failed), "{error}");
                assert_eq!(fs::read(&path).expect("read"), b"old");
                assert_eq!(names_in(dir.path()), ["a.txt"]);
            }

            // Now another program puts its own file there at that moment.
            let saved = save_with(&path, None, |old, _, backup| {
                fs::rename(old, backup).expect("rename the old file");
                fs::write(old, "other").expect("write another file");
                Err(HALFWAY)
            });
            assert_eq!(fs::read(&path).expect("read"), b"other");
            let names = names_in(dir.path());
            assert_eq!(names.len(), 2, "{names:?}");
            let old = fs::read(dir.path().join(&names[1])).expect("read");
            assert_eq!(old, b"old");
            let Err(NotSaved::Failed(message)) = saved else {
                panic!("the name is taken: {saved:?}");
            };
            assert!(message.ends_with(&names[1]), "{message}");
        }
    }

    #[test]
    fn safe_url_accepts_https_only() {
        assert!(is_safe_external_url(
            "https://github.com/PierreFouquet/notepad-extra"
        ));
        assert!(!is_safe_external_url("http://example.com"));
        assert!(!is_safe_external_url("file:///etc/passwd"));
        assert!(!is_safe_external_url("javascript:alert(1)"));
        assert!(!is_safe_external_url("https://")); // no host
        assert!(!is_safe_external_url("https://exa mple.com")); // whitespace
        assert!(!is_safe_external_url("https://example.com\u{7}")); // control
        assert!(!is_safe_external_url("")); // empty
        // A name before `@` hides the real host behind it, so both forms are
        // refused: a plain `user@host`, and `trusted.com@evil.com`.
        assert!(!is_safe_external_url("https://user@example.com"));
        assert!(!is_safe_external_url(
            "https://github.com@evil.example/path"
        ));
        // An `@` in the path is fine, the host is still github.com.
        assert!(is_safe_external_url("https://github.com/sponsors/@user"));
    }

    #[test]
    fn read_a_directory_errors_not_panics() {
        // Reading a folder as a file must give an error, not a panic (#29). A test
        // with file permissions would not work when it runs as root.
        let dir = tempdir().expect("tempdir");
        assert!(read_file(dir.path()).is_err());
    }

    // ---- External-link opener (#40) ----

    #[test]
    fn opener_argv_builds_a_command_for_safe_https() {
        // The program differs on each system, but the last argument is always the
        // URL as it is.
        let url = "https://github.com/PierreFouquet/notepad-extra";
        let (program, args) = opener_argv(url).expect("safe url maps to a command");
        assert!(!program.is_empty());
        assert_eq!(args.last().map(String::as_str), Some(url));
    }

    #[test]
    fn opener_argv_rejects_unsafe_urls() {
        // Anything but a proper https URL gives no command at all.
        assert!(opener_argv("http://example.com").is_none());
        assert!(opener_argv("file:///etc/passwd").is_none());
        assert!(opener_argv("javascript:alert(1)").is_none());
        assert!(opener_argv("").is_none());
    }

    #[test]
    fn open_external_refuses_unsafe_urls_without_spawning() {
        // An unsafe URL gives an error, and no program is started.
        // Without `xdg-open` there would be an error too, but another one.
        for url in ["javascript:alert(1)", "http://example.com", ""] {
            assert_eq!(
                open_external(url),
                Err(format!("Refusing to open unsafe URL: {url}"))
            );
        }
    }

    #[test]
    // `&spy` is used twice on purpose. With a closure for each call, the one for
    // the unsafe URL would never run and count as not covered. Clippy does not see
    // that it is used again.
    #[allow(clippy::needless_borrows_for_generic_args)]
    fn open_external_starts_a_program_only_for_a_safe_url() {
        // The URL is checked before anything is started: an unsafe one never gets
        // there, a safe one does, with the arguments from `opener_argv`. A stand-in
        // counts the calls, so no browser opens.
        let calls = Cell::new(0u32);
        let forwarded = RefCell::new(None);
        let spy = |program: &str, args: &[String]| {
            calls.set(calls.get() + 1);
            assert!(!program.is_empty());
            *forwarded.borrow_mut() = args.last().cloned();
            Ok(())
        };

        // An unsafe URL: refused, and nothing is started.
        assert!(open_external_with("javascript:alert(1)", &spy).is_err());
        assert_eq!(calls.get(), 0, "spawn must not run for an unsafe URL");

        // A safe URL: one start, with the URL as the last argument.
        let url = "https://github.com/PierreFouquet/notepad-extra";
        assert!(open_external_with(url, &spy).is_ok());
        assert_eq!(calls.get(), 1, "spawn runs once for a safe URL");
        assert_eq!(forwarded.borrow().as_deref(), Some(url));
    }

    #[test]
    fn open_external_propagates_spawn_failure() {
        // If the program cannot be started, that is an error, not a panic.
        let result = open_external_with(
            "https://example.com/ok",
            |_program: &str, _args: &[String]| Err("boom".to_string()),
        );
        assert_eq!(result, Err("boom".to_string()));
    }

    #[test]
    fn spawn_detached_launches_a_harmless_command() {
        // Really start a command, one that makes a folder. This returns without
        // waiting for it.
        let dir = tempdir().expect("tempdir");
        let made = dir.path().join("made");
        let path = made.to_str().unwrap().to_string();
        #[cfg(windows)]
        let (program, args) = ("cmd", vec!["/C".to_string(), "mkdir".to_string(), path]);
        #[cfg(not(windows))]
        let (program, args) = ("mkdir", vec![path]);
        assert_eq!(spawn_detached(program, &args), Ok(()));
        let appeared = (0..3000).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            made.is_dir()
        });
        assert!(appeared, "the command did not run: there is no folder");
    }

    #[test]
    fn spawn_detached_maps_launch_failure_to_error() {
        // A program that does not exist gives an error, not a panic.
        assert!(spawn_detached("notepad-extra-nonexistent-program-xyz", &[]).is_err());
    }

    #[test]
    fn a_folder_in_the_place_of_a_file_is_not_one_that_cannot_be_read() {
        // Both are there, and only the words for a file say so (#519).
        let dir = tempfile::tempdir().expect("tempdir");
        let look = super::look_of(std::fs::metadata(dir.path()));
        assert_eq!(look, Err(std::io::ErrorKind::IsADirectory));
        assert_eq!(super::look_at(dir.path()), Some(look));
    }
}
