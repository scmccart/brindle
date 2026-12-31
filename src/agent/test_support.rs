//! What the agent zone's `TestAppContext` tests share: an app set up as
//! Brindle sets itself up, fake requests that record what the zone sends,
//! and an agent fed through a real sink.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Entity, TestAppContext};
use parking_lot::Mutex;

use crate::FirstPrompt;
use crate::agent::model::{ChatModel, NotSent};
use crate::agent::shared::AgentShared;
use crate::agent::sink::Sink;
use crate::agent::spawn::{AgentRestartRequest, AgentSpawnRequest};
use crate::agent::transcript::{AgentState, Entry, EntryId, Event, GoalAction};
use crate::agent::{Agent, Connect, Requests};
use crate::config::{Config, ConfigReport, Profile};
use crate::server::{AgentStart, Host, HostHome};
use crate::server::SessionKey;
use brindle_remote_protocol::client::{OptionValue, PromptAttachment, Reply, UploadKind};
use brindle_remote_protocol::{RequestId, SessionId};
use crate::settings::Settings;

/// A test app with Brindle's bindings, the `brindle-ui` setup, the light
/// tokens and the default settings.
pub fn app() -> TestAppContext {
    let cx = TestAppContext::single();
    cx.update(|cx| {
        brindle_ui::init(cx);
        cx.bind_keys(crate::actions::default_bindings());
        brindle_ui::UiTheme::set(brindle_ui::Tokens::neutral_light(), cx);
        cx.set_global(Settings::new(Config::default(), ConfigReport::default(), Vec::new(), Settings::unused_config_path()));
    });
    cx
}

/// An agent of `profile` on this machine over `feed` and `requests`, in
/// `directory`, continuing in new sessions through `connect`, made as a
/// spawn makes its zone (`Agent::linked`): its command, the one a terminal
/// login runs again, is the profile's.
pub fn linked(
    model: ChatModel,
    feed: crate::agent::sink::Feed,
    requests: Box<dyn Requests>,
    profile: &Profile,
    directory: Option<PathBuf>,
    connect: Connect,
    cx: &mut gpui::Context<Agent>,
) -> Agent {
    Agent::linked(model, feed, Ok(requests), profile, &Host::Local, directory, connect, cx)
}

/// Makes the app's config `text`.
pub fn set_config(text: &str, cx: &mut TestAppContext) {
    let config = Config::parse(text).unwrap().config;
    cx.update(|cx| cx.set_global(Settings::new(config, ConfigReport::default(), Vec::new(), Settings::unused_config_path())));
}

/// A config whose agent profile `Fake` runs `fake-acp --acp`.
pub const FAKE_PROFILE: &str = "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\nargs = [\"--acp\"]\n";

/// What the zone sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// A prompt with no attachments.
    Prompt(String),
    /// A prompt with attachments (OpenSpec change `agents-prompt-context`).
    PromptWith(String, Vec<PromptAttachment>),
    /// An upload (OpenSpec change `agents-prompt-images`): its kind, name
    /// and bytes.
    Upload(UploadKind, String, Vec<u8>),
    /// A stop of the upload with this request's id.
    StopUpload(RequestId),
    /// A read of a kept attachment, to a byte.
    ReadAttachment(u64, u64),
    /// A read of the copy of a sent file, from an offset (OpenSpec change
    /// `agents-sent-files`).
    ReadSent(u64, u64),
    /// The same of its small picture, within an edge (OpenSpec change
    /// `agents-small-thumbnails`).
    ReadSmall(u64, u64, u32),
    /// What a read gave was taken up to a byte, and a read isn't wanted any
    /// more (OpenSpec change `remotes-pace-transfers`).
    ReadTaken(RequestId, u64),
    DropRead(RequestId),
    /// `AGENT_FIND_FILES` (OpenSpec change `agents-file-mentions`).
    FindFiles(String),
    Resend,
    Unqueue,
    /// `AGENT_SEND_NOW` (OpenSpec change `agents-prompt-ghost-text-send-now`).
    SendNow,
    /// `AGENT_REMOTE` (OpenSpec change `agents-remote-control`).
    RemoteControl(bool),
    /// `AGENT_RULES` with the profile, and `AGENT_RULES_PAUSE` (OpenSpec
    /// change `agents-permission-rules`).
    Rules(String, Box<brindle_remote_protocol::client::RulesForm>),
    PauseRules(bool),
    /// `AGENT_RULE_TRY`, with the thread, the entry, and the filter.
    TryRule(Option<u32>, u64, Option<String>),
    Answer(u64, Option<String>),
    /// `AGENT_REPLY` to a question (OpenSpec change
    /// `agents-form-elicitation`).
    Reply(u64, Reply),
    Cancel,
    Close,
    Detach(Option<serde_json::Value>),
    Layout(Option<serde_json::Value>),
    Restart(AgentRestartRequest),
    Login(String),
    Fetch(u64, u32),
    List(Option<String>),
    /// The conversation chosen, and the values it brings.
    Choose(Option<String>, Vec<brindle_remote_protocol::client::KeptOption>),
    SetOption(String, OptionValue),
    SetTitle(String),
    DismissPlan(Option<String>),
    /// `AGENT_RETRY` of a user entry (OpenSpec change
    /// `agents-air-extensions`).
    Retry(u64),
    /// `AGENT_CLEAR` with the restart it carries (OpenSpec change
    /// `agents-clear-rename`).
    Clear(Option<AgentRestartRequest>),
    /// `AGENT_LIST` of the archived conversations (OpenSpec change
    /// `agents-air-session-management`).
    ListArchived(Option<String>),
    /// `AGENT_REWIND` to a user entry.
    Rewind(u64),
    /// `AGENT_FORK` before a user entry, or whole.
    Fork(Option<u64>),
    /// `AGENT_ARCHIVE` of a listed conversation, or its unarchive.
    Archive(String, bool),
    /// `AGENT_RENAME` of a listed conversation.
    Rename(String, String),
    /// `AGENT_WATCH` of a subagent thread, or its end (OpenSpec change
    /// `agents-air-background-work`).
    Watch(Option<u32>),
    /// `AGENT_STOP_TASK` of a background task.
    StopTask(String),
    /// `QUOTA_READ` naming the session (OpenSpec change
    /// `agents-usage-antigravity`), and the profile of the reader it
    /// names with it, if any.
    AskQuota(Option<String>),
    /// `GIT_STATUS` for a directory (OpenSpec change `agents-git-status`),
    /// and the command its reads run.
    AskGit(String, Vec<String>),
    /// `AGENT_GOAL` with its action.
    Goal(GoalAction),
    /// `AGENT_PERMISSION` naming a subagent thread: the thread, the entry
    /// and the option.
    AnswerIn(u32, u64, Option<String>),
    /// `AGENT_FETCH` naming a subagent thread: the thread, the entry before
    /// which, and the bytes.
    FetchIn(u32, u64, u32),
}

pub type Calls = Rc<RefCell<Vec<Call>>>;

/// Requests that record each call and answer with the next id, or, while
/// `refuse` holds a reason, with that.
pub struct FakeRequests {
    calls: Calls,
    next: Rc<Cell<RequestId>>,
    pub refuse: Rc<Cell<Option<NotSent>>>,
    /// The session's id.
    session: SessionId,
    /// Whether the fake core takes `AGENT_CLEAR`.
    pub clears: Rc<Cell<bool>>,
    /// Whether the fake core takes `AGENT_SEND_NOW`.
    pub send_nows: Rc<Cell<bool>>,
    /// Whether the fake core takes the four management requests.
    pub manages: Rc<Cell<bool>>,
    /// The home directory the fake core said.
    pub home: SaidHome,
    pub rules: FakeRules,
}

/// Whether a fake core takes permission rules (not known until a test says, as
/// before a link), and those that its link was given.
#[derive(Clone, Default)]
pub struct FakeRules {
    pub takes: Rc<Cell<Option<bool>>>,
    given: Rc<RefCell<Option<brindle_remote_protocol::client::RulesForm>>>,
}

impl FakeRules {
    /// The link went down and up: it was given none.
    pub fn relink(&self) {
        *self.given.borrow_mut() = None;
    }
}

/// The home directory a fake core said, none until a test says one
/// (OpenSpec change `agents-remote-home-paths`).
pub type SaidHome = Rc<RefCell<Option<HostHome>>>;

impl FakeRequests {
    fn record(&self, call: Call) -> Result<RequestId, NotSent> {
        self.calls.borrow_mut().push(call);
        if let Some(why) = self.refuse.get() {
            return Err(why);
        }
        let id = self.next.get();
        self.next.set(id + 1);
        Ok(id)
    }
}

impl Requests for FakeRequests {
    fn prompt(&self, text: &str, attachments: Vec<PromptAttachment>) -> Result<RequestId, NotSent> {
        if attachments.is_empty() {
            self.record(Call::Prompt(text.to_string()))
        } else {
            self.record(Call::PromptWith(text.to_string(), attachments))
        }
    }

    fn upload(&self, kind: UploadKind, name: &str, bytes: Arc<[u8]>) -> Result<RequestId, NotSent> {
        self.record(Call::Upload(kind, name.to_string(), bytes.to_vec()))
    }

    fn stop_upload(&self, request: RequestId) {
        self.calls.borrow_mut().push(Call::StopUpload(request));
    }

    fn read_attachment(&self, id: u64, until: u64) -> Result<RequestId, NotSent> {
        self.record(Call::ReadAttachment(id, until))
    }

    fn read_sent(
        &self,
        id: u64,
        offset: u64,
        _purpose: crate::server::agent::ReadPurpose,
        within: Option<brindle_remote_protocol::client::PictureEdge>,
    ) -> Result<RequestId, NotSent> {
        self.record(match within {
            Some(edge) => Call::ReadSmall(id, offset, edge.px()),
            None => Call::ReadSent(id, offset),
        })
    }

    /// As every core on Linux does.
    fn offers_small_pictures(&self) -> bool {
        true
    }

    fn read_taken(&self, request: RequestId, upto: u64) {
        self.calls.borrow_mut().push(Call::ReadTaken(request, upto));
    }

    fn drop_read(&self, request: RequestId) {
        self.calls.borrow_mut().push(Call::DropRead(request));
    }

    fn find_files(&self, query: &str) -> Result<RequestId, NotSent> {
        self.record(Call::FindFiles(query.to_string()))
    }

    fn resend(&self) -> Result<RequestId, NotSent> {
        self.record(Call::Resend)
    }

    fn unqueue(&self) -> Result<RequestId, NotSent> {
        self.record(Call::Unqueue)
    }

    fn send_now(&self) -> Result<RequestId, NotSent> {
        self.record(Call::SendNow)
    }

    fn offers_send_now(&self) -> bool {
        self.send_nows.get()
    }

    fn change_remote_control(&self, on: bool) -> Result<RequestId, NotSent> {
        self.record(Call::RemoteControl(on))
    }

    /// As a core of this build does: whether the button shows then follows
    /// what the agent offers.
    fn takes_remote_control(&self) -> bool {
        true
    }

    fn give_rules(&self, profile: &str, rules: &brindle_remote_protocol::client::RulesForm) -> Result<Option<RequestId>, NotSent> {
        match self.rules.takes.get() {
            Some(true) => {}
            Some(false) => return Err(NotSent::NotOffered),
            None => return Err(NotSent::LinkDown),
        }
        if self.rules.given.borrow().as_ref() == Some(rules) {
            return Ok(None);
        }
        *self.rules.given.borrow_mut() = Some(rules.clone());
        self.record(Call::Rules(profile.to_string(), Box::new(rules.clone()))).map(Some)
    }

    fn pause_rules(&self, paused: bool) -> Result<RequestId, NotSent> {
        self.record(Call::PauseRules(paused))
    }

    fn try_rule(&self, thread: Option<u32>, entry: u64, when: Option<&str>) -> Result<RequestId, NotSent> {
        self.record(Call::TryRule(thread, entry, when.map(str::to_owned)))
    }

    fn takes_rules(&self) -> Option<bool> {
        self.rules.takes.get()
    }

    fn answer(&self, entry: u64, option: Option<String>) -> Result<RequestId, NotSent> {
        self.record(Call::Answer(entry, option))
    }

    fn reply(&self, entry: u64, reply: Reply) -> Result<RequestId, NotSent> {
        self.record(Call::Reply(entry, reply))
    }

    fn cancel(&self) -> Result<(), NotSent> {
        self.record(Call::Cancel).map(|_| ())
    }

    fn close(&self) {
        self.calls.borrow_mut().push(Call::Close);
    }

    fn detach_with(&self, layout: Option<serde_json::Value>) {
        self.calls.borrow_mut().push(Call::Detach(layout));
    }

    fn set_layout(&self, layout: Option<serde_json::Value>) {
        self.calls.borrow_mut().push(Call::Layout(layout));
    }

    fn id_and_key(&self) -> Option<(SessionId, Option<SessionKey>)> {
        Some((self.session, None))
    }

    fn restart(&self, request: AgentRestartRequest) -> Result<RequestId, NotSent> {
        self.record(Call::Restart(request))
    }

    fn login(&self, method: &str) -> Result<RequestId, NotSent> {
        self.record(Call::Login(method.to_string()))
    }

    fn fetch(&self, before: u64, max_bytes: u32) -> Result<RequestId, NotSent> {
        self.record(Call::Fetch(before, max_bytes))
    }

    fn list(&self, cursor: Option<String>, archived: bool) -> Result<RequestId, NotSent> {
        self.record(if archived { Call::ListArchived(cursor) } else { Call::List(cursor) })
    }

    fn choose(
        &self,
        conversation: Option<String>,
        _suggestions: crate::config::Suggestions,
        kept: Vec<brindle_remote_protocol::client::KeptOption>,
    ) -> Result<RequestId, NotSent> {
        self.record(Call::Choose(conversation, kept))
    }

    fn set_option(&self, option: &str, value: OptionValue) -> Result<RequestId, NotSent> {
        self.record(Call::SetOption(option.to_string(), value))
    }

    fn set_title(&self, title: &str) -> Result<RequestId, NotSent> {
        self.record(Call::SetTitle(title.to_string()))
    }

    fn dismiss_plan(&self, plan: Option<&str>) -> Result<RequestId, NotSent> {
        self.record(Call::DismissPlan(plan.map(str::to_string)))
    }

    fn retry(&self, entry: u64) -> Result<RequestId, NotSent> {
        self.record(Call::Retry(entry))
    }

    fn clear(&self, restart: Option<AgentRestartRequest>) -> Result<RequestId, NotSent> {
        self.record(Call::Clear(restart))
    }

    fn offers_clear(&self) -> bool {
        self.clears.get()
    }

    fn rewind(&self, entry: u64) -> Result<RequestId, NotSent> {
        self.record(Call::Rewind(entry))
    }

    fn fork(&self, entry: Option<u64>) -> Result<RequestId, NotSent> {
        self.record(Call::Fork(entry))
    }

    fn archive(&self, conversation: &str, archived: bool) -> Result<RequestId, NotSent> {
        self.record(Call::Archive(conversation.to_string(), archived))
    }

    fn rename(&self, conversation: &str, title: &str) -> Result<RequestId, NotSent> {
        self.record(Call::Rename(conversation.to_string(), title.to_string()))
    }

    fn offers_manage(&self) -> bool {
        self.manages.get()
    }

    fn home(&self) -> Option<HostHome> {
        self.home.borrow().clone()
    }

    fn watch(&self, thread: Option<u32>) -> Result<RequestId, NotSent> {
        self.record(Call::Watch(thread))
    }

    fn stop_task(&self, task: &str) -> Result<RequestId, NotSent> {
        self.record(Call::StopTask(task.to_string()))
    }

    fn goal(&self, action: GoalAction) -> Result<RequestId, NotSent> {
        self.record(Call::Goal(action))
    }

    fn answer_in(&self, thread: u32, entry: u64, option: Option<String>) -> Result<RequestId, NotSent> {
        self.record(Call::AnswerIn(thread, entry, option))
    }

    fn fetch_in(&self, thread: u32, before: u64, max_bytes: u32) -> Result<RequestId, NotSent> {
        self.record(Call::FetchIn(thread, before, max_bytes))
    }

    fn ask_quota(&self, reader: Option<brindle_remote_protocol::client::QuotaReader>) -> Result<RequestId, NotSent> {
        self.record(Call::AskQuota(reader.map(|reader| reader.profile)))
    }

    fn ask_git(&self, dir: String, command: Vec<String>) -> Result<RequestId, NotSent> {
        self.record(Call::AskGit(dir, command))
    }
}

/// What a fake core offers: `clear`, `send_now`, `manage`, its home, and
/// `rules`.
type Offers = (Rc<Cell<bool>>, Rc<Cell<bool>>, Rc<Cell<bool>>, SaidHome, FakeRules);

/// A [`Connect`] that records each start and gives fake requests for a
/// new session ([`FakeRequests`], session 8, sharing the zone's calls and
/// its `refuse`). The fake session runs at once: its sink is told so
/// before it is kept.
fn fake_connect(
    calls: Calls,
    refuse: Rc<Cell<Option<NotSent>>>,
    (clears, send_nows, manages, home, rules): Offers,
    starts: Starts,
    sinks: Sinks,
) -> Connect {
    Box::new(move |_host, start, mut sink| {
        // A spawn's request is built when the test takes the start: a
        // local start's request waits for the base environment on its
        // session's thread, which the UI thread delivers, so it can't be
        // built here.
        let start = match start {
            AgentStart::Spawn(request) => Pending::Spawn(request),
            AgentStart::Attach { session, .. } => Pending::Attach(session),
        };
        starts.borrow_mut().push(start);
        sink.running();
        sinks.borrow_mut().push(sink);
        let requests = FakeRequests {
            calls: calls.clone(),
            next: Rc::new(Cell::new(101)),
            refuse: refuse.clone(),
            session: 8,
            clears: clears.clone(),
            send_nows: send_nows.clone(),
            manages: manages.clone(),
            home: home.clone(),
            rules: rules.clone(),
        };
        Ok(Box::new(requests) as Box<dyn Requests>)
    })
}

/// What the fake connect was asked to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Spawn(Box<AgentSpawnRequest>),
    Attach(SessionId),
}

/// A start the fake connect was asked for, its request not built yet.
pub enum Pending {
    Spawn(Box<dyn FnOnce() -> Option<AgentSpawnRequest> + Send>),
    Attach(SessionId),
}

pub type Starts = Rc<RefCell<Vec<Pending>>>;
pub type Sinks = Rc<RefCell<Vec<Sink>>>;

/// An agent zone's entity over a real sink, with fake requests.
pub struct Zone {
    pub sink: Sink,
    pub agent: Entity<Agent>,
    pub calls: Calls,
    /// What the fake requests answer instead of an id, while set.
    pub refuse: Rc<Cell<Option<NotSent>>>,
    /// Whether the fake core takes `AGENT_CLEAR` (off until a test says).
    pub clears: Rc<Cell<bool>>,
    /// Whether the fake core takes `AGENT_SEND_NOW` (off until a test says).
    pub send_nows: Rc<Cell<bool>>,
    /// Whether the fake core takes the four management requests (off
    /// until a test says).
    pub manages: Rc<Cell<bool>>,
    /// The home directory the fake core said, which the zone reads as it
    /// takes its next event.
    pub home: SaidHome,
    /// Whether the fake core takes permission rules.
    pub rules: FakeRules,
    pub shared: Arc<Mutex<AgentShared>>,
    /// What the zone's connect started (a continue in a new session), and
    /// the new sessions' sinks.
    pub starts: Starts,
    pub sinks: Sinks,
    /// The next id the fake requests answer with.
    next: Rc<Cell<RequestId>>,
}

impl Zone {
    /// A zone whose session runs: its sink was told, as the session's
    /// thread tells it once the session is set up.
    pub fn new(first: Option<&str>, cx: &mut TestAppContext) -> Self {
        let mut zone = Self::starting(first, cx);
        zone.sink.running();
        zone
    }

    /// A zone whose session's thread hasn't handed it the running session
    /// yet: nothing told its sink `running`.
    pub fn starting(first: Option<&str>, cx: &mut TestAppContext) -> Self {
        Self::build(first, true, cx)
    }

    /// A zone as a spawn makes it (`agents-fast-start`): its session not
    /// handed over yet, its start begun with `options` the profile asked
    /// for.
    pub fn spawned(options: &[brindle_remote_protocol::client::StartingOption], cx: &mut TestAppContext) -> Self {
        let mut model = ChatModel::new("Fake", None);
        model.begin_start(std::time::Instant::now(), None, options);
        model.retail();
        cx.update(|cx| {
            Self::assembled(cx, move |feed, requests, connect, cx| {
                Agent::from_parts(model, feed, Some(Box::new(requests) as Box<dyn Requests>), "fake-acp".into(), Host::Local, None, connect, cx)
            })
        })
    }

    /// A new zone of `profile` on this machine started as `Agent::spawn`
    /// starts one, its session made by the fake connect: [`Zone::starts`]
    /// holds the spawn it asked for, whose request is built on the
    /// session's thread once the base environment (and the secrets) it
    /// waits for have come. The zone's own `sink` isn't the spawned
    /// session's: the new session's is in [`Zone::sinks`].
    pub fn spawning(profile: &Profile, cx: &mut TestAppContext) -> Self {
        let profile = profile.clone();
        cx.update(|cx| {
            Self::assembled(cx, move |_feed, _requests, connect, cx| {
                let model = ChatModel::new(profile.name.clone(), None);
                let starting = crate::agent::Starting { remembered: &[], launch: &[] };
                Agent::spawned_through(
                    connect,
                    model,
                    &profile,
                    &Host::Local,
                    None,
                    crate::agent::spawn::OpenedBy::Window,
                    starting,
                    |request| request,
                    cx,
                )
            })
        })
    }

    /// A new zone of `profile` on this machine started as
    /// `Agent::spawn_choosing` starts a chooser in `cwd`: [`Zone::starts`]
    /// holds the spawn it asked for (see [`Zone::spawning`]).
    pub fn spawning_choosing(profile: &Profile, cwd: crate::agent::spawn::ChoosingDir, cx: &mut TestAppContext) -> Self {
        let profile = profile.clone();
        cx.update(|cx| {
            Self::assembled(cx, move |_feed, _requests, connect, cx| {
                Agent::spawn_choosing_through(
                    connect,
                    &profile,
                    &Host::Local,
                    cwd,
                    crate::agent::spawn::OpenedBy::Window,
                    None,
                    None,
                    &[],
                    cx,
                )
            })
        })
    }

    /// A new zone of `profile` on this machine started as `Agent::spawn_in`
    /// starts one in the directory `dir` a person chose.
    pub fn spawning_in(profile: &Profile, dir: PathBuf, cx: &mut TestAppContext) -> Self {
        let profile = profile.clone();
        cx.update(|cx| {
            Self::assembled(cx, move |_feed, _requests, connect, cx| {
                Agent::spawn_in_through(connect, &profile, &Host::Local, dir, &[], cx)
            })
        })
    }

    /// A zone whose start failed: it has no requests to send through, as
    /// when the server is too old.
    pub fn no_server(cx: &mut TestAppContext) -> Self {
        Self::build(None, false, cx)
    }

    /// A running zone of the profile `profile` with the launch's first
    /// prompt `first`, made in the app: what a `Workspace` test's starts
    /// give a start (`zone_view::TestStarts`).
    pub fn started(profile: &str, first: Option<FirstPrompt>, cx: &mut App) -> Self {
        let mut zone = Self::made(profile, first, true, cx);
        zone.sink.running();
        zone
    }

    /// As [`Zone::started`], made as a spawn makes its zone
    /// (`Agent::linked`) of `profile` on this machine, in `directory`: the
    /// zone's command, the one a terminal login runs again, is the
    /// profile's.
    pub fn linked(profile: &Profile, first: Option<FirstPrompt>, directory: Option<PathBuf>, cx: &mut App) -> Self {
        Self::linked_on(&Host::Local, profile, first, directory, cx)
    }

    /// As [`Zone::linked`], on `host`.
    pub fn linked_on(host: &Host, profile: &Profile, first: Option<FirstPrompt>, directory: Option<PathBuf>, cx: &mut App) -> Self {
        let (host, profile) = (host.clone(), profile.clone());
        let mut zone = Self::assembled(cx, move |feed, requests, connect, cx| {
            let model = ChatModel::new(profile.name.clone(), first);
            let requests = Ok(Box::new(requests) as Box<dyn Requests>);
            Agent::linked(model, feed, requests, &profile, &host, directory, connect, cx)
        });
        zone.sink.running();
        zone
    }

    /// As [`Zone::linked`], its start begun with the starting values
    /// `options`, as `Agent::spawn` begins a zone's with what it sends
    /// (OpenSpec change `agents-option-flags`): they show pending until the
    /// agent reports its options.
    pub fn launched(
        profile: &Profile,
        first: Option<FirstPrompt>,
        options: &[brindle_remote_protocol::client::StartingOption],
        directory: Option<PathBuf>,
        cx: &mut App,
    ) -> Self {
        let (profile, options) = (profile.clone(), options.to_vec());
        let mut zone = Self::assembled(cx, move |feed, requests, connect, cx| {
            let mut model = ChatModel::new(profile.name.clone(), first);
            model.begin_start(std::time::Instant::now(), None, &options);
            model.retail();
            linked(model, feed, Box::new(requests), &profile, directory, connect, cx)
        });
        zone.sink.running();
        zone
    }

    fn build(first: Option<&str>, server: bool, cx: &mut TestAppContext) -> Self {
        let first = first.map(|text| FirstPrompt::new(text.to_string()).unwrap());
        cx.update(|cx| Self::made("Fake", first, server, cx))
    }

    fn made(profile: &str, first: Option<FirstPrompt>, server: bool, cx: &mut App) -> Self {
        let model = ChatModel::new(profile, first);
        Self::assembled(cx, move |feed, requests, connect, cx| {
            let requests = server.then(|| Box::new(requests) as Box<dyn Requests>);
            Agent::from_parts(model, feed, requests, "fake-acp".into(), Host::Local, None, connect, cx)
        })
    }

    /// A running zone of the config's profile `name` on this machine, made
    /// as a spawn or an attach makes one (`Agent::linked`), so the zone's
    /// command, the one a terminal login runs again, is the profile's.
    pub fn of_profile(name: &str, cx: &mut TestAppContext) -> Self {
        let mut zone = cx.update(|cx| {
            let profile = Settings::get(cx).config.profile(name).unwrap_or_else(|| panic!("no profile {name:?}")).clone();
            Self::assembled(cx, move |feed, requests, connect, cx| {
                let model = ChatModel::new(profile.name.clone(), None);
                let requests = Ok(Box::new(requests) as Box<dyn Requests>);
                Agent::linked(model, feed, requests, &profile, &Host::Local, None, connect, cx)
            })
        });
        zone.sink.running();
        zone
    }

    /// The zone's sink, fake requests and fake connect, its agent made of
    /// them by `agent`.
    fn assembled(
        cx: &mut App,
        agent: impl FnOnce(crate::agent::sink::Feed, FakeRequests, Connect, &mut gpui::Context<Agent>) -> Agent,
    ) -> Self {
        let (sink, feed) = Sink::with_fault(None);
        let shared = feed.shared.clone();
        let calls = Calls::default();
        let refuse = Rc::new(Cell::new(None));
        let (clears, send_nows, manages, home) =
            (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)), Rc::new(Cell::new(false)), SaidHome::default());
        let next = Rc::new(Cell::new(1));
        let rules = FakeRules::default();
        let requests = FakeRequests {
            rules: rules.clone(),
            calls: calls.clone(),
            next: next.clone(),
            refuse: refuse.clone(),
            session: 7,
            clears: clears.clone(),
            send_nows: send_nows.clone(),
            manages: manages.clone(),
            home: home.clone(),
        };
        let (starts, sinks) = (Starts::default(), Sinks::default());
        let offers = (clears.clone(), send_nows.clone(), manages.clone(), home.clone(), rules.clone());
        let connect = fake_connect(calls.clone(), refuse.clone(), offers, starts.clone(), sinks.clone());
        let agent = cx.new(|cx| agent(feed, requests, connect, cx));
        Self { sink, agent, calls, refuse, clears, send_nows, manages, home, rules, shared, starts, sinks, next }
    }

    /// The id the zone's fake requests answered their last request with.
    pub fn last_request(&self) -> RequestId {
        self.next.get() - 1
    }

    /// Folds `events` on this thread, as the reader thread does.
    pub fn feed(&mut self, events: &[Event]) {
        let values = events.iter().map(Event::to_value).collect();
        self.sink.transcript(values).unwrap();
    }

    /// Folds `events` into the newest session the zone's connect started.
    pub fn feed_new(&mut self, events: &[Event]) {
        let values = events.iter().map(Event::to_value).collect();
        self.sinks.borrow_mut().last_mut().expect("a new session").transcript(values).unwrap();
    }

    /// What the zone's connect was asked to start since the last take, each
    /// spawn's request built now: the base environment it waits for has
    /// come by then, as far as the test settled the app first.
    pub fn take_starts(&self) -> Vec<Start> {
        std::mem::take(&mut *self.starts.borrow_mut())
            .into_iter()
            .map(|pending| match pending {
                Pending::Spawn(request) => Start::Spawn(Box::new(request().expect("a start that wasn't dropped"))),
                Pending::Attach(session) => Start::Attach(session),
            })
            .collect()
    }

    /// What the zone sent since the last take, its git asks left for
    /// [`Zone::take_git_asks`]: they go on opening, focus and directory
    /// changes whatever a test is about (`agents-git-status`).
    pub fn take_calls(&self) -> Vec<Call> {
        let mut calls = self.calls.borrow_mut();
        let (git, rest) = calls.drain(..).partition(|call| matches!(call, Call::AskGit(..)));
        *calls = git;
        rest
    }

    /// The directories the zone asked the git state of since the last take.
    pub fn take_git_asks(&self) -> Vec<String> {
        self.take_git_calls().into_iter().map(|(dir, _)| dir).collect()
    }

    /// The zone's git asks since the last take: each directory, and the
    /// command its reads run.
    pub fn take_git_calls(&self) -> Vec<(String, Vec<String>)> {
        let mut calls = self.calls.borrow_mut();
        let (git, rest): (Vec<Call>, Vec<Call>) = calls.drain(..).partition(|call| matches!(call, Call::AskGit(..)));
        *calls = rest;
        git.into_iter()
            .filter_map(|call| {
                let Call::AskGit(dir, command) = call else { return None };
                Some((dir, command))
            })
            .collect()
    }
}

/// Lets the agent's loop take everything queued, past its pacing.
pub fn settle(cx: &TestAppContext) {
    let executor = cx.executor();
    executor.run_until_parked();
    executor.advance_clock(Duration::from_millis(20));
    executor.run_until_parked();
}

pub fn ready() -> Event {
    Event::Agent { state: AgentState::Ready { name: Some("Fake Agent".into()), version: None, steering: false } }
}

pub fn added(id: u64, entry: Entry) -> Event {
    Event::Added { id: EntryId(id), entry }
}

pub fn user(text: &str) -> Entry {
    Entry::user(text)
}

pub fn agent(text: &str) -> Entry {
    Entry::agent(text)
}
