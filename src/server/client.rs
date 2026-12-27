//! Brindle's client for the local terminal server.
//!
//! Local tabs run in sessions of the terminal server, `brindle-remote serve`
//! (the core) and the holders it drives. This module finds the helper
//! ([`super::ServerHelper`], from the inputs `main` reads once into a
//! [`LocalServer`]), resolves the server directory as the helper does
//! ([`server_dir::resolve`], [`server_dir::resolve_windows`]),
//! starts the core when none is listening (it detaches itself and writes
//! one byte once it accepts connections), connects to it and negotiates
//! protocol 1 with this process's random `client_token`.
//!
//! What differs by platform is in one module each, with the same items
//! (`Stream`, `connect`, `address`, `start`, `image_of`, `kill`, and the
//! tests' `Listener`):
//! - **Linux** (`unix.rs`): the core listens on `core.sock` in the server
//!   directory, and is started as `serve --ready-fd 3`.
//! - **Windows** (`windows.rs`, `pipe.rs`): the core listens on a named pipe
//!   named from the directory, and is started from a per-build copy of the
//!   helper as `launch serve --ready-handle N`.
//!
//! Every failure is an error naming its reason and the fix, shown in the
//! tab that needed the server. Nothing is cached, so the next tab tries
//! again.
//!
//! The process keeps one [`Connection`] per endpoint ([`Host`]) for all
//! its tabs ([`shared`]). A tab's [`Session`] gets it, and its session, on
//! a thread of its own. A remote endpoint's connection goes through a
//! relay (`relay.rs`) instead of the local socket or pipe. The endpoints of
//! profiles that connect at launch are kept connected ([`keep_connected`]),
//! and each remote connection tells [`watch_hosts`]' callback how it
//! stands, for `server::hosts::Hosts`.

mod connection;
mod endpoint_env;
/// A stand-in for this machine's core with a usage ledger a test writes.
#[cfg(test)]
pub(crate) mod fake_core;
mod link;
mod pace;
#[cfg(windows)]
mod pipe;
/// The tests' real terminal server, dialled with this client (`RealCore`).
#[cfg(test)]
pub(crate) mod real_core;
mod reads;
mod relay;
mod server_rules;
mod session;
#[cfg(unix)]
#[path = "client/unix.rs"]
mod sys;
#[cfg(windows)]
#[path = "client/windows.rs"]
mod sys;
mod upgrade;
mod upload;

pub use connection::{
    AttachRequest, Attaching, Connection, DirsError, Foreground, ListingHook, Report, SpawnRequest, UsageError,
};
pub use super::SessionSink;
pub use super::Host;
/// What `server::transport`'s tests of the relay's launch against real
/// endpoints start for themselves.
#[cfg(test)]
pub(super) use {
    link::Link,
    relay::{dial_with, start as start_relay},
};
pub use session::Session;

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, OnceLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use parking_lot::Mutex;

use brindle_remote_protocol::client::{self, Hello, ToClient, ToCore, Welcome};
use brindle_remote_protocol::{Frame, server_dir};

use crate::config::{RemoteName, RemoteTarget};
use super::ServerHelper;
use super::agent::ConfigForms;
use super::hosts::LinkState;
use super::transport::{HelperLookup, default_helper};
pub use sys::Stream;

/// How long the starter waits for a new core's ready byte (design.md).
const START_LIMIT: Duration = Duration::from_secs(2);
/// How long a core may take to answer `HELLO`. A core that just started
/// accepts clients only once it has adopted the running holders (at most
/// 5 s), so this is longer than that.
const HELLO_LIMIT: Duration = Duration::from_secs(10);
/// How long connecting keeps retrying after a core said it was ready.
const CONNECT_RETRY: Duration = Duration::from_secs(1);
/// How long connecting waits for a core that is there but takes no client
/// yet (Windows: its one waiting pipe instance is taken until it accepts,
/// which a new core does only once it has adopted its holders). As long as
/// such a core may take to answer `HELLO`.
const BUSY_LIMIT: Duration = HELLO_LIMIT;
/// How long a remote endpoint's core keeps this client's `kill` sessions
/// after a relay link drops, for the reconnect to get them back.
const RELAY_LINGER_SECS: u32 = 300;

/// The client protocols Brindle offers: every one the codec knows, 1 to 4.
/// Protocol 4 adds agent sessions, which restore, the sweep, `--attach`
/// and the sessions palette tell apart from terminals (`agents-profiles`
/// design.md decision 6). With a core that can't go past 3, agent zones
/// say the server is too old (`agent_start`).
const BRINDLE_PROTOCOLS: client::VersionRange = client::PROTOCOLS;
/// How long an exiting Brindle waits, at most, for its connections to write
/// what its closing tabs sent ([`flush`]). Writing to a link that is up
/// takes far less.
pub const QUIT_FLUSH: Duration = Duration::from_millis(500);

#[cfg(not(windows))]
pub const HELPER_MISSING: &str =
    "terminal server helper not found: set BRINDLE_SERVER_HELPER or install brindle-remote beside brindle";
#[cfg(windows)]
pub const HELPER_MISSING: &str =
    "terminal server helper not found: set BRINDLE_SERVER_HELPER or install brindle-remote.exe beside brindle.exe";

/// This process's `client_token`: random, and the same for every
/// connection it makes, so a reconnect gets its sessions back.
pub fn client_token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| {
        let mut random = [0u8; 16];
        if getrandom::fill(&mut random).is_err() {
            // Unique enough within one boot, which is all a token needs.
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            random[..16].copy_from_slice(&nanos.to_le_bytes());
        }
        let hex: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("brindle-{}-{hex}", std::process::id())
    })
}

/// The process's connections, one per endpoint.
static CONNECTIONS: LazyLock<Registry> = LazyLock::new(Registry::default);
/// The remote endpoints the process keeps connected ([`keep_connected`]).
static EAGER: Mutex<Vec<Host>> = Mutex::new(Vec::new());
/// Where remote connections report how they stand ([`watch_hosts`]).
type Watcher = Box<dyn Fn(&Host, u64, LinkState) + Send + Sync>;
static WATCHER: OnceLock<Watcher> = OnceLock::new();

/// The process's connection to `host`'s core, this machine's being
/// `local`'s. A local one is made (starting a core if needed, and offering
/// it an upgrade) when there is none or the last one ended; it blocks, so
/// it runs on a session's start thread ([`Session::start`]), never on the
/// UI thread. A remote one returns at once and connects in the background,
/// with requests waiting for it; it is eager from the start when the
/// process keeps `host` connected, and reports to [`watch_hosts`]'
/// callback.
pub fn shared(host: &Host, local: &LocalServer) -> Result<Arc<Connection>> {
    shared_with(host, local, &default_helper())
}

/// [`shared`], where a remote endpoint's relay deploys the helper `helper`
/// finds (production's is [`default_helper`]: `BRINDLE_REMOTE_AGENT`, else
/// the one beside Brindle). Only a connection made now uses it: one the
/// process already has for `host` is returned as it is.
pub(crate) fn shared_with(host: &Host, local: &LocalServer, helper: &HelperLookup) -> Result<Arc<Connection>> {
    match host {
        Host::Local => CONNECTIONS.get(&Key::Local(local.0.id), || {
            let endpoint = local.endpoint()?;
            let connected = connect(&endpoint, client_token())?;
            let offered = upgrade::offer(&endpoint, client_token(), connected)?;
            if let upgrade::Offered::Kept { why, .. } = &offered {
                log::warn!("keeping the running terminal server on {}: {why}", host.name());
            }
            Connection::start(endpoint, client_token(), offered.connected())
        }),
        Host::Remote { name, target } => remote(host, name, target, helper),
    }
}

/// The process's connection to the remote endpoint `host`, the remote
/// `name` reached through `target`, as [`shared_with`] makes it.
fn remote(host: &Host, name: &RemoteName, target: &RemoteTarget, helper: &HelperLookup) -> Result<Arc<Connection>> {
    CONNECTIONS.get(&Key::remote(name, target), || {
        let dial = relay::dial_with(host.name(), target, helper.clone());
        let eager = EAGER.lock().contains(host);
        let report = WATCHER.get().map(|_| {
            let host = host.clone();
            Arc::new(move |conn: u64, state: LinkState| {
                if let Some(watch) = WATCHER.get() {
                    watch(&host, conn, state);
                }
            }) as Report
        });
        let token = host_token(client_token(), host);
        Connection::relay_with(dial, &token, BRINDLE_PROTOCOLS, relay::Timings::default(), eager, report)
    })
}

/// The process's connection to the remote endpoint `host` if it has one
/// that hasn't ended. It never connects. This machine's connection is its
/// [`LocalServer`]'s, never looked up here: `None`.
pub fn existing(host: &Host) -> Option<Arc<Connection>> {
    match host {
        Host::Local => None,
        Host::Remote { name, target } => CONNECTIONS.existing(&Key::remote(name, target)),
    }
}

/// Waits up to `limit` for every connection of the process to write what
/// was sent on it so far ([`Connection::flush`]); true when all did. Brindle
/// calls it as it exits, once its tabs are gone: quitting detaches their
/// sessions, and a `DETACH` still queued when the process ends is lost (on
/// Windows the exit ends every other thread at once). The core would then
/// see only the connection close, leave the sessions their owner, and the
/// next launch would leave them in the sessions palette for 5 minutes
/// instead of opening them as tabs.
pub fn flush(limit: Duration) -> bool {
    CONNECTIONS.flush(Instant::now() + limit)
}

/// Makes `watch` the callback every remote connection made from now on
/// reports its changes of state to, with its host and its id: once, before
/// any remote connection is made. It is called with a connection's lock
/// held, from its threads, so it must not block.
pub fn watch_hosts(watch: impl Fn(&Host, u64, LinkState) + Send + Sync + 'static) {
    if WATCHER.set(Box::new(watch)).is_err() {
        log::warn!("remote endpoints are already watched");
    }
}

/// Keeps the remote endpoints in `hosts` connected (profiles that connect at
/// launch): each one's connection is eager, never closing for want of use
/// and retrying for as long as the process runs, and one not connected yet
/// is connected to in the background. An endpoint no longer listed loses
/// that, so its connection closes once nothing uses it. Doesn't block.
pub fn keep_connected(hosts: Vec<Host>) {
    let hosts: Vec<Host> = hosts.into_iter().filter(|host| !host.is_local()).collect();
    let (added, removed) = {
        let mut eager = EAGER.lock();
        let change = eager_change(&eager, &hosts);
        *eager = hosts;
        change
    };
    // Not under `EAGER`: `shared` takes it under a registry slot's lock.
    for host in &removed {
        if let Some(connection) = existing(host) {
            connection.set_eager(false);
        }
    }
    if added.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new().name("eager-connect".into()).spawn(move || {
        for host in added {
            // Only remote endpoints are kept connected (filtered above).
            let Host::Remote { name, target } = &host else { continue };
            match remote(&host, name, target, &default_helper()) {
                // One made just now is eager already; one a tab made isn't.
                // Under `EAGER`, so a later call that drops the host wins.
                Ok(connection) => {
                    let eager = EAGER.lock();
                    if eager.contains(&host) {
                        connection.set_eager(true);
                    }
                }
                Err(error) => report_offline(&host, &error),
            }
        }
    });
    if let Err(error) = spawned {
        log::warn!("not connecting at launch: {error}");
    }
}

/// Reports `host` offline to [`watch_hosts`]' callback, `error` being why
/// no connection to it could be made, under a connection id of its own, so
/// it is ordered with the reports of the connections before and after it
/// (`Hosts`). The endpoint's row in the sessions palette then says why. It
/// is logged too, for a process that watches no endpoint.
fn report_offline(host: &Host, error: &anyhow::Error) {
    let why = format!("connecting to {}: {error:#}", host.name());
    log::warn!("{why}");
    if let Some(watch) = WATCHER.get() {
        watch(host, connection::next_connection_id(), LinkState::Offline(why));
    }
}

/// Which of `new` aren't in `old` (to connect), and which of `old` aren't in
/// `new` (to let go), each in its list's order.
fn eager_change(old: &[Host], new: &[Host]) -> (Vec<Host>, Vec<Host>) {
    let added = new.iter().filter(|host| !old.contains(host)).cloned().collect();
    let removed = old.iter().filter(|host| !new.contains(host)).cloned().collect();
    (added, removed)
}

/// Hands `hook` the sessions `host`'s core lists once the process's
/// connection to it is up: at once if it is, else on its first link
/// (design.md decision 10). Until then the connection keeps trying, unless
/// the hook is withdrawn ([`stop_listing`]). For a remote host: a local one
/// (`local`'s) would block here while connecting. Not on the UI thread.
pub fn when_listed(host: &Host, local: &LocalServer, hook: ListingHook) {
    let mut hook = hook;
    // A connection that ended just now is replaced by the next `shared`.
    for _ in 0..3 {
        let connection = match shared(host, local) {
            Ok(connection) => connection,
            Err(error) => {
                report_offline(host, &error);
                return;
            }
        };
        match connection.on_listing(hook) {
            Ok(()) => return,
            Err(back) => hook = back,
        }
    }
    log::warn!("not listing {}'s sessions: its connection keeps ending", host.name());
}

/// Stops waiting for `host`'s first listing ([`when_listed`]): the hooks of
/// the process's connection to it are dropped without a listing, so they no
/// longer keep it trying (design.md decision 4). For the endpoint of a
/// window's last tab that went, when no profile connects to it at launch:
/// the launch then doesn't open its detached sessions as tabs. It never
/// connects, and does nothing for this machine.
pub fn stop_listing(host: &Host) {
    if host.is_local() {
        return;
    }
    if let Some(connection) = existing(host)
        && connection.stop_listing()
    {
        log::info!("not waiting for {}'s sessions any more: no tab is on it", host.name());
    }
}

/// The `client_token` of a connection to `host`, from the process's own
/// token `base` ([`client_token`]). Each remote connection gets one of its
/// own, the same for every reconnect: a core takes a connection's sessions
/// over from any other client with its token, and two connections can be
/// one core (`ssh localhost` beside local tabs, two aliases of one machine,
/// or one remote whose keys changed while its old connection is still held
/// by open tabs), which would otherwise take each other over. So the token
/// follows the registry's key, the name and the keys it was reached with,
/// not the name alone.
fn host_token(base: &str, host: &Host) -> String {
    use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};

    match host {
        Host::Local => base.to_string(),
        Host::Remote { name, target } => {
            let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one((name, target));
            format!("{base}-{hash:016x}")
        }
    }
}

/// A host's connection, behind a lock of its own.
type Slot = Arc<Mutex<Option<Arc<Connection>>>>;

/// Which connection a registry slot holds: a [`LocalServer`]'s, by its id
/// (the process has one, a test one per server of its own), or a remote's,
/// by its name and the keys it was reached with. A remote whose keys changed
/// gets a connection of its own for new tabs, while the tabs open on it keep
/// theirs; the old one ends with its last user.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Local(u64),
    Remote(RemoteName, RemoteTarget),
}

impl Key {
    fn remote(name: &RemoteName, target: &RemoteTarget) -> Self {
        Self::Remote(name.clone(), target.clone())
    }

    /// The remote's name; `None` for this machine's server.
    fn remote_name(&self) -> Option<&str> {
        match self {
            Self::Local(_) => None,
            Self::Remote(name, _) => Some(name.as_str()),
        }
    }
}

/// The config's permission rules for the agent sessions that no client has
/// (OpenSpec change `agents-permission-rules`, decision 8), and the connections
/// that say them ([`ServerRules`](server_rules::ServerRules)): every one that
/// was made and is there still, whatever the config says of its endpoint now.
#[derive(Default)]
struct RuleBook {
    /// `None` until the config was read.
    forms: Option<ConfigForms>,
    connections: Vec<(Key, Weak<Connection>)>,
}

impl RuleBook {
    /// `connection`, to `host`, was made: it gets what the config says, now and
    /// from now on.
    fn join(&mut self, host: &Key, connection: &Arc<Connection>) {
        self.connections.retain(|(_, held)| held.strong_count() > 0);
        self.connections.push((host.clone(), Arc::downgrade(connection)));
        if let Some(forms) = &self.forms {
            connection.set_server_rules(forms.of(host.remote_name()));
        }
    }

    fn set(&mut self, forms: ConfigForms) {
        for (host, connection) in &self.connections {
            if let Some(connection) = connection.upgrade() {
                connection.set_server_rules(forms.of(host.remote_name()));
            }
        }
        self.forms = Some(forms);
    }
}

/// The config says `rules` of the agent sessions that no client has, on every
/// server. It never connects, and doesn't block.
pub fn give_rules(rules: ConfigForms) {
    CONNECTIONS.1.lock().set(rules);
}

/// One connection per [`Key`], each made under a lock of its own, so a
/// local connect that blocks holds up no remote endpoint's. A connection
/// that ends (a relay no terminal used any more, or one that never
/// connected) is forgotten. Beside them, what each is told of permission
/// rules.
#[derive(Default)]
struct Registry(Arc<Mutex<HashMap<Key, Slot>>>, Arc<Mutex<RuleBook>>);

impl Registry {
    /// `host`'s connection, made by `make` when there is none or it ended.
    fn get(&self, host: &Key, make: impl FnOnce() -> Result<Arc<Connection>>) -> Result<Arc<Connection>> {
        let slot = self.0.lock().entry(host.clone()).or_default().clone();
        let mut current = slot.lock();
        if let Some(connection) = current.as_ref().filter(|connection| connection.reuse()) {
            return Ok(connection.clone());
        }
        let connection = make()?;
        self.1.lock().join(host, &connection);
        let (map, host, made) = (Arc::downgrade(&self.0), host.clone(), connection.id());
        connection.on_end(Box::new(move || {
            if let Some(map) = map.upgrade() {
                forget(&map, &host, made);
            }
        }));
        *current = Some(connection.clone());
        Ok(connection)
    }

    /// `host`'s connection, if one is made and hasn't ended.
    fn existing(&self, host: &Key) -> Option<Arc<Connection>> {
        let slot = self.0.lock().get(host).cloned()?;
        let current = slot.lock();
        current.as_ref().filter(|connection| !connection.is_dead()).cloned()
    }

    /// Flushes every connection ([`Connection::flush`]) by one `deadline`.
    /// A slot's lock is held while its connection is made, which blocks
    /// (connecting, starting a core), so it is waited for only until then.
    fn flush(&self, deadline: Instant) -> bool {
        let slots: Vec<Slot> = self.0.lock().values().cloned().collect();
        let mut flushed = true;
        for slot in slots {
            let Some(current) = slot.try_lock_until(deadline) else {
                flushed = false;
                continue;
            };
            let connection = current.clone();
            drop(current);
            if let Some(connection) = connection {
                flushed &= connection.flush(deadline);
            }
        }
        flushed
    }

    #[cfg(test)]
    fn has(&self, host: &Key) -> bool {
        self.0.lock().contains_key(host)
    }
}

/// Takes the connection whose [`Connection::id`] is `ended` out of `host`'s
/// slot, and the slot out of `map`, unless a newer connection has replaced
/// it. Locks the map, then the slot, as [`Registry::get`] does (it never
/// holds both).
fn forget(map: &Mutex<HashMap<Key, Slot>>, host: &Key, ended: u64) {
    let Some(slot) = map.lock().get(host).cloned() else { return };
    {
        let mut current = slot.lock();
        if !current.as_ref().is_some_and(|connection| connection.id() == ended) {
            return;
        }
        *current = None;
    }
    let mut map = map.lock();
    if map.get(host).is_some_and(|kept| Arc::ptr_eq(kept, &slot) && kept.lock().is_none()) {
        map.remove(host);
    }
}

/// The client token of this process's `n`th listing connection
/// ([`running_sessions_at`]): never the process's own token, and never
/// another listing's, since the core closes a connection whose token a newer
/// one says (`take_over`). A launch's listing and a forwarded `--attach`'s
/// can run at once.
fn list_token(client: &str, n: u64) -> String {
    format!("{client}-list-{n}")
}

/// The sessions of `local`'s core, if it is already running
/// ([`running_sessions_at`]): none when no core is listening (it never
/// starts one). It blocks, so its callers run it off the UI thread: the
/// launch's `launch-list` thread and the instance listener's (`process R13`).
pub fn running_sessions(local: &LocalServer, limit: Duration) -> Result<Vec<client::SessionInfo>> {
    running_sessions_at(&local.endpoint()?, limit)
}

/// The sessions of `endpoint`'s core that is already running, attached or
/// not, for a launch to attach: none when no core is listening (it never
/// starts one). It blocks: on Windows up to `limit` for a busy pipe, then up
/// to `HELLO_LIMIT` for the `HELLO`, then about `limit` per read.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "railway R3 exception: frames other than this request's `Sessions` or `Error` are skipped"
)]
pub fn running_sessions_at(endpoint: &Endpoint, limit: Duration) -> Result<Vec<client::SessionInfo>> {
    static LISTINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(stream) = try_connect_within(endpoint, limit)? else {
        return Ok(Vec::new());
    };
    // A token of its own: this connection owns nothing and gets no replays.
    let token = list_token(client_token(), LISTINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let Connected { mut stream, .. } = hello(stream, &token)?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    let req = 1;
    ToCore::List(client::Request { req }).encode()?.write_to(&mut stream)?;
    loop {
        let frame = Frame::read_from(&mut stream).context("listing the terminal server's sessions")?;
        match ToClient::decode(&frame)? {
            ToClient::Sessions(sessions) if sessions.req == req => {
                return Ok(sessions.sessions);
            }
            ToClient::Error(error) if error.req == Some(req) => bail!("listing sessions: {}", error.message),
            _ => {}
        }
    }
}

/// The background indicator's one connection to this machine's core
/// (OpenSpec change `server-tray-indicator`, decision 3): connect-only, so
/// it never starts a core, with a token of its own and `<version> tray` as
/// its client version. It lists, ends sessions and stops the server; it
/// never spawns, attaches or detaches, so it owns nothing and its end ends
/// nothing. It blocks: the tray's poll and its actions run it.
pub struct Lister {
    stream: Stream,
    next: brindle_remote_protocol::RequestId,
    limit: Duration,
}

impl Lister {
    /// Connects to the core serving `dir`, if one is listening (`None`
    /// otherwise), offering every client protocol, and waits about `limit`
    /// per read after that.
    pub fn connect(dir: &std::path::Path, limit: Duration) -> Result<Option<Self>> {
        let stream = match sys::connect(dir, limit) {
            Ok(stream) => stream,
            Err(error) if no_listener(&error) => return Ok(None),
            Err(error) => bail!("terminal server unreachable: can't connect to {}: {error}", sys::address(dir)),
        };
        let token = format!("{}-tray", client_token());
        let version = format!("{} tray", env!("CARGO_PKG_VERSION")); // `brindle 0.3.0 tray`
        let Connected { stream, .. } = hello_as(stream, &token, BRINDLE_PROTOCOLS, version)?;
        stream.set_read_timeout(Some(limit))?;
        stream.set_write_timeout(Some(limit))?;
        Ok(Some(Self { stream, next: 1, limit }))
    }

    /// The core's sessions, attached or not.
    pub fn list(&mut self) -> Result<Vec<client::SessionInfo>> {
        match self.request(|req| ToCore::List(client::Request { req }))? {
            Answer::Sessions(sessions) => Ok(sessions),
            Answer::Ok => bail!("the terminal server answered LIST with OK"),
        }
    }

    /// Ends session `id` (`KILL`): its program is hung up.
    pub fn kill(&mut self, id: brindle_remote_protocol::SessionId) -> Result<()> {
        let target = client::KillTarget::Session(id);
        self.request(|req| ToCore::Kill(client::Kill { req, target }))?;
        Ok(())
    }

    /// Stops the server (`STOP`), as `brindle-remote stop` does: every
    /// session ends.
    pub fn stop(&mut self) -> Result<()> {
        self.request(|req| ToCore::Stop(client::Request { req }))?;
        Ok(())
    }

    /// Sends the request `message` makes with the next id and waits for
    /// its answer, skipping frames meant for anything else.
    fn request(&mut self, message: impl FnOnce(brindle_remote_protocol::RequestId) -> ToCore) -> Result<Answer> {
        let req = self.next;
        self.next += 1;
        message(req).encode()?.write_to(&mut self.stream).context("writing to the terminal server")?;
        let deadline = Instant::now() + self.limit;
        loop {
            let frame = match Frame::read_from_or_eof(&mut self.stream) {
                Ok(Some(frame)) => frame,
                Ok(None) => bail!("the terminal server closed the connection"),
                Err(error) => return Err(anyhow!(error).context("reading from the terminal server")),
            };
            // Only this request's answer counts; anything else is skipped.
            let answer = ToClient::decode(&frame)?;
            if let ToClient::Sessions(sessions) = &answer
                && sessions.req == req
            {
                return Ok(Answer::Sessions(sessions.sessions.clone()));
            }
            if let ToClient::Ok(ok) = &answer
                && ok.req == req
            {
                return Ok(Answer::Ok);
            }
            if let ToClient::Error(error) = &answer
                && error.req == Some(req)
            {
                bail!("{}", error.message);
            }
            if Instant::now() >= deadline {
                bail!("no answer within {} s", self.limit.as_secs());
            }
        }
    }
}

/// What a [`Lister`] request got back.
enum Answer {
    Sessions(Vec<client::SessionInfo>),
    Ok,
}

/// Where the server is and what starts it.
#[derive(Clone, Debug)]
pub struct Endpoint {
    /// The `brindle-remote` binary that starts a core.
    pub helper: PathBuf,
    /// The server directory.
    pub dir: PathBuf,
    /// Where the per-build copies of the helper go, which roles run from.
    #[cfg(windows)]
    copies: PathBuf,
    /// Whether `copies` is an elevated process's own (`server-elevated`),
    /// made for Administrators and SYSTEM only and held while a core is
    /// started from it.
    #[cfg(windows)]
    protect_copies: bool,
    /// Whether a core started here may run in a systemd scope of its own
    /// (`scope::current()` decides). Only the environment's server may:
    /// tests' stand-in cores never become units.
    #[cfg(not(windows))]
    pub(crate) scope: bool,
    /// The variables set on every role this endpoint starts, beside this
    /// process's environment, which the role inherits. Empty for the
    /// environment's own server, whose roles find everything there.
    role_env: Vec<(&'static str, OsString)>,
}

/// This machine's terminal server as the process found it at launch: the
/// helper lookup's inputs ([`ServerHelper`]) and the server directory, read
/// once by [`LocalServer::from_env`], which `main` calls before any window
/// and keeps as a GPUI global ([`LocalServer::get`]). Every start, attach
/// and listing on this machine gets its connection through it ([`shared`]),
/// and the process keeps one connection per `LocalServer`, so a test points
/// its window at a server of its own by giving it another. The helper is
/// looked for each time a connection is made ([`LocalServer::endpoint`]),
/// so one installed after a start failed is found by the next start.
#[derive(Clone)]
pub struct LocalServer(Arc<Local>);

/// What a [`LocalServer`] holds: an [`Endpoint`]'s parts but its helper,
/// which is looked for at each connection.
struct Local {
    /// Its connection's place in the process's registry ([`Key::Local`]).
    id: u64,
    helper: ServerHelper,
    /// The server directory, or why it couldn't be found.
    dir: Result<PathBuf, String>,
    #[cfg(windows)]
    copies: PathBuf,
    #[cfg(windows)]
    protect_copies: bool,
    #[cfg(not(windows))]
    scope: bool,
    role_env: Vec<(&'static str, OsString)>,
}

impl gpui::Global for LocalServer {}

impl LocalServer {
    /// The helper lookup's inputs and the server directory for this
    /// process's environment, as they are now: Brindle reads them once, at
    /// launch.
    pub fn from_env() -> Self {
        let named = std::env::var_os("BRINDLE_SERVER_DIR");
        #[cfg(not(windows))]
        let dir = server_dir::resolve(named, std::env::var_os("XDG_RUNTIME_DIR"), dirs::home_dir())
            .map_err(anyhow::Error::from);
        #[cfg(windows)]
        let (dir, copies, protect_copies) = {
            use brindle_remote_protocol::win;

            let local = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
            match win::is_elevated() {
                Ok(elevated) => {
                    let given = named.as_ref().is_some_and(|dir| !dir.is_empty());
                    let dir = server_dir::resolve_windows(named, Some(local.clone()), elevated);
                    // In a directory that was named, the copies are its own,
                    // used as they are; else `server`, or an elevated
                    // Brindle's protected `server-elevated`.
                    let copies = dir.as_ref().ok().map(|dir| {
                        server_dir::helper_copies(given.then_some(dir.as_path()), std::path::Path::new(&local), elevated)
                    });
                    (dir.map_err(anyhow::Error::from), copies.unwrap_or_default(), elevated && !given)
                }
                Err(error) => (Err(anyhow::Error::from(error)), PathBuf::new(), false),
            }
        };
        let dir = dir.map_err(|error| format!("{:#}", error.context("finding the terminal server directory")));
        Self(Arc::new(Local {
            id: connection::next_connection_id(),
            helper: ServerHelper::from_env(),
            dir,
            #[cfg(windows)]
            copies,
            #[cfg(windows)]
            protect_copies,
            #[cfg(not(windows))]
            scope: true,
            role_env: Vec::new(),
        }))
    }

    /// A test's server: `endpoint`'s directory, its copies and the
    /// variables its roles get ([`Endpoint::at`]), its helper looked for as
    /// `helper` says, at each connection.
    #[cfg(test)]
    pub fn serving(endpoint: &Endpoint, helper: ServerHelper) -> Self {
        Self(Arc::new(Local {
            id: connection::next_connection_id(),
            helper,
            dir: Ok(endpoint.dir.clone()),
            #[cfg(windows)]
            copies: endpoint.copies.clone(),
            #[cfg(windows)]
            protect_copies: endpoint.protect_copies,
            #[cfg(not(windows))]
            scope: endpoint.scope,
            role_env: endpoint.role_env.clone(),
        }))
    }

    /// A test's server that no connection reaches: no helper is found for
    /// it and it has no directory, for a window whose tests start nothing
    /// on this machine's server.
    #[cfg(test)]
    pub fn unused() -> Self {
        Self(Arc::new(Local {
            id: connection::next_connection_id(),
            helper: ServerHelper::nowhere(),
            dir: Err("a test's window has no terminal server".into()),
            #[cfg(windows)]
            copies: PathBuf::new(),
            #[cfg(windows)]
            protect_copies: false,
            #[cfg(not(windows))]
            scope: false,
            role_env: Vec::new(),
        }))
    }

    /// The process's local server, as `main` (or a test) set it.
    pub fn get(cx: &gpui::App) -> &Self {
        cx.global::<Self>()
    }

    /// The process's connection to this server, if one is made and hasn't
    /// ended: a test's way to cut it when its server goes.
    #[cfg(test)]
    pub fn existing(&self) -> Option<Arc<Connection>> {
        CONNECTIONS.existing(&Key::Local(self.0.id))
    }

    /// The server directory, else why it couldn't be found: what the tray
    /// needs, which only connects and never starts a core.
    pub fn dir(&self) -> Result<PathBuf> {
        self.0.dir.clone().map_err(|why| anyhow!("{why}"))
    }

    /// The endpoint a connection to this server is made from now: the
    /// helper the lookup finds now, else [`HELPER_MISSING`], and the server
    /// directory, else why it couldn't be found.
    pub fn endpoint(&self) -> Result<Endpoint> {
        let local = &*self.0;
        let helper = local.helper.find()?.context(HELPER_MISSING)?;
        let dir = local.dir.clone().map_err(|why| anyhow!("{why}"))?;
        Ok(Endpoint {
            helper,
            dir,
            #[cfg(windows)]
            copies: local.copies.clone(),
            #[cfg(windows)]
            protect_copies: local.protect_copies,
            #[cfg(not(windows))]
            scope: local.scope,
            role_env: local.role_env.clone(),
        })
    }
}

impl Endpoint {
    /// The server in `dir`, as if `BRINDLE_SERVER_DIR` had named it. A core
    /// it starts never runs in a scope, whatever the environment says, and
    /// is told so: it gets `BRINDLE_SERVER_DIR=<dir>` and
    /// `BRINDLE_NO_SCOPE=1`, so it serves `dir` and starts its holders
    /// without scopes too.
    #[cfg(test)]
    pub fn at(helper: PathBuf, dir: PathBuf) -> Self {
        Self {
            helper,
            #[cfg(windows)]
            copies: server_dir::helper_copies(Some(&dir), std::path::Path::new(""), false),
            #[cfg(windows)]
            protect_copies: false,
            role_env: vec![
                ("BRINDLE_SERVER_DIR", dir.clone().into_os_string()),
                ("BRINDLE_NO_SCOPE", "1".into()),
            ],
            dir,
            #[cfg(not(windows))]
            scope: false,
        }
    }

    /// Where the core listens, for messages: `core.sock` in the directory
    /// on Linux, the pipe named from it on Windows.
    pub fn address(&self) -> String {
        sys::address(&self.dir)
    }

    pub fn log(&self) -> PathBuf {
        self.dir.join(server_dir::CORE_LOG)
    }
}

/// A connection past `WELCOME`.
#[derive(Debug)]
pub struct Connected {
    pub stream: Stream,
    pub welcome: Welcome,
    /// The client protocols its `HELLO` offered, which a connection made on
    /// it offers again when it reconnects.
    pub offer: client::VersionRange,
}

/// Connects to the core, starting one if none is listening, and negotiates
/// Brindle's protocols ([`BRINDLE_PROTOCOLS`]).
pub fn connect(endpoint: &Endpoint, token: &str) -> Result<Connected> {
    connect_offering(endpoint, token, BRINDLE_PROTOCOLS)
}

/// [`connect`], offering the client protocols `offer`: the tests' way to
/// reach protocol 4 while Brindle's own offer stops below it.
pub fn connect_offering(endpoint: &Endpoint, token: &str, offer: client::VersionRange) -> Result<Connected> {
    connect_offering_within(endpoint, token, offer, START_LIMIT)
}

/// [`connect_offering`], waiting up to `start_limit` for the ready byte of
/// a core it starts ([`start_core_within`]): Brindle's is [`START_LIMIT`].
fn connect_offering_within(
    endpoint: &Endpoint,
    token: &str,
    offer: client::VersionRange,
    start_limit: Duration,
) -> Result<Connected> {
    let stream = match try_connect(endpoint)? {
        Some(stream) => stream,
        None => {
            start_core_within(endpoint, start_limit)?;
            connect_started(endpoint)?
        }
    };
    hello_offering(stream, token, offer)
}

/// Connects to a listening core; `None` when none is listening.
pub fn try_connect(endpoint: &Endpoint) -> Result<Option<Stream>> {
    try_connect_within(endpoint, BUSY_LIMIT)
}

/// [`try_connect`], waiting at most `busy` for a core that takes no client
/// yet.
fn try_connect_within(endpoint: &Endpoint, busy: Duration) -> Result<Option<Stream>> {
    match sys::connect(&endpoint.dir, busy) {
        Ok(stream) => Ok(Some(stream)),
        Err(error) if no_listener(&error) => Ok(None),
        Err(error) => Err(unreachable(endpoint, &error)),
    }
}

fn no_listener(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused)
}

fn unreachable(endpoint: &Endpoint, error: &io::Error) -> anyhow::Error {
    anyhow!(
        "terminal server unreachable: can't connect to {}: {error}; its log is {}",
        endpoint.address(),
        endpoint.log().display()
    )
}

/// Connects to a core that just said it was ready. A core that lost the
/// start race says so once the winner accepts, so this only retries briefly.
fn connect_started(endpoint: &Endpoint) -> Result<Stream> {
    let deadline = Instant::now() + CONNECT_RETRY;
    loop {
        match sys::connect(&endpoint.dir, BUSY_LIMIT) {
            Ok(stream) => return Ok(stream),
            Err(error) if no_listener(&error) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(unreachable(endpoint, &error)),
        }
    }
}

/// How starting a core went, the same on every platform.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Start {
    /// The core wrote its ready byte. On Linux that is all it wrote before
    /// its ready pipe ended (`protocol::ready`).
    Ready,
    /// The wait ended by the core's doing without its ready byte: it exited
    /// (with its starter), or on Linux wrote something else into the pipe.
    Exited {
        /// How the starter exited.
        status: String,
        /// What the starter and the core said before the core had its log.
        stderr: String,
    },
    /// Neither its ready byte nor its end came within the time limit.
    TimedOut {
        /// What the starter and the core said meanwhile.
        stderr: String,
    },
}

/// Why a start that waited up to `limit` failed, as the tab and the log say
/// it: what the starter and the core wrote, else how the start ended. `None`
/// for a core that is ready.
fn start_failure(start: &Start, limit: Duration) -> Option<String> {
    let (said, ended) = match start {
        Start::Ready => return None,
        Start::Exited { status, stderr } => (stderr, format!("it exited ({status})")),
        Start::TimedOut { stderr } => (stderr, format!("no ready signal within {} s", limit.as_secs())),
    };
    Some(match said.trim() {
        "" => ended,
        text => text.to_string(),
    })
}

/// Starts a core from the helper and waits up to [`START_LIMIT`] for its
/// ready byte. The core detaches itself, so it is never Brindle's child and
/// outlives it (Linux: `serve --ready-fd 3`, a double fork and `setsid`;
/// Windows: `launch serve --ready-handle N` from the per-build copy).
pub fn start_core(endpoint: &Endpoint) -> Result<()> {
    start_core_within(endpoint, START_LIMIT)
}

/// [`start_core`], waiting up to `limit` for the ready byte: Brindle's is
/// [`START_LIMIT`], and only the real-core fixture's tests
/// (`client::real_core`) give another.
fn start_core_within(endpoint: &Endpoint, limit: Duration) -> Result<()> {
    let start = sys::start(endpoint, limit)?;
    let Some(reason) = start_failure(&start, limit) else {
        return Ok(());
    };
    bail!(
        "terminal server didn't start ({} serve): {reason}; its log is {}",
        endpoint.helper.display(),
        endpoint.log().display()
    )
}

/// The `HELLO` this client says. Through a relay it asks the core to keep
/// its `kill` sessions for [`RELAY_LINGER_SECS`] after the link drops, and
/// for `PROCESS` reports, since this machine can't read the endpoint's
/// `/proc`.
fn hello_message(token: &str, relay: bool, offer: client::VersionRange) -> Hello {
    Hello {
        min: offer.min,
        max: offer.max,
        client_version: format!("brindle {}", env!("CARGO_PKG_VERSION")),
        client_token: token.to_string(),
        linger_secs: if relay { RELAY_LINGER_SECS } else { 0 },
        process_info: relay,
    }
}

/// Says `HELLO`, offering Brindle's protocols ([`BRINDLE_PROTOCOLS`]), and
/// waits for `WELCOME`.
pub fn hello(stream: Stream, token: &str) -> Result<Connected> {
    hello_offering(stream, token, BRINDLE_PROTOCOLS)
}

/// Says `HELLO` offering the client protocols `offer` and waits for
/// `WELCOME`. An `ERROR` (no common version) names both sides' ranges.
pub fn hello_offering(stream: Stream, token: &str, offer: client::VersionRange) -> Result<Connected> {
    hello_saying(stream, hello_message(token, false, offer))
}

/// [`hello_offering`], saying `client_version` instead of Brindle's own:
/// the tray's connection (`brindle <version> tray`).
fn hello_as(stream: Stream, token: &str, offer: client::VersionRange, client_version: String) -> Result<Connected> {
    hello_saying(stream, Hello { client_version: format!("brindle {client_version}"), ..hello_message(token, false, offer) })
}

/// Says `hello` and waits for `WELCOME`.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "railway R3 exception: any answer to HELLO but `Welcome` or `Error` fails it, naming the answer"
)]
fn hello_saying(mut stream: Stream, hello: Hello) -> Result<Connected> {
    let offer = client::VersionRange::new(hello.min, hello.max);
    let hello = ToCore::Hello(hello);
    let talk = |error: io::Error| anyhow!("terminal server unreachable: {error}");
    stream.set_read_timeout(Some(HELLO_LIMIT)).map_err(talk)?;
    hello.encode().and_then(|frame| frame.write_to(&mut stream)).map_err(talk)?;
    let frame = match Frame::read_from_or_eof(&mut stream) {
        Ok(Some(frame)) => frame,
        Ok(None) => bail!("terminal server unreachable: it closed the connection before answering"),
        Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
            bail!("terminal server unreachable: no answer within {} s", HELLO_LIMIT.as_secs())
        }
        Err(error) => return Err(talk(error)),
    };
    stream.set_read_timeout(None).map_err(talk)?;
    match ToClient::decode(&frame).map_err(talk)? {
        ToClient::Welcome(welcome) => Ok(Connected { stream, welcome, offer }),
        ToClient::Error(error) => Err(refused(&error.message)),
        other => bail!("terminal server answered HELLO with {other:?}"),
    }
}

/// The core answered `HELLO` with an `ERROR`: it shares no protocol
/// version with this Brindle. Retrying helps only once that core has exited
/// (a relay then starts this build's), so only an eager relay connection
/// retries it.
#[derive(Debug)]
pub struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the terminal server refused Brindle ({}); install a brindle-remote that matches it, \
             or stop it with `brindle-remote stop` (its sessions end)",
            self.0
        )
    }
}

impl std::error::Error for Refused {}

fn refused(message: &str) -> anyhow::Error {
    Refused(message.to_string()).into()
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::sync::mpsc;

    use super::sys::Listener;
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!("brindle-local-{tag}-{}", std::process::id()));
            std::fs::remove_dir_all(&path).ok();
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// An executable shell script standing in for the helper.
        #[cfg(unix)]
        fn script(&self, body: &str) -> PathBuf {
            let path = self.0.join("brindle-remote");
            crate::test_support::write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
            path
        }

        /// The server directory, which exists (the pipe names of a Windows
        /// server hash its canonical path).
        fn server(&self) -> PathBuf {
            let dir = self.0.join("server");
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Two listings at once (the launch's and a forwarded `--attach`'s)
    /// never say one token, which would make the core close the first, and
    /// neither says the process's own, which owns its tabs' sessions.
    #[test]
    fn each_listing_has_a_token_of_its_own() {
        let client = "brindle-42-00ff";
        let (first, second) = (list_token(client, 0), list_token(client, 1));
        assert_ne!(first, second);
        assert_ne!(first, client);
        assert_ne!(second, client);
        assert_eq!(first, "brindle-42-00ff-list-0");
    }

    /// A connected pair: the client's end, and the stand-in core's.
    fn pair(temp: &TempDir) -> (Stream, Stream) {
        let dir = temp.server();
        let listener = Listener::bind(&dir);
        let client = sys::connect(&dir, Duration::from_secs(5)).unwrap();
        (client, listener.accept())
    }

    #[test]
    fn a_missing_helper_says_how_to_point_at_one() {
        assert!(HELPER_MISSING.contains("terminal server helper not found"));
        assert!(HELPER_MISSING.contains("BRINDLE_SERVER_HELPER"));
        assert!(HELPER_MISSING.contains("beside brindle"));
        assert_eq!(HELPER_MISSING.contains("brindle-remote.exe"), cfg!(windows));
    }

    #[test]
    fn no_core_is_not_an_error() {
        let temp = TempDir::new("nobody");
        // Neither a directory without a core, nor no directory at all.
        for dir in [temp.server(), temp.0.join("missing")] {
            let endpoint = Endpoint::at(temp.0.join("unused"), dir);
            assert!(try_connect(&endpoint).unwrap().is_none());
        }
    }

    #[test]
    fn a_blocked_read_does_not_delay_a_write() {
        let temp = TempDir::new("duplex");
        let (client, mut core) = pair(&temp);
        let (tx, read) = mpsc::channel();
        let mut reader = client.try_clone().unwrap();
        std::thread::spawn(move || {
            let mut byte = [0u8; 1];
            let got = reader.read(&mut byte).map(|read| (read, byte[0]));
            tx.send(got.map_err(|error| error.to_string())).ok();
        });
        // The reader is waiting on an empty pipe by now.
        assert!(read.recv_timeout(Duration::from_millis(200)).is_err());
        let started = Instant::now();
        let message = [7u8; 4096];
        (&client).write_all(&message).unwrap();
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        let mut got = [0u8; 4096];
        core.read_exact(&mut got).unwrap();
        assert_eq!(got, message);
        // And it is still reading: it gets what the core sends.
        assert!(read.try_recv().is_err());
        core.write_all(b"r").unwrap();
        assert_eq!(read.recv_timeout(Duration::from_secs(10)).unwrap(), Ok((1, b'r')));
    }

    #[test]
    fn a_shutdown_ends_a_blocked_read_and_later_writes() {
        let temp = TempDir::new("shutdown");
        let (client, _core) = pair(&temp);
        let (tx, read) = mpsc::channel();
        let mut reader = client.try_clone().unwrap();
        std::thread::spawn(move || {
            let mut byte = [0u8; 1];
            tx.send(reader.read(&mut byte).map_err(|error| error.to_string())).ok();
        });
        assert!(read.recv_timeout(Duration::from_millis(200)).is_err());
        client.shutdown(std::net::Shutdown::Both).unwrap();
        // The end of the stream, as when the core closes it.
        assert_eq!(read.recv_timeout(Duration::from_secs(10)).unwrap(), Ok(0));
        assert!((&client).write_all(b"late").is_err());
    }

    #[test]
    fn a_read_times_out_and_the_core_closing_ends_the_stream() {
        let temp = TempDir::new("timeout");
        let (mut client, mut core) = pair(&temp);
        client.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let mut byte = [0u8; 1];
        let error = client.read(&mut byte).unwrap_err();
        assert!(matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut), "{error}");
        // What the core wrote before it went is still read, then the end.
        client.set_read_timeout(None).unwrap();
        core.write_all(b"z").unwrap();
        drop(core);
        assert_eq!(client.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, *b"z");
        assert_eq!(client.read(&mut byte).unwrap(), 0);
    }

    // The stand-in helper is a shell script, which Windows can't start as
    // the copy of an executable. There a real core covers starting
    // (`a_real_core_starts_from_a_copy_and_answers`).
    #[cfg(unix)]
    #[test]
    fn a_core_that_never_listens_is_unreachable() {
        let temp = TempDir::new("unreachable");
        // Says it is ready, but nothing listens on the socket.
        let helper = temp.script("printf R >&3");
        let endpoint = Endpoint::at(helper, temp.0.join("server"));
        let error = connect(&endpoint, "t").unwrap_err().to_string();
        assert!(error.starts_with("terminal server unreachable"), "{error}");
        assert!(error.contains("core.sock") && error.contains("core.log"), "{error}");
    }

    // As above: a shell script stands in for the helper.
    #[cfg(unix)]
    #[test]
    fn a_core_that_fails_to_start_shows_why() {
        let temp = TempDir::new("no-start");
        let helper = temp.script("echo 'serve: the directory is refused' >&2; exit 1");
        let endpoint = Endpoint::at(helper, temp.0.join("server"));
        let error = connect(&endpoint, "t").unwrap_err().to_string();
        assert!(error.starts_with("terminal server didn't start"), "{error}");
        assert!(error.contains("the directory is refused"), "{error}");
    }

    // As above. The script writes what a failed exec leaves in the ready
    // pipe when that pipe took the place of `Command`'s own for the error:
    // the errno and "NOEX". Their first byte once read as "ready", and the
    // failure then showed as a server that couldn't be reached.
    #[cfg(unix)]
    #[test]
    fn a_failed_execs_error_in_the_ready_pipe_is_a_core_that_didnt_start() {
        let temp = TempDir::new("exec-error");
        let helper = temp.script(r"printf '\000\000\000\002NOEX' >&3; exit 1");
        let endpoint = Endpoint::at(helper, temp.0.join("server"));
        let error = connect(&endpoint, "t").unwrap_err().to_string();
        assert!(error.starts_with("terminal server didn't start"), "{error}");
    }

    // As above. A core started for a given endpoint serves that endpoint's
    // directory and starts its holders without scopes, whatever this
    // process's environment says.
    #[cfg(unix)]
    #[test]
    fn a_given_endpoint_tells_the_core_its_directory_and_no_scope() {
        let temp = TempDir::new("role-env");
        let said = temp.0.join("said");
        let helper = temp.script(&format!(
            r#"printf '%s %s' "$BRINDLE_SERVER_DIR" "$BRINDLE_NO_SCOPE" > '{}'; exit 1"#,
            said.display()
        ));
        let dir = temp.0.join("server");
        let endpoint = Endpoint::at(helper, dir.clone());
        assert!(connect(&endpoint, "t").is_err());
        assert_eq!(std::fs::read_to_string(&said).unwrap(), format!("{} 1", dir.display()));
    }

    /// A failed start says what the starter and the core wrote, else how it
    /// ended: they exited (Windows: or the trampoline was still running), or
    /// nothing came within the limit, in whole seconds.
    #[test]
    fn a_failed_start_says_what_was_written_else_how_it_ended() {
        let limit = Duration::from_millis(10_500);
        let exited = |status: &str, stderr: &str| Start::Exited { status: status.into(), stderr: stderr.into() };
        let timed_out = |stderr: &str| Start::TimedOut { stderr: stderr.into() };
        let cases = [
            (Start::Ready, None),
            (exited("exit status: 1", ""), Some("it exited (exit status: 1)")),
            (exited("exit code: 3", " \n"), Some("it exited (exit code: 3)")),
            (exited("still running", ""), Some("it exited (still running)")),
            (exited("exit status: 1", "serve: the directory is refused\n"), Some("serve: the directory is refused")),
            (timed_out(""), Some("no ready signal within 10 s")),
            (timed_out("\r\n"), Some("no ready signal within 10 s")),
            (timed_out("  launch: breakaway refused\n"), Some("launch: breakaway refused")),
        ];
        for (start, expected) in cases {
            assert_eq!(start_failure(&start, limit).as_deref(), expected, "{start:?}");
        }
    }

    /// An ended connection takes itself out of its slot by its id, and
    /// leaves a slot that holds another connection alone.
    #[test]
    fn an_ended_connection_is_forgotten_only_from_its_own_slot() {
        use crate::config::RemoteTarget;
        use connection::fake;

        let host = Key::remote(
            &crate::config::RemoteName::new("A8").unwrap(),
            &RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let registry = Registry::default();
        let (dial, _plan) = fake::dialer("A8");
        let connection = registry.get(&host, || Connection::relay(dial, "tok", fake::quick())).unwrap();
        forget(&registry.0, &host, connection.id() + 1);
        assert!(Arc::ptr_eq(&registry.existing(&host).unwrap(), &connection), "another's id");
        forget(&registry.0, &host, connection.id());
        assert!(!registry.has(&host));
    }

    /// The rules of an endpoint's detached sessions reach it whatever becomes
    /// of its connections (a rule that was taken away must not go on
    /// allowing): given while there is none, to one that ends before its link
    /// is up, and on a link that is lost before the core's `OK`. Nobody asked
    /// for a listing: the link does. An endpoint that left the config, long
    /// before the reload or not, and a profile that did, allow nothing.
    #[test]
    fn an_endpoints_rules_outlast_its_links_and_connections_and_its_place_in_the_config() {
        use super::super::agent::ServerForms;
        use crate::config::RemoteTarget;
        use connection::fake;

        let form = |host: &str| client::RulesForm {
            host: host.into(),
            global: client::RuleListForm::none(),
            profile: client::RuleListForm::none(),
            own: Vec::new(),
        };
        let of = |claude: &str| ServerForms { profiles: vec![("Claude".into(), form(claude))], other: form("gone") };
        let config = |remotes: &[(&str, &str)]| ConfigForms {
            local: of("local"),
            remotes: remotes.iter().map(|(name, claude)| ((*name).to_owned(), of(claude))).collect(),
            elsewhere: form(""),
        };
        let host = Key::remote(
            &crate::config::RemoteName::new("box").unwrap(),
            &RemoteTarget::Ssh { host: "box".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let registry = Registry::default();
        let give = |remotes: &[(&str, &str)]| registry.1.lock().set(config(remotes));
        give(&[("box", "first")]);
        let (dial, _never) = fake::dialer("box");
        let ended = registry.get(&host, || Connection::relay(dial, "tok", fake::quick())).unwrap();
        give(&[("box", "second")]);
        ended.sever();

        let (dial, plan) = fake::dialer("box");
        let connection = registry.get(&host, || Connection::relay(dial, "tok", fake::quick())).unwrap();
        // The far end lists two detached agents and answers nothing else.
        let linked = || {
            let welcome = Welcome { protocol: 4, rules: true, ..fake::welcome() };
            let (link, far) = fake::link_welcoming(fake::relay_host(&[]), welcome, |message, out| {
                if let ToCore::List(list) = message {
                    let agent = client::AgentInfo { activity: client::AgentActivity::Idle, name: None, title: None, updated_at: None };
                    let session = |session, profile: &str| client::SessionInfo {
                        session,
                        profile: Some(profile.into()),
                        agent: Some(agent.clone()),
                        ..client::SessionInfo::default()
                    };
                    out.send(ToClient::Sessions(client::Sessions { req: list.req, sessions: vec![session(1, "Claude"), session(2, "Old")] }));
                }
            });
            plan.link(link);
            far
        };
        let given = |far: &fake::Far| loop {
            if let ToCore::AgentRules(sent) = far.next() {
                assert_eq!(sent.session, None);
                return format!("{}={}", sent.profile, sent.rules.host);
            }
        };
        let far = linked();
        assert_eq!([given(&far), given(&far)], ["Claude=second", "Old=gone"]);
        give(&[("box", "third")]);
        assert_eq!([given(&far), given(&far)], ["Claude=third", "Old=gone"]);
        // Keeps it trying.
        connection.on_listing(Box::new(|_| {})).ok().expect("it hasn't ended");
        far.out.cut();
        let far = linked();
        assert_eq!([given(&far), given(&far)], ["Claude=third", "Old=gone"]);
        give(&[]);
        // One that isn't in the config is told so by its own name.
        assert_eq!([given(&far), given(&far)], ["Claude=box", "Old=box"]);
        connection.sever();
    }

    #[cfg(windows)]
    #[test]
    fn a_helper_that_is_not_there_shows_why() {
        let temp = TempDir::new("no-helper");
        let endpoint = Endpoint::at(temp.0.join("brindle-remote.exe"), temp.server());
        let error = format!("{:#}", connect(&endpoint, "t").unwrap_err());
        assert!(error.starts_with("terminal server didn't start: can't copy"), "{error}");
        assert!(error.contains("brindle-remote.exe"), "{error}");
    }

    /// Starts a real core in a private server directory from the built
    /// `brindle-remote` ([`real_core::RealCore`]), talks to it, and stops
    /// it. The endpoint tells the core its directory and to use no scopes,
    /// so the test leaves this process's environment alone and runs beside
    /// the others.
    #[test]
    fn a_real_core_starts_from_a_copy_and_answers() {
        let Some(mut real) = real_core::RealCore::new("copy") else { return };
        let endpoint = real.endpoint().clone();
        #[cfg(windows)]
        let helper = endpoint.helper.clone();
        // Whether `image` is a per-build copy in the server directory's
        // `bin`, both spelled in full (the temporary directory may be given
        // in its 8.3 form).
        #[cfg(windows)]
        let copied = |image: &std::path::Path| {
            let copies = std::fs::canonicalize(real.dir().join("bin")).unwrap();
            std::fs::canonicalize(image).unwrap().starts_with(copies)
        };
        assert!(try_connect(&endpoint).unwrap().is_none(), "no core yet");

        // Brindle's dial, through the fixture: it starts the core.
        let connected = real.dial("real-1", BRINDLE_PROTOCOLS);
        assert_eq!(connected.welcome.protocol, BRINDLE_PROTOCOLS.max);
        let core = connected.welcome.pid;
        assert_ne!(core, std::process::id());
        // The core runs from its per-build copy, not from the helper.
        #[cfg(windows)]
        {
            let image = sys::image_of(core).unwrap();
            assert!(copied(&image), "{}", image.display());
            assert_ne!(std::fs::canonicalize(&image).unwrap(), std::fs::canonicalize(&helper).unwrap());
        }
        // The same build is no upgrade: the connection is kept.
        let offered = upgrade::offer(&endpoint, "real-1", connected).unwrap();
        assert!(matches!(offered, upgrade::Offered::Current(_)), "the same build is current");
        let connected = offered.connected();
        assert_eq!(connected.welcome.pid, core);
        // A second client finds the running core and starts none.
        let second = connect(&endpoint, "real-2").unwrap();
        assert_eq!(second.welcome.pid, core);
        assert!(running_sessions_at(&endpoint, Duration::from_secs(5)).unwrap().is_empty());

        // A newer build of the helper (other bytes, a later file) replaces
        // the core, which then runs from that build's copy. Only Windows
        // tells builds apart by their bytes; an ELF helper has a build id.
        #[cfg(windows)]
        let (endpoint, connected, core) = {
            let old_image = sys::image_of(core).unwrap();
            // In the test's own files, which the guard removes before it
            // stops the server, so no reconnect starts a core from it.
            let newer = real.work().join("newer").join("brindle-remote.exe");
            std::fs::create_dir_all(newer.parent().unwrap()).unwrap();
            let mut bytes = std::fs::read(&helper).unwrap();
            bytes.extend_from_slice(b"another build");
            std::fs::write(&newer, bytes).unwrap();
            let mut endpoint = endpoint.clone();
            endpoint.helper = newer;
            let offered = upgrade::offer(&endpoint, "real-1", connected).unwrap();
            assert!(matches!(offered, upgrade::Offered::Upgraded(_)), "a newer build upgrades");
            let connected = offered.connected();
            let core = connected.welcome.pid;
            let image = sys::image_of(core).unwrap();
            assert!(copied(&image), "{}", image.display());
            assert_ne!(image, old_image);
            (endpoint, connected, core)
        };

        // The shared connection's two threads, over the real transport.
        let connection = Connection::start(endpoint.clone(), "real-1", connected).unwrap();
        assert!(connection.list().unwrap().is_empty());
        assert!(sys::image_of(core).is_ok(), "the core runs until it is stopped");

        // `brindle-remote stop`, and every process of the server gone.
        real.stop();
        assert!(try_connect(&endpoint).unwrap().is_none(), "the core no longer listens");
    }

    /// A stand-in core in `dir` that welcomes one client, checks its
    /// `HELLO`, and answers each request with what `answer` says (`None`
    /// ends the connection), returning the requests it got.
    fn stand_in_core(
        dir: &std::path::Path,
        answer: impl Fn(&ToCore) -> Option<Vec<ToClient>> + Send + 'static,
    ) -> std::thread::JoinHandle<Vec<ToCore>> {
        let listener = Listener::bind(dir);
        std::thread::spawn(move || {
            let mut stream = listener.accept();
            let frame = Frame::read_from(&mut stream).unwrap();
            let ToCore::Hello(hello) = ToCore::decode(&frame).unwrap() else { panic!("not HELLO") };
            assert!(hello.client_token.ends_with("-tray"), "{}", hello.client_token);
            assert_eq!(hello.client_version, format!("brindle {} tray", env!("CARGO_PKG_VERSION")));
            assert_eq!((hello.min, hello.max), (BRINDLE_PROTOCOLS.min, BRINDLE_PROTOCOLS.max));
            let welcome = Welcome {
                protocol: client::answer_hello(&hello, client::PROTOCOLS).unwrap(),
                core_version: "0.0.0".into(),
                core_build: "core".into(),
                pid: 4242,
                holder_protocols: vec![3],
                find_files: false,
                find_dirs: false,
                clear: false,
                usage: false,
                manage: false,
                background: false,
                quota: false,
                git: false,
                home: None,
                send_now: false,
                paced: false,
                small_pictures: false,
                remote: false,
                rules: false,
            };
            ToClient::Welcome(welcome).encode().unwrap().write_to(&mut stream).unwrap();
            let mut got = Vec::new();
            while let Ok(Some(frame)) = Frame::read_from_or_eof(&mut stream) {
                let request = ToCore::decode(&frame).unwrap();
                let Some(replies) = answer(&request) else {
                    got.push(request);
                    break;
                };
                got.push(request);
                for reply in replies {
                    reply.encode().unwrap().write_to(&mut stream).unwrap();
                }
            }
            got
        })
    }

    /// The tray's connection lists, ends a session and stops the server,
    /// skipping frames for other requests.
    #[test]
    fn the_trays_lister_lists_kills_and_stops() {
        let temp = TempDir::new("lister");
        let dir = temp.server();
        let session = client::SessionInfo { session: 4, key: "k4".into(), ..client::SessionInfo::default() };
        let listed = session.clone();
        let core = stand_in_core(&dir, move |request| {
            let ok = |req| ToClient::Ok(client::Request { req });
            Some(match request {
                ToCore::List(list) => vec![
                    // Another request's answer first: skipped.
                    ToClient::Sessions(client::Sessions { req: list.req + 100, sessions: Vec::new() }),
                    ToClient::Sessions(client::Sessions { req: list.req, sessions: vec![listed.clone()] }),
                ],
                ToCore::Kill(kill) => vec![ok(kill.req)],
                ToCore::Stop(stop) => vec![ok(stop.req)],
                other => panic!("unexpected {other:?}"),
            })
        });
        let mut lister = Lister::connect(&dir, Duration::from_secs(10)).unwrap().expect("a core");
        assert_eq!(lister.list().unwrap(), vec![session]);
        lister.kill(4).unwrap();
        lister.stop().unwrap();
        drop(lister);
        let got = core.join().unwrap();
        assert!(matches!(&got[1], ToCore::Kill(client::Kill { target: client::KillTarget::Session(4), .. })), "{got:?}");
        assert!(matches!(&got[2], ToCore::Stop(_)), "{got:?}");
        assert_eq!(got.len(), 3, "nothing else: no spawn, attach or detach");
    }

    /// A refused kill is an error with the core's words; the core's end is
    /// an error too.
    #[test]
    fn the_trays_lister_reports_a_refusal_and_the_cores_end() {
        let temp = TempDir::new("lister-refused");
        let dir = temp.server();
        let core = stand_in_core(&dir, |request| match request {
            ToCore::Kill(kill) => Some(vec![ToClient::Error(client::ErrorMessage {
                req: Some(kill.req),
                session: None,
                message: "no session 9".into(),
                picture: None,
            })]),
            _ => None,
        });
        let mut lister = Lister::connect(&dir, Duration::from_secs(10)).unwrap().expect("a core");
        let error = lister.kill(9).unwrap_err().to_string();
        assert_eq!(error, "no session 9");
        let error = lister.list().unwrap_err().to_string();
        assert!(error.contains("closed the connection"), "{error}");
        core.join().unwrap();
    }

    /// With no core listening the tray finds none, and starts none.
    #[test]
    fn the_trays_lister_finds_no_core() {
        let temp = TempDir::new("lister-none");
        assert!(Lister::connect(&temp.server(), Duration::from_secs(1)).unwrap().is_none());
        assert!(Lister::connect(&temp.0.join("missing"), Duration::from_secs(1)).unwrap().is_none());
    }

    #[test]
    fn no_common_version_names_both() {
        let temp = TempDir::new("versions");
        let dir = temp.server();
        let listener = Listener::bind(&dir);
        let core = std::thread::spawn(move || {
            let mut stream = listener.accept();
            let frame = Frame::read_from(&mut stream).unwrap();
            let ToCore::Hello(hello) = ToCore::decode(&frame).unwrap() else { panic!("not HELLO") };
            assert_eq!(hello.client_token, "tok");
            let refusal = client::answer_hello(&hello, client::VersionRange::new(5, 6)).unwrap_err();
            ToClient::Error(refusal).encode().unwrap().write_to(&mut stream).unwrap();
        });
        let endpoint = Endpoint::at(temp.0.join("unused"), dir);
        let error = connect(&endpoint, "tok").unwrap_err().to_string();
        core.join().unwrap();
        assert!(error.contains("refused Brindle"), "{error}");
        assert!(error.contains("offered 1–4, supported 5–6"), "{error}");
        assert!(error.contains("brindle-remote stop"), "{error}");
    }

    /// 5.1: tabs of profiles naming one remote share one connection;
    /// another name for the same host is another endpoint, and so is a
    /// remote whose keys changed while its first connection is held (the
    /// key holds both: a connection is for the keys it was made with).
    #[test]
    fn one_connection_per_remote_name_and_keys() {
        use crate::config::{RemoteName, RemoteTarget};

        let target = |user: &str, port: u16| RemoteTarget::Ssh {
            host: "A8".into(),
            user: Some(user.into()),
            port: Some(port),
            identity_file: None,
            ssh_args: Vec::new()
        };
        let key = |name: &str, target: &RemoteTarget| Key::remote(&RemoteName::new(name).unwrap(), target);
        let registry = Registry::default();
        let made = std::sync::atomic::AtomicUsize::new(0);
        let plans = Mutex::new(Vec::new());
        let make = || {
            made.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (dial, plan) = connection::fake::dialer("A8");
            plans.lock().push(plan);
            Connection::relay(dial, "tok", connection::fake::quick())
        };
        let dev = target("dev", 22);
        let shell = registry.get(&key("A8", &dev), make).unwrap();
        let htop = registry.get(&key("A8", &dev), make).unwrap();
        assert!(Arc::ptr_eq(&shell, &htop));
        assert_eq!(made.load(std::sync::atomic::Ordering::Relaxed), 1);
        // Two names for one host: two connections.
        let lab = registry.get(&key("lab", &dev), make).unwrap();
        assert!(!Arc::ptr_eq(&shell, &lab));
        assert_eq!(made.load(std::sync::atomic::Ordering::Relaxed), 2);
        // The name's keys changed while the first connection is held: a
        // second entry, the first untouched.
        let root = registry.get(&key("A8", &target("root", 22)), make).unwrap();
        let port = registry.get(&key("A8", &target("dev", 2222)), make).unwrap();
        assert!(!Arc::ptr_eq(&shell, &root) && !Arc::ptr_eq(&shell, &port) && !Arc::ptr_eq(&root, &port));
        assert_eq!(made.load(std::sync::atomic::Ordering::Relaxed), 4);
        assert!(Arc::ptr_eq(&registry.existing(&key("A8", &dev)).unwrap(), &shell));

        // The first endpoint can't be reached and nothing waits: it ends,
        // and the next tab gets a new connection.
        plans.lock()[0].fail("ssh: connect to host A8 port 22: Connection refused");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !shell.is_dead() {
            assert!(Instant::now() < deadline, "the connection never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        let again = registry.get(&key("A8", &dev), make).unwrap();
        assert!(!Arc::ptr_eq(&shell, &again));
        assert_eq!(made.load(std::sync::atomic::Ordering::Relaxed), 5);
    }

    /// 6.3: a relay connection ends `idle` after its last session went (its
    /// `CLOSE` written): its relay is killed and the registry forgets it, so
    /// the next tab gets a new one. A tab taking it within that time keeps
    /// it, and starts the time over.
    #[test]
    fn a_relay_closes_after_its_last_session_goes() {
        use crate::config::RemoteTarget;
        use connection::fake;

        let host = Key::remote(
            &crate::config::RemoteName::new("A8").unwrap(),
            &RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let idle = Duration::from_secs(1);
        let registry = Registry::default();
        let plans = Mutex::new(Vec::new());
        let make = || {
            let (dial, plan) = fake::dialer("A8");
            plans.lock().push(plan);
            let timings = relay::Timings { dead: Duration::from_secs(30), idle, ..fake::quick() };
            Connection::relay(dial, "tok", timings)
        };
        let request = || SpawnRequest {
            command: None,
            args: Vec::new(),
            cwd: None,
            env: Default::default(),
            cols: 80,
            rows: 24,
            cell_w: 8,
            cell_h: 16,
            scrollback: 1000,
            policy: client::Policy::Detach,
            profile: Some("A8".into()),
            cwd_required: false,
        };
        let eventually = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(Instant::now() < deadline, "never: {what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        let connection = registry.get(&host, make).unwrap();
        let (link, far) = fake::link(&[], fake::spawning);
        plans.lock()[0].link(link);
        let (sink, _tab) = fake::sink();
        let running = connection.spawn(request(), sink, None).unwrap();
        assert!(matches!(far.next(), ToCore::Spawn(_)));
        // A session keeps it.
        std::thread::sleep(idle * 2);
        assert!(!connection.is_dead());

        running.close();
        assert!(matches!(far.next(), ToCore::Close(_)));
        // Taken again within `idle`: the same connection, its time started
        // over.
        std::thread::sleep(idle / 5);
        let taken = Instant::now();
        let again = registry.get(&host, make).unwrap();
        assert!(Arc::ptr_eq(&connection, &again));
        assert_eq!(plans.lock().len(), 1);

        eventually("the unused connection ends", &|| connection.is_dead());
        assert!(taken.elapsed() >= idle * 4 / 5, "ended {:?} after it was taken", taken.elapsed());
        // The ending thread cuts the relay and forgets the connection after
        // marking it ended, so a test thread can look in between.
        eventually("its relay is killed", &|| far.out.is_cut());
        eventually("it is forgotten", &|| !registry.has(&host));
        let next = registry.get(&host, make).unwrap();
        assert!(!Arc::ptr_eq(&connection, &next));
        assert_eq!(plans.lock().len(), 2);
    }

    /// An exiting Brindle's flush waits for a connection still being made
    /// (a local connect blocks while it starts a core) only until its
    /// deadline, and has nothing to wait for once it has failed.
    #[test]
    fn a_flush_waits_for_a_connection_being_made_only_until_its_deadline() {
        let registry = Registry::default();
        let making = Registry(registry.0.clone(), registry.1.clone());
        let (started_making, making_started) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let maker = std::thread::spawn(move || {
            making.get(&Key::Local(0), || {
                started_making.send(()).unwrap();
                released.recv().ok();
                Err(anyhow!("no core"))
            })
        });
        making_started.recv_timeout(Duration::from_secs(10)).unwrap();
        let started = Instant::now();
        assert!(!registry.flush(started + Duration::from_millis(200)));
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(200) && waited < Duration::from_secs(5), "waited {waited:?}");
        release.send(()).unwrap();
        assert!(maker.join().unwrap().is_err());
        assert!(registry.flush(Instant::now() + Duration::from_secs(1)), "no connection is left to wait for");
    }

    /// The palette's lookup never makes a connection, and doesn't hand out
    /// one that has ended.
    #[test]
    fn looking_a_connection_up_never_makes_one() {
        use crate::config::RemoteTarget;
        use connection::fake;

        let host = Key::remote(
            &crate::config::RemoteName::new("A8").unwrap(),
            &RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let registry = Registry::default();
        assert!(registry.existing(&host).is_none());
        assert!(!registry.has(&host), "a lookup makes no slot");
        let (dial, plan) = fake::dialer("A8");
        let connection = registry.get(&host, || Connection::relay(dial, "tok", fake::quick())).unwrap();
        assert!(Arc::ptr_eq(&registry.existing(&host).unwrap(), &connection));
        // A lazy connection whose first attempt fails ends.
        plan.fail("ssh: Connection refused");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !connection.is_dead() {
            assert!(Instant::now() < deadline, "the connection never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(registry.existing(&host).is_none(), "an ended connection isn't handed out");
    }

    /// A reload's change to the endpoints kept connected: the ones to
    /// connect and the ones to let go, in order.
    #[test]
    fn the_eager_change_names_what_to_connect_and_let_go() {
        use crate::config::RemoteTarget;

        let ssh = |host: &str| {
            Host::named(
                host,
                RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
            )
        };
        let (a8, b9, c7) = (ssh("A8"), ssh("B9"), ssh("C7"));
        assert_eq!(eager_change(&[], &[a8.clone(), b9.clone()]), (vec![a8.clone(), b9.clone()], vec![]));
        assert_eq!(eager_change(&[a8.clone(), b9.clone()], &[c7.clone(), a8.clone()]), (vec![c7.clone()], vec![b9.clone()]));
        assert_eq!(eager_change(std::slice::from_ref(&a8), std::slice::from_ref(&a8)), (vec![], vec![]));
        assert_eq!(eager_change(&[a8.clone(), c7.clone()], &[]), (vec![], vec![a8, c7]));
    }

    /// A remote's token follows its connection's key, the name and the keys
    /// it is reached with: two names for one host have two tokens (two
    /// clients of one core), and so do one name's old and new keys while
    /// both connections are live, or the core would hand the open tabs'
    /// sessions from one to the other.
    #[test]
    fn each_remote_endpoint_has_a_token_of_its_own() {
        use crate::config::RemoteTarget;

        let ssh = |name: &str, host: &str| {
            Host::named(
                name,
                RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
            )
        };
        assert_eq!(host_token("t", &Host::Local), "t");
        let (a8, localhost) = (host_token("t", &ssh("A8", "A8")), host_token("t", &ssh("localhost", "localhost")));
        assert_eq!(host_token("t", &ssh("A8", "A8")), a8, "stable for reconnects");
        assert_ne!(a8, localhost);
        assert!(a8.starts_with("t-") && a8.len() == "t-".len() + 16, "{a8}");
        assert_ne!(host_token("t", &ssh("lab", "A8")), a8, "another name for one host");
        assert_ne!(host_token("t", &ssh("A8", "B9")), a8, "the same name, other keys: another connection");
        assert_eq!(host_token("t", &ssh("A8", "B9")), host_token("t", &ssh("A8", "B9")), "stable for its own keys");
    }

    #[test]
    fn only_a_relay_asks_for_linger_and_process_info() {
        let local = hello_message("tok", false, BRINDLE_PROTOCOLS);
        assert_eq!((local.linger_secs, local.process_info), (0, false));
        let relay = hello_message("tok", true, BRINDLE_PROTOCOLS);
        assert_eq!((relay.linger_secs, relay.process_info), (300, true));
        assert_eq!((relay.min, relay.max), (BRINDLE_PROTOCOLS.min, BRINDLE_PROTOCOLS.max));
        assert_eq!(relay.client_token, "tok");
    }

    /// Brindle offers every protocol the codec knows, agent sessions' 4
    /// included (`agents-profiles` task 6.5), down to 1 for the oldest
    /// cores; a connection made with another offer says that one.
    #[test]
    fn brindle_offers_every_protocol_up_to_agent_sessions() {
        assert_eq!((BRINDLE_PROTOCOLS.min, BRINDLE_PROTOCOLS.max), (1, 4));
        assert_eq!((BRINDLE_PROTOCOLS.min, BRINDLE_PROTOCOLS.max), (client::PROTOCOLS.min, client::PROTOCOLS.max));
        let hello = hello_message("tok", false, BRINDLE_PROTOCOLS);
        assert_eq!((hello.min, hello.max), (1, 4));
        let older = hello_message("tok", true, client::VersionRange::new(1, 3));
        assert_eq!((older.min, older.max), (1, 3));
    }

    #[test]
    fn the_token_is_random_and_stable() {
        let token = client_token();
        assert_eq!(client_token(), token);
        assert!(token.len() > 32, "{token}");
    }
}
