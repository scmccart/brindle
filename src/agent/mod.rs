//! Agent zones: an ACP agent session in the terminal server, shown as a
//! conversation instead of a terminal (`agent-zones`).
//!
//! [`transcript`] is Brindle's one door to `brindle-transcript`: every other
//! file reaches the transcript's types through it.
//!
//! The data flows from the connection's reader thread, where
//! [`sink::Sink`] folds each `TRANSCRIPT` frame into the [`shared`] fold,
//! to the [`Agent`] entity on the UI thread, which drains the sink's gate,
//! copies what changed into its [`model::ChatModel`] and sends what the
//! model decides, to the [`view::AgentView`], which draws the model and
//! never takes the fold's lock (`process R14`).

pub mod transcript;

// What an agent session's start asks for.
pub mod spawn;

// An agent's earlier conversations: the list, the plans and the palette's
// model (OpenSpec change `agents-session-list`).
pub mod conversations;

// Slash commands and session options: completion, the option commands,
// the options under the input and their palette (OpenSpec change
// `agents-commands`).
pub mod commands;

// File mentions: the `@` word in the prompt, and the text once its file is
// chosen (OpenSpec change `agents-file-mentions`).
pub mod mentions;

// Which permission rules a session gets, and which sessions get new ones after
// a reload (`agents-permission-rules`).
pub mod rules;

// Whether a close asks first, and what the confirmation says.
pub mod close;

// The fold the reader thread and the zone share.
pub mod shared;

// Markdown in agent messages and thoughts: the app's one door to the parser.
pub mod markdown;

// A table in a message or thought as Markdown or HTML, over what
// `markdown` reads of it (`agents-table-copy`).
pub mod table_copy;

// Syntax colours for code: languages, the scope map, the tokenizer and its
// cache (`agents-code-highlighting`).
pub mod highlight;

// A tool call's detail, summary, copy text and open state.
pub mod tool;

// What a pending permission request shows of what it approves
// (`agents-permission-command`).
pub mod asked;

// The chat model and the protocol gate.
pub mod model;

// What a login method offers, and what a terminal login runs.
pub mod login;

// The sink the connection's reader folds an agent session's transcript
// through, and its zone's end, which the `Agent` entity drains.
pub mod sink;

// The files an agent sent: showing them, downloads, and pictures
// (`agents-sent-files`), and decoding those within limits.
mod sent;
mod pictures;
pub use sent::sweep_downloads;

// The zone's view.
pub mod view;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use futures::StreamExt as _;
use gpui::{App, Context, EventEmitter, Subscription, Task};
use parking_lot::Mutex;

use crate::FirstPrompt;
use crate::agent::login::{AgentCommand, TerminalLogin};
use crate::agent::model::{
    Absorbed, AfterLogin, CancelLogin, ChatModel, Due, Fetch, First, KeyOutcome, LaunchChoice, Leaving, Link, ListDone,
    ListFor, Choose, LoginChoice, LoginZoneEnd, NotSent, Offer, OnChoosing, ProfileFound, QuestionReply, Replied, Sent, Splice,
    Submit, Tidy, Unqueue, ActionsKey, MessageActions, EpochSeconds,
};
use crate::server::agent::{ForkedConversation, ReplyError};
use crate::agent::commands::{CompletionKey, RenameRoute, ZoneCommand, ZoneRun};
use crate::agent::spawn::AgentSpawnRequest;
use crate::agent::shared::AgentShared;
use crate::agent::sink::{AgentEvent, Feed, Sink, Taker};
use crate::agent::spawn::{AgentRestartRequest, ChoosingDir, OpenedBy, agent_spawn_request, continuing_profile};
use crate::agent::transcript::{Conversation, EntryId, GoalAction, ThreadId};
use crate::config::{Config, Profile, Suggestions};
use crate::notify::osc::{Notice, Source};
use crate::agent_options::RememberedValue;
use brindle_remote_protocol::client::{
    KeptOption, OptionValue, PictureEdge, PromptAttachment, QuotaReader, Reply, RuleTried, RulesForm, StartingOption, UploadKind,
};
use brindle_remote_protocol::{RequestId, SessionId};
use crate::server::agent::ReadPurpose;
use crate::server::homes::{HostHomes, home_of};
use crate::server::{AgentStart, Host, HostHome, SessionKey, Unsupported};
use crate::settings::Settings;
use crate::start_dir::remote_default;
use crate::terminal::process::LOCAL_PATH_STYLE;
use crate::terminal::{start_base, start_secrets, start_wait};
use crate::zone_feed::pace::{self, Pace};
use crate::zone_feed::ZoneEvent;
use brindle_term_core::status::State;

/// The requests an agent zone sends its session: the terminal server's
/// [`crate::server::AgentLink`], or a test's fake. Each returns the
/// request's id, which its answer comes back under, or why nothing was
/// sent ([`NotSent`], which the model decides on: [`ChatModel::not_sent`]).
pub trait Requests {
    /// `AGENT_PROMPT` with its attachments, each a link or an upload
    /// [`Requests::upload`] numbered.
    fn prompt(&self, text: &str, attachments: Vec<PromptAttachment>) -> Result<RequestId, NotSent>;
    /// Keeps an attachment for the next prompt, uploaded in pieces off the
    /// UI thread (OpenSpec change `agents-prompt-images`, decision 6): the
    /// request's id is its upload number, its progress comes as
    /// [`AgentEvent::UploadProgress`], and its one reply says whether it
    /// was kept.
    fn upload(&self, kind: UploadKind, name: &str, bytes: Arc<[u8]>) -> Result<RequestId, NotSent>;
    /// Stops upload `request`: nothing of it is kept, and no reply comes.
    fn stop_upload(&self, request: RequestId);
    /// Reads a kept attachment to byte `until` (`AGENT_READ_ATTACHMENT`):
    /// its pieces come in order as [`AgentEvent::Attachment`]s, in place of
    /// a reply, each under this request (OpenSpec change
    /// `remotes-pace-transfers`, decision 4).
    fn read_attachment(&self, id: u64, until: u64) -> Result<RequestId, NotSent>;
    /// Reads the server's copy `id` of a file the agent sent from `offset`
    /// to its end, as [`Requests::read_attachment`] does an attachment
    /// (OpenSpec change `agents-sent-files`, decision 5). Never held for the
    /// next link ([`NotSent::LinkDown`]). With `within`, of the small picture
    /// that the server makes of it (OpenSpec change
    /// `agents-small-thumbnails`), on a core that offers them alone
    /// ([`NotSent::NotOffered`]).
    fn read_sent(&self, id: u64, offset: u64, purpose: ReadPurpose, within: Option<PictureEdge>) -> Result<RequestId, NotSent>;
    /// Whether the session's core makes small pictures of sent images (its
    /// `WELCOME`'s `small_pictures`).
    fn offers_small_pictures(&self) -> bool;
    /// What read `request` gave was taken up to byte `upto`: a zone that
    /// says nothing is given no more after a while.
    fn read_taken(&self, request: RequestId, upto: u64);
    /// Read `request` isn't wanted any more: nothing more of it comes. One
    /// that is over is nothing.
    fn drop_read(&self, request: RequestId);
    /// Searches the session's directory for files matching `query`
    /// (`AGENT_FIND_FILES`, OpenSpec change `agents-file-mentions`): they
    /// come as [`AgentEvent::Files`] in place of a reply. Never sent while
    /// the link is down or on a core that doesn't offer it
    /// ([`NotSent::NotOffered`]).
    fn find_files(&self, query: &str) -> Result<RequestId, NotSent>;
    fn resend(&self) -> Result<RequestId, NotSent>;
    fn unqueue(&self) -> Result<RequestId, NotSent>;
    /// `AGENT_SEND_NOW` (OpenSpec change `agents-prompt-ghost-text-send-now`):
    /// the waiting prompt goes to the agent now, into the running turn or
    /// after the turn is stopped, as the core decides. Never sent on a core
    /// that doesn't offer it ([`NotSent::NotOffered`]).
    fn send_now(&self) -> Result<RequestId, NotSent>;
    /// Whether the session's core takes `AGENT_SEND_NOW` (its `WELCOME`'s
    /// `send_now`).
    fn offers_send_now(&self) -> bool;
    /// `AGENT_REMOTE` (OpenSpec change `agents-remote-control`): the agent
    /// is asked to turn its Remote Control on or off, and its state comes as
    /// transcript events. Never sent on a core that doesn't take it
    /// ([`NotSent::NotOffered`]).
    fn change_remote_control(&self, on: bool) -> Result<RequestId, NotSent>;
    /// Whether the session's core takes `AGENT_REMOTE` (its `WELCOME`'s
    /// `remote`).
    fn takes_remote_control(&self) -> bool;
    /// `AGENT_RULES` (OpenSpec change `agents-permission-rules`): the session,
    /// started with `profile`, is given its permission rules. `None` when this
    /// link gave it these already. Never sent on a core that doesn't take them
    /// ([`NotSent::NotOffered`]).
    fn give_rules(&self, profile: &str, rules: &RulesForm) -> Result<Option<RequestId>, NotSent>;
    /// `AGENT_RULES_PAUSE`: the session's rules stop deciding, or decide
    /// again, and their state comes as a transcript event.
    fn pause_rules(&self, paused: bool) -> Result<RequestId, NotSent>;
    /// `AGENT_RULE_TRY`: what a rule could say to allow the permission request
    /// in entry `entry`, of subagent `thread`'s conversation when it is one's,
    /// and whether the filter `when` would allow it. The answer comes as
    /// [`AgentEvent::RuleTried`] in place of a reply. The server answers an
    /// older try with an error when a newer one took its place. Never held for
    /// the next link ([`NotSent::LinkDown`]).
    fn try_rule(&self, thread: Option<u32>, entry: u64, when: Option<&str>) -> Result<RequestId, NotSent>;
    /// Whether the session's core takes permission rules (its `WELCOME`'s
    /// `rules`); `None` until the session runs.
    fn takes_rules(&self) -> Option<bool>;
    fn answer(&self, entry: u64, option: Option<String>) -> Result<RequestId, NotSent>;
    /// `AGENT_REPLY` (OpenSpec change `agents-form-elicitation`): the
    /// question in entry `entry` answered with its values, or skipped.
    fn reply(&self, entry: u64, reply: Reply) -> Result<RequestId, NotSent>;
    /// `AGENT_CANCEL`, which has no answer.
    fn cancel(&self) -> Result<(), NotSent>;
    fn close(&self);
    fn detach_with(&self, layout: Option<serde_json::Value>);
    fn set_layout(&self, layout: Option<serde_json::Value>);
    fn id_and_key(&self) -> Option<(SessionId, Option<SessionKey>)>;
    /// Runs the session's ended agent again (`AGENT_RESTART`).
    fn restart(&self, request: AgentRestartRequest) -> Result<RequestId, NotSent>;
    /// Logs the agent in with its login method `method` (`AGENT_LOGIN`).
    fn login(&self, method: &str) -> Result<RequestId, NotSent>;
    /// Asks for the entries before `before`, within `max_bytes`
    /// (`AGENT_FETCH`): the page comes as a change before the reply. Never
    /// sent while the link is down ([`NotSent::LinkDown`]).
    fn fetch(&self, before: u64, max_bytes: u32) -> Result<RequestId, NotSent>;
    /// Asks for a page of the agent's conversations after `cursor`
    /// (`AGENT_LIST`), the archived ones when `archived`: the page comes as
    /// [`AgentEvent::Conversations`] in place of a reply (OpenSpec changes
    /// `agents-session-list` and `agents-air-session-management`).
    fn list(&self, cursor: Option<String>, archived: bool) -> Result<RequestId, NotSent>;
    /// Ends a choosing agent's wait (`AGENT_CHOOSE`): continues
    /// `conversation`, or starts a new one with `None`; the agent is asked
    /// for predicted prompts as `suggestions` says (`[agent]
    /// prompt_suggestions`, OpenSpec change `agents-air-extensions`); a
    /// conversation continued brings its `kept` values (OpenSpec change
    /// `agents-option-restore-fresh`).
    fn choose(&self, conversation: Option<String>, suggestions: Suggestions, kept: Vec<KeptOption>) -> Result<RequestId, NotSent>;
    /// Sets the session option whose id is `option` to `value`
    /// (`AGENT_SET_OPTION`, OpenSpec change `agents-commands`): the new
    /// value comes as an `Options` event once the agent answers.
    fn set_option(&self, option: &str, value: OptionValue) -> Result<RequestId, NotSent>;
    /// Gives the conversation the title `title` (`AGENT_SET_TITLE`,
    /// OpenSpec change `agents-session-info`): the title comes as a
    /// `Conversation` event once the agent answers.
    fn set_title(&self, title: &str) -> Result<RequestId, NotSent>;
    /// Puts away the session's plan `plan`, or every plan with `None`
    /// (`AGENT_DISMISS_PLAN`, OpenSpec change `agents-plans`): the plan
    /// goes with the change that removes it.
    fn dismiss_plan(&self, plan: Option<&str>) -> Result<RequestId, NotSent>;
    /// Sends user entry `entry`'s text and attachments again as a new
    /// prompt (`AGENT_RETRY`, OpenSpec change `agents-air-extensions`).
    fn retry(&self, entry: u64) -> Result<RequestId, NotSent>;
    /// Starts a new conversation with the running agent (`AGENT_CLEAR`,
    /// OpenSpec change `agents-clear-rename`), carrying the restart the
    /// core starts should the agent refuse a second conversation. Never
    /// sent to a core that doesn't offer it ([`NotSent::NotOffered`]).
    fn clear(&self, restart: Option<AgentRestartRequest>) -> Result<RequestId, NotSent>;
    /// Whether the session's core takes `AGENT_CLEAR` (its `WELCOME`'s
    /// `clear`).
    fn offers_clear(&self) -> bool;
    /// Rewinds the conversation to before user entry `entry`
    /// (`AGENT_REWIND`, OpenSpec change `agents-air-session-management`):
    /// the cut comes as transcript events before the reply. Never sent to
    /// a core that doesn't manage ([`NotSent::NotOffered`]), nor held for
    /// the next link.
    fn rewind(&self, entry: u64) -> Result<RequestId, NotSent>;
    /// Forks the conversation before user entry `entry`, or whole with
    /// `None` (`AGENT_FORK`): the new conversation comes as
    /// [`AgentEvent::Forked`] in place of a reply; as [`Requests::rewind`].
    fn fork(&self, entry: Option<u64>) -> Result<RequestId, NotSent>;
    /// Archives listed conversation `conversation`, or unarchives it
    /// (`AGENT_ARCHIVE`); as [`Requests::rewind`].
    fn archive(&self, conversation: &str, archived: bool) -> Result<RequestId, NotSent>;
    /// Gives listed conversation `conversation` the title `title`
    /// (`AGENT_RENAME`); as [`Requests::rewind`].
    fn rename(&self, conversation: &str, title: &str) -> Result<RequestId, NotSent>;
    /// Whether the session's core takes the four (its `WELCOME`'s
    /// `manage`).
    fn offers_manage(&self) -> bool;
    /// The session's remote host's home directory, once its core said it
    /// (its `WELCOME`'s `home`, OpenSpec change `agents-remote-home-paths`);
    /// `None` on this machine.
    fn home(&self) -> Option<HostHome>;
    /// Watches subagent conversation `thread`, or stops with `None`
    /// (`AGENT_WATCH`, OpenSpec change `agents-air-background-work`): its
    /// page comes as a change of the watched copy before the reply, then
    /// its live events. Never sent to a core that doesn't offer it
    /// ([`NotSent::NotOffered`]), nor held for the next link.
    fn watch(&self, thread: Option<u32>) -> Result<RequestId, NotSent>;
    /// Asks the agent to stop background task `task` (`AGENT_STOP_TASK`):
    /// its new state comes as a transcript event; as [`Requests::watch`].
    fn stop_task(&self, task: &str) -> Result<RequestId, NotSent>;
    /// Asks the agent to pause, resume or clear its goal (`AGENT_GOAL`):
    /// the goal's new snapshot comes as a transcript event; as
    /// [`Requests::watch`].
    fn goal(&self, action: GoalAction) -> Result<RequestId, NotSent>;
    /// Answers the permission request in entry `entry` of subagent
    /// `thread`'s conversation (`AGENT_PERMISSION` naming it); as
    /// [`Requests::watch`].
    fn answer_in(&self, thread: u32, entry: u64, option: Option<String>) -> Result<RequestId, NotSent>;
    /// Fetches subagent `thread`'s entries before `before` within
    /// `max_bytes` (`AGENT_FETCH` naming it): the page comes as a change
    /// of the watched copy before the reply; as [`Requests::watch`].
    fn fetch_in(&self, thread: u32, before: u64, max_bytes: u32) -> Result<RequestId, NotSent>;
    /// Asks the host to read the agent's limits by its own CLI
    /// (`QUOTA_READ` naming the session, OpenSpec change
    /// `agents-usage-antigravity`, decision 4), and `reader`, the zone's
    /// profile as the client has it, which the core reads the session
    /// with (one it adopted after a restart no longer knows the profile's
    /// environment): the read reaches the conversation, and the answer is
    /// let go. Never sent to a core that doesn't offer quota
    /// ([`NotSent::NotOffered`]), nor held for the next link.
    fn ask_quota(&self, reader: Option<QuotaReader>) -> Result<RequestId, NotSent>;
    /// Asks the host for directory `dir`'s git state (`GIT_STATUS`,
    /// OpenSpec change `agents-git-status`, decision 5), its reads running
    /// `command` (`[agent] git_command`): the read's answer, and every
    /// later read the core pushes for `dir`, come as [`AgentEvent::Git`]; a
    /// refusal as the request's reply. Never sent to a core that doesn't
    /// read git state ([`NotSent::NotOffered`], which the zone shows as
    /// unsupported), nor held for the next link.
    fn ask_git(&self, dir: String, command: Vec<String>) -> Result<RequestId, NotSent>;
}

/// Opens an agent zone's session on a host (`server::agent_link`), or a
/// test's fake: how a zone starts, attaches, and continues its conversation
/// in a new session.
pub(crate) type Connect = Box<dyn Fn(Host, AgentStart, Sink) -> Result<Box<dyn Requests>, Unsupported>>;

/// The terminal server's [`Connect`], this machine's being `local`.
/// `[agent] prompt_suggestions` as loaded (on without a config, as in a
/// test window).
fn prompt_suggestions(cx: &App) -> Suggestions {
    cx.try_global::<Settings>().map_or(Suggestions::On, |settings| settings.config.agent.suggestions())
}

/// `[agent] prompt_suggestions` as written, `None` when absent (or with no
/// config): what a start mirrors into Codex's own switch.
fn written_suggestions(cx: &App) -> Option<Suggestions> {
    cx.try_global::<Settings>().and_then(|settings| settings.config.agent.prompt_suggestions)
}

/// The permission rules of a session of the profile called `profile` on `host`,
/// as the config is now (OpenSpec change `agents-permission-rules`, decision
/// 8). With no config read yet, nothing is known of them: both lists are
/// broken, and nothing is allowed.
fn rules_form(profile: &str, host: &Host, cx: &App) -> RulesForm {
    match cx.try_global::<Settings>() {
        Some(settings) => rules::form_for(settings, profile, host),
        None => crate::config::Config::default().rules_form(false, profile, None, Vec::new()),
    }
}

fn server_connect(local: crate::server::LocalServer) -> Connect {
    Box::new(move |host, start, sink| {
        crate::server::agent_link(host, local.clone(), start, Box::new(sink))
            .map(|link| Box::new(link) as Box<dyn Requests>)
    })
}

impl Requests for crate::server::AgentLink {
    fn prompt(&self, text: &str, attachments: Vec<PromptAttachment>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::prompt(self, text, attachments)
    }

    fn upload(&self, kind: UploadKind, name: &str, bytes: Arc<[u8]>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::upload(self, kind, name, bytes)
    }

    fn stop_upload(&self, request: RequestId) {
        // A session that no longer runs has no upload to stop.
        crate::server::AgentLink::stop_upload(self, request).ok();
    }

    fn read_attachment(&self, id: u64, until: u64) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::read_attachment(self, id, until)
    }

    fn read_sent(&self, id: u64, offset: u64, purpose: ReadPurpose, within: Option<PictureEdge>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::read_sent(self, id, offset, purpose, within)
    }

    fn offers_small_pictures(&self) -> bool {
        crate::server::AgentLink::offers_small_pictures(self)
    }

    fn read_taken(&self, request: RequestId, upto: u64) {
        // The reads of a session that no longer runs are over.
        crate::server::AgentLink::read_taken(self, request, upto).ok();
    }

    fn drop_read(&self, request: RequestId) {
        crate::server::AgentLink::drop_read(self, request).ok();
    }

    fn find_files(&self, query: &str) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::find_files(self, query)
    }

    fn resend(&self) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::resend(self)
    }

    fn unqueue(&self) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::unqueue(self)
    }

    fn send_now(&self) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::send_now(self)
    }

    fn offers_send_now(&self) -> bool {
        crate::server::AgentLink::offers_send_now(self)
    }

    fn change_remote_control(&self, on: bool) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::change_remote_control(self, on)
    }

    fn takes_remote_control(&self) -> bool {
        crate::server::AgentLink::takes_remote_control(self)
    }

    fn give_rules(&self, profile: &str, rules: &RulesForm) -> Result<Option<RequestId>, NotSent> {
        crate::server::AgentLink::give_rules(self, profile, rules)
    }

    fn pause_rules(&self, paused: bool) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::pause_rules(self, paused)
    }

    fn try_rule(&self, thread: Option<u32>, entry: u64, when: Option<&str>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::try_rule(self, thread, entry, when)
    }

    fn takes_rules(&self) -> Option<bool> {
        crate::server::AgentLink::takes_rules(self)
    }

    fn answer(&self, entry: u64, option: Option<String>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::answer(self, entry, option)
    }

    fn reply(&self, entry: u64, reply: Reply) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::reply(self, entry, reply)
    }

    fn cancel(&self) -> Result<(), NotSent> {
        crate::server::AgentLink::cancel(self)
    }

    fn close(&self) {
        crate::server::AgentLink::close(self);
    }

    fn detach_with(&self, layout: Option<serde_json::Value>) {
        crate::server::AgentLink::detach_with(self, layout);
    }

    fn set_layout(&self, layout: Option<serde_json::Value>) {
        crate::server::AgentLink::set_layout(self, layout);
    }

    fn id_and_key(&self) -> Option<(SessionId, Option<SessionKey>)> {
        crate::server::AgentLink::id_and_key(self)
    }

    fn restart(&self, request: AgentRestartRequest) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::restart(self, request)
    }

    fn login(&self, method: &str) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::login(self, method)
    }

    fn fetch(&self, before: u64, max_bytes: u32) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::fetch(self, before, max_bytes)
    }

    fn list(&self, cursor: Option<String>, archived: bool) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::list(self, cursor, archived)
    }

    fn choose(&self, conversation: Option<String>, suggestions: Suggestions, kept: Vec<KeptOption>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::choose(self, conversation, suggestions, kept)
    }

    fn set_option(&self, option: &str, value: OptionValue) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::set_option(self, option, value)
    }

    fn set_title(&self, title: &str) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::set_title(self, title)
    }

    fn dismiss_plan(&self, plan: Option<&str>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::dismiss_plan(self, plan)
    }

    fn retry(&self, entry: u64) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::retry(self, entry)
    }

    fn clear(&self, restart: Option<AgentRestartRequest>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::clear(self, restart)
    }

    fn offers_clear(&self) -> bool {
        crate::server::AgentLink::offers_clear(self)
    }

    fn rewind(&self, entry: u64) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::rewind(self, entry)
    }

    fn fork(&self, entry: Option<u64>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::fork(self, entry)
    }

    fn archive(&self, conversation: &str, archived: bool) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::archive(self, conversation, archived)
    }

    fn rename(&self, conversation: &str, title: &str) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::rename(self, conversation, title)
    }

    fn offers_manage(&self) -> bool {
        crate::server::AgentLink::offers_manage(self)
    }

    fn home(&self) -> Option<HostHome> {
        crate::server::AgentLink::home(self)
    }

    fn watch(&self, thread: Option<u32>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::watch(self, thread)
    }

    fn stop_task(&self, task: &str) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::stop_task(self, task)
    }

    fn goal(&self, action: GoalAction) -> Result<RequestId, NotSent> {
        use brindle_remote_protocol::client::GoalAction as Wire;
        let action = match action {
            GoalAction::Pause => Wire::Pause,
            GoalAction::Resume => Wire::Resume,
            GoalAction::Clear => Wire::Clear,
        };
        crate::server::AgentLink::goal(self, action)
    }

    fn answer_in(&self, thread: u32, entry: u64, option: Option<String>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::answer_in(self, thread, entry, option)
    }

    fn fetch_in(&self, thread: u32, before: u64, max_bytes: u32) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::fetch_in(self, thread, before, max_bytes)
    }

    fn ask_quota(&self, reader: Option<QuotaReader>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::ask_quota(self, reader)
    }

    fn ask_git(&self, dir: String, command: Vec<String>) -> Result<RequestId, NotSent> {
        crate::server::AgentLink::ask_git(self, dir, command)
    }
}

/// What an [`Agent`] asks of its view, beside the status and title events
/// it shares with terminals ([`ZoneEvent`]); everything else the view
/// reads from the model when the agent notifies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentUpdate {
    /// The conversation's list changed, in order (`MessageScroller::splice`):
    /// its blocks, then the working row after them (OpenSpec change
    /// `agents-zone-focus-and-scroll`, decision 5).
    Splices(Vec<Splice>),
    /// The shown subagent's list changed (OpenSpec change
    /// `agents-air-background-work`): its scroller takes these splices,
    /// starting over empty first when `epoch` is newer than the one it
    /// holds ([`model::ChatModel::subagent_epoch`]).
    SubagentSplices { epoch: u64, splices: Vec<Splice> },
    /// A command of Brindle's own ran: the input empties.
    ClearDraft,
    /// The server took the prompt sent from the input ([`Agent::prompt`]),
    /// or a command remembered behind one ran: the first text the input
    /// handed over leaves it, and it keeps what was typed since.
    PromptTaken,
    /// Text the user didn't type goes into the input, before what they
    /// typed meanwhile: a first prompt that wasn't sent (design.md decision
    /// 3). Never anything from the slot.
    SetDraft(String),
    /// The completion list wrote into the input (OpenSpec change
    /// `agents-commands`): this text, the cursor at this byte.
    SetDraftAt(String, usize),
    /// Attachments with these markers went (removed, cleared, or sent with a
    /// prompt the server took): their tokens go from the input if they are
    /// still in it (`agents-prompt-paste-attachment`, decision 3).
    TakeTokens(Vec<u64>),
}

/// What an agent zone asks of its tab for a terminal login (OpenSpec
/// change `agents-login`, design decision 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginZone {
    /// Open a terminal zone beside the agent zone running this.
    Open(TerminalLogin),
    /// Close the login zone (Cancel login).
    Close,
}

/// What an agent zone asks of its window about its conversations (OpenSpec
/// change `agents-session-list`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentAsk {
    /// Open the conversations palette on the zone (Conversations…, or a
    /// `-r` launch's agent now choosing).
    Conversations,
    /// Open the options palette on the zone (OpenSpec change
    /// `agents-commands`, flag 7): every option (Agent Options…), or option
    /// `option`'s choices (a press under the input, an option command
    /// alone).
    Options { option: Option<String> },
    /// Ask for a path on the agent's host to attach (OpenSpec change
    /// `agents-prompt-context`, Attach File…).
    AttachFile,
    /// Close the zone as Close Zone does (OpenSpec change
    /// `agents-exit-command`, `/exit`): the window asks first when the
    /// agent is busy.
    Close,
    /// `/clear` while the agent works or waits for permission (OpenSpec
    /// change `agents-clear-rename`, decision 8): the window asks first,
    /// and clears ([`Agent::clear`]) once the user confirms.
    ConfirmClear,
    /// `/rename TITLE`: the zone's tab takes `TITLE` as its manual title,
    /// which renames the conversation as Rename Tab does.
    Rename(String),
    /// `/rename` alone: the window asks for the title, `initial` in the
    /// prompt, and renames as `/rename TITLE` does ([`Agent::rename`]).
    RenamePrompt { initial: String },
    /// The conversation was cleared now: the tab drops its manual title
    /// when the zone is its active one, and, when the agent lists its
    /// conversations (`listed`), the notice line says where the earlier
    /// one is.
    Cleared { listed: bool },
    /// Rewind on user entry `entry` (OpenSpec change
    /// `agents-air-session-management`, decision 10): the window asks
    /// first, and rewinds ([`Agent::rewind`]) once the user confirms.
    ConfirmRewind { entry: EntryId },
    /// `agent_rewind`: the window's palette of the messages to rewind to.
    RewindPalette,
    /// `agent_fork`: the window's palette of what to fork.
    ForkPalette,
    /// `agent_stop_task` (OpenSpec change `agents-air-background-work`,
    /// decision 10): the window's palette of the tasks the agent can stop.
    StopTaskPalette,
    /// `agent_show_sent_file` (OpenSpec change `agents-mcp-server`,
    /// decision 14): the window's palette of the sent files that can be
    /// shown in their folder.
    SentPalette,
    /// A fork made a conversation (`AGENT_FORKED`, decision 5): the window
    /// asks where to open it.
    Forked(Fork),
    /// `Open Config` in the `Rules` button's menu (OpenSpec change
    /// `agents-permission-rules`, decision 10).
    OpenConfig,
}

/// A fork's conversation in `cwd`, and whether the permission rules of the
/// session it was made in were paused, as its own then start (OpenSpec change
/// `agents-permission-rules`, decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fork {
    pub conversation: String,
    pub cwd: String,
    pub rules_paused: bool,
}

/// A conversations palette's archive or rename (OpenSpec change
/// `agents-air-session-management`) was answered: what it asked, and the
/// outcome, the server's words on a refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTidied(pub Tidy, pub Result<(), String>);

/// A line for the window's notice line: an attachment the zone refused
/// (OpenSpec change `agents-prompt-context`), a large paste it attached
/// (`agents-prompt-paste-attachment`), or another thing asked of it that
/// can't be done, a sent file that is gone for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachNotice(pub String);

/// A set the server refused (OpenSpec change `agents-commands`, flag 11),
/// or a rename (`agents-session-info`): its words, for the window's notice
/// line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionRefused(pub String);

/// The notice line's words when a rule was saved and its request still waits,
/// with no way to answer it now.
const ALLOWED_NOTHING: &str = "The rule is saved, but the request couldn't be answered: the session can't be reached.";

/// A list the palette asked for was answered: the page, or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentListed(pub Result<conversations::Page, String>);

/// What dropping `paths` attaches, read on a background task (`process
/// R13`; OpenSpec change `agents-prompt-images`, decision 6): each file's
/// draft, or its refusal's words. A directory is looked up here, and each
/// file's first bytes read: an image is read whole, a remote agent's text
/// too, each at most its limit and a byte; a local agent's text is a link.
pub(crate) fn read_dropped(paths: &[PathBuf], local: bool) -> Vec<Result<model::Draft, String>> {
    let dropped: Vec<model::Dropped> = paths.iter().map(|path| model::Dropped { path: path.clone(), dir: path.is_dir() }).collect();
    model::drop_plan(&dropped)
        .into_iter()
        .map(|step| match step {
            model::DropStep::Refuse { name, why } => Err(why.text(&name)),
            model::DropStep::Read { path, name } => read_dropped_file(&path, &name, local).map_err(|why| why.text(&name)),
        })
        .collect()
}

/// One dropped file's draft: its head read, then as much of it as
/// [`model::drop_read`] says, decided by [`model::dropped_file`].
fn read_dropped_file(path: &std::path::Path, name: &str, local: bool) -> Result<model::Draft, model::DropRefusal> {
    use std::io::Read as _;
    let unreadable = |error: std::io::Error| model::DropRefusal::Unreadable(error.to_string());
    let mut file = std::fs::File::open(path).map_err(unreadable)?;
    let size = file.metadata().map_err(unreadable)?.len();
    let mut head = Vec::new();
    (&mut file).take(transcript::IMAGE_HEAD as u64).read_to_end(&mut head).map_err(unreadable)?;
    let read_for = model::drop_read(&head, local);
    let read = match read_for.read_limit() {
        0 => Ok(Vec::new()),
        limit => {
            let mut bytes = head;
            let rest = limit.saturating_sub(bytes.len() as u64);
            file.take(rest).read_to_end(&mut bytes).map(|_| bytes).map_err(|error| error.to_string())
        }
    };
    model::dropped_file(name, &path.to_string_lossy(), read_for, size, read)
}

/// `profile`'s command on `host`, which a terminal login runs again: its
/// variable names ignore case where this machine's do, on this machine.
fn agent_command(profile: &Profile, host: &Host) -> AgentCommand {
    AgentCommand {
        program: profile.command.clone().unwrap_or_default(),
        args: profile.args.clone(),
        ignore_case: host.is_local() && crate::session_env::LOCAL_ENV_IGNORES_CASE,
    }
}

/// The zone's hold on its session.
enum Hold {
    /// The session's requests: everything the zone sends goes through
    /// them.
    Open(Box<dyn Requests>),
    /// The start failed (the server can't run agent sessions): there is
    /// nothing to send to.
    NoServer,
    /// The zone let its session go (closed it, or detached it on a quit):
    /// once is enough, and nothing more is sent.
    Left,
}

impl Hold {
    /// The hold of a zone started with `requests`, `None` when its start
    /// failed.
    fn of(requests: Option<Box<dyn Requests>>) -> Self {
        match requests {
            Some(requests) => Self::Open(requests),
            None => Self::NoServer,
        }
    }
}

/// What a new conversation's start sends over the profile's own values:
/// the ones the profile remembers, then a launch's.
#[derive(Clone, Copy)]
struct Starting<'a> {
    remembered: &'a [RememberedValue],
    launch: &'a [crate::LaunchOption],
}

/// An agent zone's session and its model: the entity that drains the
/// sink, decides through [`ChatModel`] and sends the requests.
pub struct Agent {
    model: ChatModel,
    /// The fold the reader thread writes, read only while absorbing a
    /// change (a leaf lock), never while rendering.
    shared: Arc<Mutex<AgentShared>>,
    hold: Hold,
    /// The profile's command, for the alerts.
    command: String,
    host: Host,
    directory: Option<PathBuf>,
    /// The profile the session was started with, when it isn't the zone's
    /// (a zone attached under a substitute profile): a continue looks this
    /// one up. `None`: the zone's own, following a rename.
    session_profile: Option<String>,
    connect: Connect,
    /// When the last whole draw was, for the frame gate (`pace::draw_wait`).
    last_draw: Option<Instant>,
    /// The timer that draws the growing entries a settled draw left, when
    /// their frame ends; dropped with the zone.
    draw_timer: Option<Task<()>>,
    /// What the user messages' actions read when they were last drawn
    /// (OpenSpec change `agents-air-session-management`): a change redraws
    /// them.
    actions_seen: Option<ActionsKey>,
    /// The user messages drawn with actions, and theirs.
    actions_drawn: Vec<(EntryId, MessageActions)>,
    /// When the zone asks its host to read Antigravity's limits (OpenSpec
    /// change `agents-usage-antigravity`, decision 4).
    quota_ask: model::QuotaAsk,
    /// The rule editor's try that is on its way (`AGENT_RULE_TRY`).
    rule_try: Option<RequestId>,
    /// How many times the zone's session was replaced by a new one, whose
    /// entries are numbered from the start again ([`Agent::session_number`]).
    renewed: u64,
    /// What is on its way for the files the agent sent, and their pictures'
    /// pixels (OpenSpec change `agents-sent-files`).
    sent: sent::SentTasks,
    /// The zone is shown: in the selected tab of an active window, as its
    /// workspace last said ([`Agent::set_shown`]).
    shown: bool,
    /// The start's secrets on their way, while they are: dropped with the
    /// zone, or replaced by another start's, which drops the start.
    _secrets_wait: Option<Task<()>>,
    /// A restart's secrets and base environment on their way
    /// ([`Agent::with_restart`]); dropped with the zone, or replaced by
    /// another restart's.
    _restart_wait: Option<Task<()>>,
    /// The start's base environment on its way to the session's thread
    /// ([`start_base`]), while it is; dropped with the zone, or replaced by
    /// another start's.
    _base_wait: Option<Task<()>>,
    /// The start's (or a restart's) id while its secrets haven't come:
    /// what [`Agent::waiting`] asks the secrets about.
    secrets_start: Option<crate::secrets::StartId>,
    /// Redraws the zone as the lock changes while its start waits.
    _secrets_watch: Option<gpui::Subscription>,
    /// The start's (or a restart's) wait for its base environment while it
    /// hasn't come (a start asks once its secrets, if any, have): what
    /// [`Agent::waiting`] asks the waits about, and what redraws the zone as
    /// the read's outcome changes.
    base: Option<start_base::BaseFollow>,
    /// The limit reader's secrets on their way, read without a prompt
    /// ([`Agent::ask_quota`]).
    _quota_secrets: Option<Task<()>>,
    _events: Task<()>,
    /// Hands the model `[agent]`'s tool policy on every config reload.
    _settings: Subscription,
    /// Follows what the hosts say of their home directories
    /// ([`Agent::home_learned`]).
    _homes: Subscription,
}

/// What the rule editor's try came to (`agents-permission-rules`, decision
/// 11): the server's answer, or why none came.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleTryAnswer(pub Result<RuleTried, ReplyError>);

impl EventEmitter<RuleTryAnswer> for Agent {}
impl EventEmitter<ZoneEvent> for Agent {}
impl EventEmitter<AgentUpdate> for Agent {}
impl EventEmitter<LoginZone> for Agent {}
impl EventEmitter<AgentAsk> for Agent {}
impl EventEmitter<AgentListed> for Agent {}
impl EventEmitter<AgentTidied> for Agent {}
impl EventEmitter<OptionRefused> for Agent {}
impl EventEmitter<AttachNotice> for Agent {}

impl Agent {
    /// Starts an agent of `profile` in a new session of `host`'s terminal
    /// server, in `cwd` (`-d`) or the profile's directory, else as
    /// `opened` says ([`spawn::directory`]), with a launch's `first`
    /// prompt, the values the profile remembers, `remembered` (OpenSpec
    /// change `agents-option-memory`), and the launch's starting values
    /// `launch` (`brindle agent -o`, over the others: OpenSpec change
    /// `agents-option-flags` decision 7). Returns at once; a session that
    /// can't start shows why.
    #[allow(clippy::too_many_arguments, reason = "the profile, host and directory, and what the launch asked")]
    pub fn spawn(
        profile: &Profile,
        host: &Host,
        cwd: Option<PathBuf>,
        opened: OpenedBy,
        first: Option<FirstPrompt>,
        remembered: &[RememberedValue],
        launch: &[crate::LaunchOption],
        cx: &mut Context<Self>,
    ) -> Self {
        let model = ChatModel::new(profile.name.clone(), first);
        let starting = Starting { remembered, launch };
        Self::spawned(model, profile, host, cwd, opened, starting, |request| request, cx)
    }

    /// Starts an agent of `profile` on `host` in `dir`, which a person chose
    /// in the directory palette (OpenSpec change `agents-directory-picker`
    /// decision 8): the server starts it there or refuses, never in the
    /// home directory instead, and the zone says why.
    pub fn spawn_in(profile: &Profile, host: &Host, dir: PathBuf, remembered: &[RememberedValue], cx: &mut Context<Self>) -> Self {
        let connect = server_connect(crate::server::LocalServer::get(cx).clone());
        Self::spawn_in_through(connect, profile, host, dir, remembered, cx)
    }

    /// [`Agent::spawn_in`] over `connect`, which starts the session.
    fn spawn_in_through(
        connect: Connect,
        profile: &Profile,
        host: &Host,
        dir: PathBuf,
        remembered: &[RememberedValue],
        cx: &mut Context<Self>,
    ) -> Self {
        let model = ChatModel::new(profile.name.clone(), None);
        let text = dir.to_string_lossy().into_owned();
        let starting = Starting { remembered, launch: &[] };
        let shape = move |request: AgentSpawnRequest| request.required(text);
        Self::spawned_through(connect, model, profile, host, Some(dir), OpenedBy::Window, starting, shape, cx)
    }

    /// Starts an agent of `profile` that chooses (OpenSpec change
    /// `agents-session-list` decision 1): initialized, it waits for a
    /// conversation to be chosen, then does what a launch's `launch` asked
    /// (`-c`, `-r`) and sends its `first` prompt once ready. In `cwd` as
    /// [`Self::spawn`] says; a new conversation chosen starts with the
    /// profile's values and `remembered`. A `Chosen` directory is the one a
    /// person chose, which the server starts the agent in or refuses, as
    /// [`Self::spawn_in`] has it (`agents-resume-asks-directory`).
    #[allow(clippy::too_many_arguments, reason = "the profile, host and directory, and what the launch asked")]
    pub fn spawn_choosing(
        profile: &Profile,
        host: &Host,
        cwd: ChoosingDir,
        opened: OpenedBy,
        first: Option<FirstPrompt>,
        launch: Option<LaunchChoice>,
        remembered: &[RememberedValue],
        cx: &mut Context<Self>,
    ) -> Self {
        let connect = server_connect(crate::server::LocalServer::get(cx).clone());
        Self::spawn_choosing_through(connect, profile, host, cwd, opened, first, launch, remembered, cx)
    }

    /// [`Agent::spawn_choosing`] over `connect`, which starts the session.
    #[allow(clippy::too_many_arguments, reason = "the profile, host and directory, what the launch asked, and the link")]
    fn spawn_choosing_through(
        connect: Connect,
        profile: &Profile,
        host: &Host,
        cwd: ChoosingDir,
        opened: OpenedBy,
        first: Option<FirstPrompt>,
        launch: Option<LaunchChoice>,
        remembered: &[RememberedValue],
        cx: &mut Context<Self>,
    ) -> Self {
        let home = dirs::home_dir();
        let remote_cwd = remote_default(&Settings::get(cx).config, host);
        let (asked, chosen) = match cwd {
            ChoosingDir::Asked(dir) => (dir, None),
            ChoosingDir::Chosen(dir) => {
                let text = dir.to_string_lossy().into_owned();
                (Some(dir), Some(text))
            }
        };
        let directory = spawn::directory(profile, host, asked.clone(), &opened, home.as_deref(), remote_cwd, LOCAL_PATH_STYLE);
        let model = ChatModel::choosing(profile.name.clone(), first, launch, Self::dir_shown(host, directory.as_deref(), cx));
        let starting = Starting { remembered, launch: &[] };
        Self::spawned_through(connect, model, profile, host, asked, opened, starting, move |request| request.choosing_in(chosen), cx)
    }

    /// Starts an agent of `profile` on `host` in `cwd` continuing the listed
    /// conversation `id` there (a conversation chosen from a list another
    /// zone's agent gave, decision 5): `SPAWN_AGENT` with the conversation,
    /// as a continue in a new session, bringing `kept`
    /// (`agents-option-restore-fresh`). `rules_paused` for a fork whose source's
    /// permission rules were (`agents-permission-rules`, decision 8).
    pub fn spawn_continuing(
        profile: &Profile,
        host: &Host,
        cwd: Option<PathBuf>,
        id: &str,
        kept: Vec<KeptOption>,
        rules_paused: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let home = dirs::home_dir();
        let remote_cwd = remote_default(&Settings::get(cx).config, host);
        let directory =
            spawn::directory(profile, host, cwd.clone(), &OpenedBy::Window, home.as_deref(), remote_cwd, LOCAL_PATH_STYLE);
        let model = ChatModel::new(profile.name.clone(), None);
        let (id, dir) = (id.to_string(), directory.map(|dir| dir.to_string_lossy().into_owned()));
        let shape = move |request: AgentSpawnRequest| {
            // The spawn's own directory when this machine can't say it (the
            // home directory on another host).
            let dir = dir.or_else(|| request.cwd.clone()).unwrap_or_default();
            AgentSpawnRequest { rules_paused, ..request.continuing_listed(&id, &dir, kept) }
        };
        let starting = Starting { remembered: &[], launch: &[] };
        let mut agent = Self::spawned(model, profile, host, cwd, OpenedBy::Window, starting, shape, cx);
        agent.model.drop_pending_options();
        agent
    }

    /// The starting values of a new conversation of `profile`
    /// ([`spawn::layered`]), logging the values its bound left out.
    fn starting_values(profile: &Profile, remembered: &[RememberedValue], launch: &[crate::LaunchOption]) -> Vec<StartingOption> {
        let (starting, dropped) = spawn::layered(profile, remembered, launch);
        if dropped > 0 {
            log::debug!("profile {:?}: {dropped} starting values left out, past the {} a start sends", profile.name, starting.len());
        }
        starting
    }

    /// `directory` as a reason or a title shows it ([`conversations::shown_dir`]):
    /// under `host`'s home with `~`, as far as its home is known now
    /// ([`home_of`]).
    pub fn dir_shown(host: &Host, directory: Option<&std::path::Path>, cx: &App) -> String {
        let home = home_of(host, cx).map(PathBuf::from);
        conversations::shown_dir(directory, home.as_deref(), host.path_style(LOCAL_PATH_STYLE))
    }

    /// A host said its home directory: what shows the zone's directory says
    /// it from home, and its git state is asked for if the directory
    /// couldn't be named before (OpenSpec change `agents-remote-home-paths`,
    /// decisions 1 and 4). The directory itself stays as it was written,
    /// since the zone starts its agents in it, whose `HOME` may be another.
    /// Nothing changes for a zone on another host.
    fn home_learned(&mut self, cx: &mut Context<Self>) {
        self.model.set_shown_dir(Self::dir_shown(&self.host, self.directory.as_deref(), cx));
        self.git_follow_dir(cx);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments, reason = "a start's model, profile, host and directory, and how its request is made")]
    fn spawned(
        model: ChatModel,
        profile: &Profile,
        host: &Host,
        cwd: Option<PathBuf>,
        opened: OpenedBy,
        starting: Starting<'_>,
        shape: impl FnOnce(AgentSpawnRequest) -> AgentSpawnRequest + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let connect = server_connect(crate::server::LocalServer::get(cx).clone());
        Self::spawned_through(connect, model, profile, host, cwd, opened, starting, shape, cx)
    }

    /// [`Agent::spawned`] over `connect`, which starts the session.
    #[allow(clippy::too_many_arguments, reason = "a start's model, profile, host and directory, how its request is made, and its link")]
    fn spawned_through(
        connect: Connect,
        model: ChatModel,
        profile: &Profile,
        host: &Host,
        cwd: Option<PathBuf>,
        opened: OpenedBy,
        starting: Starting<'_>,
        shape: impl FnOnce(AgentSpawnRequest) -> AgentSpawnRequest + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let home = dirs::home_dir();
        // A remote's own default directory, where nothing else names one.
        let remote_cwd = remote_default(&Settings::get(cx).config, host).map(str::to_owned);
        let directory =
            spawn::directory(profile, host, cwd.clone(), &opened, home.as_deref(), remote_cwd.as_deref(), LOCAL_PATH_STYLE);
        let (sink, feed) = Sink::new();
        let keeping = spawn::Keeping::of(host, &Settings::get(cx).config);
        let suggestions = written_suggestions(cx);
        // The profile's permission rules as they are now; a reload before the
        // session runs gives it the new ones then ([`Self::follow_rules`]).
        let rules = rules::form_of(Settings::get(cx), profile, host);
        // The profile's starting values with the remembered ones over them
        // and the launch's over both, for this start alone
        // (`agents-option-flags` decisions 5, 7; `agents-option-memory`
        // decisions 3, 8).
        let starting = Self::starting_values(profile, starting.remembered, starting.launch);
        let (asked, on_thread) = Self::ask_secrets(profile, host, cx);
        let (base, deferred) = Self::plan_base(host, cx);
        let request = {
            let (profile, host, options) = (profile.clone(), host.clone(), starting.clone());
            // Built on the session's thread, as a terminal's spawn request
            // is: it waits there for the base environment (the user's
            // current variables on Windows) and for the start's secrets.
            Box::new(move || {
                let home = dirs::home_dir();
                let vars = Self::base_vars(base)?;
                let request = agent_spawn_request(
                    &profile,
                    &host,
                    cwd,
                    &opened,
                    vars,
                    home.as_deref(),
                    remote_cwd.as_deref(),
                    crate::session_env::LOCAL_ENV_IGNORES_CASE,
                    LOCAL_PATH_STYLE,
                );
                let request = AgentSpawnRequest { options, ..request }.keeping(keeping).suggesting(suggestions).ruled_by(rules, false);
                let mut request = shape(request);
                if let Some(on_thread) = on_thread {
                    on_thread.fill(&mut request.env)?;
                }
                Some(request)
            })
        };
        let link = connect(host.clone(), AgentStart::Spawn(request), sink);
        let mut agent = Self::linked(model, feed, link, profile, host, directory, connect, cx);
        agent.wait_for_start(asked, deferred, cx);
        // The start's clock begins here, with the request (`agents-fast-start`,
        // decision 11); the list's first item is its connecting step.
        let endpoint = (!host.is_local()).then(|| host.name());
        agent.model.begin_start(cx.background_executor().now(), endpoint, &starting);
        agent.model.retail();
        agent
    }

    /// Attaches the detached agent session `session` (with `key`) of
    /// `host`'s terminal server, started in `directory` with the profile
    /// `started_with` (as its listing says; `None`: unknown, taken as
    /// `profile`): listed now (`recorded: false`) or recorded by a restored
    /// zone (`true`). Its replay shows the conversation; an attached zone
    /// has no first prompt.
    #[allow(clippy::too_many_arguments, reason = "the session's identity and where it was listed, each a value the caller holds")]
    pub fn attach(
        profile: &Profile,
        host: &Host,
        session: SessionId,
        key: Option<SessionKey>,
        recorded: bool,
        directory: Option<PathBuf>,
        started_with: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (sink, feed) = Sink::new();
        let connect = server_connect(crate::server::LocalServer::get(cx).clone());
        let link = connect(host.clone(), AgentStart::Attach { session, key, recorded }, sink);
        let model = ChatModel::new(profile.name.clone(), None);
        let mut agent = Self::linked(model, feed, link, profile, host, directory, connect, cx);
        agent.session_profile = started_with.filter(|name| !name.eq_ignore_ascii_case(&profile.name));
        agent
    }

    #[allow(clippy::too_many_arguments, reason = "what spawn and attach each hold, handed on once")]
    fn linked(
        mut model: ChatModel,
        feed: Feed,
        link: Result<Box<dyn Requests>, Unsupported>,
        profile: &Profile,
        host: &Host,
        directory: Option<PathBuf>,
        connect: Connect,
        cx: &mut Context<Self>,
    ) -> Self {
        let requests = match link {
            Ok(link) => Some(link),
            Err(unsupported) => {
                model.not_started(model::StartFailure::NoServer(unsupported.to_string()));
                None
            }
        };
        model.set_command(agent_command(profile, host));
        let command = profile.command.clone().unwrap_or_default();
        Self::from_parts(model, feed, requests, command, host.clone(), directory, connect, cx)
    }

    /// An agent over `feed` and `requests` as they are, continuing in new
    /// sessions through `connect`: what [`Self::spawn`] and
    /// [`Self::attach`] build on, and what a test gives a fake sink, fake
    /// requests and a fake connect.
    #[allow(clippy::too_many_arguments, reason = "the zone's parts, each a value the caller holds")]
    pub(crate) fn from_parts(
        model: ChatModel,
        feed: Feed,
        requests: Option<Box<dyn Requests>>,
        command: String,
        host: Host,
        directory: Option<PathBuf>,
        connect: Connect,
        cx: &mut Context<Self>,
    ) -> Self {
        let (shared, taker, events) = feed.split();
        let mut model = model;
        model.set_directory(directory.as_ref().map(|dir| dir.to_string_lossy().into_owned()));
        if let Some(settings) = cx.try_global::<Settings>() {
            model.set_plan_policy(settings.config.agent.plan_details);
            model.set_transcript(settings.config.agent.transcript);
            model.set_suggestions(settings.config.agent.suggestions());
        }
        // A reload applies to the notices on screen at once, to the plan
        // block (`agents-plans` decision 5) and to the predicted prompt's
        // button (`agents-air-extensions` decision 8).
        let settings = cx.observe_global::<Settings>(|this: &mut Self, cx| {
            let agent = &Settings::get(cx).config.agent;
            let (plan_details, suggestions) = (agent.plan_details, agent.suggestions());
            let splices = this.model.set_transcript(agent.transcript);
            this.splices(splices, cx);
            let plan = this.model.set_plan_policy(plan_details);
            if this.model.set_suggestions(suggestions) || plan {
                cx.notify();
            }
            // And to the session's permission rules
            // (`agents-permission-rules`, decision 8).
            this.follow_rules(cx);
        });
        Self {
            _settings: settings,
            _homes: cx.observe_global::<HostHomes>(Self::home_learned),
            sent: sent::SentTasks::default(),
            model,
            shared,
            hold: Hold::of(requests),
            quota_ask: model::QuotaAsk::for_program(&command),
            rule_try: None,
            renewed: 0,
            shown: false,
            command,
            host,
            directory,
            session_profile: None,
            connect,
            last_draw: None,
            draw_timer: None,
            actions_seen: None,
            actions_drawn: Vec::new(),
            _secrets_wait: None,
            _restart_wait: None,
            _base_wait: None,
            secrets_start: None,
            _secrets_watch: None,
            base: None,
            _quota_secrets: None,
            _events: Self::drain(events, taker, cx),
        }
    }

    /// As [`Self::attach`] records a session started with another profile.
    #[cfg(test)]
    pub(crate) fn set_started_with(&mut self, name: &str) {
        self.session_profile = Some(name.to_string());
    }

    /// The name of the profile a continue runs: the one the session was
    /// started with, whose rules it has.
    pub fn session_profile_name(&self) -> String {
        self.session_profile.clone().unwrap_or_else(|| self.model.profile_name().to_string())
    }

    /// What continuing the conversation would do now, with the config's
    /// profiles as they are (`agent_continue`, the Continue conversation
    /// button, the dump).
    pub fn offer(&self, cx: &App) -> Offer {
        self.model.offer(&self.profile_found(&Settings::get(cx).config).0)
    }

    /// Whether the session's agent profile is in `config`, and the profile.
    fn profile_found(&self, config: &Config) -> (ProfileFound, Option<Profile>) {
        let name = self.session_profile_name();
        match continuing_profile(&name, config) {
            Some(profile) => (ProfileFound::Agent, Some(profile.clone())),
            None => (ProfileFound::Gone { name }, None),
        }
    }

    /// Continues the conversation as [`Self::offer`] says: restarts the
    /// agent on the session, or starts a new session continuing it.
    /// Nothing changes when there is no offer: the reason goes to the
    /// window's notice line, as a refused attachment's does (OpenSpec change
    /// `agents-resume-asks-directory`, decision 6). Nothing at all once the
    /// zone let its session go.
    pub fn continue_conversation(&mut self, cx: &mut Context<Self>) {
        if matches!(self.hold, Hold::Left) {
            return;
        }
        let (found, profile) = self.profile_found(&Settings::get(cx).config);
        match (self.model.offer(&found), profile) {
            (Offer::Restart, Some(profile)) => self.restart(&profile, cx),
            (Offer::Respawn { conversation }, Some(profile)) => self.respawn(&profile, &conversation, cx),
            (Offer::None(why), _) => cx.emit(AttachNotice(why.text())),
            // An offer needs the profile it starts; only a gone one has
            // none, and that is an offer of `None`.
            (Offer::Restart | Offer::Respawn { .. }, None) => {}
        }
    }

    /// `AGENT_RESTART` with `profile`'s command, arguments and environment,
    /// built as a new zone's are; the zone says the agent is starting.
    fn restart(&mut self, profile: &Profile, cx: &mut Context<Self>) {
        self.with_restart(profile.clone(), |this, request, cx| this.send_restart(request, cx), cx);
    }

    /// Hands `then` `profile`'s restart request with the start's secrets
    /// laid over its environment: once the store's read, which never
    /// prompts, comes when it wants secrets, and then the base environment,
    /// read after them (off this thread, so not at once, and held while it
    /// can't be read), so the restart gets the variables as they are then
    /// (OpenSpec changes `env-secrets`, `secrets-unlock-on-request` and
    /// `windows-env-from-registry`, decision 4).
    fn with_restart(
        &mut self,
        profile: Profile,
        then: impl FnOnce(&mut Self, AgentRestartRequest, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        // A clear waiting on an earlier restart request is replaced by this
        // one, and goes with it.
        self.model.clear_abandoned();
        // The waits of an earlier restart go with its task, which this one
        // replaces.
        self.secrets_start = None;
        self._secrets_watch = None;
        self.base = None;
        let secrets = start_secrets::wanted(&Settings::get(cx).config, &profile, &self.host).map(|wanted| {
            let (here, id, answer) = start_secrets::ask_here(wanted, cx);
            self.watch_secrets(id, cx);
            (here, answer)
        });
        let local = self.host.is_local();
        self._restart_wait = Some(cx.spawn(async move |this, cx| {
            let abandoned = |this: &mut Self, cx: &mut Context<Self>| {
                // Cancelled: no restart, so no clear.
                this.model.clear_abandoned();
                cx.notify();
            };
            let resolved = match secrets {
                Some((here, answer)) => match answer.await {
                    Ok(resolved) => Some((here, resolved)),
                    Err(_) => {
                        this.update(cx, abandoned).ok();
                        return;
                    }
                },
                None => None,
            };
            // The secrets came: the zone no longer waits for them, and the
            // base is asked for only now.
            let base = this.update(cx, |this, cx| {
                if let Some((_, resolved)) = &resolved {
                    this.secrets_answered(start_secrets::Here::unset_line(resolved).as_deref(), cx);
                }
                local.then(|| {
                    let (id, answer) = start_base::ask_here(cx);
                    this.base = Some(start_base::BaseFollow::new(id, cx));
                    answer
                })
            });
            let Ok(base) = base else { return };
            let vars = match base {
                Some(answer) => match answer.await {
                    Ok(base) => base.vars,
                    Err(_) => {
                        this.update(cx, abandoned).ok();
                        return;
                    }
                },
                None => Vec::new(),
            };
            this.update(cx, |this, cx| {
                this.base_answered(cx);
                let mut request = this.restart_request(&profile, vars, cx);
                if let Some((here, resolved)) = &resolved {
                    here.fill(&mut request.env, resolved);
                }
                then(this, request, cx);
            })
            .ok();
        }));
    }

    /// Asks for the secrets a start of `profile` on `host` wants: what the
    /// session's thread waits on, and what [`Self::wait_for_start`] then
    /// passes on; none when it wants none.
    fn ask_secrets(
        profile: &Profile,
        host: &Host,
        cx: &mut Context<Self>,
    ) -> (Option<start_secrets::Asked>, Option<start_secrets::OnThread>) {
        match start_secrets::wanted(&Settings::get(cx).config, profile, host) {
            Some(wanted) => {
                let (asked, on_thread) = start_secrets::ask(wanted, cx);
                (Some(asked), Some(on_thread))
            }
            None => (None, None),
        }
    }

    /// Plans how a start on `host` gets the base environment (OpenSpec
    /// change `windows-env-from-registry`, decisions 2 and 4): the session's
    /// thread reads it inline when that can't fail, or waits on what
    /// [`Self::wait_for_start`] asks for once the start's secrets no longer
    /// hold it back: the user's current variables on Windows, Brindle's own
    /// elsewhere; none for a remote host, which has its own.
    fn plan_base(host: &Host, cx: &mut Context<Self>) -> (Option<start_base::Base>, Option<start_base::Deferred>) {
        if !host.is_local() {
            return (None, None);
        }
        let (base, deferred) = start_base::plan(cx);
        (Some(base), deferred)
    }

    /// The base environment's variables on the session's thread: read there
    /// or waited for; none for a remote host's start; `None` when the start
    /// was dropped meanwhile.
    fn base_vars(base: Option<start_base::Base>) -> Option<Vec<(std::ffi::OsString, std::ffi::OsString)>> {
        match base {
            Some(base) => Some(base.take()?.vars),
            None => Some(Vec::new()),
        }
    }

    /// Passes a start's secrets and base environment on to its session's
    /// thread as they come: the base is asked for once the secrets have
    /// (`deferred`), or at once when the start wants none.
    fn wait_for_start(&mut self, asked: Option<start_secrets::Asked>, deferred: Option<start_base::Deferred>, cx: &mut Context<Self>) {
        match asked {
            Some(asked) => {
                let answered = move |this: &mut Self, line: Option<&str>, cx: &mut Context<Self>| {
                    this.secrets_answered(line, cx);
                    if let Some(deferred) = deferred {
                        this.wait_for_base(deferred, cx);
                    }
                };
                self.watch_secrets(asked.id(), cx);
                self._secrets_wait = Some(start_secrets::forward(asked, answered, cx));
            }
            None => {
                if let Some(deferred) = deferred {
                    self.wait_for_base(deferred, cx);
                }
            }
        }
    }

    /// The start asks for its base environment now, and follows the wait
    /// until it comes.
    fn wait_for_base(&mut self, deferred: start_base::Deferred, cx: &mut Context<Self>) {
        let asked = deferred.ask(cx);
        self.base = Some(start_base::BaseFollow::new(asked.id(), cx));
        self._base_wait = Some(start_base::forward(asked, |this: &mut Self, cx| this.base_answered(cx), cx));
    }

    /// Follows the start `id`, which waits for its secrets: the zone redraws
    /// as the lock changes.
    fn watch_secrets(&mut self, id: crate::secrets::StartId, cx: &mut Context<Self>) {
        self.secrets_start = Some(id);
        self._secrets_watch = crate::secrets::Secrets::global(cx).map(|secrets| cx.observe(&secrets, |_, _, cx| cx.notify()));
    }

    /// What this zone's start waits for, and why, while its program isn't
    /// started: what its overlay says (`secrets-editors-and-global-switch`,
    /// decision 3, and `windows-env-from-registry`, decision 4). Secrets
    /// first. Reads the entities, no store and no read.
    pub fn waiting(&self, cx: &App) -> Option<start_wait::Waiting> {
        start_wait::waiting(self.secrets_start, self.base.as_ref().map(start_base::BaseFollow::id), cx)
    }

    /// The start's base environment came.
    fn base_answered(&mut self, cx: &mut Context<Self>) {
        self.base = None;
        cx.notify();
    }

    /// The start's secrets came: `line` (the variables it goes without)
    /// shows, when there are any.
    fn secrets_answered(&mut self, line: Option<&str>, cx: &mut Context<Self>) {
        self.secrets_start = None;
        self._secrets_watch = None;
        cx.notify();
        if let Some(line) = line {
            self.model.add_note(line);
        }
    }

    /// Sends `request`, a restart; the zone says the agent is starting.
    fn send_restart(&mut self, request: AgentRestartRequest, cx: &mut Context<Self>) {
        self.command = request.command.clone();
        match self.through(|requests| requests.restart(request)) {
            Ok(req) => {
                let absorbed = self.model.restarting(req);
                self.apply_absorbed(absorbed, cx);
            }
            Err(why) => {
                let replied = self.model.restart_not_sent(why);
                self.apply_replied(replied, cx);
            }
        }
        cx.notify();
    }

    /// `profile`'s command, arguments and environment for a restart, built
    /// as a new zone's are, over `vars`, the base environment the restart
    /// waited for.
    fn restart_request(&mut self, profile: &Profile, vars: Vec<(std::ffi::OsString, std::ffi::OsString)>, cx: &App) -> AgentRestartRequest {
        let home = dirs::home_dir();
        agent_spawn_request(
            profile,
            &self.host,
            None,
            &OpenedBy::Window,
            vars,
            home.as_deref(),
            None,
            crate::session_env::LOCAL_ENV_IGNORES_CASE,
            LOCAL_PATH_STYLE,
        )
        .suggesting(written_suggestions(cx))
        .restart()
    }

    /// The requests of the session the zone holds, while it holds one.
    fn requests(&self) -> Option<&dyn Requests> {
        match &self.hold {
            Hold::Open(requests) => Some(requests.as_ref()),
            Hold::NoServer | Hold::Left => None,
        }
    }

    /// Sends through the zone's session; [`NotSent::Gone`] when it has
    /// none (it never started, or the zone let it go).
    fn through<T>(&self, send: impl FnOnce(&dyn Requests) -> Result<T, NotSent>) -> Result<T, NotSent> {
        self.requests().ok_or(NotSent::Gone).and_then(send)
    }

    /// A new session of `profile`'s agent continuing `conversation`, in its
    /// directory: the zone keeps its place and shows the old conversation
    /// until the new session's first events replace it, as an attach's
    /// replay does.
    fn respawn(&mut self, profile: &Profile, conversation: &Conversation, cx: &mut Context<Self>) {
        let conversation = conversation.clone();
        let style = self.host.path_style(LOCAL_PATH_STYLE);
        let directory = spawn::normal_path(PathBuf::from(&conversation.cwd), style);
        let kept = self.brought(&conversation.id, cx);
        let shape = move |request| spawn::continuing(request, &conversation, style, kept);
        // The server no longer has the zone's session: nothing to close.
        self.renew(profile, directory, Vec::new(), Box::new(shape), false, cx);
    }

    /// A new session of `profile`'s agent in `directory`, starting with
    /// `starting` (a new conversation's; a continue's shape sends none),
    /// its request shaped by `shape`, in place of the zone's: what a
    /// continue in a new session, a stopped zone's New conversation and a
    /// conversation chosen into a stopped zone do. With `close_old` the
    /// zone's old session, which the server keeps for a stopped agent, is
    /// closed first.
    fn renew(
        &mut self,
        profile: &Profile,
        directory: PathBuf,
        starting: Vec<StartingOption>,
        shape: Box<dyn FnOnce(AgentSpawnRequest) -> AgentSpawnRequest + Send>,
        close_old: bool,
        cx: &mut Context<Self>,
    ) {
        if let (Hold::Open(requests), true) = (&self.hold, close_old) {
            requests.close();
        }
        self.renewed += 1;
        self.rule_try = None;
        let (sink, feed) = Sink::new();
        feed.shared.lock().start_over();
        let keeping = spawn::Keeping::of(&self.host, &Settings::get(cx).config);
        let suggestions = written_suggestions(cx);
        // Only a person ends a pause, so it goes on in the zone's new session
        // (`agents-permission-rules`, decision 8).
        let (rules, rules_paused) = (rules_form(&profile.name, &self.host, cx), self.model.rules_paused());
        let host = self.host.clone();
        let (asked, on_thread) = Self::ask_secrets(profile, &host, cx);
        let (base, deferred) = Self::plan_base(&host, cx);
        let request = {
            let (profile, cwd, options) = (profile.clone(), directory.clone(), starting.clone());
            // On the session's thread, as a new zone's start.
            Box::new(move || {
                let home = dirs::home_dir();
                let vars = Self::base_vars(base)?;
                let request = agent_spawn_request(
                    &profile,
                    &host,
                    Some(cwd),
                    &OpenedBy::Window,
                    vars,
                    home.as_deref(),
                    None,
                    crate::session_env::LOCAL_ENV_IGNORES_CASE,
                    LOCAL_PATH_STYLE,
                );
                let request = AgentSpawnRequest { options, ..request }.keeping(keeping).suggesting(suggestions).ruled_by(rules, rules_paused);
                let mut request = shape(request);
                if let Some(on_thread) = on_thread {
                    on_thread.fill(&mut request.env)?;
                }
                Some(request)
            })
        };
        let link = (self.connect)(self.host.clone(), AgentStart::Spawn(request), sink);
        self.wait_for_start(asked, deferred, cx);
        self.command = profile.command.clone().unwrap_or_default();
        self.model.set_command(agent_command(profile, &self.host));
        self.model.set_directory(Some(directory.to_string_lossy().into_owned()));
        self.directory = Some(directory);
        let (shared, taker, events) = feed.split();
        self.shared = shared;
        self._events = Self::drain(events, taker, cx);
        let absorbed = self.model.respawning();
        // A new conversation's values show pending until the agent's own
        // options arrive (`agents-option-memory`).
        self.model.show_pending_options(&starting);
        self.apply_absorbed(absorbed, cx);
        self.hold = match link {
            Ok(requests) => Hold::Open(requests),
            Err(unsupported) => {
                let absorbed = self.model.not_started(model::StartFailure::NoServer(unsupported.to_string()));
                self.apply_absorbed(absorbed, cx);
                Hold::NoServer
            }
        };
        cx.notify();
    }

    /// Asks for a page of the agent's conversations after `cursor`, for
    /// `purpose` (OpenSpec change `agents-session-list`): the palette's
    /// answer comes as an [`AgentListed`] event, a launch's is acted on
    /// here. One that can't go is refused as the model says.
    pub fn list(&mut self, cursor: Option<String>, purpose: ListFor, cx: &mut Context<Self>) {
        self.list_scoped(cursor, false, purpose, cx);
    }

    /// [`Agent::list`] of the archived conversations when `archived`
    /// (OpenSpec change `agents-air-session-management`, decision 11).
    pub fn list_scoped(&mut self, cursor: Option<String>, archived: bool, purpose: ListFor, cx: &mut Context<Self>) {
        self.send(Sent::List(purpose), |requests| requests.list(cursor, archived), cx);
    }

    /// Ends a choosing agent's wait: continues `conversation`, or starts a
    /// new one with `None` (`AGENT_CHOOSE`). One that can't go now isn't
    /// sent, and the choosing screen says why ([`ChatModel::choose`]).
    pub fn choose(&mut self, conversation: Option<String>, cx: &mut Context<Self>) {
        let suggestions = prompt_suggestions(cx);
        // A conversation continued brings the values it last had here
        // (`agents-option-restore-fresh`, decision 3).
        let kept = conversation.as_deref().map(|id| self.brought(id, cx)).unwrap_or_default();
        match self.model.choose() {
            Choose::Send => match self.through(|requests| requests.choose(conversation, suggestions, kept)) {
                Ok(request) => self.model.chose(request),
                Err(why) => {
                    let replied = self.model.not_sent(Sent::Choose, why);
                    self.apply_replied(replied, cx);
                }
            },
            Choose::Refused => {}
        }
        cx.notify();
    }

    /// New conversation: a choosing agent starts one (`AGENT_CHOOSE` with
    /// none); a stopped zone's session is replaced by a new one in its
    /// directory, the old one closed. Nothing once the profile is gone.
    pub fn new_conversation(&mut self, cx: &mut Context<Self>) {
        if self.model.is_choosing() {
            self.choose(None, cx);
            return;
        }
        if matches!(self.hold, Hold::Left) {
            return;
        }
        let (_, Some(profile)) = self.profile_found(&Settings::get(cx).config) else { return };
        let Some(directory) = self.zone_dir() else { return };
        // A new conversation: the profile's values, with the ones it
        // remembers over them (`agents-option-memory`, decision 3).
        let remembered = crate::session::AgentOptionsStore::starting(&profile, cx);
        let starting = Self::starting_values(&profile, &remembered, &[]);
        self.renew(&profile, directory, starting, Box::new(|request| request), true, cx);
        self.model.forget_conversation();
    }

    /// The zone's directory: where its session was started, else its
    /// conversation's.
    fn zone_dir(&self) -> Option<PathBuf> {
        self.directory.clone().or_else(|| self.model.conversation().map(|conversation| PathBuf::from(&conversation.cwd)))
    }

    /// A stopped zone takes the listed conversation `id` of its directory
    /// (a choice from a list another zone's agent gave): a new session
    /// continuing it replaces the zone's, the old one closed. It runs in
    /// `dir`, the full path of the directory that agent listed, for the
    /// core gives the agent a conversation's directory as it is sent, a `~`
    /// included; in the zone's own when that isn't known.
    pub fn continue_listed(&mut self, id: &str, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        if matches!(self.hold, Hold::Left) {
            return;
        }
        let (_, Some(profile)) = self.profile_found(&Settings::get(cx).config) else { return };
        let Some(directory) = dir.or_else(|| self.zone_dir()) else { return };
        let (id, cwd) = (id.to_string(), directory.to_string_lossy().into_owned());
        let kept = self.brought(&id, cx);
        let shape = move |request: AgentSpawnRequest| request.continuing_listed(&id, &cwd, kept);
        self.renew(&profile, directory, Vec::new(), Box::new(shape), true, cx);
        self.model.forget_conversation();
    }

    /// Conversations…: the window opens the conversations palette on the
    /// zone.
    pub fn ask_conversations(&mut self, cx: &mut Context<Self>) {
        cx.emit(AgentAsk::Conversations);
    }

    fn apply_listed(&mut self, done: ListDone, cx: &mut Context<Self>) {
        match done {
            ListDone::Palette(outcome) => cx.emit(AgentListed(outcome)),
            ListDone::Choose(id) => self.choose(Some(id), cx),
            ListDone::Nothing => {}
        }
        cx.notify();
    }

    /// Drains the sink's events in chunks, paced ([`pace`]), and applies
    /// them in order, telling the gate what was taken first, as a
    /// terminal's loop does.
    fn drain(
        events: futures::channel::mpsc::UnboundedReceiver<AgentEvent>,
        taker: Taker,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut rx = events.ready_chunks(256);
            let mut pace = Pace::default();
            while let Some(chunk) = rx.next().await {
                pace.wait(cx).await;
                let alive = this.update(cx, |this, cx| {
                    pace::drain(&mut rx, chunk, |chunk| {
                        if let Some(recovered) = taker.took(chunk.iter()) {
                            // Every agent event is merged or a life event,
                            // which the gate never drops.
                            log::warn!("an agent zone's gate reports {} dropped events", recovered.dropped);
                        }
                        for event in chunk {
                            this.apply(event, cx);
                        }
                    });
                    // A link that came up or went down may have changed
                    // whether the core manages (`WELCOME.manage`), which
                    // the message actions read.
                    this.follow_manages();
                    // The same for the queue row's `Send now`
                    // (`WELCOME.send_now`).
                    this.follow_send_now();
                    // And for the `Remote` button (`WELCOME.remote`).
                    this.follow_remote_control();
                    // And for the permission rules (`WELCOME.rules`), which a
                    // link that came up is given again.
                    this.follow_rules(cx);
                    // It may have said its host's home directory, which
                    // every zone and palette on that host then shows by.
                    let home = this.requests().and_then(|requests| requests.home());
                    HostHomes::learn(&this.host, home, cx);
                    // A turn of Antigravity's that ended while the zone
                    // shows asks for its limits (`agents-usage-antigravity`,
                    // decision 4).
                    this.quota_ask.set_program(&this.command);
                    if this.quota_ask.turn_is(this.model.turn()) {
                        let now = view::wall_now();
                        if this.quota_ask.turn_ended(this.shown, now) {
                            this.ask_quota(now, cx);
                        }
                    }
                    // The zone's directory came or changed (its
                    // conversation's cwd): its git state is asked for
                    // (`agents-git-status`, decision 5).
                    this.git_follow_dir(cx);
                    // A piece of a sent file's copy came, or the link did
                    // (`agents-sent-files`); an entry that left may have
                    // closed a row that was read.
                    this.drop_unwanted_reads();
                    this.drive_sent(cx);
                    // What the update's changes marked, drawn once.
                    this.draw(cx);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
                pace.updated();
            }
        })
    }

    /// Acts on one event from the sink.
    fn apply(&mut self, event: AgentEvent, cx: &mut Context<Self>) {
        let absorbed = match event {
            AgentEvent::Changed => {
                // The fold is the reader thread's: the zone copies what
                // changed under the lock, and lets go before it applies the
                // copy and renders (OpenSpec change `agents-absorb-cost`,
                // decision 2).
                // The watched subagent's copy too (`agents-air-background-work`),
                // after the main one, whose records may send the zone back.
                let (taken, thread) = {
                    let mut shared = self.shared.lock();
                    let changes = shared.take_changes();
                    let main = (!changes.is_empty()).then(|| self.model.copy_changes(shared.transcript(), changes));
                    let thread = shared.take_thread_changes().and_then(|(thread, changes)| {
                        let (_, transcript) = shared.thread()?;
                        self.model.copy_thread_changes(thread, transcript, changes)
                    });
                    (main, thread)
                };
                if let Some(thread) = thread {
                    self.model.absorb_thread(thread);
                    cx.notify();
                }
                match taken {
                    Some(taken) => self.model.absorb(taken),
                    None => return,
                }
            }
            AgentEvent::Replay(true) => return,
            AgentEvent::Replay(false) => {
                // The core ended the watch with the replay: the subagent
                // shown is watched again (decision 14).
                if let Some(thread) = self.model.rewatch() {
                    self.watch(thread, cx);
                }
                // A replay after the link came back: a restarted core keeps
                // no watchers, so the zone asks for its git state again
                // (`agents-git-status`, decision 4).
                self.git_trigger(model::GitTrigger::Opened, cx);
                match self.model.replay_ended() {
                    Some(absorbed) => absorbed,
                    None => return,
                }
            }
            AgentEvent::LinkDown => self.model.set_link(Link::Reconnecting),
            AgentEvent::SessionRunning => {
                let absorbed = self.model.session_running();
                // Requests can go now: the zone's first ask for its git
                // state (`agents-git-status`, decision 5).
                self.git_trigger(model::GitTrigger::Opened, cx);
                absorbed
            }
            AgentEvent::Exited(_) => self.model.ended(),
            AgentEvent::Lost(reason) => self.model.lost(reason),
            AgentEvent::Failed(failure) => self.model.not_started(failure),
            AgentEvent::Broken(reason) => self.model.broken(reason),
            AgentEvent::Reply { request, outcome } => {
                // A try's answer is a `RuleTried`: a reply under its request
                // says why there is none.
                if self.rule_try == Some(request) {
                    if let Err(why) = outcome {
                        self.rule_try = None;
                        cx.emit(RuleTryAnswer(Err(why)));
                    }
                    return;
                }
                // The read of a sent file's copy: refused, or lost with the
                // link. Its bytes come as `ATTACHMENT`; an `OK` answers none.
                if self.model.reads_sent(request) {
                    let why = outcome.err().unwrap_or_else(|| ReplyError::Failed(model::UNREADABLE_ANSWER.into()));
                    self.model.sent_refused(request, &why);
                    return;
                }
                // The git ask a `GIT` didn't answer: refused, or lost with
                // the link (`agents-git-status`).
                if self.model.git().asks(request) {
                    if let Some(dir) = self.model.git_mut().replied(request, &outcome, view::wall_now()) {
                        self.ask_git(dir, cx);
                    }
                    cx.notify();
                    return;
                }
                // A file search's failure shows nothing (OpenSpec change
                // `agents-file-mentions`, decision 11).
                if self.model.is_search(request) {
                    if let Err(error) = &outcome {
                        log::debug!("agent zone: a file search failed: {error:?}");
                    }
                    self.model.search_failed(request);
                    self.search_due();
                    cx.notify();
                    return;
                }
                let read = self.model.reads(request);
                let replied = self.model.replied(request, outcome);
                self.apply_replied(replied, cx);
                // A refused read redraws its row.
                if read {
                    self.emit_splices(Due::All, cx);
                }
                return;
            }
            AgentEvent::Conversations { request, page } => {
                let done = self.model.listed(request, page);
                self.apply_listed(done, cx);
                return;
            }
            AgentEvent::Forked { request, conversation } => {
                if self.model.forked(request) {
                    let ForkedConversation { id, cwd } = conversation;
                    let rules_paused = self.model.rules_paused();
                    cx.emit(AgentAsk::Forked(Fork { conversation: id, cwd, rules_paused }));
                }
                cx.notify();
                return;
            }
            AgentEvent::Attachment { request, offset, total, data } => {
                if self.model.reads_sent(request) {
                    if let Some(upto) = self.model.sent_piece(request, offset, total, data) {
                        self.read_taken(request, upto);
                    }
                    return;
                }
                match self.model.attachment_piece(request, offset, total, &data) {
                    model::ReadGoes::On { upto } => self.read_taken(request, upto),
                    model::ReadGoes::Over => self.drop_read(request),
                }
                self.emit_splices(Due::All, cx);
                cx.notify();
                return;
            }
            AgentEvent::UploadProgress { request, sent } => {
                self.model.upload_progress(request, sent);
                cx.notify();
                return;
            }
            AgentEvent::Files { request, query, paths, partial } => {
                if self.model.files_found(request, query, paths, partial) {
                    cx.notify();
                }
                self.search_due();
                return;
            }
            // The rule editor's (`agents-permission-rules`, decision 11).
            AgentEvent::RuleTried { request, tried } => {
                if self.rule_try == Some(request) {
                    self.rule_try = None;
                    cx.emit(RuleTryAnswer(Ok(tried)));
                }
                return;
            }
            // The directory's git state, asked or pushed (`agents-git-status`).
            AgentEvent::Git { request, dir, state } => {
                if let Some(dir) = self.model.git_mut().answered(request, &dir, state, view::wall_now()) {
                    self.ask_git(dir, cx);
                }
                cx.notify();
                return;
            }
            AgentEvent::Note(text) => {
                self.model.server_note(text);
                return;
            }
            AgentEvent::EndpointNote(text) => {
                self.model.set_endpoint_note(text);
                cx.notify();
                return;
            }
        };
        self.apply_absorbed(absorbed, cx);
    }

    /// Draws what the update's changes marked (OpenSpec change
    /// `agents-absorb-cost`, decision 4): each growing message rendered
    /// once, whatever number of frames appended to it, and the splices
    /// emitted after the update's statuses.
    ///
    /// Within a frame of the last whole draw (`pace::draw_wait`, decision
    /// 5) the growing entries wait: the draw is `Due::Settled`, and one
    /// timer draws them when the frame ends. The clock is the executor's,
    /// which tests advance.
    fn draw(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        match pace::draw_wait(self.last_draw, now) {
            None => self.draw_all(cx),
            Some(wait) => {
                self.emit_splices(Due::Settled, cx);
                if (self.model.draw_left() || self.model.subagent_draw_left()) && self.draw_timer.is_none() {
                    self.draw_timer = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(wait).await;
                        let _ = this.update(cx, |this, cx| {
                            this.draw_all(cx);
                            cx.notify();
                        });
                    }));
                }
            }
        }
    }

    /// Draws everything marked, the growing entries included, and drops
    /// the frame's timer.
    fn draw_all(&mut self, cx: &mut Context<Self>) {
        self.draw_timer = None;
        self.last_draw = Some(cx.background_executor().now());
        self.emit_splices(Due::All, cx);
    }

    fn emit_splices(&mut self, due: Due, cx: &mut Context<Self>) {
        let mut splices = self.model.draw(due);
        splices.extend(self.actions_changed());
        if !splices.is_empty() {
            cx.emit(AgentUpdate::Splices(splices));
        }
        let splices = self.model.draw_subagent(due);
        self.subagent_splices(splices, cx);
    }

    fn subagent_splices(&mut self, splices: Vec<Splice>, cx: &mut Context<Self>) {
        if !splices.is_empty() {
            cx.emit(AgentUpdate::SubagentSplices { epoch: self.model.subagent_epoch(), splices });
        }
    }

    /// A toggle's splices, for the scroller of the conversation shown.
    fn shown_splices(&mut self, splices: Vec<Splice>, cx: &mut Context<Self>) {
        match self.model.shown_which() {
            model::Which::Main => self.splices(splices, cx),
            model::Which::Subagent => {
                self.subagent_splices(splices, cx);
                cx.notify();
            }
        }
    }

    /// The user messages again when what their actions read changed since
    /// they were drawn: their footers grow or shrink with the actions.
    fn actions_changed(&mut self) -> Vec<Splice> {
        let key = self.model.actions_key();
        if self.actions_seen.replace(key) == Some(key) {
            return Vec::new();
        }
        let shown = self.model.actions_shown();
        let drawn = std::mem::replace(&mut self.actions_drawn, shown.clone());
        // The messages whose actions came, went or changed.
        let changed: Vec<EntryId> = shown
            .iter()
            .filter(|now| !drawn.contains(now))
            .chain(drawn.iter().filter(|was| !shown.contains(was)))
            .map(|(id, _)| *id)
            .collect();
        if changed.is_empty() {
            return Vec::new();
        }
        self.model.actions_redraw(&changed)
    }

    /// [`Agent::actions_changed`] on its own, after a change no draw
    /// follows (a link's `manage`, a request sent).
    fn redraw_actions(&mut self, cx: &mut Context<Self>) {
        let splices = self.actions_changed();
        if !splices.is_empty() {
            cx.emit(AgentUpdate::Splices(splices));
            cx.notify();
        }
    }

    /// Hands what the model decided on: the view's splices, the status and
    /// title events, the first prompt's send.
    fn apply_absorbed(&mut self, absorbed: Absorbed, cx: &mut Context<Self>) {
        // Every change to what the zone shows passes here: the start's
        // times are stamped as it lands, and logged once it is over.
        let zone = cx.entity_id().as_u64();
        if let Some(line) = self.model.progress(cx.background_executor().now(), zone) {
            log::debug!("{line}");
        }
        // The queue row and the plan block are drawn from the model in
        // the next frame, which the update's notify asks for.
        let Absorbed {
            splices,
            status,
            notice,
            title_changed,
            queue_changed: _,
            first,
            choosing,
            replied,
            plans_changed: _,
            cleared,
            unwatch,
            remembered,
            conversation_values,
        } = absorbed;
        self.remember(remembered, cx);
        if let Some((id, values)) = conversation_values {
            self.record_conversation(&id, values, cx);
        }
        if let Some(cleared) = cleared {
            cx.emit(AgentAsk::Cleared { listed: cleared.listed });
        }
        // The shown subagent's record or log went: the zone shows main
        // again, and the watch ends (`agents-air-background-work`).
        if unwatch {
            self.end_watch(cx);
        }
        if let Some(replied) = replied {
            self.apply_replied(replied, cx);
        }
        match choosing {
            Some(OnChoosing::ListLatest) => self.list(None, ListFor::Latest, cx),
            Some(OnChoosing::OpenList) => cx.emit(AgentAsk::Conversations),
            None => {}
        }
        if !splices.is_empty() {
            cx.emit(AgentUpdate::Splices(splices));
        }
        if status.is_some() {
            let notice = notice.map(|notice| Notice { source: Source::Agent, title: notice.title, body: notice.body });
            cx.emit(ZoneEvent::Status(notice));
        }
        if title_changed {
            cx.emit(ZoneEvent::TitleChanged);
        }
        match first {
            Some(First::Send(text)) => {
                let sent = self.model.sent_prompt(text.clone(), true);
                match self.through(|requests| requests.prompt(&text, Vec::new())) {
                    Ok(request) => self.model.sent(request, sent),
                    Err(why) => {
                        let replied = self.model.not_sent(sent, why);
                        self.apply_replied(replied, cx);
                    }
                }
            }
            // A prompt typed before the session ran, with the attachments
            // of its enter.
            Some(First::SendTyped(text)) => self.send_prompt(text, cx),
            Some(First::Draft(text)) => cx.emit(AgentUpdate::SetDraft(text)),
            Some(First::Unqueue(text)) => {
                self.send(Sent::Unqueue, |requests| requests.unqueue(), cx);
                cx.emit(AgentUpdate::SetDraft(text));
            }
            None => {}
        }
    }

    /// The login row's method `method` was chosen: `AGENT_LOGIN` for an
    /// agent method, a login zone beside for a terminal one; nothing when
    /// the model says so.
    pub fn choose_login(&mut self, method: &str, cx: &mut Context<Self>) {
        match self.model.choose_login(method) {
            LoginChoice::Agent(method) => self.send(Sent::Login, |requests| requests.login(&method), cx),
            LoginChoice::Terminal(plan) => {
                cx.emit(LoginZone::Open(plan));
                cx.notify();
            }
            LoginChoice::Nothing => {}
        }
    }

    /// Cancel login: `AGENT_CANCEL` for the agent's login, the login
    /// zone's close for a terminal login.
    pub fn cancel_login(&mut self, cx: &mut Context<Self>) {
        match self.model.cancel_login() {
            CancelLogin::Send => {
                if let Err(why) = self.through(|requests| requests.cancel()) {
                    self.model.cancel_not_sent(why);
                }
            }
            CancelLogin::CloseZone => cx.emit(LoginZone::Close),
            CancelLogin::Nothing => return,
        }
        cx.notify();
    }

    /// The terminal login's zone ended as `end`: a login that succeeded
    /// starts the agent again with the profile's command, arguments and
    /// environment (`AGENT_RESTART`), keeping its conversation.
    pub fn login_zone_ended(&mut self, end: LoginZoneEnd, cx: &mut Context<Self>) {
        match self.model.login_zone_ended(end) {
            AfterLogin::Restart => match self.profile_found(&Settings::get(cx).config) {
                (_, Some(profile)) => self.restart(&profile, cx),
                (ProfileFound::Gone { name }, None) => {
                    self.model.server_note(model::NoOffer::ProfileGone { name }.text());
                }
                (ProfileFound::Agent, None) => {}
            },
            AfterLogin::Nothing => {}
        }
        cx.notify();
    }

    fn apply_replied(&mut self, replied: Replied, cx: &mut Context<Self>) {
        match replied {
            Replied::Taken => cx.emit(AgentUpdate::PromptTaken),
            Replied::SetDraft(text) => cx.emit(AgentUpdate::SetDraft(text)),
            // Held by the server through a login the zone can't run: out
            // of its queue and into the input, as `First::Unqueue` does.
            Replied::Unqueue(text) => {
                self.send(Sent::Unqueue, |requests| requests.unqueue(), cx);
                cx.emit(AgentUpdate::SetDraft(text));
                cx.notify();
            }
            Replied::Listed(done) => self.apply_listed(done, cx),
            // Both go to the window's notice line.
            Replied::OptionRefused(text)
            | Replied::TitleRefused(text)
            | Replied::PlanRefused(text)
            | Replied::ClearRefused(text)
            | Replied::RewindRefused(text)
            | Replied::ForkRefused(text)
            | Replied::SendNowRefused(text)
            | Replied::RemoteRefused(text)
            | Replied::RulesRefused(text)
            | Replied::BackgroundRefused(text) => cx.emit(OptionRefused(text)),
            Replied::Tidied(tidy, outcome) => cx.emit(AgentTidied(tidy, outcome)),
            Replied::Send(step) => self.send_step(step, cx),
            // A refused watch took the zone back to main: the watched copy
            // goes, and the core keeps no watch of it.
            Replied::Unwatched => self.shared.lock().unwatch(),
            Replied::Nothing => {}
        }
        // A prompt taken takes its attachments, and the tokens of those the
        // input still holds are taken out after the text it handed over.
        self.release_tokens(cx);
        self.release_enter(cx);
    }

    /// An enter remembered behind a prompt (OpenSpec change
    /// `agents-enter-while-sending`) does what it does now, once that one
    /// was taken. Its text is by then the first the input handed over, so a
    /// command takes that out and not what was typed since.
    fn release_enter(&mut self, cx: &mut Context<Self>) {
        if !self.model.enter_behind() {
            return;
        }
        self.follow_clears();
        if let Some(submit) = self.model.release() {
            self.carry_out(submit, AgentUpdate::PromptTaken, cx);
        }
    }

    /// Tells the input which tokens' drafts went since it was last told.
    fn release_tokens(&mut self, cx: &mut Context<Self>) {
        let released = self.model.take_released();
        if !released.is_empty() {
            cx.emit(AgentUpdate::TakeTokens(released.into_iter().map(|marker| marker.0).collect()));
        }
    }

    /// Shows `target`, the main conversation or a subagent's (OpenSpec
    /// change `agents-air-background-work`, decision 13): the model decides,
    /// and its watch is sent; a subagent the session no longer holds stays
    /// unshown.
    pub fn show(&mut self, target: model::Shown, cx: &mut Context<Self>) {
        let step = self.model.show(target);
        self.apply_show(step, cx);
    }

    /// Next or Previous Subagent, shown as [`Agent::show`] shows it.
    pub fn step_subagent(&mut self, direction: model::Step, cx: &mut Context<Self>) {
        let step = self.model.step_subagent(direction);
        self.apply_show(step, cx);
    }

    fn apply_show(&mut self, step: model::ShowStep, cx: &mut Context<Self>) {
        match step {
            model::ShowStep::Watch(None) => self.end_watch(cx),
            model::ShowStep::Watch(Some(thread)) => self.watch(thread, cx),
            model::ShowStep::Stay => {}
        }
        cx.notify();
    }

    /// Watches subagent `thread`: the fold is told first, so the page that
    /// answers starts the watched copy over rather than going in front of
    /// it as a fetch's would.
    fn watch(&mut self, thread: ThreadId, cx: &mut Context<Self>) {
        self.shared.lock().watching(thread);
        self.send(Sent::Watch(Some(thread)), |requests| requests.watch(Some(thread.0)), cx);
    }

    /// The zone shows main again: the watched copy goes, and the core is
    /// told to stop sending the subagent's events.
    fn end_watch(&mut self, cx: &mut Context<Self>) {
        self.shared.lock().unwatch();
        self.send(Sent::Watch(None), |requests| requests.watch(None), cx);
    }

    /// Sends what `send` sends, recording it as `sent`; one that couldn't
    /// go is refused as the model says.
    fn send(
        &mut self,
        sent: Sent,
        send: impl FnOnce(&dyn Requests) -> Result<RequestId, NotSent>,
        cx: &mut Context<Self>,
    ) {
        match self.through(send) {
            Ok(request) => self.model.sent(request, sent),
            Err(why) => {
                let replied = self.model.not_sent(sent, why);
                self.apply_replied(replied, cx);
            }
        }
        cx.notify();
    }

    pub fn model(&self) -> &ChatModel {
        &self.model
    }

    /// The prompt input took its first frame that accepts keystrokes
    /// (`agents-fast-start`, decision 11).
    pub fn mark_typable(&mut self, cx: &mut Context<Self>) {
        self.model.mark_typable(cx.background_executor().now());
    }

    /// Enter in the prompt input (or `agent_submit`) with `draft`,
    /// `composing` while an input method composes: sent when the model
    /// says so (during a turn the server queues it), else kept with the
    /// reason shown. Whether the draft is on its way, now, once the session
    /// runs or once the prompt ahead is taken: the input keeps it, and
    /// hands it over, until [`AgentUpdate::PromptTaken`].
    pub fn prompt(&mut self, draft: &str, composing: bool, cx: &mut Context<Self>) -> bool {
        self.prompt_marked(draft, &[], composing, cx)
    }

    /// [`Agent::prompt`] with the ids of the input's inline tokens, in the
    /// order of their characters in `draft`
    /// (`agents-prompt-paste-attachment`).
    pub fn prompt_marked(&mut self, draft: &str, tokens: &[u64], composing: bool, cx: &mut Context<Self>) -> bool {
        self.follow_clears();
        let submit = self.model.submit_marked(draft, tokens, composing);
        self.carry_out(submit, AgentUpdate::ClearDraft, cx)
    }

    /// Enter with the text of a prompt that waits for its answer still in
    /// the input, `rest` being the others' ([`ChatModel::submit_rest`]).
    pub fn prompt_rest(&mut self, rest: &str, tokens: &[u64], composing: bool, cx: &mut Context<Self>) -> bool {
        let submit = self.model.submit_rest(rest, tokens, composing);
        self.carry_out(submit, AgentUpdate::ClearDraft, cx)
    }

    /// Does what an enter came to, `emptied` telling the input that a
    /// command of Brindle's own ran. Whether its text is on its way.
    fn carry_out(&mut self, submit: Submit, emptied: AgentUpdate, cx: &mut Context<Self>) -> bool {
        match submit {
            Submit::Send(text) => {
                self.send_prompt(text, cx);
                return true;
            }
            Submit::Set { option, name, value } => {
                cx.emit(emptied);
                self.set_option(&option, name, value, cx);
            }
            Submit::Choose { option } => {
                cx.emit(emptied);
                self.ask_options(Some(option), cx);
            }
            Submit::Zone(command) => {
                cx.emit(emptied);
                self.run_zone_command(command, cx);
            }
            // Kept by the model until the session runs, or the prompt ahead
            // is taken; the input holds it.
            Submit::Held | Submit::Behind => {
                cx.notify();
                return true;
            }
            Submit::Nothing(_) => cx.notify(),
        }
        false
    }

    /// A zone command of Brindle's own, its text taken out of the input:
    /// what it asks of the window; nothing reaches the agent.
    fn run_zone_command(&mut self, run: ZoneRun, cx: &mut Context<Self>) {
        match run {
            ZoneRun::Exit => cx.emit(AgentAsk::Close),
            // A busy agent's work would stop, or a prompt on its way: the
            // window asks first.
            ZoneRun::Clear => match self.model.close_busy() {
                None => self.clear(cx),
                Some(_) => cx.emit(AgentAsk::ConfirmClear),
            },
            ZoneRun::Rename(Some(title)) => self.rename(title, cx),
            ZoneRun::Rename(None) => cx.emit(AgentAsk::RenamePrompt { initial: self.model.title() }),
        }
        cx.notify();
    }

    /// Starts a new conversation with the running agent (`AGENT_CLEAR`,
    /// OpenSpec change `agents-clear-rename`), carrying the restart a new
    /// zone of the profile would run, should the agent refuse a second
    /// conversation; a refusal goes to the window's notice line. A prompt
    /// still uploading is stopped first, as escape stops it, or it would go
    /// to the new conversation; one the server has is the server's.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.stop_send(cx);
        let send = |this: &mut Self, restart: Option<AgentRestartRequest>, cx: &mut Context<Self>| {
            // Its steps show once the agent starts the new conversation; a
            // clear not sent or refused drops them.
            this.model.begin_clear(cx.background_executor().now());
            this.send(Sent::Clear, |requests| requests.clear(restart), cx);
        };
        // The restart it carries gets the start's secrets, as a restart's.
        match self.profile_found(&Settings::get(cx).config).1 {
            Some(profile) => {
                self.with_restart(profile, move |this, restart, cx| send(this, Some(restart), cx), cx);
                // The restart waits for the base environment and the
                // secrets: the clear is under way meanwhile, so a second
                // `/clear` is refused.
                self.model.clear_pending();
                cx.notify();
            }
            None => send(self, None, cx),
        }
    }

    /// Renames the conversation `title` (`/rename TITLE`, decision 7): the
    /// tab takes it, which asks a conversation that takes a title for it
    /// ([`Self::retitle`]); an agent that renames by its own command is
    /// sent `/rename TITLE` as a prompt with no attachments, a refusal
    /// shown beside the input as a prompt's is.
    pub fn rename(&mut self, title: String, cx: &mut Context<Self>) {
        if self.model.zone_offers().rename == Some(RenameRoute::AgentCommand) {
            let text = format!("/{} {title}", ZoneCommand::Rename.name());
            let sent = self.model.suggested_prompt(text.clone());
            self.send(sent, |requests| requests.prompt(&text, Vec::new()), cx);
        }
        cx.emit(AgentAsk::Rename(title));
    }

    /// Whether the session's core takes `AGENT_CLEAR`, as its link says
    /// now; the model's list follows.
    fn follow_clears(&mut self) {
        let clears = self.requests().is_some_and(|requests| requests.offers_clear());
        self.model.set_clears(clears);
    }

    /// Whether the session's core takes the four management requests, as
    /// its link says now (OpenSpec change `agents-air-session-management`,
    /// decision 13): the model's message actions follow.
    fn follow_manages(&mut self) {
        let manages = self.requests().is_some_and(|requests| requests.offers_manage());
        self.model.set_manages(manages);
    }

    /// Rewind on user entry `entry` (its button, or the rewind palette's
    /// row; decision 10): the window asks first, when the message offers
    /// it now.
    pub fn ask_rewind(&mut self, entry: EntryId, cx: &mut Context<Self>) {
        self.follow_manages();
        if self.model.message_actions(entry).rewind {
            cx.emit(AgentAsk::ConfirmRewind { entry });
        }
    }

    /// The confirmed rewind to user entry `entry` (`AGENT_REWIND`,
    /// decision 4): sent when the message still offers it; the cut comes
    /// as the transcript's, the text back into an empty input with the
    /// `OK`, and a refusal goes to the window's notice line.
    pub fn rewind(&mut self, entry: EntryId, cx: &mut Context<Self>) {
        self.follow_manages();
        let Some(sent) = self.model.rewind_to(entry) else { return };
        self.send(sent, |requests| requests.rewind(entry.0), cx);
        self.redraw_actions(cx);
        cx.notify();
    }

    /// Fork before user entry `entry`, or the whole conversation with
    /// `None` (`AGENT_FORK`, decision 5): sent at once when offered now;
    /// the new conversation opens through the window's question
    /// ([`AgentAsk::Forked`]), and a refusal goes to the notice line.
    pub fn fork(&mut self, entry: Option<EntryId>, cx: &mut Context<Self>) {
        self.follow_manages();
        if !self.model.forks_now(entry) {
            return;
        }
        self.send(Sent::Fork, |requests| requests.fork(entry.map(|entry| entry.0)), cx);
        self.redraw_actions(cx);
        cx.notify();
    }

    /// Archives listed conversation `id`, or unarchives it
    /// (`AGENT_ARCHIVE`, decision 6), for the conversations palette, which
    /// the answer reaches as [`AgentTidied`].
    pub fn archive_listed(&mut self, id: &str, archived: bool, cx: &mut Context<Self>) {
        let tidy = Tidy::Archive { id: id.to_string(), archived };
        self.send(Sent::Tidy(tidy), |requests| requests.archive(id, archived), cx);
    }

    /// Gives listed conversation `id` the title `title` (`AGENT_RENAME`,
    /// decision 7), for the conversations palette, as
    /// [`Agent::archive_listed`].
    pub fn rename_listed(&mut self, id: &str, title: &str, cx: &mut Context<Self>) {
        let tidy = Tidy::Rename { id: id.to_string() };
        self.send(Sent::Tidy(tidy), |requests| requests.rename(id, title), cx);
    }

    /// Sends prompt `text` with its enter's attachments (OpenSpec change
    /// `agents-prompt-images`, decision 6): each kept attachment uploaded
    /// in turn, the next once the last was kept ([`Replied::Send`]), then
    /// the `AGENT_PROMPT` naming them by their numbers. The pieces go on
    /// the connection's writer, not this thread; a refusal or a stop ends
    /// the send, the text and the draft staying.
    fn send_prompt(&mut self, text: String, cx: &mut Context<Self>) {
        let step = self.model.start_send(&text);
        self.send_step(step, cx);
    }

    /// One step of a send: an upload, or the prompt.
    fn send_step(&mut self, step: model::SendStep, cx: &mut Context<Self>) {
        match step {
            model::SendStep::Upload(upload) => {
                let model::Upload { kind, name, bytes } = upload;
                match self.through(|requests| requests.upload(kind, &name, bytes.0.clone())) {
                    Ok(request) => self.model.uploading(request),
                    Err(why) => {
                        let replied = self.model.not_sent(Sent::Upload, why);
                        self.apply_replied(replied, cx);
                    }
                }
                cx.notify();
            }
            model::SendStep::Prompt { text, attachments } => {
                let sent = self.model.sent_prompt(text.clone(), false);
                self.send(sent, |requests| requests.prompt(&text, attachments), cx);
            }
        }
    }

    /// Escape or the stop button during a send: it ends, the text and the
    /// draft staying, and the upload on its way is stopped. Whether a send
    /// was stopped.
    pub fn stop_send(&mut self, cx: &mut Context<Self>) -> bool {
        let sending = self.model.sending().is_some();
        if let Some(request) = self.model.stop_send()
            && let Hold::Open(requests) = &self.hold
        {
            requests.stop_upload(request);
        }
        if sending {
            cx.notify();
        }
        sending
    }

    /// Adds `draft` to the next prompt's attachments, whether it was; a
    /// refusal goes to the window's notice line ([`AttachNotice`]), in
    /// its words for `what`.
    pub fn attach_draft(&mut self, draft: model::Draft, what: &str, cx: &mut Context<Self>) -> bool {
        match self.model.attach(draft) {
            Ok(()) => {
                cx.notify();
                true
            }
            Err(refusal) => {
                cx.emit(AttachNotice(refusal.text(what)));
                false
            }
        }
    }

    /// Files dropped on the zone (decision 8): for an agent on this
    /// machine each is a link; for one on another host or in a container
    /// each is read on a background task (`process R13`) and sent as text.
    /// Each refusal names its file on the notice line; the others are
    /// attached, in the drop's order.
    pub fn drop_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let local = self.host.is_local();
        let read = cx.background_executor().spawn(async move { read_dropped(&paths, local) });
        cx.spawn(async move |this, cx| {
            let outcomes = read.await;
            this.update(cx, |agent, cx| {
                for outcome in outcomes {
                    match outcome {
                        Ok(draft) => {
                            let name = draft.name().to_string();
                            agent.attach_draft(draft, &name, cx);
                        }
                        Err(refusal) => cx.emit(AttachNotice(refusal)),
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// The remove mark of the attachment keyed `key`: a pasted one's token
    /// goes from the input with it.
    pub fn remove_attachment(&mut self, key: model::DraftKey, cx: &mut Context<Self>) {
        self.model.remove_attachment(key);
        self.release_tokens(cx);
        cx.notify();
    }

    /// `agent_clear_attachments`.
    pub fn clear_attachments(&mut self, cx: &mut Context<Self>) {
        self.model.clear_attachments();
        self.release_tokens(cx);
        cx.notify();
    }

    /// Backspace in the prompt input, the cursor `at_start` and nothing
    /// `selected`: whether it removed the last attachment, which keeps the
    /// key from the input.
    pub fn backspace_at_start(&mut self, at_start: bool, selected: bool, cx: &mut Context<Self>) -> bool {
        let removed = self.model.backspace_at_start(at_start, selected);
        if removed {
            self.release_tokens(cx);
            cx.notify();
        }
        removed
    }

    /// Attaches pasted `text` of `lines` lines, `why` it is attached, with a
    /// marker (`agents-prompt-paste-attachment`, decisions 3 and 4): the
    /// notice line says so, or why it couldn't be, and the input's token is
    /// the view's to put in.
    pub fn attach_paste(
        &mut self,
        text: &str,
        lines: usize,
        why: model::Large,
        replacing: &[u64],
        cx: &mut Context<Self>,
    ) -> Option<model::Pasted> {
        match self.model.attach_paste(text, lines, replacing) {
            Ok(pasted) => {
                cx.emit(AttachNotice(model::attached_notice(&pasted.name, lines, text.len() as u64, why)));
                cx.notify();
                Some(pasted)
            }
            Err(refusal) => {
                cx.emit(AttachNotice(refusal.text("the pasted text")));
                None
            }
        }
    }

    /// A second paste inserts the text of the attachment marked `marker`
    /// (decision 5): whether its draft went, which the view then replaces the
    /// token for.
    pub fn inline_paste(&mut self, marker: model::Marker, cx: &mut Context<Self>) -> bool {
        let went = self.model.inline_paste(marker);
        if went {
            cx.notify();
        }
        went
    }

    /// A second paste that would pass the prompt's bound: said on the notice
    /// line, nothing changed.
    pub fn stays_attached(&mut self, name: &str, cx: &mut Context<Self>) {
        cx.emit(AttachNotice(model::stays_attached_notice(name)));
    }

    /// The prompt input lost the tokens `ids`: their attachments go with
    /// them.
    pub fn tokens_removed(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        self.model.tokens_removed(ids);
        cx.notify();
    }

    /// `agent_attach_file`: the window asks for a path.
    pub fn ask_attach_file(&mut self, cx: &mut Context<Self>) {
        cx.emit(AgentAsk::AttachFile);
    }

    /// A press on user entry `entry`'s attachment row `index`: its text
    /// asked for when the row opens.
    pub fn press_row(&mut self, entry: EntryId, index: usize, cx: &mut Context<Self>) {
        let press = self.model.press_row(entry, index);
        // Those of the row it closed, before the same one is read again.
        self.drop_unwanted_reads();
        if let model::RowPress::Read { id, until } = press {
            self.send(Sent::Read { entry, index }, |requests| requests.read_attachment(id, until), cx);
        }
        self.emit_splices(Due::All, cx);
        cx.notify();
    }

    /// The zone took what read `request` gave it up to byte `upto`.
    fn read_taken(&self, request: RequestId, upto: u64) {
        if let Some(requests) = self.requests() {
            requests.read_taken(request, upto);
        }
    }

    /// Nothing of read `request` is wanted any more.
    fn drop_read(&self, request: RequestId) {
        if let Some(requests) = self.requests() {
            requests.drop_read(request);
        }
    }

    /// Drops the reads of attachments whose rows were closed meanwhile.
    fn drop_unwanted_reads(&mut self) {
        for request in self.model.unwanted_reads() {
            self.drop_read(request);
        }
    }

    /// Opens a tool call's or a relayed text's sheet in the zone's one
    /// sheet (OpenSpec change `agents-ui-reference-gaps`, decision 5).
    pub fn open_sheet(&mut self, sheet: model::ZoneSheet, cx: &mut Context<Self>) {
        if self.model.open_sheet(sheet) {
            self.drop_unwanted_reads();
            self.emit_splices(Due::All, cx);
            cx.notify();
        }
    }

    /// Closes the zone's sheet, whichever it shows.
    pub fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.model.close_sheet();
        self.drop_unwanted_reads();
        self.emit_splices(Due::All, cx);
        cx.notify();
    }

    /// Asks the server to set option `option` (named `name`) to `value`
    /// (`AGENT_SET_OPTION`, OpenSpec change `agents-commands`): nothing
    /// shows as changed until the agent answers; a refusal goes to the
    /// window's notice line ([`OptionRefused`]).
    pub fn set_option(&mut self, option: &str, name: String, value: OptionValue, cx: &mut Context<Self>) {
        // The person's choice, remembered once the agent shows it current
        // (`agents-option-memory`, decision 2).
        let chosen = value.clone();
        match self.through(|requests| requests.set_option(option, value)) {
            Ok(request) => {
                self.model.choose_option(option, chosen);
                self.model.sent(request, Sent::SetOption { name });
            }
            Err(why) => {
                let replied = self.model.not_sent(Sent::SetOption { name }, why);
                self.apply_replied(replied, cx);
            }
        }
        cx.notify();
    }

    /// The session's agent profile, while it remembers its options
    /// (`remember_options`): what the zone's confirmed choices are kept
    /// for and Forget Remembered Options forgets.
    pub fn remembering_profile(&self, cx: &App) -> Option<Profile> {
        self.profile_found(&Settings::get(cx).config).1.filter(|profile| profile.remember_options)
    }

    /// The person's choices the agent now shows current: kept for the
    /// session's profile while it remembers its options (OpenSpec change
    /// `agents-option-memory`, decisions 1 and 2).
    fn remember(&self, remembered: Vec<RememberedValue>, cx: &mut Context<Self>) {
        if remembered.is_empty() {
            return;
        }
        let Some(profile) = self.remembering_profile(cx) else { return };
        if !cx.has_global::<crate::session::AgentOptionsStore>() {
            return;
        }
        gpui::BorrowAppContext::update_global(cx, |store: &mut crate::session::AgentOptionsStore, _| {
            for value in remembered {
                store.remember(&profile.name, value);
            }
        });
    }

    /// The conversation `id` had `values` while its agent was ready: kept
    /// for the zone's host, for a continue into a new session to bring
    /// (OpenSpec change `agents-option-restore-fresh`, decision 6). The
    /// store writes them off the UI thread, coalesced, from the instance
    /// alone.
    fn record_conversation(&self, id: &str, values: Vec<KeptOption>, cx: &mut Context<Self>) {
        if !cx.has_global::<crate::session::AgentOptionsStore>() {
            return;
        }
        gpui::BorrowAppContext::update_global(cx, |store: &mut crate::session::AgentOptionsStore, _| {
            store.record_conversation(&self.host, id, values);
        });
    }

    /// The values a continue of conversation `id` into a new session
    /// brings: the ones this Brindle last recorded for it on the zone's
    /// host (`agents-option-restore-fresh`, decision 3).
    fn brought(&self, id: &str, cx: &App) -> Vec<KeptOption> {
        crate::session::AgentOptionsStore::brought(&self.host, id, cx)
    }

    /// The zone's tab was renamed to `title` by hand (OpenSpec change
    /// `agents-session-info`, decision 8): the agent is asked to rename its
    /// conversation (`AGENT_SET_TITLE`) when the model says it takes one;
    /// a refusal goes to the window's notice line.
    pub fn retitle(&mut self, title: &str, cx: &mut Context<Self>) {
        if self.model.retitle(title) {
            self.send(Sent::SetTitle, |requests| requests.set_title(title), cx);
        }
    }

    /// The window's options palette on the zone: every option, or option
    /// `option`'s choices.
    pub fn ask_options(&mut self, option: Option<String>, cx: &mut Context<Self>) {
        cx.emit(AgentAsk::Options { option });
    }

    /// A press on option `id` under the prompt input: a toggle flips, a
    /// select's choices show in the window's palette.
    pub fn footer_pressed(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.model.footer_flip(id) {
            Some((name, value)) => self.set_option(id, name, value, cx),
            None => self.ask_options(Some(id.to_string()), cx),
        }
    }

    /// Choice `value` of select option `id`, chosen from its menu under the
    /// input: asks the server to set it.
    pub fn footer_chose(&mut self, id: &str, value: &str, cx: &mut Context<Self>) {
        if let Some((name, value)) = self.model.footer_choice(id, value) {
            self.set_option(id, name, value, cx);
        }
    }

    /// `agent_next_mode`: the mode after the current one, wrapping; nothing
    /// without a mode option to step.
    pub fn next_mode(&mut self, cx: &mut Context<Self>) {
        if let Some((option, name, value)) = self.model.next_mode() {
            self.set_option(&option, name, value, cx);
        }
    }

    /// The prompt input's text or cursor changed: the completion list
    /// follows ([`ChatModel::typed`]).
    pub fn typed(&mut self, text: &str, cursor: usize, composing: bool, cx: &mut Context<Self>) {
        self.typed_marked(text, &[], cursor, composing, cx);
    }

    /// [`Agent::typed`] with the ids of the input's inline tokens, in order.
    pub fn typed_marked(&mut self, text: &str, tokens: &[u64], cursor: usize, composing: bool, cx: &mut Context<Self>) {
        self.follow_clears();
        if self.model.typed_marked(text, tokens, cursor, composing) {
            cx.notify();
        }
        self.search_due();
    }

    /// The input changed, the text of the remembered enter `whole` in it or
    /// edited, which takes the enter back.
    pub fn entered_text(&mut self, whole: bool, cx: &mut Context<Self>) {
        if self.model.entered_text(whole) {
            cx.notify();
        }
    }

    /// Sends the file search the model asks for, if any (OpenSpec change
    /// `agents-file-mentions`, decision 7): its answer comes as
    /// [`AgentEvent::Files`], and one that couldn't go shows nothing.
    fn search_due(&mut self) {
        if let Some(query) = self.model.take_search() {
            let outcome = self.through(|requests| requests.find_files(&query));
            self.model.searched(query, outcome);
        }
    }

    /// A key the completion list takes, or a press on its row `label`
    /// (`None`: a key).
    pub fn completion(&mut self, key: Option<CompletionKey>, label: Option<&str>, cx: &mut Context<Self>) {
        self.follow_clears();
        let outcome = match (key, label) {
            (Some(key), _) => self.model.completion_key(key),
            (None, Some(label)) => self.model.suggestion_pressed(label),
            (None, None) => None,
        };
        match outcome {
            Some(KeyOutcome::Redraw) | None => {}
            Some(KeyOutcome::Text(text, cursor)) => cx.emit(AgentUpdate::SetDraftAt(text, cursor)),
            Some(KeyOutcome::Set { option, name, value }) => {
                cx.emit(AgentUpdate::ClearDraft);
                self.set_option(&option, name, value, cx);
            }
            Some(KeyOutcome::Refused(text)) => cx.emit(AttachNotice(text)),
            Some(KeyOutcome::Zone(command)) => {
                cx.emit(AgentUpdate::ClearDraft);
                self.run_zone_command(command, cx);
            }
        }
        self.search_due();
        cx.notify();
    }

    /// A failure alert's Retry (OpenSpec change `agents-air-extensions`,
    /// decision 7): the server sends user entry `prompt` again
    /// (`AGENT_RETRY`); a refusal is shown beside the prompt input.
    pub fn retry(&mut self, prompt: EntryId, cx: &mut Context<Self>) {
        self.send(Sent::Retry, |requests| requests.retry(prompt.0), cx);
    }

    /// The queue row's `Send now`, or `agent_send_now` (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`): the waiting message goes to the
    /// agent now. Nothing happens on a second press; a refusal's reason goes
    /// to the window's notice line.
    pub fn send_now(&mut self, cx: &mut Context<Self>) {
        self.follow_send_now();
        match self.model.send_now() {
            model::SendNow::Send => {
                self.send(Sent::SendNow, |requests| requests.send_now(), cx);
                // The button goes at the press, not at the server's answer.
                cx.notify();
            }
            model::SendNow::Nothing => {}
            model::SendNow::Refused(text) => cx.emit(OptionRefused(text)),
        }
    }

    /// Whether the session's core takes `AGENT_SEND_NOW`, as its link says
    /// now; the queue row follows.
    fn follow_send_now(&mut self) -> bool {
        let offered = self.requests().is_some_and(|requests| requests.offers_send_now());
        self.model.set_send_now_offered(offered)
    }

    /// Whether the session's core takes `AGENT_REMOTE`, as its link says
    /// now; the `Remote` button follows.
    fn follow_remote_control(&mut self) -> bool {
        let takes = self.requests().is_some_and(|requests| requests.takes_remote_control());
        self.model.set_takes_remote(takes)
    }

    /// Gives the session the config's permission rules as they are now, when it
    /// doesn't have them (OpenSpec change `agents-permission-rules`, decision
    /// 8): after an attach or a reconnect, and after a reload that changed
    /// them; the `Rules` button follows what its core takes. One that couldn't
    /// go is tried again at the next event, as while the session starts.
    fn follow_rules(&mut self, cx: &mut Context<Self>) {
        if !cx.has_global::<Settings>() {
            return;
        }
        let profile = self.session_profile_name();
        let rules = rules_form(&profile, &self.host, cx);
        let takes = self.requests().and_then(|requests| requests.takes_rules());
        if self.model.set_takes_rules(takes, !rules.is_none()) {
            cx.notify();
        }
        if let Ok(Some(request)) = self.through(|requests| requests.give_rules(&profile, &rules)) {
            self.model.sent(request, Sent::Rules);
        }
    }

    /// `act` from the `Rules` button's menu, or from its palette command
    /// (decision 10): the button changes when the server says so. Opening the
    /// config is the window's to do.
    pub fn rules_act(&mut self, act: model::RulesAct, cx: &mut Context<Self>) {
        match act {
            model::RulesAct::OpenConfig => cx.emit(AgentAsk::OpenConfig),
            model::RulesAct::Pause | model::RulesAct::Resume => {
                if let Some(paused) = self.model.rules_pause(act) {
                    self.send(Sent::RulesPause, |requests| requests.pause_rules(paused), cx);
                }
            }
        }
    }

    /// `act` from the `Remote` button's menu, or from its palette command
    /// (OpenSpec change `agents-remote-control`, decision 7). Turning it on
    /// or off asks the server, and the button changes when the state comes;
    /// what can't be done now goes to the window's notice line.
    pub fn remote_act(&mut self, act: model::RemoteAct, cx: &mut Context<Self>) {
        match self.model.remote_does(act) {
            model::RemoteDoes::Change { on } => {
                self.send(Sent::RemoteControl, |requests| requests.change_remote_control(on), cx);
            }
            model::RemoteDoes::Copy(link) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.as_str().to_string()));
            }
            model::RemoteDoes::Open(link) => {
                let opener = crate::settings::Settings::get(cx).link_opener();
                let failed = crate::links::open_unnamed(link.as_str(), "the session link", opener);
                cx.spawn(async move |this, cx| {
                    if let Some(text) = failed.await {
                        this.update(cx, |_, cx| cx.emit(OptionRefused(text))).ok();
                    }
                })
                .detach();
            }
            model::RemoteDoes::Refused(text) => cx.emit(OptionRefused(text)),
            model::RemoteDoes::Nothing => {}
        }
    }

    /// The held prompt's send again (`agent_resend`).
    pub fn resend(&mut self, cx: &mut Context<Self>) {
        if self.model.resend() {
            self.send(Sent::Resend, |requests| requests.resend(), cx);
        }
    }

    /// The queue row's remove, or a held prompt's discard
    /// (`agent_unqueue`): after the session ended only the row goes.
    pub fn unqueue(&mut self, cx: &mut Context<Self>) {
        match self.model.unqueue() {
            Unqueue::Send => self.send(Sent::Unqueue, |requests| requests.unqueue(), cx),
            Unqueue::Cleared => cx.notify(),
            Unqueue::Nothing => {}
        }
    }

    /// Stops the running turn (escape, the stop button, `agent_cancel`), or
    /// first a send on its way (OpenSpec change `agents-prompt-images`).
    /// An enter remembered behind a prompt is forgotten with either, or
    /// with neither: nothing goes to the agent after a stop by itself.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.model.forget_enter() {
            cx.notify();
        }
        if self.stop_send(cx) {
            return;
        }
        if !self.model.cancel() {
            return;
        }
        if let Err(why) = self.through(|requests| requests.cancel()) {
            self.model.cancel_not_sent(why);
            cx.notify();
        }
    }

    /// Chooses `option` for the permission request in `entry` of the
    /// conversation shown: a subagent's is answered naming its thread
    /// (OpenSpec change `agents-air-background-work`).
    pub fn answer(&mut self, entry: EntryId, option: &str, cx: &mut Context<Self>) {
        let option = option.to_string();
        match self.model.answer_shown(entry, &option) {
            Some(None) => self.send(Sent::Answer(entry), |requests| requests.answer(entry.0, Some(option)), cx),
            Some(Some(thread)) => {
                self.send(Sent::AnswerIn, |requests| requests.answer_in(thread.0, entry.0, Some(option)), cx);
            }
            None => {}
        }
    }

    /// Chooses `option` for subagent `thread`'s pending request `entry`, as
    /// the main conversation draws it (OpenSpec change
    /// `agents-breadcrumb-menus`, decision 4): sent naming its thread, to
    /// the conversation that asked, once. Only a person's press comes here.
    pub fn answer_ask(&mut self, thread: ThreadId, entry: EntryId, option: &str, cx: &mut Context<Self>) {
        if self.model.answer_ask(thread, entry, option) {
            let option = option.to_string();
            self.send(Sent::AnswerIn, |requests| requests.answer_in(thread.0, entry.0, Some(option)), cx);
        }
    }

    /// Tries the filter `when` on pending request `entry` of subagent
    /// `thread`, or of the main conversation, and asks what rules would allow
    /// it (`AGENT_RULE_TRY`): the answer comes as a [`RuleTryAnswer`].
    pub fn try_rule(&mut self, thread: Option<ThreadId>, entry: EntryId, when: Option<&str>) -> Result<(), NotSent> {
        let thread = thread.map(|thread| thread.0);
        self.rule_try = Some(self.through(|requests| requests.try_rule(thread, entry.0, when))?);
        Ok(())
    }

    /// Which of the zone's sessions this is, one after another: an entry's
    /// number names a request only within one.
    pub fn session_number(&self) -> u64 {
        self.renewed
    }

    /// Chooses the one `allow_once` option of pending request `entry`, of
    /// subagent `thread` or of the main conversation, of session `session`
    /// ([`Agent::session_number`]), as the person's own choice: the rule
    /// editor's Save and Allow Once. It answers that request whatever
    /// conversation is shown, and nothing once it no longer waits. One that
    /// waits and can't be answered now is said on the notice line.
    pub fn allow_once(&mut self, session: u64, thread: Option<ThreadId>, entry: EntryId, cx: &mut Context<Self>) {
        if session != self.renewed {
            return;
        }
        let Some(option) = self.model.allow_once_of(thread, entry) else { return };
        match thread {
            Some(thread) if self.model.answer_ask(thread, entry, &option) => {
                self.send(Sent::AnswerIn, |requests| requests.answer_in(thread.0, entry.0, Some(option)), cx);
            }
            None if self.model.answer(entry, &option) => {
                self.send(Sent::Answer(entry), |requests| requests.answer(entry.0, Some(option)), cx);
            }
            Some(_) | None => cx.emit(OptionRefused(ALLOWED_NOTHING.to_owned())),
        }
    }

    /// Asks the agent to stop background task `id` (`AGENT_STOP_TASK`,
    /// decision 10), when it can be stopped; a refusal goes to the
    /// window's notice line.
    pub fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(task) = self.model.stoppable_tasks().into_iter().find(|task| task.id == id) else { return };
        let name = task.name.clone();
        let id = id.to_string();
        self.send(Sent::StopTask { name }, |requests| requests.stop_task(&id), cx);
    }

    /// Pauses, resumes or clears the agent's goal (`AGENT_GOAL`, decision
    /// 12), when the goal takes that action now; a refusal goes to the
    /// window's notice line.
    pub fn goal_action(&mut self, action: GoalAction, cx: &mut Context<Self>) {
        if model::goal_actions(self.model.goal()).contains(&action) {
            self.send(Sent::Goal(action), |requests| requests.goal(action), cx);
        }
    }

    /// Opens background task `id` from the background-work menu (decision
    /// 10): its call's sheet in its conversation, or its own sheet.
    pub fn open_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(step) = self.model.open_task(id) {
            self.apply_show(step, cx);
        }
        cx.notify();
    }

    /// A press on waiting question `entry`'s `Submit` (`submit`) or
    /// `Cancel` (OpenSpec changes `agents-form-elicitation` and
    /// `agents-question-steps`): sends the card's values or a decline
    /// (`AGENT_REPLY`) off the UI thread; a submit while a field breaks its
    /// rules shows every field's problem and sends nothing, and says which
    /// field to focus and how.
    pub fn reply(&mut self, entry: EntryId, submit: bool, cx: &mut Context<Self>) -> Option<(String, model::HeldFocus)> {
        let reply = match self.model.question_reply(entry, submit) {
            Some(model::QuestionPress::Send(QuestionReply::Submit(values))) => Reply::Submit { values },
            Some(model::QuestionPress::Send(QuestionReply::Skip)) => Reply::Skip,
            Some(model::QuestionPress::Held { first, focus }) => {
                cx.notify();
                return Some((first, focus));
            }
            None => {
                cx.notify();
                return None;
            }
        };
        self.send(Sent::Reply(entry), |requests| requests.reply(entry.0, reply), cx);
        None
    }

    /// Waiting question `entry`'s `Next` (decision 2 of
    /// `agents-question-steps`): the card's step moves, or its field is held.
    pub fn question_next(&mut self, entry: EntryId, cx: &mut Context<Self>) -> Option<model::Next> {
        let moved = self.model.question_next(entry);
        cx.notify();
        moved
    }

    /// Waiting question `entry`'s `Back`: the step now shown, none on the
    /// first.
    pub fn question_back(&mut self, entry: EntryId, cx: &mut Context<Self>) -> Option<model::QuestionStep> {
        let step = self.model.question_back(entry);
        cx.notify();
        step
    }

    /// Waiting question `entry` shows step `to` with no check: the step
    /// shown now.
    pub fn question_jump(&mut self, entry: EntryId, to: model::QuestionStep, cx: &mut Context<Self>) -> Option<model::QuestionStep> {
        let step = self.model.question_jump(entry, to);
        cx.notify();
        step
    }

    /// Waiting question `entry` shows the step beside the one shown, with
    /// no check: the step shown now.
    pub fn question_neighbour(
        &mut self,
        entry: EntryId,
        direction: model::StepDirection,
        cx: &mut Context<Self>,
    ) -> Option<model::QuestionStep> {
        let step = self.model.question_neighbour(entry, direction);
        cx.notify();
        step
    }

    /// The card edited field `key` of waiting question `entry`: whether its
    /// draft changed (OpenSpec change `agents-form-elicitation`).
    pub fn edit_question(&mut self, entry: EntryId, key: &str, edit: model::FieldEdit, cx: &mut Context<Self>) -> bool {
        let changed = self.model.edit_question(entry, key, edit);
        if changed {
            cx.notify();
        }
        changed
    }

    /// Focus left field `key` of waiting question `entry`: its problem
    /// shows from now on.
    pub fn leave_field(&mut self, entry: EntryId, key: &str, cx: &mut Context<Self>) -> bool {
        let changed = self.model.leave_field(entry, key);
        if changed {
            cx.notify();
        }
        changed
    }

    /// The card's focus is on option `focused` (its field's key and its
    /// value) of waiting question `entry`, or on none: the preview follows.
    pub fn focus_option(&mut self, entry: EntryId, focused: Option<(String, String)>, cx: &mut Context<Self>) -> bool {
        let changed = self.model.focus_option(entry, focused);
        if changed {
            cx.notify();
        }
        changed
    }

    /// The zone's workspace says, at `now`, whether the zone is shown: in
    /// the selected tab of an active window, focused or not (OpenSpec
    /// change `agents-usage-antigravity`, decision 4). A zone coming into
    /// view asks its host to read Antigravity's limits when due; one shown
    /// asks again when a turn ends.
    pub fn set_shown(&mut self, shown: bool, now: EpochSeconds, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.shown, shown);
        self.quota_ask.set_program(&self.command);
        if shown && !was && self.quota_ask.shown(now) {
            self.ask_quota(now, cx);
        }
    }

    /// Whether the zone asked for its agent's limits.
    #[cfg(test)]
    pub fn quota_asked(&self) -> bool {
        self.quota_ask.asked()
    }

    /// The zone gained focus: it asks for its directory's git state, which
    /// catches a change made elsewhere (OpenSpec change
    /// `agents-git-status`, decision 5).
    pub fn git_focused(&mut self, cx: &mut Context<Self>) {
        self.git_trigger(model::GitTrigger::Focused, cx);
        cx.notify();
    }

    /// The full path of the zone's directory, as far as it is known: what
    /// its git state is asked by ([`model::git_dir`]) and its breadcrumb's
    /// tooltip says. By the home its own connection's server stated, never
    /// one remembered from an earlier connection, which may be stale.
    pub fn full_dir(&self, cx: &App) -> Option<String> {
        let home = match &self.host {
            Host::Local => home_of(&self.host, cx),
            Host::Remote { .. } => {
                self.requests().and_then(|requests| requests.home()).map(|home| home.as_str().to_string())
            }
        };
        let zone = self.directory.as_ref().map(|dir| dir.to_string_lossy());
        let conversation = self.model.conversation().map(|conversation| conversation.cwd.as_str());
        model::git_dir(zone.as_deref(), conversation, home.as_deref(), self.host.path_style(LOCAL_PATH_STYLE))
    }

    /// Where the zone's agent runs, as a sent file's row needs it: this
    /// machine, or a remote with its name, its home directory as far as its
    /// own connection's server has said it, and how it writes a path
    /// (OpenSpec change `agents-mcp-server`, decision 14).
    pub fn sent_place(&self) -> model::sent::Place {
        match &self.host {
            Host::Local => model::sent::Place::Here,
            Host::Remote { .. } => model::sent::Place::Remote {
                host: self.host.label(),
                home: self.requests().and_then(|requests| requests.home()).map(|home| home.as_str().to_string()),
                style: self.host.path_style(LOCAL_PATH_STYLE),
            },
        }
    }

    /// The Show Sent File in Folder… palette's rows now
    /// ([`ChatModel::sent_choices`]).
    pub fn sent_choices(&self) -> Vec<model::sent::SentChoice> {
        self.model.sent_choices(&self.sent_place())
    }

    /// A press on `at` failed for `why`, as the view's tests have one.
    #[cfg(test)]
    fn sent_failed(&mut self, at: model::sent::SentAt, why: &str, cx: &mut Context<Self>) {
        self.model.sent_failed(at, why);
        self.drive_sent(cx);
        cx.notify();
    }

    /// The full directory the agent really runs in, as far as the zone's
    /// directory and its conversation say ([`model::own_dir`]), with no
    /// home standing in for a `~`: what the conversations plans compare a
    /// zone by (OpenSpec change `agents-resume-asks-directory`, decision 5).
    pub fn own_dir(&self) -> Option<String> {
        let zone = self.directory.as_ref().map(|dir| dir.to_string_lossy());
        let conversation = self.model.conversation().map(|conversation| conversation.cwd.as_str());
        model::own_dir(zone.as_deref(), conversation, self.host.path_style(LOCAL_PATH_STYLE))
    }

    /// A trigger of the zone's git ask ([`model::GitWatch`]): sent when the
    /// watch says so, for the zone's directory in full and in its host's
    /// path style, only while the link is up.
    fn git_trigger(&mut self, trigger: model::GitTrigger, cx: &App) {
        let style = self.host.path_style(LOCAL_PATH_STYLE);
        let dir = self.full_dir(cx);
        let connected = self.model.link() == Link::Up;
        if let Some(dir) = self.model.git_mut().trigger(trigger, dir.as_deref(), style, connected) {
            self.ask_git(dir, cx);
        }
    }

    /// [`model::GitTrigger::DirectoryChanged`] when the directory git is
    /// asked of isn't the one its watch knows: the zone's changed, or its
    /// full path is known now.
    fn git_follow_dir(&mut self, cx: &App) {
        let dir = self.full_dir(cx);
        if dir.as_deref().is_some_and(|dir| self.model.git().moved(dir)) {
            self.git_trigger(model::GitTrigger::DirectoryChanged, cx);
        }
    }

    /// Sends `GIT_STATUS` for `dir`, its reads running `[agent]
    /// git_command` (the default without a config, as in a test window): a
    /// non-blocking queue to the connection's writer, as every zone
    /// request is.
    fn ask_git(&mut self, dir: String, cx: &App) {
        let command = cx
            .try_global::<Settings>()
            .map_or_else(crate::config::default_git_command, |settings| settings.config.agent.git_command.clone());
        let outcome = self.through(|requests| requests.ask_git(dir, command));
        self.model.git_mut().sent(outcome);
    }

    /// Asks for the agent's limits, naming the zone's profile's reader. The
    /// reader is a program Brindle starts under the profile, so it gets the
    /// profile's secrets as any start does, read without a prompt: while
    /// secrets are locked it isn't started, and is asked for again at the
    /// next trigger (OpenSpec changes `env-secrets` and
    /// `secrets-editors-and-global-switch`).
    fn ask_quota(&mut self, now: EpochSeconds, cx: &mut Context<Self>) {
        let (reader, wanted) = {
            let config = &Settings::get(cx).config;
            let profile = self.profile_found(config).1;
            let reader = profile.as_ref().and_then(model::quota_reader);
            let wanted = profile.as_ref().filter(|_| reader.is_some()).and_then(|profile| start_secrets::wanted(config, profile, &self.host));
            (reader, wanted)
        };
        let (Some(mut reader), Some(wanted)) = (reader.clone(), wanted) else { return self.send_quota(reader, now) };
        // Held for an Unlock, the reader isn't asked: the next trigger asks.
        let Some((here, answer)) = start_secrets::ask_reader(wanted, cx) else { return };
        self._quota_secrets = Some(cx.spawn(async move |this, cx| {
            let Ok(resolved) = answer.await else { return };
            here.fill(&mut reader.env, &resolved);
            this.update(cx, |this, _| this.send_quota(Some(reader), now)).ok();
        }));
    }

    /// Sends the limits' ask.
    fn send_quota(&mut self, reader: Option<QuotaReader>, now: EpochSeconds) {
        match self.through(|requests| requests.ask_quota(reader)) {
            Ok(_) => self.quota_ask.sent(now),
            // Asked again when next shown.
            Err(why) => log::debug!("an agent zone didn't ask for its limits: {why:?}"),
        }
    }

    /// The user typed into the prompt input: a `done` or `error` showing
    /// is seen.
    pub fn seen(&mut self, cx: &mut Context<Self>) {
        if self.model.seen().is_some() {
            cx.emit(ZoneEvent::Status(None));
            cx.notify();
        }
    }

    /// The Earlier row is in view (`row_in_view`), and was in the frame
    /// before (`was_in_view`): asks for the page before the window when the
    /// model says so (OpenSpec change `agents-log-paging` decision 11).
    pub fn fetch_if_due(&mut self, row_in_view: bool, was_in_view: bool, cx: &mut Context<Self>) {
        if let Some(fetch) = self.model.fetch_due(row_in_view, was_in_view) {
            self.send_fetch(fetch, cx);
        }
    }

    /// A press on the Earlier row after a failed fetch: asks again.
    pub fn retry_fetch(&mut self, cx: &mut Context<Self>) {
        if let Some(fetch) = self.model.retry() {
            self.send_fetch(fetch, cx);
        }
    }

    /// The shown subagent's Earlier row is in view: asks for its older
    /// entries as [`Agent::fetch_if_due`] does for main's.
    pub fn subagent_fetch_if_due(&mut self, row_in_view: bool, was_in_view: bool, cx: &mut Context<Self>) {
        if let Some((thread, fetch)) = self.model.subagent_fetch_due(row_in_view, was_in_view) {
            self.send_subagent_fetch(thread, fetch, cx);
        }
    }

    /// A press on the shown subagent's failed Earlier row: asks again.
    pub fn retry_subagent_fetch(&mut self, cx: &mut Context<Self>) {
        if let Some((thread, fetch)) = self.model.subagent_retry() {
            self.send_subagent_fetch(thread, fetch, cx);
        }
    }

    fn send_subagent_fetch(&mut self, thread: ThreadId, fetch: Fetch, cx: &mut Context<Self>) {
        let max_bytes = u32::try_from(fetch.max_bytes).unwrap_or(u32::MAX);
        match self.through(|requests| requests.fetch_in(thread.0, fetch.before.0, max_bytes)) {
            Ok(request) => self.model.fetching_thread(request, thread),
            Err(why) => {
                let _nothing = self.model.not_sent(Sent::ThreadFetch(thread), why);
            }
        }
        cx.notify();
    }

    fn send_fetch(&mut self, fetch: Fetch, cx: &mut Context<Self>) {
        let max_bytes = u32::try_from(fetch.max_bytes).unwrap_or(u32::MAX);
        match self.through(|requests| requests.fetch(fetch.before.0, max_bytes)) {
            Ok(request) => self.model.fetching(request),
            Err(why) => {
                // A fetch's refusal is its row's state: nothing to apply.
                let _nothing = self.model.not_sent(Sent::Fetch, why);
            }
        }
        cx.notify();
    }

    // The conversation's selection (OpenSpec change `agents-chat-selection`):
    // only the zone's view draws it, so these notify nothing; the view
    // draws again when one says the selection changed.

    /// A press on a text of list `which` at `at`.
    pub fn select_press(&mut self, which: model::Which, at: model::ChatPoint, clicks: usize, shift: bool) {
        self.model.select_press(which, at, clicks, shift);
    }

    /// The drag moved to `at`: whether the selection changed.
    pub fn select_drag(&mut self, which: model::Which, at: model::ChatPoint) -> bool {
        self.model.select_drag(which, at)
    }

    /// The drag ended: whether the selection changed.
    pub fn select_release(&mut self, which: model::Which) -> bool {
        self.model.select_release(which)
    }

    /// Drops list `which`'s selection: whether there was one.
    pub fn clear_selection(&mut self, which: model::Which) -> bool {
        self.model.clear_selection(which)
    }

    /// A thought's trigger.
    pub fn toggle_thought(&mut self, entry: EntryId, cx: &mut Context<Self>) {
        let splices = self.model.toggle_thought(entry);
        self.shown_splices(splices, cx);
    }

    /// `toggle_agent_thoughts`.
    pub fn toggle_thoughts(&mut self, cx: &mut Context<Self>) {
        let splices = self.model.toggle_thoughts();
        self.shown_splices(splices, cx);
    }

    /// A step group's summary pressed (OpenSpec change `agents-tool-steps`).
    pub fn toggle_step_group(&mut self, key: EntryId, cx: &mut Context<Self>) {
        let splices = self.model.toggle_step_group(key);
        self.shown_splices(splices, cx);
    }

    /// `toggle_agent_steps`.
    pub fn toggle_steps(&mut self, cx: &mut Context<Self>) {
        let splices = self.model.toggle_steps();
        self.shown_splices(splices, cx);
    }

    /// `agent_previous_tool_call` and `agent_next_tool_call` (OpenSpec
    /// change `agents-ui-reference-gaps`, decision 5): whether a tool
    /// call's sheet shows now.
    pub fn step_tool_sheet(&mut self, direction: model::Direction, cx: &mut Context<Self>) -> bool {
        let opened = self.model.step_tool_sheet(direction);
        if opened {
            self.emit_splices(Due::All, cx);
            cx.notify();
        }
        opened
    }

    /// `toggle_detail_notices`.
    pub fn toggle_detail_notices(&mut self, cx: &mut Context<Self>) {
        let splices = self.model.toggle_detail_notices();
        self.splices(splices, cx);
    }

    /// `toggle_agent_plan`, or a press on a plan's line (OpenSpec change
    /// `agents-plans`): open or close the zone's plans.
    pub fn toggle_plan(&mut self, cx: &mut Context<Self>) {
        if self.model.toggle_plan() {
            cx.notify();
        }
    }

    /// A press on plan `plan`'s dismiss mark, or `agent_dismiss_plan` with
    /// `None` for every plan the zone shows: the server is asked to put it
    /// away (`AGENT_DISMISS_PLAN`), and it goes with the change that
    /// removes it; a refusal goes to the window's notice line.
    pub fn dismiss_plan(&mut self, plan: Option<String>, cx: &mut Context<Self>) {
        if self.model.plans().is_empty() {
            return;
        }
        self.send(Sent::DismissPlan, |requests| requests.dismiss_plan(plan.as_deref()), cx);
    }

    fn splices(&mut self, splices: Vec<Splice>, cx: &mut Context<Self>) {
        if !splices.is_empty() {
            cx.emit(AgentUpdate::Splices(splices));
            cx.notify();
        }
    }

    /// A restore's note (the recorded profile is gone), shown above the
    /// conversation.
    pub fn note(&mut self, text: &str, cx: &mut Context<Self>) {
        self.model.set_note(text);
        cx.notify();
    }

    /// The status the zone shows (design.md decision 10).
    pub fn status(&self) -> Option<State> {
        self.model.shown_status()
    }

    /// The zone's title: the agent's name, else the profile's.
    pub fn title(&self) -> String {
        self.model.title()
    }

    /// The tab's profile is now called `name` (renamed in the settings
    /// dialog): a title that is the profile's follows it.
    pub fn set_profile_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let before = self.model.title();
        self.model.set_profile_name(name);
        if self.model.title() != before {
            cx.emit(ZoneEvent::TitleChanged);
            cx.notify();
        }
    }

    /// The endpoint the zone runs on.
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// Where the session was started: the spawn's directory, or the one
    /// its listing gave, as it was written. A remote's `~` stays, for only
    /// the environment an agent starts with says what it stands for
    /// ([`Agent::full_dir`] is the full path).
    pub fn directory(&self) -> Option<&PathBuf> {
        self.directory.as_ref()
    }

    /// The profile's command, the endpoint as the config names it (its
    /// remote's name, "this machine" locally; [`Host::label`]): what the
    /// alerts name, as a terminal's refusal does (OpenSpec change
    /// `profiles-ask-directory`, decision 4).
    pub fn names(&self) -> (&str, String) {
        (&self.command, self.host.label())
    }

    /// The session (id and key) a quit leaves for the next launch, while
    /// the zone holds one that is open ([`ChatModel::keeps_session`]).
    pub fn server_session(&self) -> Option<(SessionId, Option<SessionKey>)> {
        match &self.hold {
            Hold::Open(requests) if self.model.keeps_session() => requests.id_and_key(),
            Hold::Open(_) | Hold::NoServer | Hold::Left => None,
        }
    }

    /// The user closed the zone: the session ends (`CLOSE`). Once is
    /// enough.
    pub fn close(&mut self) {
        self.log_renders();
        self.leave_sent();
        if let Hold::Open(requests) = std::mem::replace(&mut self.hold, Hold::Left) {
            requests.close();
        }
    }

    /// Brindle is quitting: the session is left running, detached with its
    /// tab's `layout` (every agent session is kept: there is no agent
    /// `-e`). Done explicitly, never in a drop (`process R16`).
    pub fn quit_with(&mut self, layout: Option<serde_json::Value>) {
        self.log_renders();
        self.leave_sent();
        if let Hold::Open(requests) = std::mem::replace(&mut self.hold, Hold::Left) {
            match self.model.leave_on_quit() {
                Leaving::Close => requests.close(),
                Leaving::Detach => requests.detach_with(layout),
            }
        }
    }

    /// Logs how much the zone rendered (OpenSpec change
    /// `agents-absorb-cost`, decision 4), once, when it is left: the perf
    /// suite reads the line.
    fn log_renders(&self) {
        if !matches!(self.hold, Hold::Left) {
            let stats = self.model.render_stats();
            log::debug!("agent renders={} bytes={}", stats.renders, stats.bytes);
        }
    }

    /// Where the agent a conversations palette lists through is
    /// ([`ChatModel::lister_state`]).
    pub fn lister_state(&self) -> model::ListerState {
        self.model.lister_state(&self.command, &self.host.name())
    }

    /// What the conversations plans know of the zone's agent: what it runs
    /// and the conversation it has.
    pub fn run_facts(&self) -> (conversations::ZoneRun, Option<String>) {
        (self.model.zone_run(), self.model.conversation().map(|conversation| conversation.id.clone()))
    }

    /// Keeps the core's copy of the tab's layout current while the session
    /// is open.
    pub fn set_layout(&self, layout: Option<serde_json::Value>) {
        if let (Hold::Open(requests), true) = (&self.hold, self.model.keeps_session()) {
            requests.set_layout(layout);
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
mod tests;
