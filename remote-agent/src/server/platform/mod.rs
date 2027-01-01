//! What the core and the holders need from the operating system, behind
//! one set of modules per platform with the same items:
//!
//! - `event_loop`: the loop (`Loop`), what it waits on (`Source`) and its
//!   `Waker`;
//! - `conn`: the `Stream` under a framed connection;
//! - `listen`: a `Listener` that accepts with the peer check, and
//!   connecting to one;
//! - `lock`: the single-instance and holder locks;
//! - `daemon`: starting a role detached, and its ready signal;
//! - `pty`: a session's PTY and program (spawn, I/O, resize, hang up, exit),
//!   and for the core its foreground program (none on Windows);
//! - `{unix,windows}/piped.rs`: a session's program on plain pipes
//!   (`Piped`, its three streams, `PipeCommand` and `spawn_piped`,
//!   re-exported at this module's top, since `piped` here names the
//!   neutral module below), sharing `pty`'s `Program` and `Group` (on
//!   Windows a pipe session's group is its job), with `agent_directory`,
//!   `required_directory` and `DIRECTORY_STYLE`, the
//!   `brindle_term_core` path style an agent's directory is written and
//!   compared in;
//! - `dir`: finding and securing the server directory, and
//!   `state_directory`, where durable state such as the usage ledger goes
//!   (OpenSpec change `agents-usage-ledger`);
//! - `sys`: the running binary and random numbers;
//! - `store`: the attachment store's files (OpenSpec change
//!   `agents-prompt-context`): private directories, texts written once
//!   and read-only, reads, removals and listings ([`Listed`]), and
//!   `WINDOWS`, whether this host's paths are Windows paths;
//! - `files`: one directory's entries for a file search ([`DirEntry`],
//!   OpenSpec change `agents-file-mentions`), links not followed, names
//!   that aren't UTF-8 left out, and on Windows the hidden attribute; and
//!   one directory's folders for a directory lookup ([`Folders`], change
//!   `agents-directory-picker`), links to directories counted; and
//!   `open_regular`, an ignore file opened only when it is a regular file,
//!   never through a link and never waiting (change
//!   `agents-file-mentions-ignore-files`);
//! - `follow_links`: a path that an agent gave, followed to its regular
//!   file and opened for reading (OpenSpec change `agents-mcp-server`), one
//!   name at a time from the handle of the directory before it, each link's
//!   target given to a check before it is followed, so nothing is opened
//!   that could wait, run or connect somewhere;
//! - `is_own`: whether an open file is this user's (OpenSpec change
//!   `agents-rules-joined-commands`), on Windows or Administrators';
//! - `PATH_STYLE` ([`PathStyle`]) and `home_directory`: how this host writes
//!   its paths, and the user's home directory there;
//! - `run_bounded`: a program the core runs to read something (OpenSpec
//!   changes `agents-git-status` and `agents-usage-antigravity`), with no
//!   window, stdin null and exactly the environment given, in a process
//!   group (Unix) or a kill-on-close job (Windows) of its own, its stdout
//!   read to a cap and its stderr to [`RUN_ERRORS`], its whole tree killed
//!   and reaped at a deadline, or with every other run in [`Trees`] when
//!   the core exits; what it came to is `crate::program::RunOutcome`. The
//!   half both share is `bounded`, with what it decides (a run's verdict,
//!   a batch file's `cmd` line);
//! - `small_picture` and `MAKES_PICTURES`: a sent image's copy scaled down
//!   by a program of its own that has shut itself in (OpenSpec change
//!   `agents-small-thumbnails`), on Linux alone; what it came to is
//!   [`small::Small`].
//!
//! Both platforms implement every module. On Windows, `listen`'s paths are
//! pipe names.
//!
//! What those modules decide sits beside them in modules of no platform,
//! each pure and tested on every platform; the platform modules gather,
//! call them and apply what they say:
//!
//! - `ready_arg`: a role's ready-pipe argument, `--ready-fd N` or
//!   `--ready-handle N` (both `daemon`s);
//! - `ensure_dir`: what making sure of the Windows server directory does
//!   with what it found (`dir`);
//! - `pipe_state`: the Windows pipes' read and write buffers and their
//!   readiness (`pipe`);
//! - `follow`: where a path goes, what a link in it leads to and when to
//!   stop, and what Windows says of a link and a drive (both `follow`s);
//! - `small`: how the program that makes a small picture says how it ended,
//!   its bounds, and what its answer is taken for (`picture`);
//! - `wait`: a wait's timeout in whole milliseconds, never `INFINITE`
//!   (the Windows `event_loop`, `pipe` and `listen`);
//! - `piped`: a pipe session's Windows creation flags, handle list and job
//!   limit, its program, command line and environment (through
//!   `conpty::cmdline`) with the batch-file hint, and its hang-up steps
//!   (both `piped`s).

// `run_bounded`'s half both platforms share (`agents-git-status`,
// `agents-usage-antigravity`): reading a started program to its caps and
// killing its tree at the deadline.
mod bounded;
pub use bounded::{RUN_ERRORS, Trees};

#[cfg_attr(
    windows,
    allow(dead_code, reason = "only a Linux host makes small pictures")
)]
pub mod small;

#[cfg_attr(
    windows,
    allow(dead_code, reason = "parse_fd is the Linux daemon's")
)]
#[cfg_attr(
    unix,
    allow(dead_code, reason = "parse_handle is the Windows daemon's")
)]
mod ready_arg;

#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only the Windows server directory uses it")
)]
mod ensure_dir;

#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only the Windows pipes keep it")
)]
mod pipe_state;

#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only the Windows waits take milliseconds")
)]
mod wait;

#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "what Windows says of its links and drives is read here (`reparse_target`, `drive`), and only its seam calls that"
    )
)]
pub mod follow;

#[cfg_attr(
    all(not(windows), not(test)),
    allow(
        dead_code,
        reason = "the creation flags, handle list and launch are the Windows spawn's"
    )
)]
pub mod piped;

/// A file or directory a store listing found (`store::list`), with its
/// size and when it was last written, in seconds since the epoch (`None`
/// when the system doesn't say). Neutral, so the core's store plan reads
/// it on every platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub dir: bool,
    pub bytes: u64,
    pub modified: Option<u64>,
}

/// One entry of a directory a file search read (`files::read_dir`, OpenSpec
/// change `agents-file-mentions`): its name, what it is, links not
/// followed into, and whether it is hidden. Neutral, so the core's search
/// (`server/core/files.rs`) reads it on every platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
    /// A name starting with `.`, and on Windows one with the hidden
    /// attribute.
    pub hidden: bool,
}

/// What a [`DirEntry`] is to a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A file, or a symbolic link that leads to one (listed by its own
    /// path, never followed).
    File,
    /// A directory that is not a link: the search may descend into it.
    Dir,
    /// Anything else: a link to a directory, a link that leads nowhere, a
    /// device, a socket. Neither listed nor descended.
    Other,
}

/// How a host writes its paths (`PATH_STYLE`, OpenSpec change
/// `agents-directory-picker`): what separates names, what is absolute, and
/// whether names that differ only in case are the same. Neutral, so
/// `server/core/dirs.rs` reads either style on every platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStyle {
    /// `/` between names, one root, names compared exactly.
    #[cfg_attr(windows, allow(dead_code, reason = "only the Unix seam names it"))]
    Posix,
    /// `\` or `/` between names, a drive letter, names compared without
    /// regard to case.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only the Windows seam names it"))]
    Windows,
}

/// The folders of one directory a lookup read (`files::read_folders`): the
/// names of the entries that are directories, links to directories
/// included, names that aren't UTF-8 left out; `truncated` when the read
/// stopped at its entry limit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    pub names: Vec<String>,
    pub truncated: bool,
}

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
