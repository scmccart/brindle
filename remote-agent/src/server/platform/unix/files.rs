//! A file search's directory reads on Linux (OpenSpec change
//! `agents-file-mentions`, design decision 3): one directory's entries,
//! links not followed into, a name that isn't UTF-8 left out, and a name
//! starting with `.` hidden. What is listed and descended is decided by
//! `server/core/files.rs`; this only reads.

use std::fs;
use std::io;
use std::path::Path;

use crate::server::platform::{DirEntry, EntryKind};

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
        let entry = |name: &str, kind, hidden| DirEntry {
            name: name.into(),
            kind,
            hidden,
        };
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
}
