//! Starting a terminal server role in its own systemd scope, shared by
//! Brindle (which starts the core) and `brindle-remote` (a core starts
//! holders, a holder restarts the core).
//!
//! A desktop launches Brindle in an app scope with `KillMode=control-group`,
//! so stopping that scope (logging out, or `systemctl --user stop`) would
//! kill a server started inside it, double fork or not. Running the role
//! under `systemd-run --user --scope` moves it into a scope of its own, as
//! tmux does with its `tmux-spawn-*.scope` units.
//!
//! The programs of a holder's sessions share its scope, and by default
//! systemd stops a scope when the kernel kills one process in it for want
//! of memory, so the core and the holders ask for theirs to go on
//! ([`asked_command`], OpenSpec change `server-survives-oom`).

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Set to `1` to start roles without a scope (tests, the e2e suite).
pub const NO_SCOPE_ENV: &str = "BRINDLE_NO_SCOPE";

/// How a role gets started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Through this `systemd-run`.
    Scope(PathBuf),
    /// Directly, for this reason (worth one log line).
    Plain(&'static str),
}

/// What [`decide`] found: where a role starts, and whether a systemd user
/// manager is reachable. A caller that starts a role without a scope uses
/// the flag to tell a host that could have given one from a host with no
/// systemd (a container).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub decision: Decision,
    /// Whether `$XDG_RUNTIME_DIR/systemd/private` exists. Always false when
    /// `BRINDLE_NO_SCOPE=1` switched scopes off, since nothing was looked for.
    pub user_manager: bool,
}

/// Decides from the environment's values: `BRINDLE_NO_SCOPE`,
/// `XDG_RUNTIME_DIR`, `PATH`, and whether a path exists or is an executable
/// file (the parameters let tests decide without touching the system).
pub fn decide(
    no_scope: Option<&OsStr>,
    runtime_dir: Option<&OsStr>,
    path: Option<&OsStr>,
    exists: impl Fn(&Path) -> bool,
    executable: impl Fn(&Path) -> bool,
) -> Outcome {
    let plain = |reason, user_manager| Outcome {
        decision: Decision::Plain(reason),
        user_manager,
    };
    if no_scope == Some(OsStr::new("1")) {
        return plain("BRINDLE_NO_SCOPE=1", false);
    }
    let Some(runtime) = runtime_dir.filter(|dir| !dir.is_empty()) else {
        return plain("XDG_RUNTIME_DIR is unset", false);
    };
    if !exists(&Path::new(runtime).join("systemd/private")) {
        return plain("no systemd user manager", false);
    }
    let found = path.and_then(|path| {
        std::env::split_paths(path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("systemd-run"))
            .find(|candidate| executable(candidate))
    });
    match found {
        Some(program) => Outcome {
            decision: Decision::Scope(program),
            user_manager: true,
        },
        None => plain("systemd-run isn't on PATH", true),
    }
}

/// [`decide`] for this process.
pub fn current_outcome() -> Outcome {
    decide(
        std::env::var_os(NO_SCOPE_ENV).as_deref(),
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
        std::env::var_os("PATH").as_deref(),
        |path| path.exists(),
        |path| {
            path.metadata()
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        },
    )
}

/// Where a role starts in this process: [`current_outcome`]'s decision.
pub fn current() -> Decision {
    current_outcome().decision
}

/// The hidden role of `brindle-remote` that starts a server role in a scope
/// ([`exec_scoped`]), as [`role_command`] runs it.
pub const SCOPED_ROLE: &str = "scoped";

/// How long [`asked_command`]'s callers wait for systemd's answer. It takes
/// some milliseconds, and longer when memory is short.
pub const ASK_LIMIT: Duration = Duration::from_secs(2);

/// What systemd does with a scope when the kernel kills a program in it for
/// want of memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OomPolicy {
    /// What the user manager says, by default to stop the whole scope.
    Managers,
    /// The scope goes on. Known for scopes since systemd 253; before that,
    /// `systemd-run` or the manager refuses it and nothing is started.
    Continue,
}

/// The command that runs `program args`: through `systemd-run` in the scope
/// `unit` (a [`unit_name`]) for [`Decision::Scope`], else directly.
///
/// `systemd-run --scope` execs the program itself, so a `/proc/self/exe`
/// program would name `systemd-run`: callers pass `/proc/<own pid>/exe`
/// instead, which still names their binary after an install replaced it.
pub fn command(decision: &Decision, unit: &str, program: &OsStr, args: &[OsString]) -> Command {
    match decision {
        Decision::Plain(_) => {
            let mut command = Command::new(program);
            command.args(args);
            command
        }
        Decision::Scope(systemd_run) => {
            in_scope(systemd_run.as_os_str(), unit, OomPolicy::Managers, program, args)
        }
    }
}

/// [`command`] for the core or a holder, whose scope is to outlive a kill
/// for want of memory. The started process asks systemd for that
/// ([`exec_scoped`]), so the caller, a role on its loop, never waits for
/// it. `helper` is the caller's own image, since an older `brindle-remote`
/// has no [`SCOPED_ROLE`].
pub fn role_command(decision: &Decision, unit: &str, helper: &OsStr, args: &[OsString]) -> Command {
    match decision {
        Decision::Plain(_) => command(decision, unit, helper, args),
        Decision::Scope(systemd_run) => {
            let mut command = Command::new(helper);
            command.arg(SCOPED_ROLE).arg(systemd_run).arg(unit).arg(helper).args(args);
            command
        }
    }
}

/// The command that runs `program args` in the scope `unit`, which outlives
/// a kill for want of memory where systemd takes that. Asking waits up to
/// `limit`. Any other answer than yes costs the property and never the
/// scope, and `note` is told why in one line.
///
/// It asks by running `true` in a scope with the property, since that asks
/// both `systemd-run` and the manager, which may be of two versions.
pub fn asked_command(
    systemd_run: &OsStr,
    unit: &str,
    program: &OsStr,
    args: &[OsString],
    limit: Duration,
    note: impl FnOnce(&str),
) -> Command {
    let why = match ask(systemd_run, unit, limit) {
        Ok(Answer::Taken) => return in_scope(systemd_run, unit, OomPolicy::Continue, program, args),
        Ok(Answer::Refused) => "systemd refused OOMPolicy=continue".to_string(),
        Ok(Answer::Late) => format!("systemd didn't answer within {} s", limit.as_secs()),
        Err(error) => format!("can't ask systemd: {error}"),
    };
    note(&format!("{unit}.scope doesn't outlive an out-of-memory kill in it: {why}"));
    in_scope(systemd_run, unit, OomPolicy::Managers, program, args)
}

/// The [`SCOPED_ROLE`], given what [`role_command`] put after its name:
/// becomes the program in the scope ([`asked_command`]). Returns only when
/// it can't. What the scope lacks goes to standard error, which is the
/// core's or the holder's log when one of them starts the role.
pub fn exec_scoped(args: &[OsString]) -> io::Error {
    let [systemd_run, unit, program, args @ ..] = args else {
        return io::Error::new(io::ErrorKind::InvalidInput, "scoped takes SYSTEMD_RUN UNIT PROGRAM [ARGS]");
    };
    let Some(unit) = unit.to_str() else {
        return io::Error::new(io::ErrorKind::InvalidInput, "the unit's name isn't UTF-8");
    };
    let note = |line: &str| eprintln!("brindle-remote: {line}");
    let error = asked_command(systemd_run, unit, program, args, ASK_LIMIT, note).exec();
    io::Error::new(error.kind(), format!("can't run {}: {error}", systemd_run.to_string_lossy()))
}

/// Whether a scope takes [`OomPolicy::Continue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Taken,
    Refused,
    /// None within the limit: what asked was ended.
    Late,
}

/// Runs [`ask_command`] for at most `limit`. Its standard output, on which
/// it writes nothing, is a socket whose end tells that it has ended.
fn ask(systemd_run: &OsStr, unit: &str, limit: Duration) -> io::Result<Answer> {
    let (output, end) = UnixStream::pair()?;
    let mut command = ask_command(systemd_run, unit);
    let child = command.stdout(OwnedFd::from(end)).spawn();
    // With the command goes this process's copy of the end.
    drop(command);
    let mut child = child?;
    if !ends_within(output, limit) {
        child.kill()?;
        child.wait()?;
        return Ok(Answer::Late);
    }
    Ok(if child.wait()?.success() { Answer::Taken } else { Answer::Refused })
}

/// Reads `output` to its end; false when that doesn't come within `limit`.
fn ends_within(mut output: UnixStream, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || output.set_read_timeout(Some(left)).is_err() {
            return false;
        }
        match output.read(&mut [0; 64]) {
            Ok(0) => return true,
            Ok(_) => {}
            // The deadline decides, a signal or the timeout alike.
            Err(error) if matches!(error.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) => {}
            Err(_) => return false,
        }
    }
}

/// The command that succeeds when a scope takes [`OomPolicy::Continue`]. It
/// says nothing: a refusal isn't the role's failure.
fn ask_command(systemd_run: &OsStr, unit: &str) -> Command {
    let mut command =
        in_scope(systemd_run, &format!("{unit}-ask"), OomPolicy::Continue, OsStr::new("true"), &[]);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// `program args` in the scope `unit` with `oom`.
fn in_scope(systemd_run: &OsStr, unit: &str, oom: OomPolicy, program: &OsStr, args: &[OsString]) -> Command {
    let mut command = Command::new(systemd_run);
    command
        .args(["--user", "--scope", "--collect", "--quiet"])
        .arg(format!("--unit={unit}"));
    match oom {
        OomPolicy::Managers => {}
        OomPolicy::Continue => {
            command.arg("--property=OOMPolicy=continue");
        }
    }
    command.arg("--").arg(program).args(args);
    command
}

/// `brindle-<role>-<pid><nanoseconds>` in hex for `role` (`serve` or
/// `hold`), unique enough for units that are collected once their processes
/// are gone. `subsec_nanos` is the clock's nanoseconds within its second.
pub fn unit_name(role: &str, pid: u32, subsec_nanos: u32) -> String {
    format!("brindle-{role}-{pid:x}{subsec_nanos:08x}")
}

/// [`unit_name`] for this process now: reads the clock and the pid.
pub fn new_unit_name(role: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.subsec_nanos())
        .unwrap_or_default();
    unit_name(role, std::process::id(), nanos)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(value: &str) -> Option<&OsStr> {
        Some(OsStr::new(value))
    }

    fn outcome_with(no_scope: Option<&OsStr>, runtime: Option<&OsStr>, path: Option<&OsStr>) -> Outcome {
        decide(
            no_scope,
            runtime,
            path,
            |path| path == Path::new("/run/user/1000/systemd/private"),
            |path| path == Path::new("/usr/bin/systemd-run"),
        )
    }

    fn decide_with(no_scope: Option<&OsStr>, runtime: Option<&OsStr>, path: Option<&OsStr>) -> Decision {
        outcome_with(no_scope, runtime, path).decision
    }

    #[test]
    fn a_user_manager_and_systemd_run_give_a_scope() {
        assert_eq!(
            decide_with(None, os("/run/user/1000"), os("/home/u/bin:/usr/bin")),
            Decision::Scope(PathBuf::from("/usr/bin/systemd-run"))
        );
        assert_eq!(
            decide_with(os("0"), os("/run/user/1000"), os("/usr/bin")),
            Decision::Scope(PathBuf::from("/usr/bin/systemd-run"))
        );
    }

    #[test]
    fn anything_missing_starts_the_role_directly() {
        let full = (os("/run/user/1000"), os("/usr/bin"));
        assert_eq!(decide_with(os("1"), full.0, full.1), Decision::Plain("BRINDLE_NO_SCOPE=1"));
        assert_eq!(decide_with(None, None, full.1), Decision::Plain("XDG_RUNTIME_DIR is unset"));
        assert_eq!(decide_with(None, os(""), full.1), Decision::Plain("XDG_RUNTIME_DIR is unset"));
        assert_eq!(
            decide_with(None, os("/run/user/1001"), full.1),
            Decision::Plain("no systemd user manager")
        );
        assert_eq!(
            decide_with(None, full.0, os("/bin:usr/bin")),
            Decision::Plain("systemd-run isn't on PATH")
        );
        assert_eq!(decide_with(None, full.0, None), Decision::Plain("systemd-run isn't on PATH"));
    }

    #[test]
    fn the_outcome_says_whether_a_user_manager_was_found() {
        let full = (os("/run/user/1000"), os("/usr/bin"));
        let manager = |no_scope, runtime, path| outcome_with(no_scope, runtime, path).user_manager;
        // A manager with systemd-run: a scope.
        assert!(manager(None, full.0, full.1));
        // A manager whose systemd-run is missing: found, still plain.
        assert!(manager(None, full.0, os("/bin")));
        assert!(manager(None, full.0, None));
        // No manager (a container), or no runtime directory to look in.
        assert!(!manager(None, os("/run/user/1001"), full.1));
        assert!(!manager(None, None, full.1));
        assert!(!manager(None, os(""), full.1));
        // Switched off: nothing is looked for.
        assert!(!manager(os("1"), full.0, full.1));
    }

    #[test]
    fn unit_names_are_the_role_pid_and_nanoseconds_in_hex() {
        assert_eq!(unit_name("serve", 0x4d2, 0x2a), "brindle-serve-4d20000002a");
        assert_eq!(unit_name("hold", 0x1, 0x3b9a_c9ff), "brindle-hold-13b9ac9ff");
    }

    #[test]
    fn a_scoped_command_wraps_the_program() {
        let args = [OsString::from("serve"), OsString::from("--ready-fd"), OsString::from("3")];
        let scoped = command(
            &Decision::Scope(PathBuf::from("/usr/bin/systemd-run")),
            "brindle-serve-4d20000002a",
            OsStr::new("/opt/brindle-remote"),
            &args,
        );
        assert_eq!(scoped.get_program(), "/usr/bin/systemd-run");
        let got: Vec<_> = scoped.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
        assert_eq!(&got[..4], ["--user", "--scope", "--collect", "--quiet"]);
        assert_eq!(got[4], "--unit=brindle-serve-4d20000002a");
        assert_eq!(&got[5..], ["--", "/opt/brindle-remote", "serve", "--ready-fd", "3"]);

        let plain = command(&Decision::Plain("test"), "brindle-hold-1", OsStr::new("/opt/x"), &args);
        assert_eq!(plain.get_program(), "/opt/x");
        assert_eq!(plain.get_args().collect::<Vec<_>>(), ["serve", "--ready-fd", "3"]);
    }

    fn words(command: &Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|word| word.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_role_is_started_by_the_helper_which_asks_first() {
        let args = [OsString::from("hold"), OsString::from("--ready-fd"), OsString::from("3")];
        let helper = OsStr::new("/proc/7/exe");
        let scoped = role_command(
            &Decision::Scope(PathBuf::from("/usr/bin/systemd-run")),
            "brindle-hold-1",
            helper,
            &args,
        );
        assert_eq!(
            words(&scoped),
            ["/proc/7/exe", "scoped", "/usr/bin/systemd-run", "brindle-hold-1", "/proc/7/exe", "hold", "--ready-fd", "3"]
        );
        // Without a scope there is nothing to ask.
        let plain = role_command(&Decision::Plain("test"), "brindle-hold-1", helper, &args);
        assert_eq!(words(&plain), ["/proc/7/exe", "hold", "--ready-fd", "3"]);
    }

    #[test]
    fn a_scope_asks_to_outlive_an_oom_kill_only_when_told() {
        let run = OsStr::new("/usr/bin/systemd-run");
        let policy = "--property=OOMPolicy=continue".to_string();
        let asked = words(&ask_command(run, "brindle-hold-1"));
        assert_eq!(asked[5..], ["--unit=brindle-hold-1-ask", &policy, "--", "true"]);
        let args = [OsString::from("hold")];
        let with = words(&in_scope(run, "brindle-hold-1", OomPolicy::Continue, OsStr::new("/x"), &args));
        assert_eq!(with[5..], ["--unit=brindle-hold-1", &policy, "--", "/x", "hold"]);
        let without = words(&in_scope(run, "brindle-hold-1", OomPolicy::Managers, OsStr::new("/x"), &args));
        assert_eq!(without[5..], ["--unit=brindle-hold-1", "--", "/x", "hold"]);
    }

    #[test]
    fn a_scoped_role_with_too_few_arguments_is_refused() {
        let error = exec_scoped(&[OsString::from("/usr/bin/systemd-run"), OsString::from("unit")]);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}
