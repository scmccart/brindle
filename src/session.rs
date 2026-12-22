//! Session restore: the windows and tabs recorded while Brindle runs, the
//! state file they are written to, and how a recorded tab is reopened.
//!
//! The state lives in `session.toml` under `$BRINDLE_STATE_DIR`, else
//! `$XDG_STATE_HOME/brindle` (`~/.local/state/brindle`), or
//! `%LOCALAPPDATA%\brindle` on Windows (`%LOCALAPPDATA%\brindle\state-elevated`
//! for an elevated Brindle); with none of them, nowhere. Only
//! the process holding `session.lock` reads or writes it, so a second
//! Brindle never duplicates the first one's tabs.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use brindle_remote_protocol::client::KeptOption;
use brindle_term_core::shell_integration::{PathStyle, is_absolute_path};

use crate::config::{Config, Profile, RemoteName, RemoteProblem};
use crate::recent_dirs::{self, RecentDirs, RecentLoad};
use crate::agent_options::{self, AgentOptionsLoad, Remembered, RememberedValue};
use crate::server::Host;
use crate::start_dir::{Inputs, Requested, remote_default, remote_start};
use crate::zone_tree::{SplitAxis, ZoneId, ZoneTree};

/// The state file format this build reads and writes.
pub const VERSION: u32 = 1;
pub const FILE_NAME: &str = "session.toml";
const LOCK_NAME: &str = "session.lock";
/// The smallest window a restore opens (the window's minimum size).
pub const MIN_SIZE: (f32, f32) = (360.0, 200.0);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    #[serde(default)]
    pub windows: Vec<WindowState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    /// Logical pixels of the window's (restore) size.
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub maximized: bool,
    /// Index into `tabs`.
    #[serde(default)]
    pub active: usize,
    #[serde(default)]
    pub tabs: Vec<TabState>,
}

/// The terminal server session a zone showed, on its tab's endpoint: its
/// id, and the key that tells it from a later session that reused the id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSession {
    pub id: u32,
    pub key: String,
}

/// A node in a local tab's recorded binary zone split tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZoneNodeState {
    /// For a leaf: its working directory. Omitted for a split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// For a leaf: its terminal server session, attached again on restore
    /// when it is still detached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<ServerSession>,
    /// For a leaf: the profile its zone ran (OpenSpec change
    /// `zones-mixed-tabs`, decision 7). Every leaf this version writes has
    /// one; a leaf without one, from an earlier version, takes the tab's
    /// `profile` and `remote`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// For a leaf with a `profile`: where its zone ran when that was a
    /// remote endpoint (none: this machine).
    #[serde(default, skip_serializing_if = "RecordedRemote::skipped")]
    pub remote: Option<RecordedRemote>,
    /// True on the leaf that had focus when recorded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
    /// For a split: `horizontal` or `vertical`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<SplitAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<Box<ZoneNodeState>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Box<ZoneNodeState>>,
}

/// A recorded remote endpoint, read apart from the rest of the file: the
/// name of the remote it ran on. Anything else (the target table an earlier
/// build wrote, or a newer build's form) is `Unread`, and its zone restores
/// where its profile says, the rest of the file kept (`railway R5`,
/// `process R15`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedRemote {
    Named(RemoteName),
    Unread,
}

impl RecordedRemote {
    /// Whether a `remote` is left out of the file: none, or one that wasn't
    /// read (never written back as anything).
    pub(crate) fn skipped(remote: &Option<Self>) -> bool {
        !matches!(remote, Some(Self::Named(_)))
    }

    /// The remote's name, when one was read.
    pub fn name(&self) -> Option<&RemoteName> {
        match self {
            Self::Named(name) => Some(name),
            Self::Unread => None,
        }
    }
}

impl Serialize for RecordedRemote {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Named(name) => name.serialize(serializer),
            Self::Unread => serializer.serialize_none(),
        }
    }
}

impl<'de> Deserialize<'de> for RecordedRemote {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        match RemoteName::deserialize(value) {
            Ok(name) => Ok(Self::Named(name)),
            Err(error) => {
                log::warn!("state file: a recorded remote isn't a remote's name ({error}); it is read as none");
                Ok(Self::Unread)
            }
        }
    }
}

impl ZoneNodeState {
    pub fn leaf(cwd: Option<PathBuf>, active: bool) -> Self {
        Self { cwd, session: None, profile: None, remote: None, active, split: None, first: None, second: None }
    }

    pub fn split(axis: SplitAxis, first: ZoneNodeState, second: ZoneNodeState) -> Self {
        Self {
            cwd: None,
            session: None,
            profile: None,
            remote: None,
            active: false,
            split: Some(axis),
            first: Some(Box::new(first)),
            second: Some(Box::new(second)),
        }
    }

    /// Builds a `ZoneNodeState` from a `ZoneTree`, returning `None` for a
    /// single-zone tree (which is recorded in the top-level `cwd` and
    /// `session` alone). `leaves` gives each zone's directory and session;
    /// a zone it leaves out isn't recorded, as in [`record_zones`].
    pub fn from_tree(tree: &ZoneTree, active: ZoneId, leaves: &HashMap<ZoneId, ZoneRecord>) -> Option<Self> {
        match tree {
            ZoneTree::Leaf(_) => None,
            ZoneTree::Split { .. } => Self::record_node(tree, active, leaves),
        }
    }

    /// `tree` as recorded, without the leaves `leaves` leaves out: a split's
    /// other side takes a left-out leaf's place. `None` when no leaf is
    /// recorded.
    fn record_node(tree: &ZoneTree, active: ZoneId, leaves: &HashMap<ZoneId, ZoneRecord>) -> Option<Self> {
        match tree {
            ZoneTree::Leaf(id) => {
                let ZoneRecord { cwd, session, profile, remote } = leaves.get(id)?.clone();
                let remote = remote.map(RecordedRemote::Named);
                Some(Self { session, profile: Some(profile), remote, ..Self::leaf(cwd, *id == active) })
            }
            ZoneTree::Split { axis, first, second } => {
                match (Self::record_node(first, active, leaves), Self::record_node(second, active, leaves)) {
                    (Some(first), Some(second)) => Some(Self::split(*axis, first, second)),
                    (one, other) => one.or(other),
                }
            }
        }
    }

    /// Whether this leaf, or any leaf under this split, recorded a session.
    fn has_session(&self) -> bool {
        self.session.is_some()
            || self.first.as_ref().is_some_and(|n| n.has_session())
            || self.second.as_ref().is_some_and(|n| n.has_session())
    }

    /// The active leaf's directory.
    fn active_cwd(&self) -> Option<PathBuf> {
        self.active_leaf().and_then(|leaf| leaf.cwd.clone())
    }

    /// The active leaf.
    fn active_leaf(&self) -> Option<&Self> {
        match (&self.first, &self.second) {
            (Some(first), Some(second)) => first.active_leaf().or_else(|| second.active_leaf()),
            _ => self.active.then_some(self),
        }
    }

    /// Whether any leaf recorded its own profile: a file this version (or
    /// a later one) wrote.
    fn has_zone_profiles(&self) -> bool {
        self.profile.is_some()
            || self.first.as_ref().is_some_and(|n| n.has_zone_profiles())
            || self.second.as_ref().is_some_and(|n| n.has_zone_profiles())
    }
}

/// What session restore records of one zone, which its view gathers: its
/// directory, its terminal server session, its profile's name and the
/// remote endpoint it runs on (none: this machine).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZoneRecord {
    pub cwd: Option<PathBuf>,
    pub session: Option<ServerSession>,
    pub profile: String,
    pub remote: Option<RemoteName>,
}

/// What a tab records of its zones ([`record_zones`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedZones {
    /// The active zone's profile and remote endpoint: the tab's own, which
    /// an earlier Brindle restores every zone with.
    pub profile: String,
    pub remote: Option<RemoteName>,
    /// The active zone's directory.
    pub cwd: Option<PathBuf>,
    /// The split tree, when two or more zones are recorded.
    pub zones: Option<ZoneNodeState>,
    /// A single recorded zone's session (a split's are in `zones`).
    pub session: Option<ServerSession>,
}

/// What a tab records of its zone `tree`: each zone's directory and session
/// from `leaves`, which has no entry for a zone that only shows a message
/// (an attach that failed, design.md decision 10). Such a zone isn't
/// recorded: a split's other side takes its place, the first zone left is
/// active when the active one went, and a tab with no zone left isn't
/// recorded (`None`).
pub fn record_zones(tree: &ZoneTree, active: ZoneId, leaves: &HashMap<ZoneId, ZoneRecord>) -> Option<RecordedZones> {
    let mut node = ZoneNodeState::record_node(tree, active, leaves)?;
    let remote_of = |leaf: &ZoneNodeState| leaf.remote.as_ref().and_then(RecordedRemote::name).cloned();
    if node.split.is_none() {
        // A single zone is recorded in the tab's own fields.
        let (profile, remote) = (node.profile.clone().unwrap_or_default(), remote_of(&node));
        return Some(RecordedZones { profile, remote, cwd: node.cwd, zones: None, session: node.session });
    }
    if !node.has_active() {
        node.activate_first();
    }
    let active = node.active_leaf()?;
    let (profile, remote) = (active.profile.clone().unwrap_or_default(), remote_of(active));
    Some(RecordedZones { profile, remote, cwd: node.active_cwd(), zones: Some(node), session: None })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[allow(
    clippy::large_enum_variant,
    reason = "one value per tab, read from or written to the state file once; boxing `Local`'s fields changes nothing the file shows"
)]
pub enum TabState {
    /// A local tab: rerun the profile in `cwd` (or
    /// `zones` when split into 2+ zones).
    Local {
        profile: String,
        #[serde(default, skip_serializing_if = "RecordedRemote::skipped")]
        remote: Option<RecordedRemote>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zones: Option<ZoneNodeState>,
        /// A single-zone tab's terminal server session (a split tab's are
        /// in `zones`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<ServerSession>,
    },
    /// An entry of a kind this build doesn't restore, such as the tmux
    /// sessions (`kind = "tmux"`) older versions recorded: parsing drops it,
    /// so the other entries still restore, and snapshots never write it.
    #[serde(other)]
    Skipped,
}

impl WindowState {
    /// Drops the entries this build doesn't restore; `active` follows its
    /// entry, or the entry before it when that one was dropped.
    fn drop_skipped(&mut self) {
        let mut active = None;
        let mut tabs = Vec::new();
        for (ix, tab) in std::mem::take(&mut self.tabs).into_iter().enumerate() {
            if tab == TabState::Skipped {
                continue;
            }
            if ix <= self.active {
                active = Some(tabs.len());
            }
            tabs.push(tab);
        }
        self.tabs = tabs;
        self.active = active.unwrap_or(0);
    }
}

impl State {
    pub fn new(windows: Vec<WindowState>) -> Self {
        State { version: VERSION, windows }
    }

    /// Parses a state file. Unknown versions and malformed data are errors,
    /// each with a reason to log. Windows without tabs are dropped, so the
    /// result may have no windows (the last window was closed).
    pub fn parse(text: &str) -> Result<State, String> {
        #[derive(Deserialize)]
        struct Version {
            version: Option<u32>,
        }
        let version: Version = toml::from_str(text).map_err(|e| format!("not a valid state file: {}", e.message()))?;
        match version.version {
            Some(VERSION) => {}
            Some(other) => return Err(format!("unknown format version {other} (this Brindle reads {VERSION})")),
            None => return Err("no format version".into()),
        }
        let mut state: State = toml::from_str(text).map_err(|e| format!("not a valid state file: {}", e.message()))?;
        for window in &mut state.windows {
            window.drop_skipped();
        }
        state.windows.retain(|w| !w.tabs.is_empty());
        for window in &mut state.windows {
            window.active = window.active.min(window.tabs.len() - 1);
        }
        Ok(state)
    }

    /// The state's file text, or why it can't be serialized (a directory
    /// whose name isn't valid UTF-8, say).
    pub fn to_text(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }
}

/// What [`state_dir`] decides from, read from the environment by
/// [`StateEnv::read`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct StateEnv {
    /// `BRINDLE_STATE_DIR`, when set and not empty.
    pub named: Option<PathBuf>,
    /// The platform's directory for state: `$XDG_STATE_HOME` (absolute) on
    /// Linux, `%LOCALAPPDATA%` on Windows.
    pub platform: Option<PathBuf>,
    /// The home directory (`$HOME`), whose `.local/state` stands in for
    /// `$XDG_STATE_HOME`; none on Windows, which always has the platform's.
    pub home: Option<PathBuf>,
    /// Whether Windows' rules apply, under which an elevated Brindle keeps
    /// its state apart from an unelevated one's.
    pub on_windows: bool,
    /// Whether this process runs elevated (Windows' high integrity level),
    /// which `main` reads from its token; `false` from [`StateEnv::read`].
    /// Linux ignores it.
    pub elevated: bool,
}

impl StateEnv {
    /// The environment's values. On Linux both come from the environment
    /// itself, never the password database, so a Brindle started without
    /// `HOME` has no state directory rather than one it wasn't told about.
    /// On Windows the base is `%LOCALAPPDATA%` as the environment says, as
    /// for the terminal server's directory, else the known folder.
    pub fn read() -> Self {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let named = set("BRINDLE_STATE_DIR");
        if cfg!(windows) {
            let platform = set("LOCALAPPDATA").filter(|dir| dir.is_absolute()).or_else(dirs::data_local_dir);
            return StateEnv { named, platform, home: None, on_windows: true, elevated: false };
        }
        StateEnv {
            named,
            platform: set("XDG_STATE_HOME").filter(|dir| dir.is_absolute()),
            home: set("HOME"),
            on_windows: false,
            elevated: false,
        }
    }
}

/// The directory in `%LOCALAPPDATA%\brindle` an elevated Brindle keeps its
/// state in on Windows, as its terminal server is in `run-elevated`.
pub const ELEVATED_DIR: &str = "state-elevated";

/// Where the state file and lock live: `BRINDLE_STATE_DIR`, else `brindle`
/// in the platform's directory for state, else in the home directory's
/// `.local/state`. On Windows an elevated Brindle's default is
/// [`ELEVATED_DIR`] in that `brindle` ([`is_elevated_default`]), so it is an
/// instance of its own; a `BRINDLE_STATE_DIR` is used as it is, whoever
/// set it having chosen the directory. `None` when there is none of them:
/// Brindle then runs on its own and saves nothing ([`NO_STATE_DIR`]).
pub fn state_dir(env: &StateEnv) -> Option<PathBuf> {
    if let Some(dir) = &env.named {
        return Some(dir.clone());
    }
    let base = env.platform.clone().or_else(|| env.home.as_ref().map(|home| home.join(".local/state")))?;
    let dir = base.join("brindle");
    Some(if is_elevated_default(env) { dir.join(ELEVATED_DIR) } else { dir })
}

/// Whether [`state_dir`] depends on the process's elevation: on Windows,
/// with no `BRINDLE_STATE_DIR`. A Brindle that can't tell whether it runs
/// elevated then has no state directory.
pub fn depends_on_elevation(env: &StateEnv) -> bool {
    env.on_windows && env.named.is_none()
}

/// Whether [`state_dir`] is an elevated Brindle's own default on Windows,
/// which must be made for Administrators and SYSTEM only (and held) before
/// the lock is taken or anything is read from it, so an unelevated process
/// can't plant or swap what it holds.
pub fn is_elevated_default(env: &StateEnv) -> bool {
    depends_on_elevation(env) && env.elevated && env.platform.is_some()
}

/// The window's notice when there is no state directory.
pub const NO_STATE_DIR: &str = "Brindle can't save its session: no state directory (set BRINDLE_STATE_DIR)";

/// The window's notice when Brindle can't tell whether it runs elevated,
/// which decides its state directory on Windows, and `why`.
pub fn unknown_elevation_notice(why: &str) -> String {
    format!("Brindle can't save its session: can't tell whether it runs elevated ({why})")
}

/// The window's notice when an elevated Brindle's state directory can't be
/// made for Administrators and SYSTEM only, and `why`, which names it.
pub fn elevated_dir_notice(why: &str) -> String {
    format!("Brindle can't save its session in its elevated state directory: {why}")
}

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

/// Reads the state in `dir`. A missing file is `Ok(None)`; anything else
/// that can't be restored is an error naming the file.
pub fn load(dir: &Path) -> Result<Option<State>, String> {
    let path = state_path(dir);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("ignoring session state {}: {err}", path.display())),
    };
    match State::parse(&text) {
        // Nothing was open at the end (the last tab closed): a normal launch.
        Ok(state) if state.windows.is_empty() => Ok(None),
        Ok(state) => Ok(Some(state)),
        Err(why) => Err(format!("ignoring session state {}: {why}", path.display())),
    }
}

/// One state directory's file (`session.toml`, `recent-dirs.toml`), written
/// in ticket order: a write
/// is skipped when a newer ticket has landed, so a slow background write
/// can't replace the final one on quit. The order is this value's own, so
/// two directories' writes never skip each other's.
#[derive(Debug)]
pub struct StateFile {
    dir: PathBuf,
    name: &'static str,
    issued: AtomicU64,
    /// The ticket of the last write that landed; `None` before the first.
    landed: Mutex<Option<u64>>,
}

impl StateFile {
    pub fn new(dir: PathBuf, name: &'static str) -> Self {
        Self { dir, name, issued: AtomicU64::new(0), landed: Mutex::new(None) }
    }

    /// The next ticket, newer than every one issued before it.
    pub fn ticket(&self) -> u64 {
        self.issued.fetch_add(1, Ordering::SeqCst)
    }

    /// Replaces the file with `text` in one step (temp file + rename),
    /// readable only by the user, unless a write with a newer ticket than
    /// `ticket` has landed already.
    pub fn write(&self, text: &str, ticket: u64) -> std::io::Result<()> {
        let mut landed = self.landed.lock().unwrap_or_else(|e| e.into_inner());
        if landed.is_some_and(|landed| ticket < landed) {
            return Ok(());
        }
        private_dir().create(&self.dir)?;
        let tmp = self.dir.join(format!("{}.tmp", self.name));
        let mut file = private_file().truncate(true).open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, self.path())?;
        *landed = Some(ticket);
        Ok(())
    }

    /// The state file's path, for messages.
    pub fn path(&self) -> PathBuf {
        self.dir.join(self.name)
    }
}

/// Exclusive ownership of the state directory, held while this lives.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

impl Lock {
    /// Takes the lock without waiting. Fails if another process (or another
    /// open of the lock file) holds it.
    pub fn acquire(dir: &Path) -> std::io::Result<Lock> {
        private_dir().create(dir)?;
        let file = private_file().truncate(false).open(dir.join(LOCK_NAME))?;
        // flock(LOCK_EX | LOCK_NB) on Unix, LockFileEx on Windows.
        file.try_lock().map_err(|err| match err {
            std::fs::TryLockError::Error(err) => err,
            std::fs::TryLockError::WouldBlock => std::io::ErrorKind::WouldBlock.into(),
        })?;
        Ok(Lock { _file: file })
    }
}

/// A builder for the state directory: readable only by the user on Unix.
/// On Windows, `%LOCALAPPDATA%` is already per-user.
fn private_dir() -> std::fs::DirBuilder {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

/// Options for writing a state file, created readable only by the user on
/// Unix.
fn private_file() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

// ---- restoring ------------------------------------------------------------------

/// A resolved zone node after applying working-directory fallbacks.
#[derive(Debug, Clone, PartialEq)]
pub enum RestoredZoneNode {
    Leaf { zone: Box<ResolvedZone>, active: bool },
    Split {
        axis: SplitAxis,
        first: Box<RestoredZoneNode>,
        second: Box<RestoredZoneNode>,
    },
}

/// One recorded zone resolved against the config ([`resolve_zone`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedZone {
    /// The index of the profile it runs: its recorded one, else the
    /// default profile.
    pub profile: usize,
    /// Where it runs: the remote it recorded a session on (by name, with
    /// that remote's current keys), else its profile's endpoint. The
    /// problem when there is none to run on: the recorded remote no longer
    /// exists, or the profile's remote can't be used. The zone then says why
    /// and starts nothing.
    pub host: Result<Host, RemoteProblem>,
    pub cwd: PathBuf,
    pub session: Option<ServerSession>,
    /// Its recorded profile's name when the config has no such profile any
    /// more, for the zone's dim line.
    pub missing: Option<String>,
}

/// The leaves of a restored split: each zone as resolved.
pub type RestoredLeaves = Vec<(ZoneId, ResolvedZone)>;

impl RestoredZoneNode {
    /// Converts this resolved node into a `(ZoneTree, leaves, active_id)`:
    /// each leaf with its directory and its recorded session.
    pub fn into_tree(self) -> (ZoneTree, RestoredLeaves, ZoneId) {
        let mut next_id = 1u64;
        let mut leaves = Vec::new();
        let mut active_id = None;
        let tree = Self::build_tree(self, &mut next_id, &mut leaves, &mut active_id);
        let active = active_id.or_else(|| leaves.first().map(|(id, ..)| *id)).unwrap_or(ZoneId(1));
        (tree, leaves, active)
    }

    fn build_tree(
        node: RestoredZoneNode,
        next_id: &mut u64,
        leaves: &mut RestoredLeaves,
        active_id: &mut Option<ZoneId>,
    ) -> ZoneTree {
        match node {
            RestoredZoneNode::Leaf { zone, active } => {
                let id = ZoneId(*next_id);
                *next_id += 1;
                if active && active_id.is_none() {
                    *active_id = Some(id);
                }
                leaves.push((id, *zone));
                ZoneTree::Leaf(id)
            }
            RestoredZoneNode::Split { axis, first, second } => ZoneTree::Split {
                axis,
                first: Box::new(Self::build_tree(*first, next_id, leaves, active_id)),
                second: Box::new(Self::build_tree(*second, next_id, leaves, active_id)),
            },
        }
    }
}

/// What to open for a recorded tab, after the fallbacks.
#[derive(Debug, Clone, PartialEq)]
pub enum RestoredTab {
    /// Launch profile `profile` in `cwd` (or `zones` when split), on `host`.
    Local {
        profile: usize,
        /// Where the tab's zones run: the endpoint they recorded sessions
        /// on, else the profile's; the problem when there is none
        /// ([`ResolvedZone::host`]).
        host: Result<Host, RemoteProblem>,
        cwd: PathBuf,
        title: Option<String>,
        zones: Option<RestoredZoneNode>,
        /// A single-zone tab's recorded session, attached when still detached.
        session: Option<ServerSession>,
        /// The recorded profile's name when the config has no such profile
        /// any more (the tab took the default one), for the shell to report.
        missing_profile: Option<String>,
    },
}

/// A recorded directory on `host`, else `profile`'s own when the profile
/// runs there, else a remote's own `cwd`, else home (`~` on a remote
/// endpoint, which it expands).
/// `is_dir` is the probe for a local directory (the shell passes
/// `Path::is_dir`).
///
/// A directory recorded for this machine counts only when it is a plain
/// absolute path in `style`, this machine's path style: the rule a
/// program's report follows ([`is_absolute_path`]). Any other is as good
/// as none, and is never probed. A record is what a program once reported,
/// and a state file from before that rule may still hold a path it refuses
/// now.
fn resolve_cwd(
    cwd: Option<&Path>,
    host: &Host,
    profile: &Profile,
    config: &Config,
    home: &Path,
    style: PathStyle,
    is_dir: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    // The profile's directory is a path on its own endpoint.
    let own = Host::of(config, profile).is_ok_and(|own| own == *host).then_some(profile);
    if !host.is_local() {
        // The recorded directory, else the profile's, else the remote's
        // `cwd`, else `~` (`start_dir`): a restored remote zone never
        // starts with no directory, which would leave it in `/`.
        let recorded = cwd.map(Requested::path);
        let inputs = Inputs { requested: recorded.as_ref(), profile_cwd: own.and_then(|p| p.cwd.as_deref()) };
        return PathBuf::from(remote_start(&inputs, remote_default(config, host)).dir);
    }
    cwd.filter(|d| is_absolute_path(&d.to_string_lossy(), style))
        .filter(|d| is_dir(d))
        .map(Path::to_path_buf)
        .or_else(|| own.and_then(|p| p.working_directory(Some(home))).filter(|d| is_dir(d)))
        .unwrap_or_else(|| home.to_path_buf())
}

/// What a leaf or a tab recorded as where it ran.
#[derive(Clone, Copy)]
enum Recorded<'a> {
    /// This machine.
    Local,
    /// The remote with this name.
    Remote(&'a RemoteName),
    /// A remote an earlier or later build wrote in a form this one doesn't
    /// read: as good as nothing.
    Unread,
}

impl<'a> Recorded<'a> {
    fn of(remote: Option<&'a RecordedRemote>) -> Self {
        match remote {
            None => Self::Local,
            Some(RecordedRemote::Named(name)) => Self::Remote(name),
            Some(RecordedRemote::Unread) => Self::Unread,
        }
    }
}

/// Where a restored zone of `profile` runs, and whether that is where it
/// was recorded (so its recorded directory means something there). A zone
/// with a session record runs on the endpoint it recorded, whatever its
/// profile names now, a remote by its name with the keys it has now; one
/// without follows its profile. The recorded endpoint is compared by name,
/// so a remote whose keys changed is the same one, and one that no longer
/// exists or was unread is none.
fn restored_host(
    config: &Config,
    profile: &Profile,
    recorded: Recorded<'_>,
    has_session: bool,
) -> (Result<Host, RemoteProblem>, bool) {
    let recorded_host = match recorded {
        Recorded::Local => Some(Host::Local),
        Recorded::Remote(name) => Host::recorded(config, name).ok(),
        Recorded::Unread => None,
    };
    let host = match (has_session, recorded) {
        (true, Recorded::Local) => Ok(Host::Local),
        (true, Recorded::Remote(name)) => Host::recorded(config, name),
        (true, Recorded::Unread) | (false, _) => Host::of(config, profile),
    };
    let same = matches!((&host, &recorded_host), (Ok(host), Some(recorded)) if host == recorded);
    (host, same)
}

/// What a recorded tab gives the zones that recorded no profile of their
/// own (an earlier version's), and the probes [`resolve_zone`] needs.
pub struct TabDefaults<'a> {
    /// The tab's recorded profile's name and remote endpoint.
    pub profile: &'a str,
    pub remote: Option<&'a RecordedRemote>,
    /// Whether any of the tab's zones recorded a session, which keeps
    /// every zone of an earlier version's tab on the recorded endpoint.
    pub has_session: bool,
    pub home: &'a Path,
    pub style: PathStyle,
    pub is_dir: &'a dyn Fn(&Path) -> bool,
}

/// A recorded zone resolved against the config (OpenSpec change
/// `zones-mixed-tabs`, decision 7): the profile it recorded, else its
/// tab's (a leaf from an earlier version), by name, else the default
/// profile with the missing name kept; the endpoint it recorded when it
/// has a session record there, else its profile's ([`restored_host`]); its
/// directory when that is still the same endpoint, else its profile's or
/// home there. A recorded remote that wasn't read leaves the zone where its
/// profile says. A zone with a session on a remote no remote has the name of
/// is refused, as is one whose profile's remote can't be used when it has no
/// session record ([`ResolvedZone::host`]).
pub fn resolve_zone(leaf: &ZoneNodeState, tab: &TabDefaults<'_>, config: &Config) -> ResolvedZone {
    let own = leaf.profile.is_some();
    let name = leaf.profile.as_deref().unwrap_or(tab.profile);
    let found = config.profile_index(name);
    let missing = found.is_none().then(|| name.to_string());
    let index = found.unwrap_or_else(|| config.default_profile_index());
    let profile = &config.profiles[index];
    let recorded = Recorded::of(if own { leaf.remote.as_ref() } else { tab.remote });
    let has_session = if own { leaf.session.is_some() } else { tab.has_session };
    let (host, same_endpoint) = restored_host(config, profile, recorded, has_session);
    let cwd = match &host {
        Ok(host) => resolve_cwd(
            leaf.cwd.as_deref().filter(|_| same_endpoint),
            host,
            profile,
            config,
            tab.home,
            tab.style,
            tab.is_dir,
        ),
        Err(_) => PathBuf::new(),
    };
    ResolvedZone { profile: index, host, cwd, session: leaf.session.clone(), missing }
}

fn resolve_zone_node(node: &ZoneNodeState, tab: &TabDefaults<'_>, config: &Config) -> RestoredZoneNode {
    if let (Some(axis), Some(first), Some(second)) = (node.split, node.first.as_deref(), node.second.as_deref()) {
        RestoredZoneNode::Split {
            axis,
            first: Box::new(resolve_zone_node(first, tab, config)),
            second: Box::new(resolve_zone_node(second, tab, config)),
        }
    } else {
        RestoredZoneNode::Leaf { zone: Box::new(resolve_zone(node, tab, config)), active: node.active }
    }
}

/// Resolves a recorded tab against the current config: an unknown profile
/// becomes the default one (and is named in `missing_profile`), and a
/// vanished directory the profile's own (or `home`). `is_dir` is the probe
/// for whether a local directory is still there, and `style` how this
/// machine's programs spell one: a directory recorded for this machine
/// that isn't absolute in it is no directory, and isn't probed. `None` for
/// an entry that isn't restored (parsing drops those).
///
/// A tab whose zones recorded terminal server sessions stays on the
/// endpoint it recorded, whatever its profile targets now, so they can be
/// attached there; its zones without a session start there too, as a
/// split of the tab would. A tab with no session record follows its
/// profile, and keeps its directories only when that is still the same
/// endpoint (the "Remote endpoint identity" requirement).
pub fn resolve_tab(
    tab: &TabState,
    config: &Config,
    home: &Path,
    style: PathStyle,
    is_dir: &dyn Fn(&Path) -> bool,
) -> Option<RestoredTab> {
    let (name, recorded_remote, cwd, title, zones, session) = match tab {
        TabState::Local { profile, remote, cwd, title, zones, session } => (
            profile,
            remote.as_ref(),
            cwd.as_deref(),
            title.as_deref().and_then(|t| {
                let trimmed = t.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            }),
            zones.as_ref(),
            session.as_ref(),
        ),
        TabState::Skipped => return None,
    };
    let found = config.profile_index(name);
    let missing_profile = found.is_none().then(|| name.clone());
    let index = found.unwrap_or_else(|| config.default_profile_index());
    let profile = &config.profiles[index];
    let has_session = session.is_some() || zones.is_some_and(ZoneNodeState::has_session);
    let (host, same_endpoint) = restored_host(config, profile, Recorded::of(recorded_remote), has_session);
    let cwd = match &host {
        Ok(host) => resolve_cwd(cwd.filter(|_| same_endpoint), host, profile, config, home, style, is_dir),
        Err(_) => PathBuf::new(),
    };
    let defaults = TabDefaults { profile: name, remote: recorded_remote, has_session, home, style, is_dir };
    // An earlier version's split, whose zones have no profile of their own,
    // restores only on the endpoint it recorded, as it did; a split whose
    // zones each recorded theirs restores each where it ran.
    let zones = zones
        .filter(|z| z.has_zone_profiles() || same_endpoint)
        .map(|z| resolve_zone_node(z, &defaults, config))
        .filter(|z| matches!(z, RestoredZoneNode::Split { .. }));
    // Only with a record, which keeps the tab on its endpoint.
    let session = session.cloned();
    Some(RestoredTab::Local { profile: index, host, cwd, title, zones, session, missing_profile })
}

/// The recorded windows as the one window Brindle has: every window's tabs
/// in order, with the first window's size and active tab. `None` when no
/// window has tabs.
pub fn merge_windows(windows: Vec<WindowState>) -> Option<WindowState> {
    let mut windows = windows.into_iter().filter(|w| !w.tabs.is_empty());
    let mut merged = windows.next()?;
    for window in windows {
        merged.tabs.extend(window.tabs);
    }
    Some(merged)
}

/// `window` without the local zones whose recorded terminal server session
/// is gone (`alive` says which are left, from this machine's server): a
/// split's other side takes a dropped zone's place, and a tab with no zone
/// left is dropped. Zones with no record stay, and so do the remote
/// zones', whose sessions are their endpoints': a zone runs where its own
/// record says, else (an earlier version's) where its tab's does. `None`
/// when no tab is left.
pub fn drop_lost_zones(mut window: WindowState, alive: impl Fn(&ServerSession) -> bool) -> Option<WindowState> {
    let mut active = None;
    let mut tabs = Vec::new();
    for (ix, tab) in std::mem::take(&mut window.tabs).into_iter().enumerate() {
        let tab = match tab {
            TabState::Local { profile, remote, cwd, title, zones: Some(zones), session } => {
                let tab_is_local = remote.is_none();
                let lost = |leaf: &ZoneNodeState| {
                    let local = match leaf.profile {
                        Some(_) => leaf.remote.is_none(),
                        None => tab_is_local,
                    };
                    local && leaf.session.as_ref().is_some_and(|s| !alive(s))
                };
                match prune_zones(zones, &lost) {
                    None => continue,
                    // One zone left: recorded as a single-zone tab is, with
                    // its own profile and endpoint when it recorded them.
                    Some(leaf) if leaf.split.is_none() => {
                        let (profile, remote) = match (leaf.profile, leaf.remote) {
                            (Some(own), remote @ Some(RecordedRemote::Named(_))) => (own, remote),
                            (Some(own), Some(RecordedRemote::Unread) | None) => (own, None),
                            (None, _) => (profile, remote),
                        };
                        TabState::Local { profile, remote, cwd: leaf.cwd.or(cwd), title, zones: None, session: leaf.session }
                    }
                    Some(mut zones) => {
                        if !zones.has_active() {
                            zones.activate_first();
                        }
                        TabState::Local { profile, remote, cwd, title, zones: Some(zones), session }
                    }
                }
            }
            TabState::Local { zones: None, remote: None, session: Some(ref session), .. } if !alive(session) => continue,
            tab @ (TabState::Local { .. } | TabState::Skipped) => tab,
        };
        if ix <= window.active {
            active = Some(tabs.len());
        }
        tabs.push(tab);
    }
    if tabs.is_empty() {
        return None;
    }
    window.tabs = tabs;
    window.active = active.unwrap_or(0);
    Some(window)
}

/// `node` without its lost leaves; `None` when none is left.
fn prune_zones(node: ZoneNodeState, lost: &impl Fn(&ZoneNodeState) -> bool) -> Option<ZoneNodeState> {
    let is_split = node.first.is_some() && node.second.is_some();
    if !is_split && lost(&node) {
        return None;
    }
    match (node.first, node.second) {
        (Some(first), Some(second)) => match (prune_zones(*first, lost), prune_zones(*second, lost)) {
            (Some(first), Some(second)) => Some(ZoneNodeState { first: Some(Box::new(first)), second: Some(Box::new(second)), ..node }),
            (one, other) => one.or(other),
        },
        _ => Some(ZoneNodeState { first: None, second: None, ..node }),
    }
}

impl ZoneNodeState {
    fn has_active(&self) -> bool {
        self.active
            || self.first.as_ref().is_some_and(|n| n.has_active())
            || self.second.as_ref().is_some_and(|n| n.has_active())
    }

    fn activate_first(&mut self) {
        match &mut self.first {
            Some(first) => first.activate_first(),
            None => self.active = true,
        }
    }
}

// ---- recording --------------------------------------------------------------------

/// One tab as seen when taking a snapshot.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "one value per tab, built when the state is recorded and dropped after it is written"
)]
pub enum SnapshotTab {
    Local {
        profile: String,
        remote: Option<RemoteName>,
        cwd: Option<PathBuf>,
        title: Option<String>,
        zones: Option<ZoneNodeState>,
        session: Option<ServerSession>,
    },
    /// Not recorded (message tabs and the settings tab).
    Skip,
}

/// Turns a window's tabs into recorded entries, skipped tabs dropped.
/// Returns the entries and the entry the active tab maps to.
pub fn collapse(tabs: &[SnapshotTab], active: usize) -> (Vec<TabState>, usize) {
    let mut entries = Vec::new();
    let mut active_entry = None;
    for (ix, tab) in tabs.iter().enumerate() {
        let entry = match tab {
            SnapshotTab::Local { profile, remote, cwd, title, zones, session } => {
                entries.push(TabState::Local {
                    profile: profile.clone(),
                    remote: remote.clone().map(RecordedRemote::Named),
                    cwd: cwd.clone(),
                    title: title.clone(),
                    zones: zones.clone(),
                    session: session.clone(),
                });
                Some(entries.len() - 1)
            }
            SnapshotTab::Skip => None,
        };
        if ix == active {
            active_entry = entry;
        }
    }
    let active = active_entry.unwrap_or(0).min(entries.len().saturating_sub(1));
    (entries, active)
}

struct Entry {
    window: u64,
    /// Creation order, which is the order windows are restored in.
    order: u64,
    state: WindowState,
}

/// The recorded windows of this process (a GPUI global).
#[derive(Default)]
pub struct SessionStore {
    entries: Vec<Entry>,
    /// Something was recorded or forgotten: until then there is nothing to
    /// write (an empty store must not replace a file not yet restored from).
    touched: bool,
    /// The text the state file last received from this process: set only by
    /// [`next_write`] when it returns `Write`, and kept through failures, so
    /// the next state that serializes is written when it differs from this.
    last_written: Option<String>,
    /// The serialization failure last reported, cleared by any state that
    /// serializes, so a failure that repeats every check is reported once.
    unserializable: Option<toml::ser::Error>,
    lock: Option<Lock>,
}

/// The recent directories of this process (a GPUI global, OpenSpec change
/// `agents-directory-picker` decision 10): the list in `recent-dirs.toml`
/// beside the session state, kept while Brindle runs and written like the
/// session state is (changes only, off the UI thread, and once more on quit).
/// Only the instance that owns the state directory writes; a file of a
/// later version is read as empty and never written over.
#[derive(Debug, Default)]
pub struct RecentStore {
    dirs: RecentDirs,
    /// Whether this process may write the file.
    owner: bool,
    /// The file is of a later version: left as it is.
    newer: bool,
    /// Changed since the last write was taken.
    dirty: bool,
    /// Changed at all this run: the final write is then due even when the
    /// tick took the last change (the exit ends a tick's background write).
    touched: bool,
}

impl gpui::Global for RecentStore {}

impl RecentStore {
    /// Reads `dir`'s list; the notice is what a file that doesn't read, or
    /// that a later Brindle wrote, is logged as.
    pub fn load(dir: Option<&Path>, owner: bool) -> (Self, Option<String>) {
        let mut store = Self { owner, ..Self::default() };
        let Some(dir) = dir else { return (store, None) };
        let path = dir.join(recent_dirs::FILE_NAME);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return (store, None),
            Err(err) => return (store, Some(format!("ignoring recent directories {}: {err}", path.display()))),
        };
        let notice = match RecentDirs::parse(&text, crate::terminal::process::LOCAL_PATH_STYLE) {
            RecentLoad::Read(dirs) => {
                store.dirs = dirs;
                None
            }
            RecentLoad::Bad(why) => Some(format!("ignoring recent directories {}: {why}", path.display())),
            RecentLoad::Newer(version) => {
                store.newer = true;
                Some(format!(
                    "leaving recent directories {} as it is: it is of format version {version}, newer than this Brindle reads",
                    path.display()
                ))
            }
        };
        (store, notice)
    }

    /// `host`'s directories, most recent first.
    pub fn for_host(&self, host: &Host) -> &[String] {
        self.dirs.for_host(host)
    }

    /// An agent zone started in `dir` on `host`.
    pub fn record(&mut self, host: &Host, dir: &str, style: PathStyle) {
        if self.dirs.record(host, dir, style) {
            self.dirty = true;
            self.touched = true;
        }
    }

    /// `host`'s directories written in full, its home directory being
    /// `home` ([`RecentDirs::write_in_full`]).
    pub fn write_in_full(&mut self, host: &Host, home: &str, style: PathStyle) {
        if self.dirs.write_in_full(host, home, style) {
            self.dirty = true;
            self.touched = true;
        }
    }

    /// `dir` is gone, or was forgotten from the palette.
    pub fn forget(&mut self, host: &Host, dir: &str, style: PathStyle) {
        if self.dirs.forget(host, dir, style) {
            self.dirty = true;
            self.touched = true;
        }
    }

    /// The file's text when a change waits to be written (the tick), taking
    /// it.
    pub fn pending_write(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.text()
    }

    /// The file's text when anything changed this run (quit).
    pub fn final_write(&mut self) -> Option<String> {
        self.dirty = false;
        if !self.touched {
            return None;
        }
        self.text()
    }

    fn text(&self) -> Option<String> {
        if !self.owner || self.newer {
            return None;
        }
        match self.dirs.to_text() {
            Ok(text) => Some(text),
            Err(err) => {
                log::warn!("not writing recent directories: they can't be serialized: {err}");
                None
            }
        }
    }
}

/// The option values agent profiles remember (a GPUI global, OpenSpec
/// change `agents-option-memory` decision 7): the values in
/// `agent-options.toml` beside the session state, kept while Brindle runs
/// and written as the recent directories are (changes only, off the UI
/// thread, and once more on quit). Only the instance that owns the state
/// directory writes; a file of a later version is read as empty and never
/// written over, and one that doesn't read is replaced by the next write.
#[derive(Debug, Default)]
pub struct AgentOptionsStore {
    remembered: Remembered,
    /// Whether this process may write the file.
    owner: bool,
    /// The file is of a later version: left as it is.
    newer: bool,
    /// Changed since the last write was taken.
    dirty: bool,
    /// Changed at all this run: the final write is then due even when the
    /// tick took the last change.
    touched: bool,
}

impl gpui::Global for AgentOptionsStore {}

impl AgentOptionsStore {
    /// Reads `dir`'s file; the notice is what a file that doesn't read, or
    /// that a later Brindle wrote, is logged as.
    pub fn load(dir: Option<&Path>, owner: bool) -> (Self, Option<String>) {
        let mut store = Self { owner, ..Self::default() };
        let Some(dir) = dir else { return (store, None) };
        let path = dir.join(agent_options::FILE_NAME);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return (store, None),
            Err(err) => return (store, Some(format!("ignoring agent options {}: {err}", path.display()))),
        };
        let notice = match Remembered::parse(&text) {
            AgentOptionsLoad::Read(remembered) => {
                store.remembered = *remembered;
                None
            }
            AgentOptionsLoad::Bad(why) => Some(format!("ignoring agent options {}: {why}", path.display())),
            AgentOptionsLoad::Newer(version) => {
                store.newer = true;
                Some(format!(
                    "leaving agent options {} as it is: it is of format version {version}, newer than this Brindle reads",
                    path.display()
                ))
            }
        };
        (store, notice)
    }

    /// The values a new conversation of `profile` starts with over its
    /// own: its remembered ones while it sets `remember_options`, else
    /// none. None without the global (a test's app that set none).
    pub fn starting(profile: &Profile, cx: &gpui::App) -> Vec<RememberedValue> {
        if !profile.remember_options {
            return Vec::new();
        }
        cx.try_global::<Self>().map(|store| store.for_profile(&profile.name).to_vec()).unwrap_or_default()
    }

    /// Profile `profile`'s values, least recently chosen first. A newer
    /// file's are never read.
    pub fn for_profile(&self, profile: &str) -> &[RememberedValue] {
        self.remembered.for_profile(profile)
    }

    /// The person's choice `value`, confirmed in a zone of `profile`.
    pub fn remember(&mut self, profile: &str, value: RememberedValue) {
        if self.remembered.remember(profile, value) {
            self.changed();
        }
    }

    /// Conversation `id` on `host` had `values` while its agent was ready
    /// (OpenSpec change `agents-option-restore-fresh`, decision 6).
    pub fn record_conversation(&mut self, host: &Host, id: &str, values: Vec<KeptOption>) {
        if self.remembered.record_conversation(host, id, values) {
            self.changed();
        }
    }

    /// The values a continue of conversation `id` on `host` into a new
    /// session brings: the ones it last had in this Brindle, else none.
    /// None without the global (a test's app that set none).
    pub fn brought(host: &Host, id: &str, cx: &gpui::App) -> Vec<KeptOption> {
        cx.try_global::<Self>().map(|store| store.remembered.for_conversation(host, id).to_vec()).unwrap_or_default()
    }

    /// Forget Remembered Options: true when `profile` had values.
    pub fn forget(&mut self, profile: &str) -> bool {
        let forgot = self.remembered.forget(profile);
        if forgot {
            self.changed();
        }
        forgot
    }

    /// Profiles renamed in the settings dialog, `(old, new)`.
    pub fn rename(&mut self, renames: &[(String, String)]) {
        for (old, new) in renames {
            if self.remembered.rename(old, new) {
                self.changed();
            }
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.touched = true;
    }

    /// The file's text when a change waits to be written (the tick),
    /// taking it.
    pub fn pending_write(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.text()
    }

    /// The file's text when anything changed this run (quit).
    pub fn final_write(&mut self) -> Option<String> {
        self.dirty = false;
        if !self.touched {
            return None;
        }
        self.text()
    }

    fn text(&self) -> Option<String> {
        (self.owner && !self.newer).then(|| self.remembered.to_text())
    }
}

/// What the state file needs ([`SessionStore::pending_write`]).
#[derive(Debug, PartialEq)]
pub enum PendingWrite {
    /// Nothing to write: this process doesn't own the file, nothing was
    /// recorded yet, or the state's text is what the file last received.
    Nothing,
    /// Replace the file with this text.
    Write(String),
    /// The state can't be serialized. The file stays as it was; report this.
    Unserializable(toml::ser::Error),
    /// The same failure as the last call, already reported.
    StillUnserializable,
}

/// Decides what the file needs from the state's serialization. A failure
/// leaves `last_written` alone and is returned as `Unserializable` once per
/// run of equal failures; a success clears it.
fn next_write(
    last_written: &mut Option<String>,
    reported: &mut Option<toml::ser::Error>,
    text: Result<String, toml::ser::Error>,
) -> PendingWrite {
    match text {
        Ok(text) => {
            *reported = None;
            if last_written.as_ref() == Some(&text) {
                return PendingWrite::Nothing;
            }
            *last_written = Some(text.clone());
            PendingWrite::Write(text)
        }
        Err(error) => {
            if reported.as_ref() == Some(&error) {
                return PendingWrite::StillUnserializable;
            }
            *reported = Some(error.clone());
            PendingWrite::Unserializable(error)
        }
    }
}

impl gpui::Global for SessionStore {}

impl SessionStore {
    /// A store holding `lock`, taken at launch; without it, this process
    /// neither restores nor records.
    pub fn new(lock: Option<Lock>) -> Self {
        Self { lock, ..Self::default() }
    }

    /// Whether this process records and restores the session: it took the
    /// state directory's lock at launch (the instance).
    pub fn is_owner(&self) -> bool {
        self.lock.is_some()
    }

    pub fn record(&mut self, window: u64, order: u64, state: WindowState) {
        self.touched = true;
        match self.entries.iter_mut().find(|e| e.window == window) {
            Some(entry) => entry.state = state,
            None => self.entries.push(Entry { window, order, state }),
        }
    }

    /// Drops a window, e.g. because its last tab closed.
    pub fn forget(&mut self, window: u64) {
        self.entries.retain(|e| e.window != window);
        // Even if the window was never recorded (its tabs closed within the
        // first second), the file it was restored from is now out of date.
        self.touched = true;
    }

    /// Drops windows that closed, unless none are left: then the app is
    /// quitting with them, and they are kept.
    pub fn prune(&mut self, live: &[u64]) {
        if live.is_empty() {
            return;
        }
        let before = self.entries.len();
        self.entries.retain(|e| live.contains(&e.window));
        self.touched |= self.entries.len() != before;
    }

    pub fn state(&self) -> State {
        let mut entries: Vec<&Entry> = self.entries.iter().filter(|e| !e.state.tabs.is_empty()).collect();
        entries.sort_by_key(|e| e.order);
        State::new(entries.into_iter().map(|e| e.state.clone()).collect())
    }

    /// What to do with the state file now: write the text if it changed
    /// since the last write, or report that the state can't be serialized.
    pub fn pending_write(&mut self) -> PendingWrite {
        if !self.touched || self.lock.is_none() {
            return PendingWrite::Nothing;
        }
        let text = self.state().to_text();
        next_write(&mut self.last_written, &mut self.unserializable, text)
    }

    /// What the state file needs when the app quits: as
    /// [`pending_write`](Self::pending_write), but the text is written even
    /// when it was handed out before. That write may still be in flight on
    /// a thread the exit ends, so it doesn't count as written.
    pub fn final_write(&mut self) -> PendingWrite {
        self.last_written = None;
        self.pending_write()
    }
}

#[cfg(test)]
mod recent_store_tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("brindle-recent-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_store_writes_changes_once_and_the_final_state_when_anything_changed() {
        let (mut store, notice) = RecentStore::load(None, true);
        assert_eq!(notice, None);
        assert_eq!(store.pending_write(), None);
        assert_eq!(store.final_write(), None, "nothing changed, nothing to write");
        store.record(&Host::Local, "/a", PathStyle::Posix);
        let text = store.pending_write().expect("a change");
        assert!(text.contains("/a"));
        assert_eq!(store.pending_write(), None, "taken");
        store.record(&Host::Local, "/a", PathStyle::Posix);
        assert_eq!(store.pending_write(), None, "no change");
        assert_eq!(store.final_write(), Some(text), "the quit writes what the tick took");
        store.forget(&Host::Local, "/a", PathStyle::Posix);
        assert!(store.pending_write().is_some());
    }

    #[test]
    fn only_the_owner_writes_and_a_newer_file_is_left_alone() {
        let (mut other, _) = RecentStore::load(None, false);
        other.record(&Host::Local, "/a", PathStyle::Posix);
        assert_eq!((other.pending_write(), other.final_write()), (None, None));

        let dir = tmp("newer");
        std::fs::write(dir.join(recent_dirs::FILE_NAME), "version = 99\n").unwrap();
        let (mut newer, notice) = RecentStore::load(Some(&dir), true);
        assert!(notice.unwrap().contains("newer than this Brindle"));
        newer.record(&Host::Local, "/a", PathStyle::Posix);
        assert_eq!((newer.pending_write(), newer.final_write()), (None, None));
        assert_eq!(std::fs::read_to_string(dir.join(recent_dirs::FILE_NAME)).unwrap(), "version = 99\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_list_is_read_back_and_a_bad_file_is_ignored_with_a_notice() {
        let dir = tmp("read");
        let (mut first, _) = RecentStore::load(Some(&dir), true);
        first.record(&Host::Local, "/srv/app", PathStyle::Posix);
        let file = StateFile::new(dir.clone(), recent_dirs::FILE_NAME);
        file.write(&first.pending_write().unwrap(), file.ticket()).unwrap();
        let (again, notice) = RecentStore::load(Some(&dir), true);
        assert_eq!((again.for_host(&Host::Local), notice), (&["/srv/app".to_string()][..], None));
        std::fs::write(dir.join(recent_dirs::FILE_NAME), "garbage = [").unwrap();
        let (bad, notice) = RecentStore::load(Some(&dir), true);
        assert!(bad.for_host(&Host::Local).is_empty());
        assert!(notice.unwrap().starts_with("ignoring recent directories"));
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod agent_options_store_tests {
    use super::*;
    use crate::config::OptionSetting;

    fn opus() -> RememberedValue {
        RememberedValue { key: "model".into(), value: OptionSetting::Text("opus".into()) }
    }

    /// `agents-option-memory` 3.1: changes are written once, the final
    /// state when anything changed, and only by the owner.
    #[test]
    fn a_store_writes_changes_once_and_only_as_the_owner() {
        let (mut store, notice) = AgentOptionsStore::load(None, true);
        assert_eq!(notice, None);
        assert_eq!((store.pending_write(), store.final_write()), (None, None), "nothing changed");
        store.remember("Claude", opus());
        let text = store.pending_write().expect("a change");
        assert!(text.contains("options = { model = \"opus\" }"), "{text}");
        assert_eq!(store.pending_write(), None, "taken");
        store.remember("Claude", opus());
        assert_eq!(store.pending_write(), None, "no change");
        assert_eq!(store.final_write(), Some(text), "the quit writes what the tick took");
        store.rename(&[("claude".into(), "Claude Code".into())]);
        assert_eq!(store.for_profile("Claude Code"), [opus()]);
        assert!(store.pending_write().is_some());
        assert!(store.forget("Claude Code"));
        assert!(!store.forget("Claude Code"));
        assert!(store.pending_write().is_some());

        // A debug run beside the instance holds no lock: it never writes.
        let (mut beside, _) = AgentOptionsStore::load(None, false);
        beside.remember("Claude", opus());
        assert_eq!(beside.for_profile("Claude"), [opus()], "the run's own");
        assert_eq!((beside.pending_write(), beside.final_write()), (None, None));
    }

    #[test]
    fn a_file_is_read_back_a_bad_one_replaced_and_a_newer_one_left_alone() {
        let dir = crate::test_support::TempDir::new("agent-options");
        let (mut first, _) = AgentOptionsStore::load(Some(&dir), true);
        first.remember("Claude", opus());
        let file = StateFile::new(dir.to_path_buf(), agent_options::FILE_NAME);
        file.write(&first.pending_write().unwrap(), file.ticket()).unwrap();
        let (again, notice) = AgentOptionsStore::load(Some(&dir), true);
        assert_eq!((again.for_profile("Claude"), notice), (&[opus()][..], None));

        std::fs::write(dir.join(agent_options::FILE_NAME), "garbage = [").unwrap();
        let (mut bad, notice) = AgentOptionsStore::load(Some(&dir), true);
        let notice = notice.unwrap();
        assert!(notice.starts_with("ignoring agent options") && notice.contains(agent_options::FILE_NAME), "{notice}");
        assert!(bad.for_profile("Claude").is_empty());
        bad.remember("Claude", opus());
        assert!(bad.pending_write().unwrap().starts_with("version = 1\n"), "the next write replaces it");

        std::fs::write(dir.join(agent_options::FILE_NAME), "version = 9\n").unwrap();
        let (mut newer, notice) = AgentOptionsStore::load(Some(&dir), true);
        assert!(notice.unwrap().contains("newer than this Brindle"));
        newer.remember("Claude", opus());
        assert_eq!((newer.pending_write(), newer.final_write()), (None, None), "never written over");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory for one test, removed when it ends.
    fn tmp_dir(name: &str) -> crate::test_support::TempDir {
        crate::test_support::TempDir::new(&format!("session-{name}"))
    }

    fn sample() -> State {
        State::new(vec![
            WindowState {
                width: Some(1000.0),
                height: Some(660.0),
                maximized: false,
                active: 1,
                tabs: vec![
                    TabState::Local { profile: "Shell".into(), remote: None, cwd: Some("/tmp".into()), title: Some("server".into()), zones: None, session: None },
                    TabState::Local { profile: "Shell".into(), remote: None, cwd: None, title: None, zones: None, session: None },
                ],
            },
            WindowState { width: None, height: None, maximized: true, active: 0, tabs: vec![TabState::Local { profile: "x".into(), remote: None, cwd: None, title: None, zones: None, session: None }] },
        ])
    }

    #[test]
    fn no_home_and_no_override_is_none() {
        assert_eq!(state_dir(&StateEnv::default()), None);
    }

    #[test]
    fn the_override_wins() {
        let env = StateEnv {
            named: Some("/tmp/s".into()),
            platform: Some("/state".into()),
            home: Some("/home/u".into()),
            ..StateEnv::default()
        };
        assert_eq!(state_dir(&env), Some(PathBuf::from("/tmp/s")));
        let env = StateEnv { named: None, ..env };
        assert_eq!(state_dir(&env), Some(PathBuf::from("/state/brindle")), "the platform's directory next");
        let env = StateEnv { platform: None, ..env };
        assert_eq!(state_dir(&env), Some(PathBuf::from("/home/u/.local/state/brindle")), "then the home's");
    }

    /// Every combination of the three: the override, else `brindle` in the
    /// platform's directory, else in the home's `.local/state`, else none.
    #[test]
    fn the_state_dir_is_the_first_of_the_override_the_platform_and_the_home() {
        let named = || Some(PathBuf::from("/tmp/s"));
        let platform = || Some(PathBuf::from("/state"));
        let home = || Some(PathBuf::from("/home/u"));
        let cases = [
            (named(), platform(), home(), Some("/tmp/s")),
            (named(), platform(), None, Some("/tmp/s")),
            (named(), None, home(), Some("/tmp/s")),
            (named(), None, None, Some("/tmp/s")),
            (None, platform(), home(), Some("/state/brindle")),
            (None, platform(), None, Some("/state/brindle")),
            (None, None, home(), Some("/home/u/.local/state/brindle")),
            (None, None, None, None),
        ];
        for (named, platform, home, expected) in cases {
            let env = StateEnv { named, platform, home, ..StateEnv::default() };
            assert_eq!(state_dir(&env), expected.map(PathBuf::from), "{env:?}");
        }
    }

    /// Windows' environment: `%LOCALAPPDATA%` and no home.
    fn windows_env(elevated: bool) -> StateEnv {
        StateEnv { named: None, platform: Some("/local".into()), home: None, on_windows: true, elevated }
    }

    #[test]
    fn an_elevated_brindle_on_windows_keeps_its_state_apart() {
        let unelevated = windows_env(false);
        assert_eq!(state_dir(&unelevated), Some(PathBuf::from("/local").join("brindle")));
        assert!(!is_elevated_default(&unelevated));
        let elevated = windows_env(true);
        assert_eq!(state_dir(&elevated), Some(PathBuf::from("/local").join("brindle").join("state-elevated")));
        assert!(is_elevated_default(&elevated), "the elevated default is made protected");
        assert!(depends_on_elevation(&elevated) && depends_on_elevation(&unelevated));
        // No `%LOCALAPPDATA%`: no state directory, elevated or not.
        for elevated in [false, true] {
            let env = StateEnv { platform: None, ..windows_env(elevated) };
            assert_eq!(state_dir(&env), None, "{env:?}");
            assert!(!is_elevated_default(&env), "{env:?}");
        }
    }

    #[test]
    fn brindle_state_dir_wins_over_the_elevated_default() {
        for elevated in [false, true] {
            let env = StateEnv { named: Some("/s".into()), ..windows_env(elevated) };
            assert_eq!(state_dir(&env), Some(PathBuf::from("/s")), "{env:?}");
            assert!(!is_elevated_default(&env), "a named directory is used as it is: {env:?}");
            assert!(!depends_on_elevation(&env), "{env:?}");
        }
    }

    #[test]
    fn linux_ignores_the_elevation() {
        for (platform, home, expected) in [
            (Some("/state"), Some("/home/u"), Some(PathBuf::from("/state/brindle"))),
            (None, Some("/home/u"), Some(PathBuf::from("/home/u/.local/state/brindle"))),
            (None, None, None),
        ] {
            let env = |elevated| StateEnv {
                named: None,
                platform: platform.map(PathBuf::from),
                home: home.map(PathBuf::from),
                on_windows: false,
                elevated,
            };
            assert_eq!(state_dir(&env(true)), expected, "{:?}", env(true));
            assert_eq!(state_dir(&env(true)), state_dir(&env(false)));
            assert!(!is_elevated_default(&env(true)) && !depends_on_elevation(&env(true)));
        }
    }

    #[test]
    fn the_notices_say_why_the_session_isnt_saved() {
        assert_eq!(
            unknown_elevation_notice("reading this process's token: denied"),
            "Brindle can't save its session: can't tell whether it runs elevated (reading this process's token: denied)"
        );
        assert_eq!(
            elevated_dir_notice(r"can't make C:\l\brindle\state-elevated: denied"),
            r"Brindle can't save its session in its elevated state directory: can't make C:\l\brindle\state-elevated: denied"
        );
    }

    #[test]
    fn round_trip() {
        let text = sample().to_text().expect("serializes");
        assert!(text.contains("version = 1"), "{text}");
        assert!(text.contains("kind = \"local\""), "{text}");
        assert!(text.contains("title = \"server\""), "{text}");
        assert_eq!(text.matches("title = ").count(), 1, "{text}");
        assert_eq!(State::parse(&text).unwrap(), sample());
    }

    #[test]
    fn rejects_bad_files() {
        assert!(State::parse("version = 2\n[[windows]]\n").unwrap_err().contains("version 2"));
        assert!(State::parse("this is not toml [").unwrap_err().contains("not a valid"));
        assert!(State::parse("[[windows]]\nactive = 0\n").unwrap_err().contains("no format version"));
        // A local entry missing its profile is malformed.
        assert!(State::parse("version = 1\n[[windows]]\n[[windows.tabs]]\nkind = \"local\"\n").is_err());
        assert!(State::parse("version = 1\n").unwrap().windows.is_empty());
        // Windows without tabs are dropped, then nothing is left.
        assert!(State::parse("version = 1\n[[windows]]\nactive = 0\n").unwrap().windows.is_empty());
    }

    #[test]
    fn active_is_clamped_and_unknown_fields_ignored() {
        let text = "version = 1\nfuture = true\n[[windows]]\nactive = 7\n[[windows.tabs]]\nkind = \"local\"\nprofile = \"a\"\n";
        let state = State::parse(text).unwrap();
        assert_eq!(state.windows[0].active, 0);
        assert_eq!(state.windows[0].tabs, vec![TabState::Local { profile: "a".into(), remote: None, cwd: None, title: None, zones: None, session: None }]);
    }

    #[test]
    fn atomic_write_and_load() {
        let dir = tmp_dir("write");
        let file = StateFile::new(dir.to_path_buf(), FILE_NAME);
        assert_eq!(file.path(), state_path(&dir));
        assert_eq!(load(&dir), Ok(None));
        file.write(&sample().to_text().expect("serializes"), file.ticket()).unwrap();
        assert_eq!(load(&dir), Ok(Some(sample())));
        assert!(!dir.join("session.toml.tmp").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(state_path(&dir)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // An older write that lands late doesn't replace a newer one.
        let old = file.ticket();
        let new = file.ticket();
        file.write("version = 1\n", new).unwrap();
        file.write(&sample().to_text().expect("serializes"), old).unwrap();
        assert_eq!(std::fs::read_to_string(state_path(&dir)).unwrap(), "version = 1\n");
        // A state with no windows is a normal launch, not an error.
        file.write("version = 1\nwindows = []\n", file.ticket()).unwrap();
        assert_eq!(load(&dir), Ok(None));
        std::fs::write(state_path(&dir), "garbage").unwrap();
        assert!(load(&dir).unwrap_err().contains("ignoring session state"));
    }

    /// Tickets order the writes of one directory only: a newer write to
    /// another directory doesn't make this one's older ticket stale.
    #[test]
    fn a_newer_write_elsewhere_does_not_skip_this_directorys_write() {
        let (a, b) = (tmp_dir("ordered-a"), tmp_dir("ordered-b"));
        let (file_a, file_b) = (StateFile::new(a.to_path_buf(), FILE_NAME), StateFile::new(b.to_path_buf(), FILE_NAME));
        let first = file_a.ticket();
        // `b`'s landed ticket is a higher number than `first`.
        file_b.ticket();
        file_b.write("version = 1\n", file_b.ticket()).unwrap();
        file_a.write(&sample().to_text().expect("serializes"), first).unwrap();
        assert_eq!(load(&a), Ok(Some(sample())));
    }

    #[test]
    fn lock_is_exclusive() {
        let dir = tmp_dir("lock");
        let first = Lock::acquire(&dir).unwrap();
        assert!(Lock::acquire(&dir).is_err());
        drop(first);
        // A child forked by another test in this binary briefly shares the lock's
        // open file description (until its own exec), so the retake can fail for
        // a few milliseconds after the drop. Retry for a bounded time.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let retaken = loop {
            match Lock::acquire(&dir) {
                Ok(lock) => break Ok(lock),
                Err(e) if std::time::Instant::now() >= deadline => break Err(e),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        };
        assert!(retaken.is_ok(), "lock not retaken within 5 s: {:?}", retaken.err());
        drop(retaken);
    }

    fn config() -> Config {
        Config::parse(
            r#"
            default_profile = "Shell"
            [[profiles]]
            name = "Shell"
            [[profiles]]
            name = "Pinned"
            cwd = "/"
            "#,
        )
        .unwrap().config
    }

    /// A probe that answers yes for `dirs` alone: the directories that exist.
    fn only<'a>(dirs: &'a [&'a str]) -> impl Fn(&Path) -> bool + 'a {
        move |dir| dirs.iter().any(|d| Path::new(d) == dir)
    }

    /// No directory exists: every lookup falls back.
    fn none_exist(_: &Path) -> bool {
        false
    }

    fn local_tab(profile: &str, cwd: Option<&str>) -> TabState {
        TabState::Local { profile: profile.into(), remote: None, cwd: cwd.map(PathBuf::from), title: None, zones: None, session: None }
    }

    #[test]
    fn resolve_fallbacks() {
        let config = config();
        let home = Path::new("/home/nobody");
        let work = "/srv/work";
        let existing = [work, "/"];
        let is_dir = only(&existing);
        let resolve = |tab: &TabState| resolve_tab(tab, &config, home, PathStyle::Posix, &is_dir);
        let restored = |profile, cwd: &str, title: Option<&str>| {
            Some(RestoredTab::Local {
                profile,
                host: Ok(Host::Local),
                cwd: cwd.into(),
                title: title.map(Into::into),
                zones: None,
                session: None,
                missing_profile: None,
            })
        };
        // Recorded directory kept.
        assert_eq!(resolve(&local_tab("Shell", Some(work))), restored(0, work, None));
        // Deleted directory: home, or the profile's own directory.
        let gone = "/srv/gone";
        assert_eq!(resolve(&local_tab("Shell", Some(gone))), restored(0, "/home/nobody", None));
        assert_eq!(resolve(&local_tab("shell", None)), restored(0, "/home/nobody", None));
        assert_eq!(resolve(&local_tab("Pinned", Some(gone))), restored(1, "/", None));
        // The profile's own directory gone too: home.
        assert_eq!(resolve_tab(&local_tab("Pinned", Some(gone)), &config, home, PathStyle::Posix, &none_exist), restored(1, "/home/nobody", None));
        // Recorded manual title is preserved for local tabs (and trimmed/ignored if empty).
        assert_eq!(
            resolve(&TabState::Local { profile: "Shell".into(), remote: None, cwd: Some(work.into()), title: Some("server".into()), zones: None, session: None }),
            restored(0, work, Some("server"))
        );
        assert_eq!(
            resolve(&TabState::Local { profile: "Shell".into(), remote: None, cwd: Some(work.into()), title: Some("  ".into()), zones: None, session: None }),
            restored(0, work, None)
        );
        assert_eq!(resolve(&TabState::Skipped), None);
    }

    #[test]
    fn a_missing_profile_is_named_on_the_restored_tab() {
        let config = config();
        let home = Path::new("/home/nobody");
        let Some(RestoredTab::Local { profile, cwd, missing_profile, .. }) =
            resolve_tab(&local_tab("Gone", Some("/srv/work")), &config, home, PathStyle::Posix, &only(&["/srv/work"]))
        else {
            panic!("not local")
        };
        // The default profile takes its place, in the recorded directory.
        assert_eq!((profile, cwd, missing_profile), (0, PathBuf::from("/srv/work"), Some("Gone".to_string())));
        // A profile found under another case isn't missing.
        let Some(RestoredTab::Local { profile, missing_profile, .. }) = resolve_tab(&local_tab("pinned", None), &config, home, PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        assert_eq!((profile, missing_profile), (1, None));
    }

    #[test]
    fn old_tmux_entries_are_skipped() {
        let local = |profile: &str| TabState::Local { profile: profile.into(), remote: None, cwd: None, title: None, zones: None, session: None };
        // A tmux entry between two local tabs: the two local tabs restore,
        // in order, and the active tab follows its entry.
        let text = "version = 1\n[[windows]]\nactive = 2\n\
                    [[windows.tabs]]\nkind = \"local\"\nprofile = \"a\"\n\
                    [[windows.tabs]]\nkind = \"tmux\"\nprofile = \"tmux\"\nsession = \"work\"\n\
                    [[windows.tabs]]\nkind = \"local\"\nprofile = \"b\"\n";
        let state = State::parse(text).unwrap();
        assert_eq!(state.windows.len(), 1);
        assert_eq!(state.windows[0].tabs, vec![local("a"), local("b")]);
        assert_eq!(state.windows[0].active, 1);
        // The active entry was the tmux one: the tab before it is active.
        let state = State::parse(&text.replace("active = 2", "active = 1")).unwrap();
        assert_eq!(state.windows[0].active, 0);
        // Saving it again writes no tmux entry.
        let saved = state.to_text().expect("serializes");
        assert!(!saved.contains("tmux"), "{saved}");

        // Only tmux entries: nothing to restore, as with no state file.
        let only = "version = 1\n[[windows]]\n[[windows.tabs]]\nkind = \"tmux\"\nprofile = \"tmux\"\nsession = \"main\"\n\
                    [[windows]]\n[[windows.tabs]]\nkind = \"tmux\"\nprofile = \"work\"\nsession = \"work\"\n";
        assert!(State::parse(only).unwrap().windows.is_empty());
        let dir = tmp_dir("only-tmux");
        let file = StateFile::new(dir.to_path_buf(), FILE_NAME);
        file.write(only, file.ticket()).unwrap();
        assert_eq!(load(&dir), Ok(None));
    }

    #[test]
    fn a_tabs_server_session_round_trips_and_old_files_still_load() {
        let session = ServerSession { id: 3, key: "9f2c".into() };
        let tab = TabState::Local {
            profile: "Shell".into(),
            remote: None,
            cwd: Some("/tmp".into()),
            title: None,
            zones: None,
            session: Some(session.clone()),
        };
        let state = State::new(vec![WindowState { width: None, height: None, maximized: false, active: 0, tabs: vec![tab] }]);
        let text = state.to_text().expect("serializes");
        assert!(text.contains("key = \"9f2c\""), "{text}");
        assert!(text.contains("version = 1"), "{text}");
        assert_eq!(State::parse(&text).unwrap(), state);
        // Written before sessions were recorded: no session, same version.
        let old = "version = 1\n[[windows]]\n[[windows.tabs]]\nkind = \"local\"\nprofile = \"Shell\"\n";
        let TabState::Local { session: none, .. } = &State::parse(old).unwrap().windows[0].tabs[0] else {
            panic!("not a local tab")
        };
        assert_eq!(none, &None);

        // Restoring keeps it for a local profile, and (7.1) for a remote
        // one, on the endpoint it was recorded on.
        let config = Config::parse(
            "[remotes.h]\ntype = \"ssh\"\nhost = \"h\"\n[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"R\"\nremote = \"h\"\n",
        )
        .unwrap().config;
        let home = Path::new("/home/u");
        let Some(RestoredTab::Local { session: kept, host, .. }) =
            resolve_tab(&state.windows[0].tabs[0], &config, home, PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        assert_eq!((kept, host), (Some(session.clone()), Ok(Host::Local)));
        let on_h = Host::of(&config, &config.profiles[1]).unwrap();
        let remote = TabState::Local {
            profile: "R".into(),
            remote: Some(ran_on("h")),
            cwd: None,
            title: None,
            zones: None,
            session: Some(session.clone()),
        };
        let Some(RestoredTab::Local { session: kept, host, .. }) = resolve_tab(&remote, &config, home, PathStyle::Posix, &none_exist) else {
            panic!("not local")
        };
        assert_eq!((kept, host), (Some(session), Ok(on_h)));
    }

    fn ssh(host: &str) -> crate::config::RemoteTarget {
        crate::config::RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() }
    }

    /// A recorded remote: the name of the remote a zone ran on.
    fn ran_on(name: &str) -> RecordedRemote {
        RecordedRemote::Named(RemoteName::new(name).unwrap())
    }

    /// The remote `name`, as the config of `remotes` gives it.
    fn named(name: &str) -> RemoteName {
        RemoteName::new(name).unwrap()
    }

    /// `[remotes.<name>]` tables for SSH hosts named like themselves.
    fn remotes(names: &[&str]) -> String {
        names.iter().map(|name| format!("[remotes.{name}]\ntype = \"ssh\"\nhost = \"{name}\"\n")).collect()
    }

    /// 7.1: a remote zone that recorded a session is attached on the host
    /// it recorded, whatever the profile targets now (another host, this
    /// machine, or a profile that is gone), with its zones and directories,
    /// and its unrecorded zones start there too. Without a record, the tab
    /// follows its profile.
    #[test]
    fn a_recorded_remote_session_is_restored_on_its_recorded_host() {
        let home = Path::new("/local/home");
        let s = |id: u32| Some(ServerSession { id, key: format!("k{id}") });
        let leaf = |cwd: &str, session, active| ZoneNodeState { session, ..ZoneNodeState::leaf(Some(cwd.into()), active) };
        let split = ZoneNodeState::split(SplitAxis::Vertical, leaf("/srv/a", s(3), true), leaf("/srv/b", None, false));
        let tab = |profile: &str, zones: Option<ZoneNodeState>, session| TabState::Local {
            profile: profile.into(),
            remote: Some(ran_on("old-host")),
            cwd: Some("/srv/a".into()),
            title: None,
            zones,
            session,
        };
        // `old-host` is still defined; the profile now names `new-host`.
        let moved = Config::parse(&format!(
            "default_profile = \"Local\"\n{}[[profiles]]\nname = \"Local\"\n\
             [[profiles]]\nname = \"Remote\"\ncwd = \"/home/new\"\nremote = \"new-host\"\n",
            remotes(&["old-host", "new-host"])
        ))
        .unwrap().config;
        let old = Host::named("old-host", ssh("old-host"));

        // A single zone: the profile now points to new-host.
        let Some(RestoredTab::Local { profile, host, cwd, session, .. }) =
            resolve_tab(&tab("Remote", None, s(7)), &moved, home, PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        assert_eq!((profile, host, cwd, session), (1, Ok(old.clone()), PathBuf::from("/srv/a"), s(7)));

        // A split, under a profile that is gone (the default is local).
        let Some(RestoredTab::Local { profile, host, zones, .. }) =
            resolve_tab(&tab("Gone", Some(split.clone()), None), &moved, home, PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        assert_eq!((profile, host), (0, Ok(old)));
        let (_, leaves, _) = zones.expect("the split is kept").into_tree();
        let leaves: Vec<_> = leaves.into_iter().map(|(_, zone)| (zone.cwd, zone.session, zone.profile)).collect();
        assert_eq!(leaves, [(PathBuf::from("/srv/a"), s(3), 0), (PathBuf::from("/srv/b"), None, 0)]);

        // No record: the profile's endpoint, its directory, no zones.
        let unrecorded = ZoneNodeState::split(SplitAxis::Vertical, leaf("/srv/a", None, true), leaf("/srv/b", None, false));
        let Some(RestoredTab::Local { host, cwd, zones, session, .. }) =
            resolve_tab(&tab("Remote", Some(unrecorded), None), &moved, home, PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        assert_eq!((host, cwd, zones, session), (Ok(Host::named("new-host", ssh("new-host"))), PathBuf::from("/home/new"), None, None));
    }

    /// The profiles of a mixed tab's test config: a local shell, an agent
    /// and a shell on `box`.
    fn mixed_config() -> Config {
        Config::parse(
            "default_profile = \"Shell\"\n[remotes.box]\ntype = \"ssh\"\nhost = \"box\"\n\
             [[profiles]]\nname = \"Shell\"\n\
             [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n\
             [[profiles]]\nname = \"Box\"\nremote = \"box\"\n",
        )
        .unwrap()
        .config
    }

    /// `zones-mixed-tabs` 4.1: a mixed tab records each zone's profile and
    /// remote endpoint, the tab's own fields holding the active zone's
    /// (what an earlier Brindle restores every zone with); the record
    /// round-trips at `VERSION` 1, and each zone resolves to its own
    /// profile and host.
    #[test]
    fn a_mixed_tab_records_and_restores_each_zones_profile_and_host() {
        let (z1, z2) = (ZoneId(1), ZoneId(2));
        let mut tree = ZoneTree::new(z1);
        tree.split(z1, SplitAxis::Horizontal, z2);
        let s = |id: u32| Some(ServerSession { id, key: format!("k{id}") });
        let leaves: HashMap<ZoneId, ZoneRecord> = [
            (z1, ZoneRecord { cwd: Some("/srv/a".into()), session: s(1), profile: "Shell".into(), remote: None }),
            (z2, ZoneRecord { cwd: Some("/home/me".into()), session: s(2), profile: "Box".into(), remote: Some(named("box")) }),
        ]
        .into();
        let recorded = record_zones(&tree, z2, &leaves).unwrap();
        assert_eq!((recorded.profile.as_str(), recorded.remote.clone()), ("Box", Some(named("box"))), "the active zone's");
        let zones = recorded.zones.clone().expect("a split");
        let first = zones.first.as_deref().unwrap();
        let second = zones.second.as_deref().unwrap();
        assert_eq!((first.profile.as_deref(), &first.remote), (Some("Shell"), &None));
        assert_eq!((second.profile.as_deref(), &second.remote), (Some("Box"), &Some(ran_on("box"))));

        let tab = TabState::Local {
            profile: recorded.profile.clone(),
            remote: recorded.remote.clone().map(RecordedRemote::Named),
            cwd: recorded.cwd.clone(),
            title: None,
            zones: recorded.zones.clone(),
            session: None,
        };
        let state = State::new(vec![WindowState { width: None, height: None, maximized: false, active: 0, tabs: vec![tab] }]);
        let text = state.to_text().unwrap();
        assert!(text.contains("version = 1"), "{text}");
        assert_eq!(State::parse(&text).unwrap(), state);

        let config = mixed_config();
        let Some(RestoredTab::Local { zones, .. }) =
            resolve_tab(&state.windows[0].tabs[0], &config, Path::new("/home/me"), PathStyle::Posix, &|_: &Path| true)
        else {
            panic!("not local")
        };
        let (_, leaves, active) = zones.expect("both zones kept").into_tree();
        let resolved: Vec<_> = leaves.into_iter().map(|(id, zone)| (id, zone.profile, zone.host, zone.session)).collect();
        assert_eq!(resolved, [(z1, 0, Ok(Host::Local), s(1)), (z2, 2, Ok(Host::named("box", ssh("box"))), s(2))]);
        assert_eq!(active, z2);
    }

    /// An earlier Brindle's leaves name no profile: each takes the tab's
    /// profile and, as before, the endpoint the tab recorded its sessions
    /// on.
    #[test]
    fn an_earlier_files_leaves_take_the_tabs_profile_and_host() {
        let s = |id: u32| Some(ServerSession { id, key: format!("k{id}") });
        let leaf = |cwd: &str, session, active| ZoneNodeState { session, ..ZoneNodeState::leaf(Some(cwd.into()), active) };
        let tab = TabState::Local {
            profile: "Box".into(),
            remote: Some(ran_on("old-box")),
            cwd: Some("/srv/a".into()),
            title: None,
            zones: Some(ZoneNodeState::split(SplitAxis::Vertical, leaf("/srv/a", s(3), true), leaf("/srv/b", None, false))),
            session: None,
        };
        let config = Config::parse(&format!("{}[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n[[profiles]]\nname = \"Box\"\nremote = \"box\"\n", remotes(&["box", "old-box"])))
            .unwrap()
            .config;
        let Some(RestoredTab::Local { zones, .. }) = resolve_tab(&tab, &config, Path::new("/h"), PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        let (_, leaves, _) = zones.expect("the split is kept").into_tree();
        let resolved: Vec<_> = leaves.into_iter().map(|(_, zone)| (zone.profile, zone.host, zone.missing)).collect();
        let old = Host::named("old-box", ssh("old-box"));
        assert_eq!(resolved, [(2, Ok(old.clone()), None), (2, Ok(old), None)]);
    }

    /// A leaf whose `remote` doesn't parse (a newer or broken target) is
    /// read as unread: the rest of the file is kept, the zone restores
    /// where its profile says, and the target isn't written back.
    #[test]
    fn a_leaf_whose_remote_does_not_parse_restores_as_its_profile_says() {
        let leaves: HashMap<ZoneId, ZoneRecord> = [
            (ZoneId(1), ZoneRecord { cwd: Some("/a".into()), session: None, profile: "Shell".into(), remote: None }),
            (ZoneId(2), ZoneRecord { cwd: Some("/b".into()), session: None, profile: "Box".into(), remote: Some(named("box")) }),
        ]
        .into();
        let mut tree = ZoneTree::new(ZoneId(1));
        tree.split(ZoneId(1), SplitAxis::Horizontal, ZoneId(2));
        let recorded = record_zones(&tree, ZoneId(1), &leaves).unwrap();
        let tab = TabState::Local {
            profile: "Shell".into(),
            remote: None,
            cwd: Some("/a".into()),
            title: Some("kept".into()),
            zones: recorded.zones,
            session: None,
        };
        let state = State::new(vec![WindowState { width: None, height: None, maximized: false, active: 0, tabs: vec![tab] }]);
        let text = state.to_text().unwrap();
        assert!(text.contains("remote = \"box\""), "{text}");
        // An earlier build wrote the target table; a newer one may write anything.
        let broken = text.replace("remote = \"box\"", "remote = { type = \"ssh\", host = \"box\" }");
        let parsed = State::parse(&broken).expect("the rest of the file is kept");
        let TabState::Local { title, zones: Some(zones), .. } = &parsed.windows[0].tabs[0] else { panic!("{broken}") };
        assert_eq!(title.as_deref(), Some("kept"));
        assert_eq!(zones.second.as_deref().unwrap().remote, Some(RecordedRemote::Unread));
        assert!(!parsed.to_text().unwrap().contains("host = \"box\""), "an unread target isn't written back");

        let config = mixed_config();
        let Some(RestoredTab::Local { zones, .. }) =
            resolve_tab(&parsed.windows[0].tabs[0], &config, Path::new("/h"), PathStyle::Posix, &none_exist)
        else {
            panic!("not local")
        };
        let (_, leaves, _) = zones.unwrap().into_tree();
        let hosts: Vec<Result<Host, RemoteProblem>> = leaves.into_iter().map(|(_, zone)| zone.host).collect();
        assert_eq!(hosts, [Ok(Host::Local), Ok(Host::named("box", ssh("box")))], "the profile's endpoint");
    }

    fn far() -> Host {
        Host::named("far", ssh("far"))
    }

    /// `resolve_zone` (4.2): a zone whose profile is gone runs the default
    /// profile and names the gone one for its dim line, on the endpoint it
    /// recorded a session on; without a session it goes where its profile
    /// says.
    #[test]
    fn a_zone_resolves_its_own_profile_and_host() {
        let config = Config::parse(&format!(
            "default_profile = \"Shell\"\n{}[[profiles]]\nname = \"Shell\"\n\
             [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n\
             [[profiles]]\nname = \"Box\"\nremote = \"box\"\n",
            remotes(&["box", "far"])
        ))
        .unwrap()
        .config;
        let defaults = TabDefaults {
            profile: "Shell",
            remote: None,
            has_session: false,
            home: Path::new("/h"),
            style: PathStyle::Posix,
            is_dir: &none_exist,
        };
        let session = Some(ServerSession { id: 4, key: "k4".into() });
        let on = |profile: &str, remote: Option<RecordedRemote>, session: Option<ServerSession>| ZoneNodeState {
            profile: Some(profile.into()),
            remote,
            session,
            ..ZoneNodeState::leaf(Some("/srv/x".into()), true)
        };
        let gone = resolve_zone(&on("Gone", Some(ran_on("far")), session.clone()), &defaults, &config);
        assert_eq!((gone.profile, gone.host, gone.missing.as_deref()), (0, Ok(far()), Some("Gone")));
        assert_eq!(gone.cwd, PathBuf::from("/srv/x"), "its directory on its recorded endpoint, unprobed");
        let unrecorded = resolve_zone(&on("Box", Some(ran_on("far")), None), &defaults, &config);
        assert_eq!((unrecorded.profile, unrecorded.host), (2, Ok(Host::named("box", ssh("box")))));
        let agent = resolve_zone(&on("Fake", None, session.clone()), &defaults, &config);
        assert_eq!((agent.profile, agent.host, agent.session, agent.missing), (1, Ok(Host::Local), session.clone(), None));
        // A recorded session on a remote no remote has the name of: refused,
        // however the profile stands, and nothing of the record is kept as a
        // directory.
        let renamed = resolve_zone(&on("Box", Some(ran_on("lab")), session.clone()), &defaults, &config);
        assert_eq!(renamed.host, Err(RemoteProblem::Unknown("lab".into())));
        assert_eq!((renamed.profile, renamed.session), (2, session.clone()));
        // The profile's remote can't be used: a zone with no session record
        // is refused, one with a record on a defined remote still attaches.
        let unusable = Config::parse(&format!(
            "{}[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Gone\"\nremote = \"gone\"\n\
             [[profiles]]\nname = \"Inline\"\nremote = {{ type = \"ssh\", host = \"x\" }}\n",
            remotes(&["far"])
        ))
        .unwrap()
        .config;
        let refused = |profile: &str, remote: Option<RecordedRemote>, session| {
            resolve_zone(&on(profile, remote, session), &defaults, &unusable).host
        };
        assert_eq!(refused("Gone", None, None), Err(RemoteProblem::Unknown("gone".into())));
        assert_eq!(refused("Inline", None, None), Err(RemoteProblem::InlineTable));
        assert_eq!(refused("Gone", Some(ran_on("far")), session.clone()), Ok(far()), "attached on its record");
        assert_eq!(refused("Inline", None, session), Ok(Host::Local), "a local record");
        // A remote renamed within the file: the zone's unread record
        // restores as its profile says.
        assert_eq!(refused("Shell", Some(RecordedRemote::Unread), None), Ok(Host::Local));
    }

    /// 7.1: a zone that only shows a message (its attach failed) isn't
    /// recorded: a split's other side takes its place, and a tab with no
    /// zone left isn't recorded at all.
    #[test]
    fn a_zone_that_only_shows_a_message_isnt_recorded() {
        let (z1, z2, z3) = (ZoneId(1), ZoneId(2), ZoneId(3));
        let mut tree = ZoneTree::new(z1);
        tree.split(z1, SplitAxis::Horizontal, z2);
        tree.split(z2, SplitAxis::Vertical, z3);
        let session = |id: u32| Some(ServerSession { id, key: format!("k{id}") });
        let record = |n: u64, session| {
            let profile = "Shell".to_string();
            (ZoneId(n), ZoneRecord { cwd: Some(PathBuf::from(format!("/d{n}"))), session, profile, remote: None })
        };
        // Zone 2, the active one, failed to attach: it has no entry.
        let leaves: HashMap<ZoneId, ZoneRecord> = [record(1, session(1)), record(3, session(3))].into();
        let recorded = record_zones(&tree, z2, &leaves).unwrap();
        let shell = Some("Shell".to_string());
        let first =
            ZoneNodeState { session: session(1), profile: shell.clone(), ..ZoneNodeState::leaf(Some("/d1".into()), true) };
        let third =
            ZoneNodeState { session: session(3), profile: shell.clone(), ..ZoneNodeState::leaf(Some("/d3".into()), false) };
        assert_eq!(recorded.zones, Some(ZoneNodeState::split(SplitAxis::Horizontal, first, third)));
        assert_eq!((recorded.cwd, recorded.session), (Some("/d1".into()), None));

        // One zone left: recorded as a single-zone tab, with its session.
        let mut two = ZoneTree::new(z1);
        two.split(z1, SplitAxis::Vertical, z2);
        let recorded = record_zones(&two, z1, &leaves).unwrap();
        let single = |cwd: &str, session| RecordedZones {
            profile: "Shell".into(),
            remote: None,
            cwd: Some(cwd.into()),
            zones: None,
            session,
        };
        assert_eq!(recorded, single("/d1", session(1)));

        // Every zone failed: nothing is recorded.
        assert_eq!(record_zones(&ZoneTree::new(z2), z2, &leaves), None);
        assert_eq!(record_zones(&two, z1, &HashMap::new()), None);
        // Nothing left out: the same as `from_tree`.
        let every: HashMap<ZoneId, ZoneRecord> = [record(1, None), record(2, None), record(3, None)].into();
        let all = record_zones(&tree, z3, &every).unwrap();
        assert_eq!(all.zones, ZoneNodeState::from_tree(&tree, z3, &every));
        assert_eq!(all.cwd, Some("/d3".into()));
    }

    /// `agents-session-recovery` 4.4: an agent zone whose agent exited or
    /// was lost with its holder isn't recorded, though its session is still
    /// open on the server (kept for a continue): the rule is the agent's
    /// phase ([`ChatModel::keeps_session`]), as `ZoneContent::unrecorded`
    /// applies it. A tab of that zone alone isn't recorded; beside a
    /// running agent's zone, the running one is the tab.
    #[test]
    fn an_agent_zone_whose_agent_ended_isnt_recorded() {
        use crate::agent::model::ChatModel;
        use crate::agent::shared::AgentShared;
        use crate::agent::transcript::{AgentState, Event};
        let zone = |states: &[AgentState]| {
            let mut shared = AgentShared::new();
            let mut model = ChatModel::new("Fake", None);
            for state in states {
                shared.apply(&[Event::Agent { state: state.clone() }.to_value()]).unwrap();
                let changes = shared.take_changes();
                let taken = model.copy_changes(shared.transcript(), changes);
                model.absorb(taken);
            }
            model
        };
        let ready = AgentState::Ready { name: None, version: None };
        let ended = [
            zone(&[ready.clone(), AgentState::Exited { code: Some(1), stderr: String::new() }]),
            zone(&[ready.clone(), AgentState::Lost { message: "its holder ended".into() }]),
        ];
        let running = zone(&[ready]);
        let session = |id: u32| Some(ServerSession { id, key: format!("k{id}") });
        // What the tab's zones give `record_zones`: an entry for each zone
        // that keeps its session.
        let leaves = |zones: &[(u64, &ChatModel)]| -> HashMap<ZoneId, ZoneRecord> {
            zones
                .iter()
                .filter(|(_, model)| model.keeps_session())
                .map(|(n, _)| {
                    let cwd = Some(PathBuf::from(format!("/d{n}")));
                    (ZoneId(*n), ZoneRecord { cwd, session: session(*n as u32), profile: "Fake".into(), remote: None })
                })
                .collect()
        };
        let (z1, z2) = (ZoneId(1), ZoneId(2));
        for ended in &ended {
            assert_eq!(record_zones(&ZoneTree::new(z1), z1, &leaves(&[(1, ended)])), None, "{:?}", ended.alert("", ""));
            let mut two = ZoneTree::new(z1);
            two.split(z1, SplitAxis::Horizontal, z2);
            let recorded = record_zones(&two, z1, &leaves(&[(1, ended), (2, &running)])).unwrap();
            let expected =
                RecordedZones { profile: "Fake".into(), remote: None, cwd: Some("/d2".into()), zones: None, session: session(2) };
            assert_eq!(recorded, expected);
        }
    }

    /// `remotes-default-directory` 2.3: a restored remote zone with no
    /// recorded directory resolves to the profile's `cwd`, else its
    /// remote's, else `~`; a recorded one stays; and a restored local zone
    /// is as it was.
    #[test]
    fn a_restored_remote_zone_with_no_directory_starts_in_the_remotes_default_or_home() {
        let config = Config::parse(
            "[remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\ncwd = \"/srv/app\"\n\
             [remotes.plain]\ntype = \"ssh\"\nhost = \"plain\"\n\
             [[profiles]]\nname = \"A8 shell\"\nremote = \"A8\"\n\
             [[profiles]]\nname = \"A8 logs\"\nremote = \"A8\"\ncwd = \"/var/log\"\n\
             [[profiles]]\nname = \"plain shell\"\nremote = \"plain\"\n\
             [[profiles]]\nname = \"Local\"\n",
        )
        .unwrap()
        .config;
        let restored = |profile: &str, remote: Option<&str>, cwd: Option<&str>| {
            let tab = TabState::Local {
                profile: profile.into(),
                remote: remote.map(ran_on),
                cwd: cwd.map(PathBuf::from),
                title: None,
                zones: None,
                session: None,
            };
            match resolve_tab(&tab, &config, Path::new("/local/home"), PathStyle::Posix, &none_exist) {
                Some(RestoredTab::Local { cwd, .. }) => cwd,
                other => panic!("{other:?}"),
            }
        };
        // Nothing recorded: the remote's `cwd`, the profile's over it, else `~`.
        assert_eq!(restored("A8 shell", None, None), PathBuf::from("/srv/app"));
        assert_eq!(restored("A8 logs", None, None), PathBuf::from("/var/log"));
        assert_eq!(restored("plain shell", None, None), PathBuf::from("~"));
        // A recorded directory on the same remote is kept, unprobed.
        assert_eq!(restored("A8 shell", Some("A8"), Some("/srv/web")), PathBuf::from("/srv/web"));
        // One recorded on another remote means nothing here.
        assert_eq!(restored("A8 shell", Some("plain"), Some("/secret")), PathBuf::from("/srv/app"));
        // A local zone is as it was: its record if there, else home.
        assert_eq!(restored("Local", None, None), PathBuf::from("/local/home"));
    }

    #[test]
    fn remote_restore_drops_cwd_from_another_endpoint() {
        let config = Config::parse(
            "default_profile = \"Remote\"\n[remotes.new-host]\ntype = \"ssh\"\nhost = \"new-host\"\n\
             [[profiles]]\nname = \"Remote\"\ncwd = \"/home/current\"\nremote = \"new-host\"\n"
        )
        .unwrap().config;
        let tab = TabState::Local {
            profile: "Remote".into(),
            remote: Some(ran_on("old-host")),
            cwd: Some("/secret/on/old-host".into()),
            title: None,
            zones: None,
            session: None,
        };
        assert_eq!(
            resolve_tab(&tab, &config, Path::new("/local/home"), PathStyle::Posix, &none_exist),
            Some(RestoredTab::Local {
                profile: 0,
                host: Ok(Host::named("new-host", ssh("new-host"))),
                cwd: "/home/current".into(),
                title: None,
                zones: None,
                session: None,
                missing_profile: None,
            })
        );
    }

    #[test]
    fn merging_windows_keeps_every_tab_and_the_first_windows_layout() {
        let tab = |p: &str| TabState::Local { profile: p.into(), remote: None, cwd: None, title: None, zones: None, session: None };
        let window = |width, active, tabs| WindowState { width: Some(width), height: None, maximized: false, active, tabs };
        let merged = merge_windows(vec![
            window(10.0, 0, vec![]),
            window(20.0, 1, vec![tab("a"), tab("b")]),
            window(30.0, 0, vec![tab("c")]),
        ]);
        assert_eq!(merged, Some(window(20.0, 1, vec![tab("a"), tab("b"), tab("c")])));
        assert_eq!(merge_windows(vec![window(10.0, 0, vec![])]), None);
        assert_eq!(merge_windows(vec![]), None);
    }

    #[test]
    fn lost_zones_are_dropped() {
        let s = |id: u32| Some(ServerSession { id, key: format!("k{id}") });
        let leaf = |id: u32, active: bool| ZoneNodeState { session: s(id), ..ZoneNodeState::leaf(Some(format!("/d{id}").into()), active) };
        let single = |id: u32| TabState::Local { profile: "p".into(), remote: None, cwd: None, title: None, zones: None, session: s(id) };
        let split = |zones| TabState::Local { profile: "p".into(), remote: None, cwd: None, title: None, zones: Some(zones), session: None };
        let unrecorded = TabState::Local { profile: "p".into(), remote: None, cwd: None, title: None, zones: None, session: None };
        let window = |active, tabs| WindowState { width: None, height: None, maximized: false, active, tabs };
        // Sessions 1, 4 and 6 are gone.
        let alive = |session: &ServerSession| ![1, 4, 6].contains(&session.id);

        let three = ZoneNodeState::split(SplitAxis::Horizontal, leaf(2, false), ZoneNodeState::split(SplitAxis::Vertical, leaf(4, true), leaf(5, false)));
        let pruned = drop_lost_zones(
            window(2, vec![single(1), unrecorded.clone(), split(three), split(ZoneNodeState::split(SplitAxis::Vertical, leaf(6, true), leaf(7, false)))]),
            alive,
        )
        .unwrap();
        assert_eq!(pruned.active, 1, "the active tab follows its entry");
        assert_eq!(pruned.tabs[0], unrecorded);
        // The lost zone's sibling takes its place; the active zone is gone,
        // so the first left becomes active.
        let mut first = leaf(2, false);
        first.active = true;
        assert_eq!(pruned.tabs[1], split(ZoneNodeState::split(SplitAxis::Horizontal, first, leaf(5, false))));
        // One zone left: a single-zone tab with that zone's directory.
        assert_eq!(
            pruned.tabs[2],
            TabState::Local { profile: "p".into(), remote: None, cwd: Some("/d7".into()), title: None, zones: None, session: s(7) }
        );

        // The active tab dropped: the one before it becomes active.
        assert_eq!(drop_lost_zones(window(1, vec![single(2), single(1), single(3)]), alive).unwrap().active, 0);
        // Nothing left.
        assert_eq!(drop_lost_zones(window(0, vec![single(1), split(ZoneNodeState::split(SplitAxis::Vertical, leaf(4, true), leaf(6, false)))]), alive), None);

        // A remote tab's sessions are its endpoint's, which this machine's
        // listing doesn't have: its zones stay, recorded or not.
        let remote = Some(ran_on("A8"));
        let on_a8 = |tab: TabState| match tab {
            TabState::Local { profile, cwd, title, zones, session, .. } => TabState::Local { profile, remote: remote.clone(), cwd, title, zones, session },
            other => other,
        };
        let tabs = vec![on_a8(single(1)), on_a8(split(ZoneNodeState::split(SplitAxis::Vertical, leaf(4, true), leaf(7, false))))];
        assert_eq!(drop_lost_zones(window(1, tabs.clone()), alive), Some(window(1, tabs)));
    }

    #[test]
    fn collapse_drops_skipped_tabs() {
        let local = |p: &str| SnapshotTab::Local { profile: p.into(), remote: None, cwd: None, title: None, zones: None, session: None };
        let tabs = [local("a"), SnapshotTab::Skip, local("b")];
        let (entries, active) = collapse(&tabs, 2);
        assert_eq!(entries.len(), 2);
        assert_eq!(active, 1);
        // An active message tab maps to the first entry.
        assert_eq!(collapse(&tabs, 1).1, 0);
        assert_eq!(collapse(&[], 0), (vec![], 0));
        let titled = SnapshotTab::Local { profile: "a".into(), remote: None, cwd: None, title: Some("server".into()), zones: None, session: None };
        assert_eq!(
            collapse(&[titled], 0).0,
            vec![TabState::Local { profile: "a".into(), remote: None, cwd: None, title: Some("server".into()), zones: None, session: None }]
        );
    }

    fn window(tabs: usize) -> WindowState {
        WindowState {
            width: None,
            height: None,
            maximized: false,
            active: 0,
            tabs: (0..tabs).map(|i| TabState::Local { profile: format!("p{i}"), remote: None, cwd: None, title: None, zones: None, session: None }).collect(),
        }
    }

    #[test]
    fn store_rules() {
        let mut store = SessionStore::default();
        // Nothing recorded and no lock: nothing to write.
        assert_eq!(store.pending_write(), PendingWrite::Nothing);
        let dir = tmp_dir("store");
        store.lock = Some(Lock::acquire(&dir).unwrap());
        assert_eq!(store.pending_write(), PendingWrite::Nothing);
        store.record(20, 2, window(2));
        store.record(10, 1, window(1));
        let state = store.state();
        assert_eq!(state.windows.len(), 2);
        assert_eq!(state.windows[0].tabs.len(), 1, "ordered by creation");
        assert!(matches!(store.pending_write(), PendingWrite::Write(_)));
        assert_eq!(store.pending_write(), PendingWrite::Nothing, "unchanged");
        // A window closed while another remains is forgotten...
        store.prune(&[20]);
        assert_eq!(store.state().windows.len(), 1);
        // ...but the last one is kept when the app quits with it.
        store.prune(&[]);
        assert_eq!(store.state().windows.len(), 1);
        store.forget(20);
        assert!(store.state().windows.is_empty());
        assert!(matches!(store.pending_write(), PendingWrite::Write(_)), "an emptied store is written");
    }

    #[test]
    fn forgetting_an_unrecorded_window_still_writes() {
        let dir = tmp_dir("forget");
        let mut store = SessionStore { lock: Some(Lock::acquire(&dir).unwrap()), ..Default::default() };
        store.forget(1);
        let PendingWrite::Write(text) = store.pending_write() else { panic!("written") };
        assert!(State::parse(&text).unwrap().windows.is_empty(), "nothing to restore: {text}");
    }

    /// The last tab exits: its window is forgotten, and the once-a-second
    /// check takes the emptied state's text before the quit (issue #204).
    /// That write may never land, so the quit writes the text again.
    #[test]
    fn the_quit_writes_a_state_already_handed_out() {
        let dir = tmp_dir("final");
        let mut store = SessionStore { lock: Some(Lock::acquire(&dir).unwrap()), ..Default::default() };
        store.record(1, 1, window(1));
        assert!(matches!(store.pending_write(), PendingWrite::Write(_)));
        store.forget(1);
        let PendingWrite::Write(handed_out) = store.pending_write() else { panic!("the check takes the emptied state") };
        assert_eq!(store.pending_write(), PendingWrite::Nothing, "the check takes it once");
        let PendingWrite::Write(text) = store.final_write() else { panic!("the quit writes it again") };
        assert_eq!(text, handed_out);
        assert!(State::parse(&text).unwrap().windows.is_empty(), "nothing to restore: {text}");
    }

    /// The quit writes nothing for a process that doesn't own the file, or
    /// one that recorded nothing, and nothing a state that can't be
    /// serialized.
    #[test]
    fn the_quit_writes_only_what_this_process_recorded() {
        assert_eq!(SessionStore::default().final_write(), PendingWrite::Nothing, "no lock");
        let mut store = SessionStore { touched: true, ..Default::default() };
        assert_eq!(store.final_write(), PendingWrite::Nothing, "touched, but no lock");
        let dir = tmp_dir("final-untouched");
        let mut store = SessionStore { lock: Some(Lock::acquire(&dir).unwrap()), ..Default::default() };
        assert_eq!(store.final_write(), PendingWrite::Nothing, "nothing recorded");
        let mut w = window(1);
        if let TabState::Local { cwd, .. } = &mut w.tabs[0] {
            *cwd = Some(unserializable_dir());
        }
        store.record(1, 1, w);
        assert!(matches!(store.pending_write(), PendingWrite::Unserializable(_)));
        assert_eq!(store.final_write(), PendingWrite::StillUnserializable, "reported once, never written");
    }

    /// The tick's write of the emptied state is still in flight when the
    /// quit writes it: the quit's ticket is newer, so the tick's write is
    /// skipped if it takes the lock afterwards, and the file keeps the quit's.
    #[test]
    fn a_tick_write_that_lands_after_the_quits_is_dropped() {
        let dir = tmp_dir("final-order");
        let file = StateFile::new(dir.to_path_buf(), FILE_NAME);
        let tick = file.ticket();
        file.write("version = 1\nwindows = []\n", file.ticket()).unwrap();
        file.write(&sample().to_text().expect("serializes"), tick).unwrap();
        assert_eq!(load(&dir), Ok(None), "the quit's empty state stays");
    }

    fn failure(message: &str) -> toml::ser::Error {
        <toml::ser::Error as serde::ser::Error>::custom(message)
    }

    #[test]
    fn an_unserializable_state_is_reported_once_and_never_written() {
        let mut last = Some("kept".to_string());
        let mut reported = None;
        assert_eq!(next_write(&mut last, &mut reported, Err(failure("bad"))), PendingWrite::Unserializable(failure("bad")));
        assert_eq!(last.as_deref(), Some("kept"));
        assert_eq!(next_write(&mut last, &mut reported, Err(failure("bad"))), PendingWrite::StillUnserializable);
        assert_eq!(last.as_deref(), Some("kept"));
    }

    #[test]
    fn a_different_failure_is_reported_again() {
        let (mut last, mut reported) = (None, None);
        next_write(&mut last, &mut reported, Err(failure("a")));
        assert_eq!(next_write(&mut last, &mut reported, Err(failure("b"))), PendingWrite::Unserializable(failure("b")));
    }

    #[test]
    fn the_text_last_written_survives_a_failure() {
        let (mut last, mut reported) = (None, None);
        assert_eq!(next_write(&mut last, &mut reported, Ok("a".into())), PendingWrite::Write("a".into()));
        next_write(&mut last, &mut reported, Err(failure("bad")));
        assert_eq!(next_write(&mut last, &mut reported, Ok("a".into())), PendingWrite::Nothing);
        assert_eq!(next_write(&mut last, &mut reported, Ok("b".into())), PendingWrite::Write("b".into()));
    }

    #[test]
    fn a_failure_after_a_success_is_reported_again() {
        let (mut last, mut reported) = (None, None);
        next_write(&mut last, &mut reported, Err(failure("bad")));
        next_write(&mut last, &mut reported, Ok("a".into()));
        assert_eq!(next_write(&mut last, &mut reported, Err(failure("bad"))), PendingWrite::Unserializable(failure("bad")));
    }

    /// A directory whose name isn't valid UTF-8, which serde refuses to
    /// serialize as a path.
    fn unserializable_dir() -> PathBuf {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt as _;
            PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff"))
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt as _;
            PathBuf::from(std::ffi::OsString::from_wide(&[0xD800]))
        }
    }

    #[test]
    fn a_directory_that_isnt_utf8_leaves_the_file_alone() {
        let dir = tmp_dir("non-utf8");
        let mut store = SessionStore { lock: Some(Lock::acquire(&dir).unwrap()), ..Default::default() };
        let with_cwd = |cwd: PathBuf| {
            let mut w = window(1);
            if let TabState::Local { cwd: slot, .. } = &mut w.tabs[0] {
                *slot = Some(cwd);
            }
            w
        };
        store.record(1, 1, with_cwd(unserializable_dir()));
        assert!(matches!(store.pending_write(), PendingWrite::Unserializable(_)));
        assert_eq!(store.pending_write(), PendingWrite::StillUnserializable);
        store.record(1, 1, with_cwd("/tmp".into()));
        let PendingWrite::Write(text) = store.pending_write() else { panic!("written once it serializes") };
        let state = State::parse(&text).unwrap();
        assert!(matches!(&state.windows[0].tabs[0], TabState::Local { cwd: Some(c), .. } if c == Path::new("/tmp")), "{text}");
    }

    #[test]
    fn zone_tree_round_trip_and_fallbacks() {
        let z1 = ZoneId(1);
        let z2 = ZoneId(2);
        let z3 = ZoneId(3);

        let record = |id, cwd: &str, session| {
            (id, ZoneRecord { cwd: Some(cwd.into()), session, profile: "Shell".into(), remote: None })
        };

        // Single-zone tree produces None so session.toml is unchanged.
        let single = ZoneTree::new(z1);
        assert_eq!(ZoneNodeState::from_tree(&single, z1, &[record(z1, "/srv", None)].into()), None);

        // 2-zone and nested 3-zone trees round-trip through TOML.
        let mut two = ZoneTree::new(z1);
        two.split(z1, SplitAxis::Horizontal, z2);
        let leaves = [record(z1, "/a", Some(ServerSession { id: 1, key: "k1".into() })), record(z2, "/b", None)];
        let two_state = ZoneNodeState::from_tree(&two, z2, &leaves.into()).unwrap();

        let mut three = two.clone();
        three.split(z2, SplitAxis::Vertical, z3);
        let leaves = [
            record(z1, "/a", None),
            record(z2, "/b", Some(ServerSession { id: 7, key: "k7".into() })),
            record(z3, "/c", None),
        ];
        let three_state = ZoneNodeState::from_tree(&three, z3, &leaves.into()).unwrap();

        let state = State::new(vec![WindowState {
            width: Some(800.0),
            height: Some(600.0),
            maximized: false,
            active: 1,
            tabs: vec![
                TabState::Local {
                    profile: "Shell".into(),
                    remote: None,
                    cwd: Some("/b".into()),
                    title: None,
                    zones: Some(two_state.clone()),
                    session: None,
                },
                TabState::Local {
                    profile: "Shell".into(),
                    remote: None,
                    cwd: Some("/c".into()),
                    title: Some("work".into()),
                    zones: Some(three_state.clone()),
                    session: None,
                },
            ],
        }]);
        let text = state.to_text().expect("serializes");
        assert_eq!(State::parse(&text).unwrap(), state);

        // Resolving a zone tree applies directory fallbacks per zone and reconstructs ZoneTree.
        let config = config();
        let home = Path::new("/home/nobody");
        let tmp = PathBuf::from("/srv/work");
        let gone = PathBuf::from("/srv/gone");
        let mixed = ZoneNodeState::split(
            SplitAxis::Horizontal,
            ZoneNodeState::leaf(Some(tmp.clone()), false),
            ZoneNodeState::split(
                SplitAxis::Vertical,
                ZoneNodeState::leaf(Some(gone), false),
                ZoneNodeState::leaf(None, true),
            ),
        );
        let tab = TabState::Local {
            profile: "Shell".into(),
            remote: None,
            cwd: Some(tmp.clone()),
            title: None,
            zones: Some(mixed),
            session: None,
        };
        let Some(RestoredTab::Local { profile, cwd, title, zones, .. }) =
            resolve_tab(&tab, &config, home, PathStyle::Posix, &only(&["/srv/work"]))
        else {
            panic!("expected RestoredTab::Local");
        };
        assert_eq!(profile, 0);
        assert_eq!(cwd, tmp);
        assert_eq!(title, None);
        let (restored_tree, leaves, active_id) = zones.unwrap().into_tree();
        assert_eq!(restored_tree, three);
        assert_eq!(active_id, z3);
        let dirs: Vec<(ZoneId, PathBuf, Option<ServerSession>)> =
            leaves.into_iter().map(|(id, zone)| (id, zone.cwd, zone.session)).collect();
        assert_eq!(
            dirs,
            vec![
                (z1, tmp, None),
                (z2, home.to_path_buf(), None),
                (z3, home.to_path_buf(), None),
            ]
        );
    }

    /// A directory recorded for this machine is restored only when it is
    /// absolute in this machine's path style, as a program's report must
    /// be: on Windows, on a drive letter. Any other is never probed, and
    /// home takes its place, whatever the probe would say of it. A state
    /// file written before reports had that rule may still hold one.
    #[test]
    fn a_recorded_directory_that_is_not_absolute_here_is_neither_probed_nor_restored() {
        use std::cell::RefCell;

        let config = config();
        let probed = RefCell::new(Vec::new());
        // Every directory is there: only the rule keeps one out.
        let all_exist = |dir: &Path| {
            probed.borrow_mut().push(dir.to_path_buf());
            true
        };
        let restore = |tab: &TabState, home: &str, style: PathStyle| {
            match resolve_tab(tab, &config, Path::new(home), style, &all_exist) {
                Some(RestoredTab::Local { cwd, zones, .. }) => (cwd, zones),
                None => panic!("not restored"),
            }
        };
        let was_probed = |dir: &str| probed.borrow().iter().any(|probed| probed == Path::new(dir));

        let home = r"C:\Users\me";
        let (kept, _) = restore(&local_tab("Shell", Some(r"C:\src")), home, PathStyle::Windows);
        assert_eq!(kept, PathBuf::from(r"C:\src"));
        assert!(was_probed(r"C:\src"));
        let refused = [
            r"\\host\share",
            r"\\?\UNC\host\share",
            r"\\?\C:\src",
            r"\\.\pipe\x",
            r"\\host@80\x",
            "//host/share",
            r"\src",
            "src",
            "/home/me",
        ];
        for dir in refused {
            let (cwd, _) = restore(&local_tab("Shell", Some(dir)), home, PathStyle::Windows);
            assert_eq!(cwd, PathBuf::from(home), "{dir}");
            assert!(!was_probed(dir), "{dir} was probed");
        }

        // Each zone of a split follows the same rule.
        let split = ZoneNodeState::split(
            SplitAxis::Horizontal,
            ZoneNodeState::leaf(Some(PathBuf::from(r"\\host\zone")), false),
            ZoneNodeState::leaf(Some(PathBuf::from(r"D:\work")), true),
        );
        let tab = TabState::Local {
            profile: "Shell".into(),
            remote: None,
            cwd: Some(PathBuf::from(r"D:\work")),
            title: None,
            zones: Some(split),
            session: None,
        };
        let (_, zones) = restore(&tab, home, PathStyle::Windows);
        let (_, leaves, _) = zones.expect("a split").into_tree();
        let dirs: Vec<PathBuf> = leaves.into_iter().map(|(_, zone)| zone.cwd).collect();
        assert_eq!(dirs, [PathBuf::from(home), PathBuf::from(r"D:\work")]);
        assert!(!was_probed(r"\\host\zone"));

        // The same rule in the POSIX style: only a path from the root.
        probed.borrow_mut().clear();
        let (kept, _) = restore(&local_tab("Shell", Some("/srv/work")), "/home/me", PathStyle::Posix);
        assert_eq!(kept, PathBuf::from("/srv/work"));
        for dir in ["srv/work", r"C:\src", "~"] {
            let (cwd, _) = restore(&local_tab("Shell", Some(dir)), "/home/me", PathStyle::Posix);
            assert_eq!(cwd, PathBuf::from("/home/me"), "{dir}");
            assert!(!was_probed(dir), "{dir} was probed");
        }
    }

    /// A remote tab's recorded directory is a path on its host: this
    /// machine's path style says nothing of it, and it is never probed.
    #[test]
    fn a_remote_tabs_recorded_directory_is_kept_whatever_this_machines_path_style() {
        let mut config = Config::parse(&format!("{}[[profiles]]\nname = \"Shell\"\nremote = \"A8\"\n", remotes(&["A8"])))
            .unwrap()
            .config;
        config.default_profile = Some("Shell".into());
        let tab = TabState::Local {
            profile: "Shell".into(),
            remote: Some(ran_on("A8")),
            cwd: Some(PathBuf::from("/srv/www")),
            title: None,
            zones: None,
            session: None,
        };
        let never = |dir: &Path| -> bool { panic!("{} was probed", dir.display()) };
        for style in [PathStyle::Posix, PathStyle::Windows] {
            let Some(RestoredTab::Local { cwd, host, .. }) = resolve_tab(&tab, &config, Path::new("/home/me"), style, &never)
            else {
                panic!("not restored");
            };
            assert!(!host.unwrap().is_local());
            assert_eq!(cwd, PathBuf::from("/srv/www"), "{style:?}");
        }
    }
}
