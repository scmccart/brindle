//! The attachment store's file work on Linux (OpenSpec change
//! `agents-prompt-context`, task 1.6a): directories private to the user
//! with the server directory's checks (a real directory, the user's own,
//! mode 0700), uploads appended to piece by piece and then sealed
//! read-only (0400, `agents-prompt-images`), and the reads, ranged reads,
//! removals and listings the core's store plan asks for
//! (`server/core/attachments.rs` decides; this only does).

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::dir::own_uid;
use super::files::open_regular;
use crate::server::platform::Listed;

/// Whether paths on this host are Windows paths.
pub const WINDOWS: bool = false;

/// The home an agent run with `env` has, which a link's and an
/// attachments directory's `~` stand for; with an empty `env`, the core's.
pub fn agent_home(env: &BTreeMap<String, String>) -> Option<String> {
    crate::pty::home_dir(env).map(|home| home.to_string_lossy().into_owned())
}

/// Creates `dir` (and missing parents) with mode 0700, or checks that the
/// existing one is a real directory of this user's that no one else can
/// enter. The error says why, for the client.
pub fn make_private(dir: &Path) -> io::Result<()> {
    make_private_for(dir, own_uid())
}

fn make_private_for(dir: &Path, uid: u32) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let metadata = fs::symlink_metadata(dir)?;
    let refuse = |why: String| Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
    if !metadata.is_dir() {
        return refuse("it is not a directory".into());
    }
    if metadata.uid() != uid {
        return refuse(format!("it belongs to uid {}, not {uid}", metadata.uid()));
    }
    let mode = metadata.mode() & 0o7777;
    if mode & 0o077 != 0 {
        return refuse(format!("its mode is {mode:04o}; it must be 0700"));
    }
    Ok(())
}

/// Starts an upload's `file` (OpenSpec change `agents-prompt-images`,
/// task 1.4), which must not exist yet: empty, the user's alone (0600).
pub fn create(file: &Path) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(file)
        .map(drop)
}

/// Writes `bytes` to `file`, which must not exist yet (a link there is
/// refused, never followed), the user's alone (0600), and flushed to disk:
/// the usage ledger's temporary file (OpenSpec change
/// `agents-usage-ledger`).
pub fn write_new(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(file)?;
    out.write_all(bytes)?;
    out.sync_all()
}

/// Appends `bytes` to an upload's `file`, refusing a link or a file that
/// isn't there.
pub fn append(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut out = OpenOptions::new()
        .append(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(file)?;
    out.write_all(bytes)
}

/// Seals a complete upload's `file`: written to disk and made read-only
/// (0400), so it is kept as it was sent.
pub fn seal(file: &Path) -> io::Result<()> {
    let out = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(file)?;
    out.sync_data()?;
    out.set_permissions(fs::Permissions::from_mode(0o400))
}

/// Starts a copy of a file an agent sent (OpenSpec change
/// `agents-sent-files`, decision 3) as `part`, the user's alone (0600), and
/// gives it open: it is written through that handle alone. One that a core
/// left there goes first.
pub fn begin_copy(part: &Path) -> io::Result<fs::File> {
    remove(part)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(part)
}

/// Gives the complete copy `out`, written as `part`, the name `file`,
/// read-only (0400). It isn't written to disk first: it is worth nothing
/// after a reboot, which ends its session.
pub fn finish_copy(out: fs::File, part: &Path, file: &Path) -> io::Result<()> {
    out.set_permissions(fs::Permissions::from_mode(0o400))?;
    drop(out);
    fs::rename(part, file)
}

/// At most `limit` bytes of `file` from byte `offset` (none past its end),
/// and its whole length. A link is refused, and so is anything but a regular
/// file, without waiting on it: an agent runs as this user, and may have put
/// a pipe there.
pub fn read_range(file: &Path, offset: u64, limit: u64) -> io::Result<(Vec<u8>, u64)> {
    let mut input = open_regular(file)?;
    let total = input.metadata()?.len();
    let mut bytes = Vec::new();
    if offset < total {
        input.seek(SeekFrom::Start(offset))?;
        input.take(limit).read_to_end(&mut bytes)?;
    }
    Ok((bytes, total))
}

/// Writes a store's marker, replacing one there.
pub fn write_marker(file: &Path, text: &str) -> io::Result<()> {
    fs::write(file, text)
}

/// Reads at most `limit` bytes of `file`, refusing what [`read_range`] does.
pub fn read(file: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let input = open_regular(file)?;
    let mut bytes = Vec::new();
    input.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Removes a kept text; one already gone is removed.
pub fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Removes a store directory and what is in it; one already gone is
/// removed.
pub fn remove_dir(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// What `dir` holds, links not followed; nothing when it doesn't exist.
pub fn list(dir: &Path) -> io::Result<Vec<Listed>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut listed = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_secs());
        listed.push(Listed {
            name: entry.file_name().to_string_lossy().into_owned(),
            dir: metadata.is_dir(),
            bytes: metadata.len(),
            modified,
        });
    }
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::dir::tests::TempDir;

    /// Writes `text` as an upload does: started, appended, sealed.
    fn write_once(file: &Path, text: &[u8]) -> io::Result<()> {
        create(file)?;
        append(file, text)?;
        seal(file)
    }

    /// Task 1.4: an upload's file grows by its pieces, is the user's alone
    /// while it does, and once sealed is read-only and refuses writes; a
    /// link is neither appended to nor read.
    #[test]
    fn an_upload_is_appended_to_then_sealed_read_only() {
        let temp = TempDir::new("store-upload");
        let file = temp.0.join("1");
        create(&file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(create(&file).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        append(&file, b"\x89PNG").unwrap();
        append(&file, b"\r\n").unwrap();
        seal(&file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o400);
        assert_eq!(read(&file, 100).unwrap(), b"\x89PNG\r\n");
        assert!(OpenOptions::new().write(true).open(&file).is_err(), "a sealed file refuses writes");
        assert!(append(&temp.0.join("missing"), b"x").is_err());
        let link = temp.0.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(append(&link, b"x").is_err() && seal(&link).is_err() && read_range(&link, 0, 1).is_err());
    }

    /// Task 1.4: a range read at the start, in the middle, at the end and
    /// past it, each with the whole length.
    #[test]
    fn a_range_is_read_at_the_start_the_middle_and_past_the_end() {
        let temp = TempDir::new("store-range");
        let file = temp.0.join("1");
        write_once(&file, b"0123456789").unwrap();
        assert_eq!(read_range(&file, 0, 4).unwrap(), (b"0123".to_vec(), 10));
        assert_eq!(read_range(&file, 4, 4).unwrap(), (b"4567".to_vec(), 10));
        assert_eq!(read_range(&file, 8, 4).unwrap(), (b"89".to_vec(), 10));
        assert_eq!(read_range(&file, 10, 4).unwrap(), (Vec::new(), 10));
        assert_eq!(read_range(&file, u64::MAX, 4).unwrap(), (Vec::new(), 10));
        assert!(read_range(&temp.0.join("2"), 0, 4).is_err());
    }

    /// `agents-sent-files`, task 2.2: a copy is the user's alone while it is
    /// written and once it has its name, replaces what was put under either
    /// name, and leads nowhere else.
    #[test]
    fn a_copy_gets_its_name_once_it_is_whole() {
        let temp = TempDir::new("store-copy");
        let (part, file) = (temp.0.join("7.part"), temp.0.join("7"));
        let outside = temp.0.join("outside");
        fs::write(&outside, "kept").unwrap();
        for at in [&part, &file] {
            std::os::unix::fs::symlink(&outside, at).unwrap();
        }
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;
        let mut out = begin_copy(&part).unwrap();
        out.write_all(b"copied").unwrap();
        assert_eq!(mode(&part), 0o600);
        finish_copy(out, &part, &file).unwrap();
        assert_eq!((fs::read(&file).unwrap(), mode(&file)), (b"copied".to_vec(), 0o400));
        assert!(!part.exists() && !fs::symlink_metadata(&file).unwrap().is_symlink());
        assert_eq!(fs::read(&outside).unwrap(), b"kept");
        // One left by a core that went is written anew.
        fs::write(&part, "half").unwrap();
        fs::set_permissions(&part, fs::Permissions::from_mode(0o400)).unwrap();
        drop(begin_copy(&part).unwrap());
        assert_eq!(fs::read(&part).unwrap(), b"");
        // A directory in its place isn't.
        remove(&file).unwrap();
        fs::create_dir(&file).unwrap();
        fs::write(file.join("in"), "x").unwrap();
        assert!(finish_copy(begin_copy(&part).unwrap(), &part, &file).is_err());
    }

    /// An agent runs as the user and can put anything in a store: reading it
    /// neither waits nor gives anything but a file's bytes.
    #[test]
    fn what_isnt_a_file_is_refused_without_waiting() {
        let temp = TempDir::new("store-odd");
        let pipe = temp.0.join("1");
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let dir = temp.0.join("2");
        fs::create_dir(&dir).unwrap();
        for odd in [&pipe, &dir] {
            assert!(read_range(odd, 0, 1).is_err() && read(odd, 1).is_err());
        }
    }

    #[test]
    fn a_store_directory_is_private_and_a_wider_or_linked_one_is_refused() {
        let temp = TempDir::new("store-dir");
        let dir = temp.0.join("cache/attachments/s");
        make_private(&dir).unwrap();
        for made in [&temp.0.join("cache"), &temp.0.join("cache/attachments"), &dir] {
            assert_eq!(fs::metadata(made).unwrap().permissions().mode() & 0o777, 0o700);
        }
        make_private(&dir).unwrap();
        let open = temp.0.join("open");
        fs::create_dir(&open).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(make_private(&open).unwrap_err().to_string().contains("0755"));
        assert!(
            make_private_for(&dir, own_uid() + 1)
                .unwrap_err()
                .to_string()
                .contains("belongs to uid")
        );
        let link = temp.0.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(make_private(&link).unwrap_err().to_string().contains("not a directory"));
    }

    #[test]
    fn a_text_is_written_once_read_only_read_back_and_removed() {
        let temp = TempDir::new("store-file");
        let file = temp.0.join("1");
        write_once(&file, b"ok\n").unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o400);
        assert_eq!(write_once(&file, b"again").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(read(&file, 100).unwrap(), b"ok\n");
        assert_eq!(read(&file, 2).unwrap(), b"ok");
        let link = temp.0.join("2");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(read(&link, 100).is_err(), "a link isn't read");
        assert!(write_once(&temp.0.join("3"), b"x").is_ok());
        let listed = list(&temp.0).unwrap();
        let mut names: Vec<_> = listed.iter().map(|l| l.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["1", "2", "3"]);
        assert!(listed.iter().all(|l| !l.dir && l.modified.is_some()));
        remove(&file).unwrap();
        remove(&file).unwrap();
        assert!(read(&file, 100).is_err());
        write_marker(&temp.0.join("expires"), "1\n").unwrap();
        write_marker(&temp.0.join("expires"), "2\n").unwrap();
        assert_eq!(fs::read_to_string(temp.0.join("expires")).unwrap(), "2\n");
        remove_dir(&temp.0).unwrap();
        remove_dir(&temp.0).unwrap();
        assert!(list(&temp.0).unwrap().is_empty());
    }
}
