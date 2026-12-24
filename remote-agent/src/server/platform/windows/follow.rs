//! Opening one name of a hostile path on Windows (OpenSpec change
//! `agents-mcp-server`, design decision 10), for `platform/follow.rs`,
//! which decides where the path goes.
//!
//! A network path must never be opened, not even to look at it: Windows
//! signs in to the host it names with the user's credentials. So:
//!
//! - **No path is opened as a path.** Each name is opened relative to the
//!   handle of the directory before it, as itself when it is a link
//!   (`FILE_OPEN_REPARSE_POINT`), and with `OBJ_DONT_REPARSE`, so the
//!   system refuses to go through a link that appeared meanwhile. A name
//!   given this way is only a name: `CON` or `NUL` in it is a file's.
//! - **A drive letter is asked about first** (`QueryDosDeviceW`, which
//!   reads the system's own table), and a disk is then opened by the name
//!   of its device that came back, not by its letter, which another
//!   process could point elsewhere in between.
//!
//! A regular file is opened for reading through its own handle
//! (`ReOpenFile`), so it is the file that was looked at.
//!
//! **No dialog is shown.** Windows' default for a drive that isn't ready
//! (an empty card reader or optical drive) is a message box on the user's
//! desktop, and the call waits until it is answered. The thread that
//! follows a path asks for the error instead ([`no_dialogs`]).

use std::fs;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{
    FILE_OPEN, FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows::Win32::Foundation::{
    HANDLE, OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, RtlNtStatusToDosError, UNICODE_STRING,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo, GetFileInformationByHandleEx,
    MAXIMUM_REPARSE_DATA_BUFFER_SIZE, QueryDosDeviceW, ReOpenFile, SYNCHRONIZE,
};
use windows::Win32::System::Diagnostics::Debug::{
    GetThreadErrorMode, SEM_FAILCRITICALERRORS, SetThreadErrorMode, THREAD_ERROR_MODE,
};
use windows::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK};
use windows::core::{HSTRING, PWSTR};

use brindle_remote_protocol::win;

use crate::server::platform::PathStyle;
use crate::server::platform::follow::{Drive, Followed, Named, Places, Reparse, Root, Stopped, drive, follow, reparse, reparse_target};

/// `FSCTL_GET_REPARSE_POINT`: what a reparse point holds.
const GET_REPARSE_POINT: u32 = 0x0009_00A8;

/// Room for what a drive stands for, in UTF-16 units.
const DEVICE_NAME: usize = 1024;

/// Follows `path` to its regular file and opens it for reading
/// ([`follow`]). The thread keeps [`no_dialogs`], for what is asked of the
/// file afterwards.
pub fn follow_links<R>(
    path: &str,
    check: impl Fn(&str) -> Result<(), R>,
    expired: impl Fn() -> bool,
) -> Result<Followed<fs::File>, Stopped<R>> {
    // Not looked at, rather than with a dialog.
    no_dialogs().map_err(|_| Stopped::Unreadable)?;
    follow(&Files, PathStyle::Windows, path, check, expired)
}

/// Has this thread get the error of a drive that isn't ready, or of a disk
/// that fails, where the system would show a message box and wait for its
/// answer (`SEM_FAILCRITICALERRORS`). This thread alone: a child process
/// inherits the process's mode, and the user's programs keep the system's.
fn no_dialogs() -> io::Result<()> {
    // SAFETY: both only read or set a number of this thread's.
    unsafe {
        let mode = THREAD_ERROR_MODE(GetThreadErrorMode()) | SEM_FAILCRITICALERRORS;
        SetThreadErrorMode(mode, None)?;
    }
    Ok(())
}

struct Files;

impl Places for Files {
    type Dir = OwnedHandle;
    type File = OwnedHandle;
    type Open = fs::File;

    fn root(&self, root: &str) -> io::Result<Root<OwnedHandle>> {
        let letter = root.get(..2).ok_or(io::ErrorKind::InvalidInput)?;
        match drive(&device(letter)?) {
            // Its root directory, by the device's own name, which is no link.
            Drive::Disk(device) => Ok(Root::Dir(open(None, &format!(r"{device}\"))?)),
            Drive::Folder(folder) => Ok(Root::Elsewhere(folder)),
            Drive::Network => Ok(Root::Network),
            Drive::Unknown => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    fn named(&self, dir: &OwnedHandle, name: &str) -> io::Result<Named<OwnedHandle, OwnedHandle>> {
        let handle = open(Some(dir), name)?;
        let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
        // SAFETY: a handle this owns, and `info` with its own size.
        unsafe {
            GetFileInformationByHandleEx(
                HANDLE(handle.as_raw_handle()),
                FileAttributeTagInfo,
                (&raw mut info).cast(),
                size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        }
        .map_err(win::os)?;
        let has = |attribute: FILE_FLAGS_AND_ATTRIBUTES| info.FileAttributes & attribute.0 != 0;
        if has(FILE_ATTRIBUTE_REPARSE_POINT) {
            match reparse(info.ReparseTag) {
                Reparse::Link => return Ok(Named::Link(target(&handle)?)),
                Reparse::Other => return Ok(Named::Other),
                Reparse::Itself => {}
            }
        }
        Ok(if has(FILE_ATTRIBUTE_DIRECTORY) {
            Named::Dir(handle)
        } else if has(FILE_ATTRIBUTE_DEVICE) {
            Named::Other
        } else {
            Named::File(handle)
        })
    }

    fn read(&self, file: OwnedHandle) -> io::Result<fs::File> {
        // SAFETY: a handle this owns.
        let opened = unsafe {
            ReOpenFile(
                HANDLE(file.as_raw_handle()),
                FILE_GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                FILE_FLAG_OPEN_REPARSE_POINT,
            )
        }
        .map_err(win::os)?;
        // SAFETY: `ReOpenFile` just made it, and nothing else owns it.
        Ok(fs::File::from(unsafe { OwnedHandle::from_raw_handle(opened.0) }))
    }
}

/// What the drive `letter` (`C:`) stands for now, the first of its names.
fn device(letter: &str) -> io::Result<String> {
    let mut name = [0u16; DEVICE_NAME];
    // SAFETY: a NUL-terminated name, and room for the answer.
    let len = unsafe { QueryDosDeviceW(&HSTRING::from(letter), Some(&mut name)) };
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    let first = name.split(|unit| *unit == 0).next().unwrap_or_default();
    String::from_utf16(first).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// `name` in `dir`, or the whole device name `name` with none, opened to
/// say what it is and no more, never through a link.
fn open(dir: Option<&OwnedHandle>, name: &str) -> io::Result<OwnedHandle> {
    let mut units: Vec<u16> = name.encode_utf16().collect();
    let bytes = u16::try_from(units.len() * 2).map_err(|_| io::ErrorKind::InvalidFilename)?;
    let object = UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: PWSTR(units.as_mut_ptr()) };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: dir.map_or_else(HANDLE::default, |dir| HANDLE(dir.as_raw_handle())),
        ObjectName: &raw const object,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: `attributes` names `object`, which names `units`, and `dir` is
    // open; all outlive the call, which is synchronous.
    let result = unsafe {
        NtCreateFile(
            &raw mut handle,
            FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &raw const attributes,
            &raw mut status,
            None,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            None,
            0,
        )
    };
    if result.is_err() {
        // SAFETY: only translates the number.
        return Err(io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(result) }.cast_signed()));
    }
    // SAFETY: `NtCreateFile` just made it, and nothing else owns it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// What the link `handle` is open on leads to; `None` when it doesn't read
/// or isn't text.
fn target(handle: &OwnedHandle) -> io::Result<Option<String>> {
    let mut held = vec![0u8; MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize];
    let mut len = 0u32;
    // SAFETY: a handle this owns, and `held` with its own size.
    unsafe {
        DeviceIoControl(
            HANDLE(handle.as_raw_handle()),
            GET_REPARSE_POINT,
            None,
            0,
            Some(held.as_mut_ptr().cast()),
            MAXIMUM_REPARSE_DATA_BUFFER_SIZE,
            Some(&raw mut len),
            None,
        )
    }
    .map_err(win::os)?;
    held.truncate(len as usize);
    Ok(reparse_target(&held))
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::path::Path;
    use std::process::Command;

    use super::*;
    use crate::server::dir::tests::TempDir;

    type Outcome = Result<String, Stopped<&'static str>>;

    /// The text of the file `path` leads to, with `check`.
    fn checked(path: &Path, check: impl Fn(&str) -> Result<(), &'static str>) -> Outcome {
        follow_links(path.to_str().unwrap(), check, || false).map(|mut followed| {
            let mut text = String::new();
            followed.file.read_to_string(&mut text).unwrap();
            text
        })
    }

    fn go(path: &Path) -> Outcome {
        checked(path, |_| Ok(()))
    }

    /// `mklink` with `kind` (`/J` a junction, `/D` a directory's link).
    /// False where a symbolic link needs a right the user hasn't got.
    fn mklink(kind: Option<&str>, link: &Path, target: &str) -> bool {
        let mut command = Command::new("cmd");
        command.args(["/c", "mklink"]).args(kind).arg(link).arg(target);
        command.output().unwrap().status.success()
    }

    /// What needs no right: junctions, which are what an attacker would use.
    #[test]
    fn junctions_lead_where_they_say_and_loops_and_dangling_ones_nowhere() {
        let temp = TempDir::new("follow-links");
        let root = &temp.0;
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/a.png"), "a").unwrap();
        let sub = root.join("sub").display().to_string();
        assert!(mklink(Some("/J"), &root.join("dir"), &sub));
        assert!(mklink(Some("/J"), &root.join("chain"), &root.join("dir").display().to_string()));
        assert!(mklink(Some("/J"), &root.join("loop"), &root.join("loop").display().to_string()));
        assert!(mklink(Some("/J"), &root.join("gone"), &root.join("nowhere").display().to_string()));
        for path in ["sub\\a.png", "dir\\a.png", "chain\\a.png", "SUB\\A.PNG", "sub/a.png"] {
            assert_eq!(go(&root.join(path)), Ok("a".into()), "{path}");
        }
        for (path, why) in [
            ("dir", Stopped::NotAFile),
            ("none", Stopped::Missing),
            ("gone\\a.png", Stopped::Missing),
            ("loop\\a.png", Stopped::Unreadable),
            ("sub\\a.png\\b", Stopped::NotAFile),
        ] {
            assert_eq!(go(&root.join(path)), Err(why), "{path}");
        }
    }

    #[test]
    fn symbolic_links_lead_where_they_say_when_the_user_may_make_them() {
        let temp = TempDir::new("follow-symlinks");
        let root = &temp.0;
        fs::write(root.join("a.png"), "a").unwrap();
        if !mklink(None, &root.join("link"), "a.png") {
            // Junctions have their own test.
            eprintln!("skipped: this user can't make symbolic links (turn on Developer Mode)");
            return;
        }
        assert!(mklink(None, &root.join("chain"), "link"));
        assert_eq!(go(&root.join("link")), Ok("a".into()));
        assert_eq!(go(&root.join("chain")), Ok("a".into()));
        assert!(mklink(None, &root.join("share"), r"\\127.0.0.1\none\a.png"));
        let refuse = |path: &str| if path.starts_with(r"\\") { Err("network") } else { Ok(()) };
        assert_eq!(checked(&root.join("share"), refuse), Err(Stopped::Refused("network")));
    }

    #[test]
    fn a_target_the_check_refuses_is_never_opened() {
        let temp = TempDir::new("follow-check");
        let root = &temp.0;
        fs::create_dir(root.join("private")).unwrap();
        fs::write(root.join("private/key"), "key").unwrap();
        assert!(mklink(Some("/J"), &root.join("link"), &root.join("private").display().to_string()));
        let refuse = |path: &str| if path.contains("private") { Err("refused") } else { Ok(()) };
        assert_eq!(checked(&root.join("link/key"), refuse), Err(Stopped::Refused("refused")));
    }

    /// `path`, a directory with no link in it, opened name by name.
    fn directory(path: &Path) -> OwnedHandle {
        let path = path.to_str().unwrap();
        let Root::Dir(mut dir) = Files.root(&path[..3]).unwrap() else {
            panic!("not a disk");
        };
        for name in path[3..].split('\\') {
            let Named::Dir(next) = Files.named(&dir, name).unwrap() else {
                panic!("{name} isn't a directory");
            };
            dir = next;
        }
        dir
    }

    /// The swap an attacker makes between the look and the open: a name is
    /// opened in the directory that was looked at, whatever has its path.
    #[test]
    fn a_directory_swapped_for_a_junction_after_it_was_looked_at_changes_nothing() {
        let temp = TempDir::new("follow-swap");
        let root = &temp.0;
        for (dir, text) in [("own", "own"), ("other", "other")] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("a.png"), text).unwrap();
        }
        let own = directory(&root.join("own"));
        fs::rename(root.join("own"), root.join("moved")).unwrap();
        assert!(mklink(Some("/J"), &root.join("own"), &root.join("other").display().to_string()));
        let Named::File(file) = Files.named(&own, "a.png").unwrap() else {
            panic!("not a file");
        };
        let mut text = String::new();
        Files.read(file).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "own");
        assert_eq!(fs::read_to_string(root.join("own/a.png")).unwrap(), "other", "its path leads elsewhere now");
    }

    /// That no dialog shows takes an empty drive and somebody to see it
    /// (task 4.7). This is the mode that keeps it away, on the thread that
    /// looks, with the process's as it was.
    #[test]
    fn a_thread_that_follows_a_path_shows_no_dialogs_and_the_process_keeps_its_mode() {
        use windows::Win32::System::Diagnostics::Debug::GetErrorMode;
        let temp = TempDir::new("follow-dialogs");
        fs::write(temp.0.join("a.png"), "a").unwrap();
        // SAFETY: each only reads a number.
        let process = || unsafe { GetErrorMode() };
        let quiet = || THREAD_ERROR_MODE(unsafe { GetThreadErrorMode() }).contains(SEM_FAILCRITICALERRORS);
        let before = process();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(go(&temp.0.join("a.png")), Ok("a".into()));
                assert!(quiet());
            });
        });
        assert_eq!(process(), before);
    }

    #[test]
    fn device_names_are_only_names_and_the_drive_is_a_disk() {
        let temp = TempDir::new("follow-devices");
        for name in ["CON", "NUL", "nul.txt", "COM1"] {
            assert_eq!(go(&temp.0.join(name)), Err(Stopped::Missing), "{name}");
        }
        let letter = temp.0.display().to_string()[..2].to_owned();
        assert!(!matches!(drive(&device(&letter).unwrap()), Drive::Unknown | Drive::Network));
    }
}
