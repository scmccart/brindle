//! An agent zone over Brindle's own client and a real core (OpenSpec
//! change `e2e-move-down`, task 3.4): the `RealCore` fixture's core runs
//! `brindle-fake-acp-agent` from the test's script, the client delivers
//! the session's transcript into the zone's own sink (`agent::sink::Sink`),
//! and the zone's requests go through the session (`server::AgentLink`).
//! The view, the model and the dump lines are the app's: a test types and
//! presses keys in the view, dispatches its actions, and reads the lines
//! `--dump-screen-after` prints for the zone, as the e2e cases these tests
//! replaced did.
//!
//! A [`Tap`] between the client and the sink notes each transcript event's
//! kind, so a test also says which kinds (`appended`, `tool_changed`,
//! `tool_output`, …) the client delivered for the effect it checks, and
//! when the client handed the session over (`SessionSink::running`): the
//! agent may be ready before that, and until then the zone sends nothing,
//! so [`Real::new`] waits for it before a test types or presses a key.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::TestAppContext;
use parking_lot::{Condvar, Mutex};
use serde_json::Value;

use super::*;
use crate::agent::model::{ChatModel, ReplyError};
use crate::agent::sink::Sink;
use crate::agent::test_support::{FAKE_PROFILE, app, set_config, settle};
use crate::agent::{Connect, Requests};
use crate::server::agent::{AttachmentChunk, ConversationPage, FoundFiles};
use crate::server::client::Connection;
use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
use crate::server::{AgentLink, AgentStart, Host, SessionSink, Unsupported};
use crate::test_support::wait::eventually;
use brindle_remote_protocol::RequestId;

/// Task 3.5's: the prompt queue, an agent's failure and exit, and a
/// broken sink.
mod sessions;
/// Task 3.5's: usage and rate limits, live and after an attach.
mod usage;
/// Task 3.5's: a conversation continued, after an exit, a lost holder,
/// or a lost core.
mod continues;
/// Task 3.6's: the commands and options, typed, stepped, attached again,
/// continued, and set from a profile's starting values.
mod options;
/// Task 3.6's: plans, live, removed, and after an attach.
mod plans;
/// Task 3.6's: an `@` word's files, and kept texts queued, held, discarded,
/// and kept where the config says.
mod attach;
/// Task 3.6's: images sent at once, waiting, and discarded.
mod images;
/// `agents-air-extensions` task 6.3's: AIR's records from the captures.
mod air;
/// `agents-air-codex` task 5.1's: Codex's commentary and `/plan`.
mod codex;
/// `agents-form-elicitation` tasks 4.1 and 4.3: an agent's form answered.
mod questions;
/// `agents-enter-while-sending` task 3.3: an enter before the last
/// prompt's answer.
mod behind;

/// The kinds of the transcript events the client delivered, in order.
type Kinds = Arc<Mutex<Vec<String>>>;

/// Whether the client's answers wait before the zone hears them, and with
/// them all that comes after: the round trip of a slow link.
#[derive(Clone, Default)]
struct Answers(Arc<(Mutex<bool>, Condvar)>);

impl Answers {
    fn hold(&self) {
        *self.0.0.lock() = true;
    }

    fn let_go(&self) {
        *self.0.0.lock() = false;
        self.0.1.notify_all();
    }

    /// The client's thread, until they are let go, or a failed test left
    /// them held.
    fn wait(&self) {
        self.0.1.wait_while_for(&mut self.0.0.lock(), |held| *held, HEARD_LIMIT);
    }
}

/// The zone's sink, noting the kind (`event`) of each transcript event
/// the client hands it before folding it as the zone's own sink does, and
/// whether the session was handed over.
struct Tap {
    sink: Sink,
    kinds: Kinds,
    /// Set once the zone's sink was told the session runs.
    ran: Arc<AtomicBool>,
    answers: Answers,
}

impl SessionSink for Tap {
    fn output(&mut self, bytes: &[u8]) {
        SessionSink::output(&mut self.sink, bytes);
    }
    fn note(&mut self, text: &str) {
        self.sink.note(text);
    }
    fn endpoint_note(&mut self, text: &str) {
        self.sink.endpoint_note(text);
    }
    fn replay(&mut self, active: bool) {
        self.sink.replay(active);
    }
    fn exited(&mut self, code: Option<i32>) {
        self.sink.exited(code);
    }
    fn lost(&mut self, reason: &str) {
        self.sink.lost(reason);
    }
    fn failed(&mut self, error: &anyhow::Error) {
        self.sink.failed(error);
    }
    fn broken(&mut self, reason: &str) {
        self.sink.broken(reason);
    }
    fn transcript(&mut self, events: Vec<Value>) -> Result<(), String> {
        let kinds = events.iter().map(|event| event["event"].as_str().unwrap_or("?").to_string());
        self.kinds.lock().extend(kinds);
        self.sink.transcript(events)
    }
    fn reply(&mut self, request: RequestId, outcome: Result<(), ReplyError>) {
        self.answers.wait();
        self.sink.reply(request, outcome);
    }
    fn running(&mut self) {
        self.sink.running();
        self.ran.store(true, Ordering::SeqCst);
    }
    fn page(&mut self, request: RequestId, events: Vec<Value>, last: Option<bool>) -> Result<(), String> {
        self.sink.page(request, events, last)
    }
    fn conversations(&mut self, request: RequestId, listed: ConversationPage) {
        self.sink.conversations(request, listed);
    }
    fn attachment(&mut self, request: RequestId, piece: AttachmentChunk) {
        self.sink.attachment(request, piece);
    }
    fn upload_progress(&mut self, request: RequestId, sent: u64) {
        self.sink.upload_progress(request, sent);
    }
    fn files(&mut self, request: RequestId, found: FoundFiles) {
        self.sink.files(request, found);
    }
    fn rule_tried(&mut self, request: RequestId, tried: brindle_remote_protocol::client::RuleTried) {
        self.sink.rule_tried(request, tried);
    }
    fn git(&mut self, request: Option<RequestId>, dir: &str, state: brindle_remote_protocol::client::GitState) {
        self.sink.git(request, dir, state);
    }
    fn link_down(&mut self) {
        self.sink.link_down();
    }
}

/// A zone's connect for a test that starts no other session.
fn no_connect() -> Connect {
    Box::new(|_: Host, _: AgentStart, _: Sink| -> Result<Box<dyn Requests>, Unsupported> {
        panic!("the zone started another session")
    })
}

/// A zone's connect that starts each new session (a continue in a new
/// session) on `connection`, as Brindle's starts it on the process's
/// connection to the host, its transcript going through a [`Tap`] noting
/// into `kinds` and `ran`.
fn connect_on(connection: Arc<Connection>, kinds: Kinds, ran: Arc<AtomicBool>) -> Connect {
    Box::new(move |_: Host, start: AgentStart, sink: Sink| -> Result<Box<dyn Requests>, Unsupported> {
        let AgentStart::Spawn(request) = start else { panic!("the zone attached a session") };
        let tap = Tap { sink, kinds: kinds.clone(), ran: ran.clone(), answers: Answers::default() };
        let connection = connection.clone();
        let session = crate::server::client::Session::start_agent_from(move || Ok(connection), request, Box::new(tap));
        Ok(Box::new(AgentLink::of(session)))
    })
}

/// How a test's zone is set up.
struct Setup<'a> {
    /// The launch's first prompt.
    first: Option<&'a str>,
    /// The app's config `[agent]` table (`None`: the defaults).
    agent: Option<&'a str>,
    /// The config's profiles: the agent profile `Fake` a continue runs.
    profile: String,
    /// Whether a continue in a new session starts one ([`connect_on`]),
    /// else the test fails if the zone starts another session.
    respawns: bool,
    /// The marker whose arrival in an event panics the zone's sink, as the
    /// fault switch `BRINDLE_TEST_SINK_PANIC` makes it.
    fault: Option<&'a str>,
    /// How long the session's thread holds the session once the core has
    /// answered, before it runs (`Session::start_agent_delayed`): the
    /// set-up window the fault switch `BRINDLE_TEST_SESSION_START_DELAY`
    /// widens in a launched Brindle. `None`: no hold.
    hold: Option<std::time::Duration>,
    /// The connection the session starts on, made as `core.connect` makes
    /// one when `None`.
    connection: Option<Arc<Connection>>,
}

/// What a script's agent records it was sent, and where its gates are:
/// files in the test's own directory.
struct Files {
    work: PathBuf,
}

impl Files {
    fn received(&self) -> PathBuf {
        self.work.join("received.jsonl")
    }

    /// A gate a script's `wait-file` waits at, which [`Real::open`] opens.
    fn gate(&self, name: &str) -> PathBuf {
        self.work.join(name)
    }
}

/// An agent zone in a test window over a real core: the fake agent plays
/// the test's script in a session Brindle's client started.
struct Real {
    /// Its guard stops the core when the test ends; [`Real::stop`] first.
    core: RealCore,
    connection: Arc<Connection>,
    files: Files,
    kinds: Kinds,
    ran: Arc<AtomicBool>,
    answers: Answers,
    agent: Entity<Agent>,
    view: Entity<AgentView>,
    cx: &'static mut VisualTestContext,
}

/// A script's first steps: the agent records what it is sent, names itself
/// `Fake Agent` and is ready at once (the e2e cases' `Script::ready`).
fn ready_script(files: &Files) -> Vec<String> {
    vec![
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
    ]
}

/// A `send` step of a `session/update` whose `update` is `update` (JSON).
fn update(update: &str) -> String {
    format!(r#"send {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{update}}}}}"#)
}

/// A `send` step streaming `text` into the agent's message.
fn says(text: &str) -> String {
    let content = serde_json::json!({"type": "text", "text": text});
    update(&format!(r#"{{"sessionUpdate":"agent_message_chunk","content":{content}}}"#))
}

/// A `send` step streaming `text` into the agent's thought.
fn thinks(text: &str) -> String {
    let content = serde_json::json!({"type": "text", "text": text});
    update(&format!(r#"{{"sessionUpdate":"agent_thought_chunk","content":{content}}}"#))
}

/// A `respond` step ending the prompt's turn with `stop`.
fn stop(stop: &str) -> String {
    format!(r#"respond {{"stopReason":"{stop}"}}"#)
}

/// A `wait-file` step at `gate`.
fn wait_file(gate: &Path) -> String {
    format!("wait-file {}", gate.display())
}

impl Real {
    /// A zone of the profile `Fake` playing the script `steps` makes from
    /// the test's files, with the launch's first prompt `first`, and the
    /// app's config `[agent]` table `agent` (`None`: the defaults); `None`
    /// when the test skips for want of the built helpers. It returns once
    /// the zone heard the session runs.
    fn new(tag: &str, first: Option<&str>, agent: Option<&str>, steps: impl FnOnce(&Files) -> Vec<String>) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let files = Files { work: core.work().to_path_buf() };
        let script = core.agent_script(&steps(&files));
        let request = core.agent_request(&script);
        let mut real = Self::with_request(core, files, request, first, agent);
        real.until_running();
        Some(real)
    }

    /// Waits until the client handed the session over and the zone took
    /// that: a settle after the [`Tap`] was told, which happens after the
    /// zone's sink was.
    fn until_running(&mut self) {
        let ran = self.ran.clone();
        let handed = eventually(HEARD_LIMIT, || {
            let told = ran.load(Ordering::SeqCst);
            settle(self.cx);
            told
        });
        if !handed {
            let dump = self.dump();
            panic!("the session was never handed over; the dump:\n{dump}\n{}", self.core.logs());
        }
    }

    /// As [`Real::new`], the session started from `request`, not waiting
    /// for it to run.
    fn with_request(
        core: RealCore,
        files: Files,
        request: crate::agent::spawn::AgentSpawnRequest,
        first: Option<&str>,
        agent: Option<&str>,
    ) -> Self {
        let zone = Setup { first, agent, profile: FAKE_PROFILE.to_string(), respawns: false, fault: None, hold: None, connection: None };
        Self::start(core, files, request, zone)
    }

    /// As [`Real::with_request`], the zone as `zone` says.
    fn start(core: RealCore, files: Files, request: crate::agent::spawn::AgentSpawnRequest, zone: Setup) -> Self {
        // A zone running Antigravity's `agy` says so, so it asks for its
        // limits (`agents-usage-antigravity`); any other runs `fake-acp`.
        let names_agy = brindle_remote_protocol::client::names_agy(&request.command);
        let command = if names_agy { request.command.clone() } else { "fake-acp".to_string() };
        let mut app = app();
        let config = match zone.agent {
            Some(keys) => format!("[agent]\n{keys}\n\n{}", zone.profile),
            None => zone.profile.clone(),
        };
        set_config(&config, &mut app);
        let connection = zone.connection.unwrap_or_else(|| core.connect(&format!("zone-{}", std::process::id()), OFFER));
        let (sink, feed) = Sink::with_fault(zone.fault.map(|marker| marker.as_bytes().to_vec()));
        let (kinds, ran) = (Kinds::default(), Arc::new(AtomicBool::new(false)));
        let answers = Answers::default();
        let tap = Tap { sink, kinds: kinds.clone(), ran: ran.clone(), answers: answers.clone() };
        let session = match zone.hold {
            Some(hold) => {
                let on = connection.clone();
                crate::server::client::Session::start_agent_delayed(move || Ok(on), request, Box::new(tap), hold)
            }
            None => core.spawn_agent_with(&connection, request, Box::new(tap)),
        };
        let first = zone.first.map(|text| crate::FirstPrompt::new(text.to_string()).unwrap());
        let connect = match zone.respawns {
            true => connect_on(connection.clone(), kinds.clone(), ran.clone()),
            false => no_connect(),
        };
        let agent = app.new(|cx| {
            let requests = Box::new(AgentLink::of(session)) as Box<dyn Requests>;
            let model = ChatModel::new("Fake", first);
            Agent::from_parts(model, feed, Some(requests), command, Host::Local, None, connect, cx)
        });
        let (view, cx) = Self::window(&mut app, &agent);
        Self { core, connection, files, kinds, ran, answers, agent, view, cx }
    }

    /// A test window showing `agent`'s zone, focused.
    fn window(app: &mut TestAppContext, agent: &Entity<Agent>) -> (Entity<AgentView>, &'static mut VisualTestContext) {
        let zone = agent.clone();
        let (view, cx) = app.add_window_view(|window, cx| AgentView::new(zone, Theme::default(), None, window, cx));
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        let handle = view.read_with(cx, |view, cx| view.focus_handle(cx));
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
        (view, cx)
    }

    /// The zone's dump lines, as `--dump-screen-after` prints them for zone
    /// 1 (`ZoneView::describe_agent`).
    fn dump(&mut self) -> String {
        let view = self.view.clone();
        self.cx.update(|_, cx| {
            let view = view.read(cx);
            let at_end = view.scroller.read(cx).follow() == brindle_ui::Follow::AtEnd;
            let agent = view.agent.read(cx);
            agent.model().describe(1, at_end, &agent.offer(cx), &links::plan_here, wall_now())
        })
    }

    /// Lets the zone take what the client delivered until its dump holds
    /// every one of `texts`, and gives the dump; fails, with the dump and
    /// the server's logs, when they don't show within [`HEARD_LIMIT`].
    fn until(&mut self, texts: &[&str]) -> String {
        let what = format!("{texts:?}");
        self.until_that(&what, |dump| texts.iter().all(|text| dump.contains(text)))
    }

    /// As [`Real::until`], until `done` holds of the dump, `what` saying
    /// what that is.
    fn until_that(&mut self, what: &str, done: impl Fn(&str) -> bool) -> String {
        let mut dump = String::new();
        let shown = eventually(HEARD_LIMIT, || {
            settle(self.cx);
            dump = self.dump();
            done(&dump)
        });
        if !shown {
            // The dump leaves the input's text out: a prompt never sent is
            // still there. Nor does it say where a key would have gone.
            let (input, focus) = (self.draft(), self.focused());
            panic!("never showed {what}; the input holds {input:?}; the focus is on {focus:?}; the dump:\n{dump}\n{}", self.core.logs());
        }
        dump
    }

    /// Opens the script's gate `name`.
    fn open(&self, name: &str) {
        std::fs::write(self.files.gate(name), "").unwrap();
    }

    /// The prompt input's text.
    fn draft(&mut self) -> String {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).text(cx).to_string())
    }

    /// The focused stop's name, as the dump's `--- focus` line gives it.
    fn focused(&mut self) -> String {
        let view = self.view.clone();
        self.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).unwrap_or_default()
    }

    /// The kinds of the transcript events the client delivered so far.
    fn kinds(&self) -> Vec<String> {
        self.kinds.lock().clone()
    }

    /// How many of the client's transcript events were of `kind`.
    fn delivered(&self, kind: &str) -> usize {
        self.kinds.lock().iter().filter(|seen| *seen == kind).count()
    }

    /// The messages the agent recorded it was sent.
    fn received(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.files.received()).unwrap_or_default();
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    /// The prompts' texts the agent was sent, in order.
    fn prompts_sent(&self) -> Vec<String> {
        let prompts = self.received().into_iter().filter(|message| message["method"] == "session/prompt");
        prompts
            .map(|message| {
                let blocks = message["params"]["prompt"].as_array().cloned().unwrap_or_default();
                blocks.iter().filter_map(|block| block["text"].as_str()).collect()
            })
            .collect()
    }

    /// How many messages of `method` the agent was sent.
    fn sent(&self, method: &str) -> usize {
        self.received().iter().filter(|message| message["method"] == method).count()
    }

    /// The `authenticate` requests' method ids, in order.
    fn logins_sent(&self) -> Vec<String> {
        let logins = self.received().into_iter().filter(|message| message["method"] == "authenticate");
        logins.map(|message| message["params"]["methodId"].as_str().unwrap_or_default().to_string()).collect()
    }

    /// Closes the window, which lets the zone and its session go, and
    /// stops the core: the test fails when a process of the server is left.
    fn stop(mut self) {
        self.cx.update(|window, _| window.remove_window());
        self.cx.run_until_parked();
        drop((self.agent, self.view, self.connection));
        self.core.stop();
    }
}

/// The dump's `--- entry N …` lines' text after `entry N `, in order.
fn entries(dump: &str) -> Vec<String> {
    dump.lines()
        .filter_map(|line| line.strip_prefix("--- entry "))
        .map(|rest| rest.split_once(' ').map_or(rest, |(_, line)| line).to_string())
        .collect()
}

/// The line of entry `id`, after `entry N `.
fn entry(dump: &str, id: u64) -> String {
    let prefix = format!("--- entry {id} ");
    dump.lines().find_map(|line| line.strip_prefix(prefix.as_str())).unwrap_or_default().to_string()
}

/// The `--- item` lines of entry `id`, after `item entry=N `.
fn items(dump: &str, id: u64) -> Vec<String> {
    let prefix = format!("--- item entry={id} ");
    dump.lines().filter_map(|line| line.strip_prefix(prefix.as_str())).map(str::to_string).collect()
}

/// The `--- block` lines of entry `id`, after `block entry=N `.
fn blocks(dump: &str, id: u64) -> Vec<String> {
    let prefix = format!("--- block entry={id} ");
    dump.lines().filter_map(|line| line.strip_prefix(prefix.as_str())).map(str::to_string).collect()
}

/// The `--- link` lines of entry `id`, after `link entry=N `.
fn link_lines(dump: &str, id: u64) -> Vec<String> {
    let prefix = format!("--- link entry={id} ");
    dump.lines().filter_map(|line| line.strip_prefix(prefix.as_str())).map(str::to_string).collect()
}

/// A part as a `--- block` line gives it: `part=P kind=K "TEXT"`.
fn part(part: usize, kind: &str, text: &str) -> String {
    format!("part={part} kind={kind} {text:?}")
}

/// A link as a `--- link` line gives it.
fn link(part: usize, target: &str, text: &str, action: &str) -> String {
    format!("part={part} target={target:?} text={text:?} action={action}")
}

/// The `--- agent` line's field `name`.
fn field<'a>(dump: &'a str, name: &str) -> Option<&'a str> {
    let line = dump.lines().find(|line| line.starts_with("--- agent "))?;
    let prefix = format!("{name}=");
    line.split(' ').find_map(|word| word.strip_prefix(prefix.as_str()))
}

/// `agent-turn` and `windows-agent-turn` (deleted, as the Windows job runs
/// this): a prompt typed into an idle zone is a draft until enter,
/// which sends it once; the reply the agent streams in three chunks comes
/// through the client as one entry added and appended to twice, reading
/// `Hello!`; the turn ends `end_turn` and `done`, the input empties and
/// keeps focus.
#[test]
fn a_typed_prompt_goes_once_and_its_streamed_reply_is_one_entry() {
    let Some(mut real) = Real::new("turn", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), says("Hel"), says("lo"), says("!"), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&["state=ready"]);
    real.cx.simulate_input("hi");
    let dump = real.until(&["state=ready"]);
    assert_eq!(real.draft(), "hi", "typed with focus on {:?}: {dump}", real.focused());
    assert!(entries(&dump).is_empty(), "nothing sent yet: {dump}");
    assert_eq!(real.focused(), "prompt");

    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Hello!\"", "turn=ended:end_turn", "status=done"]);
    assert_eq!(entries(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(real.draft(), "", "the input emptied");
    assert_eq!(real.focused(), "prompt", "focus stays in the prompt");
    assert_eq!(real.prompts_sent(), ["hi"], "one prompt sent");
    // The chunks came through the client: one entry added, two appends.
    assert_eq!(real.delivered("appended"), 2, "{:?}", real.kinds());
    real.stop();
}

/// What the dump shows once a turn has ended normally.
const ENDED: &str = "turn=ended:end_turn";

/// `agent-thoughts`: a thought the agent streams before its message shows
/// closed; Toggle Agent Thoughts opens it.
#[test]
fn a_streamed_thought_shows_closed_and_the_toggle_opens_it() {
    let Some(mut real) = Real::new("thought", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), thinks("pondering"), says("Hello!"), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&["agent \"Hello!\"", "--- entry 2 thought open=false \"pondering\"\n"]);
    real.cx.dispatch_action(ToggleAgentThoughts);
    real.until(&["--- entry 2 thought open=true \"pondering\"\n"]);
    real.stop();
}

/// An agent message using every block kind and inline style the renderer
/// knows.
const EVERY_KIND: &str = "# Title\n\n\
    Some *em*, **strong**, ~~gone~~ and `code`.\n\n\
    - one\n- two\n\n\
    1. first\n2. second\n\n\
    - [ ] todo\n- [x] done\n\n\
    > quoted\n\n\
    ---\n\n\
    | L | C | R |\n|:--|:-:|--:|\n| a | b | c |\n\n\
    Inline <b>bold</b> html.\n\n\
    <div>\nblock\n</div>\n\n\
    ![chart](https://example.com/c.png)\n\n\
    ```rust\nfn main() {}\n```\n";

/// `agent-markdown-render`: a message in Markdown, through the client,
/// dumps a `--- block` line per part after its entry, in order, with its
/// kind and shown text (every block kind, inline styles dropped, HTML as
/// written, an image as its text and link), and a thought's parts while
/// it is closed; the entry lines keep the source, and the user's `**hi**`
/// has no parts.
#[test]
fn a_markdown_message_and_thought_show_their_parts() {
    let thought = "- a\n- b";
    let Some(mut real) = Real::new("render", Some("**hi**"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), says(EVERY_KIND), thinks(thought), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&[ENDED]);
    let want = [r#"user "**hi**""#.to_string(), format!("agent {EVERY_KIND:?}"), format!("thought open=false {thought:?}")];
    assert_eq!(entries(&dump), want, "{dump}");
    assert!(blocks(&dump, 1).is_empty(), "the user's message has parts: {dump}");
    let image = "[image: chart] https://example.com/c.png";
    let parts = [
        part(0, "heading:1", "Title"),
        part(1, "paragraph", "Some em, strong, gone and code."),
        part(2, "list", "- one\n- two"),
        part(3, "list", "1. first\n2. second"),
        part(4, "list", "- [ ] todo\n- [x] done"),
        part(5, "quote", "> quoted"),
        part(6, "rule", ""),
        part(7, "table", "L | C | R\na | b | c"),
        part(8, "paragraph", "Inline <b>bold</b> html."),
        part(9, "paragraph", "<div>\nblock\n</div>"),
        part(10, "paragraph", image),
        part(11, "code:rust", "fn main() {}\n"),
    ];
    assert_eq!(blocks(&dump, 2), parts, "{dump}");
    assert_eq!(link_lines(&dump, 2), [link(10, "https://example.com/c.png", image, "open")]);
    assert_eq!(blocks(&dump, 3), [part(0, "list", thought)], "{dump}");
    real.stop();
}

/// `agent-markdown-stream`: a message streamed in chunks across the
/// agent's gates. While the agent holds the rest, an unclosed fence is
/// already a `code:rust` part; the closing fence, appended, keeps it one
/// part and the paragraph after it is the next; a reference link shows as
/// written until its definition arrives, and then as a link.
#[test]
fn a_streamed_markdown_message_reads_its_parts_at_each_gate() {
    let Some(mut real) = Real::new("stream", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            says("Intro.\n\n```rust\nfn a() {}\nfn b() {}\n"),
            wait_file(&files.gate("fence")),
            says("```\n\nSee [docs][d].\n\n"),
            wait_file(&files.gate("definition")),
            says("[d]: https://example.com\n"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let (intro, code) = (part(0, "paragraph", "Intro."), part(1, "code:rust", "fn a() {}\nfn b() {}\n"));
    let dump = real.until(&["kind=code:rust"]);
    assert_eq!(blocks(&dump, 2), [intro.clone(), code.clone()], "the fence while it is open: {dump}");

    real.open("fence");
    let dump = real.until(&[r#"kind=paragraph "See [docs][d].""#]);
    assert_eq!(blocks(&dump, 2), [intro.clone(), code.clone(), part(2, "paragraph", "See [docs][d].")], "{dump}");
    assert!(link_lines(&dump, 2).is_empty(), "{dump}");
    assert_eq!(field(&dump, "turn"), Some("working"));

    // The end can show before the text that came with it is drawn: a growing
    // message is drawn at its own pace.
    real.open("definition");
    let dump = real.until(&[ENDED, r#"kind=paragraph "See docs.""#]);
    assert_eq!(blocks(&dump, 2), [intro, code, part(2, "paragraph", "See docs.")], "{dump}");
    assert_eq!(link_lines(&dump, 2), [link(2, "https://example.com", "docs", "open")]);
    assert!(real.delivered("appended") >= 2, "{:?}", real.kinds());
    real.stop();
}

/// `agent-markdown-long-table`'s table: a two-column table of `rows` body
/// rows, `| N | vN |`, its source and its dump text.
fn long_table(rows: std::ops::RangeInclusive<usize>) -> (String, Vec<String>) {
    let source = rows.clone().map(|n| format!("| {n} | v{n} |\n")).collect();
    (source, rows.map(|n| format!("{n} | v{n}")).collect())
}

/// `agent-markdown-long-table`: a 120-row table, streamed with the agent
/// holding the rest after row 70 (a part boundary passed), and a 120-item
/// numbered list in one reply are one `--- block` line each, the table's
/// head once and every row, the list numbered 1 to 120, the paragraph
/// after them `part=3`.
#[test]
fn a_long_streamed_table_and_list_are_one_block_each() {
    let (first, mut rows) = long_table(1..=70);
    let (rest, more) = long_table(71..=120);
    rows.extend(more);
    let list: String = (1..=120).map(|n| format!("{n}. item {n}\n")).collect();
    let items: Vec<String> = (1..=120).map(|n| format!("{n}. item {n}")).collect();
    let Some(mut real) = Real::new("table", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            says(&format!("Rows:\n\n| N | Value |\n| - | - |\n{first}")),
            wait_file(&files.gate("rest")),
            says(&format!("{rest}\n{list}\nDone.\n")),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&["70 | v70"]);
    real.open("rest");
    let dump = real.until(&[ENDED]);
    let parts = [
        part(0, "paragraph", "Rows:"),
        part(1, "table", &format!("N | Value\n{}", rows.join("\n"))),
        part(2, "list", &items.join("\n")),
        part(3, "paragraph", "Done."),
    ];
    assert_eq!(blocks(&dump, 2), parts);
    assert_eq!(real.delivered("appended"), 1, "{:?}", real.kinds());
    real.stop();
}

/// A diff item editing `/w/notes.txt` from apple to banana, as ACP's JSON.
const NOTES_DIFF: &str = r#"{"type":"diff","path":"/w/notes.txt","oldText":"first\nan apple a day\nlast\n","newText":"first\nan banana a day\nlast\n"}"#;

/// A `tool_call` for `call`, titled `title`, of `kind`, with `status` and
/// `content` (a JSON array).
fn tool_call(call: &str, title: &str, kind: &str, status: &str, content: &str) -> String {
    update(&format!(
        r#"{{"sessionUpdate":"tool_call","toolCallId":"{call}","title":"{title}","kind":"{kind}","status":"{status}","content":{content}}}"#
    ))
}

/// A `tool_call` for Codex's command `c1`, `cargo test` in `/w`, running
/// in its terminal `t1`, as Codex names it in `_meta`.
fn codex_command() -> String {
    update(
        r#"{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Run tests","kind":"execute","status":"in_progress","content":[{"type":"terminal","terminalId":"t1"}],"_meta":{"terminal_info":{"terminal_id":"t1","cwd":"/w","command":"cargo test"}}}"#,
    )
}

/// A `tool_call_update` for `call` carrying Codex's `_meta` (`meta`, an
/// object's members) and any `more` fields (`,"status":…`).
fn tool_meta(call: &str, meta: &str, more: &str) -> String {
    update(&format!(r#"{{"sessionUpdate":"tool_call_update","toolCallId":"{call}"{more},"_meta":{{{meta}}}}}"#))
}

/// A `tool_call_update` of Codex's terminal `t1` output `data` (JSON text).
fn output_delta(data: &str) -> String {
    tool_meta("c1", &format!(r#""terminal_output_delta":{{"terminal_id":"t1","data":"{data}"}}"#), "")
}

/// `agent-tool-diff`'s moved runs (its `open` run, a capture, stays in
/// e2e) and the command-line spec's "Tool call rows in the dump": a
/// running call's line reads `open=no`; Previous Tool Call opens its
/// sheet (`open=yes`); a `tool_call_update` completes the call with the
/// sheet still on it; once the sheet closes the line reads `open=no`.
#[test]
fn a_calls_sheet_opens_from_the_keyboard_and_outlives_completion() {
    let Some(mut real) = Real::new("diff", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            tool_call("c1", "Edit notes.txt", "edit", "in_progress", &format!("[{NOTES_DIFF}]")),
            wait_file(&files.gate("done")),
            update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}"#),
            says("done"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["status=in_progress open=no items=1"]);
    assert!(entry(&dump, 2).starts_with("tool call=\"c1\" kind=edit status=in_progress open=no items=1"), "{dump}");
    real.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    let dump = real.until(&["status=in_progress open=yes items=1"]);
    assert!(entry(&dump, 2).starts_with("tool call=\"c1\" kind=edit status=in_progress open=yes items=1"), "{dump}");
    real.open("done");
    let dump = real.until(&[ENDED]);
    assert!(entry(&dump, 2).contains("status=completed open=yes items=1"), "the sheet stays: {dump}");
    assert!(real.delivered("tool_changed") >= 1, "{:?}", real.kinds());
    real.cx.simulate_keystrokes("escape");
    let dump = real.until(&["status=completed open=no items=1"]);
    assert!(entry(&dump, 2).contains("status=completed open=no items=1"), "{dump}");
    real.stop();
}

/// A permission request for `call` carrying `content` (a JSON array, or
/// empty for none), with the JSON-RPC id `id`: allow or reject once.
fn ask(id: &str, call: &str, content: &str) -> String {
    let content = if content.is_empty() { String::new() } else { format!(r#","content":{content}"#) };
    format!(
        r#"send {{"jsonrpc":"2.0","id":"{id}","method":"session/request_permission","params":{{"sessionId":"s1","toolCall":{{"toolCallId":"{call}","title":"Write a file"{content}}},"options":[{{"optionId":"allow-once","name":"Allow","kind":"allow_once"}},{{"optionId":"reject-once","name":"Reject","kind":"reject_once"}}]}}}}"#
    )
}

/// A diff item's `--- item` line in the dump, as [`NOTES_DIFF`] makes it.
const NOTES_ITEM: &str = "index=0 kind=diff op=modify path=\"/w/notes.txt\" added=1 removed=1 omitted=0";

/// `windows-agent-tool-diff` (deleted, as the Windows job runs this; the
/// request-only run is also `a_permission_for_a_call_never_sent_brings_its_content_in_a_new_entry`
/// in the core's reducer): a pending permission shows its call's diff,
/// its call reading `open=permission`; allowed with tab, tab, enter, the
/// call's line comes back reading `open=no`, with the diff still its one
/// item; a permission
/// for a call the agent never sent, with its content in the request, makes
/// a tool entry of its own.
#[test]
fn a_pending_permission_shows_its_calls_diff_and_allowing_it_returns_the_line() {
    for (label, agent, allow, row) in [
        ("pending", None, false, "open=permission"),
        ("allowed", None, true, "open=no"),
    ] {
        let Some(mut real) = Real::new(label, Some("hi"), agent, |files| {
            let mut steps = ready_script(files);
            steps.extend([
                "expect session/prompt".into(),
                tool_call("call_1", "Edit notes.txt", "edit", "in_progress", &format!("[{NOTES_DIFF}]")),
                ask("p1", "call_1", ""),
                r#"expect-response "p1""#.into(),
                wait_file(&files.gate("never")),
            ]);
            steps
        }) else {
            return;
        };
        let dump = real.until(&["outcome=pending detail=1"]);
        if allow {
            real.cx.simulate_keystrokes("tab tab enter");
            let dump = real.until(&["outcome=selected:allow-once"]);
            let answered = entry(&dump, 3);
            assert!(answered.contains("outcome=selected:allow-once ") && answered.ends_with("\"Write a file\""), "{label}: {dump}");
            assert!(entry(&dump, 2).contains(&format!("status=in_progress {row} items=1")), "{label}: {dump}");
        } else {
            assert!(entry(&dump, 2).contains(&format!("status=in_progress {row} items=1")), "{label}: {dump}");
            // On Windows it also says that no rule may allow it: `/w` is no
            // whole path there.
            let asked = entry(&dump, 3);
            assert!(asked.contains("outcome=pending detail=1 ") && asked.ends_with("\"Write a file\""), "{label}: {dump}");
        }
        assert_eq!(items(&dump, 2), [NOTES_ITEM], "{label}: {dump}");
        real.stop();
    }

    let Some(mut real) = Real::new("request-only", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            ask("p1", "call_2", &format!("[{NOTES_DIFF}]")),
            r#"expect-response "p1""#.into(),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["outcome=pending detail=1"]);
    assert!(
        entries_of_tools(&dump).iter().any(|line| line.starts_with("tool call=\"call_2\"") && line.contains("open=permission items=1")),
        "no tool entry from the request: {dump}"
    );
    real.stop();
}

/// The `--- entry` lines of the dump that are tool entries.
fn entries_of_tools(dump: &str) -> Vec<String> {
    dump.lines()
        .filter_map(|line| line.strip_prefix("--- entry "))
        .filter_map(|rest| rest.split_once(' ').map(|(_, entry)| entry.to_string()))
        .filter(|entry| entry.starts_with("tool "))
        .collect()
}

/// `agent-tool-output`: Codex's `_meta` command output streams into the
/// call as one output item, the command, its directory, `exit=none` and
/// the text so far, the conversation at its end; at the exit the call
/// holds the whole text, `exit=1`, and reads failed, `exit 1`.
#[test]
fn a_commands_streamed_output_is_one_item_and_its_exit_ends_the_row() {
    let lines: String = (1..=200).map(|n| format!("line {n}\\n")).collect();
    let Some(mut real) = Real::new("output", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            codex_command(),
            output_delta("first\\n"),
            output_delta(&lines),
            wait_file(&files.gate("done")),
            output_delta("last\\n"),
            tool_meta("c1", r#""terminal_exit":{"terminal_id":"t1","exit_code":1,"signal":null}"#, r#","status":"failed""#),
            says("done"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["line 200"]);
    assert!(entry(&dump, 2).contains("kind=execute status=in_progress open=no items=1"), "{dump}");
    let running = items(&dump, 2);
    assert!(
        running.len() == 1
            && running[0].starts_with("index=0 kind=output command=\"cargo test\" cwd=\"/w\" exit=none omitted=0 \"first\\nline 1\\n")
            && running[0].ends_with("line 200\\n\""),
        "{running:?}"
    );
    assert!(dump.lines().any(|line| line.starts_with("--- conversation ") && line.contains(" at=end")), "{dump}");
    assert!(real.delivered("tool_output") >= 2, "{:?}", real.kinds());

    real.open("done");
    let dump = real.until(&[ENDED]);
    assert!(entry(&dump, 2).contains("status=failed open=no items=1 summary=\"exit 1\""), "{dump}");
    let ended = items(&dump, 2);
    assert!(ended.len() == 1 && ended[0].contains(" exit=1 omitted=0 ") && ended[0].ends_with("line 200\\nlast\\n\""), "{ended:?}");
    real.stop();
}

/// `agent-client-terminal` (a Linux case: the agent's command is `sh`):
/// the agent is offered terminals, has the terminal server run a command
/// in a directory, names its terminal in a tool call, waits for it, reads
/// it back and releases it, each answered; the tool row's output item
/// shows the command line, the directory, `exit=2` and the text. The
/// command exits only once its row shows (its gate, `exit` in its
/// directory), so its exit reaches the row as `tool_output`: a command
/// done before the call names its terminal comes whole in the call's items.
#[cfg(unix)]
#[test]
fn an_agents_terminal_runs_and_its_output_shows_in_the_tool_row() {
    let terminal_request = |id: &str, method: &str, params: &str| {
        let comma = if params.is_empty() { "" } else { "," };
        format!(r#"send {{"jsonrpc":"2.0","id":"{id}","method":"{method}","params":{{"sessionId":"s1"{comma}{params}}}}}"#)
    };
    let mut cwd = String::new();
    let Some(mut real) = Real::new("term", Some("count"), None, |files| {
        cwd = files.work.display().to_string();
        let command = "echo one; echo two; until [ -e exit ]; do sleep 0.01; done; exit 2";
        let create = format!(r#""command":"sh","args":["-c","{command}"],"cwd":{}"#, serde_json::json!(cwd));
        let terminal = r#""terminalId":"brindle-1""#;
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            terminal_request("t1", "terminal/create", &create),
            r#"expect-response "t1""#.into(),
            tool_call("c1", "Count", "execute", "in_progress", r#"[{"type":"terminal","terminalId":"brindle-1"}]"#),
            terminal_request("t2", "terminal/wait_for_exit", terminal),
            r#"expect-response "t2""#.into(),
            terminal_request("t3", "terminal/output", terminal),
            r#"expect-response "t3""#.into(),
            terminal_request("t4", "terminal/release", terminal),
            r#"expect-response "t4""#.into(),
            update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}"#),
            says("done"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&["--- item entry=2 index=0 kind=output command=\"sh -c ", " exit=none omitted=0 \"one\\ntwo\\n\""]);
    real.open("exit");
    let dump = real.until(&[ENDED]);
    let received = real.received();
    assert_eq!(received[0]["method"], "initialize");
    assert_eq!(received[0]["params"]["clientCapabilities"]["terminal"], true, "the offer");
    assert!(entry(&dump, 2).contains("kind=execute status=completed"), "{dump}");
    let shown = items(&dump, 2);
    assert!(
        shown.len() == 1
            && shown[0].starts_with("index=0 kind=output command=\"sh -c ")
            && shown[0].contains(&format!(" cwd={cwd:?} exit=2 omitted=0 \"one\\ntwo\\n\"")),
        "{shown:?}"
    );
    let answer = |id: &str| {
        received.iter().find(|message| message["id"] == id && message.get("method").is_none()).cloned().unwrap_or_default()
    };
    assert_eq!(answer("t1")["result"]["terminalId"], "brindle-1", "the create's answer");
    assert_eq!(answer("t2")["result"]["exitCode"], 2, "the wait's answer");
    let read = answer("t3");
    assert!(read["result"]["output"] == "one\ntwo\n" && read["result"]["truncated"] == false, "the output's answer {read}");
    assert_eq!(answer("t4")["result"], serde_json::json!({}), "the release's answer");
    assert!(real.delivered("tool_output") >= 1, "{:?}", real.kinds());
    real.stop();
}

/// Codex's capture of a command and its Guardian review
/// (`codex-acp-2.12.1-command-tool-call.log`, OpenSpec change
/// `agents-zone-review-fixes`).
const CODEX_REVIEW_LOG: &str = include_str!("../../../../remote-agent/tests/fixtures/acp/codex-acp-2.12.1-command-tool-call.log");

/// Codex's capture of a Guardian review a `session/cancel` aborted: the
/// failing update sends no `rawInput`.
const CODEX_ABORTED_LOG: &str = include_str!("../../../../remote-agent/tests/fixtures/acp/codex-acp-2.12.1-guardian-aborted.log");

/// The `update` objects of `log`'s `session/update`s about its Guardian
/// review, in order: its `tool_call` and its update.
fn codex_review_updates(log: &str) -> [String; 2] {
    let updates: Vec<String> = log
        .lines()
        .filter_map(|line| line.strip_prefix("a>c\t"))
        .filter(|line| line.contains("guardian_assessment"))
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["params"]["update"].to_string())
        .collect();
    updates.try_into().unwrap()
}

/// `agent-tool-review`: Codex's Guardian review, replayed from its capture
/// through the client, reads `review=in_progress` while it runs and its
/// words, status and risk once a `tool_call_update` completes it; a
/// command whose title has several lines and no content reads `open=no
/// items=0`.
#[test]
fn a_review_reads_in_progress_then_approved() {
    let [running, approved] = codex_review_updates(CODEX_REVIEW_LOG);
    let command = update(
        r#"{"sessionUpdate":"tool_call","toolCallId":"c9","title":"pwsh -Command \"@'\n# Cycles\n\nA cycle repeats a step.\n'@\"","kind":"execute","status":"in_progress","content":[]}"#,
    );
    let Some(mut real) = Real::new("review", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            update(&running),
            command,
            wait_file(&files.gate("done")),
            update(&approved),
            says("done"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["call=\"c9\""]);
    let review = entry(&dump, 2);
    assert!(
        review.contains("kind=think status=in_progress open=no items=1 summary=\"in review\" review=in_progress \"Guardian Review\""),
        "{dump}"
    );
    assert!(entry(&dump, 3).contains("kind=execute status=in_progress open=no items=0 \"pwsh -Command"), "{dump}");
    real.open("done");
    let dump = real.until(&[ENDED]);
    assert!(
        entry(&dump, 2).contains(
            "status=completed open=no items=1 summary=\"approved \u{b7} risk low\" review=approved risk=low \"Guardian Review\""
        ),
        "{dump}"
    );
    assert!(real.delivered("tool_changed") >= 1, "{:?}", real.kinds());
    real.stop();
}

/// `agent-tool-review`'s abort: escape mid-review sends the cancel through
/// the client and the core to the agent, which (as in Codex's capture)
/// fails the review's row with its `rawOutput`'s review `aborted` and ends
/// the turn cancelled: the row reads failed, `aborted`.
#[test]
fn a_review_aborted_by_escape_reads_aborted() {
    let [reviewing, aborted] = codex_review_updates(CODEX_ABORTED_LOG);
    let Some(mut real) = Real::new("aborted", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            update(&reviewing),
            "expect session/cancel".into(),
            update(&aborted),
            stop("cancelled"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&["review=in_progress"]);
    real.cx.simulate_keystrokes("escape");
    let dump = real.until(&["turn=ended:cancelled"]);
    assert!(
        entry(&dump, 2).contains("kind=think status=failed open=no items=1 summary=\"aborted\" review=aborted \"Guardian Review\""),
        "{dump}"
    );
    assert_eq!(real.sent("session/cancel"), 1);
    real.stop();
}

/// `agent-tool-bounds`' output: lines of [`BOUNDS_LINE_BYTES`] bytes, some
/// 200 KiB in all, sent [`BOUNDS_PER_DELTA`] lines a `_meta` delta.
const BOUNDS_LINES: usize = 18_600;
const BOUNDS_PER_DELTA: usize = 400;
/// `out 000000\n`.
const BOUNDS_LINE_BYTES: usize = 11;
/// What an output item keeps (`brindle_transcript::ITEM_LIMIT`).
const BOUNDS_ITEM_LIMIT: usize = 64 * 1024;

/// `agent-tool-bounds`: 200 KiB of output streamed through the client
/// keeps its newest whole lines within 64 KiB, counting what it dropped,
/// and reads `exit 0`; a call with 40 items keeps 32 and reads `more=8`.
#[test]
fn a_calls_output_and_items_keep_within_their_bounds() {
    let Some(mut real) = Real::new("bounds", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), codex_command()]);
        for start in (0..BOUNDS_LINES).step_by(BOUNDS_PER_DELTA) {
            let data: String = (start..(start + BOUNDS_PER_DELTA).min(BOUNDS_LINES)).map(|n| format!("out {n:06}\\n")).collect();
            steps.push(output_delta(&data));
        }
        let items: Vec<String> =
            (0..40).map(|n| format!(r#"{{"type":"content","content":{{"type":"text","text":"item {n}"}}}}"#)).collect();
        steps.extend([
            tool_meta("c1", r#""terminal_exit":{"terminal_id":"t1","exit_code":0,"signal":null}"#, r#","status":"completed""#),
            tool_call("c2", "Many items", "edit", "completed", &format!("[{}]", items.join(","))),
            says("done"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&[ENDED]);
    assert!(entry(&dump, 2).contains("status=completed open=no items=1 summary=\"exit 0\""), "{dump:.2000}");
    let output = items(&dump, 2);
    let [item] = output.as_slice() else { panic!("items {output:?}") };
    let omitted: usize = item.split(' ').find_map(|field| field.strip_prefix("omitted=")).and_then(|n| n.parse().ok()).unwrap();
    // The kept text is escaped onto the line: one `\n` per line kept.
    let kept = item.matches("\\n").count() * BOUNDS_LINE_BYTES;
    assert!(
        omitted > 0 && kept <= BOUNDS_ITEM_LIMIT && omitted + kept == BOUNDS_LINES * BOUNDS_LINE_BYTES,
        "omitted={omitted} with {kept} bytes kept, of {}",
        BOUNDS_LINES * BOUNDS_LINE_BYTES
    );
    assert!(item.ends_with(&format!("out {:06}\\n\"", BOUNDS_LINES - 1)), "…{}", &item[item.len().saturating_sub(80)..]);
    assert!(entry(&dump, 3).contains("status=completed open=no items=32 more=8 \"Many items\""), "{}", entry(&dump, 3));
    let many = items(&dump, 3);
    assert!(many.len() == 32 && many[31] == "index=31 kind=text cut=no \"item 31\"", "{} items, {:?}", many.len(), many.last());
    assert!(real.delivered("tool_output") >= 2, "{:?}", real.kinds());
    real.stop();
}

/// `agent-no-command`: an agent profile whose command doesn't exist. The
/// core refuses the spawn: the zone is `not-started` with the message
/// naming the command, the prompt input is disabled, the first prompt is
/// the draft, and no session is left on the server.
#[test]
fn an_agent_whose_command_is_missing_doesnt_start_and_keeps_the_draft() {
    let Some(core) = RealCore::new("nocmd") else { return };
    let files = Files { work: core.work().to_path_buf() };
    let mut request = core.agent_request(&files.gate("unused"));
    (request.command, request.args) = ("no-such-agent".into(), Vec::new());
    let mut real = Real::with_request(core, files, request, Some("hi"), None);
    let dump = real.until(&["state=not-started"]);
    assert!(dump.starts_with("--- agent zone=1 state=not-started message=\"the agent no-such-agent didn't start: "), "{dump}");
    assert!(dump.contains("--- prompt status=disabled"), "{dump}");
    assert_eq!(real.draft(), "hi");
    assert_eq!(real.connection.list().unwrap(), [], "sessions left");
    real.stop();
}

/// `windows-agent-batch-hint` (deleted, as the Windows job runs this): an
/// agent profile whose command `my-agent` is a `.cmd` on the profile's
/// `PATH` isn't started. The core's refusal names the file and `cmd /c
/// my-agent`, the zone is `not-started` with it, the prompt input is
/// disabled, and no session is left on the server.
#[cfg(windows)]
#[test]
fn an_agent_whose_command_is_a_batch_file_doesnt_start_and_says_how_to_run_it() {
    let Some(core) = RealCore::new("batch") else { return };
    let files = Files { work: core.work().to_path_buf() };
    let bin = files.work.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("my-agent.cmd"), "@echo off
exit /b 0
").unwrap();
    let mut request = core.agent_request(&files.gate("unused"));
    (request.command, request.args) = ("my-agent".into(), Vec::new());
    let path = format!("{};{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    request.env.insert("PATH".into(), path);
    let mut real = Real::with_request(core, files, request, Some("hi"), None);
    let dump = real.until(&["state=not-started"]);
    let line = dump.lines().next().unwrap_or_default();
    assert!(
        line.starts_with("--- agent zone=1 state=not-started message=\"the agent my-agent didn't start: ")
            && line.contains("my-agent is a batch file (")
            && line.contains("my-agent.cmd); run it as `cmd /c my-agent`\""),
        "not the batch file's hint: {dump}"
    );
    assert!(dump.contains("--- prompt status=disabled"), "{dump}");
    assert_eq!(real.draft(), "hi");
    assert_eq!(real.connection.list().unwrap(), [], "sessions left");
    real.stop();
}

/// What the dump shows while the agent needs a login.
const NEEDS_LOGIN: &str = "state=login-required";

/// What the dump shows while the agent logs in.
const LOGGING_IN: &str = "state=logging-in";

/// What the dump shows once the agent is ready.
const READY: &str = "state=ready";

/// Two agent login methods, as `initialize` offers them.
const TWO_LOGINS: &str =
    r#"[{"id":"oauth-personal","name":"Log in with Google"},{"id":"api-key","name":"API Key","description":"Use an API key"}]"#;

/// The two methods' choices, in order, as the dump shows them.
const TWO_CHOICES: &str = "--- login choice method=\"oauth-personal\" kind=agent \"Log in with Google\"\n\
                           --- login choice method=\"api-key\" kind=agent \"API Key\" description=\"Use an API key\"\n";

/// An agent that records what it is sent and answers `initialize` offering
/// the login `methods` (a JSON array).
fn offering_logins(files: &Files, methods: &str) -> Vec<String> {
    vec![
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{{}},"authMethods":{methods}}}"#),
    ]
}

/// As [`offering_logins`], whose `session/new` needs a login.
fn login_at_start(files: &Files, methods: &str) -> Vec<String> {
    let mut steps = offering_logins(files, methods);
    steps.extend(["expect session/new".into(), r#"respond-error -32000 "run fake login""#.into()]);
    steps
}

/// The login's `session/new`, then a turn answering `Hello!`.
fn then_hello() -> [String; 5] {
    [
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        "expect session/prompt".into(),
        says("Hello!"),
        stop("end_turn"),
    ]
}

/// The dump's `--- login …` lines.
fn login_lines(dump: &str) -> Vec<&str> {
    dump.lines().filter(|line| line.starts_with("--- login ")).collect()
}

/// `agent-login`'s first run: a login demanded by `session/new`, with no
/// method offered, shows the agent's message, a disabled prompt input and
/// no login row.
#[test]
fn a_login_demanded_at_the_start_shows_the_agents_words_and_no_row() {
    let Some(mut real) = Real::new("login", None, None, |files| login_at_start(files, "[]")) else { return };
    let dump = real.until(&[NEEDS_LOGIN]);
    assert!(dump.contains("run fake login"), "{dump}");
    assert!(dump.contains("--- prompt status=disabled"), "{dump}");
    assert!(login_lines(&dump).is_empty(), "no method, no login row: {dump}");
    real.stop();
}

/// `agent-first-prompt-login`: a launch's first prompt to an agent whose
/// `session/new` needs a login and offers no method is never sent and is
/// left as a plain draft: no login row, no first prompt waiting for one.
#[test]
fn a_first_prompt_to_an_agent_needing_a_login_is_left_as_the_draft() {
    let Some(mut real) = Real::new("first-login", Some("hi"), None, |files| login_at_start(files, "[]")) else { return };
    // Whether the session ran before the demand or after, nothing stays
    // queued (`a_first_prompt_queued_before_a_login_demand_is_left_as_the_draft`).
    let dump = real.until_that("the login demand with nothing queued", |dump| dump.contains(NEEDS_LOGIN) && !dump.contains("--- queued"));
    assert_eq!(real.draft(), "hi");
    assert!(login_lines(&dump).is_empty(), "a login row: {dump}");
    assert_eq!(real.prompts_sent(), Vec::<String>::new());
    real.stop();
}

/// The race behind the flake on PR #280's Windows build: the session runs
/// while the agent starts, so the launch's prompt is handed over and the
/// server holds it as waiting; only then does `session/new` ask for a login
/// the zone can't run. The user's decision of 2026-12-15: it is taken out of
/// the queue and left as the draft, as when the login demand comes first.
#[test]
fn a_first_prompt_queued_before_a_login_demand_is_left_as_the_draft() {
    let Some(mut real) = Real::new("first-login-queued", Some("hi"), None, |files| {
        let mut steps = offering_logins(files, "[]");
        steps.extend(["expect session/new".into(), wait_file(&files.gate("new")), r#"respond-error -32000 "run fake login""#.into()]);
        steps
    }) else { return };
    real.until(&["--- queued waiting \"hi\"\n"]);
    real.open("new");
    let dump = real.until_that("the login demand with nothing queued", |dump| dump.contains(NEEDS_LOGIN) && !dump.contains("--- queued"));
    assert_eq!(real.draft(), "hi", "{dump}");
    assert!(real.prompts_sent().is_empty());
    real.stop();
}

/// `agent-login`'s second run: a login demanded by a prompt after a
/// finished turn while another prompt waits. The turn fails, the waiting
/// prompt is held and can't be sent again; Remove Queued Prompt discards it
/// through the client; the prompt input is disabled, the first turn kept,
/// and only `one` and `two` were sent.
#[test]
fn a_login_demanded_mid_session_holds_the_waiting_prompt_until_discarded() {
    let Some(mut real) = Real::new("expire", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            says("Hello!"),
            stop("end_turn"),
            "expect session/prompt".into(),
            wait_file(&files.gate("expire")),
            r#"respond-error -32000 "session expired""#.into(),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&["agent \"Hello!\""]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&[sessions::WORKING]);
    real.cx.simulate_input("three");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"three\""]);
    real.open("expire");
    real.until(&[NEEDS_LOGIN, "--- queued held reason=login-required resend=no \"three\""]);
    real.cx.dispatch_action(AgentUnqueue);
    let dump = real.until_that("the held prompt discarded", |dump| !dump.contains("--- queued"));
    assert_eq!(field(&dump, "turn"), Some("failed"), "{dump}");
    assert!(dump.contains("--- prompt status=disabled"), "{dump}");
    assert!(dump.contains("session expired"), "{dump}");
    assert!(entries(&dump).starts_with(&["user \"one\"".into(), "agent \"Hello!\"".into(), "user \"two\"".into()]), "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    real.stop();
}

/// `agent-login-methods`: an agent needing a login at the start offers its
/// two methods in order, nothing chosen; tab, space, tab, enter chooses the
/// first, and the zone shows it logging in until the agent answers
/// `authenticate` (a gate); then the agent is ready, a typed prompt is
/// answered, and one `authenticate` went, for `oauth-personal`.
#[test]
fn a_login_method_chosen_by_keys_logs_in_and_the_agent_answers() {
    let Some(mut real) = Real::new("methods", None, None, |files| {
        let mut steps = login_at_start(files, TWO_LOGINS);
        steps.extend(["expect authenticate".into(), wait_file(&files.gate("logged-in")), "respond {}".into()]);
        steps.extend(then_hello());
        steps
    }) else {
        return;
    };
    real.until(&[NEEDS_LOGIN, TWO_CHOICES]);
    real.cx.simulate_keystrokes("tab space tab enter");
    real.until(&[LOGGING_IN, "--- login running method=\"oauth-personal\" \"Log in with Google\""]);
    real.open("logged-in");
    real.until(&[READY]);
    real.cx.simulate_input("hi");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Hello!\""]);
    assert!(login_lines(&dump).is_empty(), "the row went: {dump}");
    assert_eq!(entries(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(real.logins_sent(), ["oauth-personal"]);
    real.stop();
}

/// `agent-login-fails`: a login the agent fails offers the methods again
/// with its words; tab, down, tab, enter chooses the other and logs in;
/// `authenticate` went for both, in order.
#[test]
fn a_failed_login_offers_the_methods_again_and_the_other_logs_in() {
    let Some(mut real) = Real::new("fails", None, None, |files| {
        let mut steps = login_at_start(files, TWO_LOGINS);
        steps.extend([
            "expect authenticate".into(),
            wait_file(&files.gate("fail")),
            r#"respond-error -32603 "browser login timed out""#.into(),
            "expect authenticate".into(),
            "respond {}".into(),
        ]);
        steps.extend(then_hello());
        steps
    }) else {
        return;
    };
    real.until(&[TWO_CHOICES]);
    real.cx.simulate_keystrokes("tab space tab enter");
    real.until(&[LOGGING_IN]);
    real.open("fail");
    real.until(&["browser login timed out", TWO_CHOICES]);
    real.cx.simulate_keystrokes("tab down tab enter");
    let dump = real.until(&[READY]);
    assert_eq!(real.logins_sent(), ["oauth-personal", "api-key"]);
    assert!(login_lines(&dump).is_empty(), "the row went: {dump}");
    real.stop();
}

/// `agent-login-cancel`: while logging in, Cancel login is the one stop
/// (`login:cancel`); enter sends `$/cancel_request` through the client and
/// the core, the methods come back, the agent's late answer to the
/// cancelled `authenticate` starts nothing, and choosing again logs in:
/// two `authenticate`, two `session/new`.
#[test]
fn cancel_login_sends_the_cancel_and_the_late_answer_starts_nothing() {
    let Some(mut real) = Real::new("cancel", None, None, |files| {
        let mut steps = login_at_start(files, TWO_LOGINS);
        steps.extend([
            "expect authenticate".into(),
            "expect $/cancel_request".into(),
            // The session's second request, under its slot (1 << 32): its
            // process's connection sent `initialize` (OpenSpec change
            // `agents-shared-process`, decision 4).
            format!("respond-to {} {{}}", (1u64 << 32) + 2),
            "expect authenticate".into(),
            "respond {}".into(),
        ]);
        steps.extend(then_hello());
        steps
    }) else {
        return;
    };
    real.until(&[TWO_CHOICES]);
    real.cx.simulate_keystrokes("tab space tab enter");
    real.until(&[LOGGING_IN]);
    real.cx.simulate_keystrokes("tab");
    assert_eq!(real.focused(), "login:cancel");
    real.cx.simulate_keystrokes("enter");
    real.until(&[NEEDS_LOGIN, TWO_CHOICES]);
    real.cx.simulate_keystrokes("tab space tab enter");
    real.until(&[READY]);
    assert_eq!(real.sent("$/cancel_request"), 1, "the cancel went");
    assert_eq!(real.logins_sent(), ["oauth-personal", "oauth-personal"]);
    assert_eq!(real.sent("session/new"), 2, "the late answer started a session");
    real.stop();
}

/// `agent-login-prompt`: a login demanded by a prompt while another waits:
/// the turn fails and the waiting prompt is held; shift-tab, space, tab,
/// enter logs in; the held prompt can be sent again, and Send Again sends
/// it in the same session; the failed turn is kept.
#[test]
fn a_prompt_held_for_a_login_is_sent_again_after_it() {
    let Some(mut real) = Real::new("resend", Some("one"), None, |files| {
        let mut steps = offering_logins(files, TWO_LOGINS);
        steps.extend([
            "expect session/new".into(),
            r#"respond {"sessionId":"s1"}"#.into(),
            "expect session/prompt".into(),
            wait_file(&files.gate("expire")),
            r#"respond-error -32000 "session expired""#.into(),
            "expect authenticate".into(),
            "respond {}".into(),
            "expect session/prompt".into(),
            says("sent again"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&[sessions::WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.open("expire");
    real.until(&[NEEDS_LOGIN, "--- queued held reason=login-required resend=no \"two\""]);
    real.cx.simulate_keystrokes("shift-tab space tab enter");
    real.until(&[READY, "--- queued held reason=login-required resend=yes \"two\""]);
    real.cx.dispatch_action(AgentResend);
    let dump = real.until(&["agent \"sent again\""]);
    assert_eq!(real.logins_sent(), ["oauth-personal"]);
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    assert_eq!(real.sent("session/new"), 1, "the same session");
    assert_eq!(entries(&dump).first().map(String::as_str), Some("user \"one\""), "the failed turn kept: {dump}");
    real.stop();
}

/// `agent-first-prompt-after-login`: a launch's first prompt to an agent
/// whose `session/new` needs a login shows read-only in the disabled input
/// (`first="hi"`) through the login: tab, space, tab, enter chooses the
/// first method, and once the agent answers `authenticate` (a gate) and is
/// ready, `hi` goes once through the client and is answered.
#[test]
fn a_first_prompt_waits_through_a_login_and_goes_once_ready() {
    let Some(mut real) = Real::new("first-after", Some("hi"), None, |files| {
        let mut steps = login_at_start(files, TWO_LOGINS);
        steps.extend(["expect authenticate".into(), wait_file(&files.gate("logged-in")), "respond {}".into()]);
        steps.extend(then_hello());
        steps
    }) else {
        return;
    };
    real.until(&[NEEDS_LOGIN, TWO_CHOICES, "--- queued waiting \"hi\""]);
    real.cx.simulate_keystrokes("tab tab space tab enter");
    let dump = real.until(&[LOGGING_IN]);
    assert!(dump.contains("--- queued waiting \"hi\""), "the first prompt waits through the login: {dump}");
    assert_eq!(real.prompts_sent(), Vec::<String>::new());
    real.open("logged-in");
    let dump = real.until(&["agent \"Hello!\""]);
    assert_eq!(entries(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    assert!(!dump.contains("--- queued"), "nothing waits any more: {dump}");
    assert_eq!(real.prompts_sent(), ["hi"]);
    real.stop();
}

/// `windows-agent-login` (deleted, as the Windows job runs this and the
/// cancel test beside it): a launch's first prompt waits read-only through
/// a login cancelled and then made with the second method, and goes once:
/// two `authenticate` (`oauth-personal`, `api-key`), the `$/cancel_request`
/// between them, two `session/new`, the late answer starting nothing.
#[test]
fn a_cancelled_login_then_the_other_method_sends_the_first_prompt_once() {
    let Some(mut real) = Real::new("cancel-other", Some("hi"), None, |files| {
        let mut steps = login_at_start(files, TWO_LOGINS);
        steps.extend([
            "expect authenticate".into(),
            "expect $/cancel_request".into(),
            // The session's second request, under its slot (1 << 32): its
            // process's connection sent `initialize` (OpenSpec change
            // `agents-shared-process`, decision 4).
            format!("respond-to {} {{}}", (1u64 << 32) + 2),
            "expect authenticate".into(),
            "respond {}".into(),
        ]);
        steps.extend(then_hello());
        steps
    }) else {
        return;
    };
    real.until(&[NEEDS_LOGIN, TWO_CHOICES, "--- queued waiting \"hi\""]);
    real.cx.simulate_keystrokes("tab tab space tab enter");
    real.until(&[LOGGING_IN, "--- login running method=\"oauth-personal\" \"Log in with Google\""]);
    real.cx.simulate_keystrokes("tab tab enter");
    real.until(&[NEEDS_LOGIN, TWO_CHOICES]);
    real.cx.simulate_keystrokes("tab tab down tab enter");
    let dump = real.until(&["agent \"Hello!\""]);
    assert_eq!(entries(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    assert!(!dump.contains("--- queued"), "nothing waits any more: {dump}");
    assert!(!dump.contains("--- login "), "the row went: {dump}");
    assert_eq!(real.sent("$/cancel_request"), 1, "the cancel went");
    assert_eq!(real.logins_sent(), ["oauth-personal", "api-key"]);
    assert_eq!(real.sent("session/new"), 2, "the late answer started a session");
    assert_eq!(real.prompts_sent(), ["hi"]);
    real.stop();
}
