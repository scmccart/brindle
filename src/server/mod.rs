//! Brindle's server client, endpoint identity, and remote endpoint
//! transport.
//!
//! A remote endpoint's sessions run in its own terminal server, which
//! Brindle reaches through a `brindle-remote relay` started over SSH or a
//! container's exec (`remote_command`): `transport` deploys the helper and
//! launches the relay, and `client` keeps one connection per endpoint
//! ([`Host`]) through it.

// Only `client`, built on Linux and Windows, counts input against it.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub mod budget;
pub mod agent;
#[cfg(any(target_os = "linux", windows))]
pub mod client;
// Only `client`, built on Linux and Windows, hears what a server says.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub mod homes;
mod host;
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub mod hosts;
// Only `client`, built on Linux and Windows, reads keys and listings yet.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
mod identity;
pub mod sink;
// Only `client`, built on Linux and Windows, launches relays.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub mod transport;
pub use homes::HostHome;
pub use host::{Host, named_place};
pub use identity::{ListedSession, SessionKey};
pub use sink::SessionSink;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};

use brindle_remote_protocol::client::PictureEdge;

use self::agent::{AgentRestartRequest, AgentSpawnRequest, NotSent, ReadPurpose};
use crate::config::RemoteTarget;

/// The debug-only fault switch (`process R20`) that delays a session's
/// thread between the core's answer and the running session, by a whole
/// number of milliseconds (OpenSpec change `agents-client-state-fixes`,
/// decision 4). Named here, which every platform compiles, so `main.rs`
/// lists it without a platform `cfg`.
pub const SESSION_START_DELAY: &str = "BRINDLE_TEST_SESSION_START_DELAY";

/// What an agent zone's session starts from ([`agent_link`]).
pub enum AgentStart {
    /// A new agent session: what it runs, said on the session's own
    /// thread, as a terminal spawn's request is; `None` when the start was
    /// dropped while it waited for its secrets.
    Spawn(Box<dyn FnOnce() -> Option<AgentSpawnRequest> + Send>),
    /// A detached agent session, listed now (`recorded: false`: attached at
    /// once) or recorded by a restored zone (`recorded: true`: attached
    /// once the core's listing still has it).
    Attach { session: brindle_remote_protocol::SessionId, key: Option<SessionKey>, recorded: bool },
}

/// An agent zone's session in a terminal server, as [`agent_link`] starts
/// it: on Linux and Windows the session in `server::client`, which its
/// requests go through. Elsewhere none is ever made.
#[cfg(any(target_os = "linux", windows))]
pub struct AgentLink(client::Session);

/// Where there is no terminal server, no agent session is ever made.
#[cfg(not(any(target_os = "linux", windows)))]
pub enum AgentLink {}

#[cfg(any(target_os = "linux", windows))]
impl AgentLink {
    /// The link over a session a test started itself (the real-core
    /// fixture's, `client::real_core`), for an agent zone's requests.
    #[cfg(test)]
    pub(crate) fn of(session: client::Session) -> Self {
        Self(session)
    }

    /// Sends a prompt while the session runs; the request's id, which its
    /// answer comes back under (`AgentEvent::Reply`), or why nothing was
    /// sent.
    pub fn prompt(
        &self,
        text: &str,
        attachments: Vec<brindle_remote_protocol::client::PromptAttachment>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.prompt_with(text, attachments)
    }

    /// Uploads an attachment for the next prompt in pieces (OpenSpec change
    /// `agents-prompt-images`), as [`AgentLink::prompt`]: the request's id
    /// is its upload number, which that prompt names; its progress comes
    /// as `AgentEvent::UploadProgress`.
    pub fn upload(
        &self,
        kind: brindle_remote_protocol::client::UploadKind,
        name: &str,
        bytes: std::sync::Arc<[u8]>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.upload(kind, name, bytes)
    }

    /// Stops upload `req`, keeping nothing of it on the server.
    pub fn stop_upload(&self, req: brindle_remote_protocol::RequestId) -> Result<(), NotSent> {
        self.0.stop_upload(req)
    }

    /// Reads the kept attachment `id` to byte `until`
    /// (`AGENT_READ_ATTACHMENT`), as [`AgentLink::prompt`]: its pieces come
    /// in order as `AgentEvent::Attachment` in place of a reply, all under
    /// this one request.
    pub fn read_attachment(&self, id: u64, until: u64) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.read_attachment(id, until)
    }

    /// Reads the server's copy `id` of a file the agent sent from `offset`
    /// to its end: as [`AgentLink::read_attachment`], but never on the next
    /// link. `within` an edge, the small picture the server makes of it.
    pub fn read_sent(&self, id: u64, offset: u64, purpose: ReadPurpose, within: Option<PictureEdge>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.read_sent(id, offset, purpose, within)
    }

    /// Whether the session's core makes small pictures of sent images.
    pub fn offers_small_pictures(&self) -> bool {
        self.0.offers_small_pictures()
    }

    /// What read `req` gave was taken up to byte `upto`: more comes as it
    /// is.
    pub fn read_taken(&self, req: brindle_remote_protocol::RequestId, upto: u64) -> Result<(), NotSent> {
        self.0.read_taken(req, upto)
    }

    /// Read `req` isn't wanted any more: nothing more of it comes.
    pub fn drop_read(&self, req: brindle_remote_protocol::RequestId) -> Result<(), NotSent> {
        self.0.drop_read(req)
    }

    /// Searches the session's directory for files matching `query`
    /// (`AGENT_FIND_FILES`, OpenSpec change `agents-file-mentions`), as
    /// [`AgentLink::prompt`]: the files come as `AgentEvent::Files` in
    /// place of a reply.
    pub fn find_files(&self, query: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.find_files(query)
    }

    /// Sends the held prompt again, as [`AgentLink::prompt`].
    pub fn resend(&self) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.resend()
    }

    /// Discards the queued prompt, waiting or held, as [`AgentLink::prompt`].
    pub fn unqueue(&self) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.unqueue()
    }

    /// Gives the waiting prompt to the agent now (`AGENT_SEND_NOW`), as
    /// [`AgentLink::prompt`]; never to a core that doesn't offer it.
    pub fn send_now(&self) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.send_now()
    }

    /// Whether the session's core takes `AGENT_SEND_NOW`.
    pub fn offers_send_now(&self) -> bool {
        self.0.offers_send_now()
    }

    /// Asks the agent to turn its Remote Control on or off (`AGENT_REMOTE`),
    /// as [`AgentLink::prompt`]; never to a core that doesn't take it.
    pub fn change_remote_control(&self, on: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.change_remote_control(on)
    }

    /// Whether the session's core takes `AGENT_REMOTE`.
    pub fn takes_remote_control(&self) -> bool {
        self.0.takes_remote_control()
    }

    /// Gives the session, started with `profile`, its permission rules
    /// (`AGENT_RULES`, OpenSpec change `agents-permission-rules`), as
    /// [`AgentLink::prompt`]; `None` when it has these, and never to a core
    /// that doesn't take them.
    pub fn give_rules(&self, profile: &str, rules: &brindle_remote_protocol::client::RulesForm) -> Result<Option<brindle_remote_protocol::RequestId>, NotSent> {
        self.0.give_rules(profile, rules)
    }

    /// Pauses the session's permission rules, or has them decide again
    /// (`AGENT_RULES_PAUSE`), as [`AgentLink::give_rules`].
    pub fn pause_rules(&self, paused: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.pause_rules(paused)
    }

    /// Tries a filter on a permission request that waits (`AGENT_RULE_TRY`),
    /// as [`AgentLink::give_rules`]: its answer comes as
    /// `AgentEvent::RuleTried` in place of a reply.
    pub fn try_rule(&self, thread: Option<u32>, entry: u64, when: Option<&str>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.try_rule(thread, entry, when)
    }

    /// Whether the session's core takes permission rules; `None` until it
    /// runs.
    pub fn takes_rules(&self) -> Option<bool> {
        self.0.takes_rules()
    }

    /// Answers the permission request in entry `entry` (`None`: cancelled),
    /// as [`AgentLink::prompt`].
    pub fn answer(&self, entry: u64, option: Option<String>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.answer(entry, option)
    }

    /// Answers the question in entry `entry` with `reply`, its values or a
    /// skip, as [`AgentLink::prompt`].
    pub fn reply(
        &self,
        entry: u64,
        reply: brindle_remote_protocol::client::Reply,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.reply(entry, reply)
    }

    /// Runs the session's ended agent again to continue its conversation
    /// (`AGENT_RESTART`), as [`AgentLink::prompt`].
    pub fn restart(&self, request: AgentRestartRequest) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.restart(request)
    }

    /// Starts a new conversation with the running agent (`AGENT_CLEAR`,
    /// OpenSpec change `agents-clear-rename`), as [`AgentLink::prompt`].
    pub fn clear(&self, restart: Option<AgentRestartRequest>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.clear(restart)
    }

    /// Whether the session's core takes `AGENT_CLEAR`.
    pub fn offers_clear(&self) -> bool {
        self.0.offers_clear()
    }

    /// Whether the session's core takes `AGENT_REWIND`, `AGENT_FORK`,
    /// `AGENT_ARCHIVE` and `AGENT_RENAME` (OpenSpec change
    /// `agents-air-session-management`).
    pub fn offers_manage(&self) -> bool {
        self.0.offers_manage()
    }

    /// The session's host's home directory, when it is a remote whose
    /// terminal server said it (OpenSpec change `agents-remote-home-paths`).
    pub fn home(&self) -> Option<HostHome> {
        self.0.home()
    }

    /// Rewinds the conversation to before user entry `entry`
    /// (`AGENT_REWIND`), as [`AgentLink::clear`].
    pub fn rewind(&self, entry: u64) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.rewind(entry)
    }

    /// Watches subagent conversation `thread`, or stops with `None`
    /// (`AGENT_WATCH`), as [`AgentLink::clear`]: the subagent's page comes
    /// as a change before the reply, then its live events.
    pub fn watch(&self, thread: Option<u32>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.watch(thread)
    }

    /// Asks the session's host to read its agent's limits by the agent's
    /// own CLI (`QUOTA_READ` naming the session, OpenSpec change
    /// `agents-usage-antigravity`) and the zone's profile's `reader`: the
    /// read reaches the conversation.
    pub fn ask_quota(
        &self,
        reader: Option<brindle_remote_protocol::client::QuotaReader>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.ask_quota(reader)
    }

    /// Asks the session's host for directory `dir`'s git state
    /// (`GIT_STATUS`, OpenSpec change `agents-git-status`): every read of
    /// it then comes to the zone, asked or pushed.
    pub fn ask_git(&self, dir: String, command: Vec<String>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.ask_git(dir, command)
    }

    /// Asks the agent to stop background task `task` (`AGENT_STOP_TASK`),
    /// as [`AgentLink::watch`].
    pub fn stop_task(&self, task: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.stop_task(task)
    }

    /// Asks the agent to pause, resume or clear its goal (`AGENT_GOAL`), as
    /// [`AgentLink::watch`].
    pub fn goal(&self, action: brindle_remote_protocol::client::GoalAction) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.goal(action)
    }

    /// Answers the permission request in entry `entry` of subagent
    /// `thread`'s conversation, as [`AgentLink::watch`].
    pub fn answer_in(&self, thread: u32, entry: u64, option: Option<String>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.answer_in(thread, entry, option)
    }

    /// Fetches subagent `thread`'s entries before `before` within
    /// `max_bytes` (`AGENT_FETCH` naming it), as [`AgentLink::watch`].
    pub fn fetch_in(&self, thread: u32, before: u64, max_bytes: u32) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.fetch_in(thread, before, max_bytes)
    }

    /// Forks the conversation before user entry `entry`, or whole
    /// (`AGENT_FORK`), as [`AgentLink::clear`].
    pub fn fork(&self, entry: Option<u64>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.fork(entry)
    }

    /// Archives or unarchives a listed conversation (`AGENT_ARCHIVE`), as
    /// [`AgentLink::clear`].
    pub fn archive(&self, conversation: &str, archived: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.archive(conversation, archived)
    }

    /// Renames a listed conversation (`AGENT_RENAME`), as
    /// [`AgentLink::clear`].
    pub fn rename(&self, conversation: &str, title: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.rename(conversation, title)
    }

    /// Logs the agent in with its login method `method` (`AGENT_LOGIN`), as
    /// [`AgentLink::prompt`].
    pub fn login(&self, method: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.login(method)
    }

    /// Fetches the whole entries before entry `before` within `max_bytes`
    /// (`AGENT_FETCH`, OpenSpec change `agents-log-paging`), as
    /// [`AgentLink::prompt`]: the sink folds the page in front before the
    /// reply comes; while the link is down it isn't sent
    /// ([`NotSent::LinkDown`]).
    pub fn fetch(&self, before: u64, max_bytes: u32) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.fetch(before, max_bytes)
    }

    /// Asks for a page of the agent's conversations after `cursor`
    /// (`AGENT_LIST`, OpenSpec change `agents-session-list`), as
    /// [`AgentLink::prompt`]: the page comes as `AgentEvent::Conversations`,
    /// a refusal as the reply; the archived conversations when `archived`.
    pub fn list(&self, cursor: Option<String>, archived: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.list(cursor, archived)
    }

    /// Ends a choosing agent's wait (`AGENT_CHOOSE`): continues
    /// `conversation`, or starts a new one, bringing its `kept` values; as
    /// [`AgentLink::prompt`].
    pub fn choose(
        &self,
        conversation: Option<String>,
        suggestions: crate::config::Suggestions,
        kept: Vec<brindle_remote_protocol::client::KeptOption>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.choose(conversation, suggestions, kept)
    }

    /// Sets session option `option` to `value` (`AGENT_SET_OPTION`,
    /// OpenSpec change `agents-commands`), as [`AgentLink::prompt`]: the
    /// new value comes as an `Options` event once the agent answers.
    pub fn set_option(&self, option: &str, value: brindle_remote_protocol::client::OptionValue) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.set_option(option, value)
    }

    /// Gives the conversation the title `title` (`AGENT_SET_TITLE`,
    /// OpenSpec change `agents-session-info`), as [`AgentLink::prompt`]:
    /// the title comes as a `Conversation` event once the agent answers.
    pub fn set_title(&self, title: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.set_title(title)
    }

    /// Puts away the session's plan `plan`, or every plan with `None`
    /// (`AGENT_DISMISS_PLAN`, OpenSpec change `agents-plans`), as
    /// [`AgentLink::prompt`]: the plan goes with the change removing it.
    pub fn dismiss_plan(&self, plan: Option<&str>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.dismiss_plan(plan)
    }

    /// Sends user entry `entry` again as a new prompt (`AGENT_RETRY`,
    /// OpenSpec change `agents-air-extensions`), as [`AgentLink::prompt`].
    pub fn retry(&self, entry: u64) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        self.0.retry(entry)
    }

    /// Cancels the running turn, or the agent's login, or says why it
    /// wasn't sent.
    pub fn cancel(&self) -> Result<(), NotSent> {
        self.0.cancel()
    }

    /// Ends the session (`CLOSE`): the core hangs the agent up.
    pub fn close(&self) {
        self.0.close();
    }

    /// Leaves the session running with no client (`DETACH`), with its
    /// tab's layout: a quit's.
    pub fn detach_with(&self, layout: Option<serde_json::Value>) {
        self.0.detach_with(layout);
    }

    /// Keeps the core's copy of the tab's layout current.
    pub fn set_layout(&self, layout: Option<serde_json::Value>) {
        self.0.set_layout(layout);
    }

    /// The session's id and key, once it exists (an attach's as asked).
    pub fn id_and_key(&self) -> Option<(brindle_remote_protocol::SessionId, Option<SessionKey>)> {
        self.0.id_and_key()
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
impl AgentLink {
    pub fn prompt(
        &self,
        _text: &str,
        _attachments: Vec<brindle_remote_protocol::client::PromptAttachment>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn upload(
        &self,
        _kind: brindle_remote_protocol::client::UploadKind,
        _name: &str,
        _bytes: std::sync::Arc<[u8]>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn stop_upload(&self, _req: brindle_remote_protocol::RequestId) -> Result<(), NotSent> {
        match *self {}
    }

    pub fn read_attachment(&self, _id: u64, _until: u64) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn read_sent(&self, _id: u64, _offset: u64, _purpose: ReadPurpose, _within: Option<PictureEdge>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn offers_small_pictures(&self) -> bool {
        match *self {}
    }

    pub fn read_taken(&self, _req: brindle_remote_protocol::RequestId, _upto: u64) -> Result<(), NotSent> {
        match *self {}
    }

    pub fn drop_read(&self, _req: brindle_remote_protocol::RequestId) -> Result<(), NotSent> {
        match *self {}
    }

    pub fn find_files(&self, _query: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn resend(&self) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn unqueue(&self) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn send_now(&self) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn offers_send_now(&self) -> bool {
        match *self {}
    }

    pub fn change_remote_control(&self, _on: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn takes_remote_control(&self) -> bool {
        match *self {}
    }

    pub fn give_rules(&self, _profile: &str, _rules: &brindle_remote_protocol::client::RulesForm) -> Result<Option<brindle_remote_protocol::RequestId>, NotSent> {
        match *self {}
    }

    pub fn pause_rules(&self, _paused: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn try_rule(&self, _thread: Option<u32>, _entry: u64, _when: Option<&str>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn takes_rules(&self) -> Option<bool> {
        match *self {}
    }

    pub fn answer(&self, _entry: u64, _option: Option<String>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn reply(
        &self,
        _entry: u64,
        _reply: brindle_remote_protocol::client::Reply,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn restart(&self, _request: AgentRestartRequest) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn clear(&self, _restart: Option<AgentRestartRequest>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn offers_clear(&self) -> bool {
        match *self {}
    }

    pub fn offers_manage(&self) -> bool {
        match *self {}
    }

    pub fn home(&self) -> Option<HostHome> {
        match *self {}
    }

    pub fn rewind(&self, _entry: u64) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn watch(&self, _thread: Option<u32>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn ask_quota(
        &self,
        _reader: Option<brindle_remote_protocol::client::QuotaReader>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn ask_git(&self, _dir: String, _command: Vec<String>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn stop_task(&self, _task: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn goal(&self, _action: brindle_remote_protocol::client::GoalAction) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn answer_in(&self, _thread: u32, _entry: u64, _option: Option<String>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn fetch_in(&self, _thread: u32, _before: u64, _max_bytes: u32) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn fork(&self, _entry: Option<u64>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn archive(&self, _conversation: &str, _archived: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn rename(&self, _conversation: &str, _title: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn login(&self, _method: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn fetch(&self, _before: u64, _max_bytes: u32) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn list(&self, _cursor: Option<String>, _archived: bool) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn choose(
        &self,
        _conversation: Option<String>,
        _suggestions: crate::config::Suggestions,
        _kept: Vec<brindle_remote_protocol::client::KeptOption>,
    ) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn set_option(&self, _option: &str, _value: brindle_remote_protocol::client::OptionValue) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn set_title(&self, _title: &str) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn dismiss_plan(&self, _plan: Option<&str>) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn retry(&self, _entry: u64) -> Result<brindle_remote_protocol::RequestId, NotSent> {
        match *self {}
    }

    pub fn cancel(&self) -> Result<(), NotSent> {
        match *self {}
    }

    pub fn close(&self) {
        match *self {}
    }

    pub fn detach_with(&self, _layout: Option<serde_json::Value>) {
        match *self {}
    }

    pub fn set_layout(&self, _layout: Option<serde_json::Value>) {
        match *self {}
    }

    pub fn id_and_key(&self) -> Option<(brindle_remote_protocol::SessionId, Option<SessionKey>)> {
        match *self {}
    }
}

/// Why [`agent_link`] can't start an agent session here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsupported {
    reason: &'static str,
}

impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason)
    }
}

impl std::error::Error for Unsupported {}

/// What [`agent_link`] answers where the terminal server can't run.
#[cfg_attr(any(target_os = "linux", windows), allow(dead_code))]
const NEEDS_THE_SERVER: Unsupported =
    Unsupported { reason: "agent sessions run in the terminal server, which needs Linux or Windows" };

/// Starts (or attaches) an agent zone's session on `host`'s terminal
/// server: the platform-neutral entry point `src/agent/` uses, so it names
/// no platform itself. `start` says what the session's thread asks the
/// core for, and `sink` gets what the session reports, on the connection's
/// reader thread. It returns at once: connecting, the protocol gate and
/// the spawn or attach happen on the session's own thread, and a failure
/// reaches the sink (`AgentEvent::Failed`).
#[cfg(any(target_os = "linux", windows))]
pub fn agent_link(
    host: Host,
    local: LocalServer,
    start: AgentStart,
    sink: Box<dyn SessionSink>,
) -> Result<AgentLink, Unsupported> {
    let session = match start {
        AgentStart::Spawn(request) => client::Session::start_agent(host, local, request, sink),
        AgentStart::Attach { session, key, recorded } => {
            // An agent session has no size: the listed 0×0 goes back, and
            // the core ignores it.
            let when = if recorded { client::Attaching::Recorded } else { client::Attaching::Now { cols: 0, rows: 0 } };
            client::Session::attach(host, local, client::AttachRequest { session, key, when }, sink)
        }
    };
    Ok(AgentLink(session))
}

/// [`agent_link`] where there is no terminal server: always refused.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn agent_link(
    host: Host,
    local: LocalServer,
    start: AgentStart,
    sink: Box<dyn SessionSink>,
) -> Result<AgentLink, Unsupported> {
    let _ = (host, local, start, sink);
    Err(NEEDS_THE_SERVER)
}

/// This machine's terminal server, as `main` reads it once at launch
/// (`client::LocalServer`).
#[cfg(any(target_os = "linux", windows))]
pub use client::LocalServer;

/// Where there is no terminal server, nothing to read: `main` keeps one as
/// it does where there is.
#[cfg(not(any(target_os = "linux", windows)))]
#[derive(Clone)]
pub struct LocalServer;

#[cfg(not(any(target_os = "linux", windows)))]
impl gpui::Global for LocalServer {}

#[cfg(not(any(target_os = "linux", windows)))]
impl LocalServer {
    pub fn from_env() -> Self {
        Self
    }

    #[cfg(test)]
    pub fn unused() -> Self {
        Self
    }

    pub fn get(cx: &gpui::App) -> &Self {
        cx.global::<Self>()
    }
}

/// Keeps a process Brindle starts outside a tab from opening a console
/// window of its own: Brindle has no console to share, so a console program
/// would otherwise get one. Does nothing off Windows.
pub(crate) fn hide_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, crate::win::CREATE_NO_WINDOW);
    command
}

/// The names the `brindle-remote` helper goes by beside Brindle: the Linux
/// archive's, then the one `scripts/install.sh` and cargo build.
const HELPER_NAMES: [&str; 2] = ["brindle-remote-linux-x86_64", "brindle-remote"];

/// Brindle's executable as it was started, then the file behind it when that
/// is elsewhere: helpers are looked for beside each in turn. WinGet starts
/// Brindle through a symlink in its `Links` directory, where `current_exe`
/// stays (the Start Menu shortcut wants that path), while the helpers it
/// unpacked sit beside the real `brindle.exe`.
fn exe_paths(exe: &Path) -> Vec<PathBuf> {
    let mut paths = vec![exe.to_path_buf()];
    // dunce drops the `\\?\` prefix `canonicalize` adds on Windows.
    if let Ok(resolved) = dunce::canonicalize(exe)
        && resolved != exe
    {
        paths.push(resolved);
    }
    paths
}

/// The first of `names` that is a file beside one of `exes` (see
/// `exe_paths`), trying every name beside each executable path in turn.
/// `is_file` is the probe (the shell passes `Path::is_file`).
fn beside_exe(
    exes: &[PathBuf],
    names: &[&str],
    is_file: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    exes.iter()
        .flat_map(|exe| names.iter().map(move |name| exe.with_file_name(name)))
        .find(|path| is_file(path))
}

/// The `brindle-remote` helper, for remote tabs and for the local terminal
/// server alike: `BRINDLE_REMOTE_AGENT`, else beside Brindle's executable.
/// `None` when there is none; each caller says how to fix that.
pub(crate) fn find_helper() -> Result<Option<PathBuf>> {
    let exe = std::env::current_exe().context("locating Brindle executable")?;
    find_helper_in(
        std::env::var_os("BRINDLE_REMOTE_AGENT"),
        &exe_paths(&exe),
        &|path: &Path| path.is_file(),
    )
}

/// [`find_helper`]'s choice, from the variable's value, Brindle's executable
/// paths (`exe_paths`) and the probe for a file.
fn find_helper_in(
    variable: Option<OsString>,
    exes: &[PathBuf],
    is_file: &dyn Fn(&Path) -> bool,
) -> Result<Option<PathBuf>> {
    if let Some(path) = variable.filter(|path| !path.is_empty()) {
        let path = PathBuf::from(path);
        if is_file(&path) {
            return Ok(Some(path));
        }
        bail!(
            "BRINDLE_REMOTE_AGENT does not name a file: {}",
            path.display()
        );
    }
    Ok(beside_exe(exes, &HELPER_NAMES, is_file))
}

/// What the local terminal server's helper lookup reads, read once at
/// launch ([`ServerHelper::from_env`], which `main` calls through
/// `client::LocalServer::from_env`): `BRINDLE_SERVER_HELPER`,
/// `BRINDLE_REMOTE_AGENT` and Brindle's executable paths. The lookup itself
/// ([`ServerHelper::find`]) asks the file system at each connection, so a
/// helper installed after a start failed is found by the next start.
#[derive(Clone, Debug)]
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) struct ServerHelper {
    server_variable: Option<OsString>,
    remote_variable: Option<OsString>,
    /// Brindle's executable paths ([`exe_paths`]), or why the executable
    /// couldn't be located.
    exes: Result<Vec<PathBuf>, String>,
}

#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
impl ServerHelper {
    /// The variables and the executable's paths of this process, as they
    /// are now.
    pub(crate) fn from_env() -> Self {
        let exes = std::env::current_exe()
            .map(|exe| exe_paths(&exe))
            .map_err(|error| format!("{:#}", anyhow::Error::new(error).context("locating Brindle executable")));
        Self {
            server_variable: std::env::var_os("BRINDLE_SERVER_HELPER"),
            remote_variable: std::env::var_os("BRINDLE_REMOTE_AGENT"),
            exes,
        }
    }

    /// A test's lookup: Brindle's executable in `dir` (the helper is looked
    /// for beside it) and `BRINDLE_SERVER_HELPER` as `server_variable`,
    /// with no `BRINDLE_REMOTE_AGENT`.
    #[cfg(test)]
    pub(crate) fn beside(dir: &Path, server_variable: Option<OsString>) -> Self {
        Self { server_variable, remote_variable: None, exes: Ok(vec![dir.join("brindle")]) }
    }

    /// A test's lookup that finds nothing: no variables, and no executable
    /// to look beside.
    #[cfg(test)]
    pub(crate) fn nowhere() -> Self {
        Self { server_variable: None, remote_variable: None, exes: Ok(Vec::new()) }
    }

    /// The helper the local terminal server runs: `BRINDLE_SERVER_HELPER`,
    /// then on Linux `BRINDLE_REMOTE_AGENT`, then beside Brindle's
    /// executable. On Windows `BRINDLE_REMOTE_AGENT` names the Linux helper
    /// for remote profiles, so it is ignored and only `brindle-remote.exe`
    /// beside `brindle.exe` is looked for.
    pub(crate) fn find(&self) -> Result<Option<PathBuf>> {
        let exes = self.exes.as_ref().map_err(|why| anyhow::anyhow!("{why}"))?;
        find_server_helper_in(
            self.server_variable.clone(),
            self.remote_variable.clone(),
            exes,
            cfg!(windows),
            &|path: &Path| path.is_file(),
        )
    }
}

/// [`ServerHelper::find`]'s choice, from the variables' values, Brindle's
/// executable paths (`exe_paths`), the platform and the probe for a file.
fn find_server_helper_in(
    server_variable: Option<OsString>,
    remote_variable: Option<OsString>,
    exes: &[PathBuf],
    windows: bool,
    is_file: &dyn Fn(&Path) -> bool,
) -> Result<Option<PathBuf>> {
    if let Some(path) = server_variable.filter(|path| !path.is_empty()) {
        let path = PathBuf::from(path);
        if is_file(&path) {
            return Ok(Some(path));
        }
        bail!(
            "BRINDLE_SERVER_HELPER does not name a file: {}",
            path.display()
        );
    }
    if windows {
        return Ok(beside_exe(exes, &["brindle-remote.exe"], is_file));
    }
    find_helper_in(remote_variable, exes, is_file)
}

/// Waits for `child` to exit, killing it if `cancel` is set or `timeout`
/// passes first.
pub(crate) fn wait_process(
    mut child: Child,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().context("waiting for bootstrap process")? {
            return Ok(status);
        }
        if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
            child.kill().ok();
            return child.wait().context("reaping bootstrap process");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Builds a command whose stdio is the remote command's stdio.
pub fn remote_command(target: &RemoteTarget, program: &str, args: &[String]) -> Result<Command> {
    let mut command = match target {
        RemoteTarget::Ssh {
            host,
            user,
            port,
            identity_file,
            ssh_args,
        } => {
            let mut command = Command::new("ssh");
            command.args([
                "-T",
                "-o",
                "ConnectTimeout=15",
                "-o",
                "ServerAliveInterval=5",
                "-o",
                "ServerAliveCountMax=3",
            ]);
            command.args(ssh_args);
            if let Some(port) = port {
                command.args(["-p", &port.to_string()]);
            }
            if let Some(identity) = identity_file {
                command.args(["-i", identity]);
            }
            let destination = match user {
                Some(user) => format!("{user}@{host}"),
                None => host.clone(),
            };
            command.arg("--").arg(destination);
            let remote =
                shlex::try_join(std::iter::once(program).chain(args.iter().map(String::as_str)))
                    .context("remote command contains a NUL byte")?;
            command.arg(remote);
            command
        }
        RemoteTarget::Container {
            engine,
            container,
            user,
        } => {
            if engine != "docker" && engine != "podman" {
                bail!("unsupported container engine {engine:?}; use docker or podman");
            }
            let mut command = Command::new(engine);
            command.args(["exec", "-i"]);
            if let Some(user) = user {
                command.args(["--user", user]);
            }
            command.arg(container).arg(program).args(args);
            command
        }
    };
    hide_window(&mut command);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the terminal server can't run, the seam item says so. (On
    /// Linux and Windows it starts a real session, which the client's own
    /// tests cover against scripted cores and a real helper.)
    #[test]
    fn agent_link_says_why_it_cannot_start_without_the_server() {
        assert_eq!(
            NEEDS_THE_SERVER.to_string(),
            "agent sessions run in the terminal server, which needs Linux or Windows"
        );
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            struct NoSink;
            impl SessionSink for NoSink {
                fn output(&mut self, _: &[u8]) {}
                fn note(&mut self, _: &str) {}
                fn replay(&mut self, _: bool) {}
                fn exited(&mut self, _: Option<i32>) {}
                fn lost(&mut self, _: &str) {}
                fn failed(&mut self, _: &anyhow::Error) {}
                fn broken(&mut self, _: &str) {}
            }
            let start = AgentStart::Attach { session: 1, key: None, recorded: false };
            assert_eq!(agent_link(Host::Local, LocalServer, start, Box::new(NoSink)).err(), Some(NEEDS_THE_SERVER));
        }
    }

    #[test]
    fn ssh_command_uses_config_alias_and_quotes_remote_argv() {
        let target = RemoteTarget::Ssh {
            host: "A8".into(),
            user: Some("dev".into()),
            port: Some(2222),
            identity_file: Some("key file".into()),
            ssh_args: vec!["-o".into(), "BatchMode=yes".into()]
        };
        let command = remote_command(
            &target,
            "git",
            &["-C".into(), "work tree".into(), "status".into()],
        )
        .unwrap();
        let args: Vec<_> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "-T",
                "-o",
                "ConnectTimeout=15",
                "-o",
                "ServerAliveInterval=5",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                "BatchMode=yes",
                "-p",
                "2222",
                "-i",
                "key file",
                "--",
                "dev@A8",
                "git -C 'work tree' status",
            ]
        );
    }

    #[test]
    fn container_command_is_not_shell_interpreted() {
        let target = RemoteTarget::Container {
            engine: "docker".into(),
            container: "devbox".into(),
            user: Some("1000".into())
        };
        let command =
            remote_command(&target, "/bin/sh", &["-lc".into(), "echo hi".into()]).unwrap();
        let args: Vec<_> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "exec", "-i", "--user", "1000", "devbox", "/bin/sh", "-lc", "echo hi"
            ]
        );
    }

    /// A probe that answers yes for `files` alone.
    fn only(files: &[PathBuf]) -> impl Fn(&Path) -> bool + '_ {
        move |path| files.iter().any(|file| file == path)
    }

    #[test]
    fn the_helper_is_the_variable_or_beside_brindle() {
        let dir = PathBuf::from("/opt/brindle");
        let exes = [dir.join("brindle")];
        let find = |variable: Option<&str>, files: &[PathBuf]| {
            find_helper_in(variable.map(Into::into), &exes, &only(files))
        };
        let (helper, archive) = (
            dir.join("brindle-remote"),
            dir.join("brindle-remote-linux-x86_64"),
        );
        assert_eq!(find(None, &[]).unwrap(), None);
        assert_eq!(find(None, std::slice::from_ref(&helper)).unwrap(), Some(helper.clone()));
        // An empty variable counts as unset.
        assert_eq!(
            find(Some(""), std::slice::from_ref(&helper)).unwrap(),
            Some(helper.clone())
        );
        // The archive's name comes before the installed one.
        assert_eq!(
            find(None, &[helper.clone(), archive.clone()]).unwrap(),
            Some(archive)
        );
        // The variable's path is used when it is a file, and is an error naming
        // the variable when it isn't, whatever sits beside Brindle.
        let named = PathBuf::from("/elsewhere/helper");
        let error = find(Some("/elsewhere/helper"), std::slice::from_ref(&helper)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("BRINDLE_REMOTE_AGENT does not name a file"),
            "{error}"
        );
        assert_eq!(
            find(Some("/elsewhere/helper"), &[named.clone(), helper]).unwrap(),
            Some(named)
        );
    }

    #[test]
    fn the_server_helper_order_holds_on_both_platforms() {
        let dir = PathBuf::from("/opt/brindle");
        let exes = [dir.join("brindle")];
        let (remote, server) = (
            PathBuf::from("/x/linux-helper"),
            PathBuf::from("/x/server-helper"),
        );
        let (helper, exe_helper) = (dir.join("brindle-remote"), dir.join("brindle-remote.exe"));
        let find = |s: Option<&Path>, r: Option<&Path>, windows, files: &[PathBuf]| {
            find_server_helper_in(
                s.map(Into::into),
                r.map(Into::into),
                &exes,
                windows,
                &only(files),
            )
        };
        for windows in [false, true] {
            assert_eq!(find(None, None, windows, &[]).unwrap(), None);
        }
        // Beside the exe: Linux names, and on Windows only brindle-remote.exe.
        assert_eq!(
            find(None, None, false, std::slice::from_ref(&helper)).unwrap(),
            Some(helper.clone())
        );
        assert_eq!(find(None, None, true, std::slice::from_ref(&helper)).unwrap(), None);
        let beside = [helper.clone(), exe_helper.clone()];
        assert_eq!(
            find(None, None, true, &beside).unwrap(),
            Some(exe_helper.clone())
        );
        // BRINDLE_REMOTE_AGENT: honoured on Linux, ignored on Windows.
        let with_remote = [helper.clone(), exe_helper.clone(), remote.clone()];
        assert_eq!(
            find(None, Some(&remote), false, &with_remote).unwrap(),
            Some(remote.clone())
        );
        assert_eq!(
            find(None, Some(&remote), true, &with_remote).unwrap(),
            Some(exe_helper.clone())
        );
        // BRINDLE_SERVER_HELPER wins on both; empty counts as unset.
        let all = [helper, exe_helper, remote.clone(), server.clone()];
        for windows in [false, true] {
            assert_eq!(
                find(Some(&server), Some(&remote), windows, &all).unwrap(),
                Some(server.clone())
            );
            assert!(
                find(Some(Path::new("")), None, windows, &all)
                    .unwrap()
                    .is_some()
            );
            let error =
                find(Some(Path::new("/x/missing")), Some(&remote), windows, &all).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("BRINDLE_SERVER_HELPER does not name a file"),
                "{error}"
            );
        }
    }

    /// A WinGet-style install: Brindle started through a link to `brindle`
    /// in another directory finds the helpers beside the real file, unless
    /// the link's directory has one too.
    #[test]
    fn helpers_are_found_beside_the_file_behind_a_link() {
        let (links, real) = (PathBuf::from("/links"), PathBuf::from("/real"));
        let exes = [links.join("brindle"), real.join("brindle")];
        let helper = |files: &[PathBuf]| find_helper_in(None, &exes, &only(files)).unwrap();
        let server = |windows, files: &[PathBuf]| {
            find_server_helper_in(None, None, &exes, windows, &only(files)).unwrap()
        };
        let names = [
            "brindle-remote-linux-x86_64",
            "brindle-remote",
            "brindle-remote.exe",
        ];
        let behind: Vec<PathBuf> = names.iter().map(|name| real.join(name)).collect();
        let linux = real.join("brindle-remote-linux-x86_64");
        assert_eq!(helper(&behind), Some(linux.clone()));
        assert_eq!(server(true, &behind), Some(real.join("brindle-remote.exe")));
        assert_eq!(server(false, &behind), Some(linux));
        // Beside the link comes first, whichever name it has there.
        let mut both = behind.clone();
        both.push(links.join("brindle-remote"));
        both.push(links.join("brindle-remote.exe"));
        assert_eq!(helper(&both), Some(links.join("brindle-remote")));
        assert_eq!(server(true, &both), Some(links.join("brindle-remote.exe")));
    }

    /// The shell's own resolution: the link as started, then the file behind
    /// it, and only the one path when the file is no link.
    #[cfg(unix)]
    #[test]
    fn the_exe_paths_are_the_link_then_the_file_behind_it() {
        let dir = crate::test_support::TempDir::new("exe-paths");
        let (real, links) = (dir.join("real"), dir.join("links"));
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&links).unwrap();
        std::fs::write(real.join("brindle"), b"").unwrap();
        let link = links.join("brindle");
        std::os::unix::fs::symlink(real.join("brindle"), &link).unwrap();
        let real = dunce::canonicalize(&real).unwrap();
        let paths = exe_paths(&link);
        let alone = exe_paths(&real.join("brindle"));
        assert_eq!(paths, [link, real.join("brindle")]);
        assert_eq!(alone, [real.join("brindle")]);
    }
}
