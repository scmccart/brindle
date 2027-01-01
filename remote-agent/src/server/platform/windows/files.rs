//! A file search's directory reads on Windows (OpenSpec change
//! `agents-file-mentions`, design decisions 3 and 9): one directory's
//! entries, links and junctions not followed into, a name that isn't
//! UTF-8 left out, and hidden a name starting with `.` or one with the
//! hidden attribute. What is listed and descended is decided by
//! `server/core/files.rs`; this only reads.

use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use std::path::PathBuf;

use crate::server::platform::{DirEntry, EntryKind, Folders, PathStyle};

/// How this host writes its paths (OpenSpec change `agents-directory-picker`).
pub const PATH_STYLE: PathStyle = PathStyle::Windows;

/// The user's home directory: this process's `USERPROFILE`.
pub fn home_directory() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").filter(|home| !home.is_empty()).map(PathBuf::from)
}

/// The folders of `dir`, reading at most `limit` entries: links and
/// junctions to directories count, since a person typing a path follows
/// them.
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

/// `FILE_ATTRIBUTE_HIDDEN`.
const HIDDEN: u32 = 0x2;
/// `FILE_ATTRIBUTE_REPARSE_POINT`.
const REPARSE_POINT: u32 = 0x400;

/// What `dir` holds, in no order. A link or junction is a
/// [`EntryKind::File`] when it leads to a file (looked at, not followed
/// into), else [`EntryKind::Other`]; it is never a [`EntryKind::Dir`].
pub fn read_dir(dir: &Path) -> io::Result<Vec<DirEntry>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // The entry's own metadata: a link's, not its target's.
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let file_type = metadata.file_type();
        // Any reparse point counts as a link, junctions included, so no
        // directory the search descends leads out of the tree.
        let link = file_type.is_symlink() || metadata.file_attributes() & REPARSE_POINT != 0;
        let kind = if link {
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
        let hidden = name.starts_with('.') || metadata.file_attributes() & HIDDEN != 0;
        found.push(DirEntry { name, kind, hidden });
    }
    Ok(found)
}

/// Whether the open `file` is this user's (`win::is_own_file`).
pub fn is_own(file: &fs::File) -> io::Result<bool> {
    brindle_remote_protocol::win::is_own_file(file)
}

/// `FILE_FLAG_OPEN_REPARSE_POINT`: open a link or junction itself.
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// `path` opened for reading when it is a regular file (OpenSpec change
/// `agents-file-mentions-ignore-files`, design decision 5): a link or other
/// reparse point is opened as itself, not followed, and refused, as is
/// anything but a regular file (`InvalidInput`). No file in a directory
/// makes an open wait (named pipes live in their own namespace).
pub fn open_regular(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new().read(true).custom_flags(OPEN_REPARSE_POINT).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::server::dir::tests::TempDir;

    #[test]
    fn entries_are_read_with_hidden_attributes_and_junctions_not_followed() {
        let temp = TempDir::new("files-read");
        let root = &temp.0;
        fs::write(root.join("a.rs"), "a").unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join(".env"), "x").unwrap();
        fs::write(root.join("secret.txt"), "x").unwrap();
        let attrib = Command::new("attrib").arg("+h").arg(root.join("secret.txt")).status().unwrap();
        assert!(attrib.success());
        let junction = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(root.join("to-dir"))
            .arg(root.join("src"))
            .status()
            .unwrap();
        assert!(junction.success());
        let mut found = read_dir(root).unwrap();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let entry = |name: &str, kind, hidden| DirEntry { name: name.into(), kind, hidden };
        assert_eq!(
            found,
            [
                entry(".env", EntryKind::File, true),
                entry("a.rs", EntryKind::File, false),
                entry("secret.txt", EntryKind::File, true),
                entry("src", EntryKind::Dir, false),
                entry("to-dir", EntryKind::Other, false),
            ]
        );
        assert!(read_dir(&root.join("missing")).is_err());
    }
}
