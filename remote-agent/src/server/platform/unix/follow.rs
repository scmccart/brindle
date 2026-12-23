//! Opening one name of a hostile path on Linux (OpenSpec change
//! `agents-mcp-server`, design decision 10), for `platform/follow.rs`,
//! which decides where the path goes.
//!
//! Every name is opened with `O_PATH | O_NOFOLLOW`, relative to the
//! directory opened before it. Such a handle runs no device's open, waits
//! for no FIFO's writer, connects to no socket, and leaves an automount
//! unmounted; it only says what the name is. A regular file is then opened
//! for reading through its own handle (`/proc/self/fd/N`), so it is the
//! file that was looked at, whatever has its name by then.

use std::ffi::CString;
use std::fs;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;

use crate::server::platform::PathStyle;
use crate::server::platform::follow::{Followed, Named, Places, Root, Stopped, follow};

/// The longest link target read: Linux's own bound on a path.
const LINK_BYTES: usize = libc::PATH_MAX as usize;

/// Follows `path` to its regular file and opens it for reading
/// ([`follow`]).
pub fn follow_links<R>(
    path: &str,
    check: impl Fn(&str) -> Result<(), R>,
    expired: impl Fn() -> bool,
) -> Result<Followed<fs::File>, Stopped<R>> {
    follow(&Files, PathStyle::Posix, path, check, expired)
}

struct Files;

impl Places for Files {
    type Dir = OwnedFd;
    type File = OwnedFd;
    type Open = fs::File;

    fn root(&self, root: &str) -> io::Result<Root<OwnedFd>> {
        Ok(Root::Dir(open(libc::AT_FDCWD, root)?))
    }

    fn named(&self, dir: &OwnedFd, name: &str) -> io::Result<Named<OwnedFd, OwnedFd>> {
        let handle = open(dir.as_raw_fd(), name)?;
        let mut stat = MaybeUninit::<libc::stat>::uninit();
        // SAFETY: a handle this owns, and room for a `stat`.
        if unsafe { libc::fstat(handle.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fstat` succeeded, so it filled it in.
        let mode = unsafe { stat.assume_init() }.st_mode;
        Ok(match mode & libc::S_IFMT {
            libc::S_IFLNK => Named::Link(target(&handle)?),
            libc::S_IFDIR | libc::S_IFREG if kernels_own(&handle)? => Named::Other,
            libc::S_IFDIR => Named::Dir(handle),
            libc::S_IFREG => Named::File(handle),
            _ => Named::Other,
        })
    }

    fn read(&self, file: OwnedFd) -> io::Result<fs::File> {
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(format!("/proc/self/fd/{}", file.as_raw_fd()))
    }
}

/// `name` in `dir`, opened to say what it is and no more.
fn open(dir: libc::c_int, name: &str) -> io::Result<OwnedFd> {
    let name = CString::new(name).map_err(|_| io::ErrorKind::InvalidFilename)?;
    // SAFETY: a NUL-terminated name; `dir` is an open directory or
    // `AT_FDCWD`.
    let fd = unsafe { libc::openat(dir, name.as_ptr(), libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `openat` just made it, and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// What the link `handle` is open on holds; `None` when it isn't UTF-8.
fn target(handle: &OwnedFd) -> io::Result<Option<String>> {
    let mut held = vec![0u8; LINK_BYTES];
    // SAFETY: an empty name reads the link the handle is itself open on,
    // into `held` and at most its length.
    let len = unsafe { libc::readlinkat(handle.as_raw_fd(), c"".as_ptr(), held.as_mut_ptr().cast(), held.len()) };
    let len = usize::try_from(len).map_err(|_| io::Error::last_os_error())?;
    held.truncate(len);
    Ok(String::from_utf8(held).ok())
}

/// Whether `handle` is in a file system the kernel makes up: `/proc`, whose
/// `self` is this server and whose files can wait or act when read, its
/// neighbours, or an automount nothing is mounted on, which would mount
/// when a name in it is opened.
fn kernels_own(handle: &OwnedFd) -> io::Result<bool> {
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: a handle this owns, and room for a `statfs`.
    if unsafe { libc::fstatfs(handle.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fstatfs` succeeded, so it filled it in.
    let kind = unsafe { stat.assume_init() }.f_type;
    Ok([libc::PROC_SUPER_MAGIC, libc::SYSFS_MAGIC, libc::DEBUGFS_MAGIC, libc::TRACEFS_MAGIC, libc::AUTOFS_SUPER_MAGIC]
        .iter()
        .any(|own| i128::from(*own) == i128::from(kind)))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::ffi::OsStr;
    use std::io::Read;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use super::*;
    use crate::server::dir::tests::TempDir;

    type Outcome = Result<(String, String), Stopped<&'static str>>;

    /// The path and the text of the file `path` leads to, with `check`.
    fn checked(path: &Path, check: impl Fn(&str) -> Result<(), &'static str>) -> Outcome {
        follow_links(path.to_str().unwrap(), check, || false).map(|mut followed| {
            let mut text = String::new();
            followed.file.read_to_string(&mut text).unwrap();
            (followed.path, text)
        })
    }

    fn go(path: &Path) -> Outcome {
        checked(path, |_| Ok(()))
    }

    /// A directory with no link in its own path.
    fn temp(tag: &str) -> (TempDir, std::path::PathBuf) {
        let temp = TempDir::new(tag);
        let root = temp.0.canonicalize().unwrap();
        (temp, root)
    }

    #[test]
    fn links_chains_loops_and_dangling_ones_lead_where_they_say() {
        let (_temp, root) = temp("follow-links");
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/a.png"), "a").unwrap();
        let real = root.join("sub/a.png").to_str().unwrap().to_owned();
        symlink("sub/a.png", root.join("link")).unwrap();
        symlink("link", root.join("chain")).unwrap();
        symlink(root.join("sub"), root.join("dir")).unwrap();
        symlink("loop", root.join("loop")).unwrap();
        symlink("nowhere", root.join("gone")).unwrap();
        symlink(OsStr::from_bytes(b"bad\xff"), root.join("unread")).unwrap();
        for path in ["sub/a.png", "link", "chain", "dir/a.png", "dir/../sub/a.png"] {
            assert_eq!(go(&root.join(path)), Ok((real.clone(), "a".into())), "{path}");
        }
        for (path, why) in [
            ("loop", Stopped::Unreadable),
            ("gone", Stopped::Missing),
            ("none", Stopped::Missing),
            ("unread", Stopped::Unreadable),
            ("dir", Stopped::NotAFile),
            ("link/a", Stopped::NotAFile),
        ] {
            assert_eq!(go(&root.join(path)), Err(why), "{path}");
        }
    }

    /// Nothing that could wait, act or connect is opened. The FIFO has no
    /// writer and the socket no listener: a plain open of either would hang
    /// or fail otherwise than as told.
    #[test]
    fn a_pipe_a_socket_a_device_and_the_kernels_files_arent_opened() {
        let (_temp, root) = temp("follow-kinds");
        let fifo = CString::new(root.join("fifo").as_os_str().as_bytes()).unwrap();
        // SAFETY: a NUL-terminated path and a mode.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let _socket = std::os::unix::net::UnixListener::bind(root.join("socket")).unwrap();
        symlink("/dev/zero", root.join("zero")).unwrap();
        symlink("/proc/self/environ", root.join("environ")).unwrap();
        for path in ["fifo", "socket", "zero", "environ"] {
            assert_eq!(go(&root.join(path)), Err(Stopped::NotAFile), "{path}");
        }
        for path in ["/dev/null", "/dev/tty", "/proc/self/environ", "/proc/self/fd/0", "/proc/version", "/sys/kernel/uevent_seqnum"] {
            assert_eq!(go(Path::new(path)), Err(Stopped::NotAFile), "{path}");
        }
        // The server's own directory isn't a way in.
        let cwd = std::env::current_dir().unwrap().join("Cargo.toml");
        assert!(cwd.exists());
        assert_eq!(go(Path::new("/proc/self/cwd/Cargo.toml")), Err(Stopped::NotAFile));
    }

    #[test]
    fn a_target_the_check_refuses_is_never_opened() {
        let (_temp, root) = temp("follow-check");
        fs::create_dir(root.join("private")).unwrap();
        fs::write(root.join("private/key"), "key").unwrap();
        symlink(root.join("private/key"), root.join("link")).unwrap();
        let refuse = |path: &str| if path.contains("private") { Err("refused") } else { Ok(()) };
        assert_eq!(checked(&root.join("link"), refuse), Err(Stopped::Refused("refused")));
        // Refused the same when it leads nowhere: the answer is the check's,
        // and says nothing of the target. (That nothing on it is opened is
        // `platform::follow`'s test, over a tree that lists what was.)
        fs::remove_dir_all(root.join("private")).unwrap();
        assert_eq!(checked(&root.join("link"), refuse), Err(Stopped::Refused("refused")));
    }

    /// The swap an attacker makes between the check and the open. The check
    /// runs right before a link's target is followed, so the swap is made
    /// in it: the directory the link is in becomes a link to another.
    #[test]
    fn a_directory_swapped_for_a_link_after_the_check_changes_nothing() {
        let (_temp, root) = temp("follow-swap");
        for (dir, text) in [("own", "own"), ("other", "other")] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("a.png"), text).unwrap();
        }
        symlink("a.png", root.join("own/link")).unwrap();
        let swapped = Cell::new(false);
        let swap = |_: &str| {
            fs::rename(root.join("own"), root.join("moved")).unwrap();
            symlink("other", root.join("own")).unwrap();
            swapped.set(true);
            Ok(())
        };
        let (_, text) = checked(&root.join("own/link"), swap).unwrap();
        assert!(swapped.get());
        assert_eq!(text, "own", "the file in the directory that was checked");
        assert_eq!(fs::read_to_string(root.join("own/a.png")).unwrap(), "other", "its path leads elsewhere now");
    }

    /// The same for the file itself: the handle that said it is a regular
    /// file is the one it is read through.
    #[test]
    fn a_file_swapped_after_it_was_looked_at_is_still_the_one_read() {
        let (_temp, root) = temp("follow-file-swap");
        fs::write(root.join("a.png"), "own").unwrap();
        let dir = open(libc::AT_FDCWD, root.to_str().unwrap()).unwrap();
        let Named::File(file) = Files.named(&dir, "a.png").unwrap() else {
            panic!("not a file");
        };
        fs::remove_file(root.join("a.png")).unwrap();
        symlink("/dev/zero", root.join("a.png")).unwrap();
        let mut text = String::new();
        Files.read(file).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "own");
    }

    #[test]
    fn a_file_and_a_directory_the_user_cant_read_are_unreadable() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: only reads this process's id.
        if unsafe { libc::geteuid() } == 0 {
            eprintln!("skipped: root reads every file (run the tests as another user)");
            return;
        }
        let (_temp, root) = temp("follow-denied");
        fs::write(root.join("a.png"), "a").unwrap();
        fs::create_dir(root.join("closed")).unwrap();
        fs::write(root.join("closed/a.png"), "a").unwrap();
        fs::set_permissions(root.join("a.png"), fs::Permissions::from_mode(0o0)).unwrap();
        fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o0)).unwrap();
        let outcomes = [go(&root.join("a.png")), go(&root.join("closed/a.png")), go(&root.join("closed/none"))];
        fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o700)).unwrap();
        for outcome in outcomes {
            assert_eq!(outcome, Err(Stopped::Unreadable));
        }
    }

    /// Names the system can't have, and a path past its own bound: each name
    /// is opened alone, so a long path is no error by itself.
    #[test]
    fn long_and_impossible_names_are_missing_and_a_deep_path_is_followed() {
        let (_temp, root) = temp("follow-long");
        assert_eq!(go(&root.join("n".repeat(300))), Err(Stopped::Missing));
        assert_eq!(go(&root.join("a\0b")), Err(Stopped::Missing));
        let name = "d".repeat(200);
        let mut dir = root.clone();
        for _ in 0..15 {
            dir.push(&name);
        }
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.png"), "deep").unwrap();
        assert_eq!(go(&dir.join("a.png")).map(|(_, text)| text), Ok("deep".into()));
    }
}
