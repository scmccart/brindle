//! A `Workspace` in a test window holding agent zones (OpenSpec change
//! `e2e-move-down`, task 4.2, design D4). The window's `Starts` is a test's
//! (`zone_view::TestStarts`): it records what each start asked for and
//! makes the zone, over fake requests ([`FakeAgents`]) or over a real core
//! ([`RealAgents`]). An agent tab opens as a launch opens it
//! (`Workspace::launch`), so the profile, directory, and kind a start asks
//! for are what the window's own code decided.

mod rule_editor;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use brindle_remote_protocol::client::{DirCompletion, Dirs, FindDirs, SessionInfo};

use super::Window;
use crate::agent::model::ChatModel;
use crate::agent::sink::Sink;
use crate::agent::spawn::{self, AgentSpawnRequest, OpenedBy};
use crate::agent::test_support::{Call, FAKE_PROFILE, Zone, added, agent, linked, ready, settle, user};
use crate::agent::transcript::{
    AgentState, Continuation, Conversation, Entry, Event, PermissionKind, PermissionOption, PermissionOutcome, StopReason,
    ToolItem, ToolKind, ToolStatus, TurnState,
};
use crate::agent::model::LaunchChoice;
use crate::agent::{Connect, Requests};
use crate::config::{Config, ConfigReport};
use crate::settings::Settings;
use crate::start_dir::Requested;
use crate::server::client::fake_core::FakeRemote;
use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
use crate::server::client::{Connection, Session};
use crate::server::{AgentLink, AgentStart, Host, Unsupported};
use crate::test_support::wait::eventually;
use crate::FirstPrompt;
use crate::workspace::launch::LaunchWith;
use crate::terminal::Terminal;
use crate::workspace::{Launch, LaunchRequest, Workspace};
use crate::zone_view::{Asked, NewAgent, TestStarts};
use gpui::AppContext as _;

impl Window {
    /// The active tab's title as the dump's `--- tab N "TITLE" (active)`
    /// line quotes it.
    fn active_title(&mut self) -> Option<String> {
        let dump = self.dump();
        dump.lines().find_map(|line| {
            let rest = line.strip_prefix("--- tab ")?.strip_suffix(" (active)")?;
            Some(rest.split_once(' ')?.1.to_string())
        })
    }

    /// Opens a tab of the config's profile `name` as a launch of it does
    /// (`Workspace::launch`, `LaunchWith::Profile`). An agent profile with
    /// no `cwd` asks which directory first: this takes the home row, so a
    /// test that isn't about the directory palette starts as it always did.
    fn launch_profile(&mut self, name: &str) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index(name).unwrap_or_else(|| panic!("no profile {name:?}"));
            ws.launch(LaunchRequest::profile(profile), window, cx);
            ws.choose_home_directory(window, cx);
        });
        self.settle();
    }

    /// Chooses the open directory palette's home row, after a split asked
    /// (a test that isn't about the palette answers it so).
    fn choose_home_directory(&mut self) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            ws.choose_home_directory(window, cx);
        });
        self.settle();
    }

    /// Lets the agent zones take what reached their sinks, past their
    /// pacing, and the window what they told it.
    fn settle_agents(&mut self) {
        settle(self.cx);
    }

    /// Opens a tab of the agent profile `name` as `brindle agent NAME -p
    /// FIRST` does (`LaunchWith::Agent`), with no launch directory.
    fn launch_agent(&mut self, name: &str, first: &str) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index(name).unwrap_or_else(|| panic!("no profile {name:?}"));
            let first = Some(FirstPrompt::new(first.to_string()).expect("a first prompt"));
            let with = LaunchWith::Agent { launched_in: None, first, choose: None, options: Vec::new() };
            ws.launch(LaunchRequest { profile, with, cwd: None }, window, cx);
        });
        self.settle();
    }

    /// Opens a tab of the agent profile `name` as `brindle agent NAME -o
    /// VALUE…` does, each of `options` one `-o`'s text, with no launch
    /// directory.
    fn launch_agent_with(&mut self, name: &str, options: &[&str]) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index(name).unwrap_or_else(|| panic!("no profile {name:?}"));
            let options = options.iter().map(|text| crate::parse_launch_option(text).expect("a value")).collect();
            let with = LaunchWith::Agent { launched_in: None, first: None, choose: None, options };
            ws.launch(LaunchRequest { profile, with, cwd: None }, window, cx);
        });
        self.settle();
    }

    /// The active zone's `--- agent` line, after its name.
    fn agent_line(&mut self) -> String {
        self.line("agent").unwrap_or_default()
    }

    /// Whether the active zone's `--- agent` line has the field `field`
    /// (`NAME=VALUE`, a value with no space).
    fn agent_has(&mut self, field: &str) -> bool {
        self.agent_line().split(' ').any(|f| f == field)
    }

    /// The text after `--- PREFIX ` of each dump line that has it, in order.
    fn lines_of(&mut self, prefix: &str) -> Vec<String> {
        let prefix = format!("--- {prefix} ");
        self.dump().lines().filter_map(|line| line.strip_prefix(&prefix)).map(str::to_string).collect()
    }

    /// The open palette's row labels, without their keys (the conversations
    /// palette's own line before its list's skipped).
    fn palette_labels(&mut self) -> Vec<String> {
        let (_, rows) = self.block("palette list").expect("the palette is open");
        rows.iter().map(|row| super::label(row).to_string()).collect()
    }

    /// Makes the window the focused one, as the user's is, so its active
    /// tab is in front of the user (GPUI's test window starts inactive).
    pub(super) fn activate(&mut self) {
        self.cx.deactivate_window();
        self.cx.update(|window, _| window.activate_window());
        self.settle();
        assert!(self.cx.update(|window, _| window.is_window_active()), "the window isn't active");
    }

    /// The notify log's lines written since the last take.
    fn notices(&mut self) -> Vec<String> {
        self.notices.take()
    }

    /// Opens a tab of the agent profile `name` as `brindle agent NAME` with
    /// `-c` or `-r` (`choose`) does, with no launch directory.
    fn launch_choosing(&mut self, name: &str, choose: LaunchChoice) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index(name).unwrap_or_else(|| panic!("no profile {name:?}"));
            let with = LaunchWith::Agent { launched_in: None, first: None, choose: Some(choose), options: Vec::new() };
            ws.launch(LaunchRequest { profile, with, cwd: None }, window, cx);
        });
        self.settle();
    }

    /// Makes the app's config `toml`, as a reload of the config file does.
    fn set_config(&mut self, toml: &str) {
        let config = Config::parse(toml).expect("the test config").config;
        self.cx.update(|_, cx| {
            let path = Settings::get(cx).config_path().to_path_buf();
            cx.set_global(Settings::new(config, ConfigReport::default(), Vec::new(), path))
        });
        self.settle();
    }

    /// The conversations palette's own line (`--- palette conversations
    /// …`), after `conversations `.
    fn conversations_line(&mut self) -> Option<String> {
        self.lines_of("palette").into_iter().find_map(|line| line.strip_prefix("conversations ").map(str::to_string))
    }

    /// The open palette's list: its `--- palette list` line, after `list `,
    /// and its rows as the dump prints them (a row's detail after two
    /// spaces).
    fn palette_list(&mut self) -> Option<(String, Vec<String>)> {
        let dump = self.dump();
        let mut lines = dump.lines().skip_while(|line| !line.starts_with("--- palette list "));
        let header = lines.next()?.strip_prefix("--- palette list ")?.to_string();
        Some((header, lines.take_while(|line| !line.starts_with("--- ")).map(str::to_string).collect()))
    }

    /// The open palette's rows ([`Window::palette_list`]), none when no
    /// list shows.
    fn list_rows(&mut self) -> Vec<String> {
        self.palette_list().map(|(_, rows)| rows).unwrap_or_default()
    }
}

/// A window whose agent zones are each a [`Zone`] over fake requests
/// (`agent::test_support`), made as its starts ask: of the profile and with
/// the first prompt the start carried, its session running.
struct FakeAgents {
    w: Window,
    starts: Rc<TestStarts>,
    /// The zones the starts made, in start order.
    zones: Rc<RefCell<Vec<Zone>>>,
}

impl FakeAgents {
    /// The window under the config `toml`, with one message-terminal tab.
    fn new(toml: &str) -> Self {
        Self::making(toml, |asked, cx| Zone::started(&asked.profile().name, asked.first().cloned(), cx))
    }

    /// As [`FakeAgents::new`], each zone made as a spawn makes it
    /// (`Zone::linked`), in `directory`: its command, the one a terminal
    /// login runs, is its profile's.
    fn linked(toml: &str, directory: PathBuf) -> Self {
        Self::making(toml, move |asked, cx| Zone::linked(asked.profile(), asked.first().cloned(), Some(directory.clone()), cx))
    }

    /// The window under the config `toml`, with one message-terminal tab,
    /// each start's zone made by `make`.
    fn making(toml: &str, make: impl Fn(&NewAgent, &mut gpui::App) -> Zone + 'static) -> Self {
        let zones: Rc<RefCell<Vec<Zone>>> = Rc::default();
        let made = zones.clone();
        let starts = TestStarts::new(move |asked, cx| {
            let zone = make(asked, cx);
            let agent = zone.agent.clone();
            made.borrow_mut().push(zone);
            agent
        });
        let w = Window::with_starts(toml, starts.starts());
        Self { w, starts, zones }
    }

    /// As [`FakeAgents::new`], with a second tab, active, of the config's
    /// default profile, opened as a launch opens it, its terminal fed: a
    /// session's tab, with every subscription one has (a split's palette,
    /// a refused split's notice), which the message tab lacks.
    fn with_terminal_tab(toml: &str) -> Self {
        Self::with_terminal_tab_making(Self::new(toml))
    }

    /// As [`FakeAgents::with_terminal_tab`], for a window made by
    /// [`FakeAgents::making`].
    fn with_terminal_tab_making(mut this: Self) -> Self {
        this.w.ws.update_in(this.w.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).default_profile_index();
            ws.launch(LaunchRequest::profile(profile), window, cx);
        });
        this.w.settle();
        let asked = this.starts.take_terminals();
        assert_eq!(asked.len(), 1, "the tab's start: {asked:?}");
        this
    }

    /// Folds `events` into the zone of start `n` (from 0), as its session's
    /// reader does, and lets the zone and the window take them.
    fn feed(&mut self, n: usize, events: &[Event]) {
        self.zones.borrow_mut()[n].feed(events);
        self.w.settle_agents();
    }

    /// Folds `events` into the zone of start `n` as a replay of its
    /// conversation (an attach's), started and ended around them.
    fn replay(&mut self, n: usize, events: &[Event]) {
        {
            let mut zones = self.zones.borrow_mut();
            let zone = &mut zones[n];
            zone.sink.replay(true);
            zone.feed(events);
            zone.sink.replay(false);
        }
        self.w.settle_agents();
    }

    /// The session of start `n`'s zone answers the last request the zone
    /// sent (a prompt) as sent.
    fn sent(&mut self, n: usize) {
        {
            let mut zones = self.zones.borrow_mut();
            let zone = &mut zones[n];
            let request = zone.last_request();
            zone.sink.reply(request, Ok(()));
        }
        self.w.settle_agents();
    }

    /// What the zone of start `n` sent since the last take.
    fn calls(&self, n: usize) -> Vec<Call> {
        self.zones.borrow()[n].take_calls()
    }
}

/// A window whose agent zones each run `brindle-fake-acp-agent` on a real
/// core (`RealCore`, design D3), playing the test's script: each start
/// opens a session on one connection with Brindle's own client, its
/// transcript going to the zone's own sink and its requests through the
/// session (`AgentLink`), as `agent::view::tests::real_core` wires a zone.
struct RealAgents {
    w: Window,
    starts: Rc<TestStarts>,
    /// Its guard stops the core when the test ends; [`RealAgents::stop`]
    /// first.
    core: RealCore,
    connection: Arc<Connection>,
    /// The scripts' paths, in the order the test gave them.
    scripts: Vec<PathBuf>,
}

impl RealAgents {
    /// The window under the config `toml`, whose agents play `script`;
    /// `None` when the test skips for want of the built helpers.
    fn new(tag: &str, toml: &str, script: &[String]) -> Option<Self> {
        Self::scripted(tag, toml, |_| vec![script.to_vec()])
    }

    /// As [`RealAgents::new`], start `n` (from 0) playing the `n`th of the
    /// scripts `scripts` gives (the last once they run out), given the
    /// directory for the test's own files ([`RealCore::work`]: records,
    /// gates).
    fn scripted(tag: &str, toml: &str, scripts: impl FnOnce(&Path) -> Vec<Vec<String>>) -> Option<Self> {
        Self::configured(tag, scripts, |_, _| toml.to_string())
    }

    /// As [`RealAgents::scripted`], the window's config made by `toml`
    /// from the core and the scripts' paths: what a zone starts itself
    /// (a continue, New conversation, a listed conversation a stopped zone
    /// takes) runs the config's profile, which a test points at the fake
    /// agent and a script of its own ([`fake_on`]).
    ///
    /// A start is shaped as its kind shapes it in `Agent`'s own starts
    /// ([`shaped`]), its zone made as a spawn makes it (`Agent::linked`,
    /// so the command a terminal login runs is the profile's); a zone's own
    /// new session starts on the same connection ([`connect_on`]).
    fn configured(
        tag: &str,
        scripts: impl FnOnce(&Path) -> Vec<Vec<String>>,
        toml: impl FnOnce(&RealCore, &[PathBuf]) -> String,
    ) -> Option<Self> {
        Self::opened(tag, scripts, toml, false)
    }

    /// As [`RealAgents::configured`], the window opening a tab of the
    /// config's default profile as a plain launch opens it, and every
    /// terminal (that tab's, a split's) a real session on the same
    /// connection (`Terminal::spawn_with`), running what its start asks for.
    /// Linux reads a local session's directory from its process, which is
    /// what the tests on it look at.
    #[cfg(target_os = "linux")]
    fn in_shells(
        tag: &str,
        scripts: impl FnOnce(&Path) -> Vec<Vec<String>>,
        toml: impl FnOnce(&RealCore, &[PathBuf]) -> String,
    ) -> Option<Self> {
        Self::opened(tag, scripts, toml, true)
    }

    /// [`RealAgents::configured`], its terminals real sessions when
    /// `shells` ([`RealAgents::in_shells`]), else fed by the test, the
    /// window's first tab a message terminal.
    fn opened(
        tag: &str,
        scripts: impl FnOnce(&Path) -> Vec<Vec<String>>,
        toml: impl FnOnce(&RealCore, &[PathBuf]) -> String,
        shells: bool,
    ) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let paths: Vec<PathBuf> = scripts(core.work()).iter().map(|lines| core.agent_script(lines)).collect();
        assert!(!paths.is_empty(), "no script");
        let requests: Vec<AgentSpawnRequest> = paths.iter().map(|path| core.agent_request(path)).collect();
        let toml = toml(&core, &paths);
        let scripts = paths;
        let made = Cell::new(0);
        let connection = core.connect(&format!("ws-{}", std::process::id()), OFFER);
        let on = connection.clone();
        let agent = move |asked: &NewAgent, cx: &mut gpui::App| {
            let (sink, feed) = Sink::new();
            let request = requests[made.get().min(requests.len() - 1)].clone();
            made.set(made.get() + 1);
            let (model, request, directory) = shaped(asked, request);
            let first = on.clone();
            let session = Session::start_agent_with(move || Ok(first), request, Box::new(sink));
            let requests = Box::new(AgentLink::of(session)) as Box<dyn Requests>;
            let connect = connect_on(on.clone());
            cx.new(|cx| linked(model, feed, requests, asked.profile(), directory, connect, cx))
        };
        let (w, starts) = if shells {
            let on = connection.clone();
            let starts = TestStarts::both(agent, move |asked, config, cx| {
                let on = on.clone();
                let (profile, host, command, cwd) = (&asked.profile, &asked.host, asked.command.clone(), asked.cwd.clone());
                cx.new(|cx| Terminal::spawn_with(profile, host, command, cwd, config, move || Ok(on), cx))
            });
            let default = Config::parse(&toml).expect("the test config").config.default_profile_index();
            let w = Window::launched(&toml, Launch::Request(LaunchRequest::profile(default)), starts.starts());
            (w, starts)
        } else {
            let starts = TestStarts::new(agent);
            (Window::with_starts(&toml, starts.starts()), starts)
        };
        Some(Self { w, starts, core, connection, scripts })
    }

    /// Lets the zones take what the client delivered until `done` holds;
    /// fails, with the dump and the server's logs, when it doesn't within
    /// the limit.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Window) -> bool) {
        let w = &mut self.w;
        let held = eventually(HEARD_LIMIT, || {
            w.settle_agents();
            done(w)
        });
        if !held {
            let dump = self.w.dump();
            panic!("{what} never held; the dump:\n{dump}\n{}", self.core.logs());
        }
    }

    /// Waits until the active zone's `--- agent` line has `field` (`NAME=VALUE`).
    fn until_agent(&mut self, field: &str) {
        self.until(field, |w| w.agent_has(field));
    }

    /// Waits until the active zone's agent is ready and its session handed
    /// over, so the zone sends: the agent can be ready before the session's
    /// thread hands the session to the zone (decision 2 of
    /// `agents-client-state-fixes`), and until then the prompt is disabled.
    fn until_ready(&mut self) {
        self.until("state=ready with the session running", |w| {
            w.agent_has("state=ready") && w.line("prompt").is_some_and(|line| line.split(' ').any(|f| f == "status=ready"))
        });
    }

    /// The agent sessions the core lists, this client's and detached ones.
    fn agents_listed(&self) -> Vec<SessionInfo> {
        let listed = self.connection.list().unwrap_or_else(|error| panic!("listing the sessions: {error:#}"));
        listed.into_iter().filter(|info| info.agent.is_some()).collect()
    }

    /// Waits until the agent sessions the core lists satisfy `done`, letting
    /// the zones take what the client delivered meanwhile.
    fn until_listed(&mut self, what: &str, mut done: impl FnMut(&[SessionInfo]) -> bool) {
        let mut listed = Vec::new();
        let held = eventually(HEARD_LIMIT, || {
            self.w.settle_agents();
            listed = self.agents_listed();
            done(&listed)
        });
        if !held {
            panic!("{what} never held; the core lists {listed:?}\n{}", self.core.logs());
        }
    }

    /// Closes the window, which lets the zones and their sessions go, and
    /// stops the core: the test fails when a process of the server is left.
    fn stop(self) {
        let Self { w: Window { ws, cx, .. }, starts, mut core, connection, .. } = self;
        cx.update(|window, _| window.remove_window());
        drop(ws);
        cx.run_until_parked();
        drop((starts, connection));
        core.stop();
    }
}

/// A real start's zone, as `Agent::spawn`, `Agent::spawn_choosing` and
/// `Agent::spawn_continuing` make it for what `asked` asked: its model, the
/// script's `request` shaped as that start shapes its own, and the zone's
/// directory. The directory is `agent::spawn::directory`'s with no home
/// directory, so a start that names none (no `-d`, no profile `cwd`) runs
/// where the core does, as `RealCore::agent_request` has it.
fn shaped(asked: &NewAgent, request: AgentSpawnRequest) -> (ChatModel, AgentSpawnRequest, Option<PathBuf>) {
    let (profile, host) = (asked.profile(), Host::Local);
    let opened = match asked {
        NewAgent::Spawn { opened, .. } | NewAgent::Choosing { opened, .. } => opened.clone(),
        NewAgent::Continuing { .. } | NewAgent::Chosen { .. } => OpenedBy::Window,
    };
    let local = crate::terminal::process::LOCAL_PATH_STYLE;
    let directory = spawn::directory(profile, &host, asked.cwd().map(Path::to_path_buf), &opened, None, None, local);
    let cwd = directory.as_ref().map(|dir| dir.to_string_lossy().into_owned()).or(request.cwd);
    let request = AgentSpawnRequest { cwd, ..request };
    let name = profile.name.clone();
    match asked {
        NewAgent::Spawn { first, .. } => (ChatModel::new(name, first.clone()), request, directory),
        NewAgent::Choosing { first, launch, cwd, .. } => {
            let home = dirs::home_dir().filter(|_| host.is_local());
            let shown = crate::agent::conversations::shown_dir(directory.as_deref(), home.as_deref(), host.path_style(local));
            // As `Agent::spawn_choosing` makes it: a chosen directory is required.
            let chosen = match cwd {
                crate::agent::spawn::ChoosingDir::Chosen(dir) => Some(dir.to_string_lossy().into_owned()),
                crate::agent::spawn::ChoosingDir::Asked(_) => None,
            };
            (ChatModel::choosing(name, first.clone(), *launch, shown), request.choosing_in(chosen), directory)
        }
        NewAgent::Chosen { dir, .. } => {
            (ChatModel::new(name, None), request.required(dir.to_string_lossy().into_owned()), directory)
        }
        NewAgent::Continuing { conversation, kept, .. } => {
            let dir = request.cwd.clone().unwrap_or_default();
            (ChatModel::new(name, None), request.continuing_listed(conversation, &dir, kept.clone()), directory)
        }
    }
}

/// A zone's connect that starts each new session of its own (a continue
/// in a new session, New conversation, a listed conversation a stopped
/// zone takes) on `connection`, as Brindle's starts it on the process's
/// connection to the host.
fn connect_on(connection: Arc<Connection>) -> Connect {
    Box::new(move |_: Host, start: AgentStart, sink: Sink| -> Result<Box<dyn Requests>, Unsupported> {
        let AgentStart::Spawn(request) = start else { panic!("the zone attached a session") };
        let on = connection.clone();
        let session = Session::start_agent_from(move || Ok(on), request, Box::new(sink));
        Ok(Box::new(AgentLink::of(session)))
    })
}

/// The config's profiles with the agent profile `Fake` running the fake
/// agent of `core` on `script`, in `cwd` when given: what a zone's own
/// start runs.
fn fake_on(core: &RealCore, script: &Path, cwd: Option<&Path>) -> String {
    let cwd = cwd.map(|dir| format!("cwd = '{}'\n", dir.display())).unwrap_or_default();
    format!(
        "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\n{cwd}",
        core.fake_agent().display(),
        script.display()
    )
}

/// The agent gives the conversation the title `title`.
fn titled(title: &str) -> Event {
    conversation(Some(title), Continuation::Neither)
}

/// The agent's conversation, titled `title` (`None`: untitled, or its
/// title cleared), which a continue can take up as `continuation` says.
fn conversation(title: Option<&str>, continuation: Continuation) -> Event {
    let conversation = Conversation {
        id: "sess-1".into(),
        cwd: "/home/u/src".into(),
        continuation,
        title: title.map(str::to_string),
        usage: None,
        retitle: false,
        fork: false,
        details: Default::default(),
    };
    Event::Conversation { conversation }
}

/// The one start an agent tab of the profile `Fake` asked for: a new
/// conversation opened from the window, at home, with no first prompt.
/// Home is no directory when nothing asked, and named when the directory
/// palette's home row was chosen (`profiles-ask-directory` decision 4).
fn assert_one_fake_spawn(asked: &[NewAgent]) {
    let [start] = asked else { panic!("not one start: {asked:?}") };
    assert!(matches!(start, NewAgent::Spawn { opened: OpenedBy::Window, first: None, .. }), "{start:?}");
    assert_eq!(start.profile().name, "Fake", "{start:?}");
    let home = dirs::home_dir();
    assert!(start.cwd().is_none() || start.cwd() == home.as_deref(), "{start:?}");
}

/// The fixture's own test, over fake requests: an agent tab opened as a
/// launch opens it is the zone the starts made, titled by the profile's
/// name until the agent titles its conversation, then by that title.
#[test]
fn an_agent_tab_over_fake_requests_takes_its_conversation_s_title() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    assert_one_fake_spawn(&f.starts.take_agents());
    assert_eq!(f.w.tabs(), (2, Some(1)), "the agent tab is the active second tab");
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fake\""), "the dump:\n{}", f.w.dump());

    f.feed(0, &[ready(), titled("Hello.txt file creation")]);
    assert_eq!(f.w.active_title().as_deref(), Some("\"Hello.txt file creation\""), "the dump:\n{}", f.w.dump());
}

/// `agents-option-flags` 3.1: a launch's `-o` values are its first
/// conversation's alone. Its start sends them and the zone shows them
/// pending; once the agent exits, New conversation in that zone sends the
/// profile's values alone (here none).
#[test]
fn a_launchs_starting_values_are_its_first_conversations_alone() {
    use brindle_remote_protocol::client::{StartingOption, StartingValue};
    let dir = PathBuf::from("/home/u/src");
    let mut f = FakeAgents::making(FAKE_PROFILE, move |asked, cx| {
        Zone::launched(asked.profile(), asked.first().cloned(), &asked.starting_options(), Some(dir.clone()), cx)
    });
    f.w.launch_agent_with("Fake", &["mode=plan"]);
    let asked = f.starts.take_agents();
    let [start @ NewAgent::Spawn { .. }] = asked.as_slice() else { panic!("one new conversation: {asked:?}") };
    let plan = StartingOption { option: "mode".into(), value: StartingValue::Text { text: "plan".into() } };
    assert_eq!(start.starting_options(), [plan], "the launch's value, over a profile with none");
    let dump = f.w.dump();
    assert!(dump.contains("--- pending-option key=\"mode\" value=\"plan\"\n"), "shown pending:\n{dump}");

    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    f.feed(0, &[ready(), exited]);
    let agent = f.zones.borrow()[0].agent.clone();
    agent.update(f.w.cx, |agent, cx| agent.new_conversation(cx));
    f.w.settle_agents();
    let starts = f.zones.borrow()[0].take_starts();
    let [crate::agent::test_support::Start::Spawn(request)] = starts.as_slice() else { panic!("one new session: {starts:?}") };
    assert_eq!((request.conversation.as_ref(), request.options.as_slice()), (None, &[][..]), "no starting value for mode");
    assert!(f.starts.take_agents().is_empty(), "the zone started it, not the window");
}

/// The fixture's own test, over a real core: the agent, which titles its
/// conversation once it is ready, retitles the tab through Brindle's client
/// and the zone's own sink.
#[test]
fn an_agent_tab_over_a_real_core_takes_its_conversation_s_title() {
    let title = r#"{"sessionUpdate":"session_info_update","title":"Hello.txt file creation"}"#;
    let script = [
        "expect initialize".to_string(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        format!(r#"send {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{title}}}}}"#),
        // Holds the agent until the test stops the core.
        "expect session/prompt".into(),
    ];
    let Some(mut real) = RealAgents::new("ws-title", FAKE_PROFILE, &script) else { return };
    real.w.launch_profile("Fake");
    assert_one_fake_spawn(&real.starts.take_agents());
    assert_eq!(real.w.tabs(), (2, Some(1)), "the agent tab is the active second tab");

    real.until("the tab's title", |w| w.active_title().as_deref() == Some("\"Hello.txt file creation\""));
    real.stop();
}

// ---- the agent zone in its window (e2e `C/agent.rs`, task 4.3) ----

/// The turn of a prompt: working.
fn working() -> Event {
    Event::Turn { state: TurnState::Working }
}

/// The turn ended normally.
fn ended() -> Event {
    Event::Turn { state: TurnState::Ended { stop: StopReason::EndTurn } }
}

/// What the dump's `--- agent` line says of a turn that ended normally.
const ENDED: &str = "turn=ended:end_turn";

/// The agent's commands an agent zone's palette lists and a terminal's
/// doesn't.
const AGENT_COMMANDS: [&str; 5] =
    ["Stop Agent Turn", "Copy Last Agent Message", "Copy Last Code Block", "Toggle Agent Steps", "Scroll Agent to Bottom"];

/// `agent-palette-commands`: the command palette in a ready agent zone
/// lists the agent's commands, Split Agent Right, Split Terminal Right and
/// Close Tab, Copy (which copies the conversation's selection, OpenSpec
/// change `agents-chat-selection`), and none other that acts on a
/// terminal; in the terminal tab beside it the palette lists Clear
/// Scrollback and none of the agent's.
#[test]
fn an_agent_zones_palette_lists_its_commands_and_a_terminals_none_of_them() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready()]);
    assert!(f.w.agent_has("state=ready"), "the dump:\n{}", f.w.dump());
    f.w.action("open_command_palette");
    let labels = f.w.palette_labels();
    let listed = |label: &str| labels.iter().any(|l| l == label);
    for label in AGENT_COMMANDS.iter().chain(&["Split Agent Right", "Split Terminal Right", "Close Tab", "Copy"]) {
        assert!(listed(label), "{label} isn't listed in the agent zone: {labels:?}");
    }
    for label in ["Clear Scrollback", "Find", "Scroll to Bottom"] {
        assert!(!listed(label), "{label} is listed in the agent zone: {labels:?}");
    }

    f.w.keys("escape");
    f.w.action("activate_tab_1");
    assert_eq!((f.w.tabs(), f.w.focus().as_str()), ((2, Some(0)), "terminal"), "the terminal tab in front");
    f.w.action("open_command_palette");
    let labels = f.w.palette_labels();
    assert!(labels.iter().any(|l| l == "Clear Scrollback"), "a terminal's palette: {labels:?}");
    for label in AGENT_COMMANDS {
        assert!(!labels.iter().any(|l| l == label), "{label} is listed for a terminal: {labels:?}");
    }
}

/// Two Antigravity agent profiles (their program `agy`) and Fake.
const ANTIGRAVITY: &str = "[[profiles]]\nname = \"Shell\"\n\n\
    [[profiles]]\nname = \"Antigravity\"\ntype = \"agent\"\ncommand = \"agy\"\nargs = [\"acp\"]\n\n\
    [[profiles]]\nname = \"Antigravity 2\"\ntype = \"agent\"\ncommand = \"/opt/bin/agy\"\nargs = [\"acp\"]\n";

/// OpenSpec change `agents-usage-antigravity`, decision 4, "shown" being
/// its tab selected in an active window, focused or not: two Antigravity
/// tabs, the second split, in a window not yet active ask nothing; the
/// window activated, both zones of the selected tab ask, the one without
/// the focus too, each naming its profile's reader; the other tab
/// selected, its zone asks; a turn of a zone now hidden ends and it asks
/// nothing.
#[test]
fn an_antigravity_zone_asks_while_its_tab_is_shown() {
    let mut f = FakeAgents::linked(ANTIGRAVITY, dirs::home_dir().expect("a home directory"));
    f.w.launch_profile("Antigravity");
    f.w.launch_profile("Antigravity 2");
    f.w.action("split_agent_right");
    f.w.choose_home_directory();
    assert_eq!(f.starts.take_agents().len(), 3, "three zones started");
    for n in 0..3 {
        f.feed(n, &[ready()]);
    }
    assert_eq!(f.w.tabs(), (3, Some(2)), "the second Antigravity tab in front");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "the split's zone holds the focus");
    assert_eq!((f.calls(0), f.calls(1), f.calls(2)), (vec![], vec![], vec![]), "an inactive window's zones ask nothing");

    f.w.activate();
    let second = Call::AskQuota(Some("Antigravity 2".into()));
    assert_eq!((f.calls(1), f.calls(2)), (vec![second.clone()], vec![second]), "the selected tab's zones ask");
    assert_eq!(f.calls(0), [], "a tab not selected asks nothing");

    f.w.action("activate_tab_2");
    assert_eq!(f.calls(0), [Call::AskQuota(Some("Antigravity".into()))], "selected, the first asks");
    f.feed(1, &[working(), ended()]);
    assert_eq!(f.calls(1), [], "a hidden zone's turn end asks nothing");

    // A zone a split brings into the shown tab is shown.
    f.w.action("split_agent_right");
    f.w.choose_home_directory();
    assert_eq!(f.starts.take_agents().len(), 1, "the split's zone started");
    f.feed(3, &[ready()]);
    assert_eq!(f.calls(3), [Call::AskQuota(Some("Antigravity".into()))], "the split's zone asks");
}

/// A tool call `call_1` reading `main.rs`, as entry 2, with `status`.
fn reading(status: ToolStatus) -> Event {
    added(2, Entry::tool("call_1".into(), "Read main.rs".into(), ToolKind::Read, status))
}

/// `agent-working`: while a tool call runs the zone's last line is the
/// working row `Read main.rs`, the tab's face spins and the motion clock
/// runs; split, the new zone is active and the working zone's header spins
/// too; once the call completes and the turn ends there is no working
/// row, no spinner, and the clock is stopped. (The `tool_call_update` that
/// completes the call, through the client from a real core, is
/// `agent::view::tests::real_core::a_completed_calls_row_closes_and_the_toggle_opens_it`.)
#[test]
fn a_working_agent_spins_its_tab_and_header_until_its_turn_ends() {
    let row = "working \"Working…\"";
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready(), added(1, user("hi")), working(), reading(ToolStatus::InProgress)]);
    let dump = f.w.dump();
    let lines: Vec<&str> = dump.lines().collect();
    let at = lines.iter().position(|line| line.strip_prefix("--- ") == Some(row)).unwrap_or_else(|| panic!("no working row:\n{dump}"));
    assert!(
        lines[at - 1].starts_with("--- entry 2 ") && !lines[at..].iter().any(|line| line.starts_with("--- entry ")),
        "the working row isn't the conversation's last line:\n{dump}"
    );
    assert_eq!(f.w.lines_of("spinner"), ["tab=2"], "the dump:\n{dump}");
    assert_eq!(f.w.line("motion").as_deref(), Some("running"));

    f.w.action("split_agent_right");
    f.w.choose_home_directory();
    assert_eq!(f.starts.take_agents().len(), 2, "the split started a second agent");
    f.feed(1, &[ready()]);
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", f.w.dump());
    assert!(f.w.agent_has("zone=2") && f.w.agent_has("turn=idle"), "the new zone: {}", f.w.agent_line());
    assert_eq!(f.w.lines_of("spinner"), ["tab=2", "zone=1"], "the dump:\n{}", f.w.dump());
    assert_eq!(f.w.line("motion").as_deref(), Some("running"));

    f.w.action("focus_zone_left");
    let completed = Event::ToolChanged {
        id: crate::agent::transcript::EntryId(2),
        title: None,
        kind: None,
        status: Some(ToolStatus::Completed),
        locations: None,
        input: None,
        result: None,
        more: None,
        hint: None,
        backgrounded: false,
    };
    f.feed(0, &[completed, added(3, agent("done")), ended()]);
    assert!(f.w.agent_has("zone=1") && f.w.agent_has(ENDED), "the first zone: {}", f.w.agent_line());
    assert_eq!(f.w.lines_of("working"), Vec::<String>::new(), "a working row at the end:\n{}", f.w.dump());
    assert_eq!(f.w.lines_of("spinner"), Vec::<String>::new(), "spinners at the end:\n{}", f.w.dump());
    assert_eq!(f.w.line("motion").as_deref(), Some("stopped"));
}

/// The title of the long conversation `agent-earlier-page` attaches.
const LONG_TITLE: &str = "A long conversation";

/// `agent-earlier-page`'s tab share: a zone whose conversation is replayed,
/// as an attach replays it, is titled with the conversation's title, which
/// every page carries. (The newest page with its count is
/// `remote-agent/tests/agents/log_paging.rs::a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back`,
/// and a relaunch restoring it `agent-earlier-scroll`.)
#[test]
fn a_replayed_conversation_titles_its_tab() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fake\""));
    f.replay(0, &[conversation(Some(LONG_TITLE), Continuation::Neither), ready(), added(1, user("go")), working()]);
    f.feed(0, &[added(2, agent("message 1")), ended()]);
    assert_eq!(f.w.active_title(), Some(format!("{LONG_TITLE:?}")), "the dump:\n{}", f.w.dump());
}

/// The command a permission notice names in `agent-notify`.
const ASKED: &str = "cargo test";

/// A permission notice's log line: its title, then its body's two lines
/// joined by a space (the call's kind and title, then the options, reject
/// first).
const ASKED_NOTICE: &str = "agent\tFake needs permission\tCommand: cargo test Reject · Allow";

/// A turn's `Done` notice for a tab titled by the profile's name.
const DONE_NOTICE: &str = "agent\tFake\tDone";

/// The agent starts the tool call `call_1` running [`ASKED`] (entry 2) and
/// asks permission for it (entry 3), offering `Allow` and `Reject`.
fn asks() -> [Event; 3] {
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    let permission = Entry::Permission {
        call: Some("call_1".into()),
        title: ASKED.into(),
        description: None,
        asks: None,
        options: vec![option("allow-once", "Allow", PermissionKind::AllowOnce), option("reject-once", "Reject", PermissionKind::RejectOnce)],
        outcome: None,
    };
    [
        added(2, Entry::tool("call_1".into(), ASKED.into(), ToolKind::Execute, ToolStatus::Pending)),
        Event::Turn { state: TurnState::Blocked },
        added(3, permission),
    ]
}

/// Allows the zone's pending permission (entry 3) by keys from its prompt,
/// as a user does: tab, tab, enter (reject comes first); the zone of start
/// `n` sends the answer, and the agent's outcome and the turn going on
/// come back.
fn allow_by_keys(f: &mut FakeAgents, n: usize) {
    f.w.keys("tab tab enter");
    assert_eq!(f.calls(n), [Call::Answer(3, Some("allow-once".into()))], "the answer by keys");
    let outcome = PermissionOutcome::Selected { option: "allow-once".into() };
    f.feed(n, &[Event::Answered { id: crate::agent::transcript::EntryId(3), outcome }, working()]);
}

/// `agent-notify`'s moved runs (its `live` and `replayed` runs stay, for
/// the relaunch): in a background tab, with the default `when`, a
/// permission request notifies `Fake needs permission` with the command
/// and the options, answering it in front raises nothing, and a turn that
/// ends normally notifies `Done` titled `Fake`; with `when = "always"` the
/// same turn in the active tab notifies both, and with `agent = false`
/// nothing.
#[test]
fn an_agents_permission_and_done_notify_as_the_settings_say() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.activate();
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready(), added(1, user("hi")), working()]);
    f.calls(0);
    f.w.action("activate_tab_1");
    f.feed(0, &asks());
    assert_eq!(f.w.notices(), [ASKED_NOTICE], "background: the permission");
    f.w.action("activate_tab_2");
    assert!(f.w.agent_has("status=blocked"), "the zone: {}", f.w.agent_line());
    allow_by_keys(&mut f, 0);
    assert_eq!(f.w.notices(), Vec::<String>::new(), "answering in front notified");
    f.w.action("activate_tab_1");
    f.feed(0, &[added(4, agent("done")), ended()]);
    assert_eq!(f.w.tabs(), (2, Some(0)), "the terminal tab in front");
    assert_eq!(f.w.notices(), [DONE_NOTICE], "background: the turn's end");

    for (agent_on, want) in [(true, vec![ASKED_NOTICE, DONE_NOTICE]), (false, Vec::new())] {
        let mut f = FakeAgents::new(&format!("{FAKE_PROFILE}\n[notifications]\nwhen = \"always\"\nagent = {agent_on}\n"));
        f.w.activate();
        f.w.launch_agent("Fake", "hi");
        f.feed(0, &[ready(), added(1, user("hi")), working()]);
        f.calls(0);
        f.feed(0, &asks());
        allow_by_keys(&mut f, 0);
        f.feed(0, &[added(4, agent("done")), ended()]);
        assert!(f.w.agent_has("status=done"), "agent = {agent_on}: {}", f.w.agent_line());
        assert_eq!(f.w.tabs(), (2, Some(1)), "agent = {agent_on}: the agent tab in front");
        assert_eq!(f.w.notices(), want, "always, agent = {agent_on}");
    }
}

/// `agents-form-elicitation` 4.3 and 4.6: in a background tab a question
/// notifies `Fake needs an answer` once, with its message and its fields'
/// titles, and a replayed one doesn't; the agent's own turn ending
/// notifies `Done` once, and a replayed one doesn't.
#[test]
fn a_question_and_the_agents_own_turn_notify_in_a_background_tab() {
    use crate::agent::transcript::{AgentTurn, Choice, Field, FieldKind, Form, QuestionOutcome};
    let field = |key: &str, title: &str| Field {
        key: key.into(),
        title: Some(title.into()),
        description: None,
        required: false,
        secret: false,
        kind: FieldKind::Single {
            choices: vec![Choice { value: "a".into(), title: "A".into(), description: None, preview: None }],
            default: None,
            other: None,
        },
    };
    let form = Form { title: None, description: None, fields: vec![field("engine", "Engine"), field("version", "Version")] };
    let question = Entry::Question { call: None, message: "Which database?".into(), form, outcome: None };
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.activate();
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready(), added(1, user("hi")), working()]);
    f.calls(0);
    f.w.action("activate_tab_1");
    f.feed(0, &[added(2, question.clone()), Event::Turn { state: TurnState::Blocked }]);
    assert_eq!(f.w.notices(), ["agent\tFake needs an answer\tWhich database? Engine · Version"], "background: the question");
    f.replay(0, &[ready(), added(1, user("hi")), working(), added(2, question), Event::Turn { state: TurnState::Blocked }]);
    assert_eq!(f.w.notices(), Vec::<String>::new(), "a replayed question");
    f.feed(0, &[Event::Replied { id: crate::agent::transcript::EntryId(2), outcome: QuestionOutcome::Skipped }, ended()]);
    assert_eq!(f.w.notices(), [DONE_NOTICE], "the turn's end");

    f.feed(0, &[Event::AgentTurn { state: AgentTurn::Running }]);
    assert_eq!(f.w.notices(), Vec::<String>::new(), "working");
    f.feed(0, &[Event::AgentTurn { state: AgentTurn::Idle }]);
    assert_eq!(f.w.notices(), [DONE_NOTICE], "the agent's own turn's end");
    f.replay(0, &[ready(), Event::AgentTurn { state: AgentTurn::Running }, Event::AgentTurn { state: AgentTurn::Idle }]);
    assert_eq!(f.w.notices(), Vec::<String>::new(), "a replayed turn");
}

/// `agents-question-steps` 4.2: with focus in a question card, ctrl-pagedown
/// and ctrl-pageup step the card and leave the window's active tab where it
/// is; ctrl-tab, outside the card's keys, still switches tabs from there.
#[test]
fn ctrl_page_keys_in_a_question_card_step_it_and_not_the_windows_tabs() {
    use crate::agent::transcript::{Field, FieldKind, Form};
    let field = |key: &str, title: &str| Field {
        key: key.into(),
        title: Some(title.into()),
        description: None,
        required: false,
        secret: false,
        kind: FieldKind::Text { format: None, min_length: None, max_length: None, pattern: None, default: None },
    };
    let form = Form { title: None, description: None, fields: vec![field("engine", "Engine"), field("version", "Version")] };
    let question = Entry::Question { call: None, message: "Which database?".into(), form, outcome: None };
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.activate();
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready(), added(1, user("hi")), working(), added(2, question), Event::Turn { state: TurnState::Blocked }]);
    let tabs = f.w.tabs();
    assert!(tabs.0 >= 2 && tabs.1.is_some(), "an agent tab beside another: {tabs:?}");
    let step = |f: &mut FakeAgents| f.w.dump().lines().find(|line| line.starts_with("--- card ")).map(str::to_string).unwrap_or_default();
    assert!(step(&mut f).contains("step=\"engine\" 1/2"), "{}", step(&mut f));
    // Tab into the card: the step tabs, then the field.
    f.w.keys("tab tab");
    assert!(f.w.focus().contains("question:2:field:engine"), "{}", f.w.focus());
    f.w.keys("ctrl-pagedown");
    assert!(step(&mut f).contains("step=\"version\" 2/2"), "{}", step(&mut f));
    assert_eq!(f.w.tabs(), tabs, "the window's tab is the same");
    f.w.keys("ctrl-pageup");
    assert!(step(&mut f).contains("step=\"engine\" 1/2"), "{}", step(&mut f));
    assert_eq!(f.w.tabs(), tabs);
}

/// The title an agent gives its conversation in `agent-session-title`.
const NAMED: &str = "Hello.txt file creation";

/// `agent-session-title`: the tab reads the profile's name and the zone's
/// `--- agent` line the agent's readable name; the agent's title becomes
/// the tab's title and names the turn's `Done` notice; a cleared title
/// gives the tab `Fake` back, its notice too; a tab renamed `Build`
/// through the rename prompt keeps its name after the agent's title, and
/// the notice adds it after the conversation's title. (The core makes a
/// two-line title one line,
/// `remote-agent/src/acp/reduce/text.rs::a_title_names_the_conversation_and_null_or_blank_clears_it`,
/// and gives the agent's readable title as its name,
/// `lifecycle.rs::an_answered_session_new_makes_the_agent_ready_with_the_name_initialize_gave`;
/// the title crossing the client from a real core is
/// `an_agent_tab_over_a_real_core_takes_its_conversation_s_title`.)
#[test]
fn a_conversations_title_names_the_tab_and_its_notices_unless_renamed() {
    let always = format!("{FAKE_PROFILE}\n[notifications]\nwhen = \"always\"\n");
    let mut f = FakeAgents::new(&always);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready()]);
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fake\""), "the profile's name");
    assert!(f.w.agent_line().contains(" name=\"Fake Agent\" "), "the agent's readable name: {}", f.w.agent_line());

    f.sent(0);
    f.feed(0, &[added(1, user("hi")), working(), titled(NAMED), added(2, agent("named")), ended()]);
    assert_eq!(f.w.active_title(), Some(format!("{NAMED:?}")), "the conversation's title");
    assert_eq!(f.w.notices(), [format!("agent\tFake — {NAMED}\tDone")], "titled");

    f.calls(0);
    f.w.send("again");
    f.w.keys("enter");
    assert_eq!(f.calls(0), [Call::Prompt("again".into())], "the second prompt");
    f.sent(0);
    // The turn shows as working first, so its `Done` is a change of status
    // the typed prompt didn't mark seen.
    f.feed(0, &[added(3, user("again")), working()]);
    f.feed(0, &[conversation(None, Continuation::Neither), added(4, agent("cleared")), ended()]);
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fake\""), "the profile's name again");
    assert_eq!(f.w.notices(), [DONE_NOTICE], "cleared");

    let mut f = FakeAgents::new(&always);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready()]);
    f.w.action("rename_tab");
    f.w.send("Build");
    f.w.action("picker_confirm");
    f.w.send("hi");
    f.w.keys("enter");
    assert!(f.calls(0).contains(&Call::Prompt("hi".into())), "the prompt typed after the rename");
    f.feed(0, &[added(1, user("hi")), working(), titled(NAMED), added(2, agent("named")), ended()]);
    assert_eq!(f.w.active_title().as_deref(), Some("\"Build\""), "the manual title wins");
    assert_eq!(f.w.notices(), [format!("agent\tFake — {NAMED} — Build\tDone")], "renamed");
}

/// `agent-continue-palette`: in a zone whose agent exited, Restart Agent and
/// Continue (once Continue This Conversation) typed into the command palette and confirmed closes the
/// palette and asks for the restart the button asks for. (The restart
/// through the client, `session/resume` and the restart notice, is
/// `agent::view::tests::real_core::continues::an_exited_agent_is_continued_from_its_button_by_session_resume`.)
#[test]
fn restart_agent_and_continue_from_the_palette_restarts_the_agent() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    let exited = Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "boom".into() } };
    let turn = [added(1, user("hi")), working(), added(2, agent("Hello!")), ended()];
    f.feed(0, &[conversation(None, Continuation::Resume), ready()]);
    f.feed(0, &turn);
    f.feed(0, &[exited]);
    assert!(f.w.agent_has("state=exited:1"), "the zone: {}", f.w.agent_line());
    f.calls(0);
    f.w.action("open_command_palette");
    f.w.send("Restart Agent and Continue");
    f.w.action("picker_confirm");
    assert_eq!(f.w.block("palette"), None, "the palette is still open");
    let calls = f.calls(0);
    assert!(matches!(calls.as_slice(), [Call::Restart(_)]), "not one restart: {calls:?}");
}

/// `agents-resume-asks-directory` 2.2: the command palette lists Restart
/// Agent and Continue only in a zone whose stopped agent can continue its
/// conversation: not while the fake agent runs, there once it exits, and
/// typing `continue` then still finds it beside Continue Agent
/// Conversation….
#[test]
fn the_command_palette_lists_restart_agent_and_continue_only_for_a_stopped_agent() {
    const RESTART: &str = "Restart Agent and Continue";
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[conversation(None, Continuation::Resume), ready()]);
    f.w.action("open_command_palette");
    assert!(!f.w.palette_labels().iter().any(|label| label == RESTART), "listed while the agent runs");
    f.w.keys("escape");

    let exited = Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "boom".into() } };
    f.feed(0, &[exited]);
    f.w.action("open_command_palette");
    assert!(f.w.palette_labels().iter().any(|label| label == RESTART), "not listed once the agent stopped");
    f.w.send("continue");
    let typed = f.w.palette_labels();
    assert!(typed.iter().any(|label| label == RESTART), "typing continue: {typed:?}");
    f.w.keys("escape");

    // An agent that offers no continue has nothing to restart.
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    let exited = Event::Agent { state: AgentState::Exited { code: Some(1), stderr: String::new() } };
    f.feed(0, &[conversation(None, Continuation::Neither), ready(), exited]);
    f.w.action("open_command_palette");
    assert!(!f.w.palette_labels().iter().any(|label| label == RESTART), "listed for an agent that can't continue");
}

impl Window {
    /// The keyword colour the active agent zone draws its code in: its
    /// scope's `code_keyword`.
    fn agent_keyword(&mut self) -> gpui::Hsla {
        let scope = self.ws.read_with(self.cx, |ws, cx| ws.active_tab()?.zones()?.read(cx).active_scope());
        scope.expect("an agent zone is active").code_keyword
    }
}

/// `agents-code-highlighting` 5.2: the keyword colour a zone draws code in
/// follows the theme that is previewed in the settings dialog, and goes
/// back with the preview.
#[test]
fn an_agent_zones_code_colours_follow_a_previewed_theme() {
    let mut f = FakeAgents::new(&format!("theme = \"brindle-dark\"\n{FAKE_PROFILE}"));
    f.w.launch_agent("Fake", "hi");
    let dark = crate::theme::builtin_theme("brindle-dark").unwrap().zone_tokens().code_keyword;
    let light = crate::theme::builtin_theme("brindle-light").unwrap().zone_tokens().code_keyword;
    assert_ne!(dark, light, "the case needs two themes with unlike keywords");
    assert_eq!(f.w.agent_keyword(), dark, "the configured theme");

    let preview = crate::theme::builtin_theme("brindle-light");
    f.w.ws.update(f.w.cx, |ws, cx| ws.set_theme_preview(preview, cx));
    f.w.settle();
    assert_eq!(f.w.agent_keyword(), light, "the previewed theme");

    f.w.ws.update(f.w.cx, |ws, cx| ws.set_theme_preview(None, cx));
    f.w.settle();
    assert_eq!(f.w.agent_keyword(), dark, "after the preview ends");
}

/// `agents-code-highlighting` 5.2: an agent profile's own theme, unlike the
/// window's, is the one its zone's code is coloured in, and a preview of
/// the global theme leaves it be.
#[test]
fn an_agent_profiles_theme_colours_its_code_whatever_the_windows() {
    let toml = FAKE_PROFILE.replace("type = \"agent\"\n", "type = \"agent\"\ntheme = \"gruvbox-dark\"\n");
    let mut f = FakeAgents::new(&format!("theme = \"brindle-light\"\n{toml}"));
    f.w.launch_agent("Fake", "hi");
    let gruvbox = crate::theme::builtin_theme("gruvbox-dark").unwrap().zone_tokens().code_keyword;
    let light = crate::theme::builtin_theme("brindle-light").unwrap().zone_tokens().code_keyword;
    assert_ne!(gruvbox, light, "the case needs two themes with unlike keywords");
    assert_eq!(f.w.agent_keyword(), gruvbox, "the profile's theme under the window's");

    let preview = crate::theme::builtin_theme("tokyo-night");
    f.w.ws.update(f.w.cx, |ws, cx| ws.set_theme_preview(preview, cx));
    f.w.settle();
    assert_eq!(f.w.agent_keyword(), gruvbox, "a global preview doesn't reach a profile with its own theme");
}

/// `agents-resume-asks-directory` 2.3: `agent_continue` pressed in a zone
/// with nothing to continue changes nothing and says why on the notice line:
/// the agent still runs, or it stopped and can't continue conversations.
#[test]
fn agent_continue_with_nothing_to_continue_says_why_and_does_nothing() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[conversation(None, Continuation::Resume), ready()]);
    f.calls(0);
    f.w.action("agent_continue");
    assert_eq!(f.w.line("config"), notice("the agent hasn't ended"), "a running agent");
    assert_eq!(f.calls(0), Vec::<Call>::new(), "a call was made");
    assert!(f.w.agent_has("state=ready"), "the agent: {}", f.w.agent_line());

    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    let exited = Event::Agent { state: AgentState::Exited { code: Some(1), stderr: String::new() } };
    f.feed(0, &[conversation(None, Continuation::Neither), ready(), exited]);
    f.calls(0);
    f.w.action("agent_continue");
    assert_eq!(f.w.line("config"), notice("the agent can't continue conversations"), "an agent that can't");
    assert_eq!(f.calls(0), Vec::<Call>::new(), "a call was made");
    assert!(f.w.agent_has("state=exited:1"), "the agent: {}", f.w.agent_line());
}

// ---- the config file reloaded under an agent zone (e2e `agent-tool-settings`,
// `agent-continue-profile-gone`, task 7.5) ----

/// The tool call `call`, entry `n`, with `status` and a line of text as
/// its detail, so its row can open.
fn editing(n: u64, call: &str, status: ToolStatus) -> Event {
    let mut entry = Entry::tool(call.into(), format!("Edit {call}"), ToolKind::Edit, status);
    if let Entry::Tool { content, .. } = &mut entry {
        content.push(ToolItem::Text { text: format!("{call} edited"), cut: false });
    }
    added(n, entry)
}

/// An agent zone of `Fake` under `toml` whose turn has a finished call,
/// `c1` (entry 2, completed by a `ToolChanged`), and a running one, `c2`
/// (entry 3).
fn two_calls(toml: &str) -> FakeAgents {
    let mut f = FakeAgents::new(toml);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready(), added(1, user("hi")), working(), editing(2, "c1", ToolStatus::InProgress)]);
    let completed = Event::ToolChanged {
        id: crate::agent::transcript::EntryId(2),
        title: None,
        kind: None,
        status: Some(ToolStatus::Completed),
        locations: None,
        input: None,
        result: None,
        more: None,
        hint: None,
        backgrounded: false,
    };
    f.feed(0, &[completed, editing(3, "c2", ToolStatus::InProgress)]);
    f
}

/// The status and open state of the tool rows of entries 2 and 3, from
/// their `--- entry N tool` lines.
fn rows(w: &mut Window) -> [String; 2] {
    let row = |w: &mut Window, n: u32| {
        let line = w.line(&format!("entry {n}")).unwrap_or_else(|| panic!("no entry {n}:\n{}", w.dump()));
        let field = |name: &str| line.split(' ').find(|f| f.starts_with(name)).unwrap_or_default().to_string();
        format!("{} {}", field("status="), field("open="))
    };
    [row(w, 2), row(w, 3)]
}

/// `[agent]` with the keys `keys`.
fn agent_keys(keys: &str) -> String {
    format!("{FAKE_PROFILE}\n[agent]\n{keys}\n")
}

/// The configuration spec's "Removed tool detail keys" (OpenSpec change
/// `agents-ui-reference-gaps`, task 5.7), replacing `agent-tool-settings`:
/// with neither `[agent]` key a finished and a running call read
/// `open=no`; the config file rewritten to set both keys `open` and
/// reloaded (Reload Config, the app's reload worker) opens no call, and
/// the config line names both keys as removed, saying a call's detail
/// opens in a sheet.
#[test]
fn the_removed_tool_detail_keys_open_nothing_and_are_named() {
    let mut f = two_calls(FAKE_PROFILE);
    assert_eq!(rows(&mut f.w), ["status=completed open=no", "status=in_progress open=no"], "the defaults");

    f.w.rewrite_config(&agent_keys("tool_details = \"open\"\ntool_details_when_done = \"open\""));
    f.w.settle_agents();
    assert_eq!(rows(&mut f.w), ["status=completed open=no", "status=in_progress open=no"], "after the reload");
    let line = f.w.line("config").unwrap_or_default();
    for key in ["agent.tool_details is ignored", "agent.tool_details_when_done is ignored", "opens in a sheet"] {
        assert!(line.contains(key), "the config line names {key:?}: {line:?}");
    }
}

/// `agent-continue-profile-gone`: once the zone's agent has exited with a
/// conversation it could continue, the config file rewritten without its
/// profile and reloaded takes the continue away (`continue=none:profile-gone`):
/// tab from the prompt finds no button, the conversation stays, and
/// `agent_continue` starts nothing. (The zone's share, with the config set
/// in memory, is `agent::view::tests::no_continue_button_when_it_isnt_offered`.)
#[test]
fn a_reload_without_the_zones_profile_takes_its_continue_away() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    let exited = Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "boom".into() } };
    f.feed(0, &[conversation(None, Continuation::Resume), ready()]);
    f.feed(0, &[added(1, user("hi")), working(), added(2, agent("Hello!")), ended(), exited]);
    assert!(f.w.agent_has("state=exited:1"), "the zone: {}", f.w.agent_line());
    assert!(!f.w.agent_has("continue=none:profile-gone"), "the zone before the reload: {}", f.w.agent_line());
    f.calls(0);

    f.w.rewrite_config("[[profiles]]\nname = \"Shell\"\n");
    f.w.settle_agents();
    assert!(f.w.agent_has("continue=none:profile-gone"), "the zone after the reload: {}", f.w.agent_line());
    assert_eq!(f.w.focus(), "agent stop=prompt", "the zone's focus");
    f.w.keys("tab");
    assert_eq!(f.w.focus(), "agent stop=prompt", "tab from the prompt found a button");
    let entry = |w: &mut Window, n: u32| w.line(&format!("entry {n}")).unwrap_or_default();
    assert!(entry(&mut f.w, 1).contains("user \"hi\""), "the conversation:\n{}", f.w.dump());
    assert!(entry(&mut f.w, 2).contains("agent \"Hello!\""), "the conversation:\n{}", f.w.dump());
    f.w.action("agent_continue");
    assert_eq!(f.calls(0), [], "agent_continue started the agent again");
}

// ---- the same over a real core: closes, splits, logins, renames ----

/// The fake agent's steps until it is ready, recording every message it
/// is sent in `record` when given: `initialize` answered offering
/// `capabilities` (its `agentCapabilities`), then `session/new`.
fn ready_steps(record: Option<&Path>, capabilities: &str) -> Vec<String> {
    let mut steps = initialized(record, capabilities);
    steps.extend(["expect session/new".into(), r#"respond {"sessionId":"s1"}"#.into()]);
    steps
}

/// The fake agent's first steps, recording every message it is sent in
/// `record` when given: `initialize` answered offering `capabilities`.
fn initialized(record: Option<&Path>, capabilities: &str) -> Vec<String> {
    let mut steps: Vec<String> = record.map(|path| format!("record-all {}", path.display())).into_iter().collect();
    steps.extend([
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{capabilities}}}"#),
    ]);
    steps
}

/// A `send` step of a `session/update` whose `update` is `update` (JSON).
fn update(update: &str) -> String {
    format!(r#"send {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{update}}}}}"#)
}

/// The steps of a turn: a prompt, answered with `text`, ended normally.
fn answers(text: &str) -> [String; 3] {
    let chunk = format!(r#"{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}"}}}}"#);
    ["expect session/prompt".into(), update(&chunk), r#"respond {"stopReason":"end_turn"}"#.into()]
}

/// An agent, ready at once, whose first prompt's turn is held for the
/// rest of the test.
fn held() -> Vec<String> {
    let mut steps = ready_steps(None, "{}");
    steps.push("expect session/prompt".into());
    // Holds the turn until the session ends.
    steps.push("expect session/cancel".into());
    steps
}

/// An agent, ready at once, recording what it is sent in `record` when
/// given, that answers its first prompt with `Hello!`, then idles.
fn hello(record: Option<&Path>) -> Vec<String> {
    let mut steps = ready_steps(record, "{}");
    steps.extend(answers("Hello!"));
    steps
}

/// The dump's entry for the answer `Hello!`.
const ANSWERED: &str = "agent \"Hello!\"";

/// The messages with `method` that the agent recorded in `record`, each as
/// its `params`.
fn recorded(record: &Path, method: &str) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(record).unwrap_or_default();
    let messages = text.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    messages.filter(|message| message["method"] == method).map(|message| message["params"].clone()).collect()
}

/// `agent-close-confirm` (and `windows-agent-close-confirm`, the same
/// test in the Windows job): Close Zone on a working agent opens the
/// confirmation naming it, Cancel focused, the turn going on; enter and
/// escape each cancel it, focus back in the prompt, the zone and its turn
/// left; on a tab of a working and an idle agent zone Close Tab names only
/// the working one, and tab, enter closes the tab and ends both agents:
/// the core lists none.
#[test]
fn closing_a_working_agent_asks_first_and_a_closed_tab_ends_its_agents() {
    // A script each: the split's agent runs a process of its own, as one
    // fake script serves one session (OpenSpec change
    // `agents-shared-process`).
    let Some(mut real) = RealAgents::scripted("ws-confirm", FAKE_PROFILE, |_| vec![held(), held()]) else { return };
    real.w.launch_agent("Fake", "hi");
    real.until_agent("turn=working");

    real.w.action("close_zone");
    assert_eq!(real.w.line("confirm").as_deref(), Some("close target=zone:1 busy=1:working"), "the dump:\n{}", real.w.dump());
    assert_eq!(real.w.focus(), "confirm stop=cancel", "Cancel has focus");
    assert!(real.w.agent_has("turn=working"), "the turn goes on: {}", real.w.agent_line());
    for key in ["enter", "escape"] {
        if key == "escape" {
            real.w.action("close_zone");
            assert!(real.w.line("confirm").is_some(), "the confirmation again");
        }
        real.w.keys(key);
        assert_eq!(real.w.line("confirm"), None, "{key} left the confirmation open");
        assert_eq!(real.w.tabs(), (2, Some(1)), "{key}: the tab stays");
        assert!(real.w.agent_has("turn=working"), "{key}: the turn goes on: {}", real.w.agent_line());
        assert_eq!(real.w.focus(), "agent stop=prompt", "{key}: focus back in the prompt");
    }

    real.w.action("split_agent_right");
    real.w.choose_home_directory();
    real.until("the split's agent ready", |w| w.agent_has("zone=2") && w.agent_has("state=ready"));
    real.until_listed("two agent sessions", |listed| listed.len() == 2);
    real.w.action("close_tab");
    assert_eq!(real.w.line("confirm").as_deref(), Some("close target=tab:2 busy=1:working"), "the dump:\n{}", real.w.dump());
    real.w.keys("tab enter");
    assert_eq!(real.w.line("confirm"), None, "the confirmation closed");
    assert_eq!(real.w.tabs(), (1, Some(0)), "only the terminal tab is left");
    real.until_listed("both agents ended", <[SessionInfo]>::is_empty);
    real.stop();
}

/// `agent-close-idle`: Close Zone on an agent whose turn ended asks
/// nothing; the zone and its tab close, and the agent ends: the core no
/// longer lists it.
#[test]
fn closing_an_idle_agent_asks_nothing_and_ends_it() {
    let Some(mut real) = RealAgents::scripted("ws-idle", FAKE_PROFILE, |_| vec![hello(None)]) else { return };
    real.w.launch_agent("Fake", "hi");
    real.until_agent(ENDED);
    real.until_listed("the agent session", |listed| listed.len() == 1);
    real.w.action("close_zone");
    assert_eq!(real.w.line("confirm"), None, "asked");
    assert_eq!(real.w.tabs(), (1, Some(0)), "the agent tab closed");
    real.until_listed("the agent ended", <[SessionInfo]>::is_empty);
    real.stop();
}

/// `agent-split`: Split Agent Right in an agent tab opens a second agent
/// zone on the same profile, active, its agent ready and its prompt
/// focused; the first keeps its turn, and each agent was sent its own
/// `session/new`.
#[test]
fn split_agent_right_starts_a_second_agent_ready_and_focused() {
    let Some(mut real) = RealAgents::scripted("ws-split", FAKE_PROFILE, |work| {
        vec![hello(Some(&work.join("first.jsonl"))), hello(Some(&work.join("second.jsonl")))]
    }) else {
        return;
    };
    real.w.launch_agent("Fake", "hi");
    real.until("the answer", |w| w.dump().contains(ANSWERED));
    real.w.action("split_agent_right");
    real.w.choose_home_directory();
    real.until("the split's agent ready", |w| w.agent_has("zone=2") && w.agent_has("state=ready"));
    assert_eq!(real.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", real.w.dump());
    assert_eq!(real.w.focus(), "agent stop=prompt", "the new zone's prompt has focus");
    let asked = real.starts.take_agents();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().all(|start| matches!(start, NewAgent::Spawn { .. }) && start.profile().name == "Fake"), "{asked:?}");
    assert!(asked[1].first().is_none(), "the split's agent has no first prompt: {asked:?}");
    let work = real.core.work().to_path_buf();
    for record in ["first.jsonl", "second.jsonl"] {
        assert_eq!(recorded(&work.join(record), "session/new").len(), 1, "{record}'s session/new");
    }
    real.w.action("focus_zone_left");
    assert!(real.w.agent_has("zone=1") && real.w.agent_has(ENDED), "the first zone: {}", real.w.agent_line());
    real.stop();
}

/// `windows-agent-split` (the same test in the Windows job): the split
/// key, ctrl-shift-alt-e, in a terminal tab opens an agent zone of the only
/// agent profile beside the terminal, active; a prompt typed there is sent
/// once, through the client and the core, and answered in that zone.
#[test]
fn the_agent_split_key_in_a_terminal_opens_an_agent_beside_it_that_answers() {
    let Some(mut real) = RealAgents::scripted("ws-beside", FAKE_PROFILE, |work| vec![hello(Some(&work.join("beside.jsonl")))]) else {
        return;
    };
    // A session's tab (the window's first is a message tab, which has no
    // palette for a split to ask in); its directory isn't known, so the
    // agent asks where and the home row starts it.
    real.w.launch_profile("Shell");
    real.starts.take_terminals();
    real.w.keys("ctrl-shift-alt-e");
    real.w.choose_home_directory();
    real.until_ready();
    let asked = real.starts.take_agents();
    assert!(
        matches!(asked.as_slice(), [start @ NewAgent::Spawn { .. }] if start.profile().name == "Fake" && start.first().is_none()),
        "{asked:?}"
    );
    assert_eq!(real.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", real.w.dump());
    assert_eq!(
        real.w.lines_of("zone"),
        ["id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"", "id=2 rect=0.5,0,0.5,1 kind=agent profile=\"Fake\" active"]
    );
    real.w.send("hi");
    real.w.keys("enter");
    real.until("the answer", |w| w.dump().contains(ANSWERED));
    let entries: Vec<String> = real.w.lines_of("entry").iter().map(|e| e.split_once(' ').map_or(e.clone(), |(_, rest)| rest.to_string())).collect();
    assert_eq!(entries, ["user \"hi\"", "agent \"Hello!\""], "the dump:\n{}", real.w.dump());
    let prompts = recorded(&real.core.work().join("beside.jsonl"), "session/prompt");
    let texts: Vec<&str> = prompts.iter().filter_map(|prompt| prompt["prompt"][0]["text"].as_str()).collect();
    assert_eq!((prompts.len(), texts.as_slice()), (1, ["hi"].as_slice()), "{prompts:?}");
    real.stop();
}

/// Two agent login methods, as `initialize` offers them.
const TWO_LOGINS: &str =
    r#"[{"id":"oauth-personal","name":"Log in with Google"},{"id":"api-key","name":"API Key","description":"Use an API key"}]"#;

/// `agent-login-close`: Close Zone on an agent that is logging in asks
/// nothing (a login is no turn); the tab closes and the agent ends.
#[test]
fn closing_an_agent_that_logs_in_asks_nothing_and_ends_it() {
    let script = vec![
        "expect initialize".to_string(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{{}},"authMethods":{TWO_LOGINS}}}"#),
        "expect session/new".into(),
        r#"respond-error -32000 "run fake login""#.into(),
        "expect authenticate".into(),
        // Holds the login until the session ends.
        "expect session/new".into(),
    ];
    let Some(mut real) = RealAgents::scripted("ws-login", FAKE_PROFILE, |_| vec![script]) else { return };
    real.w.launch_profile("Fake");
    real.until("the login's choices", |w| w.lines_of("login").iter().filter(|line| line.starts_with("choice ")).count() == 2);
    real.w.keys("tab space tab enter");
    real.until_agent("state=logging-in");
    real.w.action("close_zone");
    assert_eq!(real.w.line("confirm"), None, "asked");
    assert_eq!(real.w.tabs(), (1, Some(0)), "the agent tab closed");
    real.until_listed("the agent ended", <[SessionInfo]>::is_empty);
    real.stop();
}

/// `agent-session-rename`: renaming the tab `Build` through the rename
/// prompt sends one `session/set_title` with `Build` to an agent offering
/// titles, and the core then lists the session with that title and the
/// time the agent last gave; an agent not offering titles is sent nothing
/// (the record of everything it was sent goes from its first turn to its
/// next prompt with no rename), and its tab still reads `Build`. (The
/// sessions palette's words for the listing are
/// `picker::sessions::tests::an_agent_row_reads_its_conversations_title`.)
#[test]
fn renaming_an_agent_tab_retitles_its_conversation_when_the_agent_takes_titles() {
    let Some(mut real) = RealAgents::scripted("ws-rename", FAKE_PROFILE, |work| {
        let mut offered = ready_steps(Some(&work.join("offered.jsonl")), r#"{"sessionCapabilities":{"title":{}}}"#);
        offered.extend(answers("Hello!"));
        // When the conversation changed, long enough ago to read as its
        // date whatever the clock.
        offered.push(update(r#"{"sessionUpdate":"session_info_update","updatedAt":"1970-01-01T00:00:00Z"}"#));
        offered.extend(["expect session/set_title".into(), "respond {}".into()]);
        let mut plain = ready_steps(Some(&work.join("plain.jsonl")), "{}");
        plain.extend(answers("Hello!"));
        plain.extend(answers("again"));
        vec![offered, plain]
    }) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    let rename = |real: &mut RealAgents| {
        real.w.launch_agent("Fake", "hi");
        real.until("the answered turn", |w| w.dump().contains(ANSWERED) && w.agent_has("status=done"));
        real.w.action("rename_tab");
        real.w.send("Build");
        real.w.action("picker_confirm");
        assert_eq!(real.w.active_title().as_deref(), Some("\"Build\""), "the manual title");
    };

    rename(&mut real);
    let offered = work.join("offered.jsonl");
    real.until("session/set_title", |_| !recorded(&offered, "session/set_title").is_empty());
    real.until_listed("the listing's title", |listed| {
        listed.iter().any(|info| {
            info.agent.as_ref().is_some_and(|agent| {
                agent.title.as_deref() == Some("Build") && agent.updated_at.as_deref() == Some("1970-01-01T00:00:00Z")
            })
        })
    });
    assert_eq!(recorded(&offered, "session/set_title"), [serde_json::json!({"sessionId": "s1", "title": "Build"})]);

    rename(&mut real);
    real.w.send("again");
    real.w.keys("enter");
    real.until("the second answer", |w| w.dump().contains("agent \"again\""));
    let plain = work.join("plain.jsonl");
    assert_eq!(recorded(&plain, "session/prompt").len(), 2, "both prompts were recorded");
    assert_eq!(recorded(&plain, "session/set_title"), Vec::<serde_json::Value>::new(), "a rename went to an agent that takes none");
    // Nor was the core asked: it would have refused, on the notice line.
    assert_eq!(real.w.line("config"), None, "the dump:\n{}", real.w.dump());
    assert_eq!(real.w.active_title().as_deref(), Some("\"Build\""), "the manual title");
    real.stop();
}

// ---- the conversations palette (e2e `C/conversations.rs`, task 4.4) ----

/// `agentCapabilities` offering `session/list` and `session/resume`.
const LISTS: &str = r#"{"sessionCapabilities":{"list":{},"resume":{}}}"#;

/// What the conversations palette's line ends with once it has listed.
const LISTED: &str = "state=listed more=no";

/// A `respond` step answering `session/list` with the conversations `rows`
/// (an id and a title) of `dir`, and the cursor of the `next` page.
fn listed(dir: &Path, rows: &[(&str, Option<&str>)], next: Option<&str>) -> String {
    let sessions: Vec<serde_json::Value> = rows
        .iter()
        .map(|(id, title)| {
            let mut entry = serde_json::json!({ "sessionId": id, "cwd": dir.display().to_string() });
            if let Some(title) = title {
                entry["title"] = serde_json::json!(title);
            }
            entry
        })
        .collect();
    let mut result = serde_json::json!({ "sessions": sessions });
    if let Some(next) = next {
        result["nextCursor"] = serde_json::json!(next);
    }
    format!("respond {result}")
}

/// An agent started to choose, recording in `record`: it lists `rows` of
/// `dir`, then continues the one chosen by `session/resume`.
fn chooser(record: &Path, dir: &Path, rows: &[(&str, Option<&str>)]) -> Vec<String> {
    let mut steps = initialized(Some(record), LISTS);
    steps.extend(["expect session/list".into(), listed(dir, rows, None), "expect session/resume".into(), "respond {}".into()]);
    steps
}

/// An agent recording in `record`, offering `capabilities`, that answers
/// its first prompt `Hello!`, waits for the gate `exit` in `work`, then
/// exits with status 1.
fn turn_then_exit(work: &Path, record: &str, capabilities: &str) -> Vec<String> {
    let mut steps = ready_steps(Some(&work.join(record)), capabilities);
    steps.extend(answers("Hello!"));
    steps.extend([format!("wait-file {}", work.join("exit").display()), "exit 1".into()]);
    steps
}

/// The `sessionId`s of the `session/resume`s the agent recorded in `record`.
fn resumed(record: &Path) -> Vec<serde_json::Value> {
    recorded(record, "session/resume").into_iter().map(|params| params["sessionId"].clone()).collect()
}

impl RealAgents {
    /// Waits until the conversations palette's line satisfies `done`.
    fn until_listed_line(&mut self, what: &str, done: impl Fn(&str) -> bool) {
        self.until(what, |w| w.conversations_line().is_some_and(|line| done(&line)));
    }

    /// Opens the gate `name` in the test's directory, where a script's
    /// `wait-file` waits.
    fn open(&self, name: &str) {
        std::fs::write(self.core.work().join(name), "").expect("the gate");
    }
}

/// `agent-conversations-list`: from a ready agent zone, Conversations…
/// lists through the zone's own agent, the only one started: the palette's
/// line names the profile and the directory, its rows a titled and an
/// untitled conversation, and More… appends the next page. From the
/// terminal tab, with the agent zone closed, Continue a Conversation starts
/// an agent choosing, whose empty list says so, and that starts no
/// conversation.
#[test]
fn a_zones_agent_lists_its_conversations_and_one_started_from_a_shell_lists_none() {
    let Some(mut real) = RealAgents::configured(
        "ws-list",
        |work| {
            let mut zone = ready_steps(Some(&work.join("zone.jsonl")), LISTS);
            let first = [("c1", Some("Fix the flaky upload test")), ("7f3a9c00", None)];
            zone.extend(["expect session/list".into(), listed(work, &first, Some("p2"))]);
            zone.extend(["expect session/list".into(), listed(work, &[("c3", Some("Third"))], None)]);
            let mut empty = initialized(Some(&work.join("empty.jsonl")), LISTS);
            empty.extend(["expect session/list".into(), listed(work, &[], None)]);
            vec![zone, empty]
        },
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    real.w.launch_profile("Fake");
    real.until_ready();
    real.w.action("agent_conversations");
    real.until_listed_line("the first page", |line| line.ends_with("state=listed more=yes"));
    real.w.action("list_last");
    real.w.action("picker_confirm");
    real.until_listed_line("the next page", |line| line.ends_with(LISTED));
    let line = real.w.conversations_line().unwrap_or_default();
    let name = work.file_name().expect("a directory name").to_string_lossy().into_owned();
    assert!(line.starts_with("profile=\"Fake\" dir=") && line.contains(&name), "the profile and directory: {line}");
    assert_eq!(real.w.list_rows(), ["Fix the flaky upload test", "Untitled 7f3a9c", "Third"]);
    assert_eq!(recorded(&work.join("zone.jsonl"), "initialize").len(), 1, "the zone's own agent listed");
    assert_eq!(real.starts.take_agents().len(), 1, "an agent was started for the list");

    real.w.keys("escape");
    real.w.action("close_zone");
    assert_eq!(real.w.tabs(), (1, Some(0)), "the agent tab closed");
    real.w.action("agent_continue_conversation");
    real.until_listed_line("the empty list", |line| line.ends_with("state=empty more=no"));
    assert_eq!(real.w.list_rows(), Vec::<String>::new(), "no rows");
    let asked = real.starts.take_agents();
    assert!(matches!(asked.as_slice(), [NewAgent::Choosing { launch: None, .. }]), "{asked:?}");
    assert_eq!(recorded(&work.join("empty.jsonl"), "session/new"), Vec::<serde_json::Value>::new(), "the chooser started a conversation");
    real.stop();
}

/// OpenSpec change `directory-normalization`, task 4.5: an agent zone
/// started in another spelling of a directory (`<dir>/./`, with its
/// trailing separator) keeps and shows the host's one spelling, `<dir>`,
/// and is the zone that answers a list asked from a shell in `<dir>`; no
/// other agent is started. Linux reads a local shell's directory from its
/// process, as `a_split_starts_in_its_zones_directory_whichever_their_kinds`
/// does.
#[cfg(target_os = "linux")]
#[test]
fn a_zone_started_in_another_spelling_shows_its_directory_and_lists_for_a_shell_there() {
    let canonical = |work: &Path| std::fs::canonicalize(work).expect("the test's directory");
    let Some(mut real) = RealAgents::in_shells(
        "ws-normal-dir",
        |work| {
            let dir = canonical(work);
            let mut zone = ready_steps(Some(&work.join("zone.jsonl")), LISTS);
            zone.extend(["expect session/list".into(), listed(&dir, &[("c1", Some("First"))], None)]);
            let mut other = initialized(Some(&work.join("other.jsonl")), LISTS);
            other.extend(["expect session/list".into(), listed(&dir, &[], None)]);
            vec![zone, other]
        },
        |core, scripts| {
            format!(
                "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                 [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\ncwd = '{}/./'\n",
                core.fake_agent().display(),
                scripts[0].display(),
                canonical(core.work()).display()
            )
        },
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    let dir = canonical(&work);
    real.starts.take_terminals();
    real.w.launch_profile("Fake");
    assert_one_fake_spawn(&real.starts.take_agents());
    real.until_ready();
    let line = real.w.agent_line();
    assert!(line.contains(&format!(" cwd={:?}", dir.display().to_string())), "the zone's directory: {line}");

    real.w.action("activate_tab_1");
    real.w.send(&format!("cd '{}'\r", dir.display()));
    let shell = real.w.terminal();
    real.until("the shell went to the directory", |w| {
        shell.read_with(w.cx, |t, _| t.working_directory()).is_some_and(|here| here == dir)
    });
    real.w.action("agent_continue_conversation");
    real.until_listed_line("the zone's list", |line| line.ends_with(LISTED));
    assert_eq!(real.w.list_rows(), ["First"]);
    assert!(real.starts.take_agents().is_empty(), "another agent was started for the list");
    assert_eq!(recorded(&work.join("zone.jsonl"), "session/list").len(), 1, "the zone's agent listed");
    assert!(!work.join("other.jsonl").exists(), "another agent ran");
    real.stop();
}

/// `agent-conversations-list`'s question: with two agent profiles,
/// Continue a Conversation asks which, the profiles its rows, and lists
/// nothing and starts nothing before one is chosen.
#[test]
fn continue_a_conversation_asks_which_of_two_agent_profiles_first() {
    let mut f = FakeAgents::new(&format!("{FAKE_PROFILE}\n[[profiles]]\nname = \"Other\"\ntype = \"agent\"\ncommand = \"other-acp\"\n"));
    f.w.action("agent_continue_conversation");
    let rows = f.w.list_rows();
    let asked: Vec<&str> = rows.iter().map(|row| row.split("  ").next().unwrap_or_default()).collect();
    assert_eq!(asked, ["Fake", "Other"], "the agent profiles asked");
    assert_eq!(f.w.conversations_line(), None, "something was listed");
    assert!(f.starts.take_agents().is_empty(), "an agent was started");
}

/// `agent-conversations-open`, from a shell: a conversation listed by an
/// agent started for the list is chosen, and the palette asks where, Split
/// Right highlighted, with no list line; escape goes back to the list.
/// Split Right opens the conversation in a split of the terminal through
/// that agent, ready and active: it alone was started, resumed `c1`, and
/// started no conversation. With that zone closed, New Tab opens the next
/// chooser's in a new, active tab the same way.
#[test]
fn a_conversation_chosen_from_a_shell_asks_where_and_opens_through_its_lister() {
    let Some(mut real) = RealAgents::configured(
        "ws-open",
        |work| {
            let first = [("c1", Some("First"))];
            vec![chooser(&work.join("split.jsonl"), work, &first), chooser(&work.join("tab.jsonl"), work, &first)]
        },
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    real.w.action("agent_continue_conversation");
    real.until_listed_line("the list", |line| line.ends_with(LISTED));
    real.w.action("picker_confirm");
    let (header, rows) = real.w.palette_list().expect("the question");
    assert_eq!(rows, ["Split Right", "Split Down", "New Tab"], "the question");
    assert!(header.ends_with(" highlighted=0"), "Split Right first: {header}");
    assert_eq!(real.w.conversations_line(), None, "the question has a list line");
    real.w.keys("escape");
    assert!(real.w.conversations_line().is_some_and(|line| line.ends_with(LISTED)), "the list again:\n{}", real.w.dump());
    assert_eq!(real.w.list_rows(), ["First"], "the list again");

    real.w.action("picker_confirm");
    real.w.action("picker_confirm");
    real.until_ready();
    assert_eq!(real.w.line("zones").as_deref(), Some("count=2 active=2"), "a split, active:\n{}", real.w.dump());
    assert_eq!(real.w.tabs(), (1, Some(0)), "no tab");
    let asked = real.starts.take_agents();
    assert!(matches!(asked.as_slice(), [NewAgent::Choosing { .. }]), "one start: {asked:?}");
    let split = work.join("split.jsonl");
    assert_eq!(recorded(&split, "initialize").len(), 1, "one start for the list and the choice");
    assert_eq!(resumed(&split), [serde_json::json!("c1")]);
    assert_eq!(recorded(&split, "session/new").len(), 0, "a new conversation");

    real.w.action("close_zone");
    assert_eq!(real.w.line("zones"), None, "the split closed");
    real.w.action("agent_continue_conversation");
    real.until_listed_line("the list", |line| line.ends_with(LISTED));
    real.w.action("picker_confirm");
    real.w.action("list_last");
    real.w.action("picker_confirm");
    real.until_ready();
    assert_eq!(real.w.tabs(), (2, Some(1)), "a new tab, active");
    assert_eq!(real.w.line("zones"), None, "a split");
    let tab = work.join("tab.jsonl");
    assert_eq!(recorded(&tab, "initialize").len(), 1, "one start for the list and the choice");
    assert_eq!(resumed(&tab), [serde_json::json!("c1")]);
    assert_eq!(recorded(&tab, "session/new").len(), 0, "a new conversation");
    real.stop();
}

/// `agent-conversations-open`, with a zone showing a conversation: from
/// the terminal tab, Continue a Conversation lists through that zone's
/// agent and marks its conversation `open`; choosing it shows the zone's
/// tab with its prompt focused, starting nothing. From the zone,
/// Conversations… and another conversation ask where.
#[test]
fn a_conversation_a_zone_shows_is_marked_open_and_choosing_it_shows_the_zone() {
    let Some(mut real) = RealAgents::configured(
        "ws-shown",
        |work| {
            let mut zone = ready_steps(Some(&work.join("zone.jsonl")), LISTS);
            zone.extend(["expect session/list".into(), listed(work, &[("s1", Some("Current"))], None)]);
            zone.extend(["expect session/list".into(), listed(work, &[("c9", Some("Other"))], None)]);
            vec![zone]
        },
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    real.w.launch_profile("Fake");
    real.until_ready();
    assert_eq!(real.starts.take_agents().len(), 1);
    real.w.action("activate_tab_1");
    real.w.action("agent_continue_conversation");
    real.until_listed_line("the list", |line| line.ends_with(LISTED));
    assert_eq!(real.w.list_rows(), ["Current  open"], "the open mark");
    real.w.action("picker_confirm");
    assert_eq!(real.w.tabs(), (2, Some(1)), "the zone's tab is active");
    assert_eq!(real.w.focus(), "agent stop=prompt", "the zone has focus");
    assert!(real.starts.take_agents().is_empty(), "an agent was started");
    assert_eq!(recorded(&work.join("zone.jsonl"), "initialize").len(), 1, "the agent was started again");

    real.w.action("agent_conversations");
    real.until_listed_line("the zone's list", |line| line.ends_with(LISTED));
    real.w.action("picker_confirm");
    assert_eq!(real.w.list_rows(), ["Split Right", "Split Down", "New Tab"], "a running agent asks");
    real.stop();
}

/// `agent-conversations-stopped`: an agent offering to list and resume
/// exits after a turn. Its prompt line offers continue, conversations and
/// new; with its profile gone from the config, none, and back, two tabs
/// from the prompt reach Conversations…. It starts an agent choosing, and
/// a choice takes the conversation in place: no split, the zone ready
/// through that agent, which alone was started for it and resumed `c1`.
#[test]
fn a_stopped_zones_conversations_take_a_choice_in_place() {
    let Some(mut real) = RealAgents::configured(
        "ws-stopped",
        |work| vec![turn_then_exit(work, "first.jsonl", LISTS), chooser(&work.join("second.jsonl"), work, &[("c1", Some("First"))])],
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    let config = fake_on(&real.core, &real.scripts[0], Some(&work));
    real.w.launch_agent("Fake", "hi");
    real.until("the answered turn", |w| w.dump().contains(ANSWERED) && w.agent_has(ENDED));
    real.open("exit");
    real.until_agent("state=exited:1");
    let buttons = |w: &mut Window| w.line("prompt").unwrap_or_default().ends_with("actions=continue,conversations,new");
    assert!(buttons(&mut real.w), "the buttons: {:?}", real.w.line("prompt"));
    real.w.set_config("[[profiles]]\nname = \"Shell\"\n");
    assert!(real.w.dump().contains("continue=none:profile-gone"), "the dump:\n{}", real.w.dump());
    assert!(!real.w.line("prompt").unwrap_or_default().contains("actions="), "buttons: {:?}", real.w.line("prompt"));
    real.w.set_config(&config);
    assert!(buttons(&mut real.w), "the buttons again: {:?}", real.w.line("prompt"));

    real.w.keys("tab tab");
    assert_eq!(real.w.focus(), "agent stop=conversations", "the second stop");
    real.w.keys("enter");
    real.until_listed_line("the list", |line| line.ends_with(LISTED));
    real.w.action("picker_confirm");
    real.until_ready();
    assert_eq!((real.w.line("zones"), real.w.tabs()), (None, (2, Some(1))), "in place, no split");
    let asked = real.starts.take_agents();
    assert!(matches!(asked.as_slice(), [NewAgent::Spawn { .. }, NewAgent::Choosing { launch: None, .. }]), "{asked:?}");
    let second = work.join("second.jsonl");
    assert_eq!(resumed(&second), [serde_json::json!("c1")], "c1 wasn't resumed");
    assert_eq!(recorded(&second, "initialize").len(), 1, "one start for the list and the choice");
    real.stop();
}

/// `agent-conversations-stopped`'s New conversation: three tabs from the
/// exited agent's prompt reach it, and it starts the profile's agent in a
/// new session (`session/new`, nothing resumed) in place of the old one,
/// whose conversation goes from the zone.
#[test]
fn a_stopped_zones_new_conversation_starts_a_new_session() {
    let Some(mut real) = RealAgents::configured(
        "ws-anew",
        |work| vec![turn_then_exit(work, "first.jsonl", LISTS), ready_steps(Some(&work.join("second.jsonl")), LISTS)],
        |core, scripts| fake_on(core, &scripts[1], Some(core.work())),
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    real.w.launch_agent("Fake", "hi");
    real.until("the answered turn", |w| w.dump().contains(ANSWERED) && w.agent_has(ENDED));
    real.open("exit");
    real.until_agent("state=exited:1");
    real.w.keys("tab tab tab");
    assert_eq!(real.w.focus(), "agent stop=new", "the third stop");
    real.w.keys("enter");
    real.until_ready();
    let second = work.join("second.jsonl");
    assert_eq!((recorded(&second, "session/new").len(), resumed(&second)), (1, Vec::new()), "a new conversation");
    assert_eq!(real.w.lines_of("entry"), Vec::<String>::new(), "the old conversation stayed");
    assert_eq!(real.starts.take_agents().len(), 1, "the window started the new session");
    real.stop();
}

/// `agent-conversations-failures`: Conversations… in a zone whose agent
/// can't list puts the palette in `failed` saying so; one whose
/// `session/list` fails shows the agent's words; and `brindle agent -c`
/// whose resume the agent refuses sends the zone back to choosing with the
/// agent's words and its Conversations… and New conversation.
#[test]
fn a_listing_or_a_continue_that_fails_says_why() {
    let Some(mut real) = RealAgents::configured(
        "ws-failed",
        |work| {
            let unlisted = ready_steps(None, r#"{"sessionCapabilities":{"resume":{}}}"#);
            let mut error = ready_steps(None, LISTS);
            error.extend(["expect session/list".into(), r#"respond-error -32603 "the index is locked""#.into()]);
            let mut refused = initialized(None, LISTS);
            refused.extend(["expect session/list".into(), listed(work, &[("c1", Some("First"))], None)]);
            refused.extend(["expect session/resume".into(), r#"respond-error -32603 "c1 is gone""#.into()]);
            vec![unlisted, error, refused]
        },
        |core, scripts| fake_on(core, &scripts[2], Some(core.work())),
    ) else {
        return;
    };
    for (why, done) in [("the agent can't list", "why=\"the agent can't list conversations\""), ("the agent's words", "the index is locked")] {
        real.w.launch_profile("Fake");
        real.until_ready();
        real.w.action("agent_conversations");
        real.until_listed_line(why, |line| line.contains("state=failed") && line.contains(done));
        real.w.keys("escape");
        real.w.action("close_zone");
        assert_eq!(real.w.tabs(), (1, Some(0)), "{why}: the agent tab closed");
    }

    real.w.launch_choosing("Fake", LaunchChoice::Last);
    real.until("the refusal", |w| w.line("prompt").is_some_and(|line| line.contains("c1 is gone")));
    assert!(real.w.agent_has("state=choosing"), "back to choosing: {}", real.w.agent_line());
    let prompt = real.w.line("prompt").unwrap_or_default();
    assert!(prompt.ends_with("actions=conversations,new"), "{prompt}");
    real.stop();
}

/// `windows-agent-continue-latest` (the Windows job runs this test):
/// `brindle agent Fake -c` starts the agent
/// choosing, and it continues the first listed conversation, `c1`: ready,
/// one start, and no new conversation.
#[test]
fn an_agent_launched_to_continue_resumes_the_first_listed_conversation() {
    let Some(mut real) = RealAgents::configured(
        "ws-latest",
        |work| vec![chooser(&work.join("latest.jsonl"), work, &[("c1", Some("First")), ("c2", None)])],
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let record = real.core.work().join("latest.jsonl");
    real.w.launch_choosing("Fake", LaunchChoice::Last);
    real.until_ready();
    let asked = real.starts.take_agents();
    assert!(matches!(asked.as_slice(), [NewAgent::Choosing { launch: Some(LaunchChoice::Last), .. }]), "{asked:?}");
    assert_eq!(resumed(&record), [serde_json::json!("c1")], "the first listed wasn't continued");
    assert_eq!((recorded(&record, "initialize").len(), recorded(&record, "session/new").len()), (1, 0), "one start, no new conversation");
    real.stop();
}

/// `agent-conversations-cli`: `brindle agent Fake -c` whose agent lists no
/// conversation of the directory shows the choosing screen with that
/// reason and its Conversations… and New conversation; tab reaches
/// Conversations…, and New conversation starts one on the same agent.
#[test]
fn an_agent_launched_to_continue_with_none_listed_chooses_and_starts_a_new_one() {
    let Some(mut real) = RealAgents::configured(
        "ws-none",
        |work| {
            let mut steps = initialized(Some(&work.join("none.jsonl")), LISTS);
            steps.extend(["expect session/list".into(), listed(work, &[], None)]);
            steps.extend(["expect session/new".into(), r#"respond {"sessionId":"s9"}"#.into()]);
            vec![steps]
        },
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let record = real.core.work().join("none.jsonl");
    real.w.launch_choosing("Fake", LaunchChoice::Last);
    let reason = "reason=\"no earlier conversation in ";
    real.until("the reason", |w| w.line("prompt").is_some_and(|line| line.contains(reason)));
    assert!(real.w.agent_has("state=choosing"), "choosing: {}", real.w.agent_line());
    let prompt = real.w.line("prompt").unwrap_or_default();
    assert!(prompt.ends_with("actions=conversations,new"), "{prompt}");
    real.w.keys("tab");
    assert_eq!(real.w.focus(), "agent stop=conversations", "the first stop");
    real.w.keys("tab enter");
    real.until_ready();
    assert_eq!((recorded(&record, "session/new").len(), resumed(&record)), (1, Vec::new()), "New conversation started one");
    assert_eq!(recorded(&record, "initialize").len(), 1, "on the same agent");
    real.stop();
}

/// `agent-conversations-cli`: `brindle agent Fake -r` opens the list on
/// the zone, and a choice is taken in the tab: no split, no other tab, the
/// agent resuming it.
#[test]
fn an_agent_launched_to_resume_lists_and_takes_the_choice_in_its_tab() {
    let Some(mut real) = RealAgents::configured(
        "ws-resume",
        |work| vec![chooser(&work.join("resume.jsonl"), work, &[("c1", Some("First"))])],
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    let record = real.core.work().join("resume.jsonl");
    real.w.launch_choosing("Fake", LaunchChoice::List);
    real.until_listed_line("the list", |line| line.ends_with(LISTED));
    assert_eq!(real.w.list_rows(), ["First"]);
    real.w.action("picker_confirm");
    real.until_ready();
    assert_eq!((real.w.line("zones"), real.w.tabs()), (None, (2, Some(1))), "taken in the tab");
    let asked = real.starts.take_agents();
    assert!(matches!(asked.as_slice(), [NewAgent::Choosing { launch: Some(LaunchChoice::List), .. }]), "one start: {asked:?}");
    assert_eq!(resumed(&record), [serde_json::json!("c1")], "c1 wasn't resumed");
    assert_eq!(recorded(&record, "initialize").len(), 1, "one start for the list and the choice");
    real.stop();
}

/// `agent-conversations-cli`: escape from the list a `-r` launch opened
/// leaves the zone on the choosing screen, saying to choose; a quit then
/// ends its session, leaving nothing detached.
#[test]
fn escape_from_a_resume_launchs_list_leaves_it_choosing_and_a_quit_ends_it() {
    let Some(mut real) = RealAgents::configured(
        "ws-escape",
        |work| vec![chooser(&work.join("escape.jsonl"), work, &[("c1", Some("First"))])],
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    real.w.launch_choosing("Fake", LaunchChoice::List);
    real.until_listed_line("the list", |line| line.ends_with(LISTED));
    real.w.keys("escape");
    assert_eq!(real.w.conversations_line(), None, "the list stayed open");
    assert!(real.w.agent_has("state=choosing"), "choosing: {}", real.w.agent_line());
    let prompt = real.w.line("prompt").unwrap_or_default();
    assert!(prompt.contains("reason=\"choose a conversation, or start a new one\""), "{prompt}");
    real.until_listed("the choosing session", |listed| listed.len() == 1);

    real.w.ws.update_in(real.w.cx, |ws, window, cx| ws.quit(window, cx));
    real.w.settle();
    real.until_listed("the choosing session ended", <[SessionInfo]>::is_empty);
    real.stop();
}

// ---- the agent's options (e2e `C/agent_options.rs`, task 4.4) ----

/// What the dump shows once the agent's two commands are in.
const COMMANDS_IN: &str = "--- commands count=2";

/// `agentCapabilities` offering `session/resume`.
const RESUMES: &str = r#"{"sessionCapabilities":{"resume":{}}}"#;

/// v1's `modes`, in mode `current`: Default and Plan.
fn modes_in(current: &str) -> serde_json::Value {
    serde_json::json!({"currentModeId": current, "availableModes": [
        {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]})
}

/// The config options: a model select at `model` and a `fast` toggle `fast`.
fn config_options(model: &str, fast: bool) -> serde_json::Value {
    serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
         "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]},
        {"id": "fast", "name": "Fast", "category": "speed", "type": "boolean", "currentValue": fast}])
}

/// A `respond` step answering a set with the options at `model` and `fast`.
fn options_answer(model: &str, fast: bool) -> String {
    format!("respond {}", serde_json::json!({"configOptions": config_options(model, fast)}))
}

/// A `send` step of the agent's commands `compact` and `review`.
fn commands_step() -> String {
    let commands = ["compact", "review"].map(|name| serde_json::json!({"name": name, "description": format!("Runs {name}")}));
    update(&serde_json::json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}).to_string())
}

/// An agent recording in `record`, offering `capabilities`, that answers
/// `session/new` with the options in mode `default` (the model at Opus,
/// Fast off) and sends its two commands; the test adds the rest.
fn offering(record: &Path, capabilities: &str) -> Vec<String> {
    let answer = serde_json::json!({"sessionId": "s1", "modes": modes_in("default"), "configOptions": config_options("opus", false)});
    let mut steps = initialized(Some(record), capabilities);
    steps.extend(["expect session/new".into(), format!("respond {answer}"), commands_step()]);
    steps
}

/// The values of option `option` the agent recorded in `record` it was
/// asked to set, in order.
fn config_sets(record: &Path, option: &str) -> Vec<serde_json::Value> {
    let sets = recorded(record, "session/set_config_option").into_iter().filter(|params| params["configId"] == option);
    sets.map(|params| params["value"].clone()).collect()
}

/// The modes the agent recorded in `record` it was asked to set, in order.
fn mode_sets(record: &Path) -> Vec<serde_json::Value> {
    recorded(record, "session/set_mode").into_iter().map(|params| params["modeId"].clone()).collect()
}

/// The methods of the requests and notices the agent recorded in `record`,
/// in order.
fn methods(record: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(record).unwrap_or_default();
    let messages = text.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    messages.filter_map(|message| message["method"].as_str().map(str::to_string)).collect()
}

impl Window {
    /// The active zone's `--- option id="ID" …` line for option `id`, after
    /// its id.
    fn option_line(&mut self, id: &str) -> Option<String> {
        let prefix = format!("id={id:?} ");
        self.lines_of("option").into_iter().find_map(|line| line.strip_prefix(&prefix).map(str::to_string))
    }

    /// Whether option `id`'s line has `text`.
    fn option_has(&mut self, id: &str, text: &str) -> bool {
        self.option_line(id).is_some_and(|line| line.contains(text))
    }

    /// The active zone's notices in its conversation, each its entry's text
    /// after `notice `.
    fn zone_notices(&mut self) -> Vec<String> {
        let entries = self.lines_of("entry");
        let texts = entries.iter().map(|entry| entry.split_once(' ').map_or(entry.as_str(), |(_, text)| text));
        texts.filter_map(|text| text.strip_prefix("notice ")).map(str::to_string).collect()
    }

    /// Chooses Sonnet in the options palette, by its rows (Mode, Model,
    /// Fast): down to Model opens its choices, down to Sonnet sets it.
    fn choose_sonnet(&mut self) {
        self.action("agent_options");
        self.keys("down");
        self.action("picker_confirm");
        self.keys("down");
        self.action("picker_confirm");
    }
}

/// `agent-option-set`: the zone's three option lines; Agent Options lists
/// `Mode: Default`, `Model: Opus`, and `Fast: Off`, and choosing Sonnet
/// closes the palette and sends one `set_config_option` through the
/// client, the model at Opus until the agent answers; once it has, Sonnet,
/// and the agent's own `config_option_update` turns Fast on.
#[test]
fn an_option_chosen_in_the_palette_is_set_once_the_agent_answers() {
    let Some(mut real) = RealAgents::scripted("ws-option", FAKE_PROFILE, |work| {
        let mut steps = offering(&work.join("held.jsonl"), "{}");
        steps.extend([
            "expect session/set_config_option".into(),
            format!("wait-file {}", work.join("answer").display()),
            options_answer("sonnet", false),
            update(&serde_json::json!({"sessionUpdate": "config_option_update", "configOptions": config_options("sonnet", true)}).to_string()),
        ]);
        vec![steps]
    }) else {
        return;
    };
    let record = real.core.work().join("held.jsonl");
    real.w.launch_profile("Fake");
    real.until("the lists", |w| w.agent_has("state=ready") && w.dump().contains(COMMANDS_IN));
    real.until_ready();
    assert_eq!(real.w.option_line("mode").as_deref(), Some("category=mode kind=select current=\"default\" name=\"Mode\" choices=2"));
    assert_eq!(real.w.option_line("model").as_deref(), Some("category=model kind=select current=\"opus\" name=\"Model\" choices=2"));
    assert_eq!(real.w.option_line("fast").as_deref(), Some("category=other:speed kind=toggle current=off name=\"Fast\""));
    real.w.action("agent_options");
    assert_eq!(real.w.list_rows(), ["Mode: Default", "Model: Opus", "Fast: Off"], "the palette");
    real.w.keys("escape");

    real.w.choose_sonnet();
    assert_eq!(real.w.block("palette"), None, "the palette is still open");
    real.until("the set", |_| !config_sets(&record, "model").is_empty());
    assert_eq!(config_sets(&record, "model"), [serde_json::json!("sonnet")]);
    assert!(real.w.option_has("model", "current=\"opus\""), "before the answer: {:?}", real.w.option_line("model"));
    real.open("answer");
    real.until("the agent's answer and its own update", |w| w.option_has("model", "current=\"sonnet\"") && w.option_has("fast", "current=on"));
    real.stop();
}

/// `agent-option-refused`: a second set typed while the first is
/// unanswered is refused by the core, its reason on the window's notice
/// line, and never reaches the agent; in a second zone, the agent's own
/// refusal of a set is a `didn't change Model` notice in the conversation
/// with its words, the model still Opus.
#[test]
fn a_set_the_core_or_the_agent_refuses_says_why() {
    let Some(mut real) = RealAgents::scripted("ws-refused", FAKE_PROFILE, |work| {
        let mut held = offering(&work.join("held.jsonl"), "{}");
        held.extend(["expect session/set_config_option".into(), format!("wait-file {}", work.join("never").display())]);
        let mut refused = offering(&work.join("refused.jsonl"), "{}");
        refused.extend(["expect session/set_config_option".into(), r#"respond-error -32602 "model unavailable""#.into()]);
        vec![held, refused]
    }) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    real.w.launch_profile("Fake");
    real.until("the lists", |w| w.agent_has("state=ready") && w.dump().contains(COMMANDS_IN));
    real.until_ready();
    for command in ["/model sonnet", "/mode plan"] {
        real.w.send(command);
        real.w.keys("enter");
    }
    real.until("the refusal", |w| w.line("config").is_some_and(|line| line.contains("Mode wasn't changed")));
    let line = real.w.line("config").unwrap_or_default();
    assert!(line.contains("hasn't been answered yet"), "config line {line:?}");
    assert_eq!(config_sets(&work.join("held.jsonl"), "model"), [serde_json::json!("sonnet")], "the first set");
    assert_eq!(mode_sets(&work.join("held.jsonl")), Vec::<serde_json::Value>::new(), "the second set reached the agent");

    real.w.launch_profile("Fake");
    real.until("the second zone's lists", |w| w.agent_has("state=ready") && w.dump().contains(COMMANDS_IN));
    real.until_ready();
    real.w.send("/model sonnet");
    real.w.keys("enter");
    real.until("the agent's refusal", |w| w.zone_notices().iter().any(|notice| notice.contains("model unavailable")));
    let notices = real.w.zone_notices();
    assert!(notices.iter().any(|notice| notice.contains("didn't change Model") && notice.contains("model unavailable")), "{notices:?}");
    assert!(real.w.option_has("model", "current=\"opus\""), "{:?}", real.w.option_line("model"));
    real.stop();
}

/// `agent-option-set-back`: the user sets Sonnet in the options palette
/// and steps the mode to Plan; the agent exits, and Continue starts one,
/// through the client, that answers `session/resume` with its defaults:
/// the core sets the model, then the mode, back before the agent is ready
/// (its methods in that order), the zone shows Sonnet and Plan, the
/// conversation says both were set back, and the user's `Mode:` notice is
/// the only one.
#[test]
fn a_continued_agent_has_the_users_model_and_mode_set_back() {
    let Some(mut real) = RealAgents::configured(
        "ws-set-back",
        |work| {
            let mut first = offering(&work.join("one.jsonl"), RESUMES);
            first.extend(answers("Hello!"));
            first.extend(["expect session/set_config_option".into(), options_answer("sonnet", false)]);
            first.extend(["expect session/set_mode".into(), "respond {}".into()]);
            first.extend([format!("wait-file {}", work.join("exit").display()), "exit 1".into()]);
            let answer = serde_json::json!({"modes": modes_in("default"), "configOptions": config_options("opus", false)});
            let mut next = initialized(Some(&work.join("two.jsonl")), RESUMES);
            next.extend(["expect session/resume".into(), format!("respond {answer}"), commands_step()]);
            next.extend(["expect session/set_config_option".into(), options_answer("sonnet", false)]);
            next.extend(["expect session/set_mode".into(), "respond {}".into()]);
            vec![first, next]
        },
        |core, scripts| fake_on(core, &scripts[1], None),
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    real.w.launch_agent("Fake", "hi");
    real.until("the answered turn", |w| w.dump().contains(ANSWERED) && w.agent_has(ENDED));
    real.w.choose_sonnet();
    real.until("the model at Sonnet", |w| w.option_has("model", "current=\"sonnet\""));
    real.w.action("agent_next_mode");
    real.until("the mode at Plan", |w| w.option_has("mode", "current=\"plan\""));
    real.open("exit");
    real.until_agent("state=exited:1");
    real.w.action("agent_continue");
    real.until("the set-backs", |w| {
        w.agent_has("state=ready") && w.zone_notices().iter().any(|notice| notice.contains("it was set back to Plan"))
    });
    let (one, two) = (work.join("one.jsonl"), work.join("two.jsonl"));
    assert_eq!((config_sets(&one, "model"), mode_sets(&one)), (vec![serde_json::json!("sonnet")], vec![serde_json::json!("plan")]), "the user's sets");
    assert_eq!(methods(&two), ["initialize", "session/resume", "session/set_config_option", "session/set_mode"]);
    assert_eq!((config_sets(&two, "model"), mode_sets(&two)), (vec![serde_json::json!("sonnet")], vec![serde_json::json!("plan")]), "the set-backs");
    assert!(real.w.option_has("model", "current=\"sonnet\"") && real.w.option_has("mode", "current=\"plan\""), "the dump:\n{}", real.w.dump());
    let notices = real.w.zone_notices();
    for set_back in ["the agent didn't keep the conversation's Model; it was set back to Sonnet", "the agent didn't keep the conversation's Mode; it was set back to Plan"] {
        assert!(notices.iter().any(|notice| notice.contains(set_back)), "{set_back}: {notices:?}");
    }
    assert_eq!(notices.iter().filter(|notice| notice.contains("Mode: ")).count(), 1, "the user's mode notice alone: {notices:?}");
    real.stop();
}

// ---- attachments (e2e `C/attach.rs` and `C/images.rs`, task 4.4) ----

/// `agentCapabilities` taking embedded context, as every captured agent
/// does.
const EMBEDS: &str = r#"{"promptCapabilities":{"embeddedContext":true}}"#;

impl Window {
    /// Attach File… with `path` typed into its prompt and confirmed.
    fn attach_file(&mut self, path: &str) {
        self.action("agent_attach_file");
        self.send(path);
        self.action("picker_confirm");
    }

    /// The active zone's `--- draft` lines, after `draft `.
    fn drafts(&mut self) -> Vec<String> {
        self.lines_of("draft")
    }
}

/// `agent-attach-file`: Attach File… drafts each typed path as a link
/// (`a.rs`, then `b.rs`); backspace at the start of the empty prompt takes
/// the last, Clear Attachments every one; `sub/d.rs` is named `d.rs`;
/// escape from the path's prompt attaches nothing. Sent, the prompt keeps
/// the link, and the agent gets it, through the client and the core, as a
/// `resource_link` to the file in its session's directory.
#[test]
fn attached_files_are_links_the_agent_gets_in_its_directory() {
    let Some(mut real) = RealAgents::scripted("ws-attach", FAKE_PROFILE, |work| {
        let mut steps = ready_steps(Some(&work.join("file.jsonl")), EMBEDS);
        steps.extend(answers("Hello!"));
        vec![steps]
    }) else {
        return;
    };
    let record = real.core.work().join("file.jsonl");
    real.w.launch_profile("Fake");
    real.until_ready();
    real.w.attach_file("a.rs");
    assert_eq!(real.w.drafts(), [r#"index=0 kind=link path="a.rs" name="a.rs""#]);
    real.w.attach_file("b.rs");
    assert_eq!(real.w.drafts().get(1).map(String::as_str), Some(r#"index=1 kind=link path="b.rs" name="b.rs""#));
    real.w.keys("backspace");
    real.w.attach_file("c.rs");
    assert_eq!(real.w.drafts().get(1).map(String::as_str), Some(r#"index=1 kind=link path="c.rs" name="c.rs""#), "backspace took b.rs");
    real.w.action("agent_clear_attachments");
    real.w.attach_file("sub/d.rs");
    let only = r#"index=0 kind=link path="sub/d.rs" name="d.rs""#;
    assert_eq!(real.w.drafts(), [only], "Clear Attachments took both");
    real.w.action("agent_attach_file");
    real.w.send("nope.rs");
    real.w.keys("escape");
    assert_eq!(real.w.drafts(), [only], "escape attached");

    real.w.send("read it");
    real.w.keys("enter");
    real.until("the answer", |w| w.dump().contains(ANSWERED));
    assert!(real.w.lines_of("entry").contains(&"1 user attachments=1 \"read it\"".to_string()), "the dump:\n{}", real.w.dump());
    assert_eq!(real.w.lines_of("attached"), [format!("entry=1 {only}")]);
    let prompts = recorded(&record, "session/prompt");
    let [prompt] = prompts.as_slice() else { panic!("not one prompt: {prompts:?}") };
    let parts = prompt["prompt"].as_array().cloned().unwrap_or_default();
    let links: Vec<&serde_json::Value> = parts.iter().filter(|part| part["type"] == "resource_link").collect();
    let [link] = links.as_slice() else { panic!("not one link: {parts:?}") };
    let cwd = recorded(&record, "session/new")[0]["cwd"].as_str().expect("the session's directory").to_string();
    // A Windows directory's drive makes the URI's path (`file:///C:/…`).
    let slashed = cwd.replace('\\', "/");
    let expected = format!("file://{}{}/sub/d.rs", if slashed.starts_with('/') { "" } else { "/" }, slashed.trim_end_matches('/'));
    assert_eq!((link["uri"].as_str(), link["name"].as_str()), (Some(expected.as_str()), Some("d.rs")), "{link}");
    real.stop();
}

/// `len` bytes that are a PNG by their signature, the rest from `seed` (a
/// xorshift).
fn png(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let mut bytes: Vec<u8> = (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes
}

/// `agent-image-bounds`: files taken by the active agent zone as a drop
/// gives them (`Workspace::attach_file_to_active`, what `--attach-file`
/// calls): a PNG over 5 MiB is refused on the window's notice line with
/// nothing drafted; of three 3 MiB PNGs, the third, bringing the prompt's
/// images past 8 MiB, is refused, the two before kept; a TIFF, no image by
/// its bytes, is a link with its full path.
#[test]
fn an_image_past_the_bounds_is_refused_on_the_notice_line_and_a_tiff_is_a_link() {
    const MIB: usize = 1024 * 1024;
    let dir = crate::test_support::TempDir::new("ws-image-bounds");
    let file = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("the test's file");
        path
    };
    // Each run in a window of its own, as each was a launch: the notice
    // line joins the notices it shows.
    let zone = || {
        let mut f = FakeAgents::new(FAKE_PROFILE);
        f.w.launch_profile("Fake");
        f.feed(0, &[ready()]);
        f
    };
    let attach = |f: &mut FakeAgents, path: &Path| {
        f.w.ws.update(f.w.cx, |ws, cx| ws.attach_file_to_active(path, cx));
        f.w.settle_agents();
    };
    let mut f = zone();
    attach(&mut f, &file("big.png", &png(5 * MIB + 1, 1)));
    assert_eq!(f.w.drafts(), Vec::<String>::new(), "big: drafted");
    // The dump quotes the notice line's text.
    assert_eq!(f.w.line("config"), Some(format!("{:?}", "big.png is 5 MiB, and an attachment takes at most 5 MiB")));

    let mut f = zone();
    for (name, seed) in [("a.png", 2), ("b.png", 3), ("c.png", 4)] {
        attach(&mut f, &file(name, &png(3 * MIB, seed)));
    }
    let tiff = file("scan.tiff", b"II*\0\x08\0\0\0 a TIFF's header");
    attach(&mut f, &tiff);
    let drafts = f.w.drafts();
    assert_eq!(drafts.len(), 3, "{drafts:?}");
    assert!(drafts[0].starts_with(r#"index=0 kind=image type=png name="a.png""#), "{drafts:?}");
    assert!(drafts[1].starts_with(r#"index=1 kind=image type=png name="b.png""#), "{drafts:?}");
    assert_eq!(drafts[2], format!(r#"index=2 kind=link path={:?} name="scan.tiff""#, tiff.display().to_string()));
    assert_eq!(
        f.w.line("config"),
        Some(format!("{:?}", "c.png would bring the prompt's images to 9 MiB, and a prompt takes at most 8 MiB of images"))
    );
    assert!(f.calls(0).is_empty(), "nothing was sent before the prompt");
}

// ---- a terminal's output for an agent zone (e2e `D/attach.rs`, task 5.5) ----

/// The `Shell` profile and two agent profiles, `Alpha` and `Beta`.
const TWO_AGENTS: &str = "[[profiles]]\nname = \"Shell\"\n\n\
    [[profiles]]\nname = \"Alpha\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n\n\
    [[profiles]]\nname = \"Beta\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n";

/// The command `line` at a prompt marked as Brindle's bash script marks it
/// (OSC 133 `A`, `B`, `C`, and `D`), printing `output`, then the next
/// prompt.
fn marked(line: &str, output: &str) -> String {
    format!("\x1b]133;A\x07$ \x1b]133;B\x07{line}\r\n\x1b]133;C\x07{output}\x1b]133;D;0\x07\x1b]133;A\x07$ ")
}

/// What `echo out-$((40+2))` prints, marked.
fn out_42() -> String {
    marked("echo out-$((40+2))", "out-42\r\n")
}

/// The draft line of [`out_42`]'s output, named by its command line.
const OUT_42: &str = r#"index=0 kind=text name="echo out-$((40+2))" bytes=6 "out-42""#;

/// The notice line's text (the dump quotes it).
fn notice(text: &str) -> Option<String> {
    Some(format!("{text:?}"))
}

/// `terminal-to-agent-choose`: with two agent tabs, Send Last Command
/// Output to Agent in a terminal asks which, the most recently focused
/// first, the terminal's tab staying active; down and enter put the output
/// in Alpha's draft, named by its command line, and show Alpha's tab with
/// its prompt focused. With no agent zone, the notice line says so and the
/// terminal keeps focus.
#[test]
fn a_terminals_output_asks_which_agent_zone_and_goes_to_the_chosen_one() {
    let mut f = FakeAgents::new(TWO_AGENTS);
    f.w.launch_profile("Alpha");
    f.feed(0, &[ready()]);
    f.w.launch_profile("Beta");
    f.feed(1, &[ready()]);
    let mut sink = f.w.add_fed_tab();
    f.w.output(&mut sink, out_42().as_bytes());
    f.w.action("send_last_output_to_agent");
    let rows = f.w.palette_labels();
    assert!(rows.len() == 2 && rows[0].starts_with("Beta") && rows[1].starts_with("Alpha"), "the rows: {rows:?}");
    assert_eq!(f.w.tabs(), (4, Some(3)), "the terminal's tab stays active");
    f.w.keys("down enter");
    assert_eq!(f.w.block("palette"), None, "the palette stays open");
    assert_eq!(f.w.tabs(), (4, Some(1)), "Alpha's tab shown");
    assert_eq!(f.w.drafts(), [OUT_42], "Alpha's draft");
    assert_eq!(f.w.focus(), "agent stop=prompt");
    f.w.action("activate_tab_3");
    assert_eq!(f.w.drafts(), Vec::<String>::new(), "Beta's draft");

    let (mut w, mut sink) = Window::with_fed_tab(FAKE_PROFILE);
    w.output(&mut sink, out_42().as_bytes());
    w.action("send_last_output_to_agent");
    assert_eq!(w.line("config"), notice("no agent zone is open"));
    assert_eq!(w.focus(), "terminal");
}

/// The notice line when the last command's output left the scrollback.
const NOT_IN_SCROLLBACK: &str =
    "no command output to send: the last command's output has left the scrollback, or it printed nothing";

/// The notice line when the shell sends no prompt marks.
const NO_PROMPT_MARKS: &str = "no command output to send: the shell sends no prompt marks (no shell integration)";

/// `terminal-to-agent-nothing`: with no output to send, the notice line
/// says why and the terminal keeps focus, its tab active, and the agent
/// zone gets no draft: under 50 lines of scrollback a command's 200 lines
/// in one write leave it with the command's marks, and a shell without
/// integration sends no prompt mark.
#[test]
fn with_no_output_to_send_the_notice_says_why_and_the_agent_gets_nothing() {
    let flood: String = (1..=200).map(|n| format!("{n}\r\n")).chain(["seq-2\r\n".to_string()]).collect();
    let unmarked = "$ echo out-$((40+2))\r\nout-42\r\n$ ".to_string();
    for (scrollback, output, why) in [
        ("scrollback_lines = 50\n", marked("printf '%s\\n' $(seq 1 200) seq-$((1+1))", &flood), NOT_IN_SCROLLBACK),
        ("", unmarked, NO_PROMPT_MARKS),
    ] {
        let mut f = FakeAgents::new(&format!("{scrollback}{FAKE_PROFILE}"));
        f.w.launch_profile("Fake");
        f.feed(0, &[ready()]);
        let mut sink = f.w.add_fed_tab();
        f.w.output(&mut sink, output.as_bytes());
        f.w.action("send_last_output_to_agent");
        assert_eq!(f.w.line("config"), notice(why));
        assert_eq!((f.w.tabs(), f.w.focus()), ((3, Some(2)), "terminal".to_string()), "{why}");
        f.w.action("activate_tab_2");
        assert_eq!(f.w.drafts(), Vec::<String>::new(), "{why}: the agent's draft");
    }
}

/// `agent-attach-bounds`' refusals: a ninth Attach File… is refused on the
/// notice line, the eight kept; a terminal's output over 5 MiB (90,000
/// lines of 60 bytes, kept whole by the scrollback) is refused with its
/// size and the limit, the terminal keeping focus and the zone no draft.
/// (One under the limit going whole as a link to its kept file is
/// `agent::view::tests::real_core::attach`'s
/// `a_long_output_goes_as_a_link_to_its_kept_file`.)
#[test]
fn a_ninth_attachment_and_an_output_over_5_mib_are_refused_on_the_notice_line() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready()]);
    for n in 1..=9 {
        f.w.attach_file(&format!("f{n}.rs"));
    }
    assert_eq!(f.w.drafts().len(), 8, "{:?}", f.w.drafts());
    assert_eq!(f.w.line("config"), notice("a prompt takes at most 8 attachments"));

    let mut f = FakeAgents::new(&format!("scrollback_lines = 100000\n{FAKE_PROFILE}"));
    f.w.launch_profile("Fake");
    f.feed(0, &[ready()]);
    let mut sink = f.w.add_fed_tab();
    let zeros = format!("{:059}\r\n", 0).repeat(90_000);
    f.w.output(&mut sink, marked("yes $(printf '%059d' 0) | head -n 90000", &zeros).as_bytes());
    f.w.action("send_last_output_to_agent");
    let line = f.w.line("config").unwrap_or_default();
    assert!(
        line.starts_with("\"the output is ") && line.ends_with(" MiB, and an attachment takes at most 5 MiB\""),
        "the notice line: {line}"
    );
    assert_eq!((f.w.tabs(), f.w.focus()), ((3, Some(2)), "terminal".to_string()));
    f.w.action("activate_tab_2");
    assert_eq!(f.w.drafts(), Vec::<String>::new(), "the agent's draft");
}

// ---- splits of both kinds, beside an agent (e2e `E/mixed.rs`, task 6.3) ----

/// What the starts were asked for since the last take, each as its kind
/// and profile (`terminal Shell`, `agent Fake`). An agent's start is a
/// split's: a new conversation opened from the window, with no first
/// prompt.
fn split_starts(starts: &TestStarts) -> Vec<String> {
    let asked = starts.take_asked();
    asked
        .iter()
        .map(|start| match start {
            Asked::Terminal(terminal) => format!("terminal {}", terminal.profile.name),
            Asked::Agent(agent) => {
                assert!(matches!(agent, NewAgent::Spawn { opened: OpenedBy::Window, first: None, .. }), "{asked:?}");
                format!("agent {}", agent.profile().name)
            }
        })
        .collect()
}

/// `zones-split-kinds`: the four split keys, from a terminal's zone and
/// from an agent's, each split as its kind, the terminal splits with the
/// default profile (`Shell`) and the agent splits with the only agent
/// profile (`Fake`), the new zone active and one start asked for each; and
/// `split_zone_right`, the old name, splits an agent zone with a terminal
/// and starts no agent.
#[test]
fn the_split_keys_split_as_their_kind_from_a_terminal_zone_and_from_an_agent_zone() {
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    f.w.keys("ctrl-shift-e");
    f.w.action("focus_zone_left");
    f.w.keys("ctrl-shift-o");
    f.w.keys("ctrl-shift-alt-e");
    f.w.choose_home_directory();
    f.w.action("focus_zone_up");
    f.w.keys("ctrl-shift-alt-o");
    f.w.choose_home_directory();
    assert_eq!(f.w.line("zones").as_deref(), Some("count=5 active=5"), "from a terminal: the dump:\n{}", f.w.dump());
    assert_eq!(
        f.w.lines_of("zone"),
        [
            "id=1 rect=0,0,0.5,0.25 kind=terminal profile=\"Shell\"",
            "id=5 rect=0,0.25,0.5,0.25 kind=agent profile=\"Fake\" active",
            "id=3 rect=0,0.5,0.25,0.5 kind=terminal profile=\"Shell\"",
            "id=4 rect=0.25,0.5,0.25,0.5 kind=agent profile=\"Fake\"",
            "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Shell\"",
        ],
        "from a terminal"
    );
    assert_eq!(split_starts(&f.starts), ["terminal Shell", "terminal Shell", "agent Fake", "agent Fake"], "from a terminal");

    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    assert_one_fake_spawn(&f.starts.take_agents());
    f.feed(0, &[ready()]);
    f.w.keys("ctrl-shift-e");
    f.w.action("focus_zone_left");
    f.w.keys("ctrl-shift-o");
    f.w.action("focus_zone_up");
    f.w.keys("ctrl-shift-alt-e");
    f.w.choose_home_directory();
    f.w.action("focus_zone_left");
    f.w.keys("ctrl-shift-alt-o");
    f.w.choose_home_directory();
    assert_eq!(f.w.line("zones").as_deref(), Some("count=5 active=5"), "from an agent: the dump:\n{}", f.w.dump());
    assert_eq!(
        f.w.lines_of("zone"),
        [
            "id=1 rect=0,0,0.25,0.25 kind=agent profile=\"Fake\"",
            "id=5 rect=0,0.25,0.25,0.25 kind=agent profile=\"Fake\" active",
            "id=4 rect=0.25,0,0.25,0.5 kind=agent profile=\"Fake\"",
            "id=3 rect=0,0.5,0.5,0.5 kind=terminal profile=\"Shell\"",
            "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Shell\"",
        ],
        "from an agent"
    );
    assert_eq!(split_starts(&f.starts), ["terminal Shell", "terminal Shell", "agent Fake", "agent Fake"], "from an agent");

    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    assert_one_fake_spawn(&f.starts.take_agents());
    f.w.action("split_zone_right");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "split_zone_right: the dump:\n{}", f.w.dump());
    assert_eq!(
        f.w.lines_of("zone"),
        ["id=1 rect=0,0,0.5,1 kind=agent profile=\"Fake\"", "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Shell\" active"]
    );
    assert_eq!(split_starts(&f.starts), ["terminal Shell"], "split_zone_right started an agent");
    assert_eq!(f.w.focus(), "terminal", "the split's terminal has focus");
}

/// `Shell`, the default; `Fake` and `Fake2`, two agent profiles; and
/// `Work`, a second terminal profile.
const SPLIT_PROFILES: &str = "[[profiles]]\nname = \"Shell\"\n\n\
                              [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n\n\
                              [[profiles]]\nname = \"Fake2\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n\n\
                              [[profiles]]\nname = \"Work\"\ncommand = \"bash\"\nargs = [\"--norc\", \"--noprofile\"]\n";

/// `zones-split-ask`: with two agent profiles, Split Agent Right from a
/// terminal asks with a palette of both, in the config's order, focus in
/// it and nothing split yet; down and confirm split with `Fake2`, which
/// starts; escape splits nothing and gives focus back to the terminal.
/// Split Right With Profile… lists every profile, the default first, and
/// `Work` chosen there splits with a `Work` terminal. With no agent
/// profile, Split Agent Right splits nothing and says so on the config
/// line.
#[test]
fn a_split_of_a_kind_with_two_profiles_asks_which_and_one_with_none_says_so() {
    let mut f = FakeAgents::with_terminal_tab(SPLIT_PROFILES);
    f.w.keys("ctrl-shift-alt-e");
    let (header, rows) = f.w.palette_list().unwrap_or_else(|| panic!("no palette; the dump:\n{}", f.w.dump()));
    assert_eq!(header, "query=\"\" highlighted=0");
    let rows: Vec<(&str, &str)> = rows.iter().map(|row| row.split_once("  ").unwrap_or((row.as_str(), ""))).collect();
    assert!(
        rows.len() == 2 && rows[0].0 == "Fake" && rows[1].0 == "Fake2" && rows.iter().all(|(_, detail)| detail.starts_with("agent · ")),
        "the agent profiles' rows: {rows:?}"
    );
    assert_eq!(f.w.focus(), "palette");
    assert_eq!(f.w.line("zones"), None, "split before a choice");
    assert_eq!(split_starts(&f.starts), Vec::<String>::new(), "started before a choice");
    f.w.action("list_down");
    f.w.action("list_confirm");
    // The terminal's directory isn't known here, so the agent asks where
    // (`agents-directory-picker`); the home row starts it as before.
    assert!(f.w.dump().contains("--- palette directory profile=\"Fake2\""), "the dump:\n{}", f.w.dump());
    assert_eq!(f.w.line("zones"), None, "split before a directory");
    f.w.choose_home_directory();
    assert_eq!(f.w.block("palette"), None, "the palette is still open");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"));
    assert_eq!(
        f.w.lines_of("zone"),
        ["id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"", "id=2 rect=0.5,0,0.5,1 kind=agent profile=\"Fake2\" active"]
    );
    assert_eq!(split_starts(&f.starts), ["agent Fake2"]);

    let mut f = FakeAgents::with_terminal_tab(SPLIT_PROFILES);
    f.w.keys("ctrl-shift-alt-e");
    assert!(f.w.block("palette").is_some(), "no palette");
    f.w.keys("escape");
    assert_eq!(f.w.block("palette"), None, "the palette is still open");
    assert_eq!(f.w.line("zones"), None, "escape split the zone");
    assert_eq!(f.w.focus(), "terminal", "focus after escape");
    assert_eq!(split_starts(&f.starts), Vec::<String>::new(), "escape started a zone");

    let mut f = FakeAgents::with_terminal_tab(SPLIT_PROFILES);
    f.w.action("split_right_with_profile");
    let labels: Vec<String> = f.w.list_rows().iter().map(|row| super::label(row).to_string()).collect();
    assert_eq!(labels, ["Shell", "Fake", "Fake2", "Work"], "Split Right With Profile…'s rows");
    f.w.send("Work");
    f.w.action("list_confirm");
    assert_eq!(f.w.block("palette"), None, "the palette is still open");
    assert_eq!(
        f.w.lines_of("zone"),
        ["id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"", "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Work\" active"]
    );
    assert_eq!(split_starts(&f.starts), ["terminal Work"]);

    let mut f = FakeAgents::with_terminal_tab(super::SHELL);
    f.w.keys("ctrl-shift-alt-e");
    assert_eq!((f.w.line("zones"), f.w.block("palette")), (None, None), "split with no agent profile");
    let line = f.w.line("config");
    assert!(line.as_deref().is_some_and(|line| line.contains("no agent profile to split with")), "the config line: {line:?}");
    assert_eq!(split_starts(&f.starts), Vec::<String>::new());
}

/// `zones-split-directory`, the tab's shell and the agents real sessions
/// on one real core: an agent split of a shell that went to another
/// directory asks to start there, though the agent's profile sets `cwd`,
/// and the agent's `session/new` names it; an agent tab of that profile
/// starts in the profile's directory, and a terminal split of it asks to
/// start there too, where its shell prints that directory for `pwd -P`.
/// Linux reads a local session's directory from its process, as the case
/// ran.
#[cfg(target_os = "linux")]
#[test]
fn a_split_starts_in_its_zones_directory_whichever_their_kinds() {
    let dirs = |work: &Path| [work.join("shell dir"), work.join("profile dir")];
    let Some(mut real) = RealAgents::in_shells(
        "ws-split-dir",
        |work| vec![hello(Some(&work.join("beside.jsonl"))), hello(Some(&work.join("launched.jsonl")))],
        |core, scripts| {
            let [_, profile_dir] = dirs(core.work());
            format!(
                "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                 [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\ncwd = '{}'\n",
                core.fake_agent().display(),
                scripts[0].display(),
                profile_dir.display()
            )
        },
    ) else {
        return;
    };
    let work = real.core.work().to_path_buf();
    let [shell_dir, profile_dir] = dirs(&work).map(|dir| {
        std::fs::create_dir_all(&dir).expect("the directory");
        std::fs::canonicalize(&dir).expect("the directory")
    });
    // The launch's tab: the default profile's shell.
    let asked = real.starts.take_terminals();
    assert!(matches!(asked.as_slice(), [tab] if tab.profile.name == "Shell"), "{asked:?}");

    real.w.send(&format!("cd '{}'\r", shell_dir.display()));
    let shell = real.w.terminal();
    real.until("the shell went to its directory", |w| {
        shell.read_with(w.cx, |t, _| t.working_directory()).is_some_and(|dir| dir == shell_dir)
    });
    real.w.keys("ctrl-shift-alt-e");
    let asked = real.starts.take_agents();
    assert!(
        matches!(asked.as_slice(), [split @ NewAgent::Spawn { .. }] if split.profile().name == "Fake" && split.cwd() == Some(shell_dir.as_path())),
        "{asked:?}"
    );
    let beside = work.join("beside.jsonl");
    real.until("the split's session/new", |_| !recorded(&beside, "session/new").is_empty());
    assert_eq!(recorded(&beside, "session/new")[0]["cwd"].as_str(), Some(&*shell_dir.to_string_lossy()));

    real.w.launch_profile("Fake");
    assert_one_fake_spawn(&real.starts.take_agents());
    real.until_ready();
    let launched = work.join("launched.jsonl");
    real.until("the tab's session/new", |_| !recorded(&launched, "session/new").is_empty());
    assert_eq!(recorded(&launched, "session/new")[0]["cwd"].as_str(), Some(&*profile_dir.to_string_lossy()));
    real.w.keys("ctrl-shift-e");
    let asked = real.starts.take_terminals();
    assert!(
        matches!(asked.as_slice(), [split] if split.profile.name == "Shell" && split.dir() == Some(profile_dir.as_path())),
        "{asked:?}"
    );
    real.w.send("printf 'pwd-is:%s:\\n' \"$(pwd -P)\"\r");
    let want = format!("pwd-is:{}:", profile_dir.display());
    real.until("the split's shell printed its directory", |w| {
        let screen = w.terminal().read_with(w.cx, |t, _| t.screen_text());
        screen.lines().collect::<String>().contains(&want)
    });
    real.stop();
}

// ---- a terminal login's zone (e2e `agent-login-terminal`, `-fails`, and
// `-env`, and `zones-login-no-split`, task 6.3) ----

/// The agent's one login method, as `initialize` offers it: the agent's
/// own program run with `login`, setting `LOGIN_MODE` and asking for
/// `PATH`, which Brindle leaves out.
const TERMINAL_LOGIN: &str = r#"[{"id":"cli-login","name":"Log in from the terminal","type":"terminal","args":["login"],"env":{"LOGIN_MODE":"device","PATH":"/nowhere"}}]"#;

/// [`TERMINAL_LOGIN`]'s method as the agent's state needing a login
/// carries it.
fn needs_terminal_login() -> Event {
    use crate::agent::transcript::{LoginKind, LoginMethod};
    let env = [("LOGIN_MODE", "device"), ("PATH", "/nowhere")].map(|(name, value)| (name.to_string(), value.to_string()));
    let method = LoginMethod {
        id: "cli-login".into(),
        name: "Log in from the terminal".into(),
        description: None,
        kind: LoginKind::Terminal { args: vec!["login".into()], env: env.into() },
    };
    Event::Agent { state: AgentState::LoginRequired { message: "run fake login".into(), methods: vec![method] } }
}

/// [`TERMINAL_LOGIN`]'s `--- login` line before it is chosen: what it
/// runs with, what it sets, and what it leaves out.
const TERMINAL_CHOICE: &str =
    "choice method=\"cli-login\" kind=terminal \"Log in from the terminal\" args=\"login\" env=\"LOGIN_MODE=device\" dropped=\"PATH\"";

/// `Shell`, and `Fake`, an agent profile whose environment sets `KEPT`
/// and a `LOGIN_MODE` the login's replaces.
const LOGIN_PROFILES: &str = "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\n\
                              command = \"fake-acp\"\nargs = [\"--acp\"]\nenv = { KEPT = \"profile\", LOGIN_MODE = \"browser\" }\n";

/// The zone lines of an agent tab with its terminal login's zone open
/// right of it, active.
const BESIDE: [&str; 2] =
    ["id=1 rect=0,0,0.5,1 kind=agent profile=\"Fake\"", "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Fake\" active"];

impl FakeAgents {
    /// An agent tab of [`LOGIN_PROFILES`]' `Fake`, its zone in `directory`
    /// and its agent needing a login, whose terminal method is then chosen
    /// by keys: what the login zone's start asked for, and the sink the
    /// test ends its program with.
    fn terminal_login(directory: PathBuf) -> (Self, crate::zone_view::NewTerminal, crate::terminal::Sink) {
        let mut f = Self::linked(LOGIN_PROFILES, directory);
        f.w.launch_profile("Fake");
        assert_one_fake_spawn(&f.starts.take_agents());
        f.feed(0, &[needs_terminal_login()]);
        assert_eq!(f.w.lines_of("login"), [TERMINAL_CHOICE], "the dump:\n{}", f.w.dump());
        let login = f.choose_terminal_login();
        let mut sinks = f.starts.take_sinks();
        assert_eq!(sinks.len(), 1, "a fed terminal for the login zone");
        (f, login, sinks.remove(0))
    }

    /// The login row's terminal method chosen by keys, as the
    /// questionnaire takes it: what the login zone's start asked for.
    fn choose_terminal_login(&mut self) -> crate::zone_view::NewTerminal {
        self.w.keys("tab space tab enter");
        let asked = self.starts.take_terminals();
        let [login] = asked.as_slice() else { panic!("not one start: {asked:?}; the dump:\n{}", self.w.dump()) };
        login.clone()
    }

    /// The login zone's program ends with `code`, as its session reports.
    fn login_exits(&mut self, sink: &mut crate::terminal::Sink, code: i32) {
        use crate::server::SessionSink as _;
        sink.exited(Some(code));
        self.w.settle_agents();
    }
}

/// `agent-login-terminal-env`, and the login zone's start of
/// `agent-login-terminal`: the terminal method's choice says what it runs
/// with, sets and leaves out; chosen, it opens a terminal zone right of the
/// agent zone, active and focused, whose start runs the agent's profile's
/// program with `login`, in the agent's directory, with the profile's
/// environment and the method's `LOGIN_MODE` over it, and not its `PATH`.
/// The agent zone shows the login running, its prompt disabled. (That a
/// session gets exactly its request's environment is the terminal
/// server's `a_session_gets_exactly_the_requests_environment`.)
#[test]
fn a_terminal_login_runs_the_agents_program_beside_it_with_the_methods_variables() {
    let directory = std::env::temp_dir();
    let (mut f, login, _sink) = FakeAgents::terminal_login(directory.clone());
    assert_eq!((login.profile.name.as_str(), &login.host), ("Fake", &Host::Local), "{login:?}");
    assert_eq!(login.command, Some(("fake-acp".to_string(), vec!["--acp".to_string(), "login".to_string()])), "{login:?}");
    assert_eq!(login.dir(), Some(directory.as_path()), "the agent's directory");
    let config = f.w.cx.update(|_, cx| Workspace::settings(cx).clone());
    let request = login.spawn_request(&config, None);
    assert_eq!((request.command.as_deref(), request.args.as_slice()), (Some("fake-acp"), ["--acp".to_string(), "login".to_string()].as_slice()));
    assert_eq!(request.env.get("LOGIN_MODE").map(String::as_str), Some("device"), "{:?}", request.env);
    assert_eq!(request.env.get("KEPT").map(String::as_str), Some("profile"), "{:?}", request.env);
    assert_ne!(request.env.get("PATH").map(String::as_str), Some("/nowhere"), "{:?}", request.env);

    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", f.w.dump());
    assert_eq!(f.w.lines_of("zone"), BESIDE);
    assert_eq!(f.w.focus(), "terminal", "the login zone has focus");
    f.w.action("focus_zone_left");
    assert!(f.w.agent_has("state=login-required"), "the agent: {}", f.w.agent_line());
    assert_eq!(f.w.lines_of("login"), ["running method=\"cli-login\" \"Log in from the terminal\""]);
    let prompt = f.w.line("prompt").unwrap_or_default();
    assert!(prompt.split(' ').any(|field| field == "status=disabled"), "the prompt: {prompt}");
    assert!(f.calls(0).is_empty(), "nothing goes to the server");
}

/// `agent-login-terminal-fails`, and the end of `agent-login-terminal`
/// before its restart: the login program exiting 1 closes its zone, and
/// the agent, still needing a login, offers the method again saying so,
/// nothing sent (no `AGENT_LOGIN`, so no `authenticate`); chosen again and
/// exiting 0, its zone closes and the agent is started again with its
/// profile's command (`AGENT_RESTART`). (The restart through the client
/// and the core is
/// [`a_terminal_login_that_succeeds_restarts_the_agent_on_its_conversation`].)
#[test]
fn a_terminal_logins_exit_closes_its_zone_and_decides_what_follows() {
    let (mut f, _, mut sink) = FakeAgents::terminal_login(std::env::temp_dir());
    f.login_exits(&mut sink, 1);
    assert_eq!(f.w.line("zones"), None, "the login zone closed: the dump:\n{}", f.w.dump());
    assert!(f.w.agent_has("state=login-required"), "the agent: {}", f.w.agent_line());
    let refused = format!("{TERMINAL_CHOICE} refusal=\"the login program exited with status 1\"");
    assert_eq!(f.w.lines_of("login"), [refused]);
    assert!(f.calls(0).is_empty(), "sent after the exit");

    f.choose_terminal_login();
    let mut sinks = f.starts.take_sinks();
    assert_eq!(
        f.w.lines_of("zone"),
        [BESIDE[0], "id=3 rect=0.5,0,0.5,1 kind=terminal profile=\"Fake\" active"],
        "the login zone again"
    );
    f.login_exits(&mut sinks[0], 0);
    assert_eq!(f.w.line("zones"), None, "the login zone closed: the dump:\n{}", f.w.dump());
    let calls = f.calls(0);
    let [Call::Restart(request)] = calls.as_slice() else { panic!("not one restart: {calls:?}") };
    assert_eq!((request.command.as_str(), request.args.as_slice()), ("fake-acp", ["--acp".to_string()].as_slice()));
    assert!(f.w.agent_has("state=starting"), "the agent: {}", f.w.agent_line());
}

/// `zones-login-no-split` (the spec's "Login zone can't be split"), in the
/// zone the agent's terminal login opens: the four split keys and both
/// Split … With Profile… split nothing, start nothing and open no palette;
/// the two zones stay, the login zone a terminal with focus. (Its menu and
/// buttons, and the agent zone beside it still splitting, are
/// `zone_view`'s `a_terminal_logins_zone_splits_with_nothing`.)
#[test]
fn a_terminal_logins_zone_splits_with_nothing() {
    let (mut f, _, _sink) = FakeAgents::terminal_login(std::env::temp_dir());
    for key in ["ctrl-shift-e", "ctrl-shift-o", "ctrl-shift-alt-e", "ctrl-shift-alt-o"] {
        f.w.keys(key);
    }
    f.w.action("split_right_with_profile");
    f.w.action("split_down_with_profile");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", f.w.dump());
    assert_eq!(f.w.lines_of("zone"), BESIDE);
    assert_eq!(f.w.block("palette"), None, "a palette opened");
    assert_eq!(f.w.focus(), "terminal", "the login zone's focus");
    assert!(f.starts.take_asked().is_empty(), "a split started a zone");
}

/// `agent-login-terminal` over a real core: an agent whose prompt's turn
/// demands a login offers the terminal method; chosen, its zone opens
/// beside the agent's, and its program exiting 0 starts the agent again
/// through Brindle's client (the core's notice), which takes up the same
/// conversation with `session/resume`; the login zone is gone, a new
/// prompt is answered, and the earlier turns are kept.
#[test]
fn a_terminal_login_that_succeeds_restarts_the_agent_on_its_conversation() {
    let offering = |record: &Path| {
        let mut steps = vec![format!("record-all {}", record.display()), "expect initialize".to_string()];
        steps.push(format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{{"sessionCapabilities":{{"resume":{{}}}}}},"authMethods":{TERMINAL_LOGIN}}}"#
        ));
        steps
    };
    let Some(mut real) = RealAgents::configured(
        "ws-login-terminal",
        |work| {
            let mut first = offering(&work.join("first.jsonl"));
            first.extend(["expect session/new".into(), r#"respond {"sessionId":"s1"}"#.into()]);
            first.extend(answers("Hello!"));
            first.extend(["expect session/prompt".into(), r#"respond-error -32000 "session expired""#.into()]);
            let mut next = offering(&work.join("next.jsonl"));
            next.extend(["expect session/resume".into(), "respond {}".into()]);
            next.extend(answers("Again"));
            vec![first, next]
        },
        |core, scripts| fake_on(core, &scripts[1], None),
    ) else {
        return;
    };
    real.w.launch_agent("Fake", "one");
    assert_eq!(real.starts.take_agents().len(), 1, "the agent tab's start");
    real.until("the answer", |w| w.dump().contains(ANSWERED));
    real.w.send("two");
    real.w.keys("enter");
    real.until("the login's choice", |w| w.agent_has("state=login-required") && w.lines_of("login").iter().any(|l| l.starts_with("choice ")));
    real.w.keys("tab space tab enter");
    let asked = real.starts.take_terminals();
    assert!(matches!(asked.as_slice(), [login] if login.profile.name == "Fake"), "{asked:?}");
    assert_eq!(real.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", real.w.dump());
    let mut sinks = real.starts.take_sinks();
    {
        use crate::server::SessionSink as _;
        sinks[0].exited(Some(0));
    }
    real.until_ready();
    assert_eq!(real.w.line("zones"), None, "the login zone closed");
    let notice = "the agent is started again after its login";
    assert!(real.w.lines_of("entry").iter().any(|e| e.contains("notice ") && e.contains(notice)), "the dump:\n{}", real.w.dump());
    real.w.send("three");
    real.w.keys("enter");
    real.until("the answer after the login", |w| w.dump().contains("agent \"Again\""));
    let entries: Vec<String> = real
        .w
        .lines_of("entry")
        .iter()
        .map(|e| e.split_once(' ').map_or(e.clone(), |(_, rest)| rest.to_string()))
        .filter(|e| e.starts_with("user ") || e.starts_with("agent "))
        .collect();
    assert!(
        entries.starts_with(&["user \"one\"".into(), "agent \"Hello!\"".into(), "user \"two\"".into()])
            && entries.ends_with(&["user \"three\"".into(), "agent \"Again\"".into()]),
        "the conversation kept: {entries:?}"
    );
    let next = real.core.work().join("next.jsonl");
    let resumed = recorded(&next, "session/resume");
    assert_eq!(resumed.iter().map(|params| params["sessionId"].clone()).collect::<Vec<_>>(), [serde_json::json!("s1")]);
    let prompts = recorded(&next, "session/prompt");
    let texts: Vec<&str> = prompts.iter().filter_map(|prompt| prompt["prompt"][0]["text"].as_str()).collect();
    assert_eq!(texts, ["three"], "sent after the login");
    real.stop();
}

// ---- the directory palette (`agents-directory-picker`) ----

/// `configuration` "A window-wide action's key outside a terminal", from an
/// agent zone: `"ctrl-alt-n" = "new_tab"` opens a tab with focus in the zone's
/// prompt, where only a terminal's own bindings used to act.
#[test]
fn a_window_wide_actions_config_key_acts_from_an_agent_zones_prompt() {
    let mut f = FakeAgents::new(&format!("{FAKE_PROFILE}\n[keybindings]\n\"ctrl-alt-n\" = \"new_tab\"\n"));
    f.w.launch_agent("Fake", "hi");
    assert_eq!(f.w.focus(), "agent stop=prompt", "the zone's focus");
    let tabs = f.w.ws.read_with(f.w.cx, |ws, _| ws.tabs.len());
    f.w.keys("ctrl-alt-n");
    assert_eq!(f.w.ws.read_with(f.w.cx, |ws, _| ws.tabs.len()), tabs + 1, "ctrl-alt-n opened a tab from the prompt");
}

impl FakeAgents {
    /// Opens a tab of the agent profile `Fake` as a launch from the window
    /// does, with nothing answering a directory palette it opens.
    fn launch_fake(&mut self) {
        self.launch_named("Fake");
    }

    /// Opens the profile `name` as the window does, leaving any directory
    /// palette it asks with open.
    fn launch_named(&mut self, name: &str) {
        self.w.ws.update_in(self.w.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index(name).unwrap_or_else(|| panic!("no profile {name:?}"));
            ws.launch(LaunchRequest::profile(profile), window, cx);
        });
        self.w.settle();
    }

    /// The directory palette's rows' labels, in order.
    fn directory_labels(&mut self) -> Vec<String> {
        self.w.list_rows().iter().map(|row| super::label(row).to_string()).collect()
    }

    /// This machine's recent directories now.
    fn recent(&mut self) -> Vec<String> {
        self.recent_on(&Host::Local)
    }

    /// `host`'s recent directories now.
    fn recent_on(&mut self, host: &Host) -> Vec<String> {
        self.w.ws.read_with(self.w.cx, |_, cx| cx.global::<crate::session::RecentStore>().for_host(host).to_vec())
    }

    /// Records each of `dirs` as one an agent started in on `host`, the
    /// last the most recent.
    fn record_on(&mut self, host: &Host, dirs: &[&str]) {
        self.w.ws.update_in(self.w.cx, |_, _, cx| {
            for dir in dirs {
                crate::workspace::directory::record_dir(host, Path::new(dir), cx);
            }
        });
    }

    /// Opens the directory palette of the profile `Fake` with no turn for
    /// its lookup yet, which would wait for a remote that hasn't answered.
    fn open_directories(&mut self) {
        self.w.ws.update_in(self.w.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index("Fake").expect("the Fake profile");
            ws.launch(LaunchRequest::profile(profile), window, cx);
        });
    }

    /// Types `text` in the open palette's filter, as [`Self::open_directories`].
    fn type_unanswered(&mut self, text: &str) {
        self.w.ws.update_in(self.w.cx, |ws, window, cx| ws.send_to_active(text.as_bytes(), window, cx));
    }

    /// Types `text` a character at a time, as a person does, each a change
    /// of the filter's text.
    fn type_each(&mut self, text: &str) {
        for c in text.chars() {
            self.type_unanswered(&c.to_string());
        }
    }

    /// The directories the agents started since the last look were asked to
    /// start in.
    fn started_in(&mut self) -> Vec<PathBuf> {
        self.starts.take_agents().iter().map(|start| start.cwd().expect("a directory").to_path_buf()).collect()
    }

    /// Dispatches the action `name`, as [`Self::open_directories`].
    fn dispatch(&mut self, name: &str) {
        let action = crate::actions::action_by_name(name).unwrap_or_else(|| panic!("no action {name:?}"));
        self.w.cx.update(|window, cx| window.dispatch_action(action, cx));
    }

    /// The open palette's highlighted row's label.
    fn highlighted(&mut self) -> String {
        let (header, rows) = self.w.palette_list().expect("the palette is open");
        let at: usize = header.rsplit("highlighted=").next().and_then(|at| at.parse().ok()).expect("a highlighted row");
        super::label(&rows[at]).to_string()
    }
}

/// The home directory `path` of a POSIX host, as its terminal server says it.
fn posix_home(path: &str) -> Option<crate::server::HostHome> {
    crate::server::HostHome::parse(path, brindle_term_core::shell_integration::PathStyle::Posix)
}

/// An agent profile with no `cwd`, opened from a window that has a tab,
/// asks which directory first (decision 1): the palette is open with its
/// dump line, nothing is started and no tab was added; escape drops the
/// launch and gives focus back, still starting nothing.
#[test]
fn an_agent_profile_without_a_cwd_asks_its_directory_and_escape_starts_nothing() {
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    let tabs = f.w.tabs();
    f.launch_fake();
    let dump = f.w.dump();
    assert!(
        dump.contains("--- palette directory profile=\"Fake\" lookups="),
        "the directory palette's line; the dump:\n{dump}"
    );
    assert_eq!(f.w.focus(), "palette");
    assert_eq!(f.w.tabs(), tabs, "no tab before a choice");
    assert_eq!(f.starts.take_agents().len(), 0, "nothing started before a choice");
    let labels = f.directory_labels();
    assert_eq!(labels.last().map(String::as_str), Some("~"), "the home row is last: {labels:?}");

    f.w.action("picker_cancel");
    assert_eq!(f.w.block("palette"), None, "escape closes the palette");
    assert_eq!(f.w.tabs(), tabs, "and drops the launch");
    assert_eq!(f.starts.take_agents().len(), 0);
    assert_ne!(f.w.focus(), "palette", "focus is back in the tab");
}

/// The home row starts at home, named (`profiles-ask-directory` decision 4:
/// no directory would be the profile's `cwd` or the remote's), and records
/// nothing; a recent row that is there starts the agent in it, required,
/// records it first, and the tab opens.
#[test]
fn the_home_row_starts_at_home_and_a_recent_row_starts_there_and_is_kept() {
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    let tabs = f.w.tabs();
    f.launch_fake();
    f.w.choose_home_directory();
    let asked = f.starts.take_agents();
    let home = dirs::home_dir();
    assert!(matches!(asked.as_slice(), [start @ NewAgent::Spawn { .. }] if start.cwd() == home.as_deref()), "{asked:?}");
    assert_eq!(f.w.tabs().0, tabs.0 + 1, "the tab opened");
    assert_eq!(f.recent(), Vec::<String>::new(), "a start at home records nothing");

    // A directory that is there, recorded earlier.
    let there = std::fs::canonicalize(std::env::temp_dir()).expect("the temp directory");
    let text = there.to_str().expect("a UTF-8 temp directory").to_string();
    f.w.ws.update_in(f.w.cx, |_, _, cx| {
        let style = crate::terminal::process::LOCAL_PATH_STYLE;
        gpui::BorrowAppContext::update_global(cx, |store: &mut crate::session::RecentStore, _| {
            store.record(&Host::Local, &text, None, style)
        });
    });
    f.launch_fake();
    let labels = f.directory_labels();
    assert_eq!(labels.len(), 2, "the recent directory and home: {labels:?}");
    assert!(f.w.dump().contains("--- palette directory profile=\"Fake\""), "{}", f.w.dump());
    f.w.action("list_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Chosen { dir, host, .. }] = asked.as_slice() else { panic!("one chosen start: {asked:?}") };
    assert_eq!((std::fs::canonicalize(dir).ok(), host), (Some(there.clone()), &Host::Local));
    assert_eq!(f.w.tabs().0, tabs.0 + 2, "the second tab opened");
    assert_eq!(f.recent().len(), 1, "the directory is kept once, first: {:?}", f.recent());
}

/// A config whose agent profile `Fake` runs on the remote `name`, an SSH
/// host nothing reaches.
fn fake_on_remote(name: &str) -> String {
    format!("{FAKE_PROFILE}remote = \"{name}\"\n\n[remotes.{name}]\ntype = \"ssh\"\nhost = \"{name}.invalid\"\n")
}

/// The host the config's profile `Fake` runs on.
fn fakes_host(cx: &gpui::App) -> Host {
    let config = Workspace::settings(cx);
    Host::of(config, config.profile("Fake").expect("the Fake profile")).expect("its host")
}

/// `agents-remote-home-paths` 4.2, the scenarios "Learned while the palette
/// is open" and "One directory recorded two ways": the palette for a remote
/// opens before the remote answers, listing its directories as they were
/// recorded; the lookup's answer brings the home directory, and the rows
/// read `~/…`, one directory's two rows one, the highlighted one still
/// highlighted. Enter starts the agent in the full path, and the next
/// palette has them at once.
#[test]
fn a_remotes_home_learned_from_the_lookup_shows_in_the_open_palette() {
    let mut f = FakeAgents::with_terminal_tab(&fake_on_remote("learns-home"));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let remote = FakeRemote::at(&host);
    f.record_on(&host, &["/srv/app", "/home/u/src/api", "~/src/api", "/home/u/notes"]);
    // Opened and moved down in, with no turn for the lookup yet.
    f.open_directories();
    assert_eq!(f.directory_labels(), ["/home/u/notes", "~/src/api", "/home/u/src/api", "/srv/app", "~"], "before it answers");
    f.dispatch("list_down");
    f.dispatch("list_down");
    assert_eq!(f.highlighted(), "/home/u/src/api");

    let _far = remote.answers(Some("/home/u"), |asked| Dirs {
        checked: asked.check.iter().map(|dir| Some(dir.replace('~', "/home/u"))).collect(),
        ..Default::default()
    });
    f.w.settle();
    assert_eq!(f.directory_labels(), ["~/notes", "~/src/api", "/srv/app", "~"]);
    assert_eq!(f.highlighted(), "~/src/api", "still that directory");
    f.w.action("list_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Chosen { dir, .. }] = asked.as_slice() else { panic!("one chosen start: {asked:?}") };
    assert_eq!(dir, Path::new("/home/u/src/api"));
    assert_eq!(f.recent_on(&host), ["/home/u/src/api", "/home/u/notes", "/srv/app"], "recorded once");

    f.open_directories();
    assert_eq!(f.directory_labels(), ["~/src/api", "~/notes", "/srv/app", "~"], "known as the next one opens");
}

/// `agents-remote-home-paths` decision 5: the home learned while the
/// palette is open never makes enter, pressed right after, start anywhere
/// but where the highlighted row said, whatever is typed: nothing, a plain
/// word (one only the full path has too), a full path, and one from home.
#[test]
fn enter_right_after_a_home_is_learned_starts_where_the_highlight_was() {
    // The remote's name, the text, the recent directory, whose row is
    // highlighted (moved to from a typed directory's own), and that row
    // before and after.
    let cases = [
        ("learns-none", "", "/home/u/src/api", "/home/u/src/api", "~/src/api"),
        ("learns-word", "api", "/home/u/src/api", "/home/u/src/api", "~/src/api"),
        ("learns-lost", "home", "/home/u/src/api", "/home/u/src/api", "/home/u/src/api"),
        ("learns-full", "/home/u", "/home/u/src/api", "/home/u/src/api", "/home/u/src/api"),
        ("learns-tilde", "~/src", "~/src/api", "~/src/api", "~/src/api"),
    ];
    for (name, text, dir, before, after) in cases {
        let mut f = FakeAgents::with_terminal_tab(&fake_on_remote(name));
        let host = f.w.cx.update(|_, cx| fakes_host(cx));
        let remote = FakeRemote::at(&host);
        f.record_on(&host, &[dir]);
        f.open_directories();
        f.type_unanswered(text);
        if text.starts_with(['/', '~']) {
            assert_eq!(f.highlighted(), text, "the typed directory's own row");
            f.dispatch("list_down");
        }
        assert_eq!(f.highlighted(), before, "{text:?} typed");
        let _far = remote.answers(Some("/home/u"), there_but("", &[]));
        f.w.settle();
        assert_eq!(f.highlighted(), after, "{text:?} typed, the home learned");
        f.w.action("list_confirm");
        let asked = f.starts.take_agents();
        let [NewAgent::Chosen { dir: started, .. }] = asked.as_slice() else { panic!("one chosen start: {asked:?}") };
        assert_eq!(started, Path::new(dir), "{text:?} typed");
    }
}

/// A remote's answer to a lookup: every directory asked is there, `~` its
/// home `/home/u`, but the typed path `missing`; the typed path's folders
/// are `names`.
fn there_but(missing: &'static str, names: &'static [&'static str]) -> impl Fn(&FindDirs) -> Dirs + Send + 'static {
    move |asked| Dirs {
        checked: asked.check.iter().map(|dir| Some(dir.replace('~', "/home/u"))).collect(),
        complete: asked.complete.clone().map(|path| DirCompletion {
            dir: (path != missing).then(|| path.trim_end_matches('/').replace('~', "/home/u")),
            names: names.iter().map(|name| name.to_string()).collect(),
            path,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// `agents-remote-home-paths` decision 8, on this machine: text that names
/// a directory, from home or in full, with a trailing separator or not,
/// highlights that directory's own row and not a recent one in it, and
/// enter starts there, before the host has said it is one.
#[test]
fn enter_on_a_typed_directory_starts_there_on_this_machine() {
    let home = dirs::home_dir().expect("a home directory");
    let (src, api) = (home.join("src"), home.join("src").join("api"));
    let full = src.to_str().expect("a UTF-8 home directory").to_string();
    let sep = std::path::MAIN_SEPARATOR;
    for text in ["~/src".to_string(), "~/src/".to_string(), full.clone(), format!("{full}{sep}")] {
        let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
        f.record_on(&Host::Local, &[api.to_str().expect("a UTF-8 home directory")]);
        f.open_directories();
        f.type_each(&text);
        assert_eq!(f.highlighted(), text);
        f.dispatch("list_confirm");
        assert_eq!(f.started_in(), [src.as_path()], "{text:?} typed");
    }

    // Home typed is the home row's choice, which isn't recorded.
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    f.record_on(&Host::Local, &[api.to_str().expect("a UTF-8 home directory")]);
    let recent = f.recent();
    f.open_directories();
    f.type_each("~");
    f.dispatch("list_confirm");
    assert_eq!((f.started_in(), f.recent()), (vec![home], recent));
}

/// `agents-remote-home-paths` decision 8, on a remote: as on this machine,
/// before it has answered (its home not known, then remembered) and after,
/// its answer bringing the home and the typed directory's folders.
#[test]
fn enter_on_a_typed_directory_starts_there_on_a_remote() {
    // The remote's name, the text, the recent directory in it, and where
    // the agent starts.
    let cases = [
        ("typed-tilde", "~/src", "~/src/api", "~/src"),
        ("typed-tilde-sep", "~/src/", "~/src/api", "~/src"),
        ("typed-full", "/home/u/src", "/home/u/src/api", "/home/u/src"),
        ("typed-full-sep", "/home/u/src/", "~/src/api", "/home/u/src"),
        ("typed-elsewhere", "/srv", "/srv/app", "/srv"),
    ];
    for (name, text, recent, start) in cases {
        let mut f = FakeAgents::with_terminal_tab(&fake_on_remote(name));
        let host = f.w.cx.update(|_, cx| fakes_host(cx));
        let remote = FakeRemote::at(&host);
        f.record_on(&host, &[recent]);
        f.open_directories();
        f.type_each(text);
        assert_eq!(f.highlighted(), text, "not answered");
        f.dispatch("list_confirm");
        assert_eq!(f.started_in(), [Path::new(start)], "{text:?} typed, not answered");

        f.record_on(&host, &[recent]);
        f.open_directories();
        f.type_each(text);
        let _far = remote.answers(Some("/home/u"), there_but("", &["api", "src"]));
        f.w.settle();
        assert_eq!(f.highlighted(), text, "answered, the home learned");
        assert!(f.w.dump().contains("typed=dir"), "{}", f.w.dump());
        f.w.action("list_confirm");
        assert_eq!(f.started_in(), [Path::new(start)], "{text:?} typed, answered");

        // The home known as the palette opens.
        f.record_on(&host, &[recent]);
        f.open_directories();
        f.type_each(text);
        assert_eq!(f.highlighted(), text, "the home known");
        f.dispatch("list_confirm");
        assert_eq!(f.started_in(), [Path::new(start)], "{text:?} typed, the home known");
    }
}

/// `agents-remote-home-paths` decision 8: a typed directory the host says
/// isn't there stays highlighted, so enter does nothing rather than start in
/// a recent one the text matches too.
#[test]
fn a_typed_directory_that_isnt_there_stays_highlighted_and_starts_nothing() {
    let mut f = FakeAgents::with_terminal_tab(&fake_on_remote("typed-missing"));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let _far = FakeRemote::at(&host).answers(Some("/home/u"), there_but("~/sr", &["src"]));
    f.record_on(&host, &["~/src/api"]);
    f.launch_fake();
    f.type_each("~/sr");
    f.w.settle();
    assert_eq!(f.w.list_rows()[..2], ["~/sr  not found", "~/src"]);
    assert_eq!(f.highlighted(), "~/sr");
    f.w.action("list_confirm");
    assert_eq!(f.started_in(), Vec::<PathBuf>::new());
    assert_eq!(f.w.focus(), "palette", "still open");
}

/// `agents-remote-home-paths` decision 8: the highlight moved with the
/// arrows before the text names a directory goes to that directory's row;
/// moved after, it stays where it was put while the host's answer brings the
/// home and folders, and the next change of the text starts over.
#[test]
fn a_moved_highlight_stays_until_the_text_changes() {
    let mut f = FakeAgents::with_terminal_tab(&fake_on_remote("typed-moved"));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let remote = FakeRemote::at(&host);
    f.record_on(&host, &["/home/u/src/web", "~/src/web", "~/src/api"]);
    f.open_directories();
    f.dispatch("list_down");
    assert_eq!(f.highlighted(), "~/src/web", "moved before");
    f.type_each("~/src");
    assert_eq!(f.highlighted(), "~/src");
    f.dispatch("list_down");
    f.dispatch("list_down");
    assert_eq!(f.highlighted(), "~/src/web", "moved after");

    let _far = remote.answers(Some("/home/u"), there_but("", &["src", "src2"]));
    f.w.settle();
    assert_eq!(f.directory_labels()[..4], ["~/src", "~/src2", "~/src/api", "~/src/web"], "a folder arrived");
    assert_eq!(f.highlighted(), "~/src/web", "it is still where it was put");
    f.type_each("/");
    assert_eq!(f.highlighted(), "~/src/", "the text changed");
    f.w.settle();
    f.w.action("list_down");
    assert_eq!(f.highlighted(), "~/src/src", "the first folder listed, moved to");
    f.w.action("picker_complete");
    assert_eq!(f.highlighted(), "~/src/src/", "tab changes the text too");
}

/// `agents-remote-home-paths` decision 8 leaves a plain word alone: it
/// filters, the first row it matches highlighted after each change and kept
/// as the host answers.
#[test]
fn a_plain_word_still_highlights_the_first_match() {
    let mut f = FakeAgents::with_terminal_tab(&fake_on_remote("typed-word"));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let remote = FakeRemote::at(&host);
    f.record_on(&host, &["/srv/api", "~/notes", "~/src/api"]);
    f.open_directories();
    f.type_each("ap");
    assert_eq!(f.highlighted(), "~/src/api");
    f.dispatch("list_down");
    assert_eq!(f.highlighted(), "/srv/api", "moved");
    let _far = remote.answers(Some("/home/u"), there_but("", &[]));
    f.w.settle();
    assert_eq!(f.highlighted(), "/srv/api", "kept as it answers");
    f.type_each("i");
    assert_eq!(f.highlighted(), "~/src/api", "the first match again");
    f.w.action("list_confirm");
    assert_eq!(f.started_in(), [Path::new("~/src/api")]);
}

/// `agents-remote-home-paths` decision 4: a directory typed with `~` on a
/// remote is what every start from it asks for, and what is saved, as it
/// was typed: the agent, a conversations chooser, a split, a tab that
/// follows the zone, the session and the recent directories. The host's stated home (here `/home/u`) isn't
/// written into it: its agents run under another `HOME` (`/data/u`).
#[test]
fn a_directory_typed_from_a_remotes_home_starts_and_is_saved_as_typed() {
    let follows = "[[profiles]]\nname = \"Follows\"\ntype = \"agent\"\ncommand = \"fake-acp\"\nask_cwd = false\nremote = \"other-home\"\n";
    let toml = format!("{}\n{follows}", fake_on_remote("other-home"));
    let mut f = FakeAgents::making(&toml, |asked, cx| {
        Zone::linked_on(&fakes_host(cx), asked.profile(), asked.first().cloned(), asked.cwd().map(Path::to_path_buf), cx)
    });
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let _far = FakeRemote::at(&host).answers(Some("/home/u"), |asked| Dirs {
        complete: asked.complete.clone().map(|path| DirCompletion {
            dir: Some(path.replace('~', "/home/u")),
            path,
            ..Default::default()
        }),
        ..Default::default()
    });
    let directories = |starts: Vec<NewAgent>| -> Vec<String> {
        starts.iter().map(|start| start.cwd().expect("a directory").to_string_lossy().into_owned()).collect()
    };
    f.launch_fake();
    f.w.send("~/src/api");
    assert_eq!(f.w.list_rows()[0], "~/src/api  directory");
    f.w.action("list_confirm");
    assert_eq!(directories(f.starts.take_agents()), ["~/src/api"], "the agent");
    assert_eq!(f.recent_on(&host), ["~/src/api"]);

    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    let Event::Conversation { conversation } = conversation(None, Continuation::Neither) else { unreachable!("a conversation") };
    let there = Event::Conversation { conversation: Conversation { cwd: "/data/u/src/api".into(), ..conversation } };
    *f.zones.borrow()[0].home.borrow_mut() = posix_home("/home/u");
    f.feed(0, &[there, ready(), exited]);
    f.w.action("agent_conversations");
    assert_eq!(directories(f.starts.take_agents()), ["~/src/api"], "the chooser of a stopped zone");
    let line = f.w.conversations_line().expect("the conversations palette");
    assert!(line.contains("dir=\"~/src/api\""), "{line}");
    f.w.keys("escape");

    f.w.action("split_agent_right");
    assert_eq!(directories(f.starts.take_agents()), ["~/src/api"], "a split");
    let ws = f.w.ws.clone();
    let recorded = f.w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx));
    let text = crate::session::State::new(vec![recorded]).to_text().expect("the state's text");
    assert!(text.contains("cwd = \"~/src/api\"") && !text.contains("/home/u"), "saved:\n{text}");
    f.launch_named("Follows");
    assert_eq!(directories(f.starts.take_agents()), ["~/src/api"], "a tab that follows the zone");
}

/// `agents-remote-home-paths` decision 4: a conversation listed by the agent
/// of a zone started in `~/src` on a remote is continued in that agent's own
/// directory in full, the one ACP ties it to, in a new tab and in a stopped
/// zone alike: a terminal server gives the agent a conversation's directory
/// as it is sent, its `~` included.
#[test]
fn a_listed_conversation_continues_in_its_listers_full_directory() {
    let mut f = FakeAgents::making(&fake_on_remote("continues-full"), |asked, cx| {
        Zone::linked_on(&fakes_host(cx), asked.profile(), asked.first().cloned(), Some(PathBuf::from("~/src")), cx)
    });
    let Event::Conversation { conversation } = conversation(None, Continuation::Resume) else { unreachable!("a conversation") };
    let there = |id: &str| Event::Conversation {
        conversation: Conversation { id: id.into(), cwd: "/data/u/src".into(), ..conversation.clone() },
    };
    f.w.launch_agent("Fake", "hi");
    *f.zones.borrow()[0].home.borrow_mut() = posix_home("/home/u");
    f.feed(0, &[there("s1"), ready()]);
    f.starts.take_agents();
    let pick = |f: &mut FakeAgents| {
        f.w.action("agent_conversations");
        assert_eq!(f.started_in(), Vec::<PathBuf>::new(), "the first zone's agent lists");
        let request = f.last_request(0);
        f.list(0, request, &[("s7", "An earlier one")]);
        f.w.action("picker_confirm");
    };
    pick(&mut f);
    assert_eq!(f.w.list_rows(), ["Split Right", "Split Down", "New Tab"], "a running agent asks where");
    f.w.action("list_last");
    f.w.action("picker_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Continuing { cwd, conversation, .. }] = asked.as_slice() else { panic!("not one continue: {asked:?}") };
    assert_eq!((cwd.as_deref(), conversation.as_str()), (Some(Path::new("/data/u/src")), "s7"), "in a new tab");

    // The new tab's zone never had a conversation of its own to say where.
    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    f.feed(1, &[exited]);
    pick(&mut f);
    f.w.settle_agents();
    let starts = f.zones.borrow()[1].take_starts();
    let [crate::agent::test_support::Start::Spawn(request)] = starts.as_slice() else { panic!("one new session: {starts:?}") };
    let continued = request.conversation.as_ref().expect("a continue");
    assert_eq!((continued.id.as_str(), continued.cwd.as_str()), ("s7", "/data/u/src"), "in the stopped zone");
}

/// `agents-remote-home-paths` decision 4: the home remembered from an
/// earlier connection may have gone stale. A recent directory written with
/// `~`, chosen before the remote answers, starts as it is written, and the
/// list keeps each as it is.
#[test]
fn a_remembered_home_gone_stale_starts_nothing_elsewhere() {
    let mut f = FakeAgents::with_terminal_tab(&fake_on_remote("stale-home"));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let _remote = FakeRemote::at(&host);
    f.w.cx.update(|_, cx| crate::server::homes::HostHomes::learn(&host, posix_home("/home/old"), cx));
    f.record_on(&host, &["~/notes", "/home/old/src", "~/src/api"]);
    f.open_directories();
    assert_eq!(f.directory_labels(), ["~/src/api", "~/src", "~/notes", "~"]);
    f.dispatch("list_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Chosen { dir, .. }] = asked.as_slice() else { panic!("one chosen start: {asked:?}") };
    assert_eq!(dir, Path::new("~/src/api"));
    assert_eq!(f.recent_on(&host), ["~/src/api", "/home/old/src", "~/notes"]);
}

/// `agents-remote-home-paths` 4.3: the conversations palette asked from a
/// zone on a remote names its directory as it is known, and from the
/// remote's home once the remote says it.
#[test]
fn the_conversations_palette_names_a_remotes_directory_from_its_home() {
    let mut f = FakeAgents::making(&fake_on_remote("lists-home"), |asked, cx| {
        let (host, dir) = (fakes_host(cx), PathBuf::from("/home/u/src/api"));
        Zone::linked_on(&host, asked.profile(), asked.first().cloned(), Some(dir), cx)
    });
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready()]);
    f.w.action("agent_conversations");
    let line = f.w.conversations_line().expect("the conversations palette");
    assert!(line.contains("dir=\"/home/u/src/api\""), "{line}");
    *f.zones.borrow()[0].home.borrow_mut() =
        crate::server::HostHome::parse("/home/u", brindle_term_core::shell_integration::PathStyle::Posix);
    f.feed(0, &[added(1, user("hi"))]);
    let line = f.w.conversations_line().expect("still open");
    assert!(line.contains("dir=\"~/src/api\""), "{line}");
}

/// The temp directory as a person writes it: on Windows `canonicalize`
/// gives the verbatim `\\?\C:\…`, which nobody types, so `dunce` drops the
/// `\\?\` (as `server::exe_paths` does) and the test uses a path a
/// directory palette takes and a shell shows.
fn plain_canonical(dir: impl AsRef<Path>) -> PathBuf {
    dunce::canonicalize(dir).expect("the directory")
}

/// The directory palette opened for a list and its question: a directory
/// the palette's `dump` line names, with no agent started and no list shown.
fn asks_for_a_list(f: &mut FakeAgents, tabs: (usize, Option<usize>)) {
    let dump = f.w.dump();
    assert!(dump.contains("--- palette directory profile=\"Fake\""), "the directory palette's line; the dump:\n{dump}");
    assert_eq!(f.w.conversations_line(), None, "something was listed");
    assert_eq!(f.starts.take_agents().len(), 0, "an agent was started before a choice");
    assert_eq!(f.w.focus(), "palette");
    assert_eq!(f.w.tabs(), tabs, "a tab was opened");
}

/// `agents-resume-asks-directory` 3.2: Continue Agent Conversation… for an
/// agent profile that asks for its directory (no `cwd`, no `ask_cwd`) opens
/// the directory palette first, starting nothing and listing nothing;
/// escape closes it, starts nothing, and gives focus back; a recent row
/// lists that directory, the agent that lists asked to start there as
/// chosen; the home row lists home, named, as a new agent's is.
#[test]
fn continue_agent_conversation_asks_its_directory_first_and_lists_the_one_chosen() {
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    let tabs = f.w.tabs();
    let there = plain_canonical(std::env::temp_dir());
    let text = there.to_str().expect("a UTF-8 temp directory").to_string();
    f.record_on(&Host::Local, &[&text]);
    let recent = f.recent();

    f.w.action("agent_continue_conversation");
    asks_for_a_list(&mut f, tabs);
    // The command's own key closes its question, as it closes its list.
    f.w.action("agent_continue_conversation");
    assert_eq!(f.w.block("palette"), None, "the key closes the directory question");
    assert_eq!(f.starts.take_agents().len(), 0);
    f.w.action("agent_continue_conversation");
    asks_for_a_list(&mut f, tabs);
    f.w.action("picker_cancel");
    assert_eq!(f.w.block("palette"), None, "escape closes the palette");
    assert_eq!(f.w.conversations_line(), None, "escape lists nothing");
    assert_eq!(f.starts.take_agents().len(), 0, "escape starts nothing");
    assert_ne!(f.w.focus(), "palette", "focus is back in the tab");
    assert_eq!((f.w.tabs(), f.recent()), (tabs, recent.clone()));

    f.w.action("agent_continue_conversation");
    f.w.action("list_confirm");
    let line = f.w.conversations_line().expect("the conversations palette");
    assert!(line.starts_with("profile=\"Fake\" dir="), "the profile and the directory: {line}");
    let asked = f.starts.take_agents();
    let [NewAgent::Choosing { cwd: crate::agent::spawn::ChoosingDir::Chosen(dir), launch: None, .. }] = asked.as_slice() else {
        panic!("one chooser in the chosen directory: {asked:?}")
    };
    assert_eq!(dunce::canonicalize(dir).ok(), Some(there), "the directory chosen");
    assert_eq!(f.w.tabs(), tabs, "listing opens no tab");

    // The home row lists home, as a start asks for it, and is no recent one.
    f.w.keys("escape");
    f.w.action("agent_continue_conversation");
    f.w.choose_home_directory();
    assert!(f.w.conversations_line().is_some(), "the home directory's list");
    let asked = f.starts.take_agents();
    let home = dirs::home_dir();
    let [NewAgent::Choosing { cwd: crate::agent::spawn::ChoosingDir::Asked(dir), .. }] = asked.as_slice() else {
        panic!("one chooser, not a chosen directory: {asked:?}")
    };
    assert_eq!(dir, &home, "home, named");
    assert_eq!(f.recent(), recent, "home is no recent directory");
}

/// `agents-resume-asks-directory` 3.2: the profile question comes first when
/// there are two, the directory question after it; a profile that sets
/// `ask_cwd = false`, or a `cwd`, lists at once, and an agent zone's own
/// Agent Conversations… never asks, whatever its profile says.
#[test]
fn the_directory_question_follows_the_profile_question_and_only_a_profile_that_asks_gets_it() {
    let other = "\n[[profiles]]\nname = \"Other\"\ntype = \"agent\"\ncommand = \"other-acp\"\n";
    let mut f = FakeAgents::with_terminal_tab(&format!("{FAKE_PROFILE}{other}"));
    let tabs = f.w.tabs();
    f.w.action("agent_continue_conversation");
    assert_eq!(f.w.list_rows().len(), 2, "which profile");
    assert!(!f.w.dump().contains("--- palette directory"), "the directory question waits for the profile");
    f.w.action("picker_confirm");
    asks_for_a_list(&mut f, tabs);
    f.w.action("picker_cancel");

    let there = plain_canonical(std::env::temp_dir());
    for (toml, why) in [
        (format!("{FAKE_PROFILE}ask_cwd = false\n"), "ask_cwd = false"),
        (format!("{FAKE_PROFILE}cwd = '{}'\n", there.display()), "a cwd"),
    ] {
        let mut f = FakeAgents::with_terminal_tab(&toml);
        f.w.action("agent_continue_conversation");
        assert!(f.w.conversations_line().is_some(), "{why} lists at once:\n{}", f.w.dump());
        assert!(!f.w.dump().contains("--- palette directory"), "{why} asks no directory");
        assert_eq!(f.starts.take_agents().len(), 1, "{why}: one agent started to list");
    }

    // An agent zone's own list: its directory, never the question.
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready()]);
    f.w.action("agent_conversations");
    assert!(f.w.conversations_line().is_some(), "the zone's list:\n{}", f.w.dump());
    assert!(!f.w.dump().contains("--- palette directory"), "a zone's own list asks no directory");
}

/// `agents-resume-asks-directory` 3.3: the directory chosen for a list is
/// recorded as recent, as it was typed, only when a conversation opens from
/// the list; closing the list leaves the recent directories as they were.
#[test]
fn a_directory_chosen_for_a_list_is_recorded_only_when_a_conversation_opens() {
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    let there = plain_canonical(std::env::temp_dir()).join("never-there");
    let text = there.to_str().expect("a UTF-8 temp directory").to_string();
    let before = f.recent();
    let open_list = |f: &mut FakeAgents| {
        f.w.action("agent_continue_conversation");
        f.type_each(&text);
        f.dispatch("list_confirm");
        assert!(f.w.conversations_line().is_some(), "the list:\n{}", f.w.dump());
    };

    open_list(&mut f);
    assert_eq!(f.recent(), before, "looking at a list records nothing");
    f.w.action("picker_cancel");
    assert_eq!(f.recent(), before, "a list closed records nothing");

    open_list(&mut f);
    f.feed(1, &[ready()]);
    let request = f.last_request(1);
    f.list(1, request, &[("s7", "An earlier one")]);
    f.w.action("picker_confirm");
    f.w.action("list_last");
    f.w.action("picker_confirm");
    let style = crate::terminal::process::LOCAL_PATH_STYLE;
    let recorded = brindle_term_core::directory::normal_dir(&text, style);
    assert_eq!(f.recent(), [recorded], "opening a conversation from the list records its directory");
}

/// `agents-resume-asks-directory` 3.2 and 3.5, on a remote: a directory
/// typed with `~` lists as typed, the agent that lists asked to start there
/// as chosen, and recorded as typed once a conversation opens; one a zone
/// there lists continues in that zone's full directory; and a stopped zone
/// started in `~/src/web` takes a conversation listed for `/home/u/src/web`
/// in place, the same directory written another way.
#[test]
fn a_list_for_a_directory_typed_on_a_remote_keeps_it_as_typed_and_compares_it_in_full() {
    let make = |asked: &NewAgent, cx: &mut gpui::App| {
        let dir = asked.cwd().map(Path::to_path_buf).or_else(|| Some(PathBuf::from("~/src/web")));
        Zone::linked_on(&fakes_host(cx), asked.profile(), asked.first().cloned(), dir, cx)
    };
    let mut f = FakeAgents::with_terminal_tab_making(FakeAgents::making(&fake_on_remote("lists-typed"), make));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let remote = FakeRemote::at(&host);
    let _far = remote.answers(Some("/home/u"), there_but("", &["src"]));

    // Typed with `~`: listed, and started, as typed. No zone is there, so
    // an agent is started to list.
    f.w.action("agent_continue_conversation");
    f.type_each("~/src/web");
    f.dispatch("list_confirm");
    let line = f.w.conversations_line().expect("the conversations palette");
    assert!(line.contains("dir=\"~/src/web\""), "{line}");
    let asked = f.starts.take_agents();
    let [NewAgent::Choosing { cwd: crate::agent::spawn::ChoosingDir::Chosen(dir), .. }] = asked.as_slice() else {
        panic!("one chooser, in the directory typed: {asked:?}")
    };
    assert_eq!(dir, Path::new("~/src/web"), "as typed");
    assert_eq!(f.recent_on(&host), Vec::<String>::new(), "nothing recorded yet");
    f.w.keys("escape");

    // A zone started in `~/src/web` lists it, and a conversation continues
    // where it was listed, in full.
    f.w.launch_agent("Fake", "hi");
    *f.zones.borrow()[1].home.borrow_mut() = posix_home("/home/u");
    let Event::Conversation { conversation } = conversation(None, Continuation::Resume) else { unreachable!("a conversation") };
    let there = Event::Conversation { conversation: Conversation { cwd: "/home/u/src/web".into(), ..conversation } };
    f.feed(1, &[there, ready()]);
    f.starts.take_agents();
    f.w.action("activate_tab_2");
    f.w.action("agent_continue_conversation");
    f.type_each("~/src/web");
    f.dispatch("list_confirm");
    assert_eq!(f.starts.take_agents().len(), 0, "the zone there lists, no agent is started");
    let request = f.last_request(1);
    f.list(1, request, &[("s7", "An earlier one")]);
    f.w.action("picker_confirm");
    f.w.action("list_last");
    f.w.action("picker_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Continuing { cwd, conversation, .. }] = asked.as_slice() else { panic!("one continue: {asked:?}") };
    assert_eq!((cwd.as_deref(), conversation.as_str()), (Some(Path::new("/home/u/src/web")), "s7"), "in the lister's full directory");
    assert_eq!(f.recent_on(&host), ["~/src/web"], "recorded as typed once a conversation opened");

    // The same directory written in full: a stopped zone takes the choice
    // in place, with no question and no new tab.
    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    f.feed(1, &[exited]);
    // The tab the choice opened sits beside the shell's, ahead of this one.
    f.w.action("activate_tab_4");
    let tabs = f.w.tabs();
    assert!(f.w.agent_has("state=exited:0"), "the stopped zone: {}", f.w.agent_line());
    f.w.action("agent_continue_conversation");
    f.type_each("/home/u/src/web");
    f.dispatch("list_confirm");
    let chooser = f.zones.borrow().len() - 1;
    f.feed(chooser, &[ready()]);
    let request = f.last_request(chooser);
    f.list(chooser, request, &[("s8", "Another")]);
    f.w.action("picker_confirm");
    assert_eq!(f.w.block("palette"), None, "no question: the stopped zone takes it");
    assert_eq!(f.w.tabs(), tabs, "no new tab");
}

/// `agents-resume-asks-directory`, decision 5, on a remote whose agent has
/// a `HOME` of its own: a zone started in `~/src/web` whose conversation is
/// in `/data/u/src/web` is not in `/home/u/src/web`, though the host says
/// `/home/u`. A ready zone isn't asked for that directory's list (an agent is
/// started for it), and a conversation listed for it is not taken in place
/// by the stopped zone: the palette asks where. The zone's `~` list is its.
#[test]
fn a_zone_whose_agent_has_another_home_is_not_in_the_hosts_directory() {
    let make = |asked: &NewAgent, cx: &mut gpui::App| {
        let dir = asked.cwd().map(Path::to_path_buf).or_else(|| Some(PathBuf::from("~/src/web")));
        Zone::linked_on(&fakes_host(cx), asked.profile(), asked.first().cloned(), dir, cx)
    };
    let mut f = FakeAgents::with_terminal_tab_making(FakeAgents::making(&fake_on_remote("lists-other-home"), make));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let remote = FakeRemote::at(&host);
    let _far = remote.answers(Some("/home/u"), there_but("", &["src"]));

    f.w.launch_agent("Fake", "hi");
    *f.zones.borrow()[0].home.borrow_mut() = posix_home("/home/u");
    let Event::Conversation { conversation } = conversation(None, Continuation::Resume) else { unreachable!("a conversation") };
    let there = Event::Conversation { conversation: Conversation { cwd: "/data/u/src/web".into(), ..conversation } };
    f.feed(0, &[there, ready()]);
    f.starts.take_agents();
    let tabs = f.w.tabs();

    // Ready: not the lister of the host's `/home/u/src/web`, so one is started.
    f.w.action("agent_continue_conversation");
    f.type_each("/home/u/src/web");
    f.dispatch("list_confirm");
    assert_eq!(f.starts.take_agents().len(), 1, "an agent is started to list: the zone isn't there");
    f.w.keys("escape");
    // Written as the zone is, `~/src/web`, it is the zone's own list.
    f.w.action("agent_continue_conversation");
    f.type_each("~/src/web");
    f.dispatch("list_confirm");
    assert_eq!(f.starts.take_agents().len(), 0, "the zone's own directory, as it was written");
    f.w.keys("escape");

    // Stopped: the list is asked of a started agent, and a choice asks where.
    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    f.feed(0, &[exited]);
    assert!(f.w.agent_has("state=exited:0"), "the stopped zone: {}", f.w.agent_line());
    f.w.action("agent_continue_conversation");
    f.type_each("/home/u/src/web");
    f.dispatch("list_confirm");
    let chooser = f.zones.borrow().len() - 1;
    f.feed(chooser, &[ready()]);
    let request = f.last_request(chooser);
    f.list(chooser, request, &[("s8", "Another")]);
    f.w.action("picker_confirm");
    assert_eq!(f.w.list_rows(), ["Split Right", "Split Down", "New Tab"], "asks where, though the zone is stopped");
    assert_eq!(f.w.tabs(), tabs, "nothing replaced");
}

/// `agents-resume-asks-directory` 3.5: a conversation listed for a directory
/// other than a stopped zone's is never opened in that zone: the palette
/// asks where, and New Tab opens it in a new tab, the stopped zone left as
/// it is; the zone's own directory still takes it in place.
#[test]
fn a_conversation_of_another_directory_asks_where_and_leaves_the_stopped_zone_alone() {
    let api = plain_canonical(std::env::temp_dir());
    let web = api.join("never-there");
    let web_text = web.to_str().expect("a UTF-8 temp directory").to_string();
    let zone_dir = api.clone();
    let make = move |asked: &NewAgent, cx: &mut gpui::App| {
        let dir = asked.cwd().map(Path::to_path_buf).or_else(|| Some(zone_dir.clone()));
        Zone::linked(asked.profile(), asked.first().cloned(), dir, cx)
    };
    let mut f = FakeAgents::with_terminal_tab_making(FakeAgents::making(FAKE_PROFILE, make));
    f.w.launch_agent("Fake", "hi");
    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    f.feed(0, &[conversation(None, Continuation::Resume), ready(), exited]);
    f.starts.take_agents();
    let tabs = f.w.tabs();
    assert!(f.w.agent_has("state=exited:0"), "the stopped zone: {}", f.w.agent_line());

    // Another directory: asked where.
    f.w.action("agent_continue_conversation");
    f.type_each(&web_text);
    f.dispatch("list_confirm");
    let chooser = f.zones.borrow().len() - 1;
    f.feed(chooser, &[ready()]);
    let request = f.last_request(chooser);
    f.list(chooser, request, &[("s7", "An earlier one")]);
    f.w.action("picker_confirm");
    assert_eq!(f.w.list_rows(), ["Split Right", "Split Down", "New Tab"], "asks where, though the zone is stopped");
    assert_eq!(f.w.tabs(), tabs, "nothing opened yet");
    f.w.action("list_last");
    f.w.action("picker_confirm");
    assert_eq!(f.w.tabs().0, tabs.0 + 1, "a new tab");
    f.w.action("activate_tab_3");
    assert!(f.w.agent_has("state=exited:0"), "the stopped zone is as it was: {}", f.w.agent_line());

    // Its own directory: in place, no question.
    let tabs = f.w.tabs();
    f.w.action("agent_continue_conversation");
    f.w.action("list_confirm");
    let chooser = f.zones.borrow().len() - 1;
    f.feed(chooser, &[ready()]);
    let request = f.last_request(chooser);
    f.list(chooser, request, &[("s8", "Another")]);
    f.w.action("picker_confirm");
    assert_eq!(f.w.block("palette"), None, "no question: the stopped zone takes it");
    assert_eq!(f.w.tabs(), tabs, "no new tab");
}

/// `agents-resume-asks-directory` 3.4: an agent started to list a directory
/// the host refuses (it went away) shows why in the conversations palette,
/// naming the directory and the host, with no rows: it isn't started at home
/// to list another directory's conversations under this one's title.
#[test]
fn a_directory_chosen_for_a_list_that_is_gone_says_so_and_lists_nothing() {
    let make = |asked: &NewAgent, cx: &mut gpui::App| {
        Zone::linked_on(&fakes_host(cx), asked.profile(), asked.first().cloned(), asked.cwd().map(Path::to_path_buf), cx)
    };
    let mut f = FakeAgents::with_terminal_tab_making(FakeAgents::making(&fake_on_remote("gone-dir"), make));
    let host = f.w.cx.update(|_, cx| fakes_host(cx));
    let _remote = FakeRemote::at(&host);
    f.record_on(&host, &["/srv/app"]);
    f.w.action("agent_continue_conversation");
    f.dispatch("list_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Choosing { cwd: crate::agent::spawn::ChoosingDir::Chosen(dir), .. }] = asked.as_slice() else {
        panic!("one chooser, in the chosen directory: {asked:?}")
    };
    assert_eq!(dir, Path::new("/srv/app"));
    let failure = crate::agent::model::StartFailure::Refused {
        command: "fake-acp".into(),
        cause: "/srv/app isn't a directory here".into(),
    };
    f.zones.borrow_mut()[0].sink.failed(&anyhow::Error::new(failure));
    f.w.settle_agents();
    let line = f.w.conversations_line().expect("the conversations palette");
    assert!(line.contains("state=failed"), "{line}");
    assert!(line.contains("/srv/app isn't a directory on gone-dir"), "the directory and the host: {line}");
    assert_eq!(f.w.list_rows(), Vec::<String>::new(), "no rows");
}

/// A profile with a `cwd` is its own answer: no palette, the start is
/// asked for as before, and its directory is recorded.
#[test]
fn a_profile_with_a_cwd_starts_without_asking_and_records_its_directory() {
    let dir = std::fs::canonicalize(std::env::temp_dir()).expect("the temp directory");
    let toml = format!("{FAKE_PROFILE}cwd = '{}'\n", dir.display());
    let mut f = FakeAgents::with_terminal_tab(&toml);
    let tabs = f.w.tabs();
    f.launch_fake();
    assert_eq!(f.w.block("palette"), None, "no palette for a profile with a cwd");
    let asked = f.starts.take_agents();
    assert!(matches!(asked.as_slice(), [NewAgent::Spawn { cwd: None, .. }]), "{asked:?}");
    assert_eq!(f.w.tabs().0, tabs.0 + 1);
    // Recorded in its one spelling: on Windows `canonicalize` gives the
    // verbatim `\\?\C:\…`, which the store keeps as `C:\…`.
    let style = crate::terminal::process::LOCAL_PATH_STYLE;
    let recorded = brindle_term_core::directory::normal_dir(&dir.to_string_lossy(), style);
    assert_eq!(f.recent(), [recorded]);
}

/// `remotes-default-directory` 4.1: the window's first tab of an agent
/// profile with no `cwd` on a remote, whether or not the remote sets a
/// `cwd`, asks for no directory palette and passes no directory on: the
/// profile and the host say (`agent::spawn::directory`). That the agent
/// then starts in the remote's `cwd` (and the palette's `remote directory`
/// row) needs the real agent and an ssh relay, so the e2e case
/// `remote-agent-directory` shows it.
#[test]
fn the_first_tab_of_an_agent_profile_on_a_remote_asks_for_no_directory() {
    for remote_keys in ["cwd = \"/srv/app\"\n", ""] {
        let toml = format!(
            "default_profile = \"Fake\"\n\n{FAKE_PROFILE}remote = \"A8\"\n\n[remotes.A8]\ntype = \"ssh\"\nhost = \"a8.invalid\"\n{remote_keys}"
        );
        let starts = TestStarts::new(|asked, cx| Zone::started(&asked.profile().name, asked.first().cloned(), cx).agent.clone());
        let config = Config::parse(&toml).expect("the test config").config;
        let default = config.default_profile_index();
        let mut w = Window::launched(&toml, Launch::Request(LaunchRequest::profile(default)), starts.starts());
        w.settle();
        assert_eq!(w.block("palette"), None, "the window's first tab asks for no directory: {remote_keys}");
        let asked = starts.take_agents();
        let [NewAgent::Spawn { host, cwd, opened, .. }] = asked.as_slice() else { panic!("one spawn: {asked:?}") };
        assert!(!host.is_local(), "{host:?}");
        assert_eq!((cwd, opened), (&None, &OpenedBy::Window), "nothing was asked: the profile and the host say");
    }
}

// ---- named elements (`debug-pointer-hook`, task 4.4) ----

/// The kind of a pointer-step name, as design decision 4's table lists
/// them: its first word, an agent stop's whole word without its numbers.
fn hit_kind(name: &crate::pointer_hook::HitName) -> &'static str {
    use crate::pointer_hook::{AgentHit, AgentStop, HitName};
    match name {
        HitName::Tab(_) => "tab",
        HitName::TabClose(_) => "tab-close",
        HitName::NewTab => "new-tab",
        HitName::ProfileMenu => "profile-menu",
        HitName::UnlockSecrets => "unlock-secrets",
        HitName::UnlockWaiting => "unlock-waiting",
        HitName::MenuItem(_) => "menu-item",
        HitName::PaletteRow(_) => "palette-row",
        HitName::Zone(_) => "zone",
        HitName::ZoneHeader(_) => "zone-header",
        HitName::ZoneSplitRight(_) => "zone-split-right",
        HitName::ZoneSplitDown(_) => "zone-split-down",
        HitName::ZoneClose(_) => "zone-close",
        HitName::ConfirmCancel => "confirm:cancel",
        HitName::ConfirmClose => "confirm:close",
        HitName::ConfirmOpen => "confirm:open",
        HitName::Backdrop => "backdrop",
        HitName::SettingsSection(_) => "settings-section",
        HitName::SettingsRow(_) => "settings-row",
        HitName::SettingsField(_) => "settings-field",
        HitName::Agent(hit) => match hit {
            AgentHit::Stop(stop) => match stop {
                AgentStop::Prompt => "prompt",
                AgentStop::Continue => "continue",
                AgentStop::Conversations => "conversations",
                AgentStop::New => "new",
                AgentStop::QueuedSendNow => "queued:send-now",
                AgentStop::QueuedRemove => "queued:remove",
                AgentStop::QueuedSendAgain => "queued:send-again",
                AgentStop::QueuedDiscard => "queued:discard",
                AgentStop::Login(_) => "login",
                AgentStop::LoginGroup => "login:group",
                AgentStop::LoginSubmit => "login:submit",
                AgentStop::LoginCancel => "login:cancel",
                AgentStop::Permission(..) => "permission",
                AgentStop::Ask(..) => "ask",
                AgentStop::PermissionInput(..) => "permission-input",
                AgentStop::AskInput(..) => "ask-input",
                AgentStop::Failure(..) => "failure",
                AgentStop::ConversationMenu => "breadcrumb-conversation",
                AgentStop::TasksMenu => "breadcrumb-tasks",
                AgentStop::Git => "git",
                AgentStop::Sheet => "sheet",
                AgentStop::SheetClose => "sheet:close",
                AgentStop::ImageView(_) => "image-view",
                AgentStop::SheetStop => "sheet:stop",
                AgentStop::SheetCopy => "sheet:copy",
                AgentStop::Conversation => "conversation",
                AgentStop::Attachment(..) => "attachment",
                AgentStop::ShowMessage(..) => "show-message",
                AgentStop::Question(..) => "question",
                AgentStop::Stop => "stop",
            },
            AgentHit::Entry(_) => "entry",
            AgentHit::Sent(..) => "sent",
            AgentHit::CopyMessage(_) => "copy-message",
            AgentHit::Rewind(_) => "rewind",
            AgentHit::Fork(_) => "fork",
            AgentHit::Thought(_) => "thought",
            AgentHit::Tool(_) => "tool",
            AgentHit::Subagent(_) => "subagent",
            AgentHit::SubagentMessage(_) => "subagent-message",
            AgentHit::Steps(_) => "steps",
            AgentHit::Commentary(_) => "commentary",
            AgentHit::CopyCode(_) => "copy-code",
            AgentHit::CopyTableMarkdown(_) => "copy-table-md",
            AgentHit::CopyTableHtml(_) => "copy-table-html",
            AgentHit::Link(_) => "link",
            AgentHit::Citation(_) => "citation",
            AgentHit::Text(_) => "text",
            AgentHit::ScrollToBottom => "scroll-to-bottom",
            AgentHit::Earlier => "earlier",
            AgentHit::PromptAdd => "prompt-add",
            AgentHit::Submit => "submit",
            AgentHit::Option(_) => "option",
            AgentHit::ConversationItem(_) => "breadcrumb-conversation-item",
            AgentHit::TasksItem(_) => "breadcrumb-tasks-item",
        },
    }
}

/// The window's `--- hit` lines after two frames (a view that stopped
/// repainting would lose its records by the second): each name parses as
/// a record (`pointer_hook::Recorded::new`), and its kind joins `kinds`.
/// Returns the names.
fn hit_kinds(w: &mut Window, kinds: &mut std::collections::BTreeSet<&'static str>) -> Vec<String> {
    w.record_hits();
    w.record_hits();
    let names = w.hit_names();
    for name in &names {
        let record = crate::pointer_hook::Recorded::new(name, gpui::Bounds::default(), false)
            .unwrap_or_else(|| panic!("--- hit {name} names nothing a step can name"));
        kinds.insert(hit_kind(&record.name));
    }
    names
}

/// Task 4.4: with each surface open in turn (two tabs, split zones, an
/// agent zone with a message holding a link, a citation and a code block,
/// a thought, a step group of tool calls, a permission, a queued prompt;
/// its tool's sheet, the zone's menu, the command palette, the settings
/// dialog on Profiles, the link and close confirmations; then a failure),
/// each kind of design decision 4's table those show has a `--- hit` line,
/// in the numbering the dump uses, and every recorded name parses.
#[test]
fn every_name_kind_is_recorded_where_the_dump_numbers_it() {
    use crate::agent::transcript::{
        Attachment, AttachmentId, Citation, EntryId, Failure, FailureAction, FailureCategory, Output, Severity, Slot,
    };
    let mut kinds = std::collections::BTreeSet::new();
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    let source = "See [docs](https://docs.rs/gpui) here.\n\n```\ncode\n```\n\n| a | b |\n| - | - |\n| 1 | 2 |\n";
    let at = source.find(" here").expect("the cited place") as u64;
    let cited = Event::Cited {
        id: EntryId(3),
        citation: Citation { at, uri: "https://docs.rs/gpui".into(), name: "gpui".into(), title: None, description: None },
    };
    // A completed call holding output, which its line's press opens in
    // the zone's sheet.
    let read = |n: u64, call: &str| {
        let mut entry = Entry::tool(call.into(), format!("Read {call}"), ToolKind::Read, ToolStatus::Completed);
        if let Entry::Tool { content, .. } = &mut entry {
            *content = vec![ToolItem::Output(Output { text: "read\n".to_string().into(), ..Default::default() })];
        }
        added(n, entry)
    };
    let attached = Attachment::Text { id: AttachmentId(1), name: "out".into(), bytes: 2, at: None };
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    let permission = Entry::Permission {
        call: Some("call_1".into()),
        title: ASKED.into(),
        description: None,
        asks: None,
        options: vec![option("allow-once", "Allow", PermissionKind::AllowOnce), option("reject-once", "Reject", PermissionKind::RejectOnce)],
        outcome: None,
    };
    f.feed(0, &[
        ready(),
        added(1, Entry::User { text: "hi".into(), attachments: vec![attached], point: None, steered: false }),
        working(),
        added(2, Entry::Thought { text: "hmm".into() }),
        added(3, agent(source)),
        cited,
        read(4, "a"),
        read(5, "b"),
        added(6, Entry::tool("call_1".into(), ASKED.into(), ToolKind::Execute, ToolStatus::Pending)),
        Event::Turn { state: TurnState::Blocked },
        added(7, permission),
        Event::Queue { slot: Slot::waiting("next") },
    ]);
    f.w.action("split_zone_right");
    f.w.action("focus_zone_left");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=1"), "the dump:\n{}", f.w.dump());
    let names = hit_kinds(&mut f.w, &mut kinds);
    let dump = f.w.dump();
    // The message's items, numbered as its `--- link`, `--- citation` and
    // `--- block` lines number them: part 0's link and citation, part 1's
    // code block, part 2's table's two buttons.
    assert!(dump.contains("--- link entry=3 part=0 ") && dump.contains("--- citation entry=3 part=0 "), "{dump}");
    assert!(dump.contains("--- block entry=3 part=1 kind=code"), "{dump}");
    for name in [
        "1/link:3.0.0",
        "1/citation:3.0.0",
        "1/copy-code:3.1.0",
        "1/copy-table-md:3.2.0",
        "1/copy-table-html:3.2.0",
        "1/permission:7:allow-once",
        "zone:1",
        "zone-close:2",
    ] {
        assert!(names.iter().any(|n| n == name), "no --- hit {name}: {names:?}");
    }

    // A tool line's press opens its sheet, whose close closes it.
    let tool = names.iter().find(|n| n.starts_with("1/tool:")).cloned().expect("a tool line");
    f.w.press(&tool);
    hit_kinds(&mut f.w, &mut kinds);
    f.w.press("1/sheet:close");
    assert!(!hit_kinds(&mut f.w, &mut kinds).iter().any(|n| n.ends_with("sheet:close")), "the sheet is still open");

    // A right click on a tab opens its menu, whose items are named as the
    // menu's own are; resting on an item moves nothing.
    f.w.right_click("tab:1");
    assert!(f.w.line("menu").is_some(), "a right click on a tab opened no menu: {}", f.w.dump());
    assert!(hit_kinds(&mut f.w, &mut kinds).iter().any(|n| n == "menu-item:1"), "the tab menu's items");
    f.w.hover("menu-item:1");
    assert!(f.w.line("menu").is_some(), "resting on an item closed the menu");
    f.w.keys("escape");

    for (open, what) in [("open_zone_menu", "menu"), ("open_command_palette", "palette"), ("open_settings", "settings")] {
        f.w.action(open);
        assert!(f.w.line(what).is_some(), "{open} opened no {what}: {}", f.w.dump());
        hit_kinds(&mut f.w, &mut kinds);
        // Escape closes the menu and the palette; the settings are a tab, which
        // its close ends.
        if what == "settings" {
            f.w.action("close_tab");
        } else {
            f.w.keys("escape");
        }
    }

    // The link confirmation, as a ctrl press on a `mailto:` link asks it.
    let view = f.w.ws.read_with(f.w.cx, |ws, cx| {
        ws.active_tab().and_then(|tab| tab.zones()?.read(cx).active_content()?.agent_view().cloned())
    });
    let view = view.expect("the agent zone is active");
    f.w.cx.update(|_, cx| view.update(cx, |view, cx| view.press_link("mailto:dev@example.com", gpui::Modifiers::control(), cx)));
    f.w.settle();
    assert!(f.w.dump().contains("mailto:dev@example.com"), "no link confirmation: {}", f.w.dump());
    hit_kinds(&mut f.w, &mut kinds);
    f.w.keys("escape");

    // The close confirmation of the working agent's zone.
    f.w.action("close_zone");
    assert!(f.w.line("confirm").is_some(), "close_zone asked nothing: {}", f.w.dump());
    hit_kinds(&mut f.w, &mut kinds);
    f.w.keys("escape");

    // A failed turn: its alert's actions, and submit in place of stop.
    let failure = Failure {
        incident: "inc-1".into(),
        revision: 1,
        category: FailureCategory::Limit,
        severity: Severity::Error,
        title: "Rate limit reached".into(),
        details: None,
        reason: None,
        actions: vec![FailureAction::Retry, FailureAction::NewSession],
    };
    f.feed(0, &[
        added(8, Entry::Failure(failure)),
        Event::Turn { state: TurnState::failed("Rate limit reached") },
    ]);
    hit_kinds(&mut f.w, &mut kinds);

    let shown = [
        "tab", "tab-close", "new-tab", "profile-menu", "menu-item", "palette-row", "zone", "zone-header",
        "zone-split-right", "zone-split-down", "zone-close", "prompt", "queued:remove", "permission", "failure",
        "sheet:close", "attachment", "entry", "copy-message", "thought", "tool", "steps", "copy-code", "copy-table-md", "copy-table-html",
        "link", "citation", "text", "prompt-add", "submit", "confirm:cancel", "confirm:close", "confirm:open", "backdrop", "settings-section",
        "settings-row", "settings-field",
    ];
    let missing: Vec<&str> = shown.iter().copied().filter(|kind| !kinds.contains(kind)).collect();
    assert!(missing.is_empty(), "no --- hit line of the kinds {missing:?}; recorded {kinds:?}");
}

// ---- presses by name (`debug-pointer-hook`, task 5.3) ----

/// The close confirmation of a working agent's zone by presses:
/// `@confirm:cancel` and a press on the backdrop's corner each close it,
/// the zone and its turn left and focus back in the prompt; `@confirm:close`
/// closes the zone, and with it the agent's tab.
#[test]
fn the_close_confirmations_buttons_and_backdrop_by_presses() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_agent("Fake", "hi");
    f.feed(0, &[ready(), added(1, user("hi")), working()]);
    assert_eq!(f.w.tabs(), (2, Some(1)));
    for press in ["confirm:cancel", "backdrop+0.02,0.02"] {
        f.w.action("close_zone");
        assert_eq!(f.w.line("confirm").as_deref(), Some("close target=zone:1 busy=1:working"), "the dump:\n{}", f.w.dump());
        f.w.press(press);
        assert_eq!(f.w.line("confirm"), None, "@{press} left the confirmation open");
        assert_eq!(f.w.tabs(), (2, Some(1)), "@{press}: the tab stays");
        assert!(f.w.agent_has("turn=working"), "@{press}: the turn goes on: {}", f.w.agent_line());
        assert_eq!(f.w.focus(), "agent stop=prompt", "@{press}: focus back in the prompt");
    }
    f.w.action("close_zone");
    f.w.press("confirm:close");
    assert_eq!(f.w.line("confirm"), None, "the confirmation closed");
    assert_eq!(f.w.tabs(), (1, Some(0)), "the agent's zone closed, and its tab");
}

/// An agent profile's zone header's split buttons (a zone has its header
/// once its tab is split, here by the agent split key):
/// `@zone-split-down:1` and `@zone-split-right:1` each open an agent zone
/// of its profile beside zone 1 (its directory asked and answered with the
/// home row), active.
#[test]
fn an_agent_zones_header_split_buttons_each_open_an_agent_zone_beside_it() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    assert_one_fake_spawn(&f.starts.take_agents());
    f.feed(0, &[ready()]);
    f.w.keys("ctrl-shift-alt-e");
    f.w.choose_home_directory();
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", f.w.dump());
    assert_eq!(split_starts(&f.starts), ["agent Fake"], "the key's split");
    f.w.press("zone-split-down:1");
    f.w.choose_home_directory();
    assert_eq!(f.w.line("zones").as_deref(), Some("count=3 active=3"), "the dump:\n{}", f.w.dump());
    f.w.press("zone-split-right:1");
    f.w.choose_home_directory();
    assert_eq!(f.w.line("zones").as_deref(), Some("count=4 active=4"), "the dump:\n{}", f.w.dump());
    assert_eq!(
        f.w.lines_of("zone"),
        [
            "id=1 rect=0,0,0.25,0.5 kind=agent profile=\"Fake\"",
            "id=4 rect=0.25,0,0.25,0.5 kind=agent profile=\"Fake\" active",
            "id=3 rect=0,0.5,0.5,0.5 kind=agent profile=\"Fake\"",
            "id=2 rect=0.5,0,0.5,1 kind=agent profile=\"Fake\"",
        ]
    );
    assert_eq!(split_starts(&f.starts), ["agent Fake", "agent Fake"], "the buttons' splits");
}

/// The directory palette by presses: with a recent directory and home, a
/// hover on a row highlights it (`highlighted=N`), a press on home's row
/// starts the agent at home, and on the recent one starts it there.
#[test]
fn the_directory_palettes_rows_highlight_and_choose_on_a_press() {
    let mut f = FakeAgents::with_terminal_tab(FAKE_PROFILE);
    let there = std::fs::canonicalize(std::env::temp_dir()).expect("the temp directory");
    let text = there.to_str().expect("a UTF-8 temp directory").to_string();
    f.w.ws.update_in(f.w.cx, |_, _, cx| {
        let style = crate::terminal::process::LOCAL_PATH_STYLE;
        gpui::BorrowAppContext::update_global(cx, |store: &mut crate::session::RecentStore, _| {
            store.record(&Host::Local, &text, None, style)
        });
    });
    let highlighted = |f: &mut FakeAgents| f.w.palette_list().map(|(header, _)| header).unwrap_or_default();
    f.launch_fake();
    assert_eq!(f.directory_labels().len(), 2, "the recent directory and home");
    assert!(highlighted(&mut f).ends_with("highlighted=0"), "{}", highlighted(&mut f));
    f.w.hover("palette-row:1");
    assert!(highlighted(&mut f).ends_with("highlighted=1"), "the hover: {}", highlighted(&mut f));
    f.w.press("palette-row:1");
    let asked = f.starts.take_agents();
    let home = dirs::home_dir();
    assert!(matches!(asked.as_slice(), [start @ NewAgent::Spawn { .. }] if start.cwd() == home.as_deref()), "home: {asked:?}");

    f.launch_fake();
    f.w.press("palette-row:0");
    let asked = f.starts.take_agents();
    let [NewAgent::Chosen { dir, .. }] = asked.as_slice() else { panic!("one chosen start: {asked:?}") };
    assert_eq!(std::fs::canonicalize(dir).ok(), Some(there));
    assert_eq!(f.w.block("palette"), None, "the palette closed");
}

/// A config whose terminal profile `Project` asks for its directory and
/// sets one, beside the default `Shell` and the agent profile `Fake`.
const ASKING_TERMINAL: &str = "[[profiles]]\nname = \"Shell\"\n\n\
[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n\n\
[[profiles]]\nname = \"Project\"\ncwd = \"/srv/project\"\nask_cwd = true\n";

/// `profiles-ask-directory` 4.1: a terminal profile with `ask_cwd = true`
/// opened from a window with a tab opens the directory palette and no tab;
/// escape opens nothing and gives focus back; enter on the highlighted row,
/// the profile's directory, opens a terminal tab whose start requires it;
/// and the next agent palette lists it as recent.
#[test]
fn a_terminal_profile_that_asks_opens_the_palette_and_starts_where_chosen() {
    let mut f = FakeAgents::with_terminal_tab(ASKING_TERMINAL);
    let tabs = f.w.tabs();
    f.launch_named("Project");
    let dump = f.w.dump();
    assert!(dump.contains("--- palette directory profile=\"Project\" lookups="), "the palette's line; the dump:\n{dump}");
    assert_eq!(f.w.focus(), "palette");
    assert_eq!(f.w.tabs(), tabs, "no tab before a choice");
    assert_eq!(f.starts.take_asked().len(), 0, "nothing started before a choice");
    let labels = f.directory_labels();
    assert_eq!(labels.first().map(String::as_str), Some("/srv/project"), "the profile's directory first: {labels:?}");
    assert_eq!(labels.last().map(String::as_str), Some("~"), "home last: {labels:?}");

    f.w.action("picker_cancel");
    assert_eq!(f.w.block("palette"), None, "escape closes the palette");
    assert_eq!(f.w.tabs(), tabs, "and opens nothing");
    assert_eq!(f.starts.take_asked().len(), 0);
    assert_ne!(f.w.focus(), "palette", "focus is back in the tab");

    f.launch_named("Project");
    let header = f.w.palette_list().map(|(header, _)| header).unwrap_or_default();
    assert!(header.ends_with("highlighted=0"), "the profile's row is highlighted: {header}");
    f.w.action("picker_confirm");
    let asked = f.starts.take_terminals();
    let [start] = asked.as_slice() else { panic!("one terminal start: {asked:?}") };
    assert_eq!((start.profile.name.as_str(), &start.cwd), ("Project", &Some(Requested::chosen("/srv/project"))));
    assert_eq!(f.w.tabs().0, tabs.0 + 1, "the tab opened");
    assert_eq!(f.recent(), ["/srv/project"], "a chosen terminal directory is recent");

    // The agent palette lists it, the list being one per host.
    f.launch_fake();
    let labels = f.directory_labels();
    assert!(labels.iter().any(|label| label == "/srv/project"), "recent in the agent palette: {labels:?}");
    f.w.action("picker_cancel");
    assert_eq!(f.starts.take_asked().len(), 0);
}

/// `profiles-ask-directory` 4.1: the home row of a terminal's palette starts
/// it at home, named, and not as no directory, which would be the profile's
/// `cwd`; home isn't recorded.
#[test]
fn a_terminal_palettes_home_row_starts_at_home() {
    let mut f = FakeAgents::with_terminal_tab(ASKING_TERMINAL);
    f.launch_named("Project");
    f.w.choose_home_directory();
    let asked = f.starts.take_terminals();
    let [start] = asked.as_slice() else { panic!("one terminal start: {asked:?}") };
    assert_eq!(start.cwd, dirs::home_dir().map(Requested::path), "{asked:?}");
    assert_eq!(f.recent(), Vec::<String>::new(), "home isn't recorded");
}

/// `profiles-ask-directory` (`agent-zones` "Never asks"): an agent profile
/// with `ask_cwd = false` and no `cwd`, opened from the window, opens no
/// palette and follows the active zone's directory, not recording it.
#[test]
fn an_agent_profile_that_never_asks_follows_the_active_zone() {
    let toml = "[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n\n\
[[profiles]]\nname = \"Quiet\"\ntype = \"agent\"\ncommand = \"fake-acp\"\nask_cwd = false\n";
    let mut f = FakeAgents::linked(toml, PathBuf::from("/srv/api"));
    f.w.launch_profile("Fake");
    assert_eq!(f.starts.take_agents().len(), 1);
    f.launch_named("Quiet");
    assert_eq!(f.w.block("palette"), None, "no palette");
    let asked = f.starts.take_agents();
    let [start @ NewAgent::Spawn { opened: OpenedBy::Window, .. }] = asked.as_slice() else { panic!("one spawn: {asked:?}") };
    assert_eq!(start.cwd(), Some(Path::new("/srv/api")), "{asked:?}");
    assert_eq!(f.recent(), Vec::<String>::new(), "a directory followed isn't recorded");
}

/// `profiles-ask-directory` 4.1: a split into a terminal profile with
/// `ask_cwd = true` asks first, the split zone's directory (here an agent
/// zone's) its highlighted `active zone` row; enter splits with a shell
/// required there.
#[test]
fn a_split_of_a_profile_that_asks_offers_the_split_zones_directory() {
    let toml = "[[profiles]]\nname = \"Project\"\nask_cwd = true\n\n\
[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n";
    let mut f = FakeAgents::linked(toml, PathBuf::from("/srv/api"));
    f.w.launch_profile("Fake");
    assert_eq!(f.starts.take_agents().len(), 1);
    // A terminal split of the agent zone runs the default profile, `Project`.
    f.w.keys("ctrl-shift-e");
    let dump = f.w.dump();
    assert!(dump.contains("--- palette directory profile=\"Project\" lookups="), "the palette's line; the dump:\n{dump}");
    assert_eq!(f.w.line("zones"), None, "one zone (no `zones` line): not split yet");
    let labels = f.directory_labels();
    assert_eq!(labels.first().map(String::as_str), Some("/srv/api"), "the split zone's directory first: {labels:?}");
    let header = f.w.palette_list().map(|(header, _)| header).unwrap_or_default();
    assert!(header.ends_with("highlighted=0"), "{header}");
    f.w.action("picker_confirm");
    let asked = f.starts.take_terminals();
    let [start] = asked.as_slice() else { panic!("one terminal start: {asked:?}") };
    assert_eq!(start.cwd, Some(Requested::chosen("/srv/api")), "{asked:?}");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=2"), "split; the dump:\n{}", f.w.dump());
}

/// The conversations palette by presses: from a ready zone whose agent
/// lists a page with more, `@palette-row:2` on More… appends the next page;
/// a hover highlights a row, and a press on it, a conversation other than
/// the zone's, asks where to open it; a press on the question's New Tab
/// opens a tab whose agent resumes it.
#[test]
fn the_conversations_palettes_rows_and_more_by_presses() {
    let Some(mut real) = RealAgents::configured(
        "ws-list-press",
        |work| {
            let mut zone = ready_steps(Some(&work.join("zone.jsonl")), LISTS);
            let first = [("c1", Some("Fix the flaky upload test")), ("7f3a9c00", None)];
            zone.extend(["expect session/list".into(), listed(work, &first, Some("p2"))]);
            zone.extend(["expect session/list".into(), listed(work, &[("c3", Some("Third"))], None)]);
            let mut resumer = initialized(Some(&work.join("tab.jsonl")), LISTS);
            resumer.extend(["expect session/resume".into(), "respond {}".into()]);
            vec![zone, resumer]
        },
        |core, scripts| fake_on(core, &scripts[0], Some(core.work())),
    ) else {
        return;
    };
    real.w.launch_profile("Fake");
    real.until_ready();
    real.w.action("agent_conversations");
    real.until_listed_line("the first page", |line| line.ends_with("state=listed more=yes"));
    assert_eq!(real.w.list_rows().len(), 3, "two rows and More…: {:?}", real.w.list_rows());
    real.w.press("palette-row:2");
    real.until_listed_line("the next page", |line| line.ends_with(LISTED));
    assert_eq!(real.w.list_rows(), ["Fix the flaky upload test", "Untitled 7f3a9c", "Third"]);
    real.w.hover("palette-row:2");
    let header = real.w.palette_list().map(|(header, _)| header).unwrap_or_default();
    assert!(header.ends_with("highlighted=2"), "the hover: {header}");
    real.w.press("palette-row:2");
    assert_eq!(real.w.list_rows(), ["Split Right", "Split Down", "New Tab"], "a running agent asks where");
    real.w.press("palette-row:2");
    real.until_ready();
    assert_eq!(real.w.tabs(), (3, Some(2)), "a new tab, active");
    assert_eq!(resumed(&real.core.work().join("tab.jsonl")), [serde_json::json!("c3")], "the new tab's agent resumed c3");
    real.stop();
}

/// The clipboard after a drag of the left button from `from` to `to` and
/// ctrl-c, focus left where the drag leaves it; `before` when nothing was
/// copied.
fn drag_then_ctrl_c(w: &mut Window, from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>) -> Option<String> {
    use gpui::{Modifiers, MouseButton};
    w.cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    w.cx.simulate_mouse_move(from, None, Modifiers::none());
    w.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    w.settle();
    w.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    w.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    w.settle();
    w.keys("ctrl-c");
    w.cx.read_from_clipboard().and_then(|item| item.text())
}

/// `agent-zones`, "Copying a selection in the conversation", in a tab split
/// with a terminal that has focus: a drag over an agent zone's text, in the
/// conversation or in a user message's open sheet, takes the keys with it,
/// so ctrl-c copies what was selected, the zone is the active one, and the
/// terminal is sent nothing.
#[test]
fn a_drag_in_an_agent_zone_takes_ctrl_c_from_the_terminal_beside_it() {
    let long = (0..300).map(|n| format!("line {n} of the message")).collect::<Vec<_>>().join("\n");
    let mut f = FakeAgents::new(FAKE_PROFILE);
    // An inactive window tells no focus listener.
    f.w.activate();
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user(&long)), added(2, agent("Some words of a reply."))]);
    f.w.keys("ctrl-shift-e");
    assert_eq!(f.w.focus(), "terminal", "the dump:\n{}", f.w.dump());

    let (from, to) = (f.w.hit_or_panic("1/text:2.0.0+0,0.5"), f.w.hit_or_panic("1/text:2.0.0+1,0.5"));
    assert_eq!(drag_then_ctrl_c(&mut f.w, from, to).as_deref(), Some("Some words of a reply."), "the conversation's");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=1"));

    f.w.press("1/show-message:1");
    assert_eq!(f.w.focus(), "agent stop=sheet");
    f.w.action("focus_zone_right");
    assert_eq!(f.w.focus(), "terminal", "the sheet stays open behind");
    let text = f.w.cx.debug_bounds("agent-sheet-text").expect("the sheet's text");
    let at = |dx: f32| gpui::point(text.left() + gpui::px(dx), text.top() + gpui::px(4.));
    let copied = drag_then_ctrl_c(&mut f.w, at(1.), at(80.)).expect("a clipboard");
    assert!(long.starts_with(&copied) && !copied.is_empty(), "the sheet's: {copied:?}");
    assert_eq!(f.w.focus(), "agent stop=sheet");
    assert_eq!(f.w.line("zones").as_deref(), Some("count=2 active=1"), "the sheet's zone is the active one");
    f.w.action("focus_zone_right");
    assert_eq!(String::from_utf8_lossy(&f.w.written()), "", "the terminal was sent nothing");
}

// ---- `/clear` and `/rename` (OpenSpec change `agents-clear-rename`, 5.3) ----

/// A conversation that takes a title, untitled.
fn retitling() -> Event {
    let Event::Conversation { conversation } = conversation(None, Continuation::Neither) else { unreachable!() };
    Event::Conversation { conversation: Conversation { retitle: true, ..conversation } }
}

/// `/rename Build` gives the tab its manual title, which renames the
/// conversation; `/rename` alone opens "Rename conversation", holding the
/// zone's title, whose submit does the same.
#[test]
fn rename_retitles_the_tab_and_its_conversation() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[retitling(), ready()]);
    f.calls(0);
    f.w.send("/rename Build");
    f.w.keys("enter");
    assert_eq!(f.w.active_title().as_deref(), Some("\"Build\""), "the dump:\n{}", f.w.dump());
    assert_eq!(f.calls(0), [Call::SetTitle("Build".into())], "no prompt");

    f.w.send("/rename ");
    f.w.keys("enter");
    let (header, _) = f.w.block("palette").expect("no prompt after /rename");
    assert!(header.starts_with("prompt \"Rename conversation\" text=\"Fake\""), "the prompt: {header:?}");
    f.w.action("select_all");
    f.w.send("Fixed");
    f.w.action("picker_confirm");
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fixed\""));
    assert_eq!(f.calls(0), [Call::SetTitle("Fixed".into())]);
}

/// `/clear` on a working agent opens the confirmation naming it, Cancel
/// focused; escape leaves the turn, focus back in the prompt; tab, enter
/// clears. The clear landing drops the tab's manual title, and the notice
/// line says where the earlier conversation is.
#[test]
fn clear_asks_first_while_working_and_its_landing_drops_the_manual_title() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.zones.borrow()[0].clears.set(true);
    f.feed(0, &[ready()]);
    f.w.action("rename_tab");
    f.w.send("Build");
    f.w.action("picker_confirm");
    f.feed(0, &[added(1, user("go")), working()]);
    f.calls(0);

    f.w.send("/clear");
    f.w.keys("enter");
    let zone = f.w.agent_line().split_whitespace().find_map(|field| field.strip_prefix("zone=")).map(str::to_string);
    let zone = zone.expect("the agent line names its zone");
    assert_eq!(f.w.line("confirm"), Some(format!("clear target=zone:{zone} busy={zone}:working")), "the dump:\n{}", f.w.dump());
    assert_eq!(f.w.focus(), "confirm stop=cancel", "Cancel has focus");
    f.w.keys("escape");
    assert_eq!(f.w.line("confirm"), None);
    assert_eq!(f.w.focus(), "agent stop=prompt", "focus back in the prompt");
    assert!(f.calls(0).is_empty(), "nothing sent");

    f.w.send("/clear");
    f.w.keys("enter");
    f.w.keys("tab enter");
    assert_eq!(f.w.line("confirm"), None);
    assert!(matches!(f.calls(0).as_slice(), [Call::Clear(Some(_))]), "the clear, with the profile's restart");

    f.feed(0, &[Event::Cleared { through: crate::agent::transcript::EntryId(1), listed: true }, ready()]);
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fake\""), "the manual title went");
    let config = f.w.line("config").unwrap_or_default();
    assert!(config.contains("Started a new conversation."), "the notice: {config}");
}

// ---- Rewind, Fork and the conversations palette's index
// (`agents-air-session-management`, tasks 6.3 and 6.4) ----

/// User entry `id` saying `text`, with a point that allows `uses`.
fn pointed(id: u64, text: &str, uses: crate::agent::transcript::PointUse) -> Event {
    let point = crate::agent::transcript::Point { cursor: format!("c{id}"), uses };
    added(id, Entry::User { text: text.into(), attachments: Vec::new(), point: Some(point), steered: false })
}

/// The zone's conversation, `sess-1`, which forks, in the home directory
/// (where the launch put the zone, so the zone lists its profile's
/// conversations itself).
fn forking() -> Event {
    let home = dirs::home_dir().map(|home| home.display().to_string()).unwrap_or_default();
    let conversation = Conversation {
        id: "sess-1".into(),
        cwd: home,
        continuation: Continuation::Resume,
        title: None,
        usage: None,
        retitle: false,
        fork: true,
        details: Default::default(),
    };
    Event::Conversation { conversation }
}

impl FakeAgents {
    /// [`FakeAgents::linked`] in the home directory, where a launch puts
    /// an agent zone: the zone lists its profile's conversations itself.
    fn at_home() -> Self {
        Self::linked(FAKE_PROFILE, dirs::home_dir().expect("a home directory"))
    }

    /// An agent tab of `Fake` whose core manages, its conversation forking
    /// and idle after one pointed message, "Fix the test", and the
    /// agent's answer: the zone's id as the dump names it.
    fn managed(&mut self) -> String {
        self.w.launch_profile("Fake");
        self.zones.borrow()[0].manages.set(true);
        let both = crate::agent::transcript::PointUse::ForkAndRewind;
        self.feed(0, &[ready(), forking(), pointed(1, "Fix the test", both), added(2, agent("Done.")), ended()]);
        self.calls(0);
        let zone = self.w.agent_line().split_whitespace().find_map(|field| field.strip_prefix("zone=")).map(str::to_string);
        zone.expect("the agent line names its zone")
    }

    /// The last request zone `n` made.
    fn last_request(&self, n: usize) -> brindle_remote_protocol::RequestId {
        self.zones.borrow()[n].last_request()
    }

    /// Zone `n`'s answer to `request`.
    fn reply(&mut self, n: usize, request: brindle_remote_protocol::RequestId, outcome: Result<(), &str>) {
        self.zones.borrow_mut()[n].sink.reply(request, outcome.map_err(Into::into));
        self.w.settle_agents();
    }

    /// Zone `n` lists `rows` (id, title) for `request`, with the index.
    fn list(&mut self, n: usize, request: brindle_remote_protocol::RequestId, rows: &[(&str, &str)]) {
        let conversations = rows
            .iter()
            .map(|(id, title)| brindle_remote_protocol::client::ListedConversation {
                id: (*id).into(),
                title: Some((*title).into()),
                ..Default::default()
            })
            .collect();
        let page = crate::server::agent::ConversationPage { conversations, next: None, index: true };
        self.zones.borrow_mut()[n].sink.conversations(request, page);
        self.w.settle_agents();
    }
}

/// Task 6.3: a press on Rewind opens the confirmation, Cancel focused,
/// with its dump line, and sends nothing; escape closes it. Rewind in it
/// sends `AGENT_REWIND`, and the `OK` puts the message's text back into
/// the empty prompt input.
#[test]
fn rewind_asks_first_and_its_answer_restores_the_draft() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    let zone = f.managed();
    f.w.press("rewind:1");
    assert_eq!(f.w.line("confirm"), Some(format!("rewind target=zone:{zone} entry=1")), "the dump:\n{}", f.w.dump());
    assert_eq!(f.w.focus(), "confirm stop=cancel", "Cancel has focus");
    f.w.keys("escape");
    assert_eq!(f.w.line("confirm"), None);
    assert!(f.calls(0).is_empty(), "nothing sent");

    f.w.press("rewind:1");
    f.w.keys("tab enter");
    assert_eq!(f.w.line("confirm"), None);
    assert_eq!(f.calls(0), [Call::Rewind(1)]);
    let request = f.last_request(0);
    f.reply(0, request, Ok(()));
    assert_eq!(f.w.focus(), "agent stop=prompt", "focus back in the prompt");
    assert!(f.w.input().is_some_and(|input| input.contains("Fix the test")), "the draft: {:?}", f.w.input());
}

/// Task 6.3: a refused rewind cuts nothing, and the notice line gives the
/// reason; the palette action reaches the same confirmation.
#[test]
fn a_refused_rewind_shows_its_reason_and_the_palette_action_asks_too() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    let zone = f.managed();
    f.w.action("agent_rewind");
    assert_eq!(f.w.list_rows(), ["Fix the test"], "the rewind palette's rows");
    f.w.action("picker_confirm");
    assert_eq!(f.w.line("confirm"), Some(format!("rewind target=zone:{zone} entry=1")));
    f.w.keys("tab enter");
    assert_eq!(f.calls(0), [Call::Rewind(1)]);
    let request = f.last_request(0);
    f.reply(0, request, Err("session 1: background work is running, and rewinding would stop it"));
    let config = f.w.line("config").unwrap_or_default();
    assert!(
        config.contains("the conversation wasn't rewound: background work is running, and rewinding would stop it"),
        "the notice: {config}"
    );
}

/// Task 6.4: the command palette lists Rewind Agent Conversation… and
/// Fork Agent Conversation… only while the zone's core manages.
#[test]
fn the_rewind_and_fork_commands_follow_the_cores_manage() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.managed();
    let listed = |f: &mut FakeAgents| {
        f.w.action("open_command_palette");
        f.w.send("Agent Conversation");
        let rows = f.w.palette_labels();
        f.w.keys("escape");
        rows
    };
    let rows = listed(&mut f);
    assert!(rows.iter().any(|row| row == "Rewind Agent Conversation…"), "{rows:?}");
    assert!(rows.iter().any(|row| row == "Fork Agent Conversation…"), "{rows:?}");
    assert!(!rows.iter().any(|row| row.starts_with("Archive") || row.starts_with("Rename Agent")), "{rows:?}");
    f.zones.borrow()[0].manages.set(false);
    f.feed(0, &[ended()]);
    let rows = listed(&mut f);
    assert!(!rows.iter().any(|row| row.starts_with("Rewind") || row.starts_with("Fork")), "{rows:?}");
}

/// Task 6.3: a press on Fork sends `AGENT_FORK` at once; `AGENT_FORKED`
/// asks where the fork opens, and Split Right opens a zone continuing it
/// in its directory.
#[test]
fn a_fork_asks_where_it_opens_and_continues_there() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.managed();
    f.w.press("fork:1");
    assert_eq!(f.calls(0), [Call::Fork(Some(1))]);
    let request = f.last_request(0);
    let forked = crate::server::agent::ForkedConversation { id: "fork-1".into(), cwd: "/home/u/src".into() };
    f.zones.borrow_mut()[0].sink.forked(request, forked);
    f.w.settle_agents();
    assert_eq!(f.w.palette_labels(), ["Split Right", "Split Down", "New Tab"], "the dump:\n{}", f.w.dump());
    f.starts.take_agents();
    f.w.action("picker_confirm");
    let asked = f.starts.take_agents();
    let [NewAgent::Continuing { conversation, cwd, .. }] = asked.as_slice() else { panic!("not one continue: {asked:?}") };
    assert_eq!((conversation.as_str(), cwd.as_deref()), ("fork-1", Some(Path::new("/home/u/src"))));
    assert_eq!(f.w.line("palette"), None, "the question closed");
}

/// Task 6.3: escape at the fork's question opens nothing, and the notice
/// line says the fork is under Agent Conversations…; the whole
/// conversation forks from the fork palette.
#[test]
fn escape_at_a_forks_question_says_where_the_fork_is() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.managed();
    f.w.action("agent_fork");
    assert_eq!(f.w.list_rows(), ["Whole conversation", "Fix the test"], "the fork palette's rows");
    f.w.action("picker_confirm");
    assert_eq!(f.calls(0), [Call::Fork(None)]);
    let request = f.last_request(0);
    let forked = crate::server::agent::ForkedConversation { id: "fork-2".into(), cwd: "/home/u/src".into() };
    f.zones.borrow_mut()[0].sink.forked(request, forked);
    f.w.settle_agents();
    f.starts.take_agents();
    f.w.keys("escape");
    assert!(f.starts.take_agents().is_empty(), "nothing opened");
    let config = f.w.line("config").unwrap_or_default();
    assert!(config.contains("The fork wasn't opened. It's under Agent Conversations…"), "the notice: {config}");
}

/// Task 6.4: the archived stage. With the index, the list ends with
/// Archived conversations…, which lists the archived ones under its own
/// title; escape lists the active ones again. Choosing an archived one
/// unarchives it first, and the notice says so before it opens; a refused
/// unarchive opens nothing.
#[test]
fn the_archived_stage_lists_and_unarchives_before_opening() {
    let mut f = FakeAgents::at_home();
    f.managed();
    f.w.action("agent_conversations");
    assert_eq!(f.calls(0), [Call::List(None)]);
    let request = f.last_request(0);
    f.list(0, request, &[("c1", "First")]);
    assert_eq!(f.w.palette_labels(), ["First", "Archived conversations…"]);
    assert!(f.w.conversations_line().is_some_and(|line| line.contains(" index=yes")), "{:?}", f.w.conversations_line());

    f.w.send("Archived");
    f.w.action("picker_confirm");
    assert_eq!(f.calls(0), [Call::ListArchived(None)]);
    let request = f.last_request(0);
    f.list(0, request, &[("a1", "Old"), ("a2", "Older")]);
    assert!(f.w.conversations_line().is_some_and(|line| line.contains(" archived=yes")), "{:?}", f.w.conversations_line());
    assert_eq!(f.w.palette_labels(), ["Old", "Older"]);
    let title = |f: &mut FakeAgents| {
        f.w.ws.read_with(f.w.cx, |ws, cx| {
            let view = ws.palette.view().expect("the palette").clone();
            let input = view.read(cx).input(cx);
            let input = input.read(cx);
            (input.placeholder().to_string(), input.name().map(|name| name.to_string()))
        })
    };
    let (placeholder, name) = title(&mut f);
    assert!(placeholder.starts_with("Archived Fake conversations in "), "the stage's title: {placeholder}");
    assert_eq!(name.as_deref(), Some(placeholder.as_str()), "the filter is named as the title");

    // A refused unarchive opens nothing.
    f.w.action("picker_confirm");
    assert_eq!(f.calls(0), [Call::Archive("a1".into(), false)]);
    let request = f.last_request(0);
    f.reply(0, request, Err("session 1: Session not found: a1"));
    assert!(f.w.line("config").unwrap_or_default().contains("Session not found: a1"), "the reason");
    assert_eq!(f.w.palette_labels(), ["Old", "Older"], "the palette stays");

    // Unarchived, then opened: the zone's agent runs, so it asks where.
    f.w.action("picker_confirm");
    assert_eq!(f.calls(0), [Call::Archive("a1".into(), false)]);
    let request = f.last_request(0);
    f.reply(0, request, Ok(()));
    assert!(f.w.line("config").unwrap_or_default().contains("Unarchived Old"), "the notice");
    assert_eq!(f.w.palette_labels(), ["Split Right", "Split Down", "New Tab"]);

    // Escape: the archived list, then the active one again.
    f.w.keys("escape");
    assert_eq!(f.w.palette_labels(), ["Old", "Older"]);
    f.w.keys("escape");
    assert_eq!(f.calls(0), [Call::List(None)]);
    assert!(f.w.conversations_line().is_some_and(|line| !line.contains("archived=yes")), "{:?}", f.w.conversations_line());
    assert!(title(&mut f).0.starts_with("Fake conversations in "), "the active list's title again");
}

/// Task 6.4: the row menu (G24). Shift-F10 on a row opens Rename… and
/// Archive with its dump line naming the row, and escape closes it,
/// leaving the palette; Archive sends `AGENT_ARCHIVE`, the notice says
/// where it went and the list is asked for again. On a row a zone shows,
/// Archive is disabled with why; the More… row, the Archived row and the
/// archived stage's rows (Rename… and Unarchive) follow.
#[test]
fn a_rows_menu_archives_and_unarchives_and_refuses_an_open_row() {
    let mut f = FakeAgents::at_home();
    f.managed();
    f.w.action("agent_conversations");
    let request = f.last_request(0);
    f.calls(0);
    f.list(0, request, &[("c1", "First"), ("sess-1", "This one")]);

    f.w.keys("shift-f10");
    assert_eq!(f.w.line("menu"), Some("items=Rename…|Archive highlighted=none row=0".into()), "the dump:\n{}", f.w.dump());
    f.w.keys("escape");
    assert_eq!(f.w.line("menu"), None, "the menu closed");
    assert_eq!(f.w.palette_labels(), ["First", "This one", "Archived conversations…"]);
    assert_eq!(f.w.focus(), "palette", "focus back in the palette");
    // A right press on a row opens its menu too.
    f.w.right_click("palette-row:1");
    assert!(f.w.line("menu").is_some_and(|line| line.ends_with(" row=1")), "the dump:\n{}", f.w.dump());
    f.w.keys("escape");
    f.w.keys("up");

    // The open row: Archive disabled, saying why.
    f.w.keys("down shift-f10");
    let (header, rows) = f.w.block("menu").expect("the open row's menu");
    assert_eq!(header, "items=Rename…|[Archive] highlighted=none row=1");
    assert!(rows.iter().any(|row| row == "Archive  close its zone first"), "{rows:?}");
    f.w.keys("escape");
    // None on the Archived row.
    f.w.keys("down shift-f10");
    assert_eq!(f.w.line("menu"), None, "no menu on the Archived row");

    // Archive on the first row.
    f.w.keys("up up shift-f10 down down enter");
    assert_eq!(f.calls(0), [Call::Archive("c1".into(), true)], "the dump:\n{}", f.w.dump());
    let request = f.last_request(0);
    f.reply(0, request, Ok(()));
    let config = f.w.line("config").unwrap_or_default();
    assert!(config.contains("Archived First. It's under Archived conversations…"), "the notice: {config}");
    assert_eq!(f.calls(0), [Call::List(None)], "listed again");

    // An agent's refusal: the notice line, the palette staying open.
    let request = f.last_request(0);
    f.list(0, request, &[("c2", "Second")]);
    f.w.keys("shift-f10 down down enter");
    assert_eq!(f.calls(0), [Call::Archive("c2".into(), true)]);
    let request = f.last_request(0);
    f.reply(0, request, Err("session 1: thread_active_writer"));
    assert!(f.w.line("config").unwrap_or_default().contains("thread_active_writer"));
    assert_eq!(f.w.palette_labels(), ["Second", "Archived conversations…"], "the palette stays");

    // The archived stage's menu: Rename… and Unarchive.
    f.w.send("Archived");
    f.w.action("picker_confirm");
    let request = f.last_request(0);
    f.calls(0);
    f.list(0, request, &[("a1", "Old")]);
    f.w.keys("shift-f10");
    assert_eq!(f.w.line("menu"), Some("items=Rename…|Unarchive highlighted=none row=0".into()));
    f.w.keys("down down enter");
    assert_eq!(f.calls(0), [Call::Archive("a1".into(), false)]);
    let request = f.last_request(0);
    f.reply(0, request, Ok(()));
    assert!(f.w.line("config").unwrap_or_default().contains("Unarchived Old"));
    assert_eq!(f.calls(0), [Call::ListArchived(None)], "the archived stage listed again");
}

/// Task 6.4: Rename… asks in the "Rename conversation" prompt, holding the
/// row's title; its title goes as `AGENT_RENAME`, the palette comes back,
/// and once the agent answers it lists again. Escape at the prompt gives
/// the palette back unchanged.
#[test]
fn a_rows_rename_asks_for_the_title_and_lists_again() {
    let mut f = FakeAgents::at_home();
    f.managed();
    f.w.action("agent_conversations");
    let request = f.last_request(0);
    f.calls(0);
    f.list(0, request, &[("c1", "First")]);

    f.w.keys("shift-f10 down enter");
    assert!(f.w.dump().contains("Rename conversation"), "the prompt:\n{}", f.w.dump());
    assert!(f.w.input().is_some_and(|input| input.contains("First")), "the row's title: {:?}", f.w.input());
    f.w.keys("escape");
    assert_eq!(f.w.palette_labels(), ["First", "Archived conversations…"], "the palette back");
    assert!(f.calls(0).is_empty());

    f.w.keys("shift-f10 down enter");
    f.w.send("Renamed");
    f.w.keys("enter");
    assert_eq!(f.calls(0), [Call::Rename("c1".into(), "Renamed".into())]);
    assert_eq!(f.w.palette_labels(), ["First", "Archived conversations…"], "the palette back");
    let request = f.last_request(0);
    f.reply(0, request, Ok(()));
    assert_eq!(f.calls(0), [Call::List(None)], "listed again");
}

// ---- background work (OpenSpec change `agents-air-background-work`, 6.3) ----

/// The background-work commands of the command palette, in its order.
const BACKGROUND_COMMANDS: [&str; 7] = [
    "Back to Main Conversation",
    "Next Subagent",
    "Previous Subagent",
    "Stop Background Task…",
    "Pause Agent Goal",
    "Resume Agent Goal",
    "Clear Agent Goal",
];

impl FakeAgents {
    /// The background-work commands the command palette lists now.
    fn background_commands(&mut self) -> Vec<String> {
        self.w.action("open_command_palette");
        let rows = self.w.palette_labels();
        self.w.keys("escape");
        rows.into_iter().filter(|row| BACKGROUND_COMMANDS.contains(&row.as_str())).collect()
    }
}

fn subagent(thread: u32) -> Event {
    use crate::agent::transcript::{Child, ChildState, ThreadId};
    Event::Child {
        child: Child {
            thread: ThreadId(thread),
            parent: None,
            name: format!("explorer {thread}"),
            task: String::new(),
            call: None,
            state: ChildState::Running,
        },
    }
}

fn background_task(id: &str, stoppable: bool) -> Event {
    use crate::agent::transcript::{BackgroundTask, TaskKind, TaskState};
    Event::Task {
        task: BackgroundTask {
            id: id.into(),
            thread: None,
            name: format!("task {id}"),
            kind: TaskKind::Shell,
            description: None,
            summary: None,
            output: None,
            call: None,
            state: TaskState::Running,
            stoppable,
        },
    }
}

fn goal_event(status: crate::agent::transcript::GoalStatus) -> Event {
    use crate::agent::transcript::{Goal, GoalAction};
    Event::Goal {
        goal: Some(Goal {
            objective: "ship it".into(),
            status,
            tokens: None,
            budget: None,
            seconds: None,
            actions: vec![GoalAction::Pause, GoalAction::Resume, GoalAction::Clear],
        }),
    }
}

/// Task 6.3: each background-work command is listed only while it
/// applies: none in a zone without background work; Next and Previous
/// Subagent with a subagent, Back to Main Conversation while one shows;
/// Stop Background Task… while a task can be stopped; Pause while the
/// goal is active and Resume while paused, Clear with either. Each sends
/// its request.
#[test]
fn the_background_work_commands_follow_the_zone_and_send_their_requests() {
    use crate::agent::transcript::{GoalAction, GoalStatus};
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user("go")), added(2, agent("On it."))]);
    f.calls(0);
    assert!(f.background_commands().is_empty(), "nothing applies yet");

    f.feed(0, &[subagent(1), background_task("t1", false)]);
    assert_eq!(f.background_commands(), ["Next Subagent", "Previous Subagent"], "a task the agent can't stop isn't listed");
    f.w.action("agent_next_subagent");
    assert_eq!(f.calls(0), [Call::Watch(Some(1))]);
    assert_eq!(f.background_commands(), ["Back to Main Conversation", "Next Subagent", "Previous Subagent"]);
    f.w.action("agent_back_to_main");
    assert_eq!(f.calls(0), [Call::Watch(None)]);
    f.w.action("agent_previous_subagent");
    assert_eq!(f.calls(0), [Call::Watch(Some(1))], "from main, Previous shows the newest");
    f.w.action("agent_back_to_main");
    f.calls(0);

    f.feed(0, &[background_task("t1", true), background_task("t2", true)]);
    assert!(f.background_commands().contains(&"Stop Background Task…".to_string()));
    f.w.action("agent_stop_task");
    let (_, rows) = f.w.palette_list().expect("the stop palette");
    assert_eq!(rows.iter().map(|row| super::label(row).to_string()).collect::<Vec<_>>(), ["task t1", "task t2"]);
    f.w.keys("down");
    f.w.action("picker_confirm");
    assert_eq!(f.calls(0), [Call::StopTask("t2".into())], "the chosen row's task");
    assert!(f.w.palette_list().is_none(), "the palette closed");

    f.feed(0, &[goal_event(GoalStatus::Active)]);
    let goal: Vec<String> = f.background_commands().into_iter().filter(|row| row.ends_with("Agent Goal")).collect();
    assert_eq!(goal, ["Pause Agent Goal", "Clear Agent Goal"]);
    f.w.action("agent_pause_goal");
    assert_eq!(f.calls(0), [Call::Goal(GoalAction::Pause)]);
    f.feed(0, &[goal_event(GoalStatus::Paused)]);
    let goal: Vec<String> = f.background_commands().into_iter().filter(|row| row.ends_with("Agent Goal")).collect();
    assert_eq!(goal, ["Resume Agent Goal", "Clear Agent Goal"]);
    f.w.action("agent_resume_goal");
    assert_eq!(f.calls(0), [Call::Goal(GoalAction::Resume)]);
    f.w.action("agent_clear_goal");
    assert_eq!(f.calls(0), [Call::Goal(GoalAction::Clear)]);
    f.feed(0, &[goal_event(GoalStatus::Complete)]);
    let goal: Vec<String> = f.background_commands().into_iter().filter(|row| row.ends_with("Agent Goal")).collect();
    assert_eq!(goal, ["Clear Agent Goal"], "a complete goal can still be cleared");
}

/// OpenSpec change `agents-remote-control`, task 5.2: the palette lists
/// what the zone's `Remote` menu has, in each state, and nothing in a
/// terminal zone; each command does what its row does, and a refusal, or
/// one while the agent works, says why on the notice line, never the link.
#[test]
fn remote_controls_commands_follow_the_zone() {
    use crate::agent::transcript::{RemoteControl, RemoteLink, SlashCommand};
    const LINK: &str = "https://claude.ai/code/session_1";
    let state = |state| Event::RemoteControl { state };
    let on = || state(Some(RemoteControl::On { link: RemoteLink::parse(LINK) }));
    let offers = Event::commands(vec![SlashCommand {
        name: "remote-control".into(),
        description: "d".into(),
        hint: Some("[session name | off]".into()),
        skill: None,
        sets: None,
        prefix: false,
    }]);
    let listed = |f: &mut FakeAgents| -> Vec<String> {
        f.w.action("open_command_palette");
        let rows = f.w.palette_labels();
        f.w.keys("escape");
        rows.into_iter().filter(|row| row.contains("Remote Control")).collect()
    };
    let notice = |f: &mut FakeAgents| f.w.line("config").unwrap_or_default();
    let mut f = FakeAgents::new(FAKE_PROFILE);
    assert!(listed(&mut f).is_empty(), "a terminal zone");
    f.w.launch_profile("Fake");
    f.feed(0, &[ready()]);
    f.calls(0);
    assert!(listed(&mut f).is_empty(), "not offered");

    f.feed(0, &[offers]);
    assert_eq!(listed(&mut f), ["Turn Agent Remote Control On"], "not known");
    f.w.action("agent_remote_control_on");
    assert_eq!(f.calls(0), [Call::RemoteControl(true)]);
    let request = f.last_request(0);
    f.reply(0, request, Err("session 1: the agent is working"));
    assert!(notice(&mut f).contains("Remote Control wasn't changed: the agent is working"), "{}", notice(&mut f));

    f.feed(0, &[state(Some(RemoteControl::Changing { on: true }))]);
    assert!(listed(&mut f).is_empty(), "changing");
    f.feed(0, &[on()]);
    assert_eq!(listed(&mut f), ["Turn Agent Remote Control Off", "Copy Remote Control Link"]);
    f.w.action("copy_remote_control_link");
    assert_eq!(f.w.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(LINK));
    f.w.action("agent_remote_control_off");
    assert_eq!(f.calls(0), [Call::RemoteControl(false)]);

    f.feed(0, &[added(1, user("go")), Event::Turn { state: TurnState::Working }]);
    f.calls(0);
    f.w.action("agent_remote_control_off");
    assert!(f.calls(0).is_empty());
    let said = notice(&mut f);
    assert!(said.contains(crate::agent::model::REMOTE_WHILE_WORKING) && !said.contains("claude.ai"), "{said}");
}

/// [`FAKE_PROFILE`] with a permission rule of each `when`, named, that allows.
fn with_rules(rules: &[(&str, &str)]) -> String {
    let rule = |(name, when): &(&str, &str)| format!("\n[[profiles.rules]]\nname = \"{name}\"\ndecision = \"allow\"\nwhen = '{when}'\n");
    format!("{FAKE_PROFILE}{}", rules.iter().map(rule).collect::<String>())
}

/// OpenSpec change `agents-permission-rules`, task 5.2: a zone gives its
/// session the config's rules once its core says that it takes them, again
/// after a reload that changed them and on a new link, and not after one that
/// didn't; New conversation starts with them, paused while they were.
#[test]
fn a_zone_gives_its_session_the_configs_permission_rules() {
    use crate::agent::transcript::RulesState;
    let one = with_rules(&[("tests", "runs(\"cargo test\")")]);
    let names = |calls: Vec<Call>| -> Vec<Vec<String>> {
        let of = |call: &Call| match call {
            Call::Rules(profile, form) => {
                assert_eq!((profile.as_str(), form.host.as_str(), form.global.rules().len()), ("Fake", "local", 0));
                Some(form.profile.rules().iter().filter_map(|rule| rule.name.clone()).collect())
            }
            _ => None,
        };
        calls.iter().filter_map(of).collect()
    };
    let mut f = FakeAgents::linked(&one, PathBuf::from("/home/u/src"));
    f.w.launch_profile("Fake");
    let rules = f.zones.borrow()[0].rules.clone();
    rules.takes.set(Some(false));
    f.feed(0, &[ready()]);
    assert!(names(f.calls(0)).is_empty(), "an older core");
    assert!(f.w.dump().contains("--- rules rules=not-taken\n"), "the dump:\n{}", f.w.dump());

    rules.takes.set(Some(true));
    f.feed(0, &[added(1, user("go"))]);
    assert_eq!(names(f.calls(0)), [["tests"]]);
    f.feed(0, &[added(2, user("on"))]);
    f.w.rewrite_config(&format!("scrollback_lines = 4000\n{one}"));
    assert!(names(f.calls(0)).is_empty(), "it has these");
    f.w.rewrite_config(&with_rules(&[("tests", "runs(\"cargo test\")"), ("status", "runs(\"git status\")")]));
    assert_eq!(names(f.calls(0)), [["tests", "status"]]);
    rules.relink();
    f.feed(0, &[added(3, user("more"))]);
    assert_eq!(names(f.calls(0)), [["tests", "status"]], "a new link");

    let paused = RulesState { allow: 2, ask: 0, deny: 0, paused: true, broken: Vec::new() };
    let exited = Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    f.feed(0, &[Event::Rules { state: Some(paused) }, exited]);
    let agent = f.zones.borrow()[0].agent.clone();
    agent.update(f.w.cx, |agent, cx| agent.new_conversation(cx));
    f.w.settle_agents();
    let starts = f.zones.borrow()[0].take_starts();
    let [crate::agent::test_support::Start::Spawn(request)] = starts.as_slice() else { panic!("one new session: {starts:?}") };
    let form = request.rules.as_ref().expect("the start has them");
    assert_eq!((form.profile.rules().len(), request.rules_paused), (2, true));
}

/// Task 5.3: a reload says what changed in the rules, and what a rule may do
/// that its writer didn't mean, once; a rule with an error is on the config
/// line, and the change says no names of a list that can't be used.
#[test]
fn a_reload_says_what_changed_in_the_permission_rules() {
    let mut w = Window::new(FAKE_PROFILE);
    let lines = |w: &mut Window| -> Vec<String> { w.lines_of("config").iter().map(|line| line.replace("\\\"", "\"")).collect() };
    assert!(lines(&mut w).is_empty());
    let tests = ("tests", "runs(\"cargo test\")");
    w.rewrite_config(&with_rules(&[tests]));
    assert_eq!(lines(&mut w), ["\"Permission rules changed: 1 new (allow \"tests\")\""]);
    w.action("dismiss_notices");
    w.rewrite_config(&format!("scrollback_lines = 4000\n{}", with_rules(&[tests])));
    assert!(lines(&mut w).is_empty(), "no change of the rules");

    let broad = with_rules(&[tests, ("all", "true")]);
    w.rewrite_config(&broad);
    let said = lines(&mut w).join("\n");
    assert!(said.contains("Permission rule \"all\", line 15: Allows everything Brindle can read whole"), "{said}");
    assert!(said.contains("Permission rules changed: 1 new (allow \"all\")"), "{said}");
    w.action("dismiss_notices");
    w.rewrite_config(&format!("scrollback_lines = 4000\n{broad}"));
    assert!(lines(&mut w).is_empty(), "the warning was said");

    w.rewrite_config(&with_rules(&[tests, ("all", "nonsense(")]));
    let said = lines(&mut w).join("\n");
    assert!(said.contains("profile \"Fake\": permission rule 2 \"all\" (line "), "{said}");
    w.action("dismiss_notices");
    w.rewrite_config("[[profiles]\n");
    let said = lines(&mut w).join("\n");
    assert!(said.contains("Permission rules allow nothing until the config can be read"), "{said}");
}

/// Task 6.2: the palette lists the two commands as the `Rules` menu has them,
/// each does what its row does, and a refusal goes to the notice line.
#[test]
fn the_permission_rules_commands_follow_the_zone() {
    use crate::agent::transcript::RulesState;
    let state = |paused| Event::Rules { state: Some(RulesState { allow: 1, ask: 0, deny: 0, paused, broken: Vec::new() }) };
    let listed = |f: &mut FakeAgents| -> Vec<String> {
        f.w.action("open_command_palette");
        let rows = f.w.palette_labels();
        f.w.keys("escape");
        rows.into_iter().filter(|row| row.contains("Permission Rules")).collect()
    };
    let mut f = FakeAgents::new(FAKE_PROFILE);
    assert!(listed(&mut f).is_empty(), "a terminal zone");
    f.w.launch_profile("Fake");
    f.zones.borrow()[0].rules.takes.set(Some(true));
    f.feed(0, &[ready()]);
    f.calls(0);
    assert!(listed(&mut f).is_empty(), "no rules");
    f.feed(0, &[state(false)]);
    assert_eq!(listed(&mut f), ["Pause Permission Rules"]);
    f.w.action("agent_pause_rules");
    assert_eq!(f.calls(0), [Call::PauseRules(true)]);
    let request = f.last_request(0);
    f.reply(0, request, Err("session 7: the session has no permission rules"));
    let said = f.w.line("config").unwrap_or_default();
    assert!(said.contains("the permission rules weren't changed: the session has no permission rules"), "{said}");
    f.feed(0, &[state(true)]);
    assert_eq!(listed(&mut f), ["Resume Permission Rules"]);
    f.w.action("agent_resume_rules");
    assert_eq!(f.calls(0), [Call::PauseRules(false)]);
}

/// Task 6.3: a refused task stop puts the agent's words on the notice
/// line.
#[test]
fn a_refused_task_stop_says_why_on_the_notice_line() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user("go")), background_task("t1", true)]);
    f.calls(0);
    f.w.action("agent_stop_task");
    f.w.action("picker_confirm");
    assert_eq!(f.calls(0), [Call::StopTask("t1".into())]);
    let request = f.last_request(0);
    f.reply(0, request, Err("session 1: the task already ended"));
    let config = f.w.line("config").unwrap_or_default();
    assert!(config.contains("task t1 wasn't stopped: the task already ended"), "the notice: {config}");
}

// ---- sent files (OpenSpec change `agents-mcp-server`, decision 14) ----

/// `Show Sent File in Folder…`, the keyboard's way to a sent file: listed
/// only while the conversation shown has a file that leads somewhere, each
/// file once and the newest first, and the one chosen is shown by the folder
/// opener. A file that is gone says so on the notice line too, since its row
/// may be out of view.
#[cfg(unix)]
#[test]
fn a_sent_file_is_shown_in_its_folder_from_the_palette() {
    use crate::agent::transcript::{NotShown, Original, SentFile, SentFiles, SentPath, SentState};
    use gpui::BorrowAppContext as _;
    const COMMAND: &str = "Show Sent File in Folder…";
    let dir = crate::test_support::TempDir::new("sent-palette");
    let log = dir.join("shown.txt");
    let opener = dir.join("opener");
    crate::test_support::write_executable(&opener, &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n", log.display()));
    let path = |name: &str| dir.join(name).display().to_string();
    let file = |name: &str| {
        let original = Original { path: Some(path(name)), bytes: 1, modified: None };
        SentFile::new(SentPath::new(&path(name)), SentState::There { original, copy: Default::default() })
    };
    let sent = |files: Vec<SentFile>| Entry::Sent { caption: None, files: SentFiles::Looked { files } };
    for name in ["a.png", "b.png"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.cx.update(|_, cx| {
        cx.update_global::<Settings, _>(|settings, _| {
            settings.set_folder_opener(crate::settings::FolderOpener::Program(opener.display().to_string()))
        })
    });
    f.w.launch_profile("Fake");
    let listed = |f: &mut FakeAgents| {
        f.w.action("open_command_palette");
        let rows = f.w.palette_labels();
        f.w.keys("escape");
        rows.iter().any(|row| row == COMMAND)
    };
    let missing = SentFile::new(SentPath::new("/p/never.png"), SentState::NotShown { why: NotShown::Missing });
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent(vec![missing]))]);
    assert!(!listed(&mut f), "nothing leads anywhere");
    f.w.action("agent_show_sent_file");
    assert!(f.w.palette_list().is_none(), "and no empty list opens");

    f.feed(0, &[added(3, sent(vec![file("a.png"), file("b.png")])), added(4, sent(vec![file("gone.png"), file("a.png")]))]);
    assert!(listed(&mut f));
    f.w.action("agent_show_sent_file");
    let rows = f.w.list_rows();
    assert_eq!(rows.iter().map(|row| super::label(row)).collect::<Vec<_>>(), ["gone.png", "a.png", "b.png"]);
    assert!(rows[1].contains(&path("a.png")), "by its path too: {rows:?}");
    f.w.keys("down down");
    f.w.action("picker_confirm");
    assert!(f.w.palette_list().is_none(), "the palette closed");
    let shown = crate::test_support::wait::until("the folder opener ran", std::time::Duration::from_secs(10), || {
        f.w.settle();
        std::fs::read_to_string(&log).ok().filter(|shown| !shown.is_empty())
    });
    assert_eq!(shown.lines().collect::<Vec<_>>(), [path("b.png")]);

    f.w.action("agent_show_sent_file");
    f.w.action("picker_confirm");
    let said = crate::test_support::wait::until("the notice line says why", std::time::Duration::from_secs(10), || {
        f.w.settle();
        f.w.line("config").filter(|line| line.contains("no longer kept"))
    });
    assert!(said.contains("gone.png in its folder"), "{said}");
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 1, "no program ran for it");
}

/// A picture the server kept a copy of, as a sent-files entry holds it.
fn kept_picture(path: &str, id: u64, width: u32, height: u32) -> crate::agent::transcript::SentFile {
    use crate::agent::transcript::{ImageType, Original, Picture, SentCopy, SentFile, SentId, SentPath, SentState, StoreName};
    let store = StoreName::new("20261223-0000000000000001").expect("a store's name");
    let picture = Picture::new(ImageType::Png, width, height);
    let original = Original { path: Some(path.into()), bytes: 4, modified: None };
    SentFile::new(SentPath::new(path), SentState::There { original, copy: SentCopy::Kept { store, id: SentId(id), picture } })
}

fn sent_entry(files: Vec<crate::agent::transcript::SentFile>) -> Entry {
    Entry::Sent { caption: None, files: crate::agent::transcript::SentFiles::Looked { files } }
}

/// OpenSpec change `agents-sent-files`, "The image view": a press on a
/// thumbnail opens its image with its place, the arrow keys, `<` and `>`
/// step through the images of every send and stop at the ends, Escape closes
/// it during a turn and the turn goes on, and a permission request that
/// arrives while it is open closes it, so the request isn't hidden.
#[test]
fn a_sent_picture_opens_its_view_which_steps_and_closes() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    let pictures = vec![kept_picture("/p/a.png", 1, 640, 480), kept_picture("/p/b.png", 2, 480, 640)];
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(pictures)), added(3, sent_entry(vec![kept_picture("/p/c.png", 3, 100, 100)]))]);
    let dump = f.w.dump();
    assert!(dump.contains("--- sent entry=2 index=0 name=\"a.png\" path=\"/p/a.png\" bytes=4 type=png width=640 height=480 thumbnail="), "{dump}");
    assert!(!dump.contains("--- image-view"), "closed: {dump}");

    f.w.press("1/sent:2.1");
    let view = |f: &mut FakeAgents| f.w.dump().lines().find(|line| line.starts_with("--- image-view")).map(str::to_string);
    assert_eq!(view(&mut f).as_deref(), Some("--- image-view entry=2 index=1 at=2 of=3 state=loading name=\"b.png\""));
    assert_eq!(f.w.line("focus").as_deref().map(|line| line.contains("image-view")), Some(true), "focus went in: {}", f.w.dump());
    for (keys, at) in [("right", 3), ("right", 3), ("left", 2), ("left", 1), ("left", 1), (">", 2), ("<", 1)] {
        f.w.keys(keys);
        let said = view(&mut f).unwrap_or_default();
        assert!(said.contains(&format!("at={at} of=3")), "{keys}: {said}");
    }
    // A press on the next button steps too.
    f.w.press("1/image-view:next");
    assert!(view(&mut f).is_some_and(|said| said.contains("at=2 of=3")));
    // Escape closes it during a turn, which goes on.
    f.feed(0, &[Event::Turn { state: TurnState::Working }]);
    f.w.keys("escape");
    assert_eq!(view(&mut f), None, "{}", f.w.dump());
    assert!(f.w.dump().contains("turn=working"), "the turn goes on: {}", f.w.dump());
    // Show in Folder and close are named stops.
    f.w.press("1/sent:3.0");
    assert!(view(&mut f).is_some_and(|said| said.contains("at=3 of=3")));
    f.w.press("1/image-view:close");
    assert_eq!(view(&mut f), None);
}

/// "From the keyboard": `Open Sent Image` opens the newest picture of the
/// conversation shown, the arrows reach the others, and it is listed only
/// while there is one. Escape gives focus back to the prompt, also when it
/// was run a second time from the view.
#[test]
fn the_newest_sent_picture_opens_from_the_keyboard() {
    const COMMAND: &str = "Open Sent Image";
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    let listed = |f: &mut FakeAgents| {
        f.w.action("open_command_palette");
        let rows = f.w.palette_labels();
        f.w.keys("escape");
        rows.iter().any(|row| row == COMMAND)
    };
    let view = |f: &mut FakeAgents| f.w.dump().lines().find(|line| line.starts_with("--- image-view")).map(str::to_string);
    let mut text = kept_picture("/p/notes.txt", 9, 1, 1);
    let crate::agent::transcript::SentState::There { copy: crate::agent::transcript::SentCopy::Kept { picture, .. }, .. } = &mut text.state else {
        panic!("it is there")
    };
    *picture = None;
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(vec![text.clone()]))]);
    assert!(!listed(&mut f), "a file that is no picture");
    f.w.action("agent_open_sent_image");
    assert_eq!(view(&mut f), None);
    let pictures = vec![kept_picture("/p/a.png", 1, 640, 480), kept_picture("/p/b.png", 2, 480, 640), text];
    f.feed(0, &[added(3, sent_entry(pictures))]);
    assert!(listed(&mut f));
    f.w.action("agent_open_sent_image");
    assert!(view(&mut f).is_some_and(|said| said.contains("entry=3 index=1 at=2 of=2")), "{}", f.w.dump());
    f.w.keys("left");
    assert!(view(&mut f).is_some_and(|said| said.contains("at=1 of=2")));
    f.w.action("agent_open_sent_image");
    assert!(view(&mut f).is_some_and(|said| said.contains("at=2 of=2")));
    f.w.keys("escape");
    assert_eq!((view(&mut f), f.w.focus()), (None, "agent stop=prompt".into()));
}

/// A permission request with one button, `Allow`.
fn allow_request(title: &str) -> Entry {
    let allow = PermissionOption { id: "allow-once".into(), name: "Allow".into(), kind: PermissionKind::AllowOnce, cut: false };
    Entry::Permission { call: None, title: title.into(), description: None, asks: None, options: vec![allow], outcome: None }
}

/// "A key meant for the picture": a request closes the view as the person
/// presses a key. For half a second no key of the view's does anything:
/// Escape doesn't stop the turn, Enter sends no draft, and nothing is typed.
/// After that each one is the conversation's again. What isn't a key of the
/// view's is typed at once.
#[test]
fn a_key_meant_for_the_picture_does_nothing_once_a_request_closed_it() {
    use crate::agent::model::HOLD;
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(vec![kept_picture("/p/a.png", 1, 640, 480)])), Event::Turn { state: TurnState::Working }]);
    f.w.keys("h i");
    f.w.press("1/sent:2.0");
    assert!(f.w.dump().contains("--- image-view"), "{}", f.w.dump());
    f.calls(0);
    f.feed(0, &[added(3, allow_request("Run a command"))]);
    assert!(!f.w.dump().contains("--- image-view"), "the request is not hidden: {}", f.w.dump());
    assert_eq!(f.calls(0), [Call::DropRead(2), Call::ReadSent(1, 0)], "the view's read makes way for the thumbnail's");
    let prompt = |f: &mut FakeAgents| {
        f.w.ws.read_with(f.w.cx, |ws, cx| {
            let view = ws.active_tab()?.zones()?.read(cx).active_content()?.agent_view().cloned()?;
            let area = view.read(cx).prompt().read(cx).area().read(cx);
            Some((area.text().to_string(), area.cursor()))
        })
    };
    let before = prompt(&mut f);
    assert_eq!(before, Some(("hi".to_string(), 2)));
    for key in ["escape", "enter", "space", "left", "right", "<", ">", "tab", "shift-tab"] {
        f.w.keys(key);
        assert_eq!(f.calls(0), [], "{key}");
        assert_eq!(f.w.focus(), "agent stop=prompt", "{key}");
    }
    assert_eq!(prompt(&mut f), before, "nothing was typed, and the caret stays");
    f.w.cx.executor().advance_clock(HOLD * 4 / 5);
    f.w.keys("escape");
    assert_eq!(f.calls(0), [], "within the half second");
    f.w.keys("!");
    assert_ne!(prompt(&mut f), before, "a key that was never the picture's is typed");
    f.w.cx.executor().advance_clock(HOLD / 5);
    f.w.keys("escape");
    assert_eq!(f.calls(0), [Call::Cancel], "half a second on, a key is meant for what is there");
}

/// A picture opened with a request's button focused, while it waits: the
/// person's Escape gives the button focus back, and a request that closes the
/// view gives it to the prompt, so no later key answers what they didn't
/// come back to.
#[test]
fn a_request_that_closes_the_picture_gives_no_button_focus() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(vec![kept_picture("/p/a.png", 1, 640, 480)])), added(3, allow_request("Run a command"))]);
    f.w.keys("tab");
    let button = f.w.focus();
    assert!(button.contains("permission:3"), "{button}");
    f.w.press("1/sent:2.0");
    assert!(f.w.focus().contains("image-view"), "{}", f.w.dump());
    f.w.keys("escape");
    assert_eq!(f.w.focus(), button);
    f.w.press("1/sent:2.0");
    f.feed(0, &[added(4, allow_request("Run another"))]);
    assert_eq!(f.w.focus(), "agent stop=prompt", "{}", f.w.dump());
}

/// A view that the person closed holds no key back: a second Escape is the
/// conversation's.
#[test]
fn a_key_after_the_person_closed_the_picture_is_the_conversations() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(vec![kept_picture("/p/a.png", 1, 640, 480)])), Event::Turn { state: TurnState::Working }]);
    f.w.press("1/sent:2.0");
    f.calls(0);
    f.w.keys("escape");
    assert_eq!(f.calls(0), [Call::DropRead(2), Call::ReadSent(1, 0)], "the view's read makes way for the thumbnail's");
    // Held on, it stops nothing (`agents-stop-own-turn`, decision 6).
    f.w.keys("escape");
    assert_eq!(f.calls(0), [], "the same press");
    f.w.cx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("escape").expect("a keystroke") });
    f.w.keys("escape");
    assert_eq!(f.calls(0), [Call::Cancel]);
}

/// "Another zone": the view open in one zone of a split tab leaves the other
/// zone uncovered and taking input, and a press in the view gives the view
/// the keys again; and a press outside the picture closes it.
#[test]
fn the_image_view_leaves_another_zone_usable_and_a_press_outside_closes_it() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.w.action("split_agent_right");
    f.w.choose_home_directory();
    assert_eq!(f.starts.take_agents().len(), 2, "two zones");
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(vec![kept_picture("/p/a.png", 1, 640, 480), kept_picture("/p/b.png", 2, 480, 640)]))]);
    f.feed(1, &[ready()]);
    let view = |f: &mut FakeAgents| f.w.dump().lines().find(|line| line.starts_with("--- image-view")).map(str::to_string);
    f.w.press("1/sent:2.0");
    assert!(view(&mut f).is_some_and(|said| said.contains("at=1 of=2")), "{}", f.w.dump());
    // The other zone takes the focus and its input.
    f.w.action("focus_zone_right");
    assert_eq!(f.w.focus(), "agent stop=prompt", "the other zone's prompt: {}", f.w.dump());
    f.w.keys("a right");
    assert_eq!(f.w.focus(), "agent stop=prompt", "the keys went to the other zone's prompt");
    assert_eq!(view(&mut f), None, "the dump is of the zone in front, which has no view");
    // The first zone's view is still there: a press in it gives it the
    // keys again, and its picture was not moved by the other zone's keys.
    f.w.press("1/image-view:next");
    f.w.keys("left");
    f.w.action("focus_zone_left");
    assert!(view(&mut f).is_some_and(|said| said.contains("at=1 of=2")), "next moved it, left moved it back: {}", f.w.dump());
    // A press outside the picture, on the bare stage, closes it.
    let zone = f.w.hit_or_panic("zone:1");
    let previous = f.w.hit_or_panic("1/image-view:previous");
    // The padding left of the buttons is the bare stage.
    f.w.cx.simulate_click(gpui::point(zone.x - gpui::px(470.), previous.y), gpui::Modifiers::none());
    f.w.settle();
    f.w.action("focus_zone_left");
    assert_eq!(view(&mut f), None, "{}", f.w.dump());
}

/// Show in Folder of the image view takes the path a row's link takes: an
/// original that is as it was sent is shown by the folder opener, and the
/// view stays open.
#[cfg(unix)]
#[test]
fn show_in_folder_of_the_image_view_shows_the_original() {
    use gpui::BorrowAppContext as _;
    let dir = crate::test_support::TempDir::new("sent-view-show");
    let log = dir.join("shown.txt");
    let opener = dir.join("opener");
    crate::test_support::write_executable(&opener, &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n", log.display()));
    let path = dir.join("a.png").display().to_string();
    std::fs::write(&path, b"abcd").unwrap();
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.cx.update(|_, cx| {
        cx.update_global::<Settings, _>(|settings, _| {
            settings.set_folder_opener(crate::settings::FolderOpener::Program(opener.display().to_string()))
        })
    });
    f.w.launch_profile("Fake");
    f.feed(0, &[ready(), added(1, user("go")), added(2, sent_entry(vec![kept_picture(&path, 1, 640, 480)]))]);
    f.w.press("1/sent:2.0");
    assert!(f.w.dump().contains("--- image-view entry=2 index=0"), "{}", f.w.dump());
    f.w.press("1/image-view:show");
    let shown = crate::test_support::wait::until("the folder opener ran", std::time::Duration::from_secs(10), || {
        f.w.settle();
        std::fs::read_to_string(&log).ok().filter(|shown| !shown.is_empty())
    });
    assert_eq!(shown.lines().collect::<Vec<_>>(), [path.as_str()]);
    assert!(f.w.dump().contains("--- image-view entry=2 index=0"), "the view stays open");
}

// ---- remembered options (OpenSpec change `agents-option-memory`) ----

/// The fake agent profile, remembering its options over its own model.
const REMEMBERING: &str = "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\n\
    command = \"fake-acp\"\nremember_options = true\noptions = { model = \"sonnet\" }\n";

/// The agent's options: its mode and its model, each current as given.
fn mode_and_model(mode: &str, model: &str) -> Event {
    use crate::agent::transcript::{OptionCategory, OptionChoice, OptionControl, SessionOption};
    let select = |id: &str, category, current: &str, values: &[&str]| SessionOption {
        id: id.into(),
        name: id.to_uppercase(),
        description: None,
        category,
        kind: OptionControl::Select {
            current: current.into(),
            choices: values
                .iter()
                .map(|value| OptionChoice {
                    value: (*value).into(),
                    name: (*value).into(),
                    description: None,
                    group: None,
                    efforts: None,
                    mode: None,
                })
                .collect(),
        },
        default: None,
        recommended: None,
    };
    Event::options(vec![
        select("mode", OptionCategory::Mode, mode, &["default", "plan"]),
        select("model", OptionCategory::Model, model, &["sonnet", "opus", "haiku"]),
    ])
}

fn text_option(key: &str, text: &str) -> brindle_remote_protocol::client::StartingOption {
    use brindle_remote_protocol::client::{StartingOption, StartingValue};
    StartingOption { option: key.into(), value: StartingValue::Text { text: text.into() } }
}

impl FakeAgents {
    /// The window under `toml`, each zone made as a spawn makes it, its
    /// start's values pending.
    fn remembering(toml: &str) -> Self {
        Self::making(toml, |asked, cx| {
            let dir = Some(PathBuf::from("/home/u/src"));
            Zone::launched(asked.profile(), asked.first().cloned(), &asked.starting_options(), dir, cx)
        })
    }

    /// The person sets option `option` of zone `n` to `value`, as the
    /// options palette, the footer's menus and option commands do.
    fn choose(&mut self, n: usize, option: &str, value: &str) {
        let agent = self.zones.borrow()[n].agent.clone();
        let value = brindle_remote_protocol::client::OptionValue::Choice { value: value.into() };
        agent.update(self.w.cx, |agent, cx| agent.set_option(option, option.to_uppercase(), value, cx));
        self.w.settle_agents();
    }

    /// Opens a new tab of the profile `name`, and the starting values its
    /// one start sends.
    fn new_tab_starts(&mut self, name: &str) -> Vec<brindle_remote_protocol::client::StartingOption> {
        self.w.launch_profile(name);
        let asked = self.starts.take_agents();
        let [start @ NewAgent::Spawn { .. }] = asked.as_slice() else { panic!("one new conversation: {asked:?}") };
        start.starting_options()
    }

    /// What the app keeps for profile `name`, and whether the store has a
    /// write waiting.
    fn kept(&mut self, name: &str) -> (Vec<crate::agent_options::RememberedValue>, bool) {
        self.w.cx.update(|_, cx| {
            gpui::BorrowAppContext::update_global(cx, |store: &mut crate::session::AgentOptionsStore, _| {
                (store.for_profile(name).to_vec(), store.pending_write().is_some())
            })
        })
    }
}

/// `agents-option-memory` 3.2, "The last model chosen": a model the person
/// chose, once the agent shows it, starts the profile's next tab, over the
/// profile's own; and pending remembered values show under the input. The
/// test window holds no state lock, as a debug run beside the instance
/// doesn't: it writes nothing.
#[test]
fn the_last_model_chosen_starts_the_next_tab() {
    let mut f = FakeAgents::remembering(REMEMBERING);
    assert_eq!(f.new_tab_starts("Fake"), [text_option("model", "sonnet")], "the profile's alone");
    f.feed(0, &[ready(), mode_and_model("default", "sonnet")]);
    f.choose(0, "model", "opus");
    assert_eq!(f.calls(0), [Call::SetOption("model".into(), brindle_remote_protocol::client::OptionValue::Choice { value: "opus".into() })]);
    assert!(f.kept("Fake").0.is_empty(), "not shown yet");
    f.feed(0, &[mode_and_model("default", "opus")]);
    let (kept, write) = f.kept("Fake");
    assert_eq!(kept.iter().map(|value| value.key.as_str()).collect::<Vec<_>>(), ["model"]);
    assert!(!write, "a debug run beside the instance never writes agent-options.toml");

    assert_eq!(f.new_tab_starts("Fake"), [text_option("model", "opus")]);
    let dump = f.w.dump();
    assert!(dump.contains("--- pending-option key=\"model\" value=\"opus\"\n"), "shown pending:\n{dump}");
}

/// "Off by default", "The agent's own change" and "A refused change":
/// none of them is remembered.
#[test]
fn only_the_persons_confirmed_choices_of_a_remembering_profile_count() {
    let plain = REMEMBERING.replace("remember_options = true\n", "");
    let mut f = FakeAgents::remembering(&plain);
    f.new_tab_starts("Fake");
    f.feed(0, &[ready(), mode_and_model("default", "sonnet")]);
    f.choose(0, "model", "opus");
    f.feed(0, &[mode_and_model("default", "opus")]);
    assert!(f.kept("Fake").0.is_empty(), "off by default");
    assert_eq!(f.new_tab_starts("Fake"), [text_option("model", "sonnet")]);

    let mut f = FakeAgents::remembering(REMEMBERING);
    f.new_tab_starts("Fake");
    f.feed(0, &[ready(), mode_and_model("default", "sonnet"), mode_and_model("plan", "sonnet")]);
    assert!(f.kept("Fake").0.is_empty(), "the agent's own change");
    f.choose(0, "model", "opus");
    let request = f.last_request(0);
    f.reply(0, request, Err("session 1: the agent offers no such model"));
    f.feed(0, &[mode_and_model("plan", "sonnet")]);
    assert!(f.kept("Fake").0.is_empty(), "a refused change");
    assert_eq!(f.new_tab_starts("Fake"), [text_option("model", "sonnet")]);
}

/// "Renamed in the settings dialog": the remembered values follow the
/// profile's new name.
#[test]
fn remembered_values_follow_a_rename() {
    let mut f = FakeAgents::remembering(REMEMBERING);
    f.new_tab_starts("Fake");
    f.feed(0, &[ready(), mode_and_model("default", "sonnet")]);
    f.choose(0, "model", "opus");
    f.feed(0, &[mode_and_model("default", "opus")]);
    std::fs::write(f.w.config_path(), REMEMBERING.replace("name = \"Fake\"", "name = \"Fake Two\"")).unwrap();
    f.w.cx.update(|_, cx| crate::request_config_reload(vec![("Fake".into(), "Fake Two".into())], cx));
    f.w.settle();
    assert!(f.kept("Fake").0.is_empty());
    assert_eq!(f.new_tab_starts("Fake Two"), [text_option("model", "opus")]);
}

/// "Continued conversations": a stopped zone continuing a conversation
/// sends no starting value, and its New conversation sends the remembered
/// ones, shown pending.
#[test]
fn a_continue_gets_no_remembered_value_and_a_new_conversation_does() {
    let mut f = FakeAgents::remembering(REMEMBERING);
    f.new_tab_starts("Fake");
    f.feed(0, &[ready(), mode_and_model("default", "sonnet")]);
    f.choose(0, "mode", "plan");
    f.feed(0, &[mode_and_model("plan", "sonnet")]);
    let exited = || Event::Agent { state: AgentState::Exited { code: Some(0), stderr: String::new() } };
    // A second tab, which starts with the remembered mode, continues a
    // listed conversation once stopped.
    assert_eq!(f.new_tab_starts("Fake"), [text_option("model", "sonnet"), text_option("mode", "plan")]);
    f.feed(1, &[ready(), mode_and_model("plan", "sonnet"), exited()]);
    let second = f.zones.borrow()[1].agent.clone();
    second.update(f.w.cx, |agent, cx| agent.continue_listed("s7", None, cx));
    f.w.settle_agents();
    let starts = f.zones.borrow()[1].take_starts();
    let [crate::agent::test_support::Start::Spawn(request)] = starts.as_slice() else { panic!("one new session: {starts:?}") };
    assert!(request.conversation.is_some() && request.options.is_empty(), "a continue: {request:?}");

    // The agent stopped: its options go with it, as the server's
    // transcript drops them.
    f.feed(0, &[exited(), Event::options(Vec::new())]);
    let agent = f.zones.borrow()[0].agent.clone();
    agent.update(f.w.cx, |agent, cx| agent.new_conversation(cx));
    f.w.settle_agents();
    let starts = f.zones.borrow()[0].take_starts();
    let [crate::agent::test_support::Start::Spawn(request)] = starts.as_slice() else { panic!("one new session: {starts:?}") };
    assert_eq!((request.conversation.as_ref(), request.options.as_slice()), (None, &[text_option("model", "sonnet"), text_option("mode", "plan")][..]));
    let pending: Vec<(String, String)> = agent.read_with(f.w.cx, |agent, _| {
        agent.model().pending_options().iter().map(|option| (option.key.clone(), option.value.clone())).collect()
    });
    assert_eq!(pending, [("model".to_string(), "sonnet".to_string()), ("mode".to_string(), "plan".to_string())], "shown pending");
}

/// `agents-option-memory` 3.3, "Back to the profile's values" and "Not
/// listed for a profile that doesn't remember".
#[test]
fn forget_remembered_options_goes_back_to_the_profiles_values() {
    let mut f = FakeAgents::remembering(REMEMBERING);
    f.new_tab_starts("Fake");
    f.feed(0, &[ready(), mode_and_model("default", "sonnet")]);
    let listed = |f: &mut FakeAgents| {
        f.w.action("open_command_palette");
        let rows = f.w.palette_labels();
        f.w.keys("escape");
        rows.iter().any(|row| row == "Forget Remembered Options")
    };
    assert!(listed(&mut f), "a remembering profile's zone");
    f.w.action("agent_forget_options");
    assert!(f.w.line("config").unwrap_or_default().contains("Fake has no remembered options"));
    f.choose(0, "model", "opus");
    f.feed(0, &[mode_and_model("default", "opus")]);
    f.calls(0);
    f.w.action("agent_forget_options");
    let config = f.w.line("config").unwrap_or_default();
    assert!(config.contains("Fake's remembered options were forgotten; new conversations start with its options"), "{config}");
    assert!(f.kept("Fake").0.is_empty());
    assert!(f.calls(0).is_empty(), "the zone's own options are the agent's");
    assert_eq!(f.new_tab_starts("Fake"), [text_option("model", "sonnet")]);

    let plain = REMEMBERING.replace("remember_options = true\n", "");
    let mut f = FakeAgents::remembering(&plain);
    f.new_tab_starts("Fake");
    f.feed(0, &[ready()]);
    assert!(!listed(&mut f), "a profile that doesn't remember");
}

// ---- a conversation's values (OpenSpec change `agents-option-restore-fresh`) ----

/// A value as the zones of [`mode_and_model`] keep it: the option's name
/// is its id upper-cased, a choice's its value.
fn kept_choice(id: &str, value: &str) -> brindle_remote_protocol::client::KeptOption {
    brindle_remote_protocol::client::KeptOption {
        id: id.into(),
        name: id.to_uppercase(),
        value: brindle_remote_protocol::client::OptionValue::Choice { value: value.into() },
        shown: value.into(),
    }
}

impl FakeAgents {
    /// What the app keeps for conversation `id` on this machine.
    fn brought(&mut self, id: &str) -> Vec<brindle_remote_protocol::client::KeptOption> {
        self.w.cx.update(|_, cx| crate::session::AgentOptionsStore::brought(&Host::Local, id, cx))
    }

    /// Conversation `id` on this machine had `values`, as an earlier run of
    /// Brindle recorded them.
    fn recorded_before(&mut self, id: &str, values: Vec<brindle_remote_protocol::client::KeptOption>) {
        self.w.cx.update(|_, cx| {
            gpui::BorrowAppContext::update_global(cx, |store: &mut crate::session::AgentOptionsStore, _| {
                store.record_conversation(&Host::Local, id, values);
            })
        });
    }
}

/// `agent-zones`, "A restored tab whose session was lost" and "A value
/// reported in passing": the conversation's values are recorded while its
/// agent is ready, a mode reported empty in passing leaves the record, and
/// a second zone of the conversation (as a restored tab is) whose session
/// the server lost before its agent was ready brings them in its new
/// session.
#[test]
fn a_lost_sessions_continue_brings_the_values_its_conversation_last_had() {
    let mut f = FakeAgents::remembering(REMEMBERING);
    f.new_tab_starts("Fake");
    assert!(f.brought("sess-1").is_empty(), "nothing before the agent is ready");
    f.feed(0, &[conversation(None, Continuation::Resume), ready(), mode_and_model("plan", "sonnet")]);
    let recorded = vec![kept_choice("mode", "plan"), kept_choice("model", "sonnet")];
    assert_eq!(f.brought("sess-1"), recorded);
    f.feed(0, &[mode_and_model("", "sonnet")]);
    assert_eq!(f.brought("sess-1"), recorded, "a mode reported in passing");

    f.new_tab_starts("Fake");
    f.feed(1, &[conversation(None, Continuation::Resume)]);
    f.zones.borrow_mut()[1].sink.lost("the terminal server no longer has session 7");
    f.w.settle_agents();
    let second = f.zones.borrow()[1].agent.clone();
    second.update(f.w.cx, |agent, cx| agent.continue_conversation(cx));
    f.w.settle_agents();
    let starts = f.zones.borrow()[1].take_starts();
    let [crate::agent::test_support::Start::Spawn(request)] = starts.as_slice() else { panic!("one new session: {starts:?}") };
    let conversation = request.conversation.as_ref().expect("a continue");
    assert_eq!((conversation.id.as_str(), &conversation.kept), ("sess-1", &recorded));
    assert!(request.options.is_empty(), "a continue sends no starting value");
}

/// `agent-zones`, "A conversation never shown here": a conversation chosen
/// in the conversations palette into a new tab brings no values, and one
/// an earlier run recorded brings its own.
#[test]
fn a_palette_choice_brings_only_a_conversation_shown_here() {
    let open = |f: &mut FakeAgents, title: &str| {
        f.w.action("agent_conversations");
        let request = f.last_request(0);
        f.calls(0);
        f.list(0, request, &[("c1", "From the command line"), ("c2", "Shown before")]);
        f.w.send(title);
        f.w.action("picker_confirm");
        assert_eq!(f.w.palette_labels(), ["Split Right", "Split Down", "New Tab"], "the zone's agent runs, so it asks where");
        f.w.send("New Tab");
        f.w.action("picker_confirm");
        let asked = f.starts.take_agents();
        let [NewAgent::Continuing { conversation, kept, .. }] = asked.as_slice() else { panic!("not one continue: {asked:?}") };
        (conversation.clone(), kept.clone())
    };
    let mut f = FakeAgents::linked(REMEMBERING, dirs::home_dir().expect("a home directory"));
    f.w.launch_profile("Fake");
    f.starts.take_agents();
    f.feed(0, &[ready()]);
    assert_eq!(open(&mut f, "From the command line"), ("c1".to_string(), Vec::new()));

    let before = vec![kept_choice("model", "haiku")];
    f.recorded_before("c2", before.clone());
    assert_eq!(open(&mut f, "Shown before"), ("c2".to_string(), before));
}
