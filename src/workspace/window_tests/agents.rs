//! A `Workspace` in a test window holding agent zones (OpenSpec change
//! `e2e-move-down`, task 4.2, design D4). The window's `Starts` is a test's
//! (`zone_view::TestStarts`): it records what each start asked for and
//! makes the zone, over fake requests ([`FakeAgents`]) or over a real core
//! ([`RealAgents`]). An agent tab opens as a launch opens it
//! (`Workspace::launch`), so the profile, directory, and kind a start asks
//! for are what the window's own code decided.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::Window;
use crate::agent::Agent;
use crate::agent::model::ChatModel;
use crate::agent::sink::Sink;
use crate::agent::spawn::OpenedBy;
use crate::agent::test_support::{FAKE_PROFILE, Zone, ready, settle};
use crate::agent::transcript::{Continuation, Conversation, Event};
use crate::agent::{Connect, Requests};
use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
use crate::server::client::{Connection, Session};
use crate::server::{AgentLink, AgentStart, Host, Unsupported};
use crate::test_support::wait::eventually;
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
        let core = RealCore::new(tag)?;
        let script = core.agent_script(script);
        let request = core.agent_request(&script);
        let connection = core.connect(&format!("ws-{}", std::process::id()), OFFER);
        let on = connection.clone();
        let starts = TestStarts::new(move |asked, cx| {
            let (sink, feed) = Sink::new();
            let on = on.clone();
            let session = Session::start_agent_with(move || Ok(on), request.clone(), Box::new(sink));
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

    /// Closes the window, which lets the zones and their sessions go, and
    /// stops the core: the test fails when a process of the server is left.
    fn stop(self) {
        let Self { w: Window { ws, cx }, starts, mut core, connection } = self;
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
    let conversation = Conversation {
        id: "sess-1".into(),
        cwd: "/home/u/src".into(),
        continuation: Continuation::Neither,
        title: Some(title.into()),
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
