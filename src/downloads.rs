//! Downloads on disk (OpenSpec change `agents-sent-files`, design decision
//! 8): the one place that writes a file an agent sent onto this machine, and
//! that removes one. What a download is called, which file is shown, and
//! what a sweep removes are `agent::model::downloads`'; this only does it.
//!
//! ```text
//! <sessions>/<session's store>/brindle-downloads    what Brindle made here, and when it was last used
//! <sessions>/<session's store>/<send>/<file name>   a complete download
//! <sessions>/<session's store>/<send>/brindle-<16 hex>.part   one being written
//! ```
//!
//! - **Private.** Every folder is made for the user alone, and one that is a
//!   link, another user's, or open to others is refused, never followed.
//! - **Whole or not there.** A download is written under a name of its own
//!   and gets its final one once it is complete, which fails when that name
//!   is taken: nothing is ever overwritten. Dropping a [`Download`] removes
//!   what it wrote.
//! - **Not to be run.** It has no execute permission, and on Windows one from
//!   a remote is marked as from another computer before it has any bytes.
//! - **Removed by record.** A sweep removes only the files that the folder's
//!   record names and the parts above, then the folders if nothing else is in
//!   them, so a file the user put there stays, and so does its folder.
//!
//! Everything here does IO, so it runs on the background executor
//! (`process R13`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use crate::settings::SessionsDir;

/// Environment variable naming the directory downloads go in, in place of
/// `.brindle/sessions` in the home directory.
pub const DIR_ENV: &str = "BRINDLE_SESSIONS_DIR";

/// A session folder's record: a line `<send>/<file name>` for each download
/// that was made there, and its time is when one was last made or shown.
const RECORD: &str = "brindle-downloads";

/// The most of a record that is read. A line is under 200 bytes.
const RECORD_LIMIT: u64 = 4 * 1024 * 1024;

/// Where downloads go, as [`DIR_ENV`] says it. `main` reads it once into
/// `Settings`.
pub fn dir_from_env() -> Option<SessionsDir> {
    dir_named(std::env::var_os(DIR_ENV), dirs::home_dir())
}

/// [`dir_from_env`] for a variable's value (empty counts as unset) and a
/// home directory. A directory that is named and can't be used is none at
/// all, and never the home's.
pub fn dir_named(value: Option<OsString>, home: Option<PathBuf>) -> Option<SessionsDir> {
    match value.filter(|dir| !dir.is_empty()).map(PathBuf::from) {
        Some(dir) => {
            let name = dir.file_name()?.to_owned();
            let base = dir.parent()?.to_path_buf();
            dir.is_absolute().then_some(SessionsDir { base, below: vec![name] })
        }
        None => Some(SessionsDir { base: home?, below: vec![".brindle".into(), "sessions".into()] }),
    }
}

/// Where a download is: the session's folder, the send's, and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub session: String,
    pub send: String,
    pub name: String,
}

/// Which machine a download comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The agent runs here: a copy of a file of this machine.
    Here,
    Remote,
}

fn refuse(path: &Path, why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("{} {why}", path.display()))
}

/// `name` below `dir`, which it can't lead out of.
fn below(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(part)), None) if part == name => Ok(dir.join(name)),
        _ => Err(refuse(dir, "can't hold a file of that name")),
    }
}

/// `path`'s metadata, its last link not followed; none when nothing is there.
fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether `path` is a folder that can be used: `false` when nothing is
/// there, and an error for a link and anything else, or, for one that holds
/// downloads (`private`), a folder that others can enter.
fn is_folder(path: &Path, private: bool) -> io::Result<bool> {
    let Some(found) = metadata(path)? else { return Ok(false) };
    if found.file_type().is_symlink() {
        return Err(refuse(path, "is a link, and Brindle doesn't follow it"));
    }
    if !found.is_dir() {
        return Err(refuse(path, "isn't a folder"));
    }
    match access(path, &found, private) {
        Some(why) => Err(refuse(path, why)),
        None => Ok(true),
    }
}

/// Makes the folder `path`, for the user alone, unless a usable one is
/// there. Its parent must be.
fn make_folder(path: &Path, private: bool) -> io::Result<()> {
    match create_private(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        Ok(()) | Err(_) => match is_folder(path, private)? {
            true => Ok(()),
            false => Err(io::ErrorKind::NotFound.into()),
        },
    }
}

/// The sessions' directory, with the links above it followed: what is above
/// the home, or the directory that [`DIR_ENV`] names, is the user's. None
/// when it isn't there; `make` makes it.
fn root(dir: &SessionsDir, make: bool) -> io::Result<Option<PathBuf>> {
    if make {
        fs::create_dir_all(&dir.base)?;
    }
    // Without the `\\?\` that Explorer doesn't take.
    let mut path = match dunce::canonicalize(&dir.base) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        found => found?,
    };
    for name in &dir.below {
        path.push(name);
        if make {
            make_folder(&path, false)?;
        } else if !is_folder(&path, false)? {
            return Ok(None);
        }
    }
    Ok(Some(path))
}

/// The complete download at `spot`, if it is there: its path, for the file
/// manager. Something else of its name is an error.
pub fn existing(dir: &SessionsDir, spot: &Spot) -> io::Result<Option<String>> {
    let Some(root) = root(dir, false)? else { return Ok(None) };
    let session = below(&root, &spot.session)?;
    let send = below(&session, &spot.send)?;
    if !is_folder(&session, true)? || !is_folder(&send, true)? {
        return Ok(None);
    }
    let file = below(&send, &spot.name)?;
    match metadata(&file)? {
        None => Ok(None),
        Some(found) if found.is_file() => shown(&file).map(Some),
        Some(_) => Err(refuse(&file, "isn't a file, and Brindle doesn't replace it")),
    }
}

/// `path` as the file manager is given it.
fn shown(path: &Path) -> io::Result<String> {
    path.to_str().map(str::to_string).ok_or_else(|| refuse(path, "isn't text"))
}

/// Notes that a download of `session` was shown, which keeps it from the
/// next sweeps.
pub fn note_shown(dir: &SessionsDir, session: &str) -> io::Result<()> {
    let Some(root) = root(dir, false)? else { return Ok(()) };
    let session = below(&root, session)?;
    if is_folder(&session, true)? {
        record(&session, "")?.set_modified(SystemTime::now())?;
    }
    Ok(())
}

/// The record of the session's folder `session`, with `line` added: open for
/// adding only, so two Brindles don't lose each other's lines.
fn record(session: &Path, line: &str) -> io::Result<File> {
    let path = session.join(RECORD);
    if metadata(&path)?.is_some_and(|found| !found.is_file()) {
        return Err(refuse(&path, "isn't a file"));
    }
    let mut file = private(OpenOptions::new().append(true).create(true)).open(&path)?;
    if !line.is_empty() {
        file.write_all(line.as_bytes())?;
    }
    Ok(file)
}

/// A download on its way. Dropped before [`Download::finish`], it leaves
/// nothing behind.
#[derive(Debug)]
pub struct Download {
    /// None once it is closed.
    out: Option<File>,
    /// What it is written as; empty once it has its final name.
    part: PathBuf,
    session: PathBuf,
    file: PathBuf,
    line: String,
}

impl Download {
    /// Starts one for `spot`, making its folders.
    pub fn begin(dir: &SessionsDir, spot: &Spot, from: From) -> io::Result<Self> {
        let root = root(dir, true)?.ok_or(io::ErrorKind::NotFound)?;
        let session = below(&root, &spot.session)?;
        let send = below(&session, &spot.send)?;
        make_folder(&session, true)?;
        // The folder is in use from now on, to any sweep.
        record(&session, "")?.set_modified(SystemTime::now())?;
        make_folder(&send, true)?;
        let file = below(&send, &spot.name)?;
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let part = send.join(part_name(u64::from_ne_bytes(random)));
        let out = private(OpenOptions::new().write(true).create_new(true)).open(&part)?;
        let line = format!("{}/{}\n", spot.send, spot.name);
        let download = Self { out: Some(out), part, session, file, line };
        if from == From::Remote
            && let Err(error) = mark_remote(&download.part)
        {
            // A volume with no streams: the file is still not one to run.
            log::warn!("a download in {} isn't marked as from another computer: {error}", send.display());
        }
        Ok(download)
    }

    /// Adds the next piece.
    pub fn write(&mut self, piece: &[u8]) -> io::Result<()> {
        self.out.as_mut().ok_or(io::ErrorKind::BrokenPipe)?.write_all(piece)
    }

    /// Gives the complete download its name, and that path. A file that came
    /// to be there meanwhile, another Brindle's or window's, is it.
    pub fn finish(mut self) -> io::Result<String> {
        // On the disk before it has its name: a complete download is never
        // written again, so half of one after a power cut would stay.
        if let Some(out) = self.out.take() {
            out.sync_data()?;
        }
        // Noted first, so what has a final name is always in the record.
        record(&self.session, &self.line)?;
        match rename_new(&self.part, &self.file) {
            Ok(()) => self.part = PathBuf::new(),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                if !metadata(&self.file)?.is_some_and(|found| found.is_file()) {
                    return Err(refuse(&self.file, "isn't a file, and Brindle doesn't replace it"));
                }
            }
            Err(error) => return Err(error),
        }
        shown(&self.file)
    }
}

impl Drop for Download {
    /// Removes what was written of a download that ended early. A quit drops
    /// it in the quit path (`Agent::quit_with`, `process R16`); what a crash
    /// leaves goes with a sweep.
    fn drop(&mut self) {
        // Closed first, for Windows.
        self.out = None;
        if !self.part.as_os_str().is_empty()
            && let Err(error) = fs::remove_file(&self.part)
            && error.kind() != io::ErrorKind::NotFound
        {
            log::warn!("couldn't remove {}: {error}", self.part.display());
        }
    }
}

fn part_name(random: u64) -> String {
    format!("brindle-{random:016x}.part")
}

/// Whether `name` is one that [`part_name`] gives.
fn is_part(name: &str) -> bool {
    let random = name.strip_prefix("brindle-").and_then(|name| name.strip_suffix(".part"));
    random.is_some_and(|random| random.len() == 16 && random.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// A session's folder, as a sweep finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSession {
    pub name: String,
    /// When a download in it was last written or shown, in seconds since
    /// 1970.
    pub used: u64,
    pub sends: Vec<FoundSend>,
}

/// A send's folder: its name, what Brindle's files in it hold, and when the
/// newest was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSend {
    pub name: String,
    pub bytes: u64,
    pub written: u64,
}

fn seconds(found: &Metadata) -> u64 {
    found.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_secs())
}

/// The folders in `dir` by name, links and files left out.
fn folders(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        // `file_type` follows no link.
        if entry.file_type()?.is_dir()
            && let Ok(name) = entry.file_name().into_string()
        {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Brindle's own files in each send's folder of the session's folder
/// `session`: the downloads its record names, and the parts.
fn own_files(session: &Path) -> io::Result<BTreeMap<String, BTreeSet<String>>> {
    let mut own: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let path = session.join(RECORD);
    if metadata(&path)?.is_some_and(|found| found.is_file()) {
        let mut text = Vec::new();
        File::open(&path)?.take(RECORD_LIMIT).read_to_end(&mut text)?;
        for line in String::from_utf8_lossy(&text).lines() {
            if let Some((send, name)) = line.split_once('/')
                && below(session, send).is_ok()
                && below(session, name).is_ok()
            {
                own.entry(send.to_string()).or_default().insert(name.to_string());
            }
        }
    }
    // A send's folder is a number, and is Brindle's with nothing in it too:
    // what a download that ended early left.
    for send in folders(session)?.into_iter().filter(|name| name.bytes().all(|b| b.is_ascii_digit())) {
        let files = own.entry(send.clone()).or_default();
        for entry in fs::read_dir(session.join(&send))? {
            files.extend(entry?.file_name().into_string().ok().filter(|name| is_part(name)));
        }
    }
    Ok(own)
}

/// Every session's folder that holds downloads: one with a record. Any other
/// folder there isn't Brindle's, and one that can't be read is left alone.
pub fn list(dir: &SessionsDir) -> io::Result<Vec<FoundSession>> {
    let Some(root) = root(dir, false)? else { return Ok(Vec::new()) };
    let sessions = folders(&root)?.into_iter().filter_map(|name| match look_at(&root.join(&name), &name) {
        Ok(found) => found,
        Err(error) => {
            log::debug!("not sweeping the downloads in {name}: {error}");
            None
        }
    });
    Ok(sessions.collect())
}

/// The session's folder `session`, called `name`; none without a record.
fn look_at(session: &Path, name: &str) -> io::Result<Option<FoundSession>> {
    let record = metadata(&session.join(RECORD))?.filter(Metadata::is_file);
    let (Some(record), true) = (record, is_folder(session, false)?) else { return Ok(None) };
    let mut used = seconds(&record);
    let mut sends = Vec::new();
    for (send, files) in own_files(session)? {
        let folder = session.join(&send);
        if !matches!(is_folder(&folder, false), Ok(true)) {
            continue;
        }
        let (mut bytes, mut written) = (0u64, 0);
        for file in files {
            if let Some(found) = metadata(&folder.join(file))?.filter(Metadata::is_file) {
                bytes = bytes.saturating_add(found.len());
                written = seconds(&found).max(written);
            }
        }
        used = used.max(written);
        sends.push(FoundSend { name: send, bytes, written });
    }
    Ok(Some(FoundSession { name: name.to_string(), used, sends }))
}

/// Removes Brindle's files in the session's folder `found`, or in its send
/// `send` alone, and the folders that are then empty. It looks again first:
/// one that was used since it was found is left. Gives what couldn't be
/// removed, such as a file that a program has open on Windows; it stays for
/// the next sweep.
pub fn remove(dir: &SessionsDir, found: &FoundSession, send: Option<&str>) -> Vec<io::Error> {
    let removed = || -> io::Result<Vec<io::Error>> {
        let Some(root) = root(dir, false)? else { return Ok(Vec::new()) };
        let session = below(&root, &found.name)?;
        let Some(now) = look_at(&session, &found.name)? else { return Ok(Vec::new()) };
        let same = match send {
            None => now.used == found.used,
            Some(send) => {
                let of = |session: &FoundSession| session.sends.iter().find(|own| own.name == send).cloned();
                of(&now) == of(found)
            }
        };
        if !same {
            return Ok(Vec::new());
        }
        let mut failed = Vec::new();
        for (name, files) in own_files(&session)?.into_iter().filter(|(name, _)| send.is_none_or(|send| send == name)) {
            let folder = below(&session, &name)?;
            if !matches!(is_folder(&folder, false), Ok(true)) {
                continue;
            }
            for file in files {
                let file = below(&folder, &file)?;
                if metadata(&file)?.is_some_and(|found| found.is_file())
                    && let Err(error) = fs::remove_file(&file)
                {
                    failed.push(io::Error::new(error.kind(), format!("{}: {error}", file.display())));
                }
            }
            // It stays while anything else is in it.
            fs::remove_dir(&folder).ok();
        }
        if send.is_none() && failed.is_empty() {
            let only_the_record = fs::read_dir(&session)?.all(|entry| entry.is_ok_and(|entry| entry.file_name() == RECORD));
            if only_the_record {
                fs::remove_file(session.join(RECORD))?;
                fs::remove_dir(&session)?;
            }
        }
        Ok(failed)
    };
    removed().unwrap_or_else(|error| vec![io::Error::new(error.kind(), format!("{}: {error}", found.name))])
}

/// Makes one folder that the user alone can enter.
#[cfg(unix)]
fn create_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;

    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(windows)]
fn create_private(path: &Path) -> io::Result<()> {
    brindle_remote_protocol::win::create_private_dir(path)
}

#[cfg(not(any(unix, windows)))]
fn create_private(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

/// Why the folder `path` isn't one to put downloads in, by who may use it:
/// another user's, one that others can change, or, when it has to be
/// `private`, one they can enter.
#[cfg(unix)]
fn access(_path: &Path, found: &Metadata, private: bool) -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt as _;

    // SAFETY: it only reads this process's id, and can't fail.
    let own = unsafe { libc::getuid() };
    if found.uid() != own {
        Some("belongs to another user")
    } else if found.mode() & 0o022 != 0 {
        Some("can be changed by other users")
    } else if private && found.mode() & 0o077 != 0 {
        Some("can be entered by other users")
    } else {
        None
    }
}

/// On Windows a folder that Brindle made keeps the access it was given,
/// which one that holds downloads is given again.
#[cfg(windows)]
fn access(path: &Path, _found: &Metadata, private: bool) -> Option<&'static str> {
    match private.then(|| brindle_remote_protocol::win::protect_dir(path)) {
        Some(Err(_)) => Some("can't be kept to the user alone"),
        Some(Ok(())) | None => None,
    }
}

#[cfg(not(any(unix, windows)))]
fn access(_path: &Path, _found: &Metadata, _private: bool) -> Option<&'static str> {
    None
}

/// `options` for a file that the user alone reads and that can't be run, and
/// that follows no link. On Windows it takes its folder's access.
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options
}

/// Marks the file at `path` as from another computer, so that Windows warns
/// before it opens it, as of a file from the internet.
#[cfg(windows)]
fn mark_remote(path: &Path) -> io::Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n")
}

/// Only Windows has such a mark.
#[cfg(not(windows))]
fn mark_remote(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Gives `from` the name `to`, unless something has it.
#[cfg(target_os = "linux")]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt as _;

    let text = |path: &Path| std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
    let (old, new) = (text(from)?, text(to)?);
    // SAFETY: two NUL-terminated paths that outlive the call.
    let renamed = unsafe { libc::renameat2(libc::AT_FDCWD, old.as_ptr(), libc::AT_FDCWD, new.as_ptr(), libc::RENAME_NOREPLACE) };
    if renamed == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        // A file system that has no such rename.
        Some(libc::EINVAL | libc::ENOSYS) => link_new(from, to),
        Some(_) | None => Err(error),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    link_new(from, to)
}

/// As a rename that replaces nothing: a second name, then the first removed.
#[cfg(not(windows))]
fn link_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::HSTRING;

    // SAFETY: two NUL-terminated paths that outlive the call. Without
    // `MOVEFILE_REPLACE_EXISTING` it fails when `to` is there.
    unsafe { MoveFileExW(&HSTRING::from(from.as_os_str()), &HSTRING::from(to.as_os_str()), MOVE_FILE_FLAGS(0)) }
        .map_err(brindle_remote_protocol::win::os)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::time::Duration;

    const STORE: &str = "20261223-0123456789abcdef";

    fn sessions(temp: &TempDir) -> SessionsDir {
        dir_named(Some(temp.path().join("sessions").into()), None).expect("a directory")
    }

    fn spot(send: &str, name: &str) -> Spot {
        Spot { session: STORE.into(), send: send.into(), name: name.into() }
    }

    fn written(dir: &SessionsDir, spot: &Spot, bytes: &[u8]) -> io::Result<String> {
        let mut download = Download::begin(dir, spot, From::Remote)?;
        download.write(bytes)?;
        download.finish()
    }

    /// The names in `dir`, the parts' as `part`.
    fn names(dir: &Path) -> Vec<String> {
        let entries = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = entries.map(|name| if is_part(&name) { "part".into() } else { name }).collect();
        names.sort();
        names
    }

    fn dated(path: &Path, days: u64) {
        let time = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        // Appending changes the time as writing does, whatever the platform.
        OpenOptions::new().append(true).open(path).unwrap().set_modified(time).unwrap();
    }

    /// `BRINDLE_SESSIONS_DIR` is the directory, and one that can't be used is
    /// none, never the home's.
    #[test]
    fn the_directory_is_the_variables_or_the_homes() {
        let home = std::env::temp_dir().join("home");
        let named = |value: &str| dir_named(Some(value.into()), Some(home.clone()));
        let own = SessionsDir { base: home.clone(), below: vec![".brindle".into(), "sessions".into()] };
        assert_eq!(dir_named(None, Some(home.clone())), Some(own.clone()));
        assert_eq!(named(""), Some(own), "empty counts as unset");
        let given = std::env::temp_dir().join("t").join("s");
        assert_eq!(named(given.to_str().unwrap()), Some(SessionsDir { base: std::env::temp_dir().join("t"), below: vec!["s".into()] }));
        assert_eq!(named("sessions"), None, "read against whatever Brindle was started in");
        assert_eq!(dir_named(None, None), None);
    }

    /// A download has its name only once it is whole, and is found by it
    /// afterwards; one that ends early leaves nothing.
    #[test]
    fn a_download_has_its_name_once_it_is_whole() {
        let temp = TempDir::new("downloads-whole");
        let dir = sessions(&temp);
        let at = spot("7", "chart one.csv");
        assert_eq!(existing(&dir, &at).unwrap(), None, "no folder is there, and looking makes none");
        assert!(!temp.path().join("sessions").exists());
        let mut download = Download::begin(&dir, &at, From::Remote).unwrap();
        download.write(b"a,b\n").unwrap();
        let send = temp.path().join("sessions").join(STORE).join("7");
        assert_eq!(names(&send), ["part"]);
        assert_eq!(existing(&dir, &at).unwrap(), None);
        download.write(b"1,2\n").unwrap();
        let path = download.finish().unwrap();
        assert_eq!(names(&send), ["chart one.csv"]);
        assert_eq!(fs::read(&path).unwrap(), b"a,b\n1,2\n");
        assert_eq!(existing(&dir, &at).unwrap(), Some(path));

        let broken = Download::begin(&dir, &spot("8", "x"), From::Here).unwrap();
        drop(broken);
        assert_eq!(names(&send.with_file_name("8")), [""; 0]);
    }

    /// The spec's "A download already there SHALL be shown again and never
    /// overwritten": an edited one, and one that another Brindle finished
    /// first.
    #[test]
    fn a_file_already_there_is_left_alone() {
        let temp = TempDir::new("downloads-there");
        let dir = sessions(&temp);
        let at = spot("1", "a.txt");
        let mut first = Download::begin(&dir, &at, From::Remote).unwrap();
        let mut second = Download::begin(&dir, &at, From::Remote).unwrap();
        first.write(b"sent").unwrap();
        second.write(b"sent").unwrap();
        let path = first.finish().unwrap();
        fs::write(&path, "edited").unwrap();
        assert_eq!(second.finish().unwrap(), path);
        assert_eq!(fs::read(&path).unwrap(), b"edited");
        assert_eq!(names(Path::new(&path).parent().unwrap()), ["a.txt"]);
        // A folder of its name isn't it.
        let at = spot("1", "b.txt");
        let download = Download::begin(&dir, &at, From::Remote).unwrap();
        fs::create_dir(Path::new(&path).with_file_name("b.txt")).unwrap();
        assert!(download.finish().is_err());
        assert!(existing(&dir, &at).is_err());
        assert_eq!(names(Path::new(&path).parent().unwrap()), ["a.txt", "b.txt"]);
    }

    /// Whatever a caller names, it is one name below the folder.
    #[test]
    fn no_name_leads_out_of_the_folder() {
        let temp = TempDir::new("downloads-names");
        let dir = sessions(&temp);
        for name in ["..", ".", "", "a/b", "../x", "/etc/x", "a/", "./a"] {
            assert!(written(&dir, &spot("1", name), b"x").is_err(), "{name:?}");
            assert!(written(&dir, &spot(name, "x"), b"x").is_err(), "{name:?}");
            assert!(written(&dir, &Spot { session: name.into(), ..spot("1", "x") }, b"x").is_err(), "{name:?}");
        }
        assert_eq!(names(temp.path()), ["sessions"]);
    }

    /// Folders and files are the user's alone, and nothing can be run,
    /// whatever the process's mask.
    #[cfg(unix)]
    #[test]
    fn a_download_is_the_users_alone_and_cant_be_run() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = TempDir::new("downloads-mode");
        let path = written(&sessions(&temp), &spot("1", "run.sh"), b"#!/bin/sh\n").unwrap();
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(Path::new(&path)), 0o600);
        for folder in Path::new(&path).ancestors().skip(1).take(3) {
            assert_eq!(mode(folder), 0o700, "{}", folder.display());
        }
    }

    /// A link in the place of a folder, of the file, or of the record is
    /// refused, and what it leads to is untouched; so is a folder that others
    /// can enter. A link above the directory is the user's own.
    #[cfg(unix)]
    #[test]
    fn no_link_is_followed_and_no_open_folder_used() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let temp = TempDir::new("downloads-links");
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("kept"), "kept").unwrap();
        let at = spot("1", "a.txt");
        let place = |parts: &[&str]| parts.iter().fold(temp.path().to_path_buf(), |path, part| path.join(part));
        for (case, link) in [("root", vec!["root"]), ("session", vec!["session", STORE]), ("send", vec!["send", STORE, "1"])] {
            let link = place(&link);
            let parent = link.parent().unwrap();
            fs::create_dir_all(parent).unwrap();
            for folder in parent.ancestors().take_while(|folder| *folder != temp.path()) {
                fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
            }
            symlink(&outside, &link).unwrap();
            let dir = dir_named(Some(place(&[case]).into()), None).unwrap();
            assert!(written(&dir, &at, b"x").unwrap_err().to_string().contains("is a link"), "{case}");
            assert!(existing(&dir, &at).is_err(), "{case}");
        }
        let dir = dir_named(Some(place(&["file"]).into()), None).unwrap();
        let path = PathBuf::from(written(&dir, &at, b"x").unwrap());
        fs::remove_file(&path).unwrap();
        symlink(outside.join("kept"), &path).unwrap();
        assert!(written(&dir, &at, b"x").is_err());
        assert!(existing(&dir, &at).is_err());
        let record = path.parent().unwrap().with_file_name(RECORD);
        fs::remove_file(&record).unwrap();
        symlink(outside.join("kept"), &record).unwrap();
        assert!(written(&dir, &spot("1", "b.txt"), b"x").is_err());
        assert_eq!(names(&outside), ["kept"]);
        assert_eq!(fs::read(outside.join("kept")).unwrap(), b"kept");

        let above = temp.path().join("above");
        symlink(&outside, &above).unwrap();
        let through = written(&dir_named(Some(above.join("s").into()), None).unwrap(), &at, b"x").unwrap();
        let real = fs::canonicalize(&outside).unwrap();
        assert!(Path::new(&through).starts_with(&real), "{through} is a path with no link, which the file manager's check takes");

        let open = place(&["open", STORE]);
        fs::create_dir_all(&open).unwrap();
        for folder in [&open, &place(&["open"])] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let dir = dir_named(Some(place(&["open"]).into()), None).unwrap();
        assert!(written(&dir, &at, b"x").unwrap_err().to_string().contains("entered by other users"));
        fs::set_permissions(place(&["open"]), fs::Permissions::from_mode(0o777)).unwrap();
        assert!(written(&dir, &at, b"x").unwrap_err().to_string().contains("changed by other users"));
    }

    /// On Windows a remote's file is marked before it has its name, and a
    /// file of this machine isn't.
    #[cfg(windows)]
    #[test]
    fn a_remotes_file_is_marked_as_from_another_computer() {
        let temp = TempDir::new("downloads-mark");
        let dir = sessions(&temp);
        let download = Download::begin(&dir, &spot("1", "a.exe"), From::Remote).unwrap();
        let mark = |path: &str| fs::read_to_string(format!("{path}:Zone.Identifier"));
        assert!(mark(download.part.to_str().unwrap()).unwrap().contains("ZoneId=3"));
        let path = download.finish().unwrap();
        assert!(mark(&path).unwrap().contains("ZoneId=3"));
        let own = Download::begin(&dir, &spot("1", "b.exe"), From::Here).unwrap().finish().unwrap();
        assert!(mark(&own).is_err());
    }

    fn used(found: &[FoundSession]) -> Vec<(String, Vec<(String, u64)>)> {
        let sends = |found: &FoundSession| found.sends.iter().map(|send| (send.name.clone(), send.bytes)).collect();
        found.iter().map(|found| (found.name.clone(), sends(found))).collect()
    }

    /// A sweep finds Brindle's own files alone, and showing one makes its
    /// session new again.
    #[test]
    fn a_sweep_finds_what_brindle_made_and_when_it_was_used() {
        let temp = TempDir::new("downloads-list");
        let dir = sessions(&temp);
        assert_eq!(list(&dir).unwrap(), []);
        let path = PathBuf::from(written(&dir, &spot("3", "a.txt"), b"12345").unwrap());
        let session = path.parent().unwrap().parent().unwrap().to_path_buf();
        fs::write(path.with_file_name("mine.txt"), "the user's own").unwrap();
        fs::write(session.parent().unwrap().join("notes"), "x").unwrap();
        fs::write(path.with_file_name(part_name(7)), "123").unwrap();
        assert_eq!(used(&list(&dir).unwrap()), [(STORE.to_string(), vec![("3".to_string(), 8)])]);
        for file in [&path, &path.with_file_name(part_name(7)), &session.join(RECORD)] {
            dated(file, 20);
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let age = |found: Vec<FoundSession>| (now - found[0].used) / (24 * 60 * 60);
        assert_eq!(age(list(&dir).unwrap()), 20);
        dated(&path, 3);
        assert_eq!(age(list(&dir).unwrap()), 3, "an edit is a use");
        note_shown(&dir, STORE).unwrap();
        assert_eq!(age(list(&dir).unwrap()), 0);
    }

    /// Removing takes Brindle's files and leaves the user's, with its folder;
    /// with none of those everything goes.
    #[test]
    fn removing_leaves_what_brindle_didnt_make() {
        let temp = TempDir::new("downloads-remove");
        let dir = sessions(&temp);
        let path = PathBuf::from(written(&dir, &spot("3", "a.txt"), b"1").unwrap());
        written(&dir, &spot("4", "b.txt"), b"2").unwrap();
        written(&dir, &spot("4", "c.txt"), b"3").unwrap();
        // One that ended early left its folder.
        drop(Download::begin(&dir, &spot("4", "d.txt"), From::Remote).unwrap());
        drop(Download::begin(&dir, &spot("5", "e.txt"), From::Remote).unwrap());
        let session = path.parent().unwrap().parent().unwrap().to_path_buf();
        let mine = path.with_file_name("mine.txt");
        fs::write(&mine, "the user's own").unwrap();
        let found = |dir: &SessionsDir| list(dir).unwrap().remove(0);
        assert!(remove(&dir, &found(&dir), Some("4")).is_empty());
        assert_eq!(names(&session), ["3", "5", RECORD]);
        assert!(remove(&dir, &found(&dir), None).is_empty());
        assert_eq!(names(&session), ["3", RECORD]);
        assert_eq!(names(path.parent().unwrap()), ["mine.txt"]);
        fs::remove_file(&mine).unwrap();
        assert!(remove(&dir, &found(&dir), None).is_empty());
        assert_eq!(names(session.parent().unwrap()), [""; 0]);
    }

    /// The other Brindle's: one used between the look and the removal stays.
    #[test]
    fn what_was_used_since_it_was_found_stays() {
        let temp = TempDir::new("downloads-race");
        let dir = sessions(&temp);
        let path = PathBuf::from(written(&dir, &spot("3", "a.txt"), b"1").unwrap());
        let session = path.parent().unwrap().parent().unwrap().to_path_buf();
        dated(&path, 20);
        dated(&session.join(RECORD), 20);
        let old = list(&dir).unwrap().remove(0);
        note_shown(&dir, STORE).unwrap();
        assert!(remove(&dir, &old, None).is_empty());
        assert!(path.exists());
        // A part another Brindle writes into the send.
        let busy = Download::begin(&dir, &spot("3", "b.txt"), From::Remote).unwrap();
        assert!(remove(&dir, &old, Some("3")).is_empty());
        assert!(path.exists());
        drop(busy);
        assert!(remove(&dir, &old, Some("3")).is_empty());
        assert!(!path.exists(), "nothing changed in it after all");
    }

    /// Neither a sweep's look nor its removal follows a link, and a record
    /// that names something elsewhere leads nowhere.
    #[cfg(unix)]
    #[test]
    fn a_sweep_follows_no_link_and_no_record() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new("downloads-sweep-links");
        let dir = sessions(&temp);
        let outside = temp.path().join("outside");
        create_private(&outside).unwrap();
        fs::write(outside.join("a.txt"), "kept").unwrap();
        let path = PathBuf::from(written(&dir, &spot("3", "a.txt"), b"1").unwrap());
        let session = path.parent().unwrap().parent().unwrap().to_path_buf();
        // The send's folder is a link now, and so is another session.
        fs::remove_file(&path).unwrap();
        fs::remove_dir(path.parent().unwrap()).unwrap();
        symlink(&outside, session.join("3")).unwrap();
        symlink(&outside, session.with_file_name("20261223-000000000000000f")).unwrap();
        let mut lines = fs::read_to_string(session.join(RECORD)).unwrap();
        lines.push_str("../outside/a.txt\n3/../../../outside/a.txt\n/a.txt\n..\n4/a.txt\n");
        fs::write(session.join(RECORD), lines).unwrap();
        // A file that became a link: the link isn't Brindle's either.
        create_private(&session.join("4")).unwrap();
        symlink(outside.join("a.txt"), session.join("4").join("a.txt")).unwrap();
        let found = list(&dir).unwrap();
        assert_eq!(used(&found), [(STORE.to_string(), vec![("4".to_string(), 0)])]);
        remove(&dir, &found[0], None);
        assert_eq!(fs::read(outside.join("a.txt")).unwrap(), b"kept");
        assert_eq!(names(&session), ["3", "4", RECORD]);
    }

    /// The spec's file that can't be removed: the rest goes, and it stays for
    /// the next sweep.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cant_be_removed_stays_for_the_next_sweep() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = TempDir::new("downloads-stuck");
        let dir = sessions(&temp);
        let stuck = PathBuf::from(written(&dir, &spot("3", "a.txt"), b"1").unwrap());
        let other = PathBuf::from(written(&dir, &spot("4", "b.txt"), b"1").unwrap());
        let mode = |mode: u32| fs::set_permissions(stuck.parent().unwrap(), fs::Permissions::from_mode(mode)).unwrap();
        mode(0o500);
        // SAFETY: it only reads this process's id. Root removes it anyway.
        let root = unsafe { libc::getuid() } == 0;
        let failed = remove(&dir, &list(&dir).unwrap()[0], None);
        mode(0o700);
        assert_eq!(failed.len(), usize::from(!root), "{failed:?}");
        assert!(!other.exists() && (stuck.exists() || root));
        assert!(remove(&dir, &list(&dir).unwrap()[0], None).is_empty() && !stuck.exists());
    }
}
