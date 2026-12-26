//! The core's side of the JSON-RPC conversation with an agent (design
//! decisions 4, 8 and 11): [`Rpc`] keeps the next outgoing id, the core's
//! requests still awaiting a response and what each was for, and the
//! agent's requests still waiting for a person (its permission requests
//! and its forms, OpenSpec change `agents-form-elicitation` decision 5),
//! by the transcript entry that shows each, with the JSON-RPC id to answer
//! it by. It also keeps the session's [`Dialect`], which writes each line
//! (`ports R14`): no ACP version is named here.

use std::collections::BTreeMap;

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{OptionValue, Suggestions};
use brindle_transcript::{EntryId, GoalAction, ThreadId};

use super::dialect::Dialect;
use super::envelope::Id;
use super::forms::{Answer, Continued, ListStage, McpServer, OptionKey, PromptPart, Request};
use super::remote_control;
use super::share::Slot;

/// The most requests an agent may have waiting on a person at once,
/// permission requests and forms together; one past it is answered
/// `cancelled` (a form `cancel`) at once, with a notice (decision 4).
pub const MAX_WAITING: usize = 16;

/// What kind of request waits on a person, which says how it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ask {
    /// `session/request_permission`, answered with an option or
    /// `cancelled`.
    Permission,
    /// `elicitation/create`, answered `accept`, `decline` or `cancel`.
    Question,
}

/// One request waiting on a person: the id to answer it by, and its kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub id: Id,
    pub ask: Ask,
}

/// A waiting request answered without a person, as its kind is (a
/// permission `cancelled`, a form `cancel`): the entry that shows it, its
/// kind, and the answer's bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cancelled {
    pub entry: EntryId,
    pub ask: Ask,
    pub answer: Vec<u8>,
}

/// What one of the core's requests was for, which says how its response
/// is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    NewSession,
    Prompt,
    /// The queue slot's message given to the running turn (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 4): its answer decides
    /// the slot. Awaited exactly while the slot says it is being steered,
    /// and checkpointed, so a new core settles it on the late answer.
    /// `stopped` once the person stopped the agent with it out: a message
    /// the agent then says it didn't take starts no turn.
    Steer { stopped: bool },
    /// `session/resume`: continue a conversation with no replay.
    Resume,
    /// `session/load`: continue a conversation, replayed first.
    Load,
    /// `authenticate`: a login the agent runs itself (OpenSpec change
    /// `agents-login`).
    Authenticate,
    /// A list of the agent's conversations, for the client's request `req`
    /// (`agents-session-list` decision 2), asked with the agent's cursor
    /// `agent` and to pass over its first `skip` rows: the parts of the
    /// client's `ListCursor` (`agents-bounds-no-silent-loss`, decision
    /// 10), which the answer's next cursor is made from. Never
    /// checkpointed (flag 4).
    List {
        req: RequestId,
        agent: Option<String>,
        skip: u32,
    },
    /// A set of the session option `id` to `value` (OpenSpec change
    /// `agents-commands`, flag 3): an answer's notice names them, and an
    /// empty answer sets the value. Never checkpointed, as a list isn't.
    SetOption { id: String, value: OptionValue },
    /// A set of a starting value (OpenSpec change `agents-option-defaults`,
    /// decision 12): the option and value are the applying phase's, which
    /// waits on it, so it is checkpointed.
    Starting,
    /// A rename of the conversation to `title`, as sent (OpenSpec change
    /// `agents-session-info`, decision 8): an answer without a title takes
    /// it, and a refusal's notice names it. Never checkpointed, as a set
    /// of an option isn't.
    SetTitle { title: String },
    /// A close of a conversation a clear left (OpenSpec change
    /// `agents-clear-rename`, decision 3): its answer changes nothing, so
    /// it is never checkpointed.
    Close,
    /// A rewind to before user entry `entry`, for the client's request
    /// `req` (OpenSpec change `agents-air-session-management`, decision 4):
    /// the agent's answer cuts the log from `entry` on. Checkpointed
    /// without `req` (decision 13), so a rewind out at a core restart still
    /// cuts on its late answer, which then answers no client. `connected`
    /// once Remote Control was reported on while it is out: Claude's adapter
    /// starts it again before it answers, and the cut doesn't take that
    /// (OpenSpec change `agents-remote-control`, decision 3).
    Rewind {
        req: Option<RequestId>,
        entry: EntryId,
        connected: bool,
    },
    /// Remote Control's command, sent as a prompt (OpenSpec change
    /// `agents-remote-control`, decision 4): its answer is the state, not a
    /// turn's end. Awaited exactly while the transcript says it is
    /// changing, and checkpointed with what the agent said so far.
    RemoteControl(remote_control::Change),
    /// A fork, for the client's request `req` (decision 5). Never
    /// checkpointed, as a list isn't: its late answer is to no request.
    Fork { req: RequestId },
    /// An archive or unarchive of a listed conversation, for the client's
    /// request `req` (decision 6). Never checkpointed.
    Archive { req: RequestId },
    /// A rename of a listed conversation, for the client's request `req`
    /// (decision 7). Never checkpointed.
    Rename { req: RequestId },
    /// A stop of background task `name`, for the client's request `req`
    /// (OpenSpec change `agents-air-background-work`, decision 8): the
    /// answer's refusal names the task. Never checkpointed, as an archive
    /// isn't: its late answer is to no request.
    StopTask { req: RequestId, name: String },
    /// A goal action, for the client's request `req` (decision 12). Never
    /// checkpointed, as a task stop isn't.
    Goal { req: RequestId, action: GoalAction },
}

impl Purpose {
    /// The client request a rewind, fork, archive, rename or task stop
    /// answers, if this is one with a client waiting.
    fn managed(&self) -> Option<RequestId> {
        match self {
            Self::Rewind { req, .. } => *req,
            Self::Fork { req }
            | Self::Archive { req }
            | Self::Rename { req }
            | Self::StopTask { req, .. }
            | Self::Goal { req, .. } => Some(*req),
            Self::NewSession
            | Self::Prompt
            | Self::Steer { .. }
            | Self::Resume
            | Self::Load
            | Self::Authenticate
            | Self::List { .. }
            | Self::SetOption { .. }
            | Self::Starting
            | Self::SetTitle { .. }
            | Self::RemoteControl(_)
            | Self::Close => None,
        }
    }
}

/// The cap of [`MAX_WAITING`] is reached: answer this request as its kind
/// is cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

/// Why checkpointed parts don't make an [`Rpc`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadParts {
    /// An outgoing id at or past the next id, which a later request would
    /// reuse.
    IdNotBelowNext,
    /// More waiting requests than the cap.
    TooManyPending,
}

/// A permission request waiting in a subagent's log: the thread and the
/// entry it shows as, and the agent's id for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildWaiting {
    pub thread: ThreadId,
    pub entry: EntryId,
    pub id: Id,
}

/// The core's JSON-RPC bookkeeping for one agent.
#[derive(Debug, Clone, PartialEq)]
pub struct Rpc {
    next_id: u64,
    outgoing: BTreeMap<u64, Purpose>,
    waiting: BTreeMap<EntryId, Waiting>,
    /// The permission requests waiting in subagents' logs (OpenSpec change
    /// `agents-air-background-work`, decision 3), in the order they came,
    /// which the main conversation shows them in
    /// (`agents-breadcrumb-menus`, decision 4), each thread and entry once,
    /// counted with [`Self::waiting`] within [`MAX_WAITING`].
    children: Vec<ChildWaiting>,
    dialect: Dialect,
}

impl Default for Rpc {
    fn default() -> Self {
        Self::new()
    }
}

impl Rpc {
    /// Before the first request: ids start at 1, and the session speaks
    /// the newest version until `initialize`'s answer says otherwise.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            outgoing: BTreeMap::new(),
            waiting: BTreeMap::new(),
            children: Vec::new(),
            dialect: Dialect::newest(),
        }
    }

    /// As a checkpoint left it, speaking the newest version until
    /// [`speak`](Self::speak) is told the checkpoint's.
    pub fn from_parts(
        next_id: u64,
        outgoing: BTreeMap<u64, Purpose>,
        waiting: BTreeMap<EntryId, Waiting>,
        children: Vec<ChildWaiting>,
    ) -> Result<Self, BadParts> {
        if outgoing.keys().any(|id| *id >= next_id) {
            return Err(BadParts::IdNotBelowNext);
        }
        if waiting.len() + children.len() > MAX_WAITING {
            return Err(BadParts::TooManyPending);
        }
        Ok(Self {
            next_id,
            outgoing,
            waiting,
            children,
            dialect: Dialect::newest(),
        })
    }

    /// The id the next request gets.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// The session's member joined a process under `slot` (OpenSpec change
    /// `agents-shared-process`, decision 5): the next id moves into the
    /// slot's range, `slot × 2^32 + n`, unless it is already there. A
    /// continue into a new process runs it too; the old process's requests
    /// were forgotten at its end.
    pub fn rebase(&mut self, slot: Slot) {
        if !slot.holds(self.next_id) {
            self.next_id = slot.first_id();
        }
    }

    /// Whether the agent's request `id` waits on a person here, in the main
    /// log or a subagent's: a `$/cancel_request` naming it is this
    /// session's (decision 4).
    pub fn waits_on(&self, id: &Id) -> bool {
        self.waiting.values().any(|waiting| waiting.id == *id) || self.children.iter().any(|waiting| waiting.id == *id)
    }

    /// The core's requests awaiting a response, by id.
    pub fn outgoing(&self) -> &BTreeMap<u64, Purpose> {
        &self.outgoing
    }

    /// The agent's requests waiting on a person, by entry.
    pub fn waiting(&self) -> &BTreeMap<EntryId, Waiting> {
        &self.waiting
    }

    /// The waiting requests of kind `ask`, in entry order, each with its id.
    pub fn asked(&self, ask: Ask) -> impl Iterator<Item = (EntryId, &Id)> {
        self.waiting
            .iter()
            .filter(move |(_, waiting)| waiting.ask == ask)
            .map(|(entry, waiting)| (*entry, &waiting.id))
    }

    /// The ACP version the session speaks, which writes every line.
    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    /// The session now speaks `dialect`: `initialize`'s answer chose it, or
    /// a checkpoint recorded it.
    pub fn speak(&mut self, dialect: Dialect) {
        self.dialect = dialect;
    }

    /// Takes the next id for a request for `purpose`, awaiting its answer.
    fn request(&mut self, purpose: Purpose) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.outgoing.insert(id, purpose);
        id
    }

    /// Takes the next id for no request: tests standing in for a process
    /// whose greeting drew the id before the session's own requests, as a
    /// session's `initialize` did before OpenSpec change
    /// `agents-shared-process` (decision 4), so their ids stay as they were.
    #[cfg(test)]
    pub fn skip_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// `initialize` as the process's connection writes it
    /// (`share::Connection::greet`), under an id [`Self::skip_id`] takes,
    /// offering no terminals.
    #[cfg(test)]
    pub fn initialize(&mut self, version: &str) -> Vec<u8> {
        self.initialize_offering(version, false)
    }

    /// The same, offering the terminal methods when `terminals` is set
    /// (OpenSpec change `agents-client-terminals`).
    #[cfg(test)]
    pub fn initialize_offering(&mut self, version: &str, terminals: bool) -> Vec<u8> {
        let id = self.skip_id();
        Dialect::newest().encode(Request::Initialize {
            id,
            version,
            terminals,
        })
    }

    /// `authenticate` with the login method `method` (`agents-login`); the
    /// request's id is the one [`Request::Withdraw`] names.
    pub fn authenticate(&mut self, method: &str) -> Vec<u8> {
        let id = self.request(Purpose::Authenticate);
        self.dialect.encode(Request::Authenticate { id, method })
    }

    /// A new conversation in `cwd` (already absolute), with Brindle's own
    /// MCP server when `server` is it (`agents-mcp-server`, decision 3) and
    /// no other, and `directories` in its scope beside it; with
    /// `suggestions` off, the agent is asked not to predict the next prompt
    /// (`agents-air-extensions`, decision 8); `instructions` are added to
    /// its own (`agents-brindle-instructions`).
    pub fn new_session(
        &mut self,
        cwd: &str,
        directories: &[String],
        suggestions: Suggestions,
        server: Option<&McpServer>,
        instructions: Option<&str>,
    ) -> Vec<u8> {
        let id = self.request(Purpose::NewSession);
        self.dialect.encode(Request::NewSession {
            id,
            cwd,
            directories,
            suggestions,
            server,
            instructions,
        })
    }

    /// Continues conversation `session` in `cwd` (its own directory) with
    /// no replay, and `directories`, `suggestions`, `server`, and
    /// `instructions` as [`new_session`](Self::new_session) has them.
    pub fn resume(
        &mut self,
        session: &str,
        cwd: &str,
        directories: &[String],
        suggestions: Suggestions,
        server: Option<&McpServer>,
        instructions: Option<&str>,
    ) -> Vec<u8> {
        let id = self.request(Purpose::Resume);
        let how = Continued::Resume;
        self.dialect.encode(Request::Continue { id, how, session, cwd, directories, suggestions, server, instructions })
    }

    /// Continues conversation `session` in `cwd`, replayed first, as
    /// [`resume`](Self::resume).
    pub fn load(
        &mut self,
        session: &str,
        cwd: &str,
        directories: &[String],
        suggestions: Suggestions,
        server: Option<&McpServer>,
        instructions: Option<&str>,
    ) -> Vec<u8> {
        let id = self.request(Purpose::Load);
        let how = Continued::Load;
        self.dialect.encode(Request::Continue { id, how, session, cwd, directories, suggestions, server, instructions })
    }

    /// A page of the agent's conversations in `cwd` after `cursor`, for
    /// the client's request `req`, whose first `skip` rows the answer
    /// passes over; of the stage `index` names when the agent serves AIR's
    /// index (`agents-air-session-management`, decision 8).
    pub fn list(
        &mut self,
        req: RequestId,
        cwd: &str,
        cursor: Option<&str>,
        skip: u32,
        index: Option<ListStage>,
    ) -> Vec<u8> {
        let id = self.request(Purpose::List {
            req,
            agent: cursor.map(str::to_owned),
            skip,
        });
        self.dialect.encode(Request::List {
            id,
            cwd,
            cursor,
            index,
        })
    }

    /// Rewinds conversation `session` to its cursor `cursor`, the point of
    /// user entry `entry`, for the client's request `req`
    /// (`agents-air-session-management`, decision 4).
    pub fn rewind(&mut self, req: RequestId, entry: EntryId, session: &str, cursor: &str) -> Vec<u8> {
        let id = self.request(Purpose::Rewind { req: Some(req), entry, connected: false });
        self.dialect.encode(Request::Rewind { id, session, cursor })
    }

    /// The user entry a rewind out cuts from, if one is out.
    pub fn rewinding(&self) -> Option<EntryId> {
        self.outgoing.values().find_map(|purpose| match purpose {
            Purpose::Rewind { entry, .. } => Some(*entry),
            Purpose::RemoteControl(_)
            | Purpose::NewSession
            | Purpose::Prompt
            | Purpose::Steer { .. }
            | Purpose::Resume
            | Purpose::Load
            | Purpose::Authenticate
            | Purpose::List { .. }
            | Purpose::SetOption { .. }
            | Purpose::Starting
            | Purpose::SetTitle { .. }
            | Purpose::Close
            | Purpose::Fork { .. }
            | Purpose::Archive { .. }
            | Purpose::Rename { .. }
            | Purpose::StopTask { .. }
            | Purpose::Goal { .. } => None,
        })
    }

    /// Stops awaiting the rewind out, if one is: `Some` with its client
    /// request, when one waits, and whether Remote Control was reported on
    /// meanwhile.
    pub fn forget_rewind(&mut self) -> Option<(Option<RequestId>, bool)> {
        let (id, forgotten) = self.outgoing.iter().find_map(|(id, purpose)| match purpose {
            Purpose::Rewind { req, connected, .. } => Some((*id, (*req, *connected))),
            Purpose::RemoteControl(_)
            | Purpose::NewSession
            | Purpose::Prompt
            | Purpose::Steer { .. }
            | Purpose::Resume
            | Purpose::Load
            | Purpose::Authenticate
            | Purpose::List { .. }
            | Purpose::SetOption { .. }
            | Purpose::Starting
            | Purpose::SetTitle { .. }
            | Purpose::Close
            | Purpose::Fork { .. }
            | Purpose::Archive { .. }
            | Purpose::Rename { .. }
            | Purpose::StopTask { .. }
            | Purpose::Goal { .. } => None,
        })?;
        self.outgoing.remove(&id);
        Some(forgotten)
    }

    /// Remote Control was reported on: a rewind out doesn't take it.
    pub fn connected_meanwhile(&mut self) {
        for purpose in self.outgoing.values_mut() {
            if let Purpose::Rewind { connected, .. } = purpose {
                *connected = true;
            }
        }
    }

    /// Asks for `change` of Remote Control in conversation `session` by the
    /// prompt `text`, when its line is at most `room` bytes; otherwise
    /// `None`, and no id is taken.
    pub fn change_remote_control(&mut self, session: &str, text: &str, change: remote_control::Change, room: u64) -> Option<Vec<u8>> {
        let parts = [PromptPart::Text(text)];
        self.within(Purpose::RemoteControl(change), |id| Request::Prompt { id, session, parts: &parts }, room)
    }

    /// The change of Remote Control out, if one is.
    pub fn remote_control(&self) -> Option<&remote_control::Change> {
        self.outgoing.values().find_map(|purpose| if let Purpose::RemoteControl(change) = purpose { Some(change) } else { None })
    }

    /// The same, to change.
    pub fn remote_control_mut(&mut self) -> Option<&mut remote_control::Change> {
        self.outgoing.values_mut().find_map(|purpose| if let Purpose::RemoteControl(change) = purpose { Some(change) } else { None })
    }

    /// Stops awaiting the change of Remote Control out, giving it, if one
    /// is: its answer is then to no request.
    pub fn forget_remote_control(&mut self) -> Option<remote_control::Change> {
        let id = *self.outgoing.iter().find(|(_, purpose)| matches!(purpose, Purpose::RemoteControl(_)))?.0;
        match self.outgoing.remove(&id) {
            Some(Purpose::RemoteControl(change)) => Some(change),
            Some(_) | None => None,
        }
    }

    /// Forks conversation `session` in `cwd` at its cursor `cursor`, or
    /// whole without one, for the client's request `req` (decision 5).
    pub fn fork(&mut self, req: RequestId, session: &str, cwd: &str, cursor: Option<&str>) -> Vec<u8> {
        let id = self.request(Purpose::Fork { req });
        self.dialect.encode(Request::Fork {
            id,
            session,
            cwd,
            cursor,
        })
    }

    /// Whether a fork is out.
    pub fn forking(&self) -> bool {
        self.outgoing
            .values()
            .any(|purpose| matches!(purpose, Purpose::Fork { .. }))
    }

    /// Archives listed conversation `session`, or unarchives it when
    /// `archived` is false, for the client's request `req` (decision 6).
    pub fn archive(&mut self, req: RequestId, session: &str, archived: bool) -> Vec<u8> {
        let id = self.request(Purpose::Archive { req });
        self.dialect.encode(Request::Archive { id, session, archived })
    }

    /// Renames listed conversation `session` to `title`, already cleaned,
    /// for the client's request `req` (decision 7).
    pub fn rename(&mut self, req: RequestId, session: &str, title: &str) -> Vec<u8> {
        let id = self.request(Purpose::Rename { req });
        self.dialect.encode(Request::Rename { id, session, title })
    }

    /// Whether an archive or a rename of a listed conversation is out.
    pub fn managing(&self) -> bool {
        self.outgoing
            .values()
            .any(|purpose| matches!(purpose, Purpose::Archive { .. } | Purpose::Rename { .. }))
    }

    /// Stops a background task `task`, whose name is `name`, on ACP
    /// session `session`, the one it was published on, for the client's
    /// request `req` (`agents-air-background-work`, decision 8).
    pub fn stop_task(&mut self, req: RequestId, session: &str, task: &str, name: &str) -> Vec<u8> {
        let id = self.request(Purpose::StopTask {
            req,
            name: name.to_owned(),
        });
        self.dialect.encode(Request::StopTask { id, session, task })
    }

    /// Asks the agent to `action` conversation `session`'s goal, for the
    /// client's request `req` (`agents-air-background-work`, decision 12).
    pub fn goal(&mut self, req: RequestId, session: &str, action: GoalAction) -> Vec<u8> {
        let id = self.request(Purpose::Goal { req, action });
        self.dialect.encode(Request::Goal { id, session, action })
    }

    /// Stops awaiting every rewind, fork, archive, rename, task stop and
    /// goal action out, giving the client requests waiting on them, in id order.
    pub fn forget_managed(&mut self) -> Vec<RequestId> {
        let mut reqs = Vec::new();
        self.outgoing.retain(|_, purpose| match purpose {
            Purpose::Rewind { .. }
            | Purpose::Fork { .. }
            | Purpose::Archive { .. }
            | Purpose::Rename { .. }
            | Purpose::StopTask { .. }
            | Purpose::Goal { .. } => {
                reqs.extend(purpose.managed());
                false
            }
            Purpose::NewSession
            | Purpose::Prompt
            | Purpose::Steer { .. }
            | Purpose::Resume
            | Purpose::Load
            | Purpose::Authenticate
            | Purpose::List { .. }
            | Purpose::SetOption { .. }
            | Purpose::Starting
            | Purpose::SetTitle { .. }
            | Purpose::RemoteControl(_)
            | Purpose::Close => true,
        });
        reqs
    }

    /// The client request a list awaited by the agent answers, if one is.
    pub fn listing(&self) -> Option<RequestId> {
        self.outgoing.values().find_map(|purpose| match purpose {
            Purpose::List { req, .. } => Some(*req),
            Purpose::RemoteControl(_)
            | Purpose::NewSession
            | Purpose::Prompt
            | Purpose::Steer { .. }
            | Purpose::Resume
            | Purpose::Load
            | Purpose::Authenticate
            | Purpose::SetOption { .. }
            | Purpose::Starting
            | Purpose::SetTitle { .. }
            | Purpose::Close
            | Purpose::Rewind { .. }
            | Purpose::Fork { .. }
            | Purpose::Archive { .. }
            | Purpose::Rename { .. }
            | Purpose::StopTask { .. }
            | Purpose::Goal { .. } => None,
        })
    }

    /// Sets the option `key` names, which Brindle calls `option`, to
    /// `value` in conversation `session`.
    pub fn set_option(
        &mut self,
        session: &str,
        option: &str,
        key: &OptionKey,
        value: &OptionValue,
    ) -> Vec<u8> {
        let id = self.request(Purpose::SetOption {
            id: option.to_owned(),
            value: value.clone(),
        });
        self.dialect.encode(Request::SetOption {
            id,
            session,
            key,
            value,
        })
    }

    /// Sets the option `key` names, which Brindle calls `option`, to a
    /// starting value `value` in conversation `session` (OpenSpec change
    /// `agents-option-defaults`): a set as [`Rpc::set_option`]'s, awaited
    /// as [`Purpose::Starting`], whose option the applying phase holds.
    pub fn starting(
        &mut self,
        session: &str,
        key: &OptionKey,
        value: &OptionValue,
    ) -> Vec<u8> {
        let id = self.request(Purpose::Starting);
        self.dialect.encode(Request::SetOption {
            id,
            session,
            key,
            value,
        })
    }

    /// Whether a set of an option is awaited.
    pub fn setting(&self) -> bool {
        self.outgoing
            .values()
            .any(|purpose| matches!(purpose, Purpose::SetOption { .. }))
    }

    /// Renames conversation `session` to `title`, already cleaned.
    pub fn set_title(&mut self, session: &str, title: &str) -> Vec<u8> {
        let id = self.request(Purpose::SetTitle {
            title: title.to_owned(),
        });
        self.dialect.encode(Request::SetTitle { id, session, title })
    }

    /// Closes conversation `session`, which a clear left (OpenSpec change
    /// `agents-clear-rename`).
    pub fn close_session(&mut self, session: &str) -> Vec<u8> {
        let id = self.request(Purpose::Close);
        self.dialect.encode(Request::CloseSession { id, session })
    }

    /// Whether a rename of the conversation is awaited.
    pub fn renaming(&self) -> bool {
        self.outgoing
            .values()
            .any(|purpose| matches!(purpose, Purpose::SetTitle { .. }))
    }

    /// Stops awaiting any set of an option or rename of the conversation.
    pub fn forget_sets(&mut self) {
        self.outgoing.retain(|_, purpose| {
            !matches!(purpose, Purpose::SetOption { .. } | Purpose::SetTitle { .. })
        });
    }

    /// Stops awaiting the list, if one is out, giving its client request.
    pub fn forget_list(&mut self) -> Option<RequestId> {
        let req = self.listing()?;
        self.outgoing.retain(|_, purpose| !matches!(purpose, Purpose::List { .. }));
        Some(req)
    }

    /// A prompt of `parts`, the user's text first, whatever its size: the
    /// session sends one through [`Self::prompt_within`].
    #[cfg(test)]
    pub fn prompt(&mut self, session: &str, parts: &[PromptPart<'_>]) -> Vec<u8> {
        let id = self.request(Purpose::Prompt);
        self.dialect.encode(Request::Prompt { id, session, parts })
    }

    /// The same, when its line is at most `room` bytes (OpenSpec change
    /// `agents-shared-process`, decision 12); otherwise `None`, and no id
    /// is taken, so the prompt waits for room.
    pub fn prompt_within(&mut self, session: &str, parts: &[PromptPart<'_>], room: u64) -> Option<Vec<u8>> {
        self.within(Purpose::Prompt, |id| Request::Prompt { id, session, parts }, room)
    }

    /// A message of `parts` for the running turn (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 5), when its line is at
    /// most `room` bytes; otherwise `None`, and no id is taken.
    pub fn steer_within(&mut self, session: &str, parts: &[PromptPart<'_>], room: u64) -> Option<Vec<u8>> {
        self.within(Purpose::Steer { stopped: false }, |id| Request::Steer { id, session, parts }, room)
    }

    /// The line `request` makes with the next id, awaited for `purpose`,
    /// when it is at most `room` bytes.
    fn within<'a>(&mut self, purpose: Purpose, request: impl FnOnce(u64) -> Request<'a>, room: u64) -> Option<Vec<u8>> {
        let id = self.next_id;
        let line = self.dialect.encode(request(id));
        if line.len() as u64 > room {
            return None;
        }
        let taken = self.request(purpose);
        debug_assert_eq!(taken, id);
        Some(line)
    }

    /// Whether a message given to the running turn awaits its answer.
    pub fn steering(&self) -> bool {
        self.steer_out().is_some()
    }

    /// The id of the request that gave a message to the running turn, while
    /// its answer is awaited.
    pub fn steer_out(&self) -> Option<u64> {
        self.outgoing
            .iter()
            .find_map(|(id, purpose)| matches!(purpose, Purpose::Steer { .. }).then_some(*id))
    }

    /// The person stopped the agent: a message out to its turn starts none
    /// of its own ([`Purpose::Steer`]). Whether this says anything new.
    pub fn stop_steer(&mut self) -> bool {
        let mut marked = false;
        for purpose in self.outgoing.values_mut() {
            if *purpose == (Purpose::Steer { stopped: false }) {
                *purpose = Purpose::Steer { stopped: true };
                marked = true;
            }
        }
        marked
    }

    /// Stops awaiting the answer about a message given to the turn.
    pub fn forget_steer(&mut self) {
        self.outgoing.retain(|_, purpose| !matches!(purpose, Purpose::Steer { .. }));
    }

    /// The request a response or error answers, which is then no longer
    /// awaited; `None` for an id the core isn't waiting on (a string, a
    /// number it never sent, one already answered).
    pub fn answered(&mut self, id: &Id) -> Option<Purpose> {
        self.outgoing.remove(&id.as_u64()?)
    }

    /// Stops awaiting every request for `purpose` (a prompt whose response
    /// a truncated tail may have lost), saying whether one was awaited.
    pub fn forget(&mut self, purpose: Purpose) -> bool {
        let before = self.outgoing.len();
        self.outgoing.retain(|_, awaited| *awaited != purpose);
        self.outgoing.len() != before
    }

    /// Stops awaiting the request `id` (a cancelled `authenticate`), so a
    /// later answer to it matches nothing; what it was for, or `None` when
    /// it wasn't awaited.
    pub fn forget_id(&mut self, id: u64) -> Option<Purpose> {
        self.outgoing.remove(&id)
    }

    /// The id of the awaited request for `purpose`, the lowest when there
    /// are several.
    pub fn awaited(&self, purpose: Purpose) -> Option<u64> {
        self.outgoing
            .iter()
            .find_map(|(id, awaited)| (*awaited == purpose).then_some(*id))
    }

    /// Forgets every request awaited and takes every request waiting on a
    /// person, in entry order, each with its cancelled answer's bytes; the
    /// next id is kept. For an agent process this session is done with
    /// (OpenSpec change `agents-process-lifecycle`, decision 1): its
    /// requests mean nothing to a new one, whose ids must not repeat them.
    pub fn close(&mut self) -> Vec<Cancelled> {
        self.outgoing.clear();
        self.cancel_waiting()
    }

    /// Keeps a request of kind `ask`, shown as `entry`, until it is
    /// answered. Past the cap, for both kinds together, it isn't kept, and
    /// the caller answers it as its kind is cancelled.
    pub fn hold(&mut self, entry: EntryId, id: Id, ask: Ask) -> Result<(), Full> {
        if self.waiting.len() + self.children.len() >= MAX_WAITING {
            return Err(Full);
        }
        self.waiting.insert(entry, Waiting { id, ask });
        Ok(())
    }

    /// Keeps a permission request shown as `entry` in subagent `thread`'s
    /// log until it is answered, within the same cap as [`Self::hold`].
    pub fn hold_child(&mut self, thread: ThreadId, entry: EntryId, id: Id) -> Result<(), Full> {
        if self.waiting.len() + self.children.len() >= MAX_WAITING {
            return Err(Full);
        }
        self.children.push(ChildWaiting { thread, entry, id });
        Ok(())
    }

    /// The permission requests waiting in subagents' logs, in the order
    /// they came.
    pub fn children_waiting(&self) -> &[ChildWaiting] {
        &self.children
    }

    /// Whether the request shown as `entry` in subagent `thread`'s log
    /// waits on a person.
    pub fn child_waits(&self, thread: ThreadId, entry: EntryId) -> bool {
        self.children.iter().any(|held| (held.thread, held.entry) == (thread, entry))
    }

    /// The entries of the permission requests waiting in subagent
    /// `thread`'s log, in entry order.
    pub fn child_waiting(&self, thread: ThreadId) -> impl Iterator<Item = EntryId> + '_ {
        self.children.iter().filter(move |held| held.thread == thread).map(|held| held.entry)
    }

    /// Takes the request shown as `entry` in subagent `thread`'s log.
    fn take_child(&mut self, thread: ThreadId, entry: EntryId) -> Option<Id> {
        let at = self.children.iter().position(|held| (held.thread, held.entry) == (thread, entry))?;
        Some(self.children.remove(at).id)
    }

    /// Answers the permission request shown as `entry` in subagent
    /// `thread`'s log with `option`, or `cancelled` with none; `None` when
    /// it isn't waiting.
    pub fn answer_child_permission(
        &mut self,
        thread: ThreadId,
        entry: EntryId,
        option: Option<&str>,
    ) -> Option<Vec<u8>> {
        let id = self.take_child(thread, entry)?;
        Some(self.dialect.encode(Request::PermissionAnswer { id: &id, option }))
    }

    /// Every permission request waiting in a subagent's log, answered
    /// cancelled: its thread and entry, and the answer's bytes. A cancel
    /// during a turn and the agent's end both take them
    /// (`agents-air-background-work`, decision 8).
    pub fn cancel_children(&mut self) -> Vec<(ThreadId, EntryId, Vec<u8>)> {
        let held = std::mem::take(&mut self.children);
        held.into_iter()
            .map(|ChildWaiting { thread, entry, id }| {
                let answer = self.dialect.encode(Request::PermissionAnswer { id: &id, option: None });
                (thread, entry, answer)
            })
            .collect()
    }

    /// The agent's `$/cancel_request` for a permission request waiting in
    /// a subagent's log: its thread and entry, and its cancelled answer's
    /// bytes; `None` when none has that id.
    pub fn withdraw_child(&mut self, id: &Id) -> Option<(ThreadId, EntryId, Vec<u8>)> {
        let at = self.children.iter().position(|held| held.id == *id)?;
        let ChildWaiting { thread, entry, id } = self.children.remove(at);
        let answer = self.dialect.encode(Request::PermissionAnswer { id: &id, option: None });
        Some((thread, entry, answer))
    }

    /// Takes the waiting request shown as `entry` when it is of kind `ask`.
    fn take(&mut self, entry: EntryId, ask: Ask) -> Option<Id> {
        match self.waiting.get(&entry) {
            Some(waiting) if waiting.ask == ask => self.waiting.remove(&entry).map(|waiting| waiting.id),
            Some(_) | None => None,
        }
    }

    /// Answers the permission request shown as `entry` with `option`, or
    /// `cancelled` with none; `None` when it isn't waiting (answered,
    /// withdrawn, or never one).
    pub fn answer_permission(&mut self, entry: EntryId, option: Option<&str>) -> Option<Vec<u8>> {
        let id = self.take(entry, Ask::Permission)?;
        Some(
            self.dialect
                .encode(Request::PermissionAnswer { id: &id, option }),
        )
    }

    /// Answers the form shown as `entry` with `answer`; `None` when it
    /// isn't waiting (answered, withdrawn, or never one).
    pub fn answer_question(&mut self, entry: EntryId, answer: Answer<'_>) -> Option<Vec<u8>> {
        let id = self.take(entry, Ask::Question)?;
        Some(
            self.dialect
                .encode(Request::ElicitationAnswer { id: &id, answer }),
        )
    }

    /// Answers the waiting request shown as `entry` as its kind is
    /// cancelled; `None` when nothing waits there.
    pub fn cancel_one(&mut self, entry: EntryId) -> Option<Cancelled> {
        let waiting = self.waiting.remove(&entry)?;
        Some(cancelled(self.dialect, entry, waiting))
    }

    /// Answers every waiting request as its kind is cancelled (after a
    /// `session/cancel`), in entry order.
    pub fn cancel_waiting(&mut self) -> Vec<Cancelled> {
        let dialect = self.dialect;
        std::mem::take(&mut self.waiting)
            .into_iter()
            .map(|(entry, waiting)| cancelled(dialect, entry, waiting))
            .collect()
    }

    /// The entries of the requests of kind `ask` waiting, in entry order:
    /// one side of the reducer's invariant that the log's pending
    /// permission requests and waiting questions are exactly these
    /// (`agents-process-lifecycle` decision 3).
    #[cfg(test)]
    pub fn waiting_entries(&self, ask: Ask) -> Vec<EntryId> {
        self.asked(ask).map(|(entry, _)| entry).collect()
    }

    /// The agent's `$/cancel_request` for one of its waiting requests:
    /// answers it as its kind is cancelled and says which entry and kind it
    /// was; `None` when no waiting request has that id.
    pub fn withdraw(&mut self, id: &Id) -> Option<Cancelled> {
        let entry = self
            .waiting
            .iter()
            .find_map(|(entry, waiting)| (waiting.id == *id).then_some(*entry))?;
        self.cancel_one(entry)
    }
}

/// `waiting`, shown as `entry`, answered as its kind is cancelled.
fn cancelled(dialect: Dialect, entry: EntryId, waiting: Waiting) -> Cancelled {
    let Waiting { id, ask } = waiting;
    let answer = match ask {
        Ask::Permission => dialect.encode(Request::PermissionAnswer { id: &id, option: None }),
        Ask::Question => dialect.encode(Request::ElicitationAnswer {
            id: &id,
            answer: Answer::Cancel,
        }),
    };
    Cancelled { entry, ask, answer }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::envelope::{Message, decode};
    use crate::acp::forms::Refusal;
    use brindle_remote_protocol::serde_json::{self, Value, json};
    use brindle_transcript::FormValue;

    // The lines the core writes outside `Rpc`, in the dialect it speaks.
    fn cancel(session: &str) -> Vec<u8> {
        Dialect::newest().encode(Request::Cancel { session })
    }

    fn cancel_request(id: u64) -> Vec<u8> {
        Dialect::newest().encode(Request::Withdraw { id })
    }

    fn permission_answer(id: &Id, option: Option<&str>) -> Vec<u8> {
        Dialect::newest().encode(Request::PermissionAnswer { id, option })
    }

    fn form_cancel(id: &Id) -> Vec<u8> {
        Dialect::newest().encode(Request::ElicitationAnswer {
            id,
            answer: Answer::Cancel,
        })
    }

    fn error(id: Option<&Id>, refusal: Refusal) -> Vec<u8> {
        Dialect::newest().encode(Request::Error { id, refusal })
    }

    fn text(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The line the capture script sent for `prefix`, as Brindle would.
    fn captured(capture: &str, prefix: &str) -> String {
        capture
            .lines()
            .filter_map(|line| line.strip_prefix("c>a\t"))
            .find(|line| line.starts_with(prefix))
            .map(|line| format!("{line}\n"))
            .unwrap_or_else(|| panic!("no {prefix}"))
    }

    const CLAUDE: &str = include_str!("../../tests/fixtures/acp/claude-code-acp-0.16.2-reject.log");
    const ANTIGRAVITY: &str =
        include_str!("../../tests/fixtures/acp/antigravity-1.5.16-reject.log");
    /// The capture made with `auth.terminal` advertised (`agents-login`
    /// task 1.1), whose `initialize` is Brindle's.
    const CLAUDE_AUTH: &str =
        include_str!("../../tests/fixtures/acp/claude-code-acp-0.16.2-auth-terminal.log");

    /// `agents-client-terminals` decision 1: offered, `terminal` follows
    /// `session` and the line is otherwise as before; the captures made
    /// offering it had it beside `auth` alone.
    #[test]
    fn initialize_offers_terminals_only_when_asked() {
        const CODEX_TERMINAL: &str =
            include_str!("../../tests/fixtures/acp/codex-acp-2.12.0-edit-run-terminal.log");
        let captured = captured(CODEX_TERMINAL, r#"{"jsonrpc":"2.0","id":1,"method":"initialize""#);
        assert!(captured.contains(r#""clientCapabilities":{"auth":{"terminal":true},"terminal":true}"#));
        let offered = text(&Rpc::new().initialize_offering("0.3.0", true)).to_owned();
        let plain = text(&Rpc::new().initialize_offering("0.3.0", false)).to_owned();
        assert_eq!(
            offered,
            plain.replace(r#""elicitation":{"form":{}},"_meta""#, r#""elicitation":{"form":{}},"terminal":true,"_meta""#)
        );
        assert_ne!(offered, plain);
        assert_eq!(plain, text(&Rpc::new().initialize("0.3.0")));
        let value: Value = serde_json::from_str(&offered).unwrap_or_default();
        assert_eq!(value["params"]["clientCapabilities"]["terminal"], json!(true));
        assert_eq!(value["params"]["clientCapabilities"].get("fs"), None);
    }

    #[test]
    fn initialize_asks_for_version_1_advertising_auth_terminal_and_boolean_options() {
        let mut rpc = Rpc::new();
        // The capture's line, from before the boolean capability
        // (`agents-commands`), the plan one (`agents-plans`), and the
        // compaction, predicted prompt and AIR ones
        // (`agents-air-extensions`), and the session cursors and AIR's index
        // and rewind (`agents-air-session-management`), and the session
        // notices (`agents-remote-control`), with them added beside `auth`.
        let earlier = captured(CLAUDE_AUTH, r#"{"jsonrpc":"2.0","id":1,"method":"initialize""#);
        assert_eq!(
            text(&rpc.initialize("0.3.0")),
            earlier.replace(
                r#"{"auth":{"terminal":true}}"#,
                r#"{"auth":{"terminal":true},"session":{"configOptions":{"boolean":{}},"compaction":{},"promptSuggestions":{},"cursors":{},"notices":{}},"plan":{},"elicitation":{"form":{}},"_meta":{"jetbrains":{"air":{"version":1,"capabilities":["diffPatch","sessionFailure","recommendedValue","loadReplayEnd","planContentDelta","sessionIndex","sessionRewind","asyncTasks","nativeSubagentSessions","backgroundSubagents"]}}}}"#
            )
        );
        assert_eq!(
            text(&Rpc::new().initialize("1.2.3")),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":1,\
             \"clientCapabilities\":{\"auth\":{\"terminal\":true},\
             \"session\":{\"configOptions\":{\"boolean\":{}},\"compaction\":{},\"promptSuggestions\":{},\"cursors\":{},\"notices\":{}},\"plan\":{},\"elicitation\":{\"form\":{}},\
             \"_meta\":{\"jetbrains\":{\"air\":{\"version\":1,\
             \"capabilities\":[\"diffPatch\",\"sessionFailure\",\"recommendedValue\",\"loadReplayEnd\",\"planContentDelta\",\"sessionIndex\",\"sessionRewind\",\
             \"asyncTasks\",\"nativeSubagentSessions\",\"backgroundSubagents\"]}}}},\
             \"clientInfo\":{\"name\":\"brindle\",\"version\":\"1.2.3\"}}}\n"
        );
        let value: Value = serde_json::from_str(text(&Rpc::new().initialize("1.2.3"))).unwrap_or_default();
        assert_eq!(value["params"]["clientCapabilities"]["_meta"]["jetbrains"]["air"]["version"], json!(1));
    }

    #[test]
    fn a_set_names_its_key_and_value_and_awaits_its_answer_out_of_the_checkpoint() {
        let mut rpc = Rpc::from_parts(9, BTreeMap::new(), BTreeMap::new(), Vec::new())
            .unwrap_or_else(|e| panic!("{e:?}"));
        let choice = OptionValue::Choice {
            value: "plan".into(),
        };
        let toggle = OptionValue::Toggle { on: true };
        let config = OptionKey::Config { id: "mode".into() };
        let fast = OptionKey::Config { id: "fast".into() };
        assert!(!rpc.setting());
        assert_eq!(
            text(&rpc.set_option("s1", "mode", &config, &choice)),
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"session/set_config_option\",\"params\":\
             {\"sessionId\":\"s1\",\"configId\":\"mode\",\"value\":\"plan\"}}\n"
        );
        assert_eq!(
            text(&rpc.set_option("s1", "fast", &fast, &toggle)),
            "{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"session/set_config_option\",\"params\":\
             {\"sessionId\":\"s1\",\"configId\":\"fast\",\"type\":\"boolean\",\"value\":true}}\n"
        );
        assert!(rpc.setting());
        assert_eq!(
            rpc.answered(&Id::number(9)),
            Some(Purpose::SetOption {
                id: "mode".into(),
                value: choice,
            })
        );
        rpc.forget_sets();
        assert!(!rpc.setting() && rpc.outgoing().is_empty());
        assert_eq!(rpc.next_id(), 11);
    }

    #[test]
    fn a_rename_is_set_title_awaited_until_answered_or_forgotten() {
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap_or_default();
        let mut rpc = Rpc::from_parts(4, BTreeMap::new(), BTreeMap::new(), Vec::new())
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!rpc.renaming());
        assert_eq!(
            text(&rpc.set_title("s1", "Build \"x\"")),
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/set_title\",\"params\":\
             {\"sessionId\":\"s1\",\"title\":\"Build \\\"x\\\"\"}}\n"
        );
        assert!(rpc.renaming() && !rpc.setting());
        assert_eq!(
            rpc.answered(&Id::number(4)),
            Some(Purpose::SetTitle {
                title: "Build \"x\"".into()
            })
        );
        assert!(!rpc.renaming());
        rpc.set_title("s1", "Again");
        rpc.forget_sets();
        assert!(!rpc.renaming() && rpc.outgoing().is_empty());
    }

    /// OpenSpec change `agents-clear-rename`, task 2.1: a close is
    /// `session/close` with the session's id, awaited until answered.
    #[test]
    fn a_close_is_session_close_awaited_until_answered() {
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap_or_default();
        let mut rpc = Rpc::from_parts(7, BTreeMap::new(), BTreeMap::new(), Vec::new())
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            text(&rpc.close_session("sess-\"old\"")),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"session/close\",\"params\":{\"sessionId\":\"sess-\\\"old\\\"\"}}\n"
        );
        assert_eq!(rpc.answered(&Id::number(7)), Some(Purpose::Close));
        assert!(rpc.outgoing().is_empty());
    }

    #[test]
    fn authenticate_names_the_method_and_awaits_its_answer() {
        let mut rpc = Rpc::from_parts(5, BTreeMap::new(), BTreeMap::new(), Vec::new())
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            text(&rpc.authenticate("oauth-personal")),
            "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"authenticate\",\"params\":{\"methodId\":\"oauth-personal\"}}\n"
        );
        assert_eq!(rpc.awaited(Purpose::Authenticate), Some(5));
        assert_eq!(rpc.answered(&Id::number(5)), Some(Purpose::Authenticate));
        assert_eq!(rpc.awaited(Purpose::Authenticate), None);
        // A method id is quoted as any text.
        assert_eq!(
            text(&rpc.authenticate("a\"b\n")),
            "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"authenticate\",\"params\":{\"methodId\":\"a\\\"b\\n\"}}\n"
        );
    }

    #[test]
    fn cancel_request_is_a_notification_naming_the_core_request() {
        assert_eq!(
            text(&cancel_request(5)),
            "{\"jsonrpc\":\"2.0\",\"method\":\"$/cancel_request\",\"params\":{\"requestId\":5}}\n"
        );
    }

    #[test]
    fn a_forgotten_id_matches_no_later_answer_and_keeps_the_others() {
        let mut rpc = Rpc::new();
        rpc.new_session("/", &[], Suggestions::On, None, None);
        rpc.authenticate("chat-gpt");
        assert_eq!(rpc.forget_id(2), Some(Purpose::Authenticate));
        assert_eq!(rpc.forget_id(2), None);
        assert_eq!(rpc.answered(&Id::number(2)), None);
        assert_eq!(
            rpc.outgoing().values().cloned().collect::<Vec<_>>(),
            [Purpose::NewSession]
        );
        // The ids go on past it.
        assert_eq!(rpc.next_id(), 3);
    }

    #[test]
    fn session_new_names_the_directory_and_no_mcp_servers() {
        let mut rpc = Rpc::new();
        rpc.initialize("0.3.0");
        assert_eq!(
            text(&rpc.new_session("/home/user/scratch", &[], Suggestions::On, None, None)),
            captured(CLAUDE, r#"{"jsonrpc":"2.0","id":2,"method":"session/new""#)
        );
    }

    #[test]
    fn resume_and_load_name_the_conversation_its_directory_and_no_mcp_servers() {
        let mut rpc = Rpc::from_parts(7, BTreeMap::new(), BTreeMap::new(), Vec::new())
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            text(&rpc.resume("sess-1", "/home/u/src", &[], Suggestions::On, None, None)),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"session/resume\",\"params\":\
             {\"sessionId\":\"sess-1\",\"cwd\":\"/home/u/src\",\"mcpServers\":[]}}\n"
        );
        assert_eq!(
            text(&rpc.load("sess-1", "C:\\Users\\u \"x\"", &[], Suggestions::On, None, None)),
            "{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"session/load\",\"params\":\
             {\"sessionId\":\"sess-1\",\"cwd\":\"C:\\\\Users\\\\u \\\"x\\\"\",\"mcpServers\":[]}}\n"
        );
        assert_eq!(
            rpc.outgoing()
                .iter()
                .map(|(id, p)| (*id, p.clone()))
                .collect::<Vec<_>>(),
            [(7, Purpose::Resume), (8, Purpose::Load)]
        );
    }

    #[test]
    fn a_prompt_is_one_text_block_in_the_session() {
        let want = captured(
            CLAUDE,
            r#"{"jsonrpc":"2.0","id":4,"method":"session/prompt""#,
        );
        let Ok(Message::Request { params, .. }) = decode(want.trim_end().as_bytes()) else {
            panic!("not a request");
        };
        let session = params["sessionId"].as_str().unwrap_or_default();
        let prompt = params["prompt"][0]["text"].as_str().unwrap_or_default();
        let mut rpc = Rpc::from_parts(4, BTreeMap::new(), BTreeMap::new(), Vec::new())
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(text(&say(&mut rpc, session, prompt)), want);
    }

    /// A prompt of `text` alone.
    fn say(rpc: &mut Rpc, session: &str, text: &str) -> Vec<u8> {
        rpc.prompt(session, &[PromptPart::Text(text)])
    }

    #[test]
    fn text_with_newlines_quotes_and_controls_stays_on_one_line() {
        let awkward = "line one\nline \"two\"\t\u{1b}[31m\u{2028}é";
        let bytes = say(&mut Rpc::new(), "s\n", awkward);
        assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(bytes.last(), Some(&b'\n'));
        let Ok(Message::Request { params, .. }) = decode(&bytes[..bytes.len() - 1]) else {
            panic!("not a request");
        };
        assert_eq!(
            params,
            json!({"sessionId": "s\n", "prompt": [{"type": "text", "text": awkward}]})
        );
    }

    #[test]
    fn cancel_is_a_notification_naming_the_session() {
        assert_eq!(
            text(&cancel("sess-1")),
            "{\"jsonrpc\":\"2.0\",\"method\":\"session/cancel\",\"params\":{\"sessionId\":\"sess-1\"}}\n"
        );
    }

    #[test]
    fn a_permission_answer_echoes_a_number_id_verbatim() {
        assert_eq!(
            text(&permission_answer(&Id::number(0), Some("reject"))),
            captured(CLAUDE, r#"{"jsonrpc":"2.0","id":0,"result""#)
        );
    }

    #[test]
    fn a_permission_answer_echoes_a_string_id_verbatim() {
        let id = Id::parse(&json!("1")).unwrap_or_else(|| panic!("not an id"));
        assert_eq!(
            text(&permission_answer(&id, Some("deny"))),
            captured(ANTIGRAVITY, r#"{"jsonrpc":"2.0","id":"1","result""#)
        );
    }

    #[test]
    fn a_cancelled_permission_answer_names_no_option() {
        assert_eq!(
            text(&permission_answer(&Id::number(7), None)),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n"
        );
    }

    #[test]
    fn an_unoffered_method_is_answered_32601() {
        assert_eq!(
            text(&error(Some(&Id::number(9)), Refusal::MethodNotFound)),
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"error\":{\"code\":-32601,\"message\":\"Method not found\"}}\n"
        );
    }

    #[test]
    fn an_unreadable_request_is_answered_32600_with_a_null_id() {
        assert_eq!(
            text(&error(None, Refusal::InvalidRequest)),
            "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request\"}}\n"
        );
    }

    #[test]
    fn every_line_the_core_writes_is_json_rpc_it_can_read_back() {
        let id = Id::parse(&json!("x")).unwrap_or_else(|| panic!("not an id"));
        let mut rpc = Rpc::new();
        for bytes in [
            rpc.initialize("0.3.0"),
            rpc.new_session("/", &[], Suggestions::On, None, None),
            rpc.new_session("/", &["/c\n".to_owned()], Suggestions::Off, None, None),
            rpc.resume("s\n", "/", &[], Suggestions::Off, None, None),
            rpc.load("s", "/\n", &["/c".to_owned()], Suggestions::On, None, None),
            say(&mut rpc, "s", "hi"),
            rpc.prompt(
                "s",
                &[
                    PromptPart::Text("hi"),
                    PromptPart::Link { uri: "file:///a\n", name: "a\"" },
                    PromptPart::Embedded { uri: "file:///c/1", name: "n", text: "x\n\u{1b}" },
                ],
            ),
            rpc.authenticate("m\n"),
            cancel("s"),
            cancel_request(9),
            permission_answer(&id, Some("a")),
            permission_answer(&id, None),
            error(Some(&id), Refusal::MethodNotFound),
            error(None, Refusal::InvalidRequest),
        ] {
            let body = bytes
                .strip_suffix(b"\n")
                .unwrap_or_else(|| panic!("no newline"));
            assert!(!body.contains(&b'\n'));
            let value: Value = serde_json::from_slice(body).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(value["jsonrpc"], "2.0");
        }
    }

    #[test]
    fn requests_get_ids_from_1_up_each_with_its_purpose() {
        let mut rpc = Rpc::new();
        rpc.new_session("/", &[], Suggestions::On, None, None);
        say(&mut rpc, "s", "hi");
        assert_eq!(rpc.next_id(), 3);
        assert_eq!(
            rpc.outgoing()
                .iter()
                .map(|(id, p)| (*id, p.clone()))
                .collect::<Vec<_>>(),
            [(1, Purpose::NewSession), (2, Purpose::Prompt)]
        );
    }

    /// A member joining a process under its slot (OpenSpec change
    /// `agents-shared-process`, decision 5) draws `slot × 2^32 + n`, and a
    /// rebase already in the slot's range changes nothing.
    #[test]
    fn a_rebase_moves_the_ids_into_the_slots_range_once() {
        let mut rpc = Rpc::new();
        let slot = Slot::new(3).unwrap_or(Slot::CONNECTION);
        rpc.rebase(slot);
        assert_eq!(rpc.next_id(), (3 << 32) + 1);
        rpc.new_session("/", &[], Suggestions::On, None, None);
        rpc.rebase(slot);
        assert_eq!(rpc.next_id(), (3 << 32) + 2, "the ids go on in the slot");
        assert_eq!(rpc.answered(&Id::number((3 << 32) + 1)), Some(Purpose::NewSession));
        // A continue into a new process, under another slot.
        rpc.rebase(Slot::new(4).unwrap_or(Slot::CONNECTION));
        assert_eq!(rpc.next_id(), (4 << 32) + 1);
    }

    /// A prompt goes only when its line fits the process's room
    /// (decision 12), and one that doesn't takes no id.
    #[test]
    fn a_prompt_within_its_room_takes_an_id_and_one_past_it_takes_none() {
        let mut rpc = Rpc::new();
        let parts = [PromptPart::Text("hi")];
        let len = rpc.prompt_within("s", &parts, u64::MAX).map_or(0, |line| line.len() as u64);
        assert_eq!(rpc.next_id(), 2);
        assert_eq!(rpc.prompt_within("s", &parts, len - 1), None);
        assert_eq!(rpc.next_id(), 2, "no id is taken");
        assert!(rpc.prompt_within("s", &parts, len).is_some(), "a line exactly the room fits");
        assert_eq!(rpc.outgoing().len(), 2);
    }

    /// `$/cancel_request` names a member's request when it waits on a
    /// person there (decision 4).
    #[test]
    fn a_cancel_names_a_session_only_when_it_waits_on_the_request() {
        let mut rpc = Rpc::new();
        assert!(!rpc.waits_on(&Id::number(7)));
        assert_eq!(rpc.hold(EntryId(3), Id::number(7), Ask::Permission), Ok(()));
        assert!(rpc.waits_on(&Id::number(7)));
        assert!(!rpc.waits_on(&Id::number(8)));
        assert_eq!(rpc.hold_child(ThreadId(1), EntryId(2), Id::number(8)), Ok(()));
        assert!(rpc.waits_on(&Id::number(8)), "a subagent's request is the session's too");
    }

    #[test]
    fn a_response_takes_its_request_once() {
        let mut rpc = Rpc::new();
        rpc.new_session("/", &[], Suggestions::On, None, None);
        assert_eq!(rpc.answered(&Id::number(1)), Some(Purpose::NewSession));
        assert_eq!(rpc.answered(&Id::number(1)), None);
        assert!(rpc.outgoing().is_empty());
    }

    #[test]
    fn a_response_to_an_id_never_sent_or_a_string_id_matches_nothing() {
        let mut rpc = Rpc::new();
        rpc.new_session("/", &[], Suggestions::On, None, None);
        let string = Id::parse(&json!("1")).unwrap_or_else(|| panic!("not an id"));
        assert_eq!(rpc.answered(&string), None);
        assert_eq!(rpc.answered(&Id::number(2)), None);
        assert_eq!(rpc.outgoing().len(), 1);
    }

    #[test]
    fn forgetting_a_purpose_drops_only_its_requests() {
        let mut rpc = Rpc::new();
        rpc.new_session("/", &[], Suggestions::On, None, None);
        say(&mut rpc, "s", "hi");
        assert!(rpc.forget(Purpose::Prompt));
        assert!(!rpc.forget(Purpose::Prompt));
        assert_eq!(
            rpc.outgoing().values().cloned().collect::<Vec<_>>(),
            [Purpose::NewSession]
        );
    }

    #[test]
    fn a_held_permission_is_answered_once_by_its_entry() {
        let mut rpc = Rpc::new();
        assert_eq!(rpc.hold(EntryId(4), Id::number(0), Ask::Permission), Ok(()));
        assert_eq!(
            rpc.answer_permission(EntryId(4), Some("allow")).as_deref(),
            Some(&b"{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"outcome\":{\"outcome\":\"selected\",\"optionId\":\"allow\"}}}\n"[..])
        );
        assert_eq!(rpc.answer_permission(EntryId(4), Some("allow")), None);
        assert_eq!(rpc.answer_permission(EntryId(5), None), None);
    }

    #[test]
    fn a_held_question_is_answered_once_by_its_entry_and_only_as_a_question() {
        let mut rpc = Rpc::new();
        assert_eq!(rpc.hold(EntryId(4), Id::number(0), Ask::Question), Ok(()));
        assert_eq!(rpc.answer_permission(EntryId(4), Some("allow")), None, "not a permission");
        let values = BTreeMap::from([("n".to_owned(), FormValue::Integer(2))]);
        assert_eq!(
            text(&rpc.answer_question(EntryId(4), Answer::Accept(&values)).unwrap_or_default()),
            "{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"action\":\"accept\",\"content\":{\"n\":2}}}\n"
        );
        assert_eq!(rpc.answer_question(EntryId(4), Answer::Decline), None);
        assert_eq!(rpc.hold(EntryId(5), Id::number(1), Ask::Permission), Ok(()));
        assert_eq!(rpc.answer_question(EntryId(5), Answer::Decline), None, "not a question");
        assert_eq!(rpc.waiting_entries(Ask::Permission), [EntryId(5)]);
    }

    #[test]
    fn ten_permissions_and_six_questions_fill_the_cap_and_answering_one_makes_room() {
        let mut rpc = Rpc::new();
        for n in 0..16 {
            let ask = if n < 10 { Ask::Permission } else { Ask::Question };
            assert_eq!(rpc.hold(EntryId(n + 1), Id::number(n), ask), Ok(()));
        }
        assert_eq!(rpc.hold(EntryId(17), Id::number(16), Ask::Question), Err(Full));
        assert_eq!(rpc.hold(EntryId(17), Id::number(16), Ask::Permission), Err(Full));
        assert_eq!(rpc.waiting().len(), MAX_WAITING);
        assert_eq!(rpc.waiting_entries(Ask::Question).len(), 6);
        assert!(rpc.answer_question(EntryId(16), Answer::Decline).is_some());
        assert_eq!(rpc.hold(EntryId(17), Id::number(16), Ask::Permission), Ok(()));
    }

    #[test]
    fn a_cancel_answers_every_waiting_request_by_its_kind_in_entry_order() {
        let mut rpc = Rpc::new();
        let string = Id::parse(&json!("b")).unwrap_or_else(|| panic!("not an id"));
        assert_eq!(rpc.hold(EntryId(9), string.clone(), Ask::Permission), Ok(()));
        assert_eq!(rpc.hold(EntryId(3), Id::number(1), Ask::Question), Ok(()));
        assert_eq!(
            rpc.cancel_waiting(),
            [
                Cancelled {
                    entry: EntryId(3),
                    ask: Ask::Question,
                    answer: form_cancel(&Id::number(1)),
                },
                Cancelled {
                    entry: EntryId(9),
                    ask: Ask::Permission,
                    answer: permission_answer(&string, None),
                },
            ]
        );
        assert!(rpc.waiting().is_empty());
        assert_eq!(
            text(&form_cancel(&Id::number(1))),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"action\":\"cancel\"}}\n"
        );
    }

    #[test]
    fn a_withdrawn_request_is_answered_by_its_kind_and_names_its_entry_and_kind() {
        let mut rpc = Rpc::new();
        assert_eq!(rpc.hold(EntryId(2), Id::number(0), Ask::Permission), Ok(()));
        assert_eq!(rpc.hold(EntryId(3), Id::number(1), Ask::Question), Ok(()));
        assert_eq!(
            rpc.withdraw(&Id::number(0)),
            Some(Cancelled {
                entry: EntryId(2),
                ask: Ask::Permission,
                answer: permission_answer(&Id::number(0), None),
            })
        );
        assert_eq!(rpc.withdraw(&Id::number(0)), None);
        assert_eq!(
            rpc.withdraw(&Id::number(1)),
            Some(Cancelled {
                entry: EntryId(3),
                ask: Ask::Question,
                answer: form_cancel(&Id::number(1)),
            })
        );
        assert_eq!(rpc.withdraw(&Id::number(1)), None);
    }

    #[test]
    fn closing_forgets_every_request_and_keeps_counting() {
        let mut rpc = Rpc::new();
        rpc.initialize("0.3.0");
        say(&mut rpc, "s", "hi");
        let string = Id::parse(&json!("p4")).unwrap_or_else(|| panic!("not an id"));
        assert_eq!(rpc.hold(EntryId(4), string.clone(), Ask::Question), Ok(()));
        assert_eq!(rpc.hold(EntryId(1), Id::number(0), Ask::Permission), Ok(()));
        // The waiting requests come back in entry order, each with its
        // cancelled answer by its kind.
        assert_eq!(
            rpc.close(),
            [
                Cancelled {
                    entry: EntryId(1),
                    ask: Ask::Permission,
                    answer: permission_answer(&Id::number(0), None),
                },
                Cancelled {
                    entry: EntryId(4),
                    ask: Ask::Question,
                    answer: form_cancel(&string),
                },
            ]
        );
        assert!(rpc.outgoing().is_empty() && rpc.waiting().is_empty());
        assert!(rpc.close().is_empty(), "nothing is closed twice");
        assert_eq!(rpc.answered(&Id::number(2)), None);
        assert_eq!(rpc.next_id(), 3);
        rpc.new_session("/", &[], Suggestions::On, None, None);
        assert_eq!(rpc.outgoing().keys().copied().collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn parts_round_trip_and_bad_parts_are_refused() {
        let mut rpc = Rpc::new();
        rpc.new_session("/", &[], Suggestions::On, None, None);
        assert_eq!(rpc.hold(EntryId(1), Id::number(0), Ask::Permission), Ok(()));
        assert_eq!(rpc.hold(EntryId(2), Id::number(1), Ask::Question), Ok(()));
        assert_eq!(rpc.hold_child(ThreadId(1), EntryId(1), Id::number(2)), Ok(()));
        let rebuilt = Rpc::from_parts(
            rpc.next_id(),
            rpc.outgoing().clone(),
            rpc.waiting().clone(),
            rpc.children_waiting().to_vec(),
        );
        assert_eq!(rebuilt, Ok(rpc.clone()));
        assert_eq!(
            Rpc::from_parts(1, rpc.outgoing().clone(), BTreeMap::new(), Vec::new()),
            Err(BadParts::IdNotBelowNext)
        );
        // A subagent's waiting requests count within the same bound.
        let children = (0..16)
            .map(|n| ChildWaiting { thread: ThreadId(1), entry: EntryId(n + 1), id: Id::number(n) })
            .collect();
        assert_eq!(
            Rpc::from_parts(2, BTreeMap::new(), rpc.waiting().clone(), children),
            Err(BadParts::TooManyPending)
        );
        let many = (0..17)
            .map(|n| {
                let ask = if n % 2 == 0 { Ask::Permission } else { Ask::Question };
                (EntryId(n + 1), Waiting { id: Id::number(n), ask })
            })
            .collect();
        assert_eq!(
            Rpc::from_parts(2, BTreeMap::new(), many, Vec::new()),
            Err(BadParts::TooManyPending)
        );
    }
}
