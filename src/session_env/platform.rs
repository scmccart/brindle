//! The `session_env` seam: what differs by platform in a local start's
//! environment (OpenSpec change `windows-env-from-registry`).
//!
//! Whether names are compared case-insensitively, and where a local
//! start's base environment comes from: Brindle's own environment on Linux,
//! the user's current system and user variables on Windows, as Windows
//! builds them for a new sign-in. What is decided with them is the pure
//! code in [`super`], which this file only feeds.

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};

use super::{LocalBase, base_from, base_read_can_fail, stand_in_fails, stand_in_read};

/// The debug-only test stand-in (`process R20`): `BRINDLE_TEST_BASE_ENV=<n>`
/// makes the first `n` base reads fail ([`stand_in_read`]), on every
/// platform, so a case can open a waiting start and then press Check again
/// with the read working. A release build never reads it.
pub const BASE_ENV_SWITCH: &str = "BRINDLE_TEST_BASE_ENV";

/// The reads the stand-in has counted so far in this process.
static STAND_IN_READS: AtomicU32 = AtomicU32::new(0);

/// Whether this platform's base read goes to the system and can fail:
/// Windows builds an environment block.
#[cfg(windows)]
const READS_THE_SYSTEM: bool = true;

/// Whether this platform's base read goes to the system and can fail:
/// elsewhere it is Brindle's own environment, which can't.
#[cfg(not(windows))]
const READS_THE_SYSTEM: bool = false;

/// Whether a program's environment on this machine names its variables
/// case-insensitively, as Windows does: an agent's environment is merged
/// that way (`agent::spawn`).
#[cfg(windows)]
pub const LOCAL_ENV_IGNORES_CASE: bool = true;

/// Whether a program's environment on this machine names its variables
/// case-insensitively, as Windows does: an agent's environment is merged
/// that way (`agent::spawn`).
#[cfg(not(windows))]
pub const LOCAL_ENV_IGNORES_CASE: bool = false;

/// Why the user's current variables couldn't be read (`railway R1`, `R2`):
/// each step that can fail, with the system's reason.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows builds the block"))]
#[derive(Debug)]
pub enum BaseEnvError {
    /// This process's token couldn't be opened.
    Token(io::Error),
    /// Windows couldn't build the environment block for the token.
    Block(io::Error),
    /// The test stand-in ([`BASE_ENV_SWITCH`]) fails the first `fails`
    /// reads; this is read number `read`.
    StandIn { read: u32, fails: u32 },
}

impl fmt::Display for BaseEnvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token(error) => write!(f, "opening the process token failed: {error}"),
            Self::Block(error) => write!(f, "building the environment block failed: {error}"),
            Self::StandIn { read, fails } => write!(f, "{BASE_ENV_SWITCH} fails the first {fails} reads; this is read {read}"),
        }
    }
}

/// The base environment of a local start, read now: Brindle's own
/// environment elsewhere, and on Windows the user's variables as they are
/// at this moment, with Brindle's own `BRINDLE_*` over them
/// ([`base_from`]). A read that fails gives the reason and no base: the
/// start waits (`wait`). Blocks for a registry read on Windows, so it runs
/// off the UI thread (`process R13`).
pub fn local_base() -> Result<LocalBase, BaseEnvError> {
    let own: Vec<_> = std::env::vars_os().collect();
    // Only a debug build honours the stand-in.
    let honours = cfg!(debug_assertions);
    let switch = own.iter().find(|(name, _)| name == BASE_ENV_SWITCH).map(|(_, count)| count.as_os_str());
    if stand_in_fails(honours, switch).is_some() {
        stand_in_read(honours, switch, STAND_IN_READS.fetch_add(1, Ordering::SeqCst))?;
    }
    base_from(base_environment(), own, LOCAL_ENV_IGNORES_CASE)
}

/// Whether [`local_base`] can fail on this machine now: on Windows always,
/// elsewhere only while the stand-in is on. A start whose base can't fail
/// reads it inline on its session's thread, as it always did; one whose base
/// can waits for a read that works (`wait`).
pub fn local_base_can_fail() -> bool {
    let switch = std::env::var_os(BASE_ENV_SWITCH);
    base_read_can_fail(READS_THE_SYSTEM, cfg!(debug_assertions), switch.as_deref())
}

/// Brindle's own environment, as the process has it.
#[cfg(not(windows))]
fn base_environment() -> Result<Vec<(std::ffi::OsString, std::ffi::OsString)>, BaseEnvError> {
    Ok(std::env::vars_os().collect())
}

/// The environment Windows builds for a new sign-in of this process's user
/// (design decision 1): `CreateEnvironmentBlock` over this process's token
/// with `bInherit` false, so the system variables, then the user's, with
/// `Path` joined, `REG_EXPAND_SZ` values expanded and the per-session
/// variables (`USERPROFILE`, `APPDATA`, ...) in.
#[cfg(windows)]
fn base_environment() -> Result<Vec<(std::ffi::OsString, std::ffi::OsString)>, BaseEnvError> {
    use std::ffi::{OsString, c_void};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
    use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// A token handle, closed when it goes.
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by `OpenProcessToken` and is
            // closed once, here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// An environment block, destroyed when it goes.
    struct Block(*mut c_void);
    impl Drop for Block {
        fn drop(&mut self) {
            // SAFETY: the pointer came from `CreateEnvironmentBlock` and is
            // destroyed once, here.
            let _ = unsafe { DestroyEnvironmentBlock(self.0) };
        }
    }

    let mut handle = HANDLE::default();
    // SAFETY: `GetCurrentProcess` is a pseudo-handle that needs no closing,
    // and `handle` is a valid out pointer for the call.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut handle) }
        .map_err(|error| BaseEnvError::Token(io::Error::from(error)))?;
    let token = Token(handle);

    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: `token` is a live token with the access the call asks for, and
    // `raw` is a valid out pointer.
    unsafe { CreateEnvironmentBlock(&mut raw, Some(token.0), false) }
        .map_err(|error| BaseEnvError::Block(io::Error::from(error)))?;
    let block = Block(raw);

    let start = block.0 as *const u16;
    let mut len = 0usize;
    // SAFETY: the block is a run of NUL-ended UTF-16 entries ended by an
    // empty one (two NULs in a row), so every read stays inside it.
    let wide = unsafe {
        while !(*start.add(len) == 0 && *start.add(len + 1) == 0) {
            len += 1;
        }
        std::slice::from_raw_parts(start, len + 1)
    };
    let vars = parse_block(wide).into_iter().map(|(name, value)| (OsString::from(name), OsString::from(value))).collect();
    drop(block);
    drop(token);
    Ok(vars)
}

/// The variables of an environment block: UTF-16 entries `NAME=value`, each
/// ended by a NUL, the last followed by one more (an empty entry). The first
/// empty entry ends the block, whatever follows. An entry whose name starts
/// with `=` (a drive's current directory, `=C:=C:\`) is not a variable a
/// program sees and is skipped, as is one with no `=`. The value is
/// everything after the first `=` that follows the name, so a value may hold
/// `=`. An entry that isn't valid UTF-16 is dropped, as a variable that
/// isn't UTF-8 is wherever else an environment travels (`SPAWN` carries
/// UTF-8 only).
#[cfg_attr(not(any(windows, test)), allow(dead_code, reason = "only Windows reads a block"))]
fn parse_block(block: &[u16]) -> Vec<(String, String)> {
    block
        .split(|unit| *unit == 0)
        .take_while(|entry| !entry.is_empty())
        .filter_map(|entry| {
            let text = String::from_utf16(entry).ok()?;
            let (name, value) = text.split_once('=')?;
            (!name.is_empty()).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block of `entries` as Windows lays it out: each ended by a NUL, then
    /// one more.
    fn block(entries: &[&str]) -> Vec<u16> {
        let mut units: Vec<u16> = entries.iter().flat_map(|entry| entry.encode_utf16().chain([0])).collect();
        units.push(0);
        units
    }

    fn pairs(vars: &[(String, String)]) -> Vec<(&str, &str)> {
        vars.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect()
    }

    #[test]
    fn a_block_is_its_name_and_value_pairs() {
        let vars = parse_block(&block(&["ALLUSERSPROFILE=C:\\ProgramData", "Path=C:\\Windows;C:\\bin", "windir=C:\\Windows"]));
        assert_eq!(
            pairs(&vars),
            [("ALLUSERSPROFILE", "C:\\ProgramData"), ("Path", "C:\\Windows;C:\\bin"), ("windir", "C:\\Windows")]
        );
    }

    /// A drive's current directory is kept by the shell, not a variable.
    #[test]
    fn the_drive_entries_are_skipped() {
        let vars = parse_block(&block(&["=C:=C:\\work", "A=1", "=ExitCode=00000000", "B=2"]));
        assert_eq!(pairs(&vars), [("A", "1"), ("B", "2")]);
    }

    #[test]
    fn an_empty_block_has_no_variables() {
        assert!(parse_block(&block(&[])).is_empty());
        assert!(parse_block(&[]).is_empty());
        assert!(parse_block(&[0]).is_empty());
    }

    #[test]
    fn a_value_may_hold_equals_signs_or_nothing() {
        let vars = parse_block(&block(&["OPTS=--a=1 --b=2", "EMPTY=", "ODD==x"]));
        assert_eq!(pairs(&vars), [("OPTS", "--a=1 --b=2"), ("EMPTY", ""), ("ODD", "=x")]);
    }

    #[test]
    fn an_entry_without_a_name_or_an_equals_sign_is_skipped() {
        let vars = parse_block(&block(&["JUSTANAME", "=", "OK=1"]));
        assert_eq!(pairs(&vars), [("OK", "1")]);
    }

    /// The first empty entry ends the block; what follows isn't read.
    #[test]
    fn the_block_ends_at_its_empty_entry() {
        let mut units = block(&["A=1"]);
        units.extend("B=2".encode_utf16().chain([0, 0]));
        assert_eq!(pairs(&parse_block(&units)), [("A", "1")]);
    }

    #[test]
    fn an_entry_missing_its_last_terminator_still_reads() {
        let units: Vec<u16> = "A=1".encode_utf16().collect();
        assert_eq!(pairs(&parse_block(&units)), [("A", "1")]);
    }

    #[test]
    fn an_entry_that_isnt_utf16_is_dropped_and_the_rest_read() {
        let mut units: Vec<u16> = "BAD=".encode_utf16().collect();
        units.extend([0xD800, 0]);
        units.extend(block(&["GOOD=\u{fc}"]));
        assert_eq!(pairs(&parse_block(&units)), [("GOOD", "\u{fc}")]);
    }

    #[test]
    fn the_error_names_its_step_and_cause() {
        let token = BaseEnvError::Token(io::Error::other("access is denied"));
        assert_eq!(token.to_string(), "opening the process token failed: access is denied");
        let block = BaseEnvError::Block(io::Error::other("the environment is incorrect"));
        assert_eq!(block.to_string(), "building the environment block failed: the environment is incorrect");
    }
}
