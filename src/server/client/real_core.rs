//! A real terminal server for the client's tests (`RealCore`, OpenSpec
//! change `e2e-move-down`, design D3): the `brindle-remote` and
//! `brindle-fake-acp-agent` that `cargo test --workspace` builds beside the
//! test executable, a core and its holders started in a server directory of
//! the test's own, and Brindle's own client dialling them.
//!
//! - **The binaries** are found in the profile directory above the test
//!   executable (`target/<profile>/`) and passed to the dial as arguments.
//!   No environment variable is read or set (`testing R7`, `ports R10`).
//!   Missing, or older than the sources cargo built them from (rustc's
//!   dep-info in `deps` for the file cargo uplifted, else cargo's
//!   `<binary>.d`, which `cargo test` doesn't write), they skip the test as
//!   `built-helpers`
//!   (`testing R18`), which `BRINDLE_TEST_REQUIRE` turns into a failure.
//! - **The directories** are the test's own: a [`TempDir`] under the system
//!   temporary directory (short, so the holders' socket paths fit 108
//!   bytes), holding the server directory, the attachment cache, the
//!   helper the dial is given and the test's own files. The roles run in no
//!   systemd scope.
//! - **The guard**, [`RealCore`]'s drop or [`RealCore::stop`], takes the
//!   helper away from the dial (else a connection that loses its core while
//!   a session or request uses it starts another, `START_AFTER` later),
//!   stops the server with
//!   `brindle-remote stop`, waits for its processes to be gone, and fails
//!   the test when one is still running, as an e2e case's leak check does.
//! - **Waits** poll within a limit scaled by `BRINDLE_TEST_SLOW`, through
//!   `test_support::wait`, the app's copy of the real-process tests'
//!   `wait.rs` (that file names their `BIN` and can't be included here).
//!   The dial that starts the core is one: it goes through the client's
//!   own start path, given the fixture's [`CORE_START_LIMIT`] scaled in
//!   place of Brindle's 2 s `START_LIMIT`, a limit of the app's that these
//!   tests don't check and that cores started under a loaded machine's
//!   parallel test binaries missed.
//! - **At most [`CORES_AT_ONCE`]** fixtures live at once in one test
//!   process; the next waits in [`RealCore::new`] for one to go, so a
//!   binary doesn't start a core in every test thread at once.
//!
//! It names nothing above the client's band (`ports R15`): an agent zone's
//! sink is the test's to make, and given as a [`SessionSink`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant, SystemTime};

use brindle_remote_protocol::client::{self, VersionRange};

use super::{
    Connected, Connection, Endpoint, LocalServer, Session, SessionSink, SpawnRequest, connect_offering_within, sys,
};
use crate::server::ServerHelper;
use crate::server::agent::AgentSpawnRequest;
use crate::test_support::TempDir;
use crate::test_support::capability::{Capability, skip};
use crate::test_support::wait::{self, eventually, until};

/// How long a role may take to go after `brindle-remote stop`: a holder
/// hangs its sessions up first (`SIGHUP`, then `SIGKILL` a second later).
const STOP_LIMIT: Duration = Duration::from_secs(10);

/// How long a test waits for what a session says.
pub const HEARD_LIMIT: Duration = Duration::from_secs(10);

/// The pid that started process `pid`, while it runs.
#[cfg(windows)]
pub fn process_parent(pid: u32) -> Option<u32> {
    sys::parent_of(pid).ok().flatten()
}

/// Whether process `pid` is in the process list (a program a test's tab
/// ran, which is gone once its session ended).
#[cfg(windows)]
pub fn process_exists(pid: u32) -> bool {
    sys::parent_of(pid).ok().flatten().is_some()
}

/// How long a dial waits for the ready signal of a core it starts, before
/// [`wait::limit`]'s scale: the fixture's own limit, as [`HEARD_LIMIT`] is,
/// not Brindle's `START_LIMIT`, which no test here checks. The client's
/// start path ends at the ready signal, so a passing start waits no longer.
const CORE_START_LIMIT: Duration = Duration::from_secs(10);

/// How many fixtures one test process keeps at once: as many real cores as
/// its tests ran before the agent zone's own (two of the fixture's, two of
/// the client's), so a binary starts few cores at once however many test
/// threads it runs.
const CORES_AT_ONCE: usize = 4;

/// How long a fixture waits for a place, before [`wait::limit`]'s scale:
/// long enough for the tests holding the places to end, so that only a
/// fixture that never goes (a hung test) makes a waiting one fail.
const PLACE_LIMIT: Duration = Duration::from_secs(120);

/// The fixtures alive in this process, and the signal that one went.
static LIVE: Mutex<usize> = Mutex::new(0);
static WENT: Condvar = Condvar::new();

/// One of the [`CORES_AT_ONCE`] places, given back when dropped.
struct Place;

impl Place {
    /// Waits until fewer than [`CORES_AT_ONCE`] fixtures live, and takes a
    /// place among them; past [`PLACE_LIMIT`] (scaled) it panics, naming
    /// the fixture `tag` that waited.
    fn take(tag: &str) -> Self {
        let limit = wait::limit(PLACE_LIMIT);
        let deadline = Instant::now() + limit;
        let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
        while *live >= CORES_AT_ONCE {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("the real-core fixture `{tag}` found all {CORES_AT_ONCE} places still taken after {limit:?}: a fixture that never went");
            }
            live = WENT.wait_timeout(live, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        *live += 1;
        Place
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
        *live -= 1;
        WENT.notify_one();
    }
}

/// The helper binaries, as cargo names them on this platform.
fn binary(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The built binaries a real core needs.
#[derive(Clone, Debug)]
pub struct Helpers {
    /// `brindle-remote`: the core, the holders and `stop`.
    pub server: PathBuf,
    /// `brindle-fake-acp-agent`, which plays a script as an ACP agent.
    pub fake_agent: PathBuf,
}

impl Helpers {
    /// The helpers beside the running test executable, or why they can't
    /// be used: missing, or older than their sources.
    fn beside_this_test() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|error| format!("no test executable: {error}"))?;
        let dir = profile_dir(&exe).ok_or_else(|| format!("{} has no directory", exe.display()))?;
        let found = Self { server: dir.join(binary("brindle-remote")), fake_agent: dir.join(binary("brindle-fake-acp-agent")) };
        for built in [&found.server, &found.fake_agent] {
            current(built)?;
        }
        Ok(found)
    }
}

/// The profile directory (`target/<profile>/`) of the test executable
/// `exe`: cargo puts a unit test's executable in its `deps` before Rust
/// 1.100, and in `build/<package>/<hash>/out` from 1.100 on.
fn profile_dir(exe: &Path) -> Option<&Path> {
    let dir = exe.parent()?;
    let build = dir.ancestors().nth(3).filter(|build| build.file_name().is_some_and(|name| name == "build"));
    match (dir.file_name(), build) {
        (Some(name), _) if name == "deps" => dir.parent(),
        (Some(name), Some(build)) if name == "out" => build.parent(),
        (Some(_) | None, _) => Some(dir),
    }
}

/// How to get the helpers built, for a skip's reason.
const HOW_TO_BUILD: &str = "run `cargo test --workspace`, which builds them, \
     or `cargo build -p brindle-remote-agent --bins` before `cargo test -p brindle`";

/// The workspace root, against which rustc's dep-info names the sources.
const WORKSPACE: &str = env!("CARGO_MANIFEST_DIR");

/// A built file's size and modification time. An uplifted binary has the
/// size of the file in `deps` it was hard-linked or copied from, and its
/// time too unless the copy didn't keep it.
type Shape = (u64, SystemTime);

/// The shape of the file at `path`, if it can be read.
fn shape(path: &Path) -> Option<Shape> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Whether `built` is there and no older than the sources its dep-info
/// names; why not otherwise. The dep-info is rustc's, in `deps` beside the
/// file cargo uplifted as `built` ([`rustc_dep_info`]), which every cargo
/// command that builds it writes; else cargo's `<built>.d`, which only
/// `cargo build` writes: `cargo test` builds and uplifts the helpers
/// without it.
fn current(built: &Path) -> Result<(), String> {
    let Some((_, time)) = shape(built) else {
        return Err(format!("{} isn't built: {HOW_TO_BUILD}", built.display()));
    };
    let cargos = built.with_file_name(format!(
        "{}.d",
        built.file_stem().unwrap_or_default().to_string_lossy()
    ));
    let (info, searched) = match rustc_dep_info(built) {
        Ok(info) => (info, String::new()),
        Err(searched) => (cargos, format!("{searched}; ")),
    };
    let text = std::fs::read_to_string(&info).map_err(|error| {
        format!("can't tell whether {} is current ({searched}{}: {error}): {HOW_TO_BUILD}", built.display(), info.display())
    })?;
    let sources: Vec<(PathBuf, Option<SystemTime>)> = dep_info_sources(&text)
        .into_iter()
        .map(|source| Path::new(WORKSPACE).join(source))
        .map(|source| {
            let changed = std::fs::metadata(&source).and_then(|meta| meta.modified()).ok();
            (source, changed)
        })
        .collect();
    match newer_source(time, &sources) {
        Some(source) => Err(format!(
            "{} is older than {}, which changed since it was built: {HOW_TO_BUILD}",
            built.display(),
            source.display()
        )),
        None => Ok(()),
    }
}

/// Rustc's dep-info for the binary cargo uplifted as `built`: of the
/// `deps/<crate>-<hash>.d` beside it ([`dep_info_prefix`],
/// [`is_dep_info`]), the one whose binary ([`binary_of`]) is the one
/// `built` was uplifted from ([`uplifted_from`]); else what was searched,
/// for a skip's reason.
fn rustc_dep_info(built: &Path) -> Result<PathBuf, String> {
    let profile = built.parent().ok_or_else(|| format!("{} has no directory", built.display()))?;
    let deps = profile.join("deps");
    let stem = built.file_stem().and_then(|stem| stem.to_str()).ok_or_else(|| format!("{} has no name", built.display()))?;
    let prefix = dep_info_prefix(stem);
    // Rustc's files are in `deps` before Rust 1.100, and in
    // `build/<package>/<hash>/out` from 1.100 on.
    let read = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().filter_map(|entry| entry.ok().map(|entry| entry.path()));
    let outs: Vec<PathBuf> = read(&profile.join("build")).flat_map(|package| read(&package)).map(|hash| hash.join("out")).collect();
    let dirs: Vec<&Path> = std::iter::once(deps.as_path()).chain(outs.iter().map(PathBuf::as_path)).collect();
    if !deps.is_dir() && outs.is_empty() {
        return Err(format!("{} has neither deps nor build", profile.display()));
    }
    let candidates: Vec<(PathBuf, Option<Shape>)> = dirs
        .iter()
        .flat_map(|dir| read(dir))
        .filter(|info| info.file_name().and_then(|name| name.to_str()).is_some_and(|name| is_dep_info(name, &prefix)))
        .map(|info| {
            let binary = binary_of(&info, std::env::consts::EXE_EXTENSION);
            (info, shape(&binary))
        })
        .collect();
    let built_shape = shape(built).ok_or_else(|| format!("{} can't be read", built.display()))?;
    uplifted_from(built_shape, &candidates).map(Path::to_path_buf).ok_or_else(|| {
        let binaries = candidates.iter().filter(|(_, binary)| binary.is_some()).count();
        format!(
            "none of the {} files {prefix}<hash>.d in {} or its build outputs ({binaries} with their binary) is for a binary of {} bytes, as {} is",
            candidates.len(),
            deps.display(),
            built_shape.0,
            built.display()
        )
    })
}

/// The start of the name of rustc's files in `deps` for the binary whose
/// file stem is `stem`: its crate name (the `-` written `_`), then `-`.
fn dep_info_prefix(stem: &str) -> String {
    format!("{}-", stem.replace('-', "_"))
}

/// Whether the file `name` in `deps` is a dep-info of a crate whose files
/// start `prefix` ([`dep_info_prefix`]): `<prefix><hash>.d`, the hash in
/// hex digits, so another crate whose name starts the same isn't one; or
/// `<crate>.d`, the unhashed pair cargo uplifts a binary from on Windows
/// (the hashed one there is the harness `cargo test` builds of it).
fn is_dep_info(name: &str, prefix: &str) -> bool {
    let unhashed = prefix.strip_suffix('-').map(|krate| format!("{krate}.d"));
    unhashed.as_deref() == Some(name)
        || name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(".d"))
            .is_some_and(|hash| !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The binary rustc built beside the dep-info `info` on a platform whose
/// executables end `.<exe_extension>` (`std::env::consts::EXE_EXTENSION`,
/// empty on Linux): `deps/<crate>-<hash>[.exe]`.
fn binary_of(info: &Path, exe_extension: &str) -> PathBuf {
    info.with_extension(exe_extension)
}

/// Of `candidates` (a dep-info, and its binary's shape if it is there), the
/// dep-info of the binary `built` was uplifted from: one of `built`'s
/// size, the one of its time too if there is one (a hard link's, or a copy
/// that kept it), else the newest (a copy that didn't keep the time, as
/// cargo makes where it can't hard-link). A harness or an older build of
/// the same crate differs in size, or is older.
fn uplifted_from(built: Shape, candidates: &[(PathBuf, Option<Shape>)]) -> Option<&Path> {
    candidates
        .iter()
        .filter_map(|(info, binary)| binary.filter(|(size, _)| *size == built.0).map(|binary| (info, binary)))
        .max_by_key(|(_, binary)| (*binary == built, binary.1))
        .map(|(info, _)| info.as_path())
}

/// The files a cargo dep-info file says its binary was built from: its
/// first line, `<binary>: <source> <source> …`, where a space in a path is
/// written `\ `.
fn dep_info_sources(text: &str) -> Vec<PathBuf> {
    let line = text.lines().next().unwrap_or_default();
    // The target ends at the first ": " (a drive's colon has a `\` after it).
    let Some((_, deps)) = line.split_once(": ") else { return Vec::new() };
    let mut sources = Vec::new();
    let mut current = String::new();
    let mut chars = deps.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&' ') => {
                current.push(' ');
                chars.next();
            }
            ' ' => {
                if !current.is_empty() {
                    sources.push(PathBuf::from(std::mem::take(&mut current)));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        sources.push(PathBuf::from(current));
    }
    sources
}

/// The first of `sources` changed after `built`, or gone (`None` for its
/// time): the binary isn't what cargo would build from them now.
fn newer_source(built: SystemTime, sources: &[(PathBuf, Option<SystemTime>)]) -> Option<&Path> {
    sources
        .iter()
        .find(|(_, changed)| changed.is_none_or(|changed| changed > built))
        .map(|(source, _)| source.as_path())
}

/// A real terminal server in a directory of the test's own, and the guard
/// that stops it. [`RealCore::new`] starts nothing: the first dial
/// ([`RealCore::connect`]) starts the core, as Brindle's does.
pub struct RealCore {
    helpers: Helpers,
    /// The endpoint the dial is given: the server directory, and the helper
    /// as a link under `bin`, which the guard removes first.
    endpoint: Endpoint,
    /// Whether the guard has run.
    stopped: bool,
    /// The test's own files: scripts, other helper builds.
    work: PathBuf,
    /// After the server, so the directories go after it.
    temp: TempDir,
    /// Last, so the next fixture starts once this one's server is gone.
    _place: Place,
}

impl RealCore {
    /// The fixture for a test that names itself `tag` (short: it is part of
    /// the socket paths), or `None` after skipping it for want of the
    /// built helpers: the caller returns.
    pub fn new(tag: &str) -> Option<Self> {
        let helpers = match Helpers::beside_this_test() {
            Ok(helpers) => helpers,
            Err(why) => {
                skip(Capability::BuiltHelpers, &why);
                return None;
            }
        };
        let place = Place::take(tag);
        let temp = TempDir::new(&format!("rc-{tag}"));
        let work = temp.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let link = temp.join("bin").join(binary("brindle-remote"));
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        link_helper(&helpers.server, &link);
        // Left for the core to make: a Linux core refuses a directory that
        // isn't private. On Windows the per-build copy makes it first.
        let mut endpoint = Endpoint::at(link, temp.join("server"));
        // The attachment store's cache (`agents-prompt-context`), the
        // test's own as an e2e case's is.
        endpoint.role_env.push(("BRINDLE_CACHE_DIR", temp.join("cache").into_os_string()));
        Some(Self { helpers, endpoint, stopped: false, work, temp, _place: place })
    }

    /// Sets `name` to `value` on every role a dial starts from now on: in
    /// the core's own environment, and its holders' (`local-server-env`'s
    /// first Brindle; a fault switch).
    pub fn set_role_env(&mut self, name: &'static str, value: &str) {
        self.endpoint.role_env.push((name, value.into()));
    }

    /// Skips the test ([`Capability::FaultSwitches`]) and returns true when
    /// the built helper doesn't list the fault switch `switch` (a release
    /// build lists none); the caller returns. Only Linux tests use it
    /// (`real_core::sessions`).
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn skip_without_switch(&self, switch: &str) -> bool {
        let listed = crate::server::hide_window(&mut std::process::Command::new(&self.helpers.server))
            .arg("--list-fault-switches")
            .stdin(std::process::Stdio::null())
            .output();
        let why = match listed {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.lines().any(|line| line.trim() == switch) {
                    return false;
                }
                format!("{} doesn't list {switch} (a release build has none)", self.helpers.server.display())
            }
            Ok(output) => format!("{} --list-fault-switches failed: {output:?}", self.helpers.server.display()),
            Err(error) => format!("can't run {} --list-fault-switches: {error}", self.helpers.server.display()),
        };
        skip(Capability::FaultSwitches, &why);
        true
    }

    /// The endpoint Brindle's dial is given: [`Endpoint::at`] the server
    /// directory, with the helper link and the test's cache.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// This server as `main` would hand it to a window ([`LocalServer`],
    /// design D8): the window's own starts, attaches and listings on this
    /// machine reach it through `client::shared`, its helper looked for
    /// beside a Brindle in the directory of the dial's helper link.
    pub fn local_server(&self) -> LocalServer {
        let bin = self.endpoint.helper.parent().expect("the helper link's directory");
        self.local_server_beside(bin)
    }

    /// As [`RealCore::local_server`], its helper looked for beside a
    /// Brindle in `dir`, at each connection: where a test puts the helper,
    /// or doesn't.
    pub fn local_server_beside(&self, dir: &Path) -> LocalServer {
        LocalServer::serving(&self.endpoint, ServerHelper::beside(dir, None))
    }

    /// The server directory.
    pub fn dir(&self) -> &Path {
        &self.endpoint.dir
    }

    /// The roles' cache directory (`BRINDLE_CACHE_DIR`), where a session's
    /// attachment store is kept unless its spawn names another.
    pub fn cache(&self) -> PathBuf {
        self.temp.join("cache")
    }

    /// The built `brindle-remote` (not the link the dial runs).
    pub fn helper(&self) -> &Path {
        &self.helpers.server
    }

    /// The built `brindle-fake-acp-agent`.
    pub fn fake_agent(&self) -> &Path {
        &self.helpers.fake_agent
    }

    /// A directory for the test's own files, removed before the server is
    /// stopped: a helper build kept here can't start a core after it.
    pub fn work(&self) -> &Path {
        &self.work
    }

    /// Dials the server with Brindle's client, offering `offer`, starting
    /// its core if none is listening, and starts the shared connection's
    /// threads. Its token is `token`: a core closes a connection when a
    /// newer one says the same.
    pub fn connect(&self, token: &str, offer: VersionRange) -> Arc<Connection> {
        let connected = self.dial(token, offer);
        Connection::start(self.endpoint.clone(), token, connected).unwrap()
    }

    /// Reaches the server as a remote's: through `brindle-remote relay`, a
    /// process of its own, which starts the core if none is listening. Such
    /// a link is paced (OpenSpec change `remotes-pace-transfers`). A relay
    /// runs on Linux alone.
    #[cfg(target_os = "linux")]
    pub fn connect_by_relay(&self, token: &str) -> Arc<Connection> {
        struct Relay(Endpoint);
        impl super::relay::Dial for Relay {
            fn name(&self) -> String {
                "the test's relay".into()
            }
            fn launch(&self) -> anyhow::Result<super::link::Link> {
                let mut command = std::process::Command::new(&self.0.helper);
                command.arg("relay").env("BRINDLE_SERVER_DIR", &self.0.dir).envs(self.0.role_env.iter().cloned());
                Ok(super::relay::start(command, wait::limit(CORE_START_LIMIT))?)
            }
        }
        Connection::relay(Arc::new(Relay(self.endpoint.clone())), token, Default::default()).unwrap()
    }

    /// Dials the server as [`RealCore::connect`] does, past `WELCOME`,
    /// starting no threads.
    pub fn dial(&self, token: &str, offer: VersionRange) -> Connected {
        let start_limit = wait::limit(CORE_START_LIMIT);
        connect_offering_within(&self.endpoint, token, offer, start_limit)
            .unwrap_or_else(|error| panic!("dialling the real core: {error:#}\n{}", self.logs()))
    }

    /// [`RealCore::dial`], giving its failure: while a killed core's socket
    /// is still going, say.
    pub fn try_dial(&self, token: &str, offer: VersionRange) -> anyhow::Result<Connected> {
        connect_offering_within(&self.endpoint, token, offer, wait::limit(CORE_START_LIMIT))
    }

    /// Writes `lines` as a script for the fake agent to play (its format is
    /// in `docs/reference/e2e.md`, "The fake ACP agent") and gives its path.
    pub fn agent_script(&self, lines: &[String]) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = self.work.join(format!("agent-{}.script", NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    /// Starts an agent session on `connection` that runs the fake agent
    /// playing `script`, under the profile name `Fake`, with its transcript
    /// going to `sink` (an agent zone's `agent::sink::Sink`, say).
    pub fn spawn_agent(&self, connection: &Arc<Connection>, script: &Path, sink: Box<dyn SessionSink>) -> Session {
        self.spawn_agent_with(connection, self.agent_request(script), sink)
    }

    /// The request [`RealCore::spawn_agent`] starts the fake agent with:
    /// playing `script`, profile `Fake`, offered terminals, in the core's
    /// own directory. A test changes what it needs (the command, say).
    pub fn agent_request(&self, script: &Path) -> AgentSpawnRequest {
        AgentSpawnRequest {
            command: self.helpers.fake_agent.display().to_string(),
            args: vec![script.display().to_string()],
            cwd: None,
            env: BTreeMap::new(),
            profile: "Fake".into(),
            conversation: None,
            start: None,
            keeping: Default::default(),
            options: Vec::new(),
            terminals: true,
            cwd_required: false,
            suggestions: crate::config::Suggestions::On,
            alone: false,
            billing: crate::config::ProfileBilling::Auto,
            // The tool the server is given in `session/new` is a test's own
            // to switch on (`agents-mcp-server`): the fake agent ignores it.
            tools: false,
            rules: None,
            rules_paused: false,
        }
    }

    /// Starts an agent session for `request` on `connection`, with its
    /// transcript going to `sink`.
    pub fn spawn_agent_with(
        &self,
        connection: &Arc<Connection>,
        request: AgentSpawnRequest,
        sink: Box<dyn SessionSink>,
    ) -> Session {
        let connection = connection.clone();
        Session::start_agent_with(move || Ok(connection), request, sink)
    }

    /// Starts a terminal session for `request` on `connection`, and gives
    /// it with what its tab would hear.
    pub fn spawn_terminal(&self, connection: &Arc<Connection>, request: SpawnRequest) -> Terminal {
        let (tx, heard) = mpsc::channel();
        let connection = connection.clone();
        let session = Session::start_with(move || Ok(connection), request, Box::new(Hearing(tx)));
        Terminal { session, heard, output: Vec::new(), said: Vec::new() }
    }

    /// The server's processes running the role `role` (`serve`, `hold`):
    /// those whose command line has it after the program. Only Linux tests
    /// use it (`agent::view::tests::real_core::continues`).
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn role_pids(&self, role: &str) -> Vec<u32> {
        let processes = sys::server_processes(&self.endpoint).unwrap_or_else(|error| panic!("reading the server's processes: {error}"));
        let runs = |line: &str| line.split(' ').skip(1).find(|word| !word.starts_with('-')) == Some(role);
        processes.into_iter().filter(|(_, line)| runs(line)).map(|(pid, _)| pid).collect()
    }

    /// Every process of the server, by pid: on Windows, where the process
    /// list names no role, a test tells its core from a session's holder
    /// by [`process_parent`] of the session's program.
    #[cfg(windows)]
    pub fn server_pids(&self) -> Vec<u32> {
        let processes = sys::server_processes(&self.endpoint).unwrap_or_else(|error| panic!("reading the server's processes: {error}"));
        processes.into_iter().map(|(pid, _)| pid).collect()
    }

    /// Kills the process `pid` (one of the server's) at once.
    pub fn kill(&self, pid: u32) {
        sys::kill(pid);
    }

    /// The server's logs, for a failure message.
    pub fn logs(&self) -> String {
        let mut text = String::new();
        let entries = std::fs::read_dir(self.dir()).into_iter().flatten().flatten();
        let mut logs: Vec<PathBuf> =
            entries.map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ext| ext == "log")).collect();
        logs.sort();
        for log in logs {
            text.push_str(&format!("--- {}\n", log.display()));
            text.push_str(&std::fs::read_to_string(&log).unwrap_or_default());
        }
        text
    }

    /// The guard, run now: stops the server and fails the test when any of
    /// its processes is still running afterwards.
    pub fn stop(&mut self) {
        if let Err(problem) = self.shut_down() {
            panic!("{problem}");
        }
    }

    /// Takes the helper away from the dial, stops the server, waits for its
    /// processes to go, ends any left and removes the server directory.
    /// Once only. What went wrong, if anything did.
    fn shut_down(&mut self) -> Result<(), String> {
        if std::mem::replace(&mut self.stopped, true) {
            return Ok(());
        }
        let mut problem = None;
        // A connection that loses its core starts another from its
        // endpoint's helper. With the link and the test's own builds gone,
        // none can.
        let bin = self.temp.join("bin");
        if let Err(error) = std::fs::remove_dir_all(&bin) {
            problem.get_or_insert(format!("can't remove {}: {error}", bin.display()));
        }
        // On Windows a running agent keeps its working directory, which a
        // test may have put under `work`, from being deleted: that one is
        // tried again once the processes are gone.
        let work_left = std::fs::remove_dir_all(&self.work).err();
        let stopped = crate::server::hide_window(&mut std::process::Command::new(&self.helpers.server))
            .arg("stop")
            .env("BRINDLE_SERVER_DIR", self.dir())
            .stdin(std::process::Stdio::null())
            .output();
        match stopped {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                problem.get_or_insert(format!("`brindle-remote stop` failed: {output:?}"));
            }
            Err(error) => {
                problem.get_or_insert(format!("can't run `brindle-remote stop`: {error}"));
            }
        }
        let mut left = Ok(Vec::new());
        eventually(STOP_LIMIT, || {
            left = sys::server_processes(&self.endpoint);
            left.as_ref().is_ok_and(Vec::is_empty)
        });
        match left {
            Ok(left) if left.is_empty() => {}
            Ok(left) => {
                let named: Vec<String> = left.iter().map(|(pid, what)| format!("{pid} ({what})")).collect();
                problem.get_or_insert(format!(
                    "left running after `brindle-remote stop`: {}\n{}",
                    named.join(", "),
                    self.logs()
                ));
                for (pid, _) in left {
                    sys::kill(pid);
                }
                eventually(STOP_LIMIT, || sys::server_processes(&self.endpoint).is_ok_and(|left| left.is_empty()));
            }
            Err(error) => {
                problem.get_or_insert(format!("can't tell whether the server's processes are gone: {error}"));
            }
        }
        if let Some(first) = work_left {
            let work = self.work.clone();
            if !eventually(STOP_LIMIT, || !work.exists() || std::fs::remove_dir_all(&work).is_ok()) {
                problem.get_or_insert(format!("can't remove {}: {first}", work.display()));
            }
        }
        // Windows keeps a role's image (its copy under the directory's
        // `bin`) from being deleted for a moment after the role is gone.
        let dir = self.dir().to_path_buf();
        let removed = eventually(STOP_LIMIT, || !dir.exists() || std::fs::remove_dir_all(&dir).is_ok());
        if !removed {
            problem.get_or_insert(format!("can't remove {}", dir.display()));
        }
        problem.map_or(Ok(()), Err)
    }
}

impl Drop for RealCore {
    fn drop(&mut self) {
        let result = self.shut_down();
        if let Err(problem) = result
            && !std::thread::panicking()
        {
            panic!("{problem}");
        }
    }
}

/// Puts the helper at `link` for the dial to run: a symbolic link on Unix,
/// a hard link (else a copy) on Windows, where a symbolic link needs a
/// privilege.
fn link_helper(helper: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(helper, link).unwrap();
    #[cfg(windows)]
    if std::fs::hard_link(helper, link).is_err() {
        std::fs::copy(helper, link).unwrap();
    }
}

/// What a terminal session's tab heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Note(String),
    Replay(bool),
    Exited(Option<i32>),
    Lost(String),
    Failed(String),
    Broken(String),
}

/// A tab's sink that tells the test what it heard.
struct Hearing(mpsc::Sender<Result<Vec<u8>, Heard>>);

impl SessionSink for Hearing {
    fn output(&mut self, bytes: &[u8]) {
        self.0.send(Ok(bytes.to_vec())).ok();
    }
    fn note(&mut self, text: &str) {
        self.0.send(Err(Heard::Note(text.into()))).ok();
    }
    fn replay(&mut self, active: bool) {
        self.0.send(Err(Heard::Replay(active))).ok();
    }
    fn exited(&mut self, code: Option<i32>) {
        self.0.send(Err(Heard::Exited(code))).ok();
    }
    fn lost(&mut self, reason: &str) {
        self.0.send(Err(Heard::Lost(reason.into()))).ok();
    }
    fn failed(&mut self, error: &anyhow::Error) {
        self.0.send(Err(Heard::Failed(format!("{error:#}")))).ok();
    }
    fn broken(&mut self, reason: &str) {
        self.0.send(Err(Heard::Broken(reason.into()))).ok();
    }
}

/// A terminal session on the real core, and what its tab heard so far.
pub struct Terminal {
    pub session: Session,
    heard: mpsc::Receiver<Result<Vec<u8>, Heard>>,
    /// Its output, as it came.
    pub output: Vec<u8>,
    /// Everything else, in order.
    pub said: Vec<Heard>,
}

impl Terminal {
    /// Takes what has come.
    fn take(&mut self) {
        while let Ok(heard) = self.heard.try_recv() {
            match heard {
                Ok(bytes) => self.output.extend(bytes),
                Err(heard) => self.said.push(heard),
            }
        }
    }

    /// Waits until the output holds `text`.
    pub fn until_output(&mut self, text: &str) {
        until(&format!("{text:?} in the output"), HEARD_LIMIT, || {
            self.take();
            String::from_utf8_lossy(&self.output).contains(text).then_some(())
        });
    }

    /// Waits until the tab has heard what `find` picks out, and gives it.
    /// Only Linux tests use it (`real_core::sessions`).
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn until_heard<T>(&mut self, what: &str, mut find: impl FnMut(&Heard) -> Option<T>) -> T {
        until(what, HEARD_LIMIT, || {
            self.take();
            self.said.iter().find_map(&mut find)
        })
    }

    /// Takes what has come, without waiting. Only Linux tests use it.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn heard(&mut self) -> &[Heard] {
        self.take();
        &self.said
    }

    /// Waits until the program has exited, and gives its code.
    pub fn until_exited(&mut self) -> Option<i32> {
        until("the program's exit", HEARD_LIMIT, || {
            self.take();
            self.said.iter().find_map(|heard| match heard {
                Heard::Exited(code) => Some(*code),
                Heard::Note(_) | Heard::Replay(_) | Heard::Lost(_) | Heard::Failed(_) | Heard::Broken(_) => None,
            })
        })
    }
}

/// The client protocols Brindle offers (`client::PROTOCOLS`).
pub const OFFER: VersionRange = client::PROTOCOLS;

/// How long the client goes on reconnecting to a local core it lost before
/// it gives up, for a test that waits past it.
pub use super::connection::RECONNECT_LIMIT;

// A terminal session's client against the real core: its environment, its
// holder lost, its holder's fault (OpenSpec change `e2e-move-down`, 3.7).
mod sessions;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::client::try_connect;

    #[test]
    fn a_unit_tests_helpers_are_in_the_directory_above_its_deps() {
        let exe = Path::new("target").join("debug").join("deps").join("brindle-0123");
        assert_eq!(profile_dir(&exe), Some(Path::new("target").join("debug").as_path()));
        // Rust 1.100's layout: `build/<package>/<hash>/out`.
        let exe = Path::new("target/debug/build/brindle/0123/out/brindle-0123");
        assert_eq!(profile_dir(exe), Some(Path::new("target").join("debug").as_path()));
        // An executable outside `deps` (an integration test's runner, say).
        let exe = Path::new("target").join("release").join("brindle");
        assert_eq!(profile_dir(&exe), Some(Path::new("target").join("release").as_path()));
    }

    #[test]
    fn a_dep_info_names_its_sources_spaces_and_drives_included() {
        let text = "/t/debug/brindle-remote: /src/a.rs /src/my\\ dir/b.rs\n\n/src/a.rs:\n";
        assert_eq!(dep_info_sources(text), [PathBuf::from("/src/a.rs"), PathBuf::from("/src/my dir/b.rs")]);
        let text = "C:\\t\\debug\\brindle-remote.exe: C:\\src\\a.rs C:\\src\\b.rs";
        assert_eq!(dep_info_sources(text), [PathBuf::from("C:\\src\\a.rs"), PathBuf::from("C:\\src\\b.rs")]);
        assert_eq!(dep_info_sources(""), Vec::<PathBuf>::new());
        // Rustc's, in `deps`: its first rule is for the dep-info itself,
        // with the same sources, named from the workspace root.
        let text = "/t/debug/deps/brindle_remote-0a1b.d: remote-agent/src/main.rs remote-agent/src/acp.rs\n\n\
                    /t/debug/deps/brindle_remote-0a1b: remote-agent/src/main.rs remote-agent/src/acp.rs\n";
        let sources = ["remote-agent/src/main.rs", "remote-agent/src/acp.rs"].map(PathBuf::from);
        assert_eq!(dep_info_sources(text), sources);
    }

    #[test]
    fn the_dep_info_of_an_uplifted_binary_is_the_one_whose_binary_has_its_size_and_time() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let built = (4096, at(100));
        let candidates = [
            // The same build's test harness, and an older build of its size.
            (PathBuf::from("deps/brindle_remote-aa.d"), Some((8192, at(100)))),
            (PathBuf::from("deps/brindle_remote-bb.d"), Some((4096, at(90)))),
            // One whose binary is gone.
            (PathBuf::from("deps/brindle_remote-cc.d"), None),
            (PathBuf::from("deps/brindle_remote-dd.d"), Some((4096, at(100)))),
            // A newer one of its size, whose time isn't the uplifted one's.
            (PathBuf::from("deps/brindle_remote-ee.d"), Some((4096, at(110)))),
        ];
        assert_eq!(uplifted_from(built, &candidates), Some(Path::new("deps/brindle_remote-dd.d")));
        assert_eq!(uplifted_from(built, &candidates[..1]), None, "a harness of another size");
        assert_eq!(uplifted_from(built, &[]), None);
    }

    /// A copy that didn't keep its time (cargo copies where it can't
    /// hard-link, as on some Windows file systems): the newest of its size.
    #[test]
    fn a_copied_binarys_dep_info_is_the_newest_of_its_size() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let built = (4096, at(500));
        let candidates = [
            (PathBuf::from("deps/brindle_remote-aa.d"), Some((8192, at(400)))),
            (PathBuf::from("deps/brindle_remote-bb.d"), Some((4096, at(90)))),
            (PathBuf::from("deps/brindle_remote-cc.d"), Some((4096, at(400)))),
            (PathBuf::from("deps/brindle_remote-dd.d"), None),
        ];
        assert_eq!(uplifted_from(built, &candidates), Some(Path::new("deps/brindle_remote-cc.d")));
    }

    /// The names cargo and rustc give on Linux and on Windows.
    #[test]
    fn a_helpers_dep_info_and_binary_are_named_as_rustc_names_them_in_deps() {
        let prefix = dep_info_prefix("brindle-remote");
        assert_eq!(prefix, "brindle_remote-");
        assert_eq!(dep_info_prefix("brindle-fake-acp-agent"), "brindle_fake_acp_agent-");
        assert!(is_dep_info("brindle_remote-0123abcd4567ef89.d", &prefix));
        assert!(is_dep_info("brindle_remote.d", &prefix));
        for other in [
            "brindle_remote-0123abcd4567ef89.exe",
            "brindle_remote-0123abcd4567ef89.pdb",
            "brindle_remote-0123abcd4567ef89",
            "brindle_remote_agent-0123abcd4567ef89.d",
            "brindle_remote-.d",
            "brindle_remote_agent.d",
            "brindle_remote.d.tmp",
            "brindle_remote-0123abcd.d.tmp",
            "brindle-remote.d",
        ] {
            assert!(!is_dep_info(other, &prefix), "{other}");
        }
        let info = Path::new(r"D:\a\brindle\brindle\target\debug\deps").join("brindle_remote-0123abcd.d");
        assert_eq!(binary_of(&info, "exe").file_name(), Some(std::ffi::OsStr::new("brindle_remote-0123abcd.exe")));
        let info = Path::new("target/debug/deps/brindle_remote-0123abcd.d");
        assert_eq!(binary_of(info, ""), Path::new("target/debug/deps/brindle_remote-0123abcd"));
    }

    /// A helper cargo built this run is current by its own dep-info, which
    /// a plain `cargo test --workspace` writes: rustc's in `deps`, whatever
    /// became of cargo's `<binary>.d`.
    #[test]
    fn a_built_helpers_dep_info_is_found_in_deps() {
        let helpers = match Helpers::beside_this_test() {
            Ok(helpers) => helpers,
            Err(why) => return skip(Capability::BuiltHelpers, &why),
        };
        for built in [&helpers.server, &helpers.fake_agent] {
            let info = rustc_dep_info(built).unwrap_or_else(|searched| panic!("no dep-info in deps for {}: {searched}", built.display()));
            assert!(info.parent().is_some_and(|dir| dir.ends_with("deps") || dir.ends_with("out")), "{}", info.display());
        }
    }

    #[test]
    fn a_helper_is_stale_when_a_source_changed_after_it_or_is_gone() {
        let built = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let at = |secs| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs));
        let sources = |times: &[Option<SystemTime>]| -> Vec<(PathBuf, Option<SystemTime>)> {
            times.iter().enumerate().map(|(n, time)| (PathBuf::from(format!("s{n}.rs")), *time)).collect()
        };
        assert_eq!(newer_source(built, &sources(&[at(10), at(100)])), None);
        assert_eq!(newer_source(built, &sources(&[at(10), at(101)])), Some(Path::new("s1.rs")));
        assert_eq!(newer_source(built, &sources(&[None, at(10)])), Some(Path::new("s0.rs")));
        assert_eq!(newer_source(built, &[]), None);
    }

    /// The fixture itself: a real core runs a terminal session whose input
    /// and output go through Brindle's client, and the guard leaves no
    /// process of the server running.
    #[test]
    fn a_real_core_runs_a_terminal_session_and_leaves_no_process() {
        let Some(mut real) = RealCore::new("term") else { return };
        let connection = real.connect("real-term", OFFER);
        #[cfg(unix)]
        let (command, args) = ("/bin/sh", vec!["-c".to_string(), r#"read line; echo "got $line""#.to_string()]);
        #[cfg(windows)]
        let (command, args) = ("cmd.exe", ["/d", "/v:on", "/c", "set /p line=& echo got !line!"].map(String::from).to_vec());
        let request = SpawnRequest {
            command: Some(command.into()),
            args,
            cwd: None,
            env: std::env::vars().collect(),
            cols: 80,
            rows: 24,
            cell_w: 8,
            cell_h: 16,
            scrollback: 0,
            policy: client::Policy::Kill,
            profile: Some("Shell".into()),
            cwd_required: false,
        };
        let mut terminal = real.spawn_terminal(&connection, request);
        terminal.session.input(b"hello\r");
        terminal.until_output("got hello");
        assert_eq!(terminal.until_exited(), Some(0), "{:?}", terminal.said);
        // What `sys::server_processes` finds the server's processes by: the
        // server directory in their environment on Unix, and an image under
        // the per-build copies on Windows.
        #[cfg(unix)]
        let found_by = format!("BRINDLE_SERVER_DIR={}", real.endpoint().dir.display());
        #[cfg(windows)]
        let found_by = format!("an image under {}", real.endpoint().copies.display());
        assert!(
            !sys::server_processes(real.endpoint()).unwrap().is_empty(),
            "the server runs, found by {found_by}\n{}",
            real.logs()
        );
        // Brindle has no console host of its own: they belong to the
        // holder (`windows-conpty-host`'s check of Brindle's children).
        #[cfg(windows)]
        {
            let hosts: Vec<String> = sys::child_images(std::process::id())
                .unwrap()
                .into_iter()
                .filter(|image| image.eq_ignore_ascii_case("OpenConsole.exe") || image.eq_ignore_ascii_case("conhost.exe"))
                .collect();
            assert!(hosts.is_empty(), "console hosts under the test process: {hosts:?}");
        }

        real.stop();
        assert!(sys::server_processes(real.endpoint()).unwrap().is_empty());
        assert!(try_connect(real.endpoint()).unwrap().is_none(), "the core no longer listens");
        assert!(!real.dir().exists());
        // The helper the connection would start another core from is gone.
        assert!(!real.endpoint().helper.exists());
        assert!(real.helper().is_file(), "the build itself is kept");
    }

    /// A connection nothing uses any more stops once its core is stopped:
    /// its reader thread ends at once, starting no core and polling for none
    /// through the client's `RECONNECT_LIMIT`, and the connection has ended.
    #[test]
    fn a_connection_nothing_uses_stops_when_its_core_is_stopped() {
        let Some(mut real) = RealCore::new("unused") else { return };
        let connection = real.connect("real-unused", OFFER);
        assert!(connection.list().unwrap().is_empty());
        assert!(!connection.reader_finished(), "the reader reads");

        real.stop();
        let stopped = std::time::Instant::now();
        // Well before the core it would start `START_AFTER` later.
        until("the reader's end", super::super::connection::START_AFTER, || connection.reader_finished().then_some(()));
        assert!(stopped.elapsed() < RECONNECT_LIMIT, "{:?}", stopped.elapsed());
        assert!(connection.is_dead());
        let error = connection.list().unwrap_err().to_string();
        assert!(error.contains("nothing used the connection"), "{error}");
    }

    /// A sink that says when its agent session runs.
    struct Running(mpsc::Sender<()>);

    impl SessionSink for Running {
        fn output(&mut self, _: &[u8]) {}
        fn note(&mut self, _: &str) {}
        fn replay(&mut self, _: bool) {}
        fn exited(&mut self, _: Option<i32>) {}
        fn lost(&mut self, _: &str) {}
        fn failed(&mut self, error: &anyhow::Error) {
            panic!("the agent session failed: {error:#}");
        }
        fn broken(&mut self, _: &str) {}
        fn running(&mut self) {
            self.0.send(()).ok();
        }
    }

    /// The fixture's agent session: the fake agent plays a script from the
    /// test's own directory, and the guard takes the script away with the
    /// helper, before the server stops.
    #[test]
    fn a_real_core_runs_the_fake_agent_from_a_script_of_the_tests() {
        let Some(mut real) = RealCore::new("agent") else { return };
        assert!(real.fake_agent().is_file());
        let lines = [
            "expect initialize",
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#,
            "expect session/new",
            r#"respond {"sessionId":"s1"}"#,
        ];
        let script = real.agent_script(&lines.map(String::from));
        assert!(script.starts_with(real.work()));
        let connection = real.connect("real-agent", OFFER);
        let (tx, running) = mpsc::channel();
        let session = real.spawn_agent(&connection, &script, Box::new(Running(tx)));
        until("the agent session running", HEARD_LIMIT, || running.try_recv().ok());
        let (id, _) = session.id_and_key().expect("running");
        assert!(connection.list().unwrap().iter().any(|info| info.session == id && info.profile.as_deref() == Some("Fake")));

        real.stop();
        assert!(!script.exists() && !real.work().exists());
    }

    /// `agents-usage-ledger` 5.1: the real core's `WELCOME` offers `USAGE`,
    /// and a turn the fake agent answers with its usage is the ledger's
    /// row, under the spawn's profile, the agent's name and the model the
    /// answer named, asked through Brindle's connection.
    #[test]
    fn a_fake_agents_turn_is_a_row_of_the_ledger_brindle_asks_for() {
        let Some(mut real) = RealCore::new("usage") else { return };
        let lines = [
            "expect initialize",
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#,
            "expect session/new",
            r#"respond {"sessionId":"s1"}"#,
            "expect session/prompt",
            r#"respond {"stopReason":"end_turn","usage":{"inputTokens":1200,"outputTokens":80},"_meta":{"quota":{"model_usage":[{"model":"m1","token_count":{"inputTokens":1200,"outputTokens":80}}]}}}"#,
        ];
        let script = real.agent_script(&lines.map(String::from));
        let connection = real.connect("real-usage", OFFER);
        let limit = Some(HEARD_LIMIT);
        let empty = connection.usage_within(None, limit).expect("the core keeps a ledger");
        assert!(empty.rows.is_empty() && empty.conversations == 0, "{empty:?}");

        let (tx, running) = mpsc::channel();
        let session = real.spawn_agent(&connection, &script, Box::new(Running(tx)));
        until("the agent session running", HEARD_LIMIT, || running.try_recv().ok());
        session.prompt("hi").expect("the session runs");
        let ledger = until("the ledger holds the turn", HEARD_LIMIT, || {
            connection.usage_within(None, limit).ok().filter(|ledger| !ledger.rows.is_empty())
        });
        let row = client::UsageRow {
            profile: Some("Fake".into()),
            agent: "fake".into(),
            title: None,
            model: Some("m1".into()),
            figures: client::UsageFigures { input: Some(1200), output: Some(80), turns: Some(1), ..Default::default() },
        };
        assert_eq!(ledger.rows, [row]);
        assert_eq!(ledger.conversations, 1);
        assert_eq!((ledger.kept_aside, ledger.unsaved), (None, None));
        real.stop();
    }
}
