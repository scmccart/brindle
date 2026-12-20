//! What a test may find missing on a machine, and how it skips for want of
//! it (`testing R18`): [`skip`] records a test that skipped, and fails it
//! where `BRINDLE_TEST_REQUIRE` says the capability must be there.
//!
//! Both binaries' tests include this file by `#[path]`: the real-process
//! tests here (`support/mod.rs`) and Brindle's unit tests
//! (`src/test_support/mod.rs`). So it names nothing but `std`, and neither
//! crate depends on the other for it (`ports R1`).

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread;

/// The variable that lists, comma-separated, the [`Capability`] names whose
/// [`skip`] fails the test instead.
pub const REQUIRE_VAR: &str = "BRINDLE_TEST_REQUIRE";

/// What a test may find missing on a machine, and skip for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    /// A user manager that makes `systemd-run --user --scope` scopes.
    Scopes,
    /// The packaged ConPTY (`conpty.dll`) beside the test helper.
    PackagedConpty,
    /// A helper build that honours a fault switch (a debug build): ask it
    /// with `--list-fault-switches`.
    FaultSwitches,
    /// An elevated test process (Windows), for what only an elevated
    /// process makes: the protected directories of an elevated server.
    Elevated,
    /// The `brindle-remote` and `brindle-fake-acp-agent` binaries built
    /// beside the test executable, in its profile directory
    /// (`target/<profile>/`), as `cargo test --workspace` builds them and
    /// `cargo test -p brindle` alone doesn't.
    BuiltHelpers,
    /// A `git` on the test's `PATH`, for the tests that read the git state
    /// of temporary repositories (OpenSpec change `agents-git-status`).
    Git,
    /// `dbus-daemon`, `gnome-keyring-daemon` and `busctl`, for the tests
    /// that run a real Secret Service and a fake logind on a private bus
    /// (OpenSpec change `env-secrets`).
    SecretService,
}

impl Capability {
    const ALL: [Capability; 7] = [
        Capability::Scopes,
        Capability::PackagedConpty,
        Capability::FaultSwitches,
        Capability::Elevated,
        Capability::BuiltHelpers,
        Capability::Git,
        Capability::SecretService,
    ];

    /// Its name in [`REQUIRE_VAR`] and in `skipped.log`.
    pub fn name(self) -> &'static str {
        match self {
            Capability::Scopes => "scopes",
            Capability::PackagedConpty => "packaged-conpty",
            Capability::FaultSwitches => "fault-switches",
            Capability::Elevated => "elevated",
            Capability::BuiltHelpers => "built-helpers",
            Capability::Git => "git",
            Capability::SecretService => "secret-service",
        }
    }
}

/// The capabilities `value` (the variable's text, if set) requires, or the
/// name it gives that isn't one.
pub fn parse_required(value: Option<&str>) -> Result<Vec<Capability>, String> {
    let Some(text) = value else {
        return Ok(Vec::new());
    };
    text.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| {
            Capability::ALL.into_iter().find(|capability| capability.name() == name).ok_or_else(|| {
                let names: Vec<_> = Capability::ALL.iter().map(|capability| capability.name()).collect();
                format!("{REQUIRE_VAR} names {name:?}, which isn't one of {}", names.join(", "))
            })
        })
        .collect()
}

/// The capabilities [`REQUIRE_VAR`] requires, read once; a bad value is a
/// test-setup error.
fn required() -> &'static [Capability] {
    static REQUIRED: OnceLock<Vec<Capability>> = OnceLock::new();
    REQUIRED.get_or_init(|| {
        let value = std::env::var_os(REQUIRE_VAR);
        let text = value.as_ref().map(|value| {
            value.to_str().unwrap_or_else(|| panic!("{REQUIRE_VAR} is not UTF-8: {value:?}"))
        });
        parse_required(text).unwrap_or_else(|error| panic!("{error}"))
    })
}

/// Where the skips are logged: `skipped.log` in cargo's temporary directory
/// (`CARGO_TARGET_TMPDIR`, `target/tmp`). Cargo names it only to
/// integration tests, so a unit test finds it from its own executable, in
/// `target/<profile>/deps/`.
fn log_file() -> Result<PathBuf, String> {
    let dir = match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let exe = std::env::current_exe().map_err(|error| format!("no test executable: {error}"))?;
            // `target/<profile>/deps/<exe>` before Rust 1.100, and
            // `target/<profile>/build/<package>/<hash>/out/<exe>` from 1.100 on.
            let profile = match exe.parent() {
                Some(dir) if dir.ends_with("deps") => dir.parent(),
                Some(dir) if dir.ends_with("out") => dir.ancestors().nth(3).filter(|build| build.ends_with("build")).and_then(Path::parent),
                Some(_) | None => None,
            };
            let target = profile
                .and_then(Path::parent)
                .ok_or_else(|| format!("{} is not in target/<profile>/deps or target/<profile>/build", exe.display()))?;
            target.join("tmp")
        }
    };
    Ok(dir.join("skipped.log"))
}

/// Records that the running test skips for want of `capability`, and why:
/// a line `<test>\t<capability>\t<reason>` appended to `target/tmp/skipped.log`
/// ([`log_file`]) and written to stderr. The caller returns after it. Where
/// [`REQUIRE_VAR`] names the capability it panics with the reason instead,
/// since the machine was meant to have it.
pub fn skip(capability: Capability, reason: &str) {
    let test = thread::current().name().unwrap_or("<unnamed>").to_string();
    if required().contains(&capability) {
        panic!(
            "{test} needs {} ({REQUIRE_VAR} requires it): {reason}",
            capability.name()
        );
    }
    let line = format!("{test}\t{}\t{}\n", capability.name(), reason.replace('\n', " "));
    let written = log_file().and_then(|log| {
        if let Some(dir) = log.parent() {
            std::fs::create_dir_all(dir).map_err(|error| format!("couldn't make {}: {error}", dir.display()))?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|error| format!("couldn't record the skip in {}: {error}", log.display()))
    });
    if let Err(error) = written {
        eprintln!("{error}");
    }
    eprint!("skipped: {line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_capabilities_are_named_and_unknown_names_refused() {
        assert_eq!(parse_required(None), Ok(vec![]));
        assert_eq!(
            parse_required(Some("scopes, packaged-conpty,fault-switches")),
            Ok(vec![Capability::Scopes, Capability::PackagedConpty, Capability::FaultSwitches])
        );
        assert_eq!(parse_required(Some("elevated")), Ok(vec![Capability::Elevated]));
        assert_eq!(parse_required(Some("git")), Ok(vec![Capability::Git]));
        assert_eq!(parse_required(Some("secret-service")), Ok(vec![Capability::SecretService]));
        assert_eq!(
            parse_required(Some("fault-switches,built-helpers")),
            Ok(vec![Capability::FaultSwitches, Capability::BuiltHelpers])
        );
        let error = parse_required(Some("scopes,nope")).unwrap_err();
        assert!(error.contains("\"nope\"") && error.contains("built-helpers"), "{error}");
    }

    /// An integration test's and a unit test's skips go to the same log.
    #[test]
    fn skips_are_logged_in_the_target_directorys_tmp() {
        let log = log_file().expect("a log file");
        assert!(log.ends_with("tmp/skipped.log"), "{}", log.display());
        let target = log.parent().and_then(|tmp| tmp.parent()).expect("a target directory");
        assert!(target.join("debug").is_dir() || target.join("release").is_dir(), "{}", target.display());
    }
}
