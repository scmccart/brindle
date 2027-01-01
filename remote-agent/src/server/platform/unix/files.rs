//! A file search's directory reads on Linux (OpenSpec change
//! `agents-file-mentions`, design decision 3): one directory's entries,
//! links not followed into, a name that isn't UTF-8 left out, and a name
//! starting with `.` hidden. What is listed and descended is decided by
//! `server/core/files.rs`; this only reads.

use std::fs;
use std::io;
use std::path::Path;

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::pty::home_dir;
use crate::server::platform::{DirEntry, EntryKind, Folders, PathStyle};

/// How this host writes its paths (OpenSpec change `agents-directory-picker`).
pub const PATH_STYLE: PathStyle = PathStyle::Posix;

/// The user's home directory, as a spawned agent's `~` is
/// ([`crate::pty::home_dir`] with no request environment).
pub fn home_directory() -> Option<PathBuf> {
    home_dir(&BTreeMap::new())
}

/// The folders of `dir`, reading at most `limit` entries: links to
/// directories count, since a person typing a path follows them.
pub fn read_folders(dir: &Path, limit: usize) -> io::Result<Folders> {
    let mut found = Folders::default();
    for (read, entry) in fs::read_dir(dir)?.enumerate() {
        if read >= limit {
            found.truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if fs::metadata(entry.path()).is_ok_and(|target| target.is_dir()) {
            found.names.push(name);
        }
    }
    Ok(found)
}

/// What `dir` holds, in no order. A link is a [`EntryKind::File`] when it
/// leads to a file (looked at, not followed into), else
/// [`EntryKind::Other`]; it is never a [`EntryKind::Dir`].
pub fn read_dir(dir: &Path) -> io::Result<Vec<DirEntry>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let kind = if file_type.is_symlink() {
            match fs::metadata(entry.path()) {
                Ok(target) if target.is_file() => EntryKind::File,
                Ok(_) | Err(_) => EntryKind::Other,
            }
        } else if file_type.is_dir() {
            EntryKind::Dir
        } else if file_type.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };
        let hidden = name.starts_with('.');
        found.push(DirEntry { name, kind, hidden });
    }
    Ok(found)
}

/// Whether the open `file` is this user's (OpenSpec change
/// `agents-rules-joined-commands`, design decision 7).
pub fn is_own(file: &fs::File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.uid() == super::dir::own_uid())
}

/// `path` opened for reading when it is a regular file (OpenSpec change
/// `agents-file-mentions-ignore-files`, design decision 5): a link is
/// refused, not followed (`O_NOFOLLOW`), and the open never waits, so a
/// FIFO is refused rather than waited on for a writer (`O_NONBLOCK`, which
/// a regular file's reads ignore). Anything but a regular file is
/// `InvalidInput`.
pub fn open_regular(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::*;
    use crate::server::dir::tests::TempDir;

    #[test]
    fn entries_are_read_with_links_looked_at_and_never_followed() {
        let temp = TempDir::new("files-read");
        let root = &temp.0;
        fs::write(root.join("a.rs"), "a").unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join(".env"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("a.rs"), root.join("to-file")).unwrap();
        std::os::unix::fs::symlink(root.join("src"), root.join("to-dir")).unwrap();
        std::os::unix::fs::symlink(root.join("nowhere"), root.join("dangling")).unwrap();
        fs::write(root.join(std::ffi::OsStr::from_bytes(b"bad\xff")), "x").unwrap();
        let mut found = read_dir(root).unwrap();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let entry = |name: &str, kind, hidden| DirEntry { name: name.into(), kind, hidden };
        assert_eq!(
            found,
            [
                entry(".env", EntryKind::File, true),
                entry("a.rs", EntryKind::File, false),
                entry("dangling", EntryKind::Other, false),
                entry("src", EntryKind::Dir, false),
                entry("to-dir", EntryKind::Other, false),
                entry("to-file", EntryKind::File, false),
            ]
        );
        assert!(read_dir(&root.join("missing")).is_err());
    }

    #[test]
    fn only_a_regular_file_opens_and_a_fifo_is_refused_without_waiting() {
        use std::io::Read;
        let temp = TempDir::new("files-open");
        let root = &temp.0;
        fs::write(root.join("a"), "a").unwrap();
        let mut text = String::new();
        open_regular(&root.join("a")).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "a");
        std::os::unix::fs::symlink(root.join("a"), root.join("link")).unwrap();
        assert!(open_regular(&root.join("link")).is_err());
        assert_eq!(open_regular(root).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let fifo = std::ffi::CString::new(root.join("fifo").as_os_str().as_bytes()).unwrap();
        // SAFETY: a NUL-terminated path and a mode.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        // No writer ever opens it: a blocking open would hang here.
        assert_eq!(open_regular(&root.join("fifo")).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn folders_are_read_with_links_to_directories_counted_and_a_limit() {
        let temp = TempDir::new("folders-read");
        let root = &temp.0;
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(root.join("a.rs"), "a").unwrap();
        std::os::unix::fs::symlink(root.join("src"), root.join("to-dir")).unwrap();
        std::os::unix::fs::symlink(root.join("a.rs"), root.join("to-file")).unwrap();
        std::os::unix::fs::symlink(root.join("nowhere"), root.join("dangling")).unwrap();
        fs::write(root.join(std::ffi::OsStr::from_bytes(b"bad\xff")), "x").unwrap();
        let mut found = read_folders(root, 100).unwrap();
        found.names.sort();
        assert_eq!(found.names, [".git", "src", "to-dir"]);
        assert!(!found.truncated);
        let cut = read_folders(root, 2).unwrap();
        assert!(cut.truncated);
        assert!(read_folders(&root.join("missing"), 10).is_err());
    }
}
