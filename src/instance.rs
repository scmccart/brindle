//! One Brindle per state directory. The process holding the session lock is
//! the instance: it listens on a socket (a named pipe on Windows) named
//! after the state directory. A later launch that can't take the lock sends
//! its request there as one JSON line and exits once the instance answers
//! `ok`; the instance raises its window and opens what was asked for.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::agent::model::LaunchChoice;
use crate::config::OptionSetting;
use crate::secrets::cli::{HandedOff, SECRETS_LOCKED, SecretAsk, SecretRequest};
use crate::secrets::names::{SecretName, SecretValue};
use crate::secrets::store::StoreError;
use crate::{AgentLaunch, Command, FirstPrompt, LaunchOption, PromptArg, TabKind, TerminalLaunch};

/// What an instance answers a request of the `agent` kind without its
/// `agent` fields.
const NO_AGENT_FIELDS: &str = "an agent request needs its agent fields";

/// How long a launch waits for the instance to take its request.
pub const FORWARD_LIMIT: Duration = Duration::from_secs(5);

/// The longest request line read, its line end included; anything longer
/// is refused.
const MAX_REQUEST: u64 = 1 << 20;

/// What a launch asks the instance for: one JSON line, never versioned or
/// negotiated, so fields are only ever added, each omitted when unset, and
/// unknown ones are ignored (the `process R4` exception in
/// `docs/architecture/README.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    /// The subcommand's kind of tab (`terminal`), omitted by a bare launch
    /// and by launches from before subcommands. A string on the wire, so a
    /// kind this Brindle doesn't know reaches [`Request::asked`] by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `brindle terminal PROFILE`: a profile name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// `brindle terminal -d`, made absolute by the launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// `brindle terminal -e`: the program and its arguments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    /// `brindle agent`'s fields, with `kind` `agent`. An agent request
    /// fills none of `profile`, `cwd` and `command`, so an instance that
    /// reads only those never takes it for a terminal launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentRequest>,
    /// `--attach`: a terminal server session id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attach: Option<u32>,
    /// The launching process's working directory, where a `-e` command
    /// starts without `-d`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_dir: Option<PathBuf>,
    /// The launcher's activation token (`XDG_ACTIVATION_TOKEN`, else
    /// `DESKTOP_STARTUP_ID`), which lets the instance take focus on Wayland.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_token: Option<String>,
    /// `brindle secret set` or `rm` with the store locked, or `list` where
    /// a locked store isn't listed (Linux), with `kind` [`SECRET_KIND`]
    /// (OpenSpec change `secrets-unlock-on-request`, decision 6 and review
    /// S5), so an older Brindle refuses it by kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<SecretLine>,
}

/// The kind of a request that sets, deletes or lists secrets.
pub const SECRET_KIND: &str = "secret";

/// What an instance answers a request of the `secret` kind without its
/// `secret` fields.
const NO_SECRET_FIELDS: &str = "a secret request needs its secret fields";

/// A secret request on the line: the name as text, parsed by the instance
/// ([`Request::asked`]), and a value that is wiped when dropped and never
/// shown by `Debug` (requests are logged).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum SecretLine {
    Set { name: String, value: WireValue },
    Rm { name: String },
    /// The names, answered by [`Answer::Listed`].
    List,
}

/// A secret's value on the line: a JSON string, read into a value that
/// wipes itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireValue(SecretValue);

impl Serialize for WireValue {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.expose())
    }
}

impl<'de> Deserialize<'de> for WireValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| Self(SecretValue::new(text)))
    }
}

impl SecretLine {
    /// The line for `ask`.
    pub fn of(ask: &SecretAsk) -> Self {
        match ask {
            SecretAsk::Write(SecretRequest::Set { name, value }) => {
                Self::Set { name: name.to_string(), value: WireValue(value.clone()) }
            }
            SecretAsk::Write(SecretRequest::Remove { name }) => Self::Rm { name: name.to_string() },
            SecretAsk::List => Self::List,
        }
    }

    /// What the line asks, its name parsed as the command line parses it
    /// (`types R6`), or the usage error.
    fn request(&self) -> Result<SecretAsk, Unasked> {
        let parse = |name: &str| {
            SecretName::parse(name).map_err(|problem| Unasked::Usage(format!("the secret request's name {name:?}: {problem}")))
        };
        match self {
            Self::Set { name, value } => Ok(SecretAsk::Write(SecretRequest::Set { name: parse(name)?, value: value.0.clone() })),
            Self::Rm { name } => Ok(SecretAsk::Write(SecretRequest::Remove { name: parse(name)? })),
            Self::List => Ok(SecretAsk::List),
        }
    }
}

impl Request {
    /// The request that hands `secret` to the instance.
    pub fn secret(secret: &SecretAsk) -> Self {
        Self { kind: Some(SECRET_KIND.to_string()), secret: Some(SecretLine::of(secret)), ..Self::default() }
    }
}

/// The instance's answer once a list request `listed` its open store: the
/// names, or `error:` with why not, [`SECRETS_LOCKED`] while its secrets
/// are locked.
pub fn list_reply(listed: Result<Vec<SecretName>, StoreError>) -> Answer {
    match listed {
        Ok(names) => Answer::Listed(names),
        Err(error) => secret_reply(Err(error)),
    }
}

/// The instance's answer once a secret request was `done`: `ok`, or
/// `error:` with why not, [`SECRETS_LOCKED`] while its secrets are locked.
pub fn secret_reply(done: Result<(), StoreError>) -> Answer {
    match done {
        Ok(()) => Answer::Accepted,
        Err(StoreError::Locked) => Answer::Refused(SECRETS_LOCKED.into()),
        Err(error @ (StoreError::Unavailable(_) | StoreError::Dismissed | StoreError::Undecryptable | StoreError::Failed(_))) => {
            Answer::Refused(error.to_string())
        }
    }
}

/// How the instance's `answer` to a secret request reads to `brindle
/// secret` ([`HandedOff`]): taken, refused because its secrets are locked
/// (an older instance, which refuses the kind by name, reads the same: it
/// can't help), or refused for another reason, a usage answer (a bad name)
/// included, in its words; no answer at all is no instance.
pub fn secret_answer(answer: Result<Answer, String>) -> HandedOff {
    match answer {
        Ok(Answer::Accepted) => HandedOff::Done,
        Ok(Answer::Listed(names)) => HandedOff::Listed(names),
        Ok(Answer::Usage(why)) => HandedOff::Failed(why),
        Ok(Answer::Refused(why)) if why == SECRETS_LOCKED || why.contains(&format!("can't open {SECRET_KIND} tabs")) => {
            HandedOff::Locked
        }
        Ok(Answer::Refused(why)) => HandedOff::Failed(why),
        Err(why) => {
            log::debug!("no running Brindle took the secret request: {why}");
            HandedOff::NoInstance
        }
    }
}

/// `brindle agent [PROFILE] [-d DIR] [-p PROMPT]` in a request: the prompt
/// is always text by then (the launch read `-p -`), and the directory is
/// made absolute by the launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// `-c` or `-r` (OpenSpec change `agents-session-list` decision 8),
    /// sent under [`AGENT_CHOOSE_KIND`] so an older Brindle refuses it
    /// rather than open a new conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choose: Option<AgentChoose>,
    /// `-o`'s starting values, in the order given (OpenSpec change
    /// `agents-option-flags` decision 6), sent under [`AGENT_OPTIONS_KIND`]
    /// so an older Brindle refuses it rather than open the tab without
    /// them. Never with `choose`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<RequestOption>,
}

/// The kind of a request that continues an earlier conversation: an agent
/// request with its `choose` field.
pub const AGENT_CHOOSE_KIND: &str = "agent-choose";

/// The kind of a request that opens a new conversation with starting
/// values: an agent request with its `options` field.
pub const AGENT_OPTIONS_KIND: &str = "agent-options";

/// One starting value in an agent request, in `SPAWN_AGENT`'s JSON form
/// but this line's own type, so the line doesn't change with the client
/// protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestOption {
    pub option: String,
    pub value: RequestValue,
}

/// A starting value's value: a text, or on/off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RequestValue {
    Text { text: String },
    Flag { on: bool },
}

impl RequestOption {
    pub fn of(option: &LaunchOption) -> Self {
        let value = match option.value() {
            OptionSetting::Text(text) => RequestValue::Text { text: text.clone() },
            OptionSetting::Flag(on) => RequestValue::Flag { on: *on },
        };
        Self { option: option.option().to_string(), value }
    }

    /// The launch's value, checked again as the command line checks it
    /// (`railway R10`), or the usage error.
    fn launch(&self) -> Result<LaunchOption, String> {
        let value = match &self.value {
            RequestValue::Text { text } => OptionSetting::Text(text.clone()),
            RequestValue::Flag { on } => OptionSetting::Flag(*on),
        };
        LaunchOption::new(self.option.clone(), value)
    }
}

/// What an agent request's `choose` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentChoose {
    /// `-c`: the latest conversation.
    Last,
    /// `-r`: the list.
    List,
}

impl AgentChoose {
    pub fn of(choice: LaunchChoice) -> Self {
        match choice {
            LaunchChoice::Last => Self::Last,
            LaunchChoice::List => Self::List,
        }
    }

    fn launch(self) -> LaunchChoice {
        match self {
            Self::Last => LaunchChoice::Last,
            Self::List => LaunchChoice::List,
        }
    }
}

/// The words a launch prints when the running Brindle refused its request
/// with `why`: for a continue (`kind` [`AGENT_CHOOSE_KIND`]) or a launch
/// with starting values ([`AGENT_OPTIONS_KIND`]) refused by kind, that the
/// running Brindle is older and can't do it, with its answer; else the
/// answer itself.
pub fn refusal_text(kind: Option<&str>, why: &str) -> String {
    match kind {
        Some(AGENT_CHOOSE_KIND) if why.contains(&format!("can't open {AGENT_CHOOSE_KIND} tabs")) => {
            format!("the running Brindle is older and can't continue a conversation ({why})")
        }
        Some(AGENT_OPTIONS_KIND) if why.contains(&format!("can't open {AGENT_OPTIONS_KIND} tabs")) => {
            format!("the running Brindle is older and can't take --option values ({why})")
        }
        Some(_) | None => why.to_string(),
    }
}

impl AgentRequest {
    /// The launch the request carries, its prompt and its starting values
    /// checked again ([`FirstPrompt::new`], [`LaunchOption::new`] and
    /// [`AgentLaunch::add_option`]): a bad prompt is refused, as it always
    /// was, and a bad starting value is a usage error (OpenSpec change
    /// `agents-option-flags` decision 6).
    fn launch(&self) -> Result<AgentLaunch, Unasked> {
        let prompt = match &self.prompt {
            Some(text) => Some(PromptArg::Text(
                FirstPrompt::new(text.clone())
                    .map_err(|why| Unasked::Refused(format!("the agent request's prompt: {why}")))?,
            )),
            None => None,
        };
        let choose = self.choose.map(AgentChoose::launch);
        if choose.is_some() && !self.options.is_empty() {
            return Err(Unasked::Usage("the agent request's -o values can't go with a continue".into()));
        }
        let mut launch = AgentLaunch { profile: self.profile.clone(), cwd: self.cwd.clone(), prompt, choose, ..Default::default() };
        for option in &self.options {
            option
                .launch()
                .and_then(|option| launch.add_option(option))
                .map_err(|why| Unasked::Usage(format!("the agent request's {why}")))?;
        }
        Ok(launch)
    }
}

impl Request {
    pub fn encode(&self) -> String {
        let mut line = serde_json::to_string(self).expect("a request always serializes");
        line.push('\n');
        line
    }

    pub fn decode(line: &str) -> Result<Self, String> {
        serde_json::from_str(line.trim_end()).map_err(|e| format!("bad request: {e}"))
    }

    /// What the request asks for, from this version's launches and older
    /// and newer ones: `attach` wins (an older launch may send it with a
    /// profile); the `terminal` kind, or no kind with a profile, directory
    /// or command (an older launch), is a terminal tab; the `agent` kind
    /// (or a continue's, or a launch's with starting values), with its
    /// `agent` fields, an agent tab; no kind and none of those only raises;
    /// any other kind is refused by name.
    pub fn asked(&self) -> Result<Forward, Unasked> {
        if let Some(session) = self.attach {
            return Ok(Forward::Attach(session));
        }
        let terminal = || {
            Forward::Terminal(TerminalLaunch {
                profile: self.profile.clone(),
                cwd: self.cwd.clone(),
                command: self.command.as_deref().and_then(Command::from_argv),
            })
        };
        match self.kind.as_deref() {
            Some(kind) if kind == TabKind::Terminal.word() => Ok(terminal()),
            // This version reads a continue as an agent request with its
            // choice.
            Some(kind) if kind == TabKind::Agent.word() || kind == AGENT_CHOOSE_KIND || kind == AGENT_OPTIONS_KIND => {
                match &self.agent {
                    Some(agent) => agent.launch().map(Forward::Agent),
                    None => Err(Unasked::Refused(NO_AGENT_FIELDS.into())),
                }
            }
            Some(SECRET_KIND) => match &self.secret {
                Some(secret) => secret.request().map(Forward::Secret),
                None => Err(Unasked::Refused(NO_SECRET_FIELDS.into())),
            },
            Some(kind) => Err(Unasked::Refused(format!(
                "this Brindle ({}) can't open {kind} tabs; quit it and launch again",
                env!("CARGO_PKG_VERSION")
            ))),
            None if self.profile.is_some() || self.cwd.is_some() || self.command.is_some() => Ok(terminal()),
            None => Ok(Forward::Raise),
        }
    }
}

/// Why a request opens nothing ([`Request::asked`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unasked {
    /// It asks for something this Brindle can't open: the launch exits 1.
    Refused(String),
    /// Its values are ones the command line refuses (a starting value):
    /// the launch exits 2, as for any usage error.
    Usage(String),
}

impl std::fmt::Display for Unasked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(why) | Self::Usage(why) => f.write_str(why),
        }
    }
}

/// What a later launch's request opens ([`Request::asked`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forward {
    /// Nothing: a plain launch raises the window.
    Raise,
    /// A terminal tab.
    Terminal(TerminalLaunch),
    /// An agent tab; its prompt, if any, is [`PromptArg::Text`].
    Agent(AgentLaunch),
    /// `--attach`: a tab on that detached session.
    Attach(u32),
    /// `brindle secret set`, `rm` or `list`, carried out only while secrets
    /// are unlocked; nothing opens and the window isn't raised.
    Secret(SecretAsk),
}

/// The instance's answer to one request, one line: `ok`, `names: …`,
/// `error: TEXT` or `usage: TEXT`. A launch before `usage:` existed reads
/// that line as an error, prints it and exits 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The instance took the request.
    Accepted,
    /// It listed its secrets' names for `brindle secret list`, separated by
    /// spaces, which no name holds.
    Listed(Vec<SecretName>),
    /// It didn't, for this reason; the launch exits 1.
    Refused(String),
    /// The launch's arguments are wrong for this instance (an unknown
    /// profile); the launch exits 2, as for any usage error.
    Usage(String),
}

impl Answer {
    /// The answer's line.
    pub fn line(&self) -> String {
        match self {
            Self::Accepted => "ok\n".to_string(),
            Self::Listed(names) => {
                format!("names:{}\n", names.iter().map(|name| format!(" {}", name.as_str())).collect::<String>())
            }
            Self::Refused(why) => format!("error: {}\n", why.replace('\n', " ")),
            Self::Usage(why) => format!("usage: {}\n", why.replace('\n', " ")),
        }
    }
}

/// Whether the encoded request `line`, its line end included, is within
/// what a running Brindle reads; else why not.
pub fn fits(line: &str) -> Result<(), String> {
    if line.len() as u64 <= MAX_REQUEST {
        Ok(())
    } else {
        Err(format!("the launch is {} bytes, over the 1 MiB a running Brindle takes", line.len()))
    }
}

/// The activation token a launch was started with, from the values of
/// `XDG_ACTIVATION_TOKEN` and `DESKTOP_STARTUP_ID`: the first that is set
/// and not empty.
pub fn launch_token(xdg: Option<String>, startup_id: Option<String>) -> Option<String> {
    [xdg, startup_id].into_iter().flatten().find(|token| !token.is_empty())
}

/// FNV-1a, so every Brindle version names the same directory's socket the
/// same way (std's hasher may change between Rust releases).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The instance's name for `state_dir`.
pub fn name(state_dir: &Path) -> String {
    format!("brindle-instance-{:016x}", fnv1a(state_dir.as_os_str().as_encoded_bytes()))
}

/// The instance's socket on Unix: `<name>.sock` in `runtime_dir`
/// (`$XDG_RUNTIME_DIR`, unset when empty), else in `brindle/run` under
/// `cache_dir`, else under `temp_dir`.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn socket_path_in(
    runtime_dir: Option<OsString>,
    cache_dir: Option<PathBuf>,
    temp_dir: PathBuf,
    state_dir: &Path,
) -> PathBuf {
    let dir = runtime_dir
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| cache_dir.unwrap_or(temp_dir).join("brindle/run"));
    dir.join(format!("{}.sock", name(state_dir)))
}

/// The instance's pipe on Windows: `\\.\pipe\<name>-<user>`, where each
/// character of `user` (`%USERNAME%`) that isn't an ASCII letter or digit
/// becomes `_`, and a missing user leaves that part empty.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn pipe_name_for(user: Option<String>, state_dir: &Path) -> String {
    let user: String =
        user.unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!(r"\\.\pipe\{}-{user}", name(state_dir))
}

/// Writes `reply` as the answer to one request.
fn answer(mut stream: impl Write, reply: &Answer) -> io::Result<()> {
    stream.write_all(reply.line().as_bytes())?;
    stream.flush()
}

/// Reads one request line from `stream`: a line cut off at
/// [`MAX_REQUEST`] is refused as over the limit, not as malformed.
fn read_request(stream: impl Read) -> Result<Request, String> {
    let mut line = Vec::new();
    BufReader::new(stream.take(MAX_REQUEST))
        .read_until(b'\n', &mut line)
        .map_err(|e| format!("reading the request: {e}"))?;
    if line.len() as u64 == MAX_REQUEST && line.last() != Some(&b'\n') {
        return Err("the request is over the 1 MiB limit".into());
    }
    let line = String::from_utf8(line).map_err(|e| format!("bad request: {e}"))?;
    Request::decode(&line)
}

/// Sends `request` over `stream` and reads the answer; `Err` when the
/// exchange itself failed.
fn exchange(mut stream: impl Read + Write, request: &Request) -> Result<Answer, String> {
    stream.write_all(request.encode().as_bytes()).map_err(|e| format!("sending the request: {e}"))?;
    stream.flush().map_err(|e| format!("sending the request: {e}"))?;
    let mut line = String::new();
    BufReader::new(stream.take(MAX_REQUEST)).read_line(&mut line).map_err(|e| format!("waiting for an answer: {e}"))?;
    Ok(parse_answer(&line))
}

fn parse_answer(line: &str) -> Answer {
    match line.trim_end() {
        "ok" => Answer::Accepted,
        "" => Answer::Refused("the running Brindle closed the connection without answering".into()),
        other => {
            if let Some(names) = other.strip_prefix("names:") {
                return match names.split_whitespace().map(SecretName::parse).collect::<Result<Vec<_>, _>>() {
                    Ok(names) => Answer::Listed(names),
                    Err(problem) => Answer::Refused(format!("the running Brindle listed a name that isn't one: {problem}")),
                };
            }
            match other.strip_prefix("usage: ") {
                Some(why) => Answer::Usage(why.to_string()),
                None => Answer::Refused(other.strip_prefix("error: ").unwrap_or(other).to_string()),
            }
        }
    }
}

/// What a launch says when it won't hand its request to whatever serves
/// `address` (the instance's socket or pipe), and `why`: nothing was sent.
/// A request names the launch's command, its directory and its activation
/// token, which are only for this user's own Brindle.
fn not_sent(address: &str, why: impl std::fmt::Display) -> String {
    format!("not sending the launch to {address}: {why}")
}

/// Whether the instance a launch reached on a Unix socket is this user's:
/// `own` is the launch's effective uid, and `peer` the uid serving the
/// socket (`SO_PEERCRED`), or why it can't be told, which refuses it too.
/// The `Err` says why not.
#[cfg_attr(not(unix), allow(dead_code))]
fn same_user(own: u32, peer: io::Result<u32>) -> Result<(), String> {
    match peer {
        Ok(peer) if peer == own => Ok(()),
        Ok(peer) => Err(format!("it is served by another user (uid {peer}, not {own})")),
        Err(error) => Err(format!("the user serving it can't be told: {error}")),
    }
}

/// Handles one request on the listener's thread, returning once the
/// instance has taken it (or refused it).
pub type Handler = Box<dyn Fn(Request) -> Answer + Send + 'static>;

/// The answer to one request read from a stream: the handler's, or a
/// refusal of a request that couldn't be read.
fn reply_to(read: Result<Request, String>, handler: &Handler) -> Answer {
    match read {
        Ok(request) => {
            log::info!("a launch asked for {request:?}");
            handler(request)
        }
        Err(why) => Answer::Refused(why),
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};

    /// `$XDG_RUNTIME_DIR/<name>.sock`, else under `~/.cache/brindle/run`
    /// ([`socket_path_in`]).
    pub fn socket_path(state_dir: &Path) -> PathBuf {
        socket_path_in(std::env::var_os("XDG_RUNTIME_DIR"), dirs::cache_dir(), std::env::temp_dir(), state_dir)
    }

    pub fn listen(state_dir: &Path, handler: Handler) -> io::Result<PathBuf> {
        listen_at(socket_path(state_dir), handler)
    }

    /// [`listen`] on the socket at `path`.
    pub(super) fn listen_at(path: PathBuf, handler: Handler) -> io::Result<PathBuf> {
        if let Some(dir) = path.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        // The caller holds the session lock, so a socket left here belongs to
        // an instance that is gone.
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let uid = unsafe { libc::getuid() };
        std::thread::Builder::new().name("instance".into()).spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => serve(stream, uid, &handler),
                    Err(e) => log::warn!("instance socket: {e}"),
                }
            }
        })?;
        Ok(path)
    }

    fn serve(stream: UnixStream, uid: u32, handler: &Handler) {
        match peer_uid(&stream) {
            Ok(peer) if peer == uid => {}
            Ok(peer) => {
                log::warn!("refused an instance request from uid {peer}");
                return;
            }
            Err(e) => {
                log::warn!("refused an instance request whose user can't be told: {e}");
                return;
            }
        }
        stream.set_read_timeout(Some(FORWARD_LIMIT)).ok();
        stream.set_write_timeout(Some(FORWARD_LIMIT)).ok();
        let reply = reply_to(read_request(&stream), handler);
        if let Err(e) = answer(&stream, &reply) {
            log::warn!("answering a launch: {e}");
        }
    }

    /// The uid at the other end of `stream` (`SO_PEERCRED`): for a client,
    /// the user whose process listens on the socket.
    pub(super) fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
        #[cfg(target_os = "linux")]
        {
            let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
            let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            // SAFETY: `cred` and `len` are valid for the call.
            let result = unsafe {
                libc::getsockopt(
                    stream.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_PEERCRED,
                    (&mut cred as *mut libc::ucred).cast(),
                    &mut len,
                )
            };
            if result == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(cred.uid)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let (mut uid, mut gid) = (0, 0);
            // SAFETY: plain out parameters.
            if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(uid)
        }
    }

    /// Sends `request` to the instance and returns its answer; `Err` when it
    /// couldn't be reached or the exchange failed.
    pub fn forward(state_dir: &Path, request: &Request) -> Result<Answer, String> {
        forward_to(&socket_path(state_dir), request)
    }

    /// [`forward`] to the socket at `path`. Before anything is sent, the
    /// socket must be served by this user ([`same_user`]): the instance
    /// checks who connects, and the launch checks who it connected to.
    pub(super) fn forward_to(path: &Path, request: &Request) -> Result<Answer, String> {
        let deadline = Instant::now() + FORWARD_LIMIT;
        let stream = loop {
            match UnixStream::connect(path) {
                Ok(stream) => break stream,
                // The instance may still be starting: it takes the lock before
                // it binds.
                Err(e) if Instant::now() < deadline => {
                    log::debug!("connecting to {}: {e}", path.display());
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(format!("could not reach the running Brindle at {}: {e}", path.display())),
            }
        };
        // SAFETY: takes no argument and can't fail.
        let own = unsafe { libc::geteuid() };
        same_user(own, peer_uid(&stream)).map_err(|why| not_sent(&path.display().to_string(), why))?;
        let left = deadline.saturating_duration_since(Instant::now()).max(Duration::from_secs(1));
        stream.set_read_timeout(Some(left)).ok();
        stream.set_write_timeout(Some(left)).ok();
        exchange(&stream, request)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::fs::File;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    use windows::core::HSTRING;

    use brindle_remote_protocol::win;

    /// `\\.\pipe\<name>-<user>` ([`pipe_name_for`]). The pipe's default
    /// security lets only its owner (and administrators) write to it.
    pub fn pipe_name(state_dir: &Path) -> String {
        pipe_name_for(std::env::var("USERNAME").ok(), state_dir)
    }

    fn create(name: &HSTRING, first: bool) -> io::Result<File> {
        let mut mode = PIPE_ACCESS_DUPLEX;
        if first {
            // Fails when another process already made this pipe.
            mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        // SAFETY: plain arguments; the handle is owned by the File below.
        let handle = unsafe {
            CreateNamedPipeW(
                name,
                mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a fresh handle nothing else owns.
        Ok(unsafe { File::from_raw_handle(handle.0) })
    }

    pub fn listen(state_dir: &Path, handler: Handler) -> io::Result<PathBuf> {
        let name = pipe_name(state_dir);
        let wide = HSTRING::from(name.as_str());
        let mut next = Some(create(&wide, true)?);
        std::thread::Builder::new().name("instance".into()).spawn(move || {
            loop {
                let pipe = match next.take().map(Ok).unwrap_or_else(|| create(&wide, false)) {
                    Ok(pipe) => pipe,
                    Err(e) => {
                        log::warn!("instance pipe: {e}");
                        return;
                    }
                };
                // SAFETY: the pipe handle is live.
                match unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
                    Ok(()) => {}
                    Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => {}
                    Err(e) => {
                        log::warn!("instance pipe: {e}");
                        continue;
                    }
                }
                let reply = reply_to(read_request(&pipe), &handler);
                // Closing a pipe drops what the client hasn't read yet, so
                // wait until it has (FlushFileBuffers).
                if let Err(e) = answer(&pipe, &reply).and_then(|()| pipe.sync_all()) {
                    log::warn!("answering a launch: {e}");
                }
            }
        })?;
        Ok(PathBuf::from(name))
    }

    /// Sends `request` to the instance's pipe. The pipe is opened so that
    /// its server can identify this launch but not act as it
    /// (`SECURITY_IDENTIFICATION`), and before anything is sent its server
    /// must run as this user at this integrity level
    /// ([`win::check_server`]): a pipe of that name made by another
    /// process, or by this user's Brindle at another level, gets nothing.
    /// `Err` when it couldn't be reached or the exchange failed.
    pub fn forward(state_dir: &Path, request: &Request) -> Result<Answer, String> {
        let name = pipe_name(state_dir);
        let deadline = Instant::now() + FORWARD_LIMIT;
        let pipe = loop {
            let opened = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0)
                .open(&name);
            match opened {
                Ok(pipe) => break pipe,
                Err(e) if Instant::now() < deadline => {
                    log::debug!("connecting to {name}: {e}");
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(format!("could not reach the running Brindle at {name}: {e}")),
            }
        };
        win::check_server(&pipe).map_err(|why| not_sent(&name, why))?;
        // Windows lets a process take the foreground only when the one that
        // has it allows it: this launch has it, so it lets the instance,
        // once it is known to be this user's own.
        let mut pid = 0;
        // SAFETY: the pipe handle is live and `pid` is a plain out parameter.
        if unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.is_ok() {
            // SAFETY: plain argument.
            if let Err(e) = unsafe { AllowSetForegroundWindow(pid) } {
                log::debug!("AllowSetForegroundWindow({pid}): {e}");
            }
        }
        exchange(&pipe, request)
    }
}

pub use imp::{forward, listen};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_as_one_line() {
        let request = Request {
            kind: Some("terminal".into()),
            profile: Some("work".into()),
            cwd: Some("/srv".into()),
            command: Some(vec!["htop".into(), "-d".into(), "10".into()]),
            agent: Some(AgentRequest {
                profile: Some("Fake".into()),
                cwd: Some("/src".into()),
                prompt: Some("hi".into()),
                choose: Some(AgentChoose::Last),
                options: vec![RequestOption { option: "mode".into(), value: RequestValue::Text { text: "plan".into() } }],
            }),
            attach: Some(7),
            launch_dir: Some("/home/u".into()),
            activation_token: Some("tok".into()),
            secret: Some(SecretLine::Rm { name: "openai".into() }),
        };
        let line = request.encode();
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1, "{line:?}");
        assert_eq!(Request::decode(&line), Ok(request));
        // A plain launch is an empty object, and unknown fields are ignored.
        assert_eq!(Request::default().encode(), "{}\n");
        assert_eq!(Request::decode("{\"future\": 1}\n"), Ok(Request::default()));
        assert!(Request::decode("nope").is_err());
    }

    fn secret_name(text: &str) -> SecretName {
        SecretName::parse(text).unwrap()
    }

    /// `secrets-unlock-on-request` 1.2: a secret request goes as one line,
    /// pinned (`process R6`), and comes back as the same request; its name
    /// is parsed at the instance, a bad one being a usage error; one with
    /// no secret fields is refused.
    #[test]
    fn secret_requests_round_trip_and_parse_their_name() {
        let set = SecretAsk::Write(SecretRequest::Set { name: secret_name("openai"), value: SecretValue::new("sk-1".into()) });
        let line = Request::secret(&set).encode();
        assert_eq!(line, "{\"kind\":\"secret\",\"secret\":{\"op\":\"set\",\"name\":\"openai\",\"value\":\"sk-1\"}}\n");
        assert_eq!(Request::decode(&line).unwrap().asked(), Ok(Forward::Secret(set)));
        let rm = SecretAsk::Write(SecretRequest::Remove { name: secret_name("github") });
        let line = Request::secret(&rm).encode();
        assert_eq!(line, "{\"kind\":\"secret\",\"secret\":{\"op\":\"rm\",\"name\":\"github\"}}\n");
        assert_eq!(Request::decode(&line).unwrap().asked(), Ok(Forward::Secret(rm)));
        // Review S5: `list`, where a locked store isn't listed.
        let line = Request::secret(&SecretAsk::List).encode();
        assert_eq!(line, "{\"kind\":\"secret\",\"secret\":{\"op\":\"list\"}}\n");
        assert_eq!(Request::decode(&line).unwrap().asked(), Ok(Forward::Secret(SecretAsk::List)));
        let bad = Request::decode("{\"kind\":\"secret\",\"secret\":{\"op\":\"rm\",\"name\":\"my key\"}}").unwrap();
        assert!(matches!(bad.asked(), Err(Unasked::Usage(why)) if why.contains("my key")));
        let bare = Request { kind: Some(SECRET_KIND.into()), ..Default::default() };
        assert_eq!(bare.asked(), Err(Unasked::Refused(NO_SECRET_FIELDS.into())));
    }

    /// Requests are logged: neither the request nor what it asks for shows
    /// the value.
    #[test]
    fn a_secret_requests_debug_shows_no_value() {
        let set = SecretAsk::Write(SecretRequest::Set { name: secret_name("openai"), value: SecretValue::new("sk-hidden".into()) });
        let request = Request::secret(&set);
        for shown in [format!("{request:?}"), format!("{:?}", request.asked())] {
            assert!(shown.contains("openai") && !shown.contains("sk-hidden"), "{shown}");
        }
    }

    /// How `brindle secret` reads the instance's answer: taken; locked,
    /// from this version or as an older one's refusal by kind or usage
    /// line; another refusal; no instance.
    #[test]
    fn a_secret_answer_reads_as_done_locked_failed_or_no_instance() {
        assert_eq!(secret_answer(Ok(Answer::Accepted)), HandedOff::Done);
        assert_eq!(secret_answer(Ok(Answer::Refused(SECRETS_LOCKED.into()))), HandedOff::Locked);
        let older = "this Brindle (0.9.0) can't open secret tabs; quit it and launch again";
        assert_eq!(secret_answer(Ok(Answer::Refused(older.into()))), HandedOff::Locked);
        let bad_name = "the secret request's name \"my key\": bad";
        assert_eq!(secret_answer(Ok(Answer::Usage(bad_name.into()))), HandedOff::Failed(bad_name.into()), "N2: in its words");
        assert_eq!(secret_answer(Ok(Answer::Refused("bus".into()))), HandedOff::Failed("bus".into()));
        assert_eq!(secret_answer(Err("could not reach".into())), HandedOff::NoInstance);
        // This version's refusal, through its line.
        assert_eq!(secret_answer(Ok(parse_answer(&secret_reply(Err(StoreError::Locked)).line()))), HandedOff::Locked);
        assert_eq!(secret_reply(Err(StoreError::Locked)).line(), "error: secrets are locked; unlock them in Brindle\n");
        assert_eq!(secret_reply(Ok(())), Answer::Accepted);
        assert!(matches!(secret_reply(Err(StoreError::Failed("bus".into()))), Answer::Refused(why) if why == "bus"));
    }

    /// Review S5: a list's answer is one line of names, which reads back as
    /// the same names; an empty list too. While locked it is the same
    /// refusal as a write's.
    #[test]
    fn a_list_answer_carries_the_names_on_one_line() {
        let names = vec![secret_name("github"), secret_name("openai")];
        let line = list_reply(Ok(names.clone())).line();
        assert_eq!(line, "names: github openai\n");
        assert_eq!(secret_answer(Ok(parse_answer(&line))), HandedOff::Listed(names));
        let none = list_reply(Ok(Vec::new())).line();
        assert_eq!(none, "names:\n");
        assert_eq!(secret_answer(Ok(parse_answer(&none))), HandedOff::Listed(Vec::new()));
        let locked = list_reply(Err(StoreError::Locked)).line();
        assert_eq!(secret_answer(Ok(parse_answer(&locked))), HandedOff::Locked);
        assert!(matches!(parse_answer("names: b@d"), Answer::Refused(_)), "a bad name isn't passed on");
    }

    #[test]
    fn the_launch_token_is_the_first_one_set() {
        let some = |token: &str| Some(token.to_string());
        assert_eq!(launch_token(some("xdg"), some("startup")), some("xdg"));
        assert_eq!(launch_token(None, some("startup")), some("startup"));
        // An empty one counts as unset.
        assert_eq!(launch_token(some(""), some("startup")), some("startup"));
        assert_eq!(launch_token(some("xdg"), some("")), some("xdg"));
        assert_eq!(launch_token(some(""), some("")), None);
        assert_eq!(launch_token(None, None), None);
    }

    /// `process R6`: this version's request lines, byte for byte.
    #[test]
    fn this_versions_requests_are_pinned() {
        assert_eq!(Request::default().encode(), "{}\n", "a bare launch");
        assert_eq!(Request { kind: Some("terminal".into()), ..Default::default() }.encode(), "{\"kind\":\"terminal\"}\n");
        let launch = Request {
            kind: Some("terminal".into()),
            profile: Some("Work".into()),
            cwd: Some("/srv".into()),
            command: Some(vec!["htop".into()]),
            launch_dir: Some("/srv".into()),
            ..Default::default()
        };
        assert_eq!(
            launch.encode(),
            "{\"kind\":\"terminal\",\"profile\":\"Work\",\"cwd\":\"/srv\",\"command\":[\"htop\"],\"launch_dir\":\"/srv\"}\n",
            "brindle terminal Work -d /srv -e htop, launched in /srv"
        );
    }

    /// `process R6`: the lines launches from before subcommands send keep
    /// opening what they asked for.
    #[test]
    fn older_requests_keep_decoding() {
        let asked = |line: &str| Request::decode(line).map_err(Unasked::Refused).and_then(|request| request.asked());
        let terminal = |profile: Option<&str>, cwd: Option<&str>, command: Option<&str>| {
            Ok(Forward::Terminal(TerminalLaunch {
                profile: profile.map(Into::into),
                cwd: cwd.map(Into::into),
                command: command.map(|program| Command { program: program.into(), args: Vec::new() }),
            }))
        };
        assert_eq!(asked("{\"profile\":\"work\"}\n"), terminal(Some("work"), None, None));
        assert_eq!(
            asked("{\"cwd\":\"/srv\",\"command\":[\"htop\"],\"launch_dir\":\"/srv\"}\n"),
            terminal(None, Some("/srv"), Some("htop"))
        );
        assert_eq!(asked("{\"attach\":7,\"profile\":\"x\"}\n"), Ok(Forward::Attach(7)), "attach wins");
        assert_eq!(asked("{}\n"), Ok(Forward::Raise));
        assert_eq!(asked("{\"launch_dir\":\"/home/u\"}\n"), Ok(Forward::Raise));
        assert_eq!(asked("{\"kind\":\"terminal\"}\n"), terminal(None, None, None), "brindle terminal alone");
        assert_eq!(asked("{\"future\":1,\"profile\":\"w\"}\n"), terminal(Some("w"), None, None), "unknown fields are ignored");
    }

    #[test]
    fn a_kind_this_brindle_cant_open_is_refused_by_name() {
        let refused = Request::decode("{\"kind\":\"chat\",\"chat\":{}}\n").map(|request| request.asked());
        let Ok(Err(Unasked::Refused(why))) = refused else { panic!("{refused:?}") };
        assert!(why.contains("can't open chat tabs") && why.contains(env!("CARGO_PKG_VERSION")), "{why}");
    }

    fn agent_launch(profile: Option<&str>, cwd: Option<&str>, prompt: Option<&str>) -> Result<Forward, Unasked> {
        Ok(Forward::Agent(AgentLaunch {
            profile: profile.map(Into::into),
            cwd: cwd.map(Into::into),
            prompt: prompt.map(|text| PromptArg::Text(FirstPrompt::new(text.into()).unwrap())),
            ..Default::default()
        }))
    }

    /// `agents-session-list` 6.1: a continue's line, byte for byte, under
    /// its own kind; this version reads it as an agent request with its
    /// choice; an older one's refusal of the kind is worded for the launch.
    #[test]
    fn a_continue_goes_under_its_own_kind() {
        let request = |choose| Request {
            kind: Some(AGENT_CHOOSE_KIND.into()),
            agent: Some(AgentRequest { profile: Some("Fake".into()), choose: Some(choose), ..Default::default() }),
            ..Default::default()
        };
        let line = "{\"kind\":\"agent-choose\",\"agent\":{\"profile\":\"Fake\",\"choose\":\"last\"}}\n";
        assert_eq!(request(AgentChoose::Last).encode(), line);
        assert_eq!(Request::decode(line), Ok(request(AgentChoose::Last)));
        let launch = |choose| {
            Ok(Forward::Agent(AgentLaunch { profile: Some("Fake".into()), choose: Some(choose), ..Default::default() }))
        };
        assert_eq!(request(AgentChoose::Last).asked(), launch(LaunchChoice::Last));
        assert_eq!(request(AgentChoose::List).asked(), launch(LaunchChoice::List));
        assert!(request(AgentChoose::List).encode().contains("\"choose\":\"list\""));
        assert_eq!(AgentChoose::of(LaunchChoice::List), AgentChoose::List);

        // An older Brindle refuses the kind by name.
        let older = "this Brindle (0.40.0) can't open agent-choose tabs; quit it and launch again";
        assert_eq!(
            refusal_text(Some(AGENT_CHOOSE_KIND), older),
            format!("the running Brindle is older and can't continue a conversation ({older})")
        );
        assert_eq!(refusal_text(Some("agent"), "Brindle is quitting"), "Brindle is quitting");
        assert_eq!(refusal_text(Some(AGENT_CHOOSE_KIND), "Brindle is quitting"), "Brindle is quitting");
    }

    /// `agents-option-flags` 2.6: a launch with starting values, byte for
    /// byte, under its own kind; this version reads it as an agent request
    /// with them, checked again; an older one's refusal of the kind is
    /// worded for the launch.
    #[test]
    fn a_launch_with_starting_values_goes_under_its_own_kind() {
        let parsed = |text: &str| crate::parse_launch_option(text).expect("a value");
        let mut launch = AgentLaunch { profile: Some("Fake".into()), ..Default::default() };
        launch.add_option(parsed("mode=plan")).unwrap();
        launch.add_option(parsed("fast=true")).unwrap();
        let request = Request {
            kind: Some(AGENT_OPTIONS_KIND.into()),
            agent: Some(AgentRequest {
                profile: Some("Fake".into()),
                options: launch.options().iter().map(RequestOption::of).collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let line = "{\"kind\":\"agent-options\",\"agent\":{\"profile\":\"Fake\",\"options\":[\
                    {\"option\":\"mode\",\"value\":{\"kind\":\"text\",\"text\":\"plan\"}},\
                    {\"option\":\"fast\",\"value\":{\"kind\":\"flag\",\"on\":true}}]}}\n";
        assert_eq!(request.encode(), line);
        assert_eq!(Request::decode(line), Ok(request.clone()));
        assert_eq!(request.asked(), Ok(Forward::Agent(launch)));

        // A request without them is what it always was.
        let plain = Request {
            kind: Some("agent".into()),
            agent: Some(AgentRequest { profile: Some("Fake".into()), ..Default::default() }),
            ..Default::default()
        };
        assert_eq!(plain.encode(), "{\"kind\":\"agent\",\"agent\":{\"profile\":\"Fake\"}}\n");

        // An older Brindle refuses the kind by name.
        let older = "this Brindle (0.40.0) can't open agent-options tabs; quit it and launch again";
        assert_eq!(
            refusal_text(Some(AGENT_OPTIONS_KIND), older),
            format!("the running Brindle is older and can't take --option values ({older})")
        );
        assert_eq!(refusal_text(Some(AGENT_OPTIONS_KIND), "Brindle is quitting"), "Brindle is quitting");
    }

    /// `agents-option-flags` decision 6: what the command line refuses,
    /// another program writing the socket can't pass: a usage error.
    #[test]
    fn a_bad_starting_value_in_a_request_is_a_usage_error() {
        let asked = |options: &str, choose: &str| {
            let line = format!("{{\"kind\":\"agent-options\",\"agent\":{{{choose}\"options\":[{options}]}}}}\n");
            Request::decode(&line).expect("a request").asked()
        };
        let text = |key: &str, text: &str| format!("{{\"option\":\"{key}\",\"value\":{{\"kind\":\"text\",\"text\":\"{text}\"}}}}");
        let usage = |why: &str| Err(Unasked::Usage(format!("the agent request's {why}")));
        assert_eq!(asked(&text("", "plan"), ""), usage("-o: the key is empty"));
        assert_eq!(asked(&text("mode", ""), ""), usage("-o: mode has no value"));
        assert_eq!(asked(&text("mode", "pl\\u001ban"), ""), usage("-o has a key or value holding a control character"));
        assert_eq!(asked(&text("mode", &"p".repeat(1025)), ""), usage("-o has a key or value over 1 KiB"));
        let twice = format!("{},{}", text("mode", "plan"), text("MODE", "ask"));
        assert_eq!(asked(&twice, ""), usage("-o MODE was given twice"));
        let many: Vec<String> = (0..33).map(|n| text(&format!("k{n}"), "v")).collect();
        assert_eq!(asked(&many.join(","), ""), usage("brindle agent takes at most 32 -o values"));
        assert_eq!(
            asked(&text("mode", "plan"), "\"choose\":\"last\","),
            Err(Unasked::Usage("the agent request's -o values can't go with a continue".into()))
        );
    }

    /// `process R6`: an agent request's line, byte for byte, with each
    /// field and with none, and what it decodes to.
    #[test]
    fn agent_requests_are_pinned() {
        let full = Request {
            kind: Some("agent".into()),
            agent: Some(AgentRequest {
                profile: Some("Fake".into()),
                cwd: Some("/src".into()),
                prompt: Some("run the tests".into()),
                ..Default::default()
            }),
            launch_dir: Some("/home/u/src".into()),
            ..Default::default()
        };
        let line = "{\"kind\":\"agent\",\"agent\":{\"profile\":\"Fake\",\"cwd\":\"/src\",\"prompt\":\"run the tests\"},\
                    \"launch_dir\":\"/home/u/src\"}\n";
        assert_eq!(full.encode(), line, "brindle agent Fake -d /src -p 'run the tests', launched in /home/u/src");
        assert_eq!(Request::decode(line), Ok(full.clone()));
        assert_eq!(full.asked(), agent_launch(Some("Fake"), Some("/src"), Some("run the tests")));
        let bare = Request { kind: Some("agent".into()), agent: Some(AgentRequest::default()), ..Default::default() };
        assert_eq!(bare.encode(), "{\"kind\":\"agent\",\"agent\":{}}\n", "brindle agent alone");
        assert_eq!(bare.asked(), agent_launch(None, None, None));
        let asked = |line: &str| Request::decode(line).map_err(Unasked::Refused).and_then(|request| request.asked());
        assert_eq!(asked("{\"kind\":\"agent\",\"agent\":{\"profile\":\"F\"}}\n"), agent_launch(Some("F"), None, None));
        assert_eq!(asked("{\"kind\":\"agent\",\"agent\":{\"prompt\":\"hi\"}}\n"), agent_launch(None, None, Some("hi")));
        assert_eq!(asked("{\"kind\":\"agent\",\"agent\":{\"cwd\":\"/srv\"}}\n"), agent_launch(None, Some("/srv"), None));
        assert_eq!(
            asked("{\"kind\":\"agent\",\"agent\":{\"profile\":\"F\",\"future\":1}}\n"),
            agent_launch(Some("F"), None, None),
            "unknown fields inside the agent fields are ignored"
        );
    }

    #[test]
    fn an_agent_request_without_its_fields_or_with_a_bad_prompt_is_refused() {
        let asked = |line: &str| Request::decode(line).map_err(Unasked::Refused).and_then(|request| request.asked());
        let refused = |why: &str| Err(Unasked::Refused(why.into()));
        assert_eq!(asked("{\"kind\":\"agent\"}\n"), refused("an agent request needs its agent fields"));
        assert_eq!(
            asked("{\"kind\":\"agent\",\"profile\":\"Fake\"}\n"),
            refused("an agent request needs its agent fields"),
            "the terminal fields don't stand in for them"
        );
        assert_eq!(
            asked("{\"kind\":\"agent\",\"agent\":{\"prompt\":\" \"}}\n"),
            refused("the agent request's prompt: the prompt is blank")
        );
        assert_eq!(
            asked("{\"attach\":7,\"kind\":\"agent\"}\n"),
            Ok(Forward::Attach(7)),
            "attach wins, as for any request"
        );
    }

    /// An agent request goes through `fits`, the one size check: 256 KiB
    /// of ordinary text fits; 256 KiB of control characters, each escaped
    /// as six bytes, doesn't, and is refused before connecting.
    #[test]
    fn an_agent_requests_size_is_checked_by_fits() {
        let with_prompt = |prompt: String| Request {
            kind: Some("agent".into()),
            agent: Some(AgentRequest { profile: Some("Fake".into()), prompt: Some(prompt), ..Default::default() }),
            launch_dir: Some("/home/u".into()),
            ..Default::default()
        };
        let plain = with_prompt("x".repeat(crate::PROMPT_LIMIT));
        assert_eq!(fits(&plain.encode()), Ok(()));
        assert_eq!(Request::decode(&plain.encode()).map(|r| r.asked().is_ok()), Ok(true));
        let controls = with_prompt("\u{1}".repeat(crate::PROMPT_LIMIT));
        assert!(FirstPrompt::new("\u{1}".repeat(crate::PROMPT_LIMIT)).is_ok(), "a prompt the launch took");
        assert_eq!(controls.agent.as_ref().and_then(|a| a.prompt.as_ref()).map(String::len), Some(crate::PROMPT_LIMIT));
        let line = controls.encode();
        assert!(line.len() > 1 << 20, "{} bytes", line.len());
        let why = fits(&line).unwrap_err();
        assert!(why.contains("over the 1 MiB a running Brindle takes"), "{why}");
    }

    /// `process R6`: the three answer lines, written and read back.
    #[test]
    fn answers_round_trip() {
        let written = |reply: &Answer| {
            let mut out = Vec::new();
            answer(&mut out, reply).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert_eq!(written(&Answer::Accepted), "ok\n");
        assert_eq!(written(&Answer::Refused("x".into())), "error: x\n");
        assert_eq!(written(&Answer::Usage("x".into())), "usage: x\n");
        assert_eq!(written(&Answer::Refused("two\nlines".into())), "error: two lines\n");
        for reply in [Answer::Accepted, Answer::Refused("no window".into()), Answer::Usage("no profile".into())] {
            assert_eq!(parse_answer(&written(&reply)), reply);
        }
        assert!(matches!(parse_answer(""), Answer::Refused(_)), "a closed connection");
        assert_eq!(parse_answer("something else\n"), Answer::Refused("something else".into()));
    }

    #[test]
    fn a_request_fits_up_to_one_mib() {
        let limit = MAX_REQUEST as usize;
        assert_eq!(fits(&"x".repeat(limit)), Ok(()));
        let why = fits(&"x".repeat(limit + 1)).unwrap_err();
        assert!(why.contains("1 MiB") && why.contains(&(limit + 1).to_string()), "{why}");
    }

    #[test]
    fn a_request_over_the_limit_is_refused_as_such() {
        let line = "x".repeat(2 << 20);
        assert_eq!(read_request(line.as_bytes()), Err("the request is over the 1 MiB limit".into()));
        // Exactly at the limit, line end included, is read.
        let mut at_limit = format!("{{\"profile\":\"{}\"}}", "p".repeat(MAX_REQUEST as usize - 15));
        at_limit.push('\n');
        assert_eq!(at_limit.len() as u64, MAX_REQUEST);
        assert!(read_request(at_limit.as_bytes()).is_ok());
        assert!(read_request("nope\n".as_bytes()).unwrap_err().starts_with("bad request: "));
    }

    #[test]
    fn names_depend_only_on_the_state_directory() {
        let a = name(Path::new("/home/u/.local/state/brindle"));
        assert_eq!(a, name(Path::new("/home/u/.local/state/brindle")));
        assert_ne!(a, name(Path::new("/tmp/e2e/state")));
        // Pinned: another Brindle version must find the same socket.
        assert_eq!(name(Path::new("")), "brindle-instance-cbf29ce484222325");
        assert!(a.len() < 40);
    }

    #[test]
    fn the_socket_is_in_the_runtime_dir_else_the_cache_else_temp() {
        let state = Path::new("/home/u/.local/state/brindle");
        let socket = format!("{}.sock", name(state));
        let at = |runtime: Option<&str>, cache: Option<&str>| {
            socket_path_in(runtime.map(OsString::from), cache.map(PathBuf::from), PathBuf::from("/tmp"), state)
        };
        assert_eq!(at(Some("/run/user/1000"), Some("/home/u/.cache")), PathBuf::from("/run/user/1000").join(&socket));
        assert_eq!(at(None, Some("/home/u/.cache")), PathBuf::from("/home/u/.cache").join("brindle/run").join(&socket));
        assert_eq!(at(None, None), PathBuf::from("/tmp").join("brindle/run").join(&socket));
    }

    #[test]
    fn an_empty_runtime_dir_counts_as_unset() {
        let state = Path::new("/home/u/.local/state/brindle");
        assert_eq!(
            socket_path_in(Some(OsString::new()), Some(PathBuf::from("/home/u/.cache")), PathBuf::from("/tmp"), state),
            socket_path_in(None, Some(PathBuf::from("/home/u/.cache")), PathBuf::from("/tmp"), state)
        );
    }

    #[test]
    fn the_pipe_names_its_user_in_letters_digits_and_underscores() {
        let state = Path::new(r"C:\Users\me\AppData\Local\brindle\state");
        assert_eq!(pipe_name_for(Some("me".into()), state), format!(r"\\.\pipe\{}-me", name(state)));
        assert_eq!(pipe_name_for(Some("J. Doe-2\\é".into()), state), format!(r"\\.\pipe\{}-J__Doe_2__", name(state)));
    }

    #[test]
    fn a_missing_user_leaves_the_user_part_empty() {
        let state = Path::new(r"C:\Users\me\AppData\Local\brindle\state");
        assert_eq!(pipe_name_for(None, state), format!(r"\\.\pipe\{}-", name(state)));
        assert_eq!(pipe_name_for(Some(String::new()), state), pipe_name_for(None, state));
    }

    /// A launch hands its request only to an instance of its own user:
    /// the refusal names where it wasn't sent and why.
    #[test]
    fn a_launch_is_sent_only_to_an_instance_of_the_same_user() {
        assert_eq!(same_user(1000, Ok(1000)), Ok(()));
        assert_eq!(same_user(0, Ok(0)), Ok(()));
        assert_eq!(same_user(1000, Ok(0)), Err("it is served by another user (uid 0, not 1000)".into()));
        assert_eq!(same_user(0, Ok(1000)), Err("it is served by another user (uid 1000, not 0)".into()));
        // Not knowing who serves it refuses it too.
        let unknown = io::Error::new(io::ErrorKind::PermissionDenied, "not permitted");
        assert_eq!(same_user(1000, Err(unknown)), Err("the user serving it can't be told: not permitted".into()));

        let socket = "/run/user/1000/brindle-instance-cbf29ce484222325.sock";
        assert_eq!(
            not_sent(socket, same_user(1000, Ok(0)).unwrap_err()),
            "not sending the launch to /run/user/1000/brindle-instance-cbf29ce484222325.sock: \
             it is served by another user (uid 0, not 1000)"
        );
        // A pipe's refusal reads the same way.
        assert_eq!(
            not_sent(r"\\.\pipe\brindle-instance-cbf29ce484222325-me", "the server runs at medium integrity, and this process at high"),
            r"not sending the launch to \\.\pipe\brindle-instance-cbf29ce484222325-me: the server runs at medium integrity, and this process at high"
        );
    }

    /// A socket this user may connect to that another user serves, if this
    /// machine has one: the system bus's, which its bus daemon's or
    /// systemd's user listens on.
    #[cfg(target_os = "linux")]
    fn socket_of_another_user() -> Option<PathBuf> {
        // SAFETY: takes no argument and can't fail.
        let own = unsafe { libc::geteuid() };
        ["/run/dbus/system_bus_socket", "/var/run/dbus/system_bus_socket"].into_iter().map(PathBuf::from).find(|path| {
            std::os::unix::net::UnixStream::connect(path)
                .and_then(|stream| imp::peer_uid(&stream))
                .is_ok_and(|peer| peer != own)
        })
    }

    /// The launch refuses a socket another user serves before it sends
    /// anything: what comes back is the refusal, not an answer (or the
    /// lack of one) to a request.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_socket_served_by_another_user_is_refused_before_anything_is_sent() {
        let Some(socket) = socket_of_another_user() else {
            eprintln!(
                "skipped: a_socket_served_by_another_user_is_refused_before_anything_is_sent needs a socket \
                 another user serves, and found none (the system bus at /run/dbus/system_bus_socket, \
                 served by another user than this one)"
            );
            return;
        };
        let request = Request { command: Some(vec!["secret".into()]), ..Default::default() };
        let error = imp::forward_to(&socket, &request).unwrap_err();
        let expected = format!("not sending the launch to {}: it is served by another user (uid ", socket.display());
        assert!(error.starts_with(&expected), "{error}");
    }

    /// A launch reaches an instance of its own user and level: the pipe's
    /// check of its server, made before the request is written, lets this
    /// process's own listener through, and the answer comes back.
    #[cfg(windows)]
    #[test]
    fn a_forwarded_request_reaches_the_handler_through_the_checked_pipe() {
        let state = std::env::temp_dir().join(format!("brindle-instance-win-test-{}", std::process::id()));
        let (tx, rx) = std::sync::mpsc::channel();
        imp::listen(
            &state,
            Box::new(move |request: Request| {
                let refuse = request.attach == Some(0);
                tx.send(request).unwrap();
                if refuse { Answer::Refused("no such session".into()) } else { Answer::Accepted }
            }),
        )
        .unwrap();
        let request = Request { profile: Some("p".into()), ..Default::default() };
        assert_eq!(forward(&state, &request), Ok(Answer::Accepted));
        assert_eq!(rx.recv().unwrap(), request);
        assert_eq!(
            forward(&state, &Request { attach: Some(0), ..Default::default() }),
            Ok(Answer::Refused("no such session".into()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_forwarded_request_reaches_the_handler() {
        let dir = std::env::temp_dir().join(format!("brindle-instance-test-{}", std::process::id()));
        // A private socket, given by path: setting XDG_RUNTIME_DIR would
        // change it for every test in this process, and the terminal
        // server's scope decision reads it.
        let socket = dir.join("run").join("instance.sock");
        let (tx, rx) = std::sync::mpsc::channel();
        imp::listen_at(
            socket.clone(),
            Box::new(move |request: Request| {
                let reply = match (request.attach, request.profile.as_deref()) {
                    (Some(0), _) => Answer::Refused("no such session".into()),
                    (_, Some("wrk")) => Answer::Usage("no profile is named \"wrk\"".into()),
                    _ => Answer::Accepted,
                };
                tx.send(request).unwrap();
                reply
            }),
        )
        .unwrap();
        let request = Request { profile: Some("p".into()), ..Default::default() };
        assert_eq!(imp::forward_to(&socket, &request), Ok(Answer::Accepted));
        assert_eq!(rx.recv().unwrap(), request);
        assert_eq!(
            imp::forward_to(&socket, &Request { attach: Some(0), ..Default::default() }),
            Ok(Answer::Refused("no such session".into()))
        );
        assert_eq!(
            imp::forward_to(&socket, &Request { profile: Some("wrk".into()), ..Default::default() }),
            Ok(Answer::Usage("no profile is named \"wrk\"".into()))
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
