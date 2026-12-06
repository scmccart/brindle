//! A `Workspace` in a test window holding agent zones (OpenSpec change
//! `e2e-move-down`, task 4.2, design D4). The window's `Starts` is a test's
//! (`zone_view::TestStarts`): it records what each start asked for and
//! makes the zone, over fake requests ([`FakeAgents`]) or over a real core
//! ([`RealAgents`]). An agent tab opens as a launch opens it
//! (`Workspace::launch`), so the profile, directory, and kind a start asks
//! for are what the window's own code decided.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use brindle_remote_protocol::client::SessionInfo;

use super::Window;
use crate::agent::Agent;
use crate::agent::model::ChatModel;
use crate::agent::sink::Sink;
use crate::agent::spawn::OpenedBy;
use crate::agent::test_support::{Call, FAKE_PROFILE, Zone, added, agent, ready, settle, user};
use crate::agent::transcript::{
    AgentState, Continuation, Conversation, Entry, Event, PermissionKind, PermissionOption, PermissionOutcome, StopReason,
    ToolKind, ToolStatus, TurnState,
};
use crate::agent::{Connect, Requests};
use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
use crate::server::client::{Connection, Session};
use crate::server::{AgentLink, AgentStart, Host, Unsupported};
use crate::test_support::wait::eventually;
use crate::FirstPrompt;
use crate::workspace::launch::LaunchWith;
use crate::workspace::{LaunchRequest, Workspace};
use crate::zone_view::{NewAgent, TestStarts};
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
    /// (`Workspace::launch`, `LaunchWith::Profile`).
    fn launch_profile(&mut self, name: &str) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            let profile = Workspace::settings(cx).profile_index(name).unwrap_or_else(|| panic!("no profile {name:?}"));
            ws.launch(LaunchRequest::profile(profile), window, cx);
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
            let with = LaunchWith::Agent { launched_in: None, first, choose: None };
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

    /// The open palette's row labels, without their keys.
    fn palette_labels(&mut self) -> Vec<String> {
        let (_, rows) = self.block("palette").expect("the palette is open");
        rows.iter().map(|row| super::label(row).to_string()).collect()
    }

    /// Makes the window the focused one, as the user's is, so its active
    /// tab is in front of the user (GPUI's test window starts inactive).
    fn activate(&mut self) {
        self.cx.deactivate_window();
        self.cx.update(|window, _| window.activate_window());
        self.settle();
        assert!(self.cx.update(|window, _| window.is_window_active()), "the window isn't active");
    }

    /// The notify log's lines written since the last take.
    fn notices(&mut self) -> Vec<String> {
        self.notices.take()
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
        let zones: Rc<RefCell<Vec<Zone>>> = Rc::default();
        let made = zones.clone();
        let starts = TestStarts::new(move |asked, cx| {
            let zone = Zone::started(&asked.profile().name, asked.first().cloned(), cx);
            let agent = zone.agent.clone();
            made.borrow_mut().push(zone);
            agent
        });
        let w = Window::with_starts(toml, starts.starts());
        Self { w, starts, zones }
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
        let core = RealCore::new(tag)?;
        let requests: Vec<_> = scripts(core.work()).iter().map(|lines| core.agent_request(&core.agent_script(lines))).collect();
        assert!(!requests.is_empty(), "no script");
        let made = Cell::new(0);
        let connection = core.connect(&format!("ws-{}", std::process::id()), OFFER);
        let on = connection.clone();
        let starts = TestStarts::new(move |asked, cx| {
            let (sink, feed) = Sink::new();
            let on = on.clone();
            let request = requests[made.get().min(requests.len() - 1)].clone();
            made.set(made.get() + 1);
            let session = Session::start_agent_with(move || Ok(on), request, Box::new(sink));
            let requests = Box::new(AgentLink::of(session)) as Box<dyn Requests>;
            let model = ChatModel::new(asked.profile().name.clone(), asked.first().cloned());
            cx.new(|cx| Agent::from_parts(model, feed, Some(requests), "fake-acp".into(), Host::Local, None, no_connect(), cx))
        });
        let w = Window::with_starts(toml, starts.starts());
        Some(Self { w, starts, core, connection })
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
        let Self { w: Window { ws, cx, .. }, starts, mut core, connection } = self;
        cx.update(|window, _| window.remove_window());
        drop(ws);
        cx.run_until_parked();
        drop((starts, connection));
        core.stop();
    }
}

/// A zone's connect for a test that starts no other session.
fn no_connect() -> Connect {
    Box::new(|_: Host, _: AgentStart, _: Sink| -> Result<Box<dyn Requests>, Unsupported> {
        panic!("the zone started another session")
    })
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
        details: Default::default(),
    };
    Event::Conversation { conversation }
}

/// The one start an agent tab of the profile `Fake` asked for: a new
/// conversation opened from the window, in the directory the profile and
/// the opener give (none asked for), with no first prompt.
fn assert_one_fake_spawn(asked: &[NewAgent]) {
    let [start] = asked else { panic!("not one start: {asked:?}") };
    assert!(matches!(start, NewAgent::Spawn { opened: OpenedBy::Window, first: None, .. }), "{start:?}");
    assert_eq!(start.profile().name, "Fake", "{start:?}");
    assert_eq!(start.cwd(), None, "{start:?}");
}

/// The fixture's own test, over fake requests: an agent tab opened as a
/// launch opens it is the zone the starts made, titled by the profile's
/// name until the agent titles its conversation, then by that title.
#[test]
fn an_agent_tab_over_fake_requests_takes_its_conversation_s_title() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    assert_one_fake_spawn(&f.starts.take_asked());
    assert_eq!(f.w.tabs(), (2, Some(1)), "the agent tab is the active second tab");
    assert_eq!(f.w.active_title().as_deref(), Some("\"Fake\""), "the dump:\n{}", f.w.dump());

    f.feed(0, &[ready(), titled("Hello.txt file creation")]);
    assert_eq!(f.w.active_title().as_deref(), Some("\"Hello.txt file creation\""), "the dump:\n{}", f.w.dump());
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
    assert_one_fake_spawn(&real.starts.take_asked());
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
const AGENT_COMMANDS: [&str; 4] = ["Stop Agent Turn", "Copy Last Agent Message", "Copy Last Code Block", "Scroll Agent to Bottom"];

/// `agent-palette-commands`: the command palette in a ready agent zone
/// lists the agent's commands, Split Agent Right, Split Terminal Right and
/// Close Tab, and none that acts on a terminal; in the terminal tab beside
/// it the palette lists Clear Scrollback and none of the agent's.
#[test]
fn an_agent_zones_palette_lists_its_commands_and_a_terminals_none_of_them() {
    let mut f = FakeAgents::new(FAKE_PROFILE);
    f.w.launch_profile("Fake");
    f.feed(0, &[ready()]);
    assert!(f.w.agent_has("state=ready"), "the dump:\n{}", f.w.dump());
    f.w.action("open_command_palette");
    let labels = f.w.palette_labels();
    let listed = |label: &str| labels.iter().any(|l| l == label);
    for label in AGENT_COMMANDS.iter().chain(&["Split Agent Right", "Split Terminal Right", "Close Tab"]) {
        assert!(listed(label), "{label} isn't listed in the agent zone: {labels:?}");
    }
    for label in ["Clear Scrollback", "Find", "Scroll to Bottom", "Copy"] {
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
    let row = "working \"Read main.rs\"";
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
    assert_eq!(f.starts.take_asked().len(), 2, "the split started a second agent");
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
/// `remote-agent/tests/agents.rs::a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back`,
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
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind };
    let permission = Entry::Permission {
        call: Some("call_1".into()),
        title: ASKED.into(),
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

/// `agent-continue-palette`: in a zone whose agent exited, Continue This
/// Conversation typed into the command palette and confirmed closes the
/// palette and asks for the restart the button asks for. (The restart
/// through the client, `session/resume` and the restart notice, is
/// `agent::view::tests::real_core::continues::an_exited_agent_is_continued_from_its_button_by_session_resume`.)
#[test]
fn continue_this_conversation_from_the_palette_restarts_the_agent() {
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
    f.w.send("Continue This Conversation");
    f.w.action("picker_confirm");
    assert_eq!(f.w.block("palette"), None, "the palette is still open");
    let calls = f.calls(0);
    assert!(matches!(calls.as_slice(), [Call::Restart(_)]), "not one restart: {calls:?}");
}

// ---- the same over a real core: closes, splits, logins, renames ----

/// The fake agent's steps until it is ready, recording every message it
/// is sent in `record` when given: `initialize` answered offering
/// `capabilities` (its `agentCapabilities`), then `session/new`.
fn ready_steps(record: Option<&Path>, capabilities: &str) -> Vec<String> {
    let mut steps: Vec<String> = record.map(|path| format!("record-all {}", path.display())).into_iter().collect();
    steps.extend([
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{capabilities}}}"#),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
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
    let Some(mut real) = RealAgents::scripted("ws-confirm", FAKE_PROFILE, |_| vec![held()]) else { return };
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
    real.until("the split's agent ready", |w| w.agent_has("zone=2") && w.agent_has("state=ready"));
    assert_eq!(real.w.line("zones").as_deref(), Some("count=2 active=2"), "the dump:\n{}", real.w.dump());
    assert_eq!(real.w.focus(), "agent stop=prompt", "the new zone's prompt has focus");
    let asked = real.starts.take_asked();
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
