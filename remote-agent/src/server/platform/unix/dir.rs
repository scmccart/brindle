//! The server directory on Linux: `$BRINDLE_SERVER_DIR`, else
//! `$XDG_RUNTIME_DIR/brindle`, else `~/.cache/brindle/run`, created with
//! mode 0700. An existing directory is used only when it belongs to this
//! user and no one else can enter it.
//!
//! The state directory (OpenSpec change `agents-usage-ledger`, design
//! decision 2), for what outlives a reboot: `$XDG_STATE_HOME/brindle`, else
//! `~/.local/state/brindle`.

use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

/// Shared with Brindle's client, so both find the same directory.
use brindle_remote_protocol::server_dir::resolve;

/// Where the server directory for this process's environment is, without
/// creating it.
pub fn resolve_from_env() -> io::Result<PathBuf> {
    resolve(
        std::env::var_os("BRINDLE_SERVER_DIR"),
        std::env::var_os("XDG_RUNTIME_DIR"),
        crate::pty::home_dir(&Default::default()),
    )
}

/// Where this user's durable state goes, without creating it:
/// `$XDG_STATE_HOME/brindle`, else `brindle` in the home directory's
/// `.local/state`; `None` with neither.
#[cfg_attr(not(test), allow(dead_code, reason = "the core's ledger reads it from agents-usage-ledger task 4.1"))]
pub fn state_directory() -> Option<PathBuf> {
    state_directory_from(std::env::var_os("XDG_STATE_HOME"), super::files::home_directory())
}

/// [`state_directory`] from the variable's value and the home directory.
/// An empty or relative `XDG_STATE_HOME` is ignored, as the XDG base
/// directory specification says.
fn state_directory_from(state_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    match state_home.map(PathBuf::from).filter(|dir| dir.is_absolute()) {
        Some(dir) => Some(dir.join("brindle")),
        None => home.map(|home| home.join(".local/state/brindle")),
    }
}

pub(super) fn own_uid() -> u32 {
    unsafe { libc::geteuid() }
}

/// What a role keeps of its server directory while it runs: nothing here,
/// where the directory's mode and owner protect it (Windows holds an
/// elevated process's open).
#[derive(Debug)]
pub struct Held;

/// What a core's start did beside its server directory, and what it holds
/// there for its life.
#[derive(Debug)]
pub struct Pruned {
    _held: Held,
    /// Lines for the core's log.
    pub notes: Vec<String>,
}

/// Nothing to do: only Windows runs its roles from per-build copies.
pub fn prune_copies(_build: &str) -> Pruned {
    Pruned {
        _held: Held,
        notes: Vec::new(),
    }
}

/// Creates `dir` (and missing parents) for this user only, or checks that
/// the existing one is.
pub fn ensure(dir: &Path) -> io::Result<Held> {
    ensure_for(dir, own_uid()).map(|()| Held)
}

/// Creates `dir` (and missing parents) with mode 0700, or checks that the
/// existing one is a real directory owned by `uid` with no group or other
/// permissions.
fn ensure_for(dir: &Path, uid: u32) -> io::Result<()> {
    match DirBuilder::new().recursive(true).mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "can't create the server directory {}: {error}",
                    dir.display()
                ),
            ));
        }
    }
    let metadata = fs::symlink_metadata(dir)?;
    let refuse = |problem: String| {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("refusing the server directory {}: {problem}", dir.display()),
        ))
    };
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::server::dir::tests::TempDir;

    #[test]
    fn the_state_directory_is_xdg_state_home_else_the_home_directorys() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            state_directory_from(Some("/var/state".into()), home.clone()),
            Some(PathBuf::from("/var/state/brindle"))
        );
        assert_eq!(state_directory_from(None, home.clone()), Some(PathBuf::from("/home/u/.local/state/brindle")));
        // Empty or relative is as unset.
        assert_eq!(
            state_directory_from(Some("".into()), home.clone()),
            Some(PathBuf::from("/home/u/.local/state/brindle"))
        );
        assert_eq!(
            state_directory_from(Some("state".into()), home),
            Some(PathBuf::from("/home/u/.local/state/brindle"))
        );
        assert_eq!(state_directory_from(Some("/var/state".into()), None), Some(PathBuf::from("/var/state/brindle")));
        assert_eq!(state_directory_from(None, None), None);
        // This process's own is absolute, whatever its variables.
        assert!(state_directory().is_none_or(|dir| dir.is_absolute() && dir.ends_with("brindle")));
    }

    #[test]
    fn a_new_directory_is_user_only() {
        let temp = TempDir::new("dir-new");
        let dir = temp.0.join("a/brindle");
        ensure(&dir).unwrap();
        let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        // Existing and correct is fine.
        ensure(&dir).unwrap();
    }

    #[test]
    fn wider_modes_other_owners_and_files_are_refused() {
        let temp = TempDir::new("dir-bad");
        let dir = temp.0.join("open");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o750)).unwrap();
        let error = ensure(&dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(error.to_string().contains("0750"), "{error}");

        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let error = ensure_for(&dir, own_uid() + 1).unwrap_err();
        assert!(error.to_string().contains("belongs to uid"), "{error}");

        let file = temp.0.join("file");
        fs::write(&file, b"").unwrap();
        assert!(ensure(&file).is_err());

        let link = temp.0.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        let error = ensure(&link).unwrap_err();
        assert!(error.to_string().contains("not a directory"), "{error}");
    }
}
