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
//! `tool_output`, …) the client delivered for the effect it checks.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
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

/// The kinds of the transcript events the client delivered, in order.
type Kinds = Arc<Mutex<Vec<String>>>;

/// The zone's sink, noting the kind (`event`) of each transcript event
/// the client hands it before folding it as the zone's own sink does.
struct Tap {
    sink: Sink,
    kinds: Kinds,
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
        self.sink.reply(request, outcome);
    }
    fn running(&mut self) {
        self.sink.running();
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
    /// when the test skips for want of the built helpers.
    fn new(tag: &str, first: Option<&str>, agent: Option<&str>, steps: impl FnOnce(&Files) -> Vec<String>) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let files = Files { work: core.work().to_path_buf() };
        let script = core.agent_script(&steps(&files));
        let request = core.agent_request(&script);
        Some(Self::with_request(core, files, request, first, agent))
    }

    /// As [`Real::new`], the session started from `request`.
    fn with_request(
        core: RealCore,
        files: Files,
        request: crate::agent::spawn::AgentSpawnRequest,
        first: Option<&str>,
        agent: Option<&str>,
    ) -> Self {
        let mut app = app();
        let config = match agent {
            Some(keys) => format!("[agent]\n{keys}\n\n{FAKE_PROFILE}"),
            None => FAKE_PROFILE.to_string(),
        };
        set_config(&config, &mut app);
        let connection = core.connect(&format!("zone-{}", std::process::id()), OFFER);
        let (sink, feed) = Sink::with_fault(None);
        let kinds = Kinds::default();
        let session = core.spawn_agent_with(&connection, request, Box::new(Tap { sink, kinds: kinds.clone() }));
        let first = first.map(|text| crate::FirstPrompt::new(text.to_string()).unwrap());
        let agent = app.new(|cx| {
            let requests = Box::new(AgentLink::of(session)) as Box<dyn Requests>;
            let model = ChatModel::new("Fake", first);
            Agent::from_parts(model, feed, Some(requests), "fake-acp".into(), Host::Local, None, no_connect(), cx)
        });
        let zone = agent.clone();
        let (view, cx) = app.add_window_view(|window, cx| AgentView::new(zone, Theme::default(), None, window, cx));
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        let handle = view.read_with(cx, |view, cx| view.focus_handle(cx));
        cx.update(|window, _| window.focus(&handle));
        cx.run_until_parked();
        Self { core, connection, files, kinds, agent, view, cx }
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
            panic!("never showed {what}; the dump:\n{dump}\n{}", self.core.logs());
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

/// `agent-turn`: a prompt typed into an idle zone is a draft until enter,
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
    assert_eq!(real.draft(), "hi");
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

    real.open("definition");
    let dump = real.until(&[ENDED]);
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
