use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, Write};
use std::time::Instant;

use brindle_remote_protocol::client::{BillingSetting, StartingOption, Suggestions};
use brindle_remote_protocol::serde_json::{self, Map, Value, json};
use brindle_remote_protocol::tools::{FileAnswer, MAX_SEND_FILES, ToolToken};
use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::{
    Attachment, ChildState, Continuation, Conversation, Entry, EntryId, Event, ITEM_LIMIT, LoginMethod,
    MAX_OPTIONS, MAX_PATH, Plan, ReplayRef, SendingHow, Slot as QueueSlot, TEXT_CHUNK, ThreadId, ToolHint, ToolItem, Transcript,
    TurnState, is_place,
};

use crate::agent_files::Source;

use crate::acp::dialect::{Dialect, Unsupported};
use crate::acp::envelope::Id;
use crate::acp::forms::{OptionKey, PromptSupport};
use crate::acp::lines::{Lines, Partial};
use crate::acp::envelope::MAX_ID_LEN;
use crate::acp::scan::{At, Field, MAX_KEY, MAX_METHOD, MAX_VERSION, Scan, ScanParts, Text};
use crate::acp::plain::{self, Mode};
use crate::acp::limits::{
    MAX_CHILD_OPEN_OUTPUTS, MAX_CHILD_TASK, MAX_CHILDREN, MAX_FULL_LOGS, MAX_PLAN_FILES, MAX_SESSION_ID, MAX_TERMINAL_ENV, MAX_TERMINAL_ID_LEN, MAX_TERMINAL_REQUESTS, MAX_TERMINALS,
};
use crate::acp::reduce::{Announced, Children, LogSize, ThreadLog, ended_turn, keep_plan_file};
use crate::acp::reduce::{
    AfterLogin, AgentSession, Applied, BadRun, Clearing, ContinueOrigin, Greeting, KeptValue, Log, Login, Offer, OpenOutput, Phase, Replay,
    MessageCalls, MessageMark, OwnStop, ReplayEnd, Restart, Run, Process, RunKind, StandardSeen, Start, Store, Terminal, Terminals, ToolBook, Via, env_len,
    kept_from_value, kept_to_value, tool_index,
};
use crate::acp::rpc::{Ask, Cancelled, ChildWaiting, Purpose, Rpc, Waiting};
use crate::acp::share::{EMPTY_ROOM, Slot};
use crate::acp::limits::ANCHORS_LIMIT;
use crate::acp::reduce::{Anchors, REWOUND, UsageFacts, anchor_bound, anchor_weight};
use crate::acp::reduce::{LastCalls, MAX_LAST_CALLS, MAX_SERVER_NAME, Missing, Starts, Told, ToolStart, Tools};
use crate::acp::reduce::{MAX_OWN_CALL_ID, MAX_OWN_CALLS, OwnCall, OwnCalls, OwnStage, Resent};
use crate::acp::reduce::{HeardCall, HeardCalls, KeptRequests, Lost, MAX_HEARD_CALLS, MAX_HEARD_ID, MAX_HEARD_MCP, SessionRules};
use crate::acp::reduce::{Instructions, SentStore};
use crate::acp::remote_control::{Change, Heard};
use brindle_transcript::RemoteControl;
use brindle_transcript::{MAX_SENT_CAPTION, MAX_SENT_FILES, MAX_SENT_NAME, SentId, SentPath, StoreName, Thread};
use crate::acp::air::{AgentAir, GoalControl};
use brindle_transcript::GoalAction;
use crate::usage::{MAX_TEXT, Origin, RunId};

use super::Restored;
use super::format::{Limited, Unreadable};

/// `events` with each run of `Appended`s to one entry merged into as few
/// as fit [`TEXT_CHUNK`] each: they fold to the same text. The events are
/// moved, not copied.
pub(super) fn merged(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::with_capacity(events.len());
    for event in events {
        if let Event::Appended { id, text } = &event
            && let Some(Event::Appended {
                id: last_id,
                text: last,
            }) = out.last_mut()
            && last_id == id
            && last.len() + text.len() <= TEXT_CHUNK
        {
            last.push_str(text);
            continue;
        }
        // Output to one item, as the fold appends it: `a` then `b` folds as
        // `a + b` (`agents-tool-content` decision 8), the later exit kept.
        if let Event::ToolOutput {
            id,
            item,
            text,
            exit,
        } = &event
            && let Some(Event::ToolOutput {
                id: last_id,
                item: last_item,
                text: last,
                exit: last_exit @ None,
            }) = out.last_mut()
            && (*last_id, *last_item) == (*id, *item)
            && last.len() + text.len() <= ITEM_LIMIT
        {
            last.push_str(text);
            last_exit.clone_from(exit);
            continue;
        }
        out.push(event);
    }
    out
}

/// The partial line's bytes, all of them.
pub(super) fn partial_bytes(session: &AgentSession) -> &[u8] {
    match session.process.lines.partial() {
        Partial::Collecting(bytes) => bytes,
        Partial::TooLong { .. } | Partial::Resyncing { .. } => &[],
    }
}

/// What a record writes of the fields kept as changes (OpenSpec change
/// `agents-checkpoint-deltas`, decisions 3 and 4).
pub(super) struct Changes<'a> {
    /// `lines.from`: the partial line's bytes written start there; 0 when
    /// they are written whole, and then left out.
    pub(super) from: u64,
    /// The login methods, written when they are `Some`.
    pub(super) methods: Option<&'a [LoginMethod]>,
    /// The outputs: each one set or, `None`, closed; written when there is
    /// one.
    pub(super) outputs: Vec<(&'a str, Option<&'a OpenOutput>)>,
    /// The dismissed plans' records (OpenSpec change `agents-plans`),
    /// written when they are `Some`.
    pub(super) dismissed: Option<&'a BTreeMap<String, Plan>>,
    /// The agent's message ids and the placed cursors (OpenSpec change
    /// `agents-air-session-management`, decision 13): each set to its
    /// entry or, `None`, forgotten; written when there is one.
    pub(super) messages: Vec<(&'a str, Option<EntryId>)>,
    pub(super) cursors: Vec<(&'a str, Option<EntryId>)>,
}

/// A patch of an id map as the state's object: each id to its entry, or
/// `null` when forgotten.
fn id_patch(patch: &[(&str, Option<EntryId>)]) -> Value {
    Value::Object(
        patch
            .iter()
            .map(|(id, entry)| ((*id).to_owned(), entry.map_or(Value::Null, |entry| entry.0.into())))
            .collect(),
    )
}

/// What follows the fields: the base's log (the subagents' kept logs are
/// written from the session beside it) or a segment's events, the main
/// log's and each subagent log's (`agents-air-background-work`, decision
/// 14).
pub(super) enum Body<'a> {
    Log(ReplayRef<'a>),
    Events(&'a [Event], &'a [(ThreadId, Event)]),
}

/// The state's `children` object (`agents-air-background-work`, decisions
/// 4 and 14): the next thread id, the next end's place, and each announced
/// child session with its thread, its place among the ends when ended,
/// and its log's size, run, tool epoch and open outputs (its entries are
/// `child_logs`' or `child_events`'); then, in `past`, the subagents whose
/// child sessions were forgotten (`agents-breadcrumb-menus`, decision 5),
/// left out when none. `None` when the session announced none.
fn children_value(children: &Children) -> Option<Value> {
    if children.held() == 0 && children.next == ThreadId::FIRST && children.ends == 0 && !children.full_said {
        return None;
    }
    let sessions: Vec<Value> = children
        .sessions
        .iter()
        .map(|(session, announced)| {
            let mut value = announced_value(announced);
            value["session"] = json!(session);
            value
        })
        .collect();
    let mut value = json!({"next": children.next.0, "ends": children.ends, "sessions": sessions});
    if !children.past.is_empty() {
        value["past"] = children.past.iter().map(announced_value).collect();
    }
    // Whether the main log said a subagent past `MAX_CHILDREN` wasn't
    // kept, so a restart doesn't say it again; left out when not.
    if children.full_said {
        value["full_said"] = json!(true);
    }
    Some(value)
}

/// One subagent in [`children_value`], without its child session. A full
/// log's size is left out, so a state with four subagents or fewer encodes
/// as before sizes existed.
fn announced_value(announced: &Announced) -> Value {
    let Announced { thread, log, ended } = announced;
    let mut kept = json!({"tool_epoch": log.book.tool_epoch.0});
    match log.size {
        LogSize::Full => {}
        LogSize::Short => kept["size"] = json!(SHORT),
    }
    if let Some(run) = log.run {
        kept["run"] = run_value(run);
    }
    if !log.book.outputs.is_empty() {
        let outputs: Map<String, Value> = log
            .book
            .outputs
            .iter()
            .map(|(terminal, open)| (terminal.clone(), open_output_value(open)))
            .collect();
        kept["outputs"] = Value::Object(outputs);
    }
    let mut value = json!({"thread": thread.0, "log": kept});
    if let Some(ended) = ended {
        value["ended"] = (*ended).into();
    }
    value
}

/// A short log's `size`.
const SHORT: &str = "short";

/// The state's `instructions`.
const CARRIED: &str = "carried";
const LEFT_OUT: &str = "left_out";

/// A JSON object written a field at a time; the keys are this module's
/// own names, which need no escaping.
struct ObjectOut<'w, 'a> {
    out: &'w mut Limited<'a>,
    first: bool,
}

impl<'w, 'a> ObjectOut<'w, 'a> {
    fn start(out: &'w mut Limited<'a>) -> io::Result<Self> {
        out.write_all(b"{")?;
        Ok(Self { out, first: true })
    }

    /// Writes the key `name`, and gives the writer its value goes to.
    fn key(&mut self, name: &str) -> io::Result<&mut Limited<'a>> {
        if !self.first {
            self.out.write_all(b",")?;
        }
        self.first = false;
        self.out.write_all(b"\"")?;
        self.out.write_all(name.as_bytes())?;
        self.out.write_all(b"\":")?;
        Ok(self.out)
    }

    fn value(&mut self, name: &str, value: &Value) -> io::Result<()> {
        serde_json::to_writer(self.key(name)?, value).map_err(io::Error::from)
    }

    fn end(self) -> io::Result<()> {
        self.out.write_all(b"}")
    }
}

/// Writes `session`'s state into `out` as one JSON object: every field but
/// the log, those kept as changes as `changes` says, then `body`. The
/// fields come in a fixed order, the log or events last; the small ones
/// are built as values, and the log and the events stream from the
/// session.
pub(super) fn write_state(
    out: &mut Limited<'_>,
    session: &AgentSession,
    changes: &Changes<'_>,
    body: Body<'_>,
) -> io::Result<()> {
    let mut lines = lines_value(&session.process.lines);
    if let Some(object) = lines.as_object_mut()
        && changes.from > 0
    {
        object.insert("from".into(), changes.from.into());
    }
    let mut state = ObjectOut::start(out)?;
    state.value("acp", &session.rpc.dialect().version().into())?;
    state.value("cwd", &session.cwd.as_str().into())?;
    state.value("version", &session.version.as_str().into())?;
    state.value("phase", &phase_value(&session.phase))?;
    state.value("rpc", &rpc_value(&session.rpc))?;
    state.value(
        "run",
        &session.process.run.map_or(Value::Null, run_value),
    )?;
    // The tool calls are the log's from here on (decision 2).
    state.value("tool_epoch", &session.process.book.tool_epoch.0.into())?;
    // The open outputs (`agents-tool-content` decision 8): a base's all of
    // them, a segment's those changed, left out when there are none.
    if !changes.outputs.is_empty() {
        let outputs: Map<String, Value> = changes
            .outputs
            .iter()
            .map(|(terminal, open)| {
                let open = open.map_or(Value::Null, open_output_value);
                ((*terminal).to_owned(), open)
            })
            .collect();
        state.value("outputs", &Value::Object(outputs))?;
    }
    state.value(
        "bad_lines",
        &session.process.bad.map_or(0, |bad| bad.lines).into(),
    )?;
    state.value("lines", &lines)?;
    // The session's slot in its agent process and the process's stdout
    // offset past its last line (OpenSpec change `agents-shared-process`,
    // decisions 5 and 14): small, so whole in every record.
    state.value("slot", &session.slot.map_or(Value::Null, |slot| slot.get().into()))?;
    state.value("stream", &session.stream.into())?;
    if let Some(methods) = changes.methods {
        serde_json::to_writer(state.key("methods")?, methods).map_err(io::Error::from)?;
    }
    // The dismissed plans, as a list in id order, written as the methods
    // are (`agents-plans` decision 12).
    if let Some(dismissed) = changes.dismissed {
        let plans: Vec<&Plan> = dismissed.values().collect();
        serde_json::to_writer(state.key("dismissed")?, &plans).map_err(io::Error::from)?;
    }
    // Left out when false, so a state written before
    // `agents-session-list` reads as one whose agent lists nothing.
    if session.lists {
        state.value("lists", &json!(true))?;
    }
    // Left out when false (`agents-clear-rename`).
    if session.closes {
        state.value("closes", &json!(true))?;
    }
    // What the agent declares of AIR's session management, and whether it
    // forks (`agents-air-session-management`, decision 13): left out when
    // nothing, so a state written before reads as an agent that does none
    // of it.
    if session.air != AgentAir::default() {
        let air = &session.air;
        let mut written = json!({"index": air.index, "archive": air.archive, "rename": air.rename, "rewind": air.rewind});
        // The goal's control (`agents-air-background-work`, decision 12):
        // the actions it takes, left out when the agent advertised none.
        if let Some(goal) = air.goal {
            written["goal"] = json!(goal.actions());
        }
        state.value("air", &written)?;
    }
    if session.forks {
        state.value("forks", &json!(true))?;
    }
    // Whether its starts carry Brindle's instructions, and whether the one
    // that is out does (`agents-brindle-instructions`, decision 4): left out
    // for an agent that doesn't take them.
    match session.instructions {
        Instructions::NotTaken => {}
        Instructions::Carried => state.value("instructions", &CARRIED.into())?,
        Instructions::LeftOut => state.value("instructions", &LEFT_OUT.into())?,
    }
    // The agent's message ids and the placed cursors, patched as the
    // outputs are: the base writes them all, a segment those that changed.
    if !changes.messages.is_empty() || !changes.cursors.is_empty() {
        let mut anchors = Map::new();
        if !changes.messages.is_empty() {
            anchors.insert("messages".into(), id_patch(&changes.messages));
        }
        if !changes.cursors.is_empty() {
            anchors.insert("cursors".into(), id_patch(&changes.cursors));
        }
        state.value("anchors", &Value::Object(anchors))?;
    }
    if session.pending_clear {
        state.value("pending_clear", &json!(true))?;
    }
    // Whose files beside the agent are read, and where each source keeps
    // them (OpenSpec change `agents-usage-codex`, decision 7): small, so
    // whole in every record, each left out when unset, so a state written
    // before reads as an agent whose files aren't read, from the core's
    // own home. `files_home` is a map by source, so another source joins
    // it, written once resolved even when empty (no source has a home).
    if let Some(source) = session.files_source {
        state.value("files_source", &source.key().into())?;
    }
    if let Some(files_home) = &session.files_home {
        let homes: Map<String, Value> = files_home
            .iter()
            .map(|(source, home)| (source.key().to_owned(), Value::from(home.as_str())))
            .collect();
        state.value("files_home", &Value::Object(homes))?;
    }
    // What the usage ledger's reports name (OpenSpec change
    // `agents-usage-ledger`, decision 4), so a core restart keeps the
    // agent process's run: small, whole in every record, left out when
    // nothing is set, so a state written before reads as a session with no
    // run, an unnamed agent and a new conversation.
    let usage = usage_value(&session.usage);
    if !usage.is_empty() {
        state.value("usage", &Value::Object(usage))?;
    }
    // Brindle's own MCP server (OpenSpec change `agents-mcp-server`,
    // decision 5): small, whole in every record, left out when off. Its
    // tokens are written as they are, so a tool process's next connection
    // reaches the core that adopts the session: a checkpoint is in the
    // holder's memory, never on disk (decision 4).
    if let Tools::On(starts) = &session.tools {
        state.value("tools", &tools_value(starts))?;
    }
    // Its calls that are held (decision 8), whole in every record as well,
    // left out when there are none.
    if !session.own_calls.0.is_empty() {
        state.value("own_calls", &own_calls_value(&session.own_calls)?)?;
    }
    // What was heard of the calls that run (`agents-permission-rules`,
    // decision 5), whole in every record, left out when there are none.
    if !session.heard_calls.calls.is_empty() {
        state.value("heard_calls", &heard_calls_value(&session.heard_calls))?;
    }
    match session.heard_calls.lost {
        Lost::None => {}
        Lost::Unheard => state.value("heard_lost", &json!("unheard"))?,
        Lost::Any => state.value("heard_lost", &json!("any"))?,
    }
    // Left out when on (`agents-air-extensions`, decision 8).
    if session.suggestions == Suggestions::Off {
        state.value("suggestions_off", &json!(true))?;
    }
    // The options' keys and the modes last in effect (`agents-commands`,
    // decision 12), left out when empty.
    if !session.keys.is_empty() {
        let keys: Map<String, Value> = session
            .keys
            .iter()
            .map(|(id, key)| (id.clone(), key.to_value()))
            .collect();
        state.value("option_keys", &Value::Object(keys))?;
    }
    if !session.modes.is_empty() {
        state.value("modes", &json!(session.modes))?;
    }
    // Where the session keeps attached text, and what its agent takes in a
    // prompt (OpenSpec change `agents-prompt-context`, design decision 3):
    // small and bounded, so whole in every record (`agents-checkpoint-
    // deltas` decision 4), and left out when unset, so a state written
    // before reads as a session with no store and an agent that takes
    // text alone.
    if session.store != Store::default() {
        state.value("store", &store_value(&session.store))?;
    }
    // The store of the files the agent sent (OpenSpec change
    // `agents-sent-files`, decision 2), whole in every record as well.
    if let Some(SentStore { name, next }) = &session.sent_store {
        state.value("sent_store", &json!({"name": name.as_str(), "next": next}))?;
    }
    if session.prompts != PromptSupport::default() || session.directories {
        state.value(
            "prompts",
            &json!({
                "embedded": session.prompts.embedded,
                "images": session.prompts.images,
                "directories": session.directories,
            }),
        )?;
    }
    // The starting values not yet set (`agents-option-defaults` decision
    // 13): small and bounded, so whole, and left out when empty, as they
    // are from a conversation's first ready on.
    if !session.starting.is_empty() {
        state.value("starting", &json!(session.starting))?;
    }
    // The conversation's kept values and those a continue hasn't set back
    // yet (`agents-option-restore` decision 12): at most `MAX_OPTIONS`,
    // each from a held option, so whole, and left out when empty.
    if !session.kept.is_empty() {
        state.value("kept", &kept_value(&session.kept))?;
    }
    if !session.restoring.is_empty() {
        state.value("restoring", &kept_value(&session.restoring))?;
    }
    // The conversation a client brought the kept values for
    // (`agents-option-restore-fresh`, decision 8): written only while set,
    // so a state written before reads as a continue in its own log.
    if let Some(brought) = &session.brought {
        state.value("brought", &json!(brought))?;
    }
    // The terminals (OpenSpec change `agents-client-terminals`, decision
    // 10): the agent's environment, up to `MAX_TERMINAL_ENV`, only in a
    // base, since only a spawn or a restart sets it and each is followed by
    // a whole checkpoint; the ids and the waiting requests, within
    // `TERMINALS_STATE`, whole in every record. Each left out when unset,
    // so a state written before reads as a session offering none.
    if let (Body::Log(_), Offer::On { env }) = (&body, &session.terminals.offer) {
        state.value("terminal_env", &json!(env))?;
    }
    if let Some(terminals) = terminals_value(&session.terminals) {
        state.value("terminals", &terminals)?;
    }
    // The plan files by call id, oldest first (`agents-air-background-
    // work`, decision 11): within `PLAN_FILES_STATE`, so whole in every
    // record, and left out when empty.
    if !session.plan_files.is_empty() {
        state.value("plan_files", &json!(session.plan_files))?;
    }
    // The last goal snapshot's time (decision 12), left out when unset;
    // the goal itself is the log's.
    if let Some(updated) = session.goal_updated {
        state.value("goal_updated", &updated.into())?;
    }
    // The subagents (`agents-air-background-work`, decision 14): their
    // sessions and kept logs' state, and the order tasks ended in, whole in
    // every record, each left out when empty. Their entries follow: a
    // base writes each kept log whole by thread, a segment the events
    // each log took since the record before.
    if let Some(children) = children_value(&session.children) {
        state.value("children", &children)?;
    }
    // The order of ends by each task's place among the held tasks, so it
    // costs a few bytes rather than another copy of the ids; an id no
    // task holds any more names nothing and is left out.
    let tasks = session.transcript.tasks();
    let ends: Vec<usize> = session
        .task_ends
        .iter()
        .filter_map(|id| tasks.iter().position(|task| task.id == *id))
        .collect();
    if !ends.is_empty() {
        state.value("task_ends", &json!(ends))?;
    }
    match body {
        Body::Log(log) => {
            if session.children.held() > 0 {
                let mut logs = ObjectOut::start(state.key("child_logs")?)?;
                for Announced { thread, log, .. } in session.children.all() {
                    serde_json::to_writer(logs.key(&thread.0.to_string())?, &log.transcript.replay_ref())
                        .map_err(io::Error::from)?;
                }
                logs.end()?;
            }
            serde_json::to_writer(state.key("log")?, &log)
        }
        Body::Events(events, threads) => {
            if !threads.is_empty() {
                let threads: Vec<(u32, &Event)> = threads.iter().map(|(thread, event)| (thread.0, event)).collect();
                serde_json::to_writer(state.key("child_events")?, &threads).map_err(io::Error::from)?;
            }
            serde_json::to_writer(state.key("events")?, events)
        }
    }
    .map_err(io::Error::from)?;
    state.end()
}

/// The state's `terminals` object: the next id's number and each live
/// terminal's id with its waiting create and waits, as the agent sent
/// their ids; `None` when the session made none.
fn terminals_value(terminals: &Terminals) -> Option<Value> {
    if terminals.next == 0 && terminals.live.is_empty() {
        return None;
    }
    let live: Vec<Value> = terminals
        .live
        .iter()
        .map(|(id, terminal)| {
            let mut value = json!({ "id": id });
            if let Some(create) = terminal.create() {
                value["create"] = create.to_value();
            }
            if !terminal.waits.is_empty() {
                value["waits"] = terminal.waits.iter().map(Id::to_value).collect();
            }
            value
        })
        .collect();
    Some(json!({ "next": terminals.next, "live": live }))
}

/// The terminals from the base's `terminal_env` and the last record's
/// `terminals`. A live terminal's output and state aren't kept: a restored
/// one only waits for the adoption to answer its requests
/// ([`Input::TerminalsLost`](crate::acp::reduce::Input::TerminalsLost)).
fn restore_terminals(env: Option<&Value>, terminals: Option<&Value>) -> Result<Terminals, Unreadable> {
    let bad = Unreadable::Field { name: "terminals" };
    let offer = match env {
        None => Offer::Off,
        Some(env) => {
            let env: BTreeMap<String, String> = serde_json::from_value(env.clone())
                .map_err(|_| Unreadable::Field { name: "terminal_env" })?;
            if env_len(&env) > MAX_TERMINAL_ENV {
                return Err(Unreadable::Field { name: "terminal_env" });
            }
            Offer::On { env }
        }
    };
    let Some(terminals) = terminals else {
        return Ok(Terminals {
            offer,
            ..Terminals::default()
        });
    };
    let next = terminals.get("next").and_then(Value::as_u64).ok_or(bad.clone())?;
    let listed = terminals.get("live").and_then(Value::as_array).ok_or(bad.clone())?;
    if listed.len() > MAX_TERMINALS {
        return Err(bad);
    }
    let mut live = BTreeMap::new();
    let mut waiting = 0;
    for terminal in listed {
        let id = terminal.get("id").and_then(Value::as_str).ok_or(bad.clone())?;
        let create = match terminal.get("create") {
            None => None,
            Some(create) => Some(Id::parse(create).ok_or(bad.clone())?),
        };
        let waits = match terminal.get("waits") {
            None => Vec::new(),
            Some(waits) => waits
                .as_array()
                .ok_or(bad.clone())?
                .iter()
                .map(|wait| Id::parse(wait).ok_or(bad.clone()))
                .collect::<Result<Vec<Id>, Unreadable>>()?,
        };
        waiting += usize::from(create.is_some()) + waits.len();
        if id.len() > MAX_TERMINAL_ID_LEN || waiting > MAX_TERMINAL_REQUESTS {
            return Err(bad);
        }
        live.insert(id.to_owned(), Terminal::restored(create, waits));
    }
    Ok(Terminals { offer, next, live })
}

/// A phase as the state's `phase` object. Of the fields
/// `agents-session-recovery` added, `start` is left out for a new
/// conversation, so its spawning and initializing phases encode as before;
/// a state written without them reads as a new conversation's, its
/// `creating` phase's agent offering nothing ([`restore_phase`]).
fn phase_value(phase: &Phase) -> Value {
    match phase {
        Phase::Spawning { start } => with_start(json!({ "phase": "spawning" }), start),
        Phase::Restarting { start, restart } => {
            let restart = match restart {
                Restart::Login => "login",
                Restart::Clear => "clear",
                Restart::Alone => "alone",
            };
            with_start(json!({ "phase": "restarting", "restart": restart }), start)
        }
        Phase::Creating { greeting, clearing } => {
            let mut value = greeting_value("creating", greeting);
            // Left out for a start (`agents-clear-rename`).
            if let Some(clearing) = clearing {
                value["clearing"] = clearing_value(clearing);
            }
            value
        }
        Phase::Resuming {
            greeting,
            conversation,
            log,
            origin,
        } => {
            let mut value = greeting_value("resuming", greeting);
            value["conversation"] = json!(conversation);
            value["log"] = json!(log_name(*log));
            with_origin(&mut value, *origin);
            value
        }
        Phase::Loading {
            greeting,
            conversation,
            replay,
            end,
            origin,
        } => {
            let mut value = greeting_value("loading", greeting);
            value["conversation"] = json!(conversation);
            with_origin(&mut value, *origin);
            match replay {
                Replay::Muted { updates } => {
                    value["replay"] = json!("muted");
                    value["updates"] = json!(updates);
                }
                Replay::Shown => value["replay"] = json!("shown"),
            }
            // Left out while open (`agents-air-extensions`, decision 10).
            match end {
                ReplayEnd::Open => {}
                ReplayEnd::Seen => value["replay_end"] = json!(true),
            }
            value
        }
        Phase::Ready { session } => json!({ "phase": "ready", "session": session }),
        Phase::Applying {
            session,
            greeting,
            option,
            value,
            applied,
        } => {
            let mut phase = greeting_value("applying", greeting);
            phase["session"] = json!(session);
            phase["option"] = json!(option);
            phase["value"] = json!(value);
            // Left out for starting values, as `agents-option-defaults`
            // wrote it.
            match applied {
                Applied::Starting => {}
                Applied::Restoring => phase["restoring"] = json!(true),
                // The session to close after, if any (`agents-clear-rename`).
                Applied::Clearing { close } => {
                    phase["clearing"] = match close {
                        Some(close) => json!({ "close": close }),
                        None => json!({}),
                    };
                }
            }
            phase
        }
        Phase::Choosing { greeting } => greeting_value("choosing", greeting),
        Phase::LoginRequired(login) => login_value("login_required", login),
        Phase::LoggingIn { login, method } => {
            let mut value = login_value("logging_in", login);
            value["method"] = json!(method);
            value
        }
        Phase::Refused => json!({ "phase": "refused" }),
        Phase::Broken => json!({ "phase": "broken" }),
        Phase::Exited => json!({ "phase": "exited" }),
        Phase::Lost => json!({ "phase": "lost" }),
    }
}

fn with_start(mut value: Value, start: &Start) -> Value {
    match start {
        Start::New => {}
        Start::Continue {
            conversation,
            log,
            origin,
        } => {
            let mut start = json!({
                "conversation": conversation_value(conversation),
                "log": log_name(*log),
            });
            with_origin(&mut start, *origin);
            value["start"] = start;
        }
        Start::Choose => value["start"] = json!("choose"),
        Start::Clear(clearing) => value["start"] = json!({ "clear": clearing_value(clearing) }),
    }
    value
}

/// A continue's origin, on its start or its resuming or loading phase:
/// `"chosen": true` for a chosen one, left out for a named one, so every
/// continue but a choice encodes as before (OpenSpec change
/// `agents-reducer-phase-flags`, decision 3).
fn with_origin(value: &mut Value, origin: ContinueOrigin) {
    match origin {
        ContinueOrigin::Chosen => value["chosen"] = json!(true),
        ContinueOrigin::Named => {}
    }
}

/// A clear under way (`agents-clear-rename`): the old ACP session, the
/// values carried, and whether the new conversation opens on the running
/// agent or one started again.
fn clearing_value(clearing: &Clearing) -> Value {
    let mut value = json!({
        "old": clearing.old,
        "values": kept_value(&clearing.values),
        "via": match clearing.via {
            Via::Session => "session",
            Via::Restart => "restart",
        },
    });
    if let Some(notice) = &clearing.notice {
        value["notice"] = json!(notice);
    }
    value
}

fn restore_clearing(value: &Value) -> Result<Clearing, Unreadable> {
    let name = "clearing";
    let clearing = object(value, name)?;
    let values = restore_kept(clearing.get("values"), name)?;
    let via = match text(clearing, "via")? {
        "session" => Via::Session,
        "restart" => Via::Restart,
        _ => return Err(Unreadable::Field { name }),
    };
    let notice = match clearing.get("notice") {
        None => None,
        Some(Value::String(notice)) => Some(notice.clone()),
        Some(_) => return Err(Unreadable::Field { name }),
    };
    Ok(Clearing {
        old: text(clearing, "old")?.to_owned(),
        values,
        via,
        notice,
    })
}

/// A login phase (`agents-login` decision 15): the greeting's fields, the
/// message, and how it goes on: `session` after a prompt's demand, else
/// the start sent again (`start` left out for a new conversation, as a
/// spawning phase's).
fn login_value(phase: &str, login: &Login) -> Value {
    let mut value = greeting_value(phase, &login.greeting);
    value["message"] = json!(login.message);
    match &login.then {
        AfterLogin::Start(start) => with_start(value, start),
        AfterLogin::Ready { session } => {
            value["session"] = json!(session);
            value
        }
    }
}

/// The phase's greeting; `retitle` (`agents-session-info`, decision 11) and
/// `steering` (`agents-prompt-ghost-text-send-now`) are left out when
/// false, so a greeting that offers neither encodes as before them.
fn greeting_value(phase: &str, greeting: &Greeting) -> Value {
    let mut value = json!({
        "phase": phase,
        "name": greeting.name,
        "version": greeting.version,
        "continuation": continuation_name(greeting.continuation),
    });
    if greeting.retitle {
        value["retitle"] = json!(true);
    }
    if greeting.steering {
        value["steering"] = json!(true);
    }
    value
}

fn conversation_value(conversation: &Conversation) -> Value {
    json!({
        "id": conversation.id,
        "cwd": conversation.cwd,
        "continuation": continuation_name(conversation.continuation),
    })
}

fn continuation_name(continuation: Continuation) -> &'static str {
    match continuation {
        Continuation::ResumeAndLoad => "resume_and_load",
        Continuation::Resume => "resume",
        Continuation::Load => "load",
        Continuation::Neither => "neither",
    }
}

fn log_name(log: Log) -> &'static str {
    match log {
        Log::Kept => "kept",
        Log::Fresh => "fresh",
    }
}

/// A request's purpose as checkpointed; none for a list, which isn't
/// (`agents-session-list` flag 4): its late answer is ignored; nor for a
/// set of an option (`agents-commands` flag 3), nor a rename
/// (`agents-session-info` decision 8).
fn purpose_name(purpose: &Purpose) -> Option<&'static str> {
    Some(match purpose {
        Purpose::NewSession => "new_session",
        Purpose::Prompt => "prompt",
        // The slot's message waits on it (`agents-prompt-ghost-text-send-now`,
        // decision 6), and starts no turn once the person stopped it.
        Purpose::Steer { stopped: false } => "steer",
        Purpose::Steer { stopped: true } => "steer_stopped",
        Purpose::Resume => "resume",
        Purpose::Load => "load",
        Purpose::Authenticate => "authenticate",
        // The applying phase waits on it (`agents-option-defaults`
        // decision 13).
        Purpose::Starting => "starting",
        // Kept without its client request, so a core restart still cuts
        // on the agent's answer (`agents-air-session-management`,
        // decision 13); written with its entry by `rpc_value`. One during
        // which Remote Control was reported on leaves it
        // (`agents-remote-control`, decision 3).
        Purpose::Rewind { connected: false, .. } => "rewind",
        Purpose::Rewind { connected: true, .. } => "rewind_connected",
        // Written with the change by `rpc_value` (`agents-remote-control`,
        // decision 6).
        Purpose::RemoteControl(_) => "remote_control",
        // A fork, archive or rename isn't kept (the same decision): its
        // late answer is to no request.
        Purpose::List { .. }
        | Purpose::SetOption { .. }
        | Purpose::SetTitle { .. }
        | Purpose::Close
        | Purpose::Fork { .. }
        | Purpose::Archive { .. }
        | Purpose::Rename { .. }
        | Purpose::StopTask { .. }
        | Purpose::Goal { .. } => {
            return None;
        }
    })
}

fn run_kind_name(kind: RunKind) -> &'static str {
    match kind {
        RunKind::User => "user",
        RunKind::Agent => "agent",
        RunKind::Thought => "thought",
        RunKind::Relayed => "relayed",
    }
}

/// A change of Remote Control that is out (`agents-remote-control`,
/// decision 6): what was last heard, what the agent has said of it, and
/// whether it was cut or stopped, each left out when unset.
fn change_value(change: &Change) -> Value {
    let mut value = json!({"on": change.on});
    if let Some(before) = &change.before {
        value["before"] = json!(RemoteControl::from(before.clone()));
    }
    if !change.said.is_empty() {
        value["said"] = json!(change.said);
    }
    for (name, set) in [("cut", change.cut), ("stopped", change.stopped)] {
        if set {
            value[name] = json!(true);
        }
    }
    value
}

/// [`change_value`] read back; `None` for anything it doesn't write.
fn restore_change(value: &Value) -> Option<Change> {
    let flag = |name: &str| match value.get(name) {
        None => Some(false),
        Some(set) => set.as_bool(),
    };
    let before = match value.get("before") {
        None => None,
        // Never one that was changing itself.
        Some(before) => Some(Heard::of(Some(&serde_json::from_value(before.clone()).ok()?))?),
    };
    let mut change = Change::new(value.get("on")?.as_bool()?, before);
    if let Some(said) = value.get("said") {
        change.hear(said.as_str()?);
    }
    change.cut |= flag("cut")?;
    change.stopped = flag("stopped")?;
    Some(change)
}

fn rpc_value(rpc: &Rpc) -> Value {
    let outgoing: Vec<Value> = rpc
        .outgoing()
        .iter()
        .filter_map(|(id, purpose)| {
            let name = purpose_name(purpose)?;
            Some(match purpose {
                Purpose::Rewind { entry, .. } => json!([id, name, entry.0]),
                Purpose::RemoteControl(change) => json!([id, name, change_value(change)]),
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
                | Purpose::Close
                | Purpose::Fork { .. }
                | Purpose::Archive { .. }
                | Purpose::Rename { .. }
                | Purpose::StopTask { .. }
                | Purpose::Goal { .. } => json!([id, name]),
            })
        })
        .collect();
    let asked = |ask| -> Vec<Value> {
        rpc.asked(ask)
            .map(|(entry, id)| json!([entry.0, id.to_value()]))
            .collect()
    };
    let mut value = json!({
        "next_id": rpc.next_id(),
        "outgoing": outgoing,
        "permissions": asked(Ask::Permission),
    });
    // Left out when empty (`agents-form-elicitation` decision 7), so a
    // checkpoint with no question encodes as before.
    let questions = asked(Ask::Question);
    if !questions.is_empty() {
        value["questions"] = Value::Array(questions);
    }
    // The subagents' waiting permission requests (`agents-air-background-
    // work`, decision 3), as `[thread, entry, id]`, in the order they came
    // (`agents-breadcrumb-menus`, decision 4), left out when none.
    let children: Vec<Value> = rpc
        .children_waiting()
        .iter()
        .map(|held| json!([held.thread.0, held.entry.0, held.id.to_value()]))
        .collect();
    if !children.is_empty() {
        value["child_permissions"] = Value::Array(children);
    }
    value
}

/// The checkpoint's list of the waiting requests of kind `ask`.
pub(super) fn ask_name(ask: Ask) -> &'static str {
    match ask {
        Ask::Permission => "permissions",
        Ask::Question => "questions",
    }
}

/// The kind of request `entry` shows waiting on a person; none when it
/// shows none, or one already answered.
fn waiting_shown(entry: &Entry) -> Option<Ask> {
    match entry {
        Entry::Permission { outcome: None, .. } => Some(Ask::Permission),
        Entry::Question { outcome: None, .. } => Some(Ask::Question),
        Entry::Permission { outcome: Some(_), .. }
        | Entry::Question { outcome: Some(_), .. }
        | Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => None,
    }
}

/// The first entry of `log` that says of a subagent what this core
/// wouldn't write (OpenSpec change `agents-subagent-spawn-line`, decision
/// 11), a call that messaged one included: a thread at or past `next`, the
/// next one's, or a text past its bound.
fn stray_subagent(log: &Transcript, next: ThreadId) -> Option<EntryId> {
    log.entries().find_map(|(id, entry)| {
        let reads = match entry {
            Entry::Subagent { thread } => *thread < next,
            Entry::SubagentMessage { thread, task } => {
                *thread < next && task.as_ref().is_none_or(|task| task.len() <= MAX_CHILD_TASK)
            }
            Entry::Tool { hint: Some(ToolHint::Message { thread, text }), .. } => {
                *thread < next && text.len() <= MAX_CHILD_TASK
            }
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_)
            | Entry::Sent { .. }
            | Entry::Compaction { .. } => true,
        };
        (!reads).then_some(id)
    })
}

/// Whether the request awaited at `entry` is one a clear or a rewind took
/// from `log` without answering it, as a core did before this one: it cut
/// the entries and went on awaiting their requests. Only what such a core
/// could have written counts.
///
/// - A clear: the entry is one it took. A trim answers what it takes, so
///   after one no earlier request is left.
/// - A rewind, by an agent that `rewinds` (a request awaited is the running
///   process's, whose greeting said so): the entry is past the notice it
///   left, or past a later clear or trim that took the notice. Its id may be
///   another entry's by now, but not an open request's, which would be the
///   one awaited there.
fn cut_unanswered(log: &Transcript, rewinds: bool, entry: EntryId) -> bool {
    let first = log.entries().next().map_or(log.next_id(), |(id, _)| id);
    if entry < first {
        return log.dropped() == 0 && log.cleared_through().is_some_and(|through| entry <= through);
    }
    if !rewinds || log.entry(entry).and_then(waiting_shown).is_some() {
        return false;
    }
    let notice_may_be_gone = log.cleared_through().is_some() || log.dropped() > 0;
    notice_may_be_gone
        || log
            .entries()
            .take_while(|(id, _)| *id < entry)
            .any(|(_, kept)| matches!(kept, Entry::Notice { text, .. } if text == REWOUND))
}

/// A state's bytes as its JSON object.
pub(super) fn state_object(state: &[u8]) -> Result<Map<String, Value>, Unreadable> {
    let state: Value = serde_json::from_slice(state).map_err(|error| Unreadable::NotJson {
        error: error.to_string(),
    })?;
    match state {
        Value::Object(object) => Ok(object),
        Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Array(_) => Err(Unreadable::NotJson {
            error: "not an object".into(),
        }),
    }
}

/// A field of `object`.
fn field<'a>(object: &'a Map<String, Value>, name: &'static str) -> Result<&'a Value, Unreadable> {
    object.get(name).ok_or(Unreadable::Field { name })
}

fn text<'a>(object: &'a Map<String, Value>, name: &'static str) -> Result<&'a str, Unreadable> {
    field(object, name)?
        .as_str()
        .ok_or(Unreadable::Field { name })
}

fn number(object: &Map<String, Value>, name: &'static str) -> Result<u64, Unreadable> {
    field(object, name)?
        .as_u64()
        .ok_or(Unreadable::Field { name })
}

fn optional_text(
    object: &Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, Unreadable> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Unreadable::Field { name }),
    }
}

fn object<'a>(value: &'a Value, name: &'static str) -> Result<&'a Map<String, Value>, Unreadable> {
    value.as_object().ok_or(Unreadable::Field { name })
}

pub(super) fn array<'a>(
    object: &'a Map<String, Value>,
    name: &'static str,
) -> Result<&'a [Value], Unreadable> {
    field(object, name)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or(Unreadable::Field { name })
}

/// A two-element array.
fn pair<'a>(value: &'a Value, name: &'static str) -> Result<(&'a Value, &'a Value), Unreadable> {
    match value.as_array().map(Vec::as_slice) {
        Some([first, second]) => Ok((first, second)),
        Some(_) | None => Err(Unreadable::Field { name }),
    }
}

/// The partial line a record left, as far as a chain's next record may
/// continue it: the tool epoch, the stream offset where the line started,
/// and how many of its bytes the chain holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeldLine {
    epoch: EntryId,
    start: u64,
    len: u64,
}

/// What a chain of records leaves of the fields a segment writes as
/// changes (OpenSpec change `agents-checkpoint-deltas`, decisions 3, 4
/// and 6): the partial line's bytes, the login methods last written and
/// the outputs as patched. [`restore`] takes the rest from the last
/// record.
pub(super) struct Folded {
    partial: Vec<u8>,
    line: Option<HeldLine>,
    methods: Option<Value>,
    outputs: Map<String, Value>,
    /// The dismissed plans last written; `None` before `agents-plans`.
    dismissed: Option<Value>,
    /// The base's `terminal_env`, which no segment writes.
    terminal_env: Option<Value>,
    /// The agent's message ids and the placed cursors as patched
    /// (`agents-air-session-management`, decision 13).
    messages: BTreeMap<String, EntryId>,
    cursors: BTreeMap<String, EntryId>,
}

/// Applies the state's id-map patch `patch` (an object of ids to entries
/// or `null`) to `map`; forgetting an id `map` doesn't hold is no chain
/// this core wrote.
fn patch_ids(map: &mut BTreeMap<String, EntryId>, patch: Option<&Value>) -> Result<(), Unreadable> {
    let name = "anchors";
    let Some(patch) = patch else {
        return Ok(());
    };
    for (id, entry) in object(patch, name)? {
        if entry.is_null() {
            if map.remove(id).is_none() {
                return Err(Unreadable::Field { name });
            }
        } else {
            let entry = entry.as_u64().ok_or(Unreadable::Field { name })?;
            map.insert(id.clone(), EntryId(entry));
        }
    }
    Ok(())
}

impl Folded {
    /// What the base `state`, with the line bytes `partial`, holds; its
    /// `methods` and `outputs` are taken out of it.
    pub(super) fn base(state: &mut Map<String, Value>, partial: &[u8]) -> Result<Self, Unreadable> {
        let mut folded = Self {
            partial: Vec::new(),
            line: None,
            methods: None,
            outputs: Map::new(),
            dismissed: None,
            terminal_env: state.remove("terminal_env"),
            messages: BTreeMap::new(),
            cursors: BTreeMap::new(),
        };
        folded.fold(state, partial, true)?;
        Ok(folded)
    }

    /// Folds a segment's `state` and line bytes `partial` on.
    pub(super) fn segment(
        &mut self,
        state: &mut Map<String, Value>,
        partial: &[u8],
    ) -> Result<(), Unreadable> {
        // Only a base keeps the agent's environment.
        if state.contains_key("terminal_env") {
            return Err(Unreadable::Field { name: "terminal_env" });
        }
        self.fold(state, partial, false)
    }

    fn fold(
        &mut self,
        state: &mut Map<String, Value>,
        partial: &[u8],
        base: bool,
    ) -> Result<(), Unreadable> {
        let epoch = EntryId(number(state, "tool_epoch")?);
        let lines = object(field(state, "lines")?, "lines")?;
        let covers = number(lines, "covers")?;
        let collecting = text(lines, "partial")? == "collecting";
        let from = match lines.get("from") {
            None => 0,
            Some(from) => from.as_u64().ok_or(Unreadable::Field { name: "lines" })?,
        };
        if !collecting && !partial.is_empty() {
            return Err(Unreadable::StrayBytes { len: partial.len() });
        }
        if from == 0 {
            self.partial.clear();
        } else {
            // The bytes continue the line the record before held, at the
            // same place in the same agent process (decision 3).
            let added = partial.len() as u64;
            let start = covers.saturating_sub(from.saturating_add(added));
            let continues = !base
                && collecting
                && self.line.is_some_and(|held| {
                    held.len == from && held.start == start && held.epoch == epoch
                });
            if !continues {
                return Err(Unreadable::PartialGap {
                    from,
                    held: self.line.map_or(0, |held| held.len),
                });
            }
        }
        self.partial.extend_from_slice(partial);
        let len = self.partial.len() as u64;
        // Where the encoder put it too (`line_mark`).
        let start = covers.saturating_sub(len);
        self.line = collecting.then_some(HeldLine { epoch, start, len });
        // Written when they changed; `[]` when emptied (decision 4).
        if let Some(methods) = state.remove("methods") {
            self.methods = Some(methods);
        }
        if let Some(dismissed) = state.remove("dismissed") {
            self.dismissed = Some(dismissed);
        }
        if let Some(anchors) = state.remove("anchors") {
            let anchors = object(&anchors, "anchors")?;
            patch_ids(&mut self.messages, anchors.get("messages"))?;
            patch_ids(&mut self.cursors, anchors.get("cursors"))?;
        }
        // Each terminal set or, `null`, closed, in order.
        if let Some(patch) = state.remove("outputs") {
            let Value::Object(patch) = patch else {
                return Err(Unreadable::Field { name: "outputs" });
            };
            for (terminal, open) in patch {
                if open.is_null() {
                    if self.outputs.remove(&terminal).is_none() {
                        return Err(Unreadable::Field { name: "outputs" });
                    }
                } else {
                    self.outputs.insert(terminal, open);
                }
            }
        }
        Ok(())
    }
}

/// The session the last record's `state` holds, with the log folded
/// already and what the chain `folded` leaves, and the requests taken out of
/// it because an earlier core cut their entries unanswered
/// ([`cut_unanswered`]).
pub(super) fn restore(
    state: &Map<String, Value>,
    transcript: Transcript,
    child_logs: BTreeMap<ThreadId, Transcript>,
    folded: Folded,
    now: Instant,
) -> Result<Restored, Unreadable> {
    let acp = number(state, "acp")?;
    let dialect = Dialect::from_version(acp)
        .map_err(|Unsupported { version }| Unreadable::Acp { version })?;
    let cwd = text(state, "cwd")?.to_owned();
    let version = text(state, "version")?.to_owned();
    let phase = restore_phase(object(field(state, "phase")?, "phase")?)?;
    let mut rpc = restore_rpc(object(field(state, "rpc")?, "rpc")?)?;
    rpc.speak(dialect);
    let run = field(state, "run")?;
    let run = if run.is_null() {
        None
    } else {
        Some(restore_run(object(run, "run")?)?)
    };
    // The tool calls are the log's from the epoch on (decision 2).
    let tool_epoch = EntryId(number(state, "tool_epoch")?);
    let tools = tool_index(&transcript, tool_epoch);
    let mut outputs = BTreeMap::new();
    for (terminal, open) in &folded.outputs {
        outputs.insert(terminal.clone(), restore_open_output(open)?);
    }
    let bad_lines = number(state, "bad_lines")?;
    // Where the session stands in its agent process (OpenSpec change
    // `agents-shared-process`, decision 14).
    let slot = restore_slot(state)?;
    let stream = number(state, "stream")?;
    let lines = restore_lines(object(field(state, "lines")?, "lines")?, &folded.partial)?;
    let methods: Vec<LoginMethod> = match folded.methods {
        None => Vec::new(),
        Some(methods) => serde_json::from_value(methods)
            .map_err(|_| Unreadable::Field { name: "methods" })?,
    };
    let dismissed: BTreeMap<String, Plan> = match folded.dismissed {
        None => BTreeMap::new(),
        Some(plans) => serde_json::from_value::<Vec<Plan>>(plans)
            .map_err(|_| Unreadable::Field { name: "dismissed" })?
            .into_iter()
            .map(|plan| (plan.id.clone(), plan))
            .collect(),
    };
    let flag = |name: &'static str| match state.get(name) {
        None => Ok(false),
        Some(value) => value.as_bool().ok_or(Unreadable::Field { name }),
    };
    // A development build before `agents-reducer-phase-flags` kept a
    // choice out as a top-level flag; refused rather than misread, since
    // reading it as named would fail a refused choice (decision 3).
    if state.contains_key("chose") {
        return Err(Unreadable::Field { name: "chose" });
    }
    let (lists, closes) = (flag("lists")?, flag("closes")?);
    let forks = flag("forks")?;
    let instructions = match state.get("instructions") {
        None => Instructions::NotTaken,
        Some(kept) => match kept.as_str() {
            Some(CARRIED) => Instructions::Carried,
            Some(LEFT_OUT) => Instructions::LeftOut,
            Some(_) | None => return Err(Unreadable::Field { name: "instructions" }),
        },
    };
    let air = match state.get("air") {
        None => AgentAir::default(),
        Some(air) => {
            let flag = |name| air.get(name).and_then(Value::as_bool);
            let goal = match air.get("goal") {
                None => None,
                Some(actions) => {
                    let actions: Vec<GoalAction> = serde_json::from_value(actions.clone())
                        .map_err(|_| Unreadable::Field { name: "air" })?;
                    Some(GoalControl {
                        pause: actions.contains(&GoalAction::Pause),
                        resume: actions.contains(&GoalAction::Resume),
                        clear: actions.contains(&GoalAction::Clear),
                    })
                }
            };
            match (flag("index"), flag("archive"), flag("rename"), flag("rewind")) {
                (Some(index), Some(archive), Some(rename), Some(rewind)) => AgentAir {
                    index,
                    archive,
                    rename,
                    rewind,
                    goal,
                },
                _ => return Err(Unreadable::Field { name: "air" }),
            }
        }
    };
    let anchors = Anchors {
        messages: folded.messages,
        cursors: folded.cursors,
    };
    // Each id names an entry the log holds, a cursor a user entry's, and
    // neither map is past its bound (`agents-air-session-management`,
    // decision 13).
    let bound = anchor_bound(&transcript);
    let held = |entry: &EntryId| transcript.entry(*entry).is_some();
    let user = |entry: &EntryId| matches!(transcript.entry(*entry), Some(Entry::User { .. }));
    if anchors.messages.len() > bound
        || anchors.cursors.len() > bound
        || anchor_weight(&anchors) > ANCHORS_LIMIT
        || !anchors.messages.values().all(held)
        || !anchors.cursors.values().all(user)
    {
        return Err(Unreadable::Field { name: "anchors" });
    }
    // A rewind out names a user entry the log holds, or one a clear or a
    // trim took since, whose late answer cuts nothing (`Step::cut`).
    let first = transcript.entries().next().map_or(transcript.next_id(), |(id, _)| id);
    for purpose in rpc.outgoing().values() {
        if let Purpose::Rewind { entry, .. } = purpose
            && *entry >= first
            && !user(entry)
        {
            return Err(Unreadable::Entry { name: "rewind", entry: *entry });
        }
    }
    // A message is being given to the running turn exactly while the answer
    // about it is awaited, once (`agents-prompt-ghost-text-send-now`,
    // decision 6): otherwise nothing would ever settle the slot, or an
    // answer would settle another prompt.
    let steers = rpc.outgoing().values().filter(|purpose| matches!(purpose, Purpose::Steer { .. })).count();
    if steers != usize::from(matches!(transcript.slot(), QueueSlot::Sending { how: SendingHow::Steering, .. })) {
        return Err(Unreadable::Field { name: "steer" });
    }
    // So for Remote Control (`agents-remote-control`, decision 4): it is
    // changing exactly while one change is out.
    let changes = rpc.outgoing().values().filter(|purpose| matches!(purpose, Purpose::RemoteControl(_))).count();
    if changes != usize::from(matches!(transcript.remote_control(), Some(RemoteControl::Changing { .. }))) {
        return Err(Unreadable::Field { name: "remote_control" });
    }
    let pending_clear = flag("pending_clear")?;
    let (files_source, files_home) = restore_files(state)?;
    let usage = restore_usage(state)?;
    let tools_server = restore_tools(state)?;
    let suggestions = if flag("suggestions_off")? { Suggestions::Off } else { Suggestions::On };
    let mut keys = BTreeMap::new();
    if let Some(stored) = state.get("option_keys") {
        for (id, key) in object(stored, "option_keys")? {
            let key = OptionKey::from_value(key).ok_or(Unreadable::Field {
                name: "option_keys",
            })?;
            keys.insert(id.clone(), key);
        }
    }
    let modes: BTreeMap<String, String> = match state.get("modes") {
        None => BTreeMap::new(),
        Some(modes) => serde_json::from_value(modes.clone())
            .map_err(|_| Unreadable::Field { name: "modes" })?,
    };
    let store = match state.get("store") {
        None => Store::default(),
        Some(store) => restore_store(store).ok_or(Unreadable::Field { name: "store" })?,
    };
    let sent_store = match state.get("sent_store") {
        None => None,
        Some(store) => Some(restore_sent_store(store).ok_or(Unreadable::Field { name: "sent_store" })?),
    };
    let (prompts, directories) = match state.get("prompts") {
        None => (PromptSupport::default(), false),
        Some(prompts) => {
            let flag = |name| prompts.get(name).and_then(Value::as_bool);
            match (flag("embedded"), flag("images"), flag("directories")) {
                (Some(embedded), Some(images), Some(directories)) => {
                    (PromptSupport { embedded, images }, directories)
                }
                _ => return Err(Unreadable::Field { name: "prompts" }),
            }
        }
    };
    let terminals = restore_terminals(folded.terminal_env.as_ref(), state.get("terminals"))?;
    // Each kept text the log and the slot name is one the store gave out.
    let named = transcript
        .entries()
        .flat_map(|(_, entry)| entry.attachments().iter())
        .chain(transcript.slot().attachments())
        .filter_map(Attachment::kept);
    if named.into_iter().any(|id| id.0 == 0 || id.0 >= store.next) {
        return Err(Unreadable::Field { name: "store" });
    }
    // Each attachment's place is in the text of its entry or slot (OpenSpec
    // change `agents-prompt-paste-attachment`, decision 6).
    let in_text = |text: &str, attachments: &[Attachment]| {
        attachments.iter().filter_map(Attachment::at).all(|at| is_place(text, at))
    };
    let entries_in = transcript.entries().all(|(_, entry)| match entry {
        Entry::User { text, attachments, .. } => in_text(text, attachments),
        Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Sent { .. }
        | Entry::Subagent { .. }
        | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => true,
    });
    let slot_in = match transcript.slot() {
        QueueSlot::Empty => true,
        QueueSlot::Waiting { text, attachments }
        | QueueSlot::Held { text, attachments, .. }
        | QueueSlot::Sending { text, attachments, .. } => in_text(text, attachments),
    };
    if !entries_in || !slot_in {
        return Err(Unreadable::Field { name: "attachments" });
    }
    let starting: Vec<StartingOption> = match state.get("starting") {
        None => Vec::new(),
        Some(starting) => serde_json::from_value(starting.clone())
            .map_err(|_| Unreadable::Field { name: "starting" })?,
    };
    let kept = restore_kept(state.get("kept"), "kept")?;
    let restoring = restore_kept(state.get("restoring"), "restoring")?;
    // Brought values are kept ones: none brings nothing.
    let brought = match state.get("brought") {
        None => None,
        Some(brought) => match brought.as_str() {
            Some(id) if !kept.is_empty() => Some(id.to_owned()),
            Some(_) | None => return Err(Unreadable::Field { name: "brought" }),
        },
    };
    let plan_files = restore_plan_files(state.get("plan_files"))?;
    let goal_updated = match state.get("goal_updated") {
        None => None,
        Some(updated) => Some(updated.as_u64().ok_or(Unreadable::Field { name: "goal_updated" })?),
    };
    // Values wait to be set back only while a continue sets them back, or
    // a clear carries them (`agents-clear-rename`).
    if !restoring.is_empty()
        && !matches!(
            phase,
            Phase::Applying {
                applied: Applied::Restoring | Applied::Clearing { .. },
                ..
            }
        )
    {
        return Err(Unreadable::Field { name: "restoring" });
    }
    // An applying phase awaits its set (`agents-option-defaults` decision
    // 12), or it would never be ready.
    if matches!(phase, Phase::Applying { .. })
        && !rpc.outgoing().values().any(|purpose| *purpose == Purpose::Starting)
    {
        return Err(Unreadable::Field { name: "phase" });
    }
    // Each key is a held option's.
    if keys.len() != transcript.options().len()
        || transcript
            .options()
            .iter()
            .any(|option| !keys.contains_key(&option.id))
    {
        return Err(Unreadable::Field {
            name: "option_keys",
        });
    }

    // Each entry the state names is the log's, of the kind it is named as.
    if let Some(run) = run {
        let kind_matches = match (run.kind, transcript.entry(run.entry)) {
            (RunKind::User, Some(Entry::User { .. }))
            | (RunKind::Agent, Some(Entry::Agent { .. }))
            | (RunKind::Thought, Some(Entry::Thought { .. }))
            | (RunKind::Relayed, Some(Entry::Relayed { .. })) => true,
            (RunKind::User | RunKind::Agent | RunKind::Thought | RunKind::Relayed, Some(_) | None) => false,
        };
        if !kind_matches {
            return Err(Unreadable::Entry {
                name: "run",
                entry: run.entry,
            });
        }
    }
    // Each tool call names a tool entry of the log by construction.
    debug_assert!(
        tools
            .values()
            .all(|entry| matches!(transcript.entry(*entry), Some(Entry::Tool { .. })))
    );
    for open in outputs.values() {
        let holds = match transcript.entry(open.entry) {
            Some(Entry::Tool { content, .. }) => {
                matches!(content.get(open.item as usize), Some(ToolItem::Output(_)))
            }
            Some(_) | None => false,
        };
        if !holds {
            return Err(Unreadable::Entry {
                name: "outputs",
                entry: open.entry,
            });
        }
    }
    let unanswered: Vec<EntryId> =
        rpc.waiting().keys().copied().filter(|entry| cut_unanswered(&transcript, air.rewind, *entry)).collect();
    let cut: Vec<Cancelled> = unanswered.into_iter().filter_map(|entry| rpc.cancel_one(entry)).collect();
    for (entry, waiting) in rpc.waiting() {
        if transcript.entry(*entry).and_then(waiting_shown) != Some(waiting.ask) {
            return Err(Unreadable::Entry {
                name: ask_name(waiting.ask),
                entry: *entry,
            });
        }
    }
    // The converse (`agents-process-lifecycle` decision 3): a pending
    // request the log shows is one `Rpc` awaits, or no answer to it could
    // ever be sent.
    for (entry, kept) in transcript.entries() {
        if let Some(ask) = waiting_shown(kept)
            && rpc.waiting().get(&entry).map(|waiting| waiting.ask) != Some(ask)
        {
            return Err(Unreadable::Entry {
                name: ask_name(ask),
                entry,
            });
        }
    }
    // The same both ways for each subagent's kept log and its waiting
    // permission requests (`agents-air-background-work`, decision 3).
    let (children, task_ends) = restore_children(state, &transcript, child_logs)?;
    for log in std::iter::once(&transcript).chain(children.all().map(|held| &held.log.transcript)) {
        if let Some(entry) = stray_subagent(log, children.next) {
            return Err(Unreadable::Entry { name: "subagents", entry });
        }
    }
    for held in rpc.children_waiting() {
        let shown = children.log(held.thread).and_then(|log| log.transcript.entry(held.entry)).and_then(waiting_shown);
        if shown != Some(Ask::Permission) {
            return Err(Unreadable::Entry {
                name: "child_permissions",
                entry: held.entry,
            });
        }
    }
    for announced in children.all() {
        for (entry, kept) in announced.log.transcript.entries() {
            if waiting_shown(kept).is_some() && !rpc.child_waits(announced.thread, entry) {
                return Err(Unreadable::Entry {
                    name: "child_permissions",
                    entry,
                });
            }
        }
    }
    // Each call held as Brindle's own is a tool entry of its log
    // (`agents-mcp-server`, decision 8).
    let own_calls = restore_own_calls(state, |thread, call| match thread {
        Thread::Main => tools.contains_key(call),
        Thread::Child(child) => children.log(child).is_some_and(|log| log.book.tools.contains_key(call)),
    })?;
    // The conversation's is the process's last (`agents-billing-plan`,
    // decision 9).
    let login =transcript.conversation().and_then(|conversation| conversation.details.login.clone());
    let session = AgentSession {
        transcript,
        rpc,
        process: Process {
            lines,
            run,
            bad: (bad_lines > 0).then_some(BadRun {
                lines: bad_lines,
                last: now,
            }),
            book: ToolBook {
                tools,
                outputs,
                ..ToolBook::starting_at(tool_epoch)
            },
            standard_seen: StandardSeen::default(),
            own_stop: OwnStop::default(),
        },
        phase,
        cwd,
        // Not checkpointed (OpenSpec change `directory-normalization`,
        // decision 5): `adopt` gives the adopting core's host's.
        style: PathStyle::Posix,
        version,
        methods,
        lists,
        suggestions,
        keys,
        modes,
        store,
        sent_store,
        prompts,
        directories,
        closes,
        air,
        forks,
        anchors,
        pending_clear,
        texts: BTreeMap::new(),
        images: BTreeMap::new(),
        starting,
        kept,
        restoring,
        brought,
        terminals,
        dismissed,
        files_source,
        files_home,
        files_omitted: BTreeMap::new(),
        unplaced: BTreeSet::new(),
        unread_background: BTreeSet::new(),
        children,
        task_ends,
        plan_files,
        goal_updated,
        usage,
        slot,
        stream,
        room: EMPTY_ROOM,
        others: false,
        // Memory only (`agents-quota-status`, decision 8): the
        // conversation keeps its own, and the process's next read sets it.
        quota: None,
        quota_offered: false,
        login,
        tools: tools_server,
        own_calls,
        // The core keeps them in the session's meta
        // (`agents-permission-rules`, decision 8).
        rules: SessionRules::default(),
        // The core reads them again (`agents-rules-joined-commands`,
        // decision 7).
        worktrees: Vec::new(),
        kept_requests: KeptRequests::default(),
        heard_calls: restore_heard_calls(state, dialect),
        tool_supply: None,
        instructions,
    };
    // A copy the log names keeps its number, whatever `next` says: used
    // again, it would show another file under an old name.
    let mut session = session;
    let named = session.sent_named().last().copied();
    if let (Some(store), Some(SentId(last))) = (&mut session.sent_store, named) {
        store.next = store.next.max(last.saturating_add(1));
    }
    Ok(Restored { session, cut })
}

/// The state's `slot` (OpenSpec change `agents-shared-process`, decision
/// 5): `null` before the session joined a process, else a member's slot,
/// from 1 and under `MAX_SLOTS`. A state without it is unreadable, as one
/// written before the change has no reader.
fn restore_slot(state: &Map<String, Value>) -> Result<Option<Slot>, Unreadable> {
    match field(state, "slot")? {
        Value::Null => Ok(None),
        value @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) | Value::Object(_)) => value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
            .and_then(Slot::new)
            .map(Some)
            .ok_or(Unreadable::Field { name: "slot" }),
    }
}

/// The state's `plan_files`, a list of `[call, path]` pairs oldest first;
/// none when it is left out. Each is kept again as the reducer keeps one,
/// so a list past [`MAX_PLAN_FILES`], a call id past
/// [`MAX_PLAN_ID`](crate::acp::limits::MAX_PLAN_ID) or a
/// path it wouldn't keep is unreadable.
fn restore_plan_files(value: Option<&Value>) -> Result<VecDeque<(String, String)>, Unreadable> {
    let bad = Unreadable::Field { name: "plan_files" };
    let Some(value) = value else {
        return Ok(VecDeque::new());
    };
    let pairs: Vec<(String, String)> = serde_json::from_value(value.clone()).map_err(|_| bad.clone())?;
    if pairs.len() > MAX_PLAN_FILES {
        return Err(bad);
    }
    let mut files = VecDeque::new();
    for (call, path) in &pairs {
        keep_plan_file(&mut files, call, path);
    }
    if files.len() != pairs.len() || files.iter().zip(&pairs).any(|(kept, sent)| kept != sent) {
        return Err(bad);
    }
    Ok(files)
}

/// The usage facts as the state's `usage` object: `run`, `agent`, `title`,
/// `continued` and `billing` (OpenSpec change `agents-billing-plan`,
/// decision 2), each left out when unset.
fn usage_value(usage: &UsageFacts) -> Map<String, Value> {
    let mut value = Map::new();
    if let Some(RunId(run)) = usage.run {
        value.insert("run".into(), Value::from(run));
    }
    if !usage.agent.is_empty() {
        value.insert("agent".into(), Value::from(usage.agent.as_str()));
    }
    if let Some(title) = &usage.title {
        value.insert("title".into(), Value::from(title.as_str()));
    }
    match usage.origin {
        Origin::New => {}
        Origin::Continued => {
            value.insert("continued".into(), Value::Bool(true));
        }
    }
    match usage.billing {
        BillingSetting::Auto => {}
        BillingSetting::Subscription => {
            value.insert("billing".into(), Value::from("subscription"));
        }
        BillingSetting::Api => {
            value.insert("billing".into(), Value::from("api"));
        }
    }
    value
}

/// The state's `usage` (OpenSpec change `agents-usage-ledger`, decision
/// 4): absent, no run, an unnamed agent and a new conversation (a state
/// written before this change); a field of the wrong type, or a name past
/// the ledger's [`MAX_TEXT`], is refused.
fn restore_usage(state: &Map<String, Value>) -> Result<UsageFacts, Unreadable> {
    let Some(stored) = state.get("usage") else {
        return Ok(UsageFacts::default());
    };
    let refused = Unreadable::Field { name: "usage" };
    let stored = object(stored, "usage")?;
    let run = match stored.get("run") {
        None => None,
        Some(run) => Some(RunId(run.as_u64().ok_or(refused.clone())?)),
    };
    let text = |key: &str| match stored.get(key) {
        None => Ok(None),
        Some(Value::String(text)) if text.len() <= MAX_TEXT => Ok(Some(text.clone())),
        Some(_) => Err(refused.clone()),
    };
    let agent = text("agent")?.unwrap_or_default();
    let title = text("title")?;
    let origin = match stored.get("continued") {
        None | Some(Value::Bool(false)) => Origin::New,
        Some(Value::Bool(true)) => Origin::Continued,
        Some(_) => return Err(refused),
    };
    let billing = match stored.get("billing").map(Value::as_str) {
        None => BillingSetting::Auto,
        Some(Some("subscription")) => BillingSetting::Subscription,
        Some(Some("api")) => BillingSetting::Api,
        Some(_) => return Err(refused),
    };
    Ok(UsageFacts { run, agent, title, origin, billing })
}

/// The calls held as Brindle's own (OpenSpec change `agents-mcp-server`,
/// decision 8) as the state's `own_calls`, oldest first: each its call, its
/// server, its `stage` (`live`, `asked`, or `replayed`), its `thread` when it
/// is a subagent's, and what a replayed one `sent` once that was said.
fn own_calls_value(calls: &OwnCalls) -> Result<Value, serde_json::Error> {
    let value = |held: &OwnCall| {
        let OwnCall { thread, call, server, stage } = held;
        let (stage, sent) = match stage {
            OwnStage::Live { asked: false } => ("live", None),
            OwnStage::Live { asked: true } => ("asked", None),
            OwnStage::Replayed { sent } => ("replayed", sent.as_ref()),
        };
        let mut value = Map::new();
        value.insert("call".into(), Value::from(call.as_str()));
        value.insert("server".into(), Value::from(server.as_str()));
        value.insert("stage".into(), Value::from(stage));
        if let Thread::Child(child) = thread {
            value.insert("thread".into(), Value::from(child.0));
        }
        if let Some(Resent { caption, files }) = sent {
            value.insert("files".into(), serde_json::to_value(files)?);
            if let Some(caption) = caption {
                value.insert("caption".into(), Value::from(caption.as_str()));
            }
        }
        Ok(Value::Object(value))
    };
    calls.0.iter().map(value).collect::<Result<_, _>>().map(Value::Array)
}

/// The state's `own_calls`: absent, none (a state written before this
/// change). One past a bound, held twice, or that no log has (`has`) is
/// refused.
fn restore_own_calls(state: &Map<String, Value>, has: impl Fn(Thread, &str) -> bool) -> Result<OwnCalls, Unreadable> {
    let refused = Unreadable::Field { name: "own_calls" };
    let Some(stored) = state.get("own_calls") else {
        return Ok(OwnCalls::default());
    };
    let stored = stored.as_array().filter(|stored| stored.len() <= MAX_OWN_CALLS).ok_or(refused.clone())?;
    let mut calls: VecDeque<OwnCall> = VecDeque::new();
    for held in stored {
        let held = object(held, "own_calls")?;
        let text = |key: &str, most: usize| {
            held.get(key).and_then(Value::as_str).filter(|text| text.len() <= most).ok_or(refused.clone())
        };
        let thread = match held.get("thread") {
            None => Thread::Main,
            Some(child) => {
                let child = child.as_u64().and_then(|child| u32::try_from(child).ok()).ok_or(refused.clone())?;
                Thread::Child(ThreadId(child))
            }
        };
        let sent = match held.get("files") {
            None => None,
            Some(files) => {
                let files: Vec<SentPath> = serde_json::from_value(files.clone()).map_err(|_| refused.clone())?;
                let bounded = (1..=MAX_SENT_FILES).contains(&files.len())
                    && files.iter().all(|file| file.path.len() <= MAX_PATH && file.name.len() <= MAX_SENT_NAME);
                let caption = held.get("caption").map(|_| text("caption", MAX_SENT_CAPTION)).transpose()?;
                if !bounded {
                    return Err(refused);
                }
                Some(Resent { caption: caption.map(str::to_owned), files })
            }
        };
        let stage = match (text("stage", 16)?, sent) {
            ("live", None) => OwnStage::Live { asked: false },
            ("asked", None) => OwnStage::Live { asked: true },
            ("replayed", sent) => OwnStage::Replayed { sent },
            _ => return Err(refused),
        };
        let call = text("call", MAX_OWN_CALL_ID)?;
        if !has(thread, call) || calls.iter().any(|other| other.thread == thread && other.call == call) {
            return Err(refused);
        }
        calls.push_back(OwnCall { thread, call: call.to_owned(), server: text("server", MAX_SERVER_NAME)?.to_owned(), stage });
    }
    Ok(OwnCalls(calls))
}

/// What was heard of the calls that run (OpenSpec change
/// `agents-permission-rules`, decision 5) as the state's `heard_calls`,
/// oldest first: each its call, its `thread` when it is a subagent's, its
/// `mcp` server and tool, its agent's own `tool` by name, and `loose`, `doubt`,
/// `asked`, and `named`, each left out when it isn't so.
fn heard_calls_value(calls: &HeardCalls) -> Value {
    let value = |held: &HeardCall| {
        let HeardCall { thread, call, mcp, tool, loose, doubt, asked, named } = held;
        let mut value = json!({"call": call});
        if let Thread::Child(child) = thread {
            value["thread"] = json!(child.0);
        }
        if let Some((server, tool)) = mcp {
            value["mcp"] = json!([server, tool]);
        }
        if let Some(tool) = tool {
            value["tool"] = json!(tool.name);
        }
        for (name, set) in [("loose", loose), ("doubt", doubt), ("asked", asked), ("named", named)] {
            if *set {
                value[name] = json!(true);
            }
        }
        value
    };
    calls.calls.iter().map(value).collect()
}

/// The state's `heard_calls`, and `heard_lost`, of which calls something was
/// lost. Calls or a mark that don't read leave none, and that it may be of any:
/// every call is in doubt then, so no permission rule allows a request for one,
/// and nothing else goes by them.
fn restore_heard_calls(state: &Map<String, Value>, dialect: Dialect) -> HeardCalls {
    let read = |held: &Value| {
        let flag = |name: &str| match held.get(name) {
            None => Some(false),
            Some(set) => set.as_bool(),
        };
        let thread = match held.get("thread") {
            None => Thread::Main,
            Some(child) => Thread::Child(ThreadId(u32::try_from(child.as_u64()?).ok()?)),
        };
        let mcp = match held.get("mcp") {
            None => None,
            Some(names) => {
                let (server, tool): (String, String) = serde_json::from_value(names.clone()).ok()?;
                (server.len() + tool.len() <= MAX_HEARD_MCP).then_some(())?;
                Some((server, tool))
            }
        };
        let call = held.get("call")?.as_str().filter(|call| call.len() <= MAX_HEARD_ID)?.to_owned();
        let tool = match held.get("tool") {
            None => None,
            Some(name) => Some(dialect.own_tool(name.as_str()?)?),
        };
        Some(HeardCall { thread, call, mcp, tool, loose: flag("loose")?, doubt: flag("doubt")?, asked: flag("asked")?, named: flag("named")? })
    };
    let calls = match state.get("heard_calls") {
        None => Some(VecDeque::new()),
        Some(stored) => {
            let stored = stored.as_array().filter(|stored| stored.len() <= MAX_HEARD_CALLS);
            stored.and_then(|stored| stored.iter().map(read).collect::<Option<_>>())
        }
    };
    let lost = match state.get("heard_lost") {
        None => Lost::None,
        Some(lost) if lost == "unheard" => Lost::Unheard,
        Some(_) => Lost::Any,
    };
    match calls {
        Some(calls) => HeardCalls { calls, lost },
        None => HeardCalls { calls: VecDeque::new(), lost: Lost::Any },
    }
}

/// The session's starts as the state's `tools` object: `now`, `next`, and
/// `missing` (`unsaid` or `said`), each left out when there is none.
fn tools_value(starts: &Starts) -> Value {
    let Starts { now, next, missing } = starts;
    let mut value = Map::new();
    for (key, start) in [("now", now), ("next", next)] {
        if let Some(start) = start {
            value.insert(key.into(), start_value(start));
        }
    }
    match missing {
        Missing::No => {}
        Missing::Unsaid => {
            value.insert("missing".into(), Value::from("unsaid"));
        }
        Missing::Said => {
            value.insert("missing".into(), Value::from("said"));
        }
    }
    Value::Object(value)
}

fn start_value(start: &ToolStart) -> Value {
    let ToolStart { token, server, seen, judged, calls } = start;
    let calls: Vec<Value> =
        calls.0.iter().map(|Told { call, files }| json!({"call": call, "files": files})).collect();
    json!({"token": token.reveal(), "server": server, "seen": seen, "judged": judged, "calls": calls})
}

/// The state's `tools` (OpenSpec change `agents-mcp-server`, decision 5):
/// absent, off (a state written before this change). Anything past what a
/// session keeps is refused, and no refusal holds a token.
fn restore_tools(state: &Map<String, Value>) -> Result<Tools, Unreadable> {
    let Some(stored) = state.get("tools") else {
        return Ok(Tools::Off);
    };
    let stored = object(stored, "tools")?;
    let start = |key: &str| stored.get(key).map(restore_tool_start).transpose();
    let missing = match stored.get("missing").map(Value::as_str) {
        None => Missing::No,
        Some(Some("unsaid")) => Missing::Unsaid,
        Some(Some("said")) => Missing::Said,
        Some(_) => return Err(Unreadable::Field { name: "tools" }),
    };
    Ok(Tools::On(Starts { now: start("now")?, next: start("next")?, missing }))
}

fn restore_tool_start(stored: &Value) -> Result<ToolStart, Unreadable> {
    let refused = Unreadable::Field { name: "tools" };
    let stored = object(stored, "tools")?;
    let flag = |key: &str| stored.get(key).and_then(Value::as_bool).ok_or(refused.clone());
    let text = |key: &str| stored.get(key).and_then(Value::as_str).ok_or(refused.clone());
    let server = text("server")?;
    let kept = stored.get("calls").and_then(Value::as_array).ok_or(refused.clone())?;
    if server.len() > MAX_SERVER_NAME || kept.len() > MAX_LAST_CALLS {
        return Err(refused);
    }
    let calls = kept
        .iter()
        .map(|told| {
            let told = object(told, "tools")?;
            let call = told.get("call").and_then(Value::as_u64).ok_or(refused.clone())?;
            let files = told.get("files").cloned().ok_or(refused.clone())?;
            let files: Vec<FileAnswer> = serde_json::from_value(files).map_err(|_| refused.clone())?;
            if files.is_empty() || files.len() > MAX_SEND_FILES {
                return Err(refused.clone());
            }
            Ok(Told { call, files })
        })
        .collect::<Result<_, _>>()?;
    Ok(ToolStart {
        token: ToolToken::parse(text("token")?).ok_or(refused.clone())?,
        server: server.to_owned(),
        seen: flag("seen")?,
        judged: flag("judged")?,
        calls: LastCalls(calls),
    })
}

/// The state's `files_source` and `files_home` (OpenSpec change
/// `agents-usage-codex`, decision 7): `files_source` absent, none;
/// `files_home` absent, unresolved (a state written before this change),
/// and present, resolved, a source missing from it having none. A source
/// this build doesn't know (a newer core's) is read as none, and its home
/// skipped, so a downgrade adopts the session reading nothing of it; a
/// value of the wrong type, or a home past `MAX_PATH`, is refused.
#[allow(clippy::type_complexity)]
fn restore_files(
    state: &Map<String, Value>,
) -> Result<(Option<Source>, Option<BTreeMap<Source, String>>), Unreadable> {
    let files_source = match state.get("files_source") {
        None => None,
        Some(Value::String(key)) => Source::from_key(key),
        Some(_) => return Err(Unreadable::Field { name: "files_source" }),
    };
    let Some(homes) = state.get("files_home") else {
        return Ok((files_source, None));
    };
    let mut files_home = BTreeMap::new();
    for (key, home) in object(homes, "files_home")? {
        let home = home
            .as_str()
            .filter(|home| home.len() <= MAX_PATH)
            .ok_or(Unreadable::Field { name: "files_home" })?;
        if let Some(source) = Source::from_key(key) {
            files_home.insert(source, home.to_owned());
        }
    }
    Ok((files_source, Some(files_home)))
}

/// Kept option values as the state's array (`agents-option-restore`).
fn kept_value(kept: &[KeptValue]) -> Value {
    Value::Array(kept.iter().map(kept_to_value).collect())
}

/// The kept option values in the state's field `name`: none when it is
/// left out, at most `MAX_OPTIONS`.
fn restore_kept(stored: Option<&Value>, name: &'static str) -> Result<Vec<KeptValue>, Unreadable> {
    let Some(stored) = stored else {
        return Ok(Vec::new());
    };
    let Value::Array(items) = stored else {
        return Err(Unreadable::Field { name });
    };
    if items.len() > MAX_OPTIONS {
        return Err(Unreadable::Field { name });
    }
    items
        .iter()
        .map(|item| kept_from_value(item).ok_or(Unreadable::Field { name }))
        .collect()
}

/// The session's store as the state's `store` object.
fn store_value(store: &Store) -> Value {
    json!({
        "root": store.root,
        "name": store.name,
        "next": store.next,
        "keep_days": store.keep_days,
        "home": store.home,
        "windows": store.windows,
    })
}

/// A `store` object read back; `None` when a field is missing or of the
/// wrong type.
fn restore_store(value: &Value) -> Option<Store> {
    let text = |name| value.get(name).and_then(Value::as_str).map(str::to_owned);
    let home = match value.get("home") {
        None | Some(Value::Null) => None,
        Some(home) => Some(home.as_str()?.to_owned()),
    };
    Some(Store {
        root: text("root")?,
        name: text("name")?,
        next: value.get("next")?.as_u64()?,
        keep_days: u32::try_from(value.get("keep_days")?.as_u64()?).ok()?,
        home,
        windows: value.get("windows")?.as_bool()?,
    })
}

/// A `sent_store` object read back; `None` when a field is missing, of the
/// wrong type, or no store's name.
fn restore_sent_store(value: &Value) -> Option<SentStore> {
    let name = StoreName::new(value.get("name")?.as_str()?)?;
    Some(SentStore { name, next: value.get("next")?.as_u64()? })
}

/// An open output: its entry and item, and its plain-text filter.
fn open_output_value(open: &OpenOutput) -> Value {
    let filter = &open.filter;
    let (mode, skipped) = match filter.mode {
        Mode::Text => ("text", 0),
        Mode::Escape => ("escape", 0),
        Mode::EscapeIntermediate => ("escape_intermediate", 0),
        Mode::Csi => ("csi", 0),
        Mode::String { skipped } => ("string", skipped),
        Mode::StringEscape { skipped } => ("string_escape", skipped),
    };
    json!({
        "entry": open.entry.0,
        "item": open.item,
        "mode": mode,
        "skipped": skipped,
        "line": filter.line,
        "cr": filter.cr,
        "partial": filter.partial,
    })
}

fn restore_open_output(value: &Value) -> Result<OpenOutput, Unreadable> {
    let name = "outputs";
    let bad = Unreadable::Field { name };
    let open = object(value, name)?;
    let skipped =
        usize::try_from(number(open, "skipped")?).map_err(|_| Unreadable::Field { name })?;
    let mode = match text(open, "mode")? {
        "text" => Mode::Text,
        "escape" => Mode::Escape,
        "escape_intermediate" => Mode::EscapeIntermediate,
        "csi" => Mode::Csi,
        "string" => Mode::String { skipped },
        "string_escape" => Mode::StringEscape { skipped },
        _ => return Err(bad),
    };
    let partial: Vec<u8> = serde_json::from_value(field(open, "partial")?.clone())
        .map_err(|_| Unreadable::Field { name })?;
    if partial.len() > 3 {
        return Err(bad);
    }
    Ok(OpenOutput {
        entry: EntryId(number(open, "entry")?),
        item: u32::try_from(number(open, "item")?).map_err(|_| Unreadable::Field { name })?,
        filter: plain::State {
            mode,
            line: text(open, "line")?.to_owned(),
            cr: open
                .get("cr")
                .and_then(Value::as_bool)
                .ok_or(Unreadable::Field { name })?,
            partial,
        },
    })
}

fn restore_phase(phase: &Map<String, Value>) -> Result<Phase, Unreadable> {
    let name = "phase";
    Ok(match text(phase, name)? {
        "spawning" => Phase::Spawning {
            start: restore_start(phase)?,
        },
        "restarting" => {
            let start = restore_start(phase)?;
            // A state written before `agents-shared-process` has no
            // `restart`: a clear's start was a clear's, any other a login's.
            let restart = match phase.get("restart") {
                None => match start {
                    Start::Clear(_) => Restart::Clear,
                    Start::New | Start::Continue { .. } | Start::Choose => Restart::Login,
                },
                Some(_) => match text(phase, "restart")? {
                    "login" => Restart::Login,
                    "clear" => Restart::Clear,
                    "alone" => Restart::Alone,
                    _ => return Err(Unreadable::Field { name: "restart" }),
                },
            };
            Phase::Restarting { start, restart }
        }
        "creating" => Phase::Creating {
            greeting: restore_greeting(phase)?,
            clearing: phase.get("clearing").map(restore_clearing).transpose()?,
        },
        "resuming" => {
            let greeting = restore_greeting(phase)?;
            let conversation = text(phase, "conversation")?.to_owned();
            let log = restore_log_kind(text(phase, "log")?)?;
            Phase::Resuming {
                greeting,
                conversation,
                log,
                origin: restore_origin(phase, log)?,
            }
        }
        "loading" => {
            let greeting = restore_greeting(phase)?;
            let conversation = text(phase, "conversation")?.to_owned();
            let replay = match text(phase, "replay")? {
                "muted" => Replay::Muted {
                    updates: number(phase, "updates")?,
                },
                "shown" => Replay::Shown,
                _ => return Err(Unreadable::Field { name: "replay" }),
            };
            // A muted replay is a kept log's.
            let log = match replay {
                Replay::Muted { .. } => Log::Kept,
                Replay::Shown => Log::Fresh,
            };
            Phase::Loading {
                greeting,
                conversation,
                replay,
                end: match phase.get("replay_end") {
                    None => ReplayEnd::Open,
                    Some(Value::Bool(true)) => ReplayEnd::Seen,
                    Some(_) => return Err(Unreadable::Field { name: "replay_end" }),
                },
                origin: restore_origin(phase, log)?,
            }
        }
        "ready" => Phase::Ready {
            session: text(phase, "session")?.to_owned(),
        },
        "applying" => Phase::Applying {
            session: text(phase, "session")?.to_owned(),
            greeting: restore_greeting(phase)?,
            option: text(phase, "option")?.to_owned(),
            value: serde_json::from_value(field(phase, "value")?.clone())
                .map_err(|_| Unreadable::Field { name: "value" })?,
            applied: match (phase.get("restoring"), phase.get("clearing")) {
                (None, None) => Applied::Starting,
                (Some(Value::Bool(true)), None) => Applied::Restoring,
                (None, Some(clearing)) => Applied::Clearing {
                    close: optional_text(object(clearing, "clearing")?, "close")?,
                },
                (Some(_), Some(_)) => return Err(Unreadable::Field { name: "clearing" }),
                (Some(_), None) => return Err(Unreadable::Field { name: "restoring" }),
            },
        },
        "choosing" => Phase::Choosing {
            greeting: restore_greeting(phase)?,
        },
        "login_required" => Phase::LoginRequired(restore_login(phase)?),
        "logging_in" => Phase::LoggingIn {
            login: restore_login(phase)?,
            method: text(phase, "method")?.to_owned(),
        },
        "refused" => Phase::Refused,
        "broken" => Phase::Broken,
        "exited" => Phase::Exited,
        "lost" => Phase::Lost,
        _ => return Err(Unreadable::Field { name }),
    })
}

/// A spawning or initializing phase's start: new without a `start`.
fn restore_start(phase: &Map<String, Value>) -> Result<Start, Unreadable> {
    let name = "start";
    let start = match phase.get(name) {
        None | Some(Value::Null) => return Ok(Start::New),
        Some(Value::String(choose)) if choose == "choose" => return Ok(Start::Choose),
        Some(start) => object(start, name)?,
    };
    if let Some(clearing) = start.get("clear") {
        return Ok(Start::Clear(restore_clearing(clearing)?));
    }
    let conversation = object(field(start, "conversation")?, "conversation")?;
    let conversation = Conversation {
        id: text(conversation, "id")?.to_owned(),
        cwd: text(conversation, "cwd")?.to_owned(),
        continuation: restore_continuation(Some(field(conversation, "continuation")?))?,
        // A start names the session to take up; its title and usage
        // are the log's (`agents-session-title` decision 3), and
        // whether it takes a title is the next greeting's.
        title: None,
        usage: None,
        retitle: false,
        // Whether the agent forks is the next greeting's too
        // (`agents-air-session-management`).
        fork: false,
        details: Box::default(),
    };
    let log = restore_log_kind(text(start, "log")?)?;
    Ok(Start::Continue {
        conversation,
        log,
        origin: restore_origin(start, log)?,
    })
}

/// A continue's origin ([`with_origin`]): no `chosen` is a named one, and
/// `true` a chosen one, which only a choice makes, into a fresh log; any
/// other value, or a chosen continue of a kept log, is refused
/// (`agents-reducer-phase-flags`, decision 3).
fn restore_origin(value: &Map<String, Value>, log: Log) -> Result<ContinueOrigin, Unreadable> {
    let name = "chosen";
    match (value.get(name), log) {
        (None, Log::Kept | Log::Fresh) => Ok(ContinueOrigin::Named),
        (Some(Value::Bool(true)), Log::Fresh) => Ok(ContinueOrigin::Chosen),
        (Some(_), Log::Kept | Log::Fresh) => Err(Unreadable::Field { name }),
    }
}

/// A login phase's [`Login`]: with a `session`, ready again in it after the
/// login; else the start, as a spawning phase's.
fn restore_login(phase: &Map<String, Value>) -> Result<Login, Unreadable> {
    let then = match optional_text(phase, "session")? {
        Some(session) => AfterLogin::Ready { session },
        None => AfterLogin::Start(restore_start(phase)?),
    };
    Ok(Login {
        greeting: restore_greeting(phase)?,
        message: text(phase, "message")?.to_owned(),
        then,
    })
}

/// What `initialize` said; a state without `continuation` predates it, and
/// its agent offers nothing.
fn restore_greeting(phase: &Map<String, Value>) -> Result<Greeting, Unreadable> {
    let flag = |name: &'static str| match phase.get(name) {
        None => Ok(false),
        Some(value) => value.as_bool().ok_or(Unreadable::Field { name }),
    };
    Ok(Greeting {
        name: optional_text(phase, "name")?,
        version: optional_text(phase, "version")?,
        continuation: restore_continuation(phase.get("continuation"))?,
        retitle: flag("retitle")?,
        steering: flag("steering")?,
    })
}

fn restore_continuation(value: Option<&Value>) -> Result<Continuation, Unreadable> {
    let name = "continuation";
    match value.map(Value::as_str) {
        None => Ok(Continuation::Neither),
        Some(Some("resume_and_load")) => Ok(Continuation::ResumeAndLoad),
        Some(Some("resume")) => Ok(Continuation::Resume),
        Some(Some("load")) => Ok(Continuation::Load),
        Some(Some("neither")) => Ok(Continuation::Neither),
        Some(Some(_) | None) => Err(Unreadable::Field { name }),
    }
}

fn restore_log_kind(log: &str) -> Result<Log, Unreadable> {
    match log {
        "kept" => Ok(Log::Kept),
        "fresh" => Ok(Log::Fresh),
        _ => Err(Unreadable::Field { name: "log" }),
    }
}

/// The log the replayed events fold into.
pub(super) fn restore_log(events: &[Value]) -> Result<Transcript, Unreadable> {
    let mut transcript = Transcript::new();
    fold_log(&mut transcript, events)?;
    Ok(transcript)
}

/// Folds a record's subagent entries onto `logs` (`agents-air-background-
/// work`, decision 14): a base's `child_logs`, each kept log whole by
/// thread, then a segment's `child_events`, each onto its thread's log (a
/// log begun since the record before starts empty). Which logs are kept
/// is the last record's `children`; [`restore`] takes those.
pub(super) fn fold_child_logs(
    logs: &mut BTreeMap<ThreadId, Transcript>,
    state: &Map<String, Value>,
) -> Result<(), Unreadable> {
    let thread_of = |value: &Value, name| {
        value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(ThreadId)
            .ok_or(Unreadable::Field { name })
    };
    if let Some(value) = state.get("child_logs") {
        let name = "child_logs";
        for (thread, events) in object(value, name)? {
            let thread = thread.parse::<u32>().map_err(|_| Unreadable::Field { name })?;
            let events = events.as_array().ok_or(Unreadable::Field { name })?;
            logs.insert(ThreadId(thread), restore_log(events)?);
        }
    }
    if state.contains_key("child_events") {
        let name = "child_events";
        for value in array(state, name)? {
            let (thread, event) = pair(value, name)?;
            let thread = thread_of(thread, name)?;
            fold_log(logs.entry(thread).or_default(), std::slice::from_ref(event))?;
        }
    }
    Ok(())
}

/// The state's `children`, with each log's entries from `logs`, and
/// its `task_ends`, places among `transcript`'s tasks, as their ids; none
/// when left out. A state this core wouldn't write doesn't read: more
/// than [`MAX_CHILDREN`] subagents or [`MAX_FULL_LOGS`] full logs, a
/// thread twice or not below the next, an unusable session id, or a task
/// end naming no task or one task twice.
///
/// A state from before `agents-breadcrumb-menus` may hold a subagent whose
/// log was dropped, or only its record in `transcript` (a rewind forgot
/// the rest): each gets an empty short log, its turn as its record says
/// (its decision 9).
fn restore_children(
    state: &Map<String, Value>,
    transcript: &Transcript,
    mut logs: BTreeMap<ThreadId, Transcript>,
) -> Result<(Children, Vec<String>), Unreadable> {
    let places: Vec<usize> = match state.get("task_ends") {
        None => Vec::new(),
        Some(ends) => serde_json::from_value(ends.clone()).map_err(|_| Unreadable::Field { name: "task_ends" })?,
    };
    let tasks = transcript.tasks();
    let mut task_ends: Vec<String> = Vec::with_capacity(places.len());
    for place in places {
        let id = tasks.get(place).map(|task| task.id.clone()).ok_or(Unreadable::Field { name: "task_ends" })?;
        if task_ends.contains(&id) {
            return Err(Unreadable::Field { name: "task_ends" });
        }
        task_ends.push(id);
    }
    let Some(value) = state.get("children") else {
        return Ok((Children::default(), task_ends));
    };
    let name = "children";
    let bad = || Unreadable::Field { name };
    let children = object(value, name)?;
    let next = ThreadId(u32::try_from(number(children, "next")?).map_err(|_| bad())?);
    let ends = number(children, "ends")?;
    let mut sessions = BTreeMap::new();
    let mut threads = BTreeSet::new();
    let mut announced = |child: &Map<String, Value>| {
        let thread = ThreadId(u32::try_from(number(child, "thread")?).map_err(|_| bad())?);
        if thread >= next || !threads.insert(thread) {
            return Err(bad());
        }
        let ended = match child.get("ended") {
            None => None,
            Some(ended) => Some(ended.as_u64().filter(|ended| *ended < ends).ok_or_else(bad)?),
        };
        let log = match child.get("log") {
            None => empty_log(transcript, thread)?,
            Some(kept) => {
                let kept = object(kept, name)?;
                let size = match kept.get("size").map(Value::as_str) {
                    None => LogSize::Full,
                    Some(Some(SHORT)) => LogSize::Short,
                    Some(_) => return Err(bad()),
                };
                let transcript = logs.remove(&thread).unwrap_or_default();
                let tool_epoch = EntryId(number(kept, "tool_epoch")?);
                let run = kept.get("run").map(|run| restore_run(object(run, "run")?)).transpose()?;
                let mut outputs = BTreeMap::new();
                if let Some(open) = kept.get("outputs") {
                    for (terminal, open) in object(open, "outputs")? {
                        outputs.insert(terminal.clone(), restore_open_output(open)?);
                    }
                }
                if outputs.len() > MAX_CHILD_OPEN_OUTPUTS {
                    return Err(bad());
                }
                ThreadLog {
                    size,
                    book: ToolBook {
                        tools: tool_index(&transcript, tool_epoch),
                        outputs,
                        ..ToolBook::starting_at(tool_epoch)
                    },
                    transcript,
                    run,
                }
            }
        };
        Ok(Announced { thread, log, ended })
    };
    for value in array(children, "sessions")? {
        let child = object(value, name)?;
        let session = text(child, "session")?;
        if session.is_empty() || session.len() > MAX_SESSION_ID {
            return Err(bad());
        }
        if sessions.insert(session.to_owned(), announced(child)?).is_some() {
            return Err(bad());
        }
    }
    let mut past = Vec::new();
    if children.contains_key("past") {
        for value in array(children, "past")? {
            past.push(announced(object(value, name)?)?);
        }
    }
    // Only the record of each is left of those an older core forgot; at
    // most as many as fit, since a watch of one with no log is refused.
    for child in transcript.children() {
        if sessions.len() + past.len() >= MAX_CHILDREN {
            break;
        }
        if child.thread < next && threads.insert(child.thread) {
            past.push(Announced {
                thread: child.thread,
                log: empty_log(transcript, child.thread)?,
                ended: None,
            });
        }
    }
    let full_said = match children.get("full_said") {
        None => false,
        Some(said) => said.as_bool().ok_or_else(bad)?,
    };
    let mut children = Children {
        sessions,
        past,
        next,
        ends,
        full_said,
        ..Children::default()
    };
    children.messages = MessageCalls::read(transcript, &children);
    if children.held() > MAX_CHILDREN || children.full_logs() > MAX_FULL_LOGS {
        return Err(bad());
    }
    Ok((children, task_ends))
}

/// The log of a subagent whose own an older core dropped: short, empty,
/// and with the turn `thread`'s record in `transcript` says, working with
/// none.
fn empty_log(transcript: &Transcript, thread: ThreadId) -> Result<ThreadLog, Unreadable> {
    let turn = match transcript.child(thread).map(|child| &child.state) {
        Some(ChildState::Ended { end }) => ended_turn(end),
        Some(ChildState::Running | ChildState::Blocked) | None => TurnState::Working,
    };
    let mut log = ThreadLog::new(LogSize::Short);
    log.transcript.apply(&Event::Turn { state: turn }).map_err(|error| Unreadable::Log {
        error: error.to_string(),
    })?;
    Ok(log)
}

/// Folds a record's events onto `transcript`.
pub(super) fn fold_log(transcript: &mut Transcript, events: &[Value]) -> Result<(), Unreadable> {
    for value in events {
        let event = Event::from_value(value).map_err(|error| Unreadable::Log {
            error: error.to_string(),
        })?;
        transcript.apply(&event).map_err(|error| Unreadable::Log {
            error: error.to_string(),
        })?;
    }
    Ok(())
}

fn restore_rpc(parts: &Map<String, Value>) -> Result<Rpc, Unreadable> {
    let next_id = number(parts, "next_id")?;
    let mut outgoing = BTreeMap::new();
    for value in array(parts, "outgoing")? {
        let name = "outgoing";
        // A rewind carries its entry third (`agents-air-session-management`,
        // decision 13), and a change of Remote Control what it holds; every
        // other purpose is a pair.
        let (id, purpose, entry) = match value.as_array().map(Vec::as_slice) {
            Some([id, purpose]) => (id, purpose, None),
            Some([id, purpose, entry]) => (id, purpose, Some(entry)),
            Some(_) | None => return Err(Unreadable::Field { name }),
        };
        let id = id.as_u64().ok_or(Unreadable::Field { name })?;
        let purpose = match (purpose.as_str(), entry) {
            (Some("new_session"), None) => Purpose::NewSession,
            (Some("prompt"), None) => Purpose::Prompt,
            (Some("steer"), None) => Purpose::Steer { stopped: false },
            (Some("steer_stopped"), None) => Purpose::Steer { stopped: true },
            (Some("resume"), None) => Purpose::Resume,
            (Some("load"), None) => Purpose::Load,
            (Some("authenticate"), None) => Purpose::Authenticate,
            (Some("starting"), None) => Purpose::Starting,
            (Some(rewind @ ("rewind" | "rewind_connected")), Some(entry)) => Purpose::Rewind {
                req: None,
                entry: EntryId(entry.as_u64().ok_or(Unreadable::Field { name })?),
                connected: rewind == "rewind_connected",
            },
            (Some("remote_control"), Some(change)) => {
                Purpose::RemoteControl(restore_change(change).ok_or(Unreadable::Field { name })?)
            }
            (Some(_) | None, _) => return Err(Unreadable::Field { name }),
        };
        outgoing.insert(id, purpose);
    }
    let mut waiting = BTreeMap::new();
    let questions = match parts.get("questions") {
        None => &[][..],
        Some(_) => array(parts, "questions")?,
    };
    let asks = [
        ("permissions", Ask::Permission, array(parts, "permissions")?),
        ("questions", Ask::Question, questions),
    ];
    for (name, ask, values) in asks {
        for value in values {
            let (entry, id) = pair(value, name)?;
            let entry = EntryId(entry.as_u64().ok_or(Unreadable::Field { name })?);
            let id = Id::parse(id).ok_or(Unreadable::Field { name })?;
            // One entry waiting twice is no checkpoint this core wrote.
            if waiting.insert(entry, Waiting { id, ask }).is_some() {
                return Err(Unreadable::Field { name });
            }
        }
    }
    let mut children: Vec<ChildWaiting> = Vec::new();
    if parts.contains_key("child_permissions") {
        let name = "child_permissions";
        for value in array(parts, name)? {
            let [thread, entry, id] = value.as_array().map(Vec::as_slice).unwrap_or_default() else {
                return Err(Unreadable::Field { name });
            };
            let thread = thread.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(Unreadable::Field { name })?;
            let entry = EntryId(entry.as_u64().ok_or(Unreadable::Field { name })?);
            let id = Id::parse(id).ok_or(Unreadable::Field { name })?;
            let thread = ThreadId(thread);
            if children.iter().any(|held| (held.thread, held.entry) == (thread, entry)) {
                return Err(Unreadable::Field { name });
            }
            children.push(ChildWaiting { thread, entry, id });
        }
    }
    Rpc::from_parts(next_id, outgoing, waiting, children).map_err(|parts| Unreadable::Rpc { parts })
}

/// An open chunk run, its message's mark left out when no chunk said one
/// (OpenSpec change `agents-messaged-line-from-call`, decision 5).
fn run_value(run: Run) -> Value {
    let mut value = json!({ "kind": run_kind_name(run.kind), "entry": run.entry.0 });
    if let Some(MessageMark(message)) = run.message {
        value["message"] = message.into();
    }
    value
}

fn restore_run(run: &Map<String, Value>) -> Result<Run, Unreadable> {
    let name = "run";
    let kind = match text(run, "kind").map_err(|_| Unreadable::Field { name })? {
        "user" => RunKind::User,
        "agent" => RunKind::Agent,
        "thought" => RunKind::Thought,
        "relayed" => RunKind::Relayed,
        _ => return Err(Unreadable::Field { name }),
    };
    let entry = EntryId(number(run, "entry").map_err(|_| Unreadable::Field { name })?);
    let message = match run.get("message") {
        None => None,
        Some(message) => Some(MessageMark(message.as_u64().ok_or(Unreadable::Field { name })?)),
    };
    Ok(Run { kind, entry, message })
}

/// The `lines` state of `lines`: which partial it is, with an over-long
/// line's length and scan, and `covers`. The collected bytes are stored
/// beside the state, not in it.
pub(super) fn lines_value(lines: &Lines) -> Value {
    let mut value = match lines.partial() {
        Partial::Collecting(_) => json!({ "partial": "collecting" }),
        Partial::TooLong { len, scan } => json!({ "partial": "too_long", "len": len, "scan": scan_value(scan) }),
        Partial::Resyncing { len } => json!({ "partial": "resyncing", "len": len }),
    };
    if let Some(object) = value.as_object_mut() {
        object.insert("covers".into(), lines.covers().into());
    }
    value
}

pub(super) fn restore_lines(lines: &Map<String, Value>, bytes: &[u8]) -> Result<Lines, Unreadable> {
    let covers = number(lines, "covers")?;
    let partial = match text(lines, "partial")? {
        "collecting" => Partial::Collecting(bytes.to_vec()),
        kind @ ("too_long" | "resyncing") => {
            if !bytes.is_empty() {
                return Err(Unreadable::StrayBytes { len: bytes.len() });
            }
            let len = number(lines, "len")?;
            if kind == "too_long" {
                Partial::TooLong {
                    len,
                    scan: restore_scan(field(lines, "scan")?).ok_or(Unreadable::Field { name: "scan" })?,
                }
            } else {
                Partial::Resyncing { len }
            }
        }
        _ => return Err(Unreadable::Field { name: "partial" }),
    };
    Ok(Lines::restore(partial, covers))
}

/// An over-long line's scan (OpenSpec change `agents-bounds-no-silent-loss`,
/// decision 9): its depth, string state, place, the key being read and the
/// field being read, the captured values as hex (they are raw bytes, cut
/// anywhere), and whether it gave up. At most `MAX_ID_LEN` + `MAX_METHOD`
/// bytes of captures, each written as two, and its small fields.
fn scan_value(scan: &Scan) -> Value {
    let parts = scan.parts();
    let text = match parts.text {
        Text::Out => "out",
        Text::In => "in",
        Text::Escaped => "escaped",
    };
    let at = match parts.at {
        At::Start => "start",
        At::Key => "key",
        At::Colon => "colon",
        At::Value => "value",
        At::InValue => "in_value",
        At::Comma => "comma",
        At::End => "end",
    };
    let field = match parts.field {
        Field::Id => "id",
        Field::Method => "method",
        Field::Jsonrpc => "jsonrpc",
        Field::Other => "other",
    };
    json!({
        "depth": parts.depth,
        "text": text,
        "at": at,
        "key": parts.key.as_deref().map(hex),
        "field": field,
        "id": hex(&parts.id),
        "method": hex(&parts.method),
        "jsonrpc": hex(&parts.jsonrpc),
        "gave_up": parts.gave_up,
    })
}

fn restore_scan(value: &Value) -> Option<Scan> {
    let scan = value.as_object()?;
    let text = match scan.get("text")?.as_str()? {
        "out" => Text::Out,
        "in" => Text::In,
        "escaped" => Text::Escaped,
        _ => return None,
    };
    let at = match scan.get("at")?.as_str()? {
        "start" => At::Start,
        "key" => At::Key,
        "colon" => At::Colon,
        "value" => At::Value,
        "in_value" => At::InValue,
        "comma" => At::Comma,
        "end" => At::End,
        _ => return None,
    };
    let field = match scan.get("field")?.as_str()? {
        "id" => Field::Id,
        "method" => Field::Method,
        "jsonrpc" => Field::Jsonrpc,
        "other" => Field::Other,
        _ => return None,
    };
    let key = match scan.get("key")? {
        Value::Null => None,
        Value::String(key) => Some(unhex(key, MAX_KEY)?),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => return None,
    };
    let bytes = |name: &str, bound: usize| unhex(scan.get(name)?.as_str()?, bound);
    Scan::from_parts(ScanParts {
        depth: u32::try_from(scan.get("depth")?.as_u64()?).ok()?,
        text,
        at,
        key,
        field,
        id: bytes("id", MAX_ID_LEN)?,
        method: bytes("method", MAX_METHOD)?,
        jsonrpc: bytes("jsonrpc", MAX_VERSION)?,
        gave_up: scan.get("gave_up")?.as_bool()?,
    })
}

/// Bytes as lower-case hex.
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|byte| [DIGITS[usize::from(byte >> 4)], DIGITS[usize::from(byte & 0xf)]])
        .map(char::from)
        .collect()
}

/// Hex back to at most `bound` bytes, when it is hex; longer text is
/// refused before it is decoded.
fn unhex(text: &str, bound: usize) -> Option<Vec<u8>> {
    let digit = |byte: u8| char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok());
    let text = text.as_bytes();
    if !text.len().is_multiple_of(2) || text.len() > bound.saturating_mul(2) {
        return None;
    }
    text.chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect()
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};
    use brindle_transcript::{AgentState, Exit, HoldReason, Slot, StartStage};

    use crate::acp::reduce::{BAD_RUN_QUIET, Command, FilesHome, Input, Output, step};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- round trips ----------------------------------------------------

    #[test]
    fn a_new_session_round_trips() {
        let agent = Agent::new();
        assert_eq!(agent.round_trip(), agent.s);
    }

    #[test]
    fn a_session_mid_turn_round_trips_whole() {
        let agent = Agent::busy();
        assert_eq!(agent.s.rpc.waiting().len(), 1);
        assert!(matches!(agent.s.transcript.slot(), Slot::Waiting { .. }));
        assert!(agent.s.process.run.is_none(), "the tool call ended the run");
        assert_eq!(agent.round_trip(), agent.s);
    }

    #[test]
    fn a_chunk_run_round_trips_and_keeps_growing_its_entry() {
        let mut agent = Agent::ready();
        agent.prompt("go");
        agent.feed(&chunk("Hel"));
        let mut restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        let out = step(&mut restored, Input::Stdout(&chunk("lo")), agent.now);
        assert!(
            matches!(out.events.as_slice(), [Event::Appended { text, .. }] if text == "lo"),
            "{:?}",
            out.events
        );
    }

    fn greeting(name: Option<&str>, version: Option<&str>, continuation: Continuation) -> Greeting {
        Greeting {
            name: name.map(Into::into),
            version: version.map(Into::into),
            continuation,
            retitle: false,
            steering: false,
        }
    }

    fn continuing(log: Log) -> Start {
        Start::Continue {
            conversation: Conversation {
                id: "s1".into(),
                cwd: "/home/u/src".into(),
                continuation: Continuation::Load,
                title: None,
                usage: None,
                retitle: false,
                fork: false,
                details: Box::default(),
            },
            log,
            origin: ContinueOrigin::Named,
        }
    }

    /// A continue a client picked, as `choose_conversation` makes it: into
    /// a fresh log (`agents-reducer-phase-flags`).
    fn chosen() -> Start {
        match continuing(Log::Fresh) {
            Start::Continue { conversation, log, .. } => Start::Continue {
                conversation,
                log,
                origin: ContinueOrigin::Chosen,
            },
            Start::New | Start::Choose | Start::Clear(_) => unreachable!("a continue"),
        }
    }

    fn clearing(via: Via) -> Clearing {
        Clearing {
            old: "s1".into(),
            values: vec![KeptValue {
                id: "mode".into(),
                name: "Mode".into(),
                value: brindle_remote_protocol::client::OptionValue::Choice { value: "plan".into() },
                shown: "Plan".into(),
            }],
            via,
            // A restart's carries its notice, to show again after the cut.
            notice: match via {
                Via::Session => None,
                Via::Restart => Some("fake couldn't start a second conversation (no), so Brindle restarted it".into()),
            },
        }
    }

    fn login(then: AfterLogin) -> Login {
        Login {
            greeting: greeting(Some("fake"), Some("1.0"), Continuation::ResumeAndLoad),
            message: "Authentication required".into(),
            then,
        }
    }

    /// A member's place in its process (OpenSpec change
    /// `agents-shared-process`, decision 14, format 2 amended in place):
    /// its slot and stream round trip, and a record without either, or
    /// with a slot no process hands out, doesn't read.
    #[test]
    fn a_members_slot_and_stream_round_trip_and_a_record_without_them_is_unreadable() {
        use crate::acp::share::{MAX_SLOTS, Slot as ProcessSlot};
        let mut agent = Agent::ready();
        let slot = ProcessSlot::new(3).unwrap_or(ProcessSlot::CONNECTION);
        agent.s.join(slot);
        agent.s.advance_stream(4096);
        let restored = agent.round_trip();
        assert_eq!((restored.slot(), restored.stream()), (Some(slot), 4096));
        assert_eq!(restored, agent.s);
        // A session that never joined writes `null`.
        let fresh = Agent::new();
        assert_eq!(fresh.round_trip().slot(), None);

        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!((state["slot"].clone(), state["stream"].clone()), (json!(3), json!(4096)));
        for name in ["slot", "stream"] {
            let mut without = state.clone();
            without.as_object_mut().map(|state| state.remove(name));
            assert_eq!(decode(&rebuild(&without, &partial), agent.now), Err(Unreadable::Field { name }), "{name}");
        }
        for (name, value) in [
            ("slot", json!(0)),
            ("slot", json!(MAX_SLOTS)),
            ("slot", json!("3")),
            ("stream", json!(-1)),
        ] {
            let mut bad = state.clone();
            bad[name] = value.clone();
            assert_eq!(decode(&rebuild(&bad, &partial), agent.now), Err(Unreadable::Field { name }), "{name}: {value}");
        }
    }

    #[test]
    fn every_phase_round_trips() {
        let phases = [
            Phase::Spawning { start: Start::New },
            Phase::Spawning {
                start: continuing(Log::Kept),
            },
            Phase::Spawning {
                start: continuing(Log::Fresh),
            },
            Phase::Creating {
                greeting: greeting(Some("fake"), None, Continuation::ResumeAndLoad),
                clearing: None,
            },
            Phase::Creating {
                greeting: greeting(None, Some("2"), Continuation::Neither),
                clearing: None,
            },
            // A clear under way (`agents-clear-rename`).
            Phase::Creating {
                greeting: greeting(Some("fake"), None, Continuation::ResumeAndLoad),
                clearing: Some(clearing(Via::Session)),
            },
            Phase::Creating {
                greeting: greeting(Some("fake"), None, Continuation::ResumeAndLoad),
                clearing: Some(Clearing {
                    values: Vec::new(),
                    ..clearing(Via::Restart)
                }),
            },
            Phase::Spawning {
                start: Start::Clear(clearing(Via::Restart)),
            },
            Phase::Restarting {
                start: Start::Clear(clearing(Via::Restart)),
                restart: Restart::Clear,
            },
            Phase::LoginRequired(login(AfterLogin::Start(Start::Clear(clearing(Via::Session))))),
            Phase::LoggingIn {
                login: login(AfterLogin::Start(Start::Clear(clearing(Via::Restart)))),
                method: "oauth-personal".into(),
            },
            Phase::Resuming {
                greeting: greeting(Some("fake"), Some("1.0"), Continuation::Resume),
                conversation: "s1".into(),
                log: Log::Kept,
                origin: ContinueOrigin::Named,
            },
            Phase::Resuming {
                greeting: greeting(None, None, Continuation::ResumeAndLoad),
                conversation: "s1".into(),
                log: Log::Fresh,
                origin: ContinueOrigin::Named,
            },
            Phase::Loading {
                greeting: greeting(Some("Copilot"), None, Continuation::Load),
                conversation: "s1".into(),
                replay: Replay::Muted { updates: 7 },
                end: ReplayEnd::Open,
                origin: ContinueOrigin::Named,
            },
            Phase::Loading {
                greeting: greeting(None, None, Continuation::ResumeAndLoad),
                conversation: "s1".into(),
                replay: Replay::Shown,
                end: ReplayEnd::Open,
                origin: ContinueOrigin::Named,
            },
            // Past the replay's end (`agents-air-extensions`, decision 10).
            Phase::Loading {
                greeting: greeting(Some("claude-agent-acp"), None, Continuation::Load),
                conversation: "s1".into(),
                replay: Replay::Muted { updates: 3 },
                end: ReplayEnd::Seen,
                origin: ContinueOrigin::Named,
            },
            Phase::Loading {
                greeting: greeting(None, None, Continuation::Load),
                conversation: "s1".into(),
                replay: Replay::Shown,
                end: ReplayEnd::Seen,
                origin: ContinueOrigin::Named,
            },
            // A chosen continue, wherever it is out
            // (`agents-reducer-phase-flags`, decision 3).
            Phase::Spawning { start: chosen() },
            Phase::Restarting {
                start: chosen(),
                restart: Restart::Login,
            },
            Phase::Resuming {
                greeting: greeting(Some("fake"), Some("1.0"), Continuation::ResumeAndLoad),
                conversation: "c7".into(),
                log: Log::Fresh,
                origin: ContinueOrigin::Chosen,
            },
            Phase::Loading {
                greeting: greeting(Some("fake"), Some("1.0"), Continuation::Load),
                conversation: "c7".into(),
                replay: Replay::Shown,
                end: ReplayEnd::Open,
                origin: ContinueOrigin::Chosen,
            },
            Phase::LoginRequired(login(AfterLogin::Start(chosen()))),
            Phase::LoggingIn {
                login: login(AfterLogin::Start(chosen())),
                method: "oauth-personal".into(),
            },
            Phase::Ready {
                session: "s1".into(),
            },
            Phase::Spawning {
                start: Start::Choose,
            },
            Phase::Choosing {
                greeting: greeting(Some("fake"), Some("1.0"), Continuation::ResumeAndLoad),
            },
            Phase::LoginRequired(login(AfterLogin::Start(Start::Choose))),
            Phase::LoginRequired(login(AfterLogin::Start(Start::New))),
            Phase::LoginRequired(login(AfterLogin::Start(continuing(Log::Kept)))),
            Phase::LoginRequired(login(AfterLogin::Ready {
                session: "s1".into(),
            })),
            Phase::LoggingIn {
                login: login(AfterLogin::Start(continuing(Log::Fresh))),
                method: "oauth-personal".into(),
            },
            Phase::LoggingIn {
                login: login(AfterLogin::Ready {
                    session: "s1".into(),
                }),
                method: "chat-gpt".into(),
            },
            Phase::Restarting {
                start: Start::New,
                restart: Restart::Alone,
            },
            Phase::Restarting {
                start: continuing(Log::Kept),
                restart: Restart::Login,
            },
            Phase::Refused,
            Phase::Broken,
            Phase::Exited,
            Phase::Lost,
        ];
        for phase in phases {
            let mut agent = Agent::new();
            agent.s.phase = phase;
            assert_eq!(agent.round_trip(), agent.s);
        }
    }

    /// A state written before `agents-session-recovery`: no `start`, and a
    /// `creating` phase without `continuation`.
    #[test]
    fn an_older_shaped_state_reads_as_a_new_conversation_offering_nothing() {
        let agent = Agent::new();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"], json!({"phase": "spawning"}), "encoded as before");
        for (phase, expected) in [
            (json!({"phase": "spawning"}), Phase::Spawning { start: Start::New }),
            (
                json!({"phase": "creating", "name": "fake", "version": null}),
                Phase::Creating {
                    greeting: greeting(Some("fake"), None, Continuation::Neither),
                    clearing: None,
                },
            ),
        ] {
            state["phase"] = phase;
            let restored = decode(&rebuild(&state, &partial), agent.now).expect("it reads");
            assert_eq!(restored.phase, expected);
        }
    }

    #[test]
    fn a_malformed_continuing_phase_is_unreadable_naming_its_field() {
        let agent = Agent::new();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        for (phase, name) in [
            (json!({"phase": "spawning", "start": 7}), "start"),
            (
                json!({"phase": "spawning", "start": {"log": "kept"}}),
                "conversation",
            ),
            (
                json!({"phase": "spawning", "start": {"log": "sometimes",
                    "conversation": {"id": "s1", "cwd": "/", "continuation": "load"}}}),
                "log",
            ),
            (
                json!({"phase": "spawning", "start": {"log": "kept",
                    "conversation": {"id": "s1", "cwd": "/", "continuation": "maybe"}}}),
                "continuation",
            ),
            (
                json!({"phase": "resuming", "conversation": "s1", "log": "kept", "continuation": 1}),
                "continuation",
            ),
            (
                json!({"phase": "loading", "conversation": "s1", "replay": "muted"}),
                "updates",
            ),
            (
                json!({"phase": "loading", "conversation": "s1", "replay": "loud"}),
                "replay",
            ),
            (json!({"phase": "loading", "replay": "shown"}), "conversation"),
            (json!({"phase": "login_required", "name": "fake"}), "message"),
            (
                json!({"phase": "login_required", "message": "m", "session": 3}),
                "session",
            ),
            (json!({"phase": "logging_in", "message": "m"}), "method"),
            (json!({"phase": "logged_out"}), "phase"),
        ] {
            state["phase"] = phase.clone();
            assert_eq!(
                decode(&rebuild(&state, &partial), agent.now),
                Err(Unreadable::Field { name }),
                "{phase}"
            );
        }
    }

    // agents-login 3.4: the login methods and phases.

    /// `agents-session-list`: a choosing session keeps that its agent
    /// lists, and a continue out keeps that it was chosen, on its phase
    /// (`agents-reducer-phase-flags`); a list out isn't kept, so its late
    /// answer is ignored (flag 4).
    #[test]
    fn a_choosing_session_round_trips_without_its_list() {
        let mut agent = Agent::with(
            AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix),
            Instant::now(),
        );
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1,
            "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"list": {}}},
            "agentInfo": {"name": "fake", "version": "1.0"}}),
        ));
        assert!(matches!(agent.s.phase, Phase::Choosing { .. }));
        assert_eq!(agent.round_trip(), agent.s);
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["lists"], json!(true));
        let listed = agent.step(Input::Command(Command::List { req: 9, cursor: None, archived: false }));
        assert_eq!(listed.reply, Some(Ok(())));
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        assert_eq!(restored.s.rpc.listing(), None, "a list isn't checkpointed");
        let late = restored.feed(&result(2, json!({"sessions": []})));
        assert_eq!(late.listed, None);
        assert!(restored.s.lists);
        // A choice out is kept as one.
        agent.step(Input::Command(Command::Choose {
            conversation: Some("c1".into()),
            suggestions: Suggestions::On,
            kept: Vec::new(),
        }));
        assert!(matches!(
            agent.s.phase,
            Phase::Loading {
                origin: ContinueOrigin::Chosen,
                ..
            }
        ));
        assert_eq!(agent.round_trip().phase, agent.s.phase);
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["chosen"], json!(true), "on the continue's phase");
        assert!(state.get("chose").is_none(), "no longer a flag beside it");
        // A state written before reads as an agent that lists nothing.
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state.as_object_mut().unwrap().remove("lists");
        assert!(!decode(&rebuild(&state, &partial), agent.now).unwrap().lists);
        state["lists"] = json!("yes");
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "lists" })
        );
    }

    /// `agents-reducer-phase-flags` decision 3: only a fresh log's continue
    /// can be chosen, so `chosen` on a kept log's start or resuming phase,
    /// or on a muted load, is refused, as is any `chosen` but `true`.
    #[test]
    fn a_chosen_origin_that_contradicts_its_log_is_unreadable() {
        let kept = match continuing(Log::Kept) {
            Start::Continue { conversation, log, .. } => Start::Continue {
                conversation,
                log,
                origin: ContinueOrigin::Chosen,
            },
            Start::New | Start::Choose | Start::Clear(_) => unreachable!("a continue"),
        };
        let contradictions = [
            Phase::Spawning { start: kept.clone() },
            Phase::LoginRequired(login(AfterLogin::Start(kept))),
            Phase::Resuming {
                greeting: greeting(Some("fake"), None, Continuation::Resume),
                conversation: "s1".into(),
                log: Log::Kept,
                origin: ContinueOrigin::Chosen,
            },
            Phase::Loading {
                greeting: greeting(Some("fake"), None, Continuation::Load),
                conversation: "s1".into(),
                replay: Replay::Muted { updates: 2 },
                end: ReplayEnd::Open,
                origin: ContinueOrigin::Chosen,
            },
        ];
        for phase in contradictions {
            let value = phase_value(&phase);
            assert_eq!(
                restore_phase(value.as_object().unwrap()),
                Err(Unreadable::Field { name: "chosen" }),
                "{value}"
            );
        }
        // Only `true` is written; anything else is refused.
        let mut start = phase_value(&Phase::Spawning { start: chosen() });
        start["start"]["chosen"] = json!(false);
        assert_eq!(restore_phase(start.as_object().unwrap()), Err(Unreadable::Field { name: "chosen" }));
        let mut resuming = phase_value(&Phase::Resuming {
            greeting: greeting(None, None, Continuation::Resume),
            conversation: "c7".into(),
            log: Log::Fresh,
            origin: ContinueOrigin::Chosen,
        });
        resuming["chosen"] = json!("yes");
        assert_eq!(restore_phase(resuming.as_object().unwrap()), Err(Unreadable::Field { name: "chosen" }));
    }

    /// `agents-shared-process` (`types R1`): a restarting phase's reason.
    /// One written before it has none and reads as its start says; an
    /// unknown reason is refused.
    #[test]
    fn a_restarting_phase_keeps_its_reason_and_an_older_one_reads_from_its_start() {
        let restarting = |start, restart| Phase::Restarting { start, restart };
        let mut older = phase_value(&restarting(Start::New, Restart::Alone));
        older.as_object_mut().unwrap().remove("restart");
        assert_eq!(restore_phase(older.as_object().unwrap()), Ok(restarting(Start::New, Restart::Login)));
        let clear = || Start::Clear(clearing(Via::Restart));
        let mut older_clear = phase_value(&restarting(clear(), Restart::Login));
        older_clear.as_object_mut().unwrap().remove("restart");
        assert_eq!(restore_phase(older_clear.as_object().unwrap()), Ok(restarting(clear(), Restart::Clear)));
        let mut odd = phase_value(&restarting(Start::New, Restart::Alone));
        odd["restart"] = json!("sideways");
        assert_eq!(restore_phase(odd.as_object().unwrap()), Err(Unreadable::Field { name: "restart" }));
    }

    /// `agents-reducer-phase-flags` decision 3: a development build's
    /// top-level `chose` is refused rather than read as a named continue,
    /// which would fail a refused choice.
    #[test]
    fn a_state_with_the_earlier_chose_key_is_unreadable() {
        let agent = Agent::ready();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(decode(&rebuild(&state, &partial), agent.now).is_ok());
        state["chose"] = json!(true);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "chose" })
        );
    }

    /// `agents-reducer-phase-flags` decision 3: a named continue, which is
    /// every continue but a choice, encodes without `chosen`, as before the
    /// change.
    #[test]
    fn a_named_continue_encodes_as_before() {
        let start = json!({
            "conversation": {"id": "s1", "cwd": "/home/u/src", "continuation": "load"},
            "log": "kept",
        });
        assert_eq!(
            phase_value(&Phase::Spawning {
                start: continuing(Log::Kept)
            }),
            json!({"phase": "spawning", "start": start})
        );
        assert_eq!(
            phase_value(&Phase::Resuming {
                greeting: greeting(Some("fake"), None, Continuation::Resume),
                conversation: "s1".into(),
                log: Log::Fresh,
                origin: ContinueOrigin::Named,
            }),
            json!({"phase": "resuming", "name": "fake", "version": null, "continuation": "resume",
                "conversation": "s1", "log": "fresh"})
        );
        assert_eq!(
            phase_value(&Phase::Loading {
                greeting: greeting(None, None, Continuation::Load),
                conversation: "s1".into(),
                replay: Replay::Shown,
                end: ReplayEnd::Open,
                origin: ContinueOrigin::Named,
            }),
            json!({"phase": "loading", "name": null, "version": null, "continuation": "load",
                "conversation": "s1", "replay": "shown"})
        );
        // A chosen one differs by `chosen` alone.
        let mut chosen_start = phase_value(&Phase::Spawning { start: chosen() });
        assert_eq!(chosen_start["start"]["chosen"], json!(true));
        chosen_start["start"].as_object_mut().unwrap().remove("chosen");
        assert_eq!(chosen_start, phase_value(&Phase::Spawning { start: continuing(Log::Fresh) }));
    }

    /// `agents-air-extensions` decision 8: the predictions' setting
    /// round-trips, written only when off; `standard_seen` isn't kept.
    /// Decision 10: a load's seen replay end round-trips, written only
    /// when seen (`every_phase_round_trips` holds both ends).
    #[test]
    fn the_suggestions_setting_and_a_replays_end_round_trip() {
        let mut agent = Agent::ready();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state.get("suggestions_off").is_none());
        assert_eq!(agent.round_trip().suggestions, Suggestions::On);
        agent.s.set_suggestions(Suggestions::Off);
        agent.s.process.standard_seen = StandardSeen(true);
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["suggestions_off"], json!(true));
        let restored = agent.round_trip();
        assert_eq!(restored.suggestions, Suggestions::Off);
        assert!(!restored.process.standard_seen.0);
        state["suggestions_off"] = json!("yes");
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "suggestions_off" })
        );
        // A loading phase's end.
        let phase = |end| Phase::Loading {
            greeting: greeting(None, None, Continuation::Load),
            conversation: "s1".into(),
            replay: Replay::Muted { updates: 2 },
            end,
            origin: ContinueOrigin::Named,
        };
        let open = phase_value(&phase(ReplayEnd::Open));
        assert!(open.get("replay_end").is_none());
        let seen = phase_value(&phase(ReplayEnd::Seen));
        assert_eq!(seen["replay_end"], json!(true));
        assert_eq!(restore_phase(seen.as_object().unwrap()), Ok(phase(ReplayEnd::Seen)));
        assert_eq!(restore_phase(open.as_object().unwrap()), Ok(phase(ReplayEnd::Open)));
        let mut odd = seen;
        odd["replay_end"] = json!(false);
        assert_eq!(restore_phase(odd.as_object().unwrap()), Err(Unreadable::Field { name: "replay_end" }));
    }

    /// OpenSpec change `agents-prompt-context`, decision 3: the store and
    /// the agent's prompt support round-trip whole; the kept texts don't;
    /// a state from before reads as no store and text alone.
    #[test]
    fn the_store_and_prompt_support_round_trip_and_kept_texts_do_not() {
        let mut agent = Agent::with(AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix), Instant::now());
        *agent.s.store_mut() = Store {
            root: "/home/u/.cache/brindle/attachments".into(),
            name: "20261128-ab12".into(),
            next: 1,
            keep_days: 14,
            home: Some("/home/u".into()),
            windows: false,
        };
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentCapabilities": {
                "promptCapabilities": {"embeddedContext": true},
                "sessionCapabilities": {"additionalDirectories": {}}}}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        let id = agent.s.store_mut().take_id();
        agent.s.texts.insert(id, "ok".into());
        agent.step(Input::Command(Command::Prompt {
            text: "t".into(),
            attachments: vec![Attachment::Text {
                id,
                name: "n".into(),
                bytes: 2,
                at: None,
            }],
        }));
        let restored = agent.round_trip();
        assert_eq!(restored.store(), agent.s.store());
        assert!(restored.prompts.embedded && restored.directories);
        assert!(restored.texts.is_empty(), "kept texts aren't checkpointed");
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["store"]["next"], json!(2));
        assert_eq!(
            state["prompts"],
            json!({"embedded": true, "images": false, "directories": true})
        );
        // A log naming an id the store never gave out is unreadable.
        state["store"]["next"] = json!(1);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "store" })
        );
        state["store"]["windows"] = json!("no");
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "store" })
        );
        state["prompts"] = json!({"embedded": true});
        state["store"] = json!({"root": "/r", "name": "s", "next": 2, "keep_days": 1, "home": null, "windows": false});
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "prompts" })
        );
        // A state from before: no store, no prompt support (and so no
        // attachment it could name).
        let plain = creating();
        let (mut state, partial) = state_of(&encode(&plain.s).expect("it fits").bytes);
        assert!(state.get("store").is_none() && state.get("prompts").is_none());
        state.as_object_mut().unwrap().remove("store");
        let decoded = decode(&rebuild(&state, &partial), plain.now).unwrap();
        assert_eq!((decoded.store(), decoded.prompts, decoded.directories), (&Store::default(), PromptSupport::default(), false));
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, task 3.3: the
    /// places of an entry's and a slot's attachments round-trip, and a
    /// state with one that isn't in its text (past it, or inside a
    /// character) doesn't read.
    #[test]
    fn attachments_places_round_trip_and_one_outside_its_text_is_unreadable() {
        let link = |at| Attachment::Link { path: "/a.rs".into(), name: "a.rs".into(), at: Some(at) };
        let mut agent = Agent::ready();
        let mut say = |text: &str, attachments| {
            agent.step(Input::Command(Command::Prompt { text: text.into(), attachments }));
        };
        say("é a", vec![link(3), link(4)]);
        say("then é", vec![link(5)]);
        assert!(matches!(agent.s.transcript().slot(), QueueSlot::Waiting { .. }));
        assert_eq!(agent.round_trip(), agent.s);
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let moved = |from: &str, to: &str| {
            let text = state.to_string();
            assert!(text.contains(from), "{text}");
            let state: Value = serde_json::from_str(&text.replace(from, to)).expect("JSON");
            decode(&rebuild(&state, &partial), agent.now)
        };
        assert!(moved("\"at\":4", "\"at\":2").is_ok());
        for (from, to) in [("\"at\":4", "\"at\":5"), ("\"at\":4", "\"at\":1"), ("\"at\":5", "\"at\":6"), ("\"at\":5", "\"at\":99")] {
            assert_eq!(moved(from, to), Err(Unreadable::Field { name: "attachments" }), "{from} as {to}");
        }
    }

    #[test]
    fn the_methods_round_trip_and_are_left_out_when_there_are_none() {
        let agent = creating();
        assert_eq!(agent.s.methods.len(), 2);
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["methods"][1]["kind"], json!("terminal"));
        assert_eq!(agent.round_trip(), agent.s);
        let (state, _) = state_of(&encode(&Agent::new().s).expect("it fits").bytes);
        assert!(state.get("methods").is_none(), "{state}");
        // Methods that don't read are unreadable.
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["methods"] = json!([{"id": "x"}]);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "methods" })
        );
    }

    #[test]
    fn a_login_needed_at_the_start_round_trips_and_logs_in_after_restoring() {
        let mut agent = creating();
        agent.feed(&auth_error(2, "Authentication required"));
        assert!(matches!(
            &agent.s.phase,
            Phase::LoginRequired(Login {
                then: AfterLogin::Start(Start::New),
                ..
            })
        ));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(
            state["phase"],
            json!({"phase": "login_required", "name": "fake", "version": "1.0",
                   "continuation": "resume_and_load", "message": "Authentication required"})
        );
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        assert_eq!(restored.s, agent.s);
        let out = login_cmd(&mut restored, "oauth-personal");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(sent(&out.stdin)[0]["method"], json!("authenticate"));
    }

    #[test]
    fn a_login_demanded_by_a_prompt_round_trips_with_its_session() {
        let mut agent = Agent::ready();
        agent.s.methods = creating().s.methods;
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        agent.feed(&auth_error(3, "expired"));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["session"], json!("s1"));
        assert_eq!(state["phase"]["message"], json!("expired"));
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// A core restarted while logging in carries the `authenticate` id, so
    /// the agent's answer to the earlier core's request is applied.
    #[test]
    fn a_login_running_round_trips_and_its_answer_is_applied_after_restoring() {
        let mut agent = creating();
        agent.feed(&auth_error(2, "Authentication required"));
        let out = login_cmd(&mut agent, "oauth-personal");
        let id = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        assert_eq!(id, 3);
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["phase"], json!("logging_in"));
        assert_eq!(state["phase"]["method"], json!("oauth-personal"));
        assert_eq!(state["rpc"]["outgoing"], json!([[3, "authenticate"]]));
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        assert_eq!(restored.s, agent.s);
        let out = restored.feed(&result(id, json!({})));
        assert_eq!(
            sent(&out.stdin)
                .iter()
                .map(|line| line["method"].clone())
                .collect::<Vec<_>>(),
            [json!("session/new")]
        );
        assert_eq!(*restored.s.transcript.agent(), AgentState::starting_in(StartStage::Opening));
        restored.feed(&result(4, json!({"sessionId": "s9"})));
        assert_eq!(
            restored.s.phase,
            Phase::Ready {
                session: "s9".into()
            }
        );
    }

    /// A login cancelled before a checkpoint is stored with its id
    /// forgotten: the late answer, after restoring, matches nothing.
    #[test]
    fn a_cancelled_login_round_trips_with_its_id_forgotten() {
        let mut agent = creating();
        agent.feed(&auth_error(2, "Authentication required"));
        login_cmd(&mut agent, "oauth-personal");
        agent.step(Input::Command(Command::Cancel));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["phase"], json!("login_required"));
        assert_eq!(state["rpc"]["outgoing"], json!([]));
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        let out = restored.feed(&result(3, json!({})));
        assert!(out.stdin.is_empty() && out.events.is_empty(), "{out:?}");
        assert!(matches!(restored.s.phase, Phase::LoginRequired(_)));
    }

    /// Mid-load with a muted count, a permission request waiting: the
    /// adopted core finishes the load, notice and count included.
    #[test]
    fn a_checkpoint_taken_mid_load_round_trips_and_finishes_the_load() {
        let mut agent = Agent::ready();
        agent.prompt("first");
        agent.feed(&chunk("Done."));
        agent.feed(&result(3, json!({"stopReason": "end_turn"})));
        agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        });
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        agent.spawned();
        let out = agent.feed(&result(
            4,
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
        ));
        assert_eq!(sent(&out.stdin)[0]["method"], "session/load");
        agent.feed(&chunk("replayed"));
        agent.feed(&chunk(" twice"));
        agent.feed(&permission(json!(9)));
        assert!(matches!(
            agent.s.phase,
            Phase::Loading {
                replay: Replay::Muted { updates: 2 },
                ..
            }
        ));
        let mut restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        let out = step(&mut restored, Input::Stdout(&result(5, json!({}))), agent.now);
        assert_eq!(restored.phase, Phase::Ready { session: "s1".into() });
        assert!(out.events.iter().any(|event| matches!(event,
            Event::Added { entry: Entry::Notice { text, .. }, .. }
                if text == "conversation continued; the agent's replay of 2 updates wasn't shown")));
        assert_eq!(restored.rpc.waiting().len(), 1, "the request still waits");
    }

    #[test]
    fn a_lost_agent_with_its_conversation_round_trips_continuable() {
        let mut agent = Agent::ready();
        agent.step(Input::Lost {
            message: "its holder ended",
        });
        assert!(agent.s.continuable());
        let restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        assert!(restored.continuable());
        assert_eq!(
            restored.transcript.conversation().map(|c| c.id.as_str()),
            Some("s1")
        );
    }

    /// The conversation events in a checkpoint's log, as written.
    fn logged_conversations(bytes: &[u8]) -> Vec<Value> {
        let (state, _) = state_of(bytes);
        state["log"]
            .as_array()
            .expect("a log")
            .iter()
            .filter(|event| event["event"] == "conversation")
            .map(|event| event["conversation"].clone())
            .collect()
    }

    #[test]
    fn a_titled_conversation_round_trips_with_its_title() {
        let mut agent = Agent::ready();
        agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "title": "Hello.txt file creation"})));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        assert_eq!(
            logged_conversations(&bytes),
            [json!({"id": "s1", "cwd": "/home/u/src", "continuation": "resume_and_load",
                "title": "Hello.txt file creation"})]
        );
        let restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        assert_eq!(
            restored.transcript.conversation().and_then(|c| c.title.as_deref()),
            Some("Hello.txt file creation")
        );
        // A restored session goes on from the title it kept: the same one
        // again sends nothing.
        let mut restored = Agent::with(restored, agent.now);
        let out = restored.feed(&update(json!({"sessionUpdate": "session_info_update",
            "title": "Hello.txt file creation"})));
        assert!(out.events.is_empty());
    }

    #[test]
    fn a_checkpoint_written_without_titles_reads_unchanged() {
        let agent = Agent::ready();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        // An untitled conversation is written as before titles existed.
        assert_eq!(
            logged_conversations(&bytes),
            [json!({"id": "s1", "cwd": "/home/u/src", "continuation": "resume_and_load"})]
        );
        let restored = decode(&bytes, agent.now).expect("it reads");
        assert_eq!(restored, agent.s);
        assert_eq!(
            restored.transcript.conversation().map(|c| c.title.clone()),
            Some(None)
        );
    }

    #[test]
    fn a_trimmed_log_round_trips_with_its_marker_and_next_id() {
        let mut agent = Agent::ready();
        agent.prompt("go");
        for _ in 0..4 {
            agent.feed(&chunk("x"));
            agent.feed(&update(json!({"sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "y"}})));
        }
        let trimmed = agent.s.transcript.trim_to(1).expect("entries dropped");
        assert!(matches!(trimmed, Event::Trimmed { .. }));
        agent.s.process.run = None;
        let restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        assert_eq!(restored.transcript.next_id(), agent.s.transcript.next_id());
        assert_eq!(restored.transcript.dropped(), agent.s.transcript.dropped());
    }

    #[test]
    fn a_held_prompt_round_trips_and_can_be_sent_again() {
        let mut agent = Agent::ready();
        agent.prompt("first");
        agent.prompt("second");
        agent.feed(&result(3, json!({"stopReason": "max_tokens"})));
        assert!(matches!(
            agent.s.transcript.slot(),
            Slot::Held {
                reason: HoldReason::Stopped { .. },
                ..
            }
        ));
        let mut restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        let out = step(&mut restored, Input::Command(Command::Resend), agent.now);
        assert_eq!(out.reply, Some(Ok(())));
        let lines = sent(&out.stdin);
        assert_eq!(lines[0]["method"], "session/prompt");
        assert_eq!(lines[0]["id"], 4, "the next id survived");
        assert_eq!(lines[0]["params"]["prompt"][0]["text"], "second");
    }

    #[test]
    fn a_restored_session_answers_the_permission_request_by_its_own_id() {
        let agent = Agent::busy();
        let mut restored = agent.round_trip();
        let entry = *restored.rpc.waiting().keys().next().expect("a request");
        let out = step(
            &mut restored,
            Input::Command(Command::Answer {
                entry,
                option: Some("reject".into()),
            }),
            agent.now,
        );
        assert_eq!(out.reply, Some(Ok(())));
        let lines = sent(&out.stdin);
        assert_eq!(lines[0]["id"], "p1");
        assert_eq!(lines[0]["result"]["outcome"]["optionId"], "reject");
    }

    #[test]
    fn a_restored_session_matches_the_prompts_response_and_sends_the_waiting_one() {
        let agent = Agent::busy();
        let mut restored = agent.round_trip();
        let mut original = agent.s.clone();
        let entry = *original.rpc.waiting().keys().next().expect("a request");
        let answer = || {
            Input::Command(Command::Answer {
                entry,
                option: Some("allow".into()),
            })
        };
        assert_eq!(
            step(&mut restored, answer(), agent.now),
            step(&mut original, answer(), agent.now)
        );
        // The rest of the line in progress, then the turn's end.
        let mut tail = b"date\",\"params\":{\"sessionId\":\"s1\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"!\"}}}}\n".to_vec();
        tail.extend(result(3, json!({"stopReason": "end_turn"})));
        let expected = step(&mut original, Input::Stdout(&tail), agent.now);
        let out = step(&mut restored, Input::Stdout(&tail), agent.now);
        assert_eq!(out, expected);
        assert_eq!(restored, original);
        assert_eq!(sent(&out.stdin)[0]["params"]["prompt"][0]["text"], "second");
        assert!(
            entries(&restored)
                .iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "!"))
        );
    }

    #[test]
    fn covers_counts_every_byte_fed_and_survives() {
        let agent = Agent::busy();
        let restored = agent.round_trip();
        assert!(agent.s.process.lines.covers() > 0);
        assert_eq!(restored.process.lines.covers(), agent.s.process.lines.covers());
    }

    #[test]
    fn a_partial_line_travels_as_raw_bytes_after_the_state() {
        let mut agent = Agent::ready();
        agent.feed(b"\xff\xfe not UTF-8");
        let bytes = encode(&agent.s).expect("it fits").bytes;
        assert!(bytes.ends_with(b"\xff\xfe not UTF-8"));
        assert_eq!(decode(&bytes, agent.now).expect("it reads"), agent.s);
    }

    #[test]
    fn an_overlong_or_resyncing_partial_round_trips_without_bytes() {
        for partial in [
            Partial::TooLong {
                len: 9_000_000,
                scan: Scan::new(),
            },
            Partial::Resyncing { len: 12 },
        ] {
            let mut agent = Agent::ready();
            agent.s.process.lines = Lines::restore(partial, 9_000_100);
            let bytes = encode(&agent.s).expect("it fits").bytes;
            assert_eq!(bytes[bytes.len() - 4..], [0, 0, 0, 0], "no line bytes follow");
            assert!(state_of(&bytes).1.is_empty());
            assert_eq!(decode(&bytes, agent.now).expect("it reads"), agent.s);
        }
    }

    /// `agents-bounds-no-silent-loss` task 3.1: an over-long line's scan
    /// round-trips wherever it stands, and the restored scan finishes the
    /// line as the first would have.
    #[test]
    fn an_overlong_lines_scan_round_trips_before_and_after_its_id() {
        let line: &[u8] = br#"{"jsonrpc":"2.0","method":"session/request_permission","params":{"t":"a\"\\b"},"id":"q\u00e9\"1"}"#;
        for cut in [0, 30, 60, 75, 78, line.len() - 4, line.len()] {
            let scan = Scan::of(&line[..cut]);
            let want = {
                let mut whole = scan.clone();
                whole.feed(&line[cut..]);
                whole.finish()
            };
            let mut agent = Agent::ready();
            agent.s.process.lines = Lines::restore(Partial::TooLong { len: 9 << 20, scan }, 9 << 20);
            let restored = decode(&encode(&agent.s).expect("it fits").bytes, agent.now).expect("it reads");
            assert_eq!(restored, agent.s, "cut at {cut}");
            let Partial::TooLong { scan, .. } = restored.process.lines.partial() else {
                panic!("not too long");
            };
            let mut scan = scan.clone();
            scan.feed(&line[cut..]);
            assert_eq!(scan.finish(), want, "cut at {cut}");
        }
        let gave_up = Scan::of(b"[");
        assert!(gave_up.parts().gave_up);
        let mut agent = Agent::ready();
        agent.s.process.lines = Lines::restore(Partial::TooLong { len: 9 << 20, scan: gave_up }, 9 << 20);
        assert_eq!(decode(&encode(&agent.s).expect("it fits").bytes, agent.now).expect("it reads"), agent.s);
    }

    #[test]
    fn an_unreadable_scan_is_unreadable_naming_it() {
        let mut agent = Agent::ready();
        let scan = Scan::of(br#"{"jsonrpc":"2.0","id":7"#);
        agent.s.process.lines = Lines::restore(Partial::TooLong { len: 9 << 20, scan }, 9 << 20);
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(decode(&rebuild(&state, &partial), agent.now).is_ok());
        for (name, bad) in [
            ("scan", Value::Null),
            ("id", json!("xyz")),
            ("id", json!("7")),
            ("method", json!("6d".repeat(crate::acp::scan::MAX_METHOD + 1))),
            ("at", json!("elsewhere")),
            ("depth", json!(-1)),
        ] {
            let mut state = state.clone();
            if name == "scan" {
                state["lines"]["scan"] = bad;
            } else {
                state["lines"]["scan"][name] = bad;
            }
            assert_eq!(
                decode(&rebuild(&state, &partial), agent.now),
                Err(Unreadable::Field { name: "scan" }),
                "{name}"
            );
        }
        let mut state = state;
        state["lines"].as_object_mut().map(|lines| lines.remove("scan"));
        assert_eq!(decode(&rebuild(&state, &partial), agent.now), Err(Unreadable::Field { name: "scan" }));
    }

    #[test]
    fn the_header_is_the_magic_and_format_2_then_a_base_record() {
        let bytes = encode(&Agent::new().s).expect("it fits").bytes;
        assert_eq!(&bytes[..4], b"BACP");
        assert_eq!(&bytes[4..6], &[0, 2]);
        assert_eq!(bytes[6], b'B');
        assert_eq!(&bytes[7..11], &[0, 0, 0, 0], "the base is record 0");
        let (state, partial) = state_of(&bytes);
        assert_eq!(state["acp"], 1);
        assert_eq!(state["phase"], json!({"phase": "spawning"}));
        assert!(partial.is_empty());
    }

    #[test]
    fn a_state_with_fields_it_doesnt_know_still_reads() {
        let agent = Agent::busy();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["later"] = json!({"added": true});
        let rebuilt = rebuild(&state, &partial);
        assert_eq!(decode(&rebuilt, agent.now).expect("it reads"), agent.s);
    }

    #[test]
    fn a_bad_line_run_keeps_its_count_and_writes_its_notice_a_second_after_adoption() {
        let mut agent = Agent::ready();
        agent.feed(b"hello\nworld\n");
        assert_eq!(agent.s.process.bad.map(|bad| bad.lines), Some(2));
        let later = agent.now + std::time::Duration::from_secs(60);
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/x", "0.4.0", PathStyle::Posix, later);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(
            adopted.session.process.bad,
            Some(BadRun {
                lines: 2,
                last: later
            })
        );
        assert_eq!(adopted.output.wake, Some(later + BAD_RUN_QUIET));
        let mut session = adopted.session;
        let out = step(&mut session, Input::Tick, later + BAD_RUN_QUIET);
        assert!(
            matches!(out.events.as_slice(), [Event::Added { entry: Entry::Notice { text, .. }, .. }]
            if text == "2 lines from the agent weren't ACP messages")
        );
    }

    // --- tool content (`agents-tool-content` decision 8) -----------------

    fn tool_update(meta: Value, content: Value) -> Vec<u8> {
        update(
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1",
            "content": content, "_meta": meta}),
        )
    }

    /// A session mid-turn with a diff, and an output whose last piece ended
    /// inside an escape sequence and a character.
    fn with_tool_content(stored: Option<&mut Stored>) -> Agent {
        let mut agent = Agent::ready();
        let mut seen = Vec::new();
        seen.push(agent.prompt("go"));
        seen.push(agent.feed(&update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Edit", "kind": "edit",
            "content": [{"type": "diff", "path": "/w/a", "oldText": "1\n2\n", "newText": "1\nb\n"},
                {"type": "terminal", "terminalId": "t1"}]}),
        )));
        seen.push(agent.feed(&tool_update(
            json!({"terminal_info": {"terminal_id": "t1", "cwd": "/w"},
                "terminal_output_delta": {"terminal_id": "t1", "data": "line\n\u{1b}[3"}}),
            Value::Null,
        )));
        // Data is a JSON string, so no character arrives cut; the escape
        // sequence is what stays held between pieces.
        seen.push(agent.feed(&tool_update(
            json!({"terminal_output_delta": {"terminal_id": "t1", "data": "1mbold"}}),
            Value::Null,
        )));
        if let Some(stored) = stored {
            for out in seen {
                stored.saw(out);
            }
        }
        agent
    }

    #[test]
    fn a_session_with_tool_content_round_trips_whole_and_as_segments() {
        let agent = with_tool_content(None);
        let open = agent.s.process.book.outputs.get("t1").expect("open");
        assert_eq!(open.filter.line, "bold");
        let decoded = agent.round_trip();
        assert_eq!(decoded, agent.s);
        // A sequence cut between two pieces, restored, is still removed.
        let mut agent = with_tool_content(None);
        agent.feed(&tool_update(
            json!({"terminal_output_delta": {"terminal_id": "t1", "data": "\u{1b}[3"}}),
            Value::Null,
        ));
        assert_eq!(agent.s.process.book.outputs["t1"].filter.mode, Mode::Csi);
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        assert_eq!(restored.s, agent.s);
        restored.feed(&tool_update(
            json!({"terminal_output_delta": {"terminal_id": "t1", "data": "2mtail\n"},
                "terminal_exit": {"terminal_id": "t1", "exit_code": 0}}),
            Value::Null,
        ));
        let Some(Entry::Tool { content, .. }) = entries(&restored.s).into_iter().nth(1) else {
            panic!("no tool");
        };
        assert!(
            matches!(&content[1], ToolItem::Output(output) if output.text == "line\nboldtail\n" && output.cwd.as_deref() == Some("/w")),
            "{content:?}"
        );
        // As a base and segments, the last one mid-sequence.
        let base = Agent::ready();
        let mut stored = Stored::whole(&base.s);
        let mut agent = with_tool_content(Some(&mut stored));
        stored.append(&agent.s);
        let out = agent.feed(&tool_update(
            json!({"terminal_output_delta": {"terminal_id": "t1", "data": " more\u{1b}]0;ti"}}),
            Value::Null,
        ));
        stored.saw(out);
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
    }

    #[test]
    fn tool_output_is_merged_per_item_within_its_limit_keeping_the_later_exit_and_folds_the_same() {
        let output = |id, item, text: &str, exit| Event::ToolOutput {
            id: EntryId(id),
            item,
            text: text.into(),
            exit,
        };
        let done = Some(Exit::Code { code: 0 });
        assert_eq!(
            merged(vec![
                output(1, 0, "a", None),
                output(1, 0, "b", done.clone()),
                output(1, 0, "c", None),
                output(1, 1, "x", None),
                output(1, 0, "d", None),
            ]),
            [
                output(1, 0, "ab", done.clone()),
                // Nothing follows an exit into its event.
                output(1, 0, "c", None),
                output(1, 1, "x", None),
                output(1, 0, "d", None),
            ]
        );
        let half = "y".repeat(ITEM_LIMIT / 2 + 1);
        assert_eq!(
            merged(vec![output(1, 0, &half, None), output(1, 0, &half, None)]).len(),
            2,
            "a merge never passes ITEM_LIMIT"
        );
        // Streamed output makes a segment of a few events folding the same.
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("go"));
        for n in 0..200 {
            stored.saw(agent.feed(&tool_update(
                json!({"terminal_output_delta": {"terminal_id": "t1", "data": format!("{n}\n")}}),
                Value::Null,
            )));
        }
        let unsaved = stored.unsaved.len();
        stored.append(&agent.s);
        let mut rest = &stored.bytes[PREFIX_LEN..];
        next_record(&mut rest).expect("a base");
        let segment = next_record(&mut rest)
            .expect("a record")
            .expect("a segment");
        let state: Value = serde_json::from_slice(segment.state).expect("JSON");
        let written = state["events"].as_array().expect("events").len();
        assert!(written < unsaved / 10, "{written} of {unsaved}");
        assert_eq!(stored.decode(agent.now), agent.s);
    }

    #[test]
    fn an_open_output_naming_no_output_item_is_unreadable() {
        let agent = with_tool_content(None);
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state["outputs"]["t1"].is_object(), "{state}");
        let mut no_entry = state.clone();
        no_entry["outputs"]["t1"]["entry"] = json!(99);
        let mut not_output = state.clone();
        // Item 0 is the diff.
        not_output["outputs"]["t1"]["item"] = json!(0);
        let mut user = state.clone();
        user["outputs"]["t1"]["entry"] = json!(1);
        user["outputs"]["t1"]["item"] = json!(1);
        for (bad, entry) in [(no_entry, 99), (not_output, 2), (user, 1)] {
            assert_eq!(
                decode(&rebuild(&bad, &partial), agent.now),
                Err(Unreadable::Entry {
                    name: "outputs",
                    entry: EntryId(entry)
                }),
                "{bad}"
            );
        }
        let mut bad_mode = state.clone();
        bad_mode["outputs"]["t1"]["mode"] = json!("teleport");
        let mut long_partial = state;
        long_partial["outputs"]["t1"]["partial"] = json!([1, 2, 3, 4]);
        for bad in [bad_mode, long_partial] {
            assert_eq!(
                decode(&rebuild(&bad, &partial), agent.now),
                Err(Unreadable::Field { name: "outputs" })
            );
        }
    }

    // --- commands and options (agents-commands) -------------------------

    /// Ready in `s1` with commands, and the options made from v1's modes
    /// (keys the reducer can't name) beside a config option.
    fn with_options() -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1,
            "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}}},
            "agentInfo": {"name": "fake", "version": "1.0"}}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1",
            "modes": {"currentModeId": "default", "availableModes": [
                {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]},
            "configOptions": [{"id": "fast", "name": "Fast", "type": "boolean", "currentValue": false}]})));
        agent.feed(&update(json!({"sessionUpdate": "available_commands_update",
            "availableCommands": [{"name": "compact", "description": "Compacts", "input": {"hint": "how"}}]})));
        assert_eq!(agent.s.transcript.options().len(), 2);
        agent
    }

    #[test]
    fn options_from_modes_round_trip_as_a_base_and_with_segments_and_a_set_out_is_dropped() {
        let mut agent = with_options();
        let restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        assert_eq!(restored.keys.len(), 2);
        assert_eq!(restored.modes.get("mode").map(String::as_str), Some("default"));
        // A restored session sets its options by their keys.
        let mut again = Agent::with(restored, agent.now);
        let out = again.step(Input::Command(Command::SetOption {
            option: "mode".into(),
            value: brindle_remote_protocol::client::OptionValue::Choice {
                value: "plan".into(),
            },
        }));
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(sent(&out.stdin)[0]["method"], "session/set_mode");
        // With segments: a mode change and new commands as events.
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(&update(
            json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}),
        )));
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "available_commands_update",
            "availableCommands": []}))));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert_eq!(decoded.modes.get("mode").map(String::as_str), Some("plan"));
        assert!(decoded.transcript.commands().is_empty());
        // A set out at an encode isn't kept; its id is.
        let out = agent.step(Input::Command(Command::SetOption {
            option: "fast".into(),
            value: brindle_remote_protocol::client::OptionValue::Toggle { on: true },
        }));
        assert_eq!(out.reply, Some(Ok(())));
        assert!(agent.s.rpc.setting());
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert!(!adopted.session.rpc.setting());
        assert_eq!(adopted.session.rpc.next_id(), agent.s.rpc.next_id());
        assert_eq!(adopted.session.transcript.options(), agent.s.transcript.options());
    }

    // --- lists in pages (agents-bounds-no-silent-loss, task 3.7) ---------

    /// `agent` offered 200 commands and a model option of 200 choices,
    /// each with a 1 KiB description: both lists in several pages, the
    /// model's choices continued with `more`.
    fn offer_long_lists(agent: &mut Agent) -> Vec<Output> {
        let commands: Vec<Value> = (0..200)
            .map(|n| json!({"name": format!("c{n}"), "description": "d".repeat(1024)}))
            .collect();
        let choices: Vec<Value> = (0..200)
            .map(|n| json!({"value": format!("m{n}"), "name": format!("M{n}"), "description": "d".repeat(1024)}))
            .collect();
        let commands = agent.feed(&update(json!({"sessionUpdate": "available_commands_update",
            "availableCommands": commands})));
        let options = agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "m0",
             "options": choices},
            {"id": "fast", "name": "Fast", "category": "speed", "type": "boolean", "currentValue": false}]})));
        let pages = |out: &Output, kind: &str| out.events.iter().filter(|event| event.kind() == kind).count();
        assert!(pages(&commands, "commands") > 1 && pages(&options, "options") > 1);
        assert!(options.events.iter().any(|event| matches!(event, Event::Options { more: Some(_), .. })));
        vec![commands, options]
    }

    #[test]
    fn paged_lists_round_trip_and_adopt_whole() {
        let mut agent = Agent::ready();
        offer_long_lists(&mut agent);
        assert_eq!(agent.s.transcript.commands().len(), 200);
        let restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.session.transcript.commands(), agent.s.transcript.commands());
        assert_eq!(adopted.session.transcript.options(), agent.s.transcript.options());
        assert!(!adopted.session.transcript.has_pending_list());
    }

    #[test]
    fn a_segment_after_a_new_paged_list_folds_onto_its_base() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        for out in offer_long_lists(&mut agent) {
            stored.saw(out);
        }
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert_eq!(decoded.transcript.commands().len(), 200);
    }

    #[test]
    fn a_checkpoints_one_page_lists_encode_and_read_as_before_paging() {
        let mut agent = with_options();
        agent.feed(&update(json!({"sessionUpdate": "available_commands_update",
            "availableCommands": [{"name": "compact", "description": "Free up context"}]})));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let text = String::from_utf8_lossy(&bytes);
        // A one-page list has no `page` and no `more`, so a dev checkpoint
        // written before paging holds the same bytes and reads unchanged.
        assert!(text.contains("\"event\":\"commands\"") && text.contains("\"event\":\"options\""));
        assert!(!text.contains("\"page\":") && !text.contains("\"more\":"), "{text}");
        assert_eq!(agent.round_trip(), agent.s);
    }

    // --- usage, the title capability and renames (agents-session-info) --

    /// Ready in `s1` with an agent that takes a title, its usage said.
    fn titled_with_usage() -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1,
            "agentCapabilities": {"loadSession": true,
                "sessionCapabilities": {"resume": {}, "title": {}}},
            "agentInfo": {"name": "fake", "version": "1.0"}}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": 29754, "size": 400000})));
        let conversation = agent.s.transcript.conversation().expect("a conversation");
        assert!(conversation.retitle);
        assert_eq!(conversation.usage.map(|u| (u.used, u.size)), Some((29754, 400000)));
        agent
    }

    #[test]
    fn usage_and_the_title_capability_round_trip_and_a_rename_out_is_dropped() {
        let mut agent = titled_with_usage();
        assert_eq!(agent.round_trip(), agent.s);
        // With segments: a new usage as an event.
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(&update(
            json!({"sessionUpdate": "usage_update", "used": 31000, "size": 400000}),
        )));
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        // Everything else the agent said of the session (decision 14), in
        // both: the time, the cost and the untyped keys, `_meta` included.
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "updatedAt": "2026-11-28T19:05:19.463Z", "pinned": true,
            "_meta": {"codex": {"threadStatus": {"type": "idle"}}}}))));
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "usage_update",
            "used": 31000, "size": 400000, "cost": {"amount": 0.25, "currency": "USD"},
            "_meta": {"_claude/model": "claude-sonnet-5-5"}}))));
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        assert_eq!(agent.round_trip(), agent.s);
        let details = &agent.s.transcript.conversation().expect("a conversation").details;
        assert_eq!(details.updated_at.as_deref(), Some("2026-11-28T19:05:19.463Z"));
        assert_eq!(details.cost.as_ref().map(|c| c.currency.as_str()), Some("USD"));
        assert_eq!(details.info.len(), 2);
        assert_eq!(details.usage.len(), 1);
        // A rename out at an encode isn't kept; its id is, so its late
        // answer is an unknown id.
        let out = agent.step(Input::Command(Command::SetTitle {
            title: "Build".into(),
        }));
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(crate::acp::reduce::Moment::BeforeRequest));
        assert!(agent.s.rpc.renaming());
        let id = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        let mut again = Agent::with(adopted.session, agent.now);
        assert!(!again.s.rpc.renaming());
        assert_eq!(again.s.rpc.next_id(), agent.s.rpc.next_id());
        assert_eq!(again.s.transcript.conversation(), agent.s.transcript.conversation());
        assert_eq!(again.feed(&result(id, json!({"title": "Build"}))).events, []);
        // The restored conversation still takes a rename.
        let out = again.step(Input::Command(Command::SetTitle {
            title: "Build".into(),
        }));
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(sent(&out.stdin)[0]["method"], "session/set_title");
    }

    /// OpenSpec change `agents-prompt-ghost-text-send-now`, decision 8:
    /// whether the agent takes steering is kept in a phase's greeting and in
    /// the log's ready state, so a core restart keeps it, and is left out of
    /// both when it doesn't.
    #[test]
    fn a_greeting_that_takes_steering_is_kept_in_its_phase_and_its_ready_state() {
        let start = |steering: bool| {
            let mut agent = Agent::new();
            agent.spawned();
            let mut answer = json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"},
                "authMethods": auth_methods()});
            if steering {
                answer["_meta"] = json!({"steering": {"supported": true}});
            }
            agent.feed(&result(1, answer));
            agent.feed(&auth_error(2, "Authentication required"));
            agent
        };
        let plain = start(false);
        let (state, _) = state_of(&encode(&plain.s).expect("it fits").bytes);
        assert!(state["phase"].get("steering").is_none());
        let mut agent = start(true);
        assert!(matches!(&agent.s.phase, Phase::LoginRequired(login) if login.greeting.steering));
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["steering"], true);
        assert_eq!(agent.round_trip(), agent.s);
        let mut bad = state.clone();
        bad["phase"]["steering"] = json!("yes");
        assert_eq!(decode(&rebuild(&bad, &partial), agent.now), Err(Unreadable::Field { name: "steering" }));
        // Ready, it is the log's.
        agent.step(Input::Authenticated);
        agent.feed(&result(3, json!({"sessionId": "s1"})));
        let steers = |session: &AgentSession| matches!(session.transcript().agent(), AgentState::Ready { steering: true, .. });
        assert!(steers(&agent.s), "{:?}", agent.s.transcript.agent());
        assert!(steers(&agent.round_trip()));
    }

    #[test]
    fn a_greeting_that_takes_a_title_is_kept_in_its_phase() {
        // A login needed at the start keeps the greeting in the phase.
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": {"title": {}}},
            "agentInfo": {"name": "fake", "version": "1.0"},
            "authMethods": auth_methods()}),
        ));
        agent.feed(&auth_error(2, "Authentication required"));
        assert!(matches!(&agent.s.phase, Phase::LoginRequired(login) if login.greeting.retitle));
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["retitle"], true);
        assert_eq!(agent.round_trip(), agent.s);
        let mut bad = state.clone();
        bad["phase"]["retitle"] = json!("yes");
        assert_eq!(
            decode(&rebuild(&bad, &partial), agent.now),
            Err(Unreadable::Field { name: "retitle" })
        );
    }

    /// OpenSpec change `agents-fast-start`, decision 5: a session
    /// checkpointed while `session/new` is out, with a prompt waiting in the
    /// slot and the opening stage, is adopted and answered: the prompt is
    /// sent once.
    #[test]
    fn a_waiting_prompt_and_the_opening_stage_survive_a_checkpoint_and_are_sent_once() {
        let mut agent = creating();
        assert_eq!(agent.prompt("early").reply, Some(Ok(())));
        assert_eq!(*agent.s.transcript.agent(), AgentState::starting_in(StartStage::Opening));
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        assert_eq!(restored.s, agent.s);
        assert!(matches!(restored.s.transcript.slot(), Slot::Waiting { text, .. } if text == "early"));
        let out = restored.feed(&result(2, json!({"sessionId": "s9"})));
        assert_eq!(*restored.s.transcript.slot(), Slot::Empty);
        let lines = sent(&out.stdin);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["method"], "session/prompt");
        assert_eq!(lines[0]["params"]["sessionId"], "s9");
    }

    /// A build before `agents-session-info` wrote no `retitle` in a
    /// greeting's phase: `creating()`'s base record, as it wrote it.
    #[test]
    fn a_checkpoint_from_before_titles_reads_with_no_title_capability() {
        // The pinned record's log holds the bare `starting` an older build
        // wrote (no stage): it reads as launching (OpenSpec change
        // `agents-fast-start`, decision 4). This build's own record of the
        // same session adds the stage, so the bytes differ by it alone.
        // With the member's slot and stream, which every record carries
        // since `agents-shared-process` (format 2, amended in place).
        let (mut state, partial) = state_of(&unhex(PINNED_CREATING));
        state["slot"] = Value::Null;
        state["stream"] = json!(0);
        let before = rebuild(&state, &partial);
        let session = decode(&before, Instant::now()).expect("it reads");
        assert_eq!(*session.transcript.agent(), AgentState::starting());
        assert_eq!(*creating().s.transcript.agent(), AgentState::starting_in(StartStage::Opening));
        let Phase::Creating { greeting, .. } = &session.phase else {
            panic!("{:?}", session.phase);
        };
        assert!(!greeting.retitle);
        assert_eq!(greeting.name.as_deref(), Some("fake"));
    }

    fn unhex(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
            .collect()
    }

    /// `creating()`'s base record: format 2, the greeting in the phase
    /// with its name, version and continuation and no `retitle`.
    const PINNED_CREATING: &str = concat!(
        "4241435000024200000000000002237b22616370223a312c22637764223a222f686f6d652f752f73",
        "7263222c2276657273696f6e223a22302e332e30222c227068617365223a7b227068617365223a22",
        "6372656174696e67222c226e616d65223a2266616b65222c2276657273696f6e223a22312e30222c",
        "22636f6e74696e756174696f6e223a22726573756d655f616e645f6c6f6164227d2c22727063223a",
        "7b226e6578745f6964223a332c226f7574676f696e67223a5b5b322c226e65775f73657373696f6e",
        "225d5d2c227065726d697373696f6e73223a5b5d7d2c2272756e223a6e756c6c2c22746f6f6c5f65",
        "706f6368223a312c226261645f6c696e6573223a302c226c696e6573223a7b227061727469616c22",
        "3a22636f6c6c656374696e67222c22636f76657273223a3332347d2c226d6574686f6473223a5b7b",
        "226964223a226f617574682d706572736f6e616c222c226e616d65223a224c6f6720696e20776974",
        "6820476f6f676c65222c226b696e64223a226167656e74227d2c7b226964223a22636c69222c226e",
        "616d65223a22434c49222c226b696e64223a227465726d696e616c222c2261726773223a5b222d2d",
        "6c6f67696e225d2c22656e76223a7b2241223a2231227d7d5d2c226c6f67223a5b7b226576656e74",
        "223a227475726e222c227374617465223a7b227475726e223a2269646c65227d7d2c7b226576656e",
        "74223a226167656e74222c227374617465223a7b226167656e74223a227374617274696e67227d7d",
        "5d7d00000000",
    );

    #[test]
    fn a_checkpoint_from_before_options_reads_with_both_lists_empty() {
        let agent = Agent::busy();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let (state, partial) = state_of(&bytes);
        assert!(state.get("option_keys").is_none() && state.get("modes").is_none());
        for restored in [decode(&bytes, agent.now), decode(&rebuild(&state, &partial), agent.now)] {
            let restored = restored.expect("it reads");
            assert!(restored.transcript.commands().is_empty());
            assert!(restored.transcript.options().is_empty());
            assert!(restored.keys.is_empty() && restored.modes.is_empty());
        }
        // Keys that aren't the held options' make it unreadable.
        let agent = with_options();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["option_keys"] = json!({"fast": {"config": "fast"}});
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field {
                name: "option_keys"
            })
        );
        state["option_keys"] = json!({"fast": "fast", "mode": "modes"});
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field {
                name: "option_keys"
            })
        );
        state["option_keys"] = json!({"fast": {"config": "fast"}, "mode": "modes"});
        state["modes"] = json!({"mode": 3});
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "modes" })
        );
    }

    // --- starting values (agents-option-defaults) -----------------------

    fn starting(option: &str, text: &str) -> StartingOption {
        StartingOption {
            option: option.into(),
            value: brindle_remote_protocol::client::StartingValue::Text { text: text.into() },
        }
    }

    /// `session/new` answered with a model select and v1's modes, the
    /// model's set (id 3) out and the mode's value left to set.
    fn applying() -> Agent {
        let mut agent = creating();
        agent.s.starting = vec![starting("mode", "plan"), starting("model", "sonnet")];
        let out = agent.feed(&result(2, json!({"sessionId": "s1",
            "modes": {"currentModeId": "default", "availableModes": [
                {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]},
            "configOptions": [{"id": "model", "name": "Model", "category": "model",
                "type": "select", "currentValue": "opus",
                "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}]})));
        assert_eq!(sent(&out.stdin)[0]["method"], "session/set_config_option");
        assert!(matches!(agent.s.phase, Phase::Applying { .. }));
        agent
    }

    #[test]
    fn an_applying_session_round_trips_with_its_values_left_and_its_set_out() {
        let agent = applying();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let (state, _) = state_of(&bytes);
        assert_eq!(state["phase"]["phase"], "applying");
        assert_eq!(state["phase"]["option"], "model");
        assert_eq!(state["phase"]["value"], json!({"kind": "choice", "value": "sonnet"}));
        assert_eq!(state["starting"], json!([{"option": "mode", "value": {"kind": "text", "text": "plan"}}]));
        assert!(state["rpc"]["outgoing"].to_string().contains("\"starting\""), "{state}");
        let restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        // Once ready, nothing is left to write.
        let mut agent = agent;
        agent.feed(&result(3, json!({})));
        agent.feed(&result(4, json!({})));
        assert!(matches!(agent.s.phase, Phase::Ready { .. }));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state.get("starting").is_none());
        assert_eq!(agent.round_trip(), agent.s);
    }

    #[test]
    fn an_adoption_mid_apply_reads_the_answer_afterwards_and_sets_the_next() {
        let agent = applying();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        let mut again = Agent::with(adopted.session, agent.now);
        let out = again.feed(&result(3, json!({"configOptions": [{"id": "model", "name": "Model",
            "category": "model", "type": "select", "currentValue": "sonnet",
            "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}]})));
        assert_eq!(sent(&out.stdin)[0]["method"], "session/set_mode");
        again.feed(&result(4, json!({})));
        assert!(matches!(again.s.phase, Phase::Ready { .. }));
        assert!(matches!(again.s.transcript.agent(), AgentState::Ready { .. }));
        // After a truncated tail the set's answer is lost: said, and the
        // mode set.
        let adopted = adopt(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(sent(&adopted.output.stdin)[0]["method"], "session/set_mode");
        assert!(entries(&adopted.session).iter().any(|entry| matches!(entry,
            Entry::Notice { text, .. } if text.ends_with("its answer was lost while the terminal server restarted"))));
    }

    /// `agents-air-background-work` task 3.8: the plan files round-trip,
    /// are left out when none, and a list the reducer wouldn't keep
    /// doesn't read.
    #[test]
    fn plan_files_round_trip_and_ones_the_reducer_wouldnt_keep_dont_read() {
        let mut agent = Agent::busy();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state.get("plan_files").is_none());
        agent.s.plan_files.push_back(("call_1".into(), "/plans/a.md".into()));
        agent.s.plan_files.push_back(("call_2".into(), r"C:\plans\b.md".into()));
        assert_eq!(agent.round_trip().plan_files, agent.s.plan_files);
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let too_many: Vec<Value> = (0..=MAX_PLAN_FILES).map(|n| json!([format!("c{n}"), "/p.md"])).collect();
        for bad in [json!([["c", "relative.md"]]), json!([["c", "/a.md"], ["c", "/b.md"]]), json!(too_many), json!({})] {
            let mut state = state.clone();
            state["plan_files"] = bad;
            assert_eq!(
                decode(&rebuild(&state, &partial), agent.now),
                Err(Unreadable::Field { name: "plan_files" })
            );
        }
    }

    #[test]
    fn a_state_without_starting_values_reads_with_none_and_bad_ones_dont_read() {
        let agent = Agent::busy();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state.get("starting").is_none());
        assert!(agent.round_trip().starting.is_empty());
        let agent = applying();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let good = state.clone();
        state["starting"] = json!([{"option": "mode", "value": {"kind": "number", "n": 1}}]);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "starting" })
        );
        // An applying phase with no set out would never be ready.
        let mut state = good.clone();
        state["rpc"]["outgoing"] = json!([]);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "phase" })
        );
        let mut state = good;
        state["phase"]["value"] = json!("sonnet");
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Field { name: "value" })
        );
    }

    // --- kept values (agents-option-restore) ----------------------------

    /// A start's answer in mode `mode` with the model at `model`.
    fn options_answer(mode: &str, model: &str) -> Value {
        json!({"modes": {"currentModeId": mode, "availableModes": [
                {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]},
            "configOptions": [{"id": "model", "name": "Model", "category": "model",
                "type": "select", "currentValue": model,
                "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}]})
    }

    /// A conversation moved to Plan and Sonnet, its agent exited and
    /// continued (`initialize` 3, `session/resume` 4) by one that forgot
    /// both: the model's set (id 5) out, the mode's left to set back.
    fn restoring() -> Agent {
        let mut agent = creating();
        let mut answer = options_answer("default", "opus");
        answer["sessionId"] = json!("s1");
        agent.feed(&result(2, answer));
        agent.feed(&update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})));
        agent.feed(&update(json!({"sessionUpdate": "config_option_update",
            "configOptions": options_answer("plan", "sonnet")["configOptions"].clone()})));
        agent.step(Input::Exited { code: Some(1), stderr: b"" });
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        agent.spawned();
        agent.feed(&result(3, json!({"protocolVersion": 1,
            "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}}}})));
        let out = agent.feed(&result(4, options_answer("default", "opus")));
        let set = &sent(&out.stdin)[0];
        assert_eq!((set["id"].clone(), set["params"]["value"].clone()), (json!(5), json!("sonnet")));
        assert!(matches!(agent.s.phase, Phase::Applying { applied: Applied::Restoring, .. }));
        agent
    }

    #[test]
    fn a_restoring_session_round_trips_with_its_kept_values_and_its_set_out() {
        let agent = restoring();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["phase"], "applying");
        assert_eq!(state["phase"]["restoring"], json!(true));
        assert_eq!(
            state["kept"],
            json!([
                {"id": "model", "name": "Model", "value": {"kind": "choice", "value": "sonnet"}, "shown": "Sonnet"},
                {"id": "mode", "name": "Mode", "value": {"kind": "choice", "value": "plan"}, "shown": "Plan"},
            ])
        );
        assert_eq!(
            state["restoring"],
            json!([{"id": "mode", "name": "Mode", "value": {"kind": "choice", "value": "plan"}, "shown": "Plan"}])
        );
        assert_eq!(agent.round_trip(), agent.s);
        // A starting phase writes no `restoring` (as before this change).
        let (state, _) = state_of(&encode(&applying().s).expect("it fits").bytes);
        assert!(state["phase"].get("restoring").is_none());
        assert!(state.get("kept").is_some() && state.get("restoring").is_none());
        // Once ready, only the kept values are left to write.
        let mut agent = agent;
        agent.feed(&result(5, json!({"configOptions": options_answer("plan", "sonnet")["configOptions"].clone()})));
        agent.feed(&result(6, json!({})));
        assert!(matches!(agent.s.phase, Phase::Ready { .. }));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state.get("restoring").is_none());
        assert_eq!(state["kept"].as_array().map(Vec::len), Some(2));
        assert_eq!(agent.round_trip(), agent.s);
    }

    #[test]
    fn an_adoption_mid_restore_reads_the_answer_afterwards_and_sets_the_next_back() {
        let agent = restoring();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        let mut again = Agent::with(adopted.session, agent.now);
        let out = again.feed(&result(5, json!({"configOptions": options_answer("plan", "sonnet")["configOptions"].clone()})));
        let set = &sent(&out.stdin)[0];
        assert_eq!((set["method"].clone(), set["params"]["modeId"].clone()), (json!("session/set_mode"), json!("plan")));
        again.feed(&result(6, json!({})));
        assert!(matches!(again.s.transcript.agent(), AgentState::Ready { .. }));
        // After a truncated tail the set's answer is lost: said, and the
        // mode set back.
        let adopted = adopt(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(sent(&adopted.output.stdin)[0]["method"], "session/set_mode");
    }

    /// `agents-brindle-instructions`, decision 4: whether starts carry
    /// Brindle's instructions, left out for an agent that doesn't take them.
    #[test]
    fn whether_starts_carry_instructions_round_trips() {
        let mut agent = Agent::ready();
        for (instructions, written) in [
            (Instructions::NotTaken, None),
            (Instructions::Carried, Some(json!("carried"))),
            (Instructions::LeftOut, Some(json!("left_out"))),
        ] {
            agent.s.instructions = instructions;
            let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
            assert_eq!(state.get("instructions"), written.as_ref());
            assert_eq!(agent.round_trip(), agent.s);
        }
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        for bad in [json!("shouted"), json!(true), json!(null)] {
            state["instructions"] = bad;
            assert_eq!(decode(&rebuild(&state, &partial), agent.now), Err(Unreadable::Field { name: "instructions" }));
        }
    }

    // agents-clear-rename 2.6: a clear under way.

    /// Ready in `s1` (offering `close`) in Plan and Sonnet, one turn, then
    /// cleared: `session/new` (id 4) out.
    fn clearing_agent() -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1,
            "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}, "close": {}}},
            "agentInfo": {"name": "fake", "version": "1.0"}})));
        let mut answer = options_answer("plan", "sonnet");
        answer["sessionId"] = json!("s1");
        agent.feed(&result(2, answer));
        agent.prompt("first");
        agent.feed(&chunk("Done."));
        agent.feed(&result(3, json!({"stopReason": "end_turn"})));
        assert_eq!(agent.step(Input::Command(Command::Clear)).reply, Some(Ok(())));
        assert!(matches!(agent.s.phase, Phase::Creating { clearing: Some(_), .. }));
        agent
    }

    #[test]
    fn a_clear_under_way_round_trips_in_each_of_its_phases() {
        // Creating: the old session, the values and the way.
        let mut agent = clearing_agent();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["clearing"]["old"], json!("s1"));
        assert_eq!(state["phase"]["clearing"]["via"], json!("session"));
        assert_eq!(state["phase"]["clearing"]["values"].as_array().map(Vec::len), Some(2));
        assert_eq!(state["closes"], json!(true));
        assert_eq!(agent.round_trip(), agent.s);
        // Applying: the session to close after.
        agent.feed(&result(4, {
            let mut answer = options_answer("default", "opus");
            answer["sessionId"] = json!("s2");
            answer
        }));
        assert!(matches!(agent.s.phase, Phase::Applying { applied: Applied::Clearing { close: Some(_) }, .. }));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["phase"]["clearing"], json!({"close": "s1"}));
        assert!(state["phase"].get("restoring").is_none());
        assert_eq!(agent.round_trip(), agent.s);
        // A clear waiting for a turn's end.
        let mut busy = Agent::busy();
        assert_eq!(busy.step(Input::Command(Command::Clear)).reply, Some(Ok(())));
        assert!(busy.s.pending_clear);
        let (state, _) = state_of(&encode(&busy.s).expect("it fits").bytes);
        assert_eq!(state["pending_clear"], json!(true));
        assert_eq!(busy.round_trip(), busy.s);
        // Left out when absent, so an older state reads with no clear.
        let (state, _) = state_of(&encode(&Agent::ready().s).expect("it fits").bytes);
        assert!(state.get("pending_clear").is_none() && state.get("closes").is_none());
    }

    #[test]
    fn a_bad_clear_doesnt_read() {
        let agent = clearing_agent();
        let (good, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let refused = |state: &Value, name: &'static str| {
            assert_eq!(decode(&rebuild(state, &partial), agent.now), Err(Unreadable::Field { name }), "{name}");
        };
        let mut state = good.clone();
        state["phase"]["clearing"]["via"] = json!("teleport");
        refused(&state, "clearing");
        let mut state = good.clone();
        state["phase"]["clearing"] = json!("s1");
        refused(&state, "clearing");
        let mut state = good;
        state["pending_clear"] = json!("yes");
        refused(&state, "pending_clear");
    }

    /// Adoption mid-clear: with the tail whole the answer is read
    /// afterwards and the clear finishes; with it truncated the clear
    /// didn't finish, and the agent goes on in the old conversation.
    #[test]
    fn an_adoption_mid_clear_finishes_it_or_says_it_didnt() {
        let agent = clearing_agent();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        let mut again = Agent::with(adopted.session, agent.now);
        again.feed(&result(4, json!({"sessionId": "s2"})));
        assert!(again.s.transcript.cleared_through().is_some());
        assert_eq!(again.s.transcript.conversation().map(|c| c.id.as_str()), Some("s2"));

        let adopted = adopt(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.session.phase, Phase::Ready { session: "s1".into() });
        assert_eq!(adopted.session.transcript.cleared_through(), None);
        let notices: Vec<String> = entries(&adopted.session)
            .into_iter()
            .filter_map(|entry| {
                if let brindle_transcript::Entry::Notice { text, .. } = entry { Some(text) } else { None }
            })
            .collect();
        assert!(notices.iter().any(|text| text.starts_with("the clear didn't finish")), "{notices:?}");
    }

    #[test]
    fn a_state_without_kept_values_reads_with_none_and_bad_ones_dont_read() {
        let agent = Agent::busy();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state.get("kept").is_none() && state.get("restoring").is_none());
        assert!(agent.round_trip().kept.is_empty());

        let agent = restoring();
        let (good, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let refused = |state: &Value, name: &'static str| {
            assert_eq!(decode(&rebuild(state, &partial), agent.now), Err(Unreadable::Field { name }), "{name}");
        };
        let mut state = good.clone();
        state["kept"] = json!([{"id": "model"}]);
        refused(&state, "kept");
        let mut state = good.clone();
        state["kept"] = json!({"model": "sonnet"});
        refused(&state, "kept");
        let mut state = good.clone();
        state["kept"] = Value::Array(vec![good["kept"][0].clone(); MAX_OPTIONS + 1]);
        refused(&state, "kept");
        let mut state = good.clone();
        state["phase"]["restoring"] = json!("yes");
        refused(&state, "restoring");
        // Values to set back outside a restore's applying phase.
        let mut state = good;
        state["phase"].as_object_mut().map(|phase| phase.remove("restoring"));
        refused(&state, "restoring");
    }

    // --- brought values (agents-option-restore-fresh) -------------------

    /// A `SPAWN_AGENT` continuing `s1` into a new session, bringing Plan
    /// and Sonnet, its agent initialized (id 1) and its `session/resume`
    /// (id 2) out.
    fn bringing() -> Agent {
        let brought = |id: &str, name: &str, value: &str, shown: &str| KeptValue {
            id: id.into(),
            name: name.into(),
            value: brindle_remote_protocol::client::OptionValue::Choice { value: value.into() },
            shown: shown.into(),
        };
        let mut agent = Agent::new();
        let conversation = match continuing(Log::Fresh) {
            Start::Continue { conversation, .. } => conversation,
            Start::New | Start::Choose | Start::Clear(_) => unreachable!("a continue"),
        };
        agent.s = AgentSession::continuing(conversation, "0.3.0".into(), PathStyle::Posix)
            .bringing("s1", vec![brought("mode", "Mode", "plan", "Plan"), brought("model", "Model", "sonnet", "Sonnet")]);
        agent.spawned();
        let out = agent.feed(&result(1, json!({"protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": {"resume": {}}}})));
        assert_eq!(sent(&out.stdin)[0]["method"], json!("session/resume"));
        agent
    }

    #[test]
    fn brought_values_round_trip_and_a_state_without_them_reads_as_before() {
        let agent = bringing();
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["brought"], json!("s1"));
        assert_eq!(state["kept"].as_array().map(Vec::len), Some(2));
        assert_eq!(agent.round_trip(), agent.s);
        // Left out when unset, as by a state written before this change.
        let (state, _) = state_of(&encode(&restoring().s).expect("it fits").bytes);
        assert!(state.get("brought").is_none());
        assert_eq!(restoring().round_trip().brought, None);
        // Not a text, or with nothing kept, it doesn't read.
        let (good, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let mut bad = good.clone();
        bad["brought"] = json!(7);
        assert_eq!(decode(&rebuild(&bad, &partial), agent.now), Err(Unreadable::Field { name: "brought" }));
        let mut bad = good;
        bad.as_object_mut().map(|state| state.remove("kept"));
        assert_eq!(decode(&rebuild(&bad, &partial), agent.now), Err(Unreadable::Field { name: "brought" }));
    }

    /// The `agent-sessions` delta's "Restart before the answer": a core
    /// restart adopts the brought values, and the agent's answer after it
    /// sets them back, said as brought.
    #[test]
    fn an_adoption_before_the_continues_answer_still_sets_the_brought_values_back() {
        let agent = bringing();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        let mut again = Agent::with(adopted.session, agent.now);
        let out = again.feed(&result(2, options_answer("default", "opus")));
        let set = &sent(&out.stdin)[0];
        assert_eq!((set["method"].clone(), set["params"]["value"].clone()), (json!("session/set_config_option"), json!("sonnet")));
        let out = again.feed(&result(3, json!({"configOptions": options_answer("default", "sonnet")["configOptions"].clone()})));
        assert_eq!(sent(&out.stdin)[0]["params"]["modeId"], json!("plan"));
        again.feed(&result(4, json!({})));
        assert!(matches!(again.s.transcript.agent(), AgentState::Ready { .. }));
        assert_eq!(again.s.brought, None);
        let notices: Vec<String> = entries(&again.s)
            .into_iter()
            .filter_map(|entry| if let Entry::Notice { text, .. } = entry { Some(text) } else { None })
            .collect();
        assert!(
            notices.contains(&"the conversation's Model was set back to Sonnet, as Brindle last had it".to_owned()),
            "{notices:?}"
        );
    }

    /// A Codex agent ready, its files read from `/home/u/.codex/sessions`
    /// (`agents-usage-codex`, decision 7).
    fn codex_agent() -> Agent {
        let mut agent = Agent::new();
        agent.s.set_files_home([(Source::Codex, "/home/u/.codex/sessions".to_owned())].into());
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1,
            "agentInfo": {"name": "@agentclientprotocol/codex-acp", "title": "Codex", "version": "2.13.0"}})));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    #[test]
    fn whose_files_are_read_and_where_round_trip() {
        let agent = codex_agent();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["files_source"], json!("codex"));
        assert_eq!(state["files_home"], json!({"codex": "/home/u/.codex/sessions"}));
        let back = agent.round_trip();
        assert_eq!(back, agent.s);
        assert_eq!(back.files_home(Source::Codex), FilesHome::Resolved(Some("/home/u/.codex/sessions")));
        // Left out when unset, so a state written before reads as an agent
        // whose files aren't read, from the core's own home.
        let ready = Agent::ready();
        let (state, _) = state_of(&encode(&ready.s).expect("it fits").bytes);
        assert!(state.get("files_source").is_none() && state.get("files_home").is_none());
        assert_eq!(ready.round_trip(), ready.s);
        assert_eq!(ready.round_trip().files_home(Source::Codex), FilesHome::Unresolved);
        // Resolved to none (a relative `CODEX_HOME`): kept as such, so a
        // new core reads nothing rather than its own home.
        let mut none = codex_agent();
        none.s.set_files_home(BTreeMap::new());
        let (state, _) = state_of(&encode(&none.s).expect("it fits").bytes);
        assert_eq!(state["files_home"], json!({}));
        assert_eq!(none.round_trip().files_home(Source::Codex), FilesHome::Resolved(None));
    }

    /// `agents-mcp-server`, decision 5: the starts, whether each was seen
    /// and judged, their last calls and answers, and what was said of a
    /// missing server, through the checkpoint. A state without them is off,
    /// and one past a bound doesn't read, its error without the token.
    #[test]
    fn the_tools_round_trip_and_bad_ones_do_not_read() {
        let mut agent = codex_agent();
        let (off, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(off.get("tools").is_none());
        assert_eq!(agent.round_trip().tools(), &Tools::Off);

        let start = |n: u8, seen: bool, calls: usize| ToolStart {
            token: ToolToken::new([n; 16]),
            server: "brindle-3f9c2a1b".into(),
            seen,
            judged: !seen,
            calls: LastCalls(
                (0..calls as u64)
                    .map(|n| Told {
                        call: u64::MAX - n,
                        files: vec![FileAnswer::Shown, FileAnswer::NotFound, FileAnswer::Network, FileAnswer::TooSlow],
                    })
                    .collect(),
            ),
        };
        for starts in [
            Starts::default(),
            Starts { now: Some(start(1, true, MAX_LAST_CALLS)), next: None, missing: Missing::No },
            Starts { now: Some(start(1, false, 0)), next: Some(start(2, true, 0)), missing: Missing::No },
            Starts { now: None, next: None, missing: Missing::Unsaid },
            Starts { now: None, next: None, missing: Missing::Said },
        ] {
            agent.s.tools = Tools::On(starts);
            assert_eq!(agent.round_trip(), agent.s);
        }

        agent.s.tools = Tools::On(Starts { now: Some(start(1, true, 1)), next: None, missing: Missing::No });
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let digits = "01".repeat(16);
        assert_eq!(
            state["tools"],
            json!({"now": {"token": digits, "server": "brindle-3f9c2a1b", "seen": true, "judged": false,
                "calls": [{"call": u64::MAX, "files": ["shown", "not_found", "network", "too_slow"]}]}})
        );
        let bad = |key: &str, value: Value| {
            let mut odd = state.clone();
            odd["tools"]["now"][key] = value;
            odd
        };
        let call = |files: Value| json!([{"call": 1, "files": files}]);
        for odd in [
            bad("token", json!("01")),
            bad("token", json!(format!("{digits}0"))),
            bad("token", json!(7)),
            bad("server", json!("b".repeat(MAX_SERVER_NAME + 1))),
            bad("seen", json!("yes")),
            bad("judged", Value::Null),
            bad("calls", json!({})),
            bad("calls", call(json!([]))),
            bad("calls", call(json!(["opened"]))),
            bad("calls", call(json!(vec!["shown"; MAX_SEND_FILES + 1]))),
            bad("calls", json!([{"call": -1, "files": ["shown"]}])),
            bad("calls", json!(vec![json!({"call": 1, "files": ["shown"]}); MAX_LAST_CALLS + 1])),
        ] {
            let refused = decode(&rebuild(&odd, &partial), agent.now).expect_err("it doesn't read");
            assert_eq!(refused, Unreadable::Field { name: "tools" }, "{}", odd["tools"]);
            assert!(!format!("{refused:?} {refused}").contains(&digits));
        }
        for whole in [json!(true), json!({"now": 1}), json!({"missing": "maybe"}), json!({"missing": 1})] {
            let mut odd = state.clone();
            odd["tools"] = whole;
            assert_eq!(decode(&rebuild(&odd, &partial), agent.now), Err(Unreadable::Field { name: "tools" }));
        }
    }

    /// `agents-mcp-server`, decision 8: the calls held as Brindle's own, in
    /// either log and each stage, through the checkpoint. A state without
    /// them has none; one past a bound, or naming a call no log has, doesn't
    /// read.
    #[test]
    fn the_held_calls_round_trip_and_bad_ones_do_not_read() {
        let mut agent = codex_agent();
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "kid", "name": "Kid", "task": "look"})));
        let kid = agent.s.transcript().children().last().expect("a subagent").thread;
        for (session, call) in [("s1", "own-1"), ("s1", "own-2"), ("kid", "own-1")] {
            agent.feed(&line(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
                "update": {"sessionUpdate": "tool_call", "toolCallId": call, "title": "t", "status": "pending"}}})));
        }
        let (none, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(none.get("own_calls").is_none());
        let held = |thread, call: &str, stage| OwnCall { thread, call: call.into(), server: "brindle-3f9c2a1b".into(), stage };
        let sent = Resent { caption: Some("Done\n\"now\"".into()), files: vec![SentPath::new("/p/a.png"), SentPath::new("~/b")] };
        agent.s.own_calls = OwnCalls(
            [
                held(Thread::Main, "own-1", OwnStage::Live { asked: false }),
                held(Thread::Child(kid), "own-1", OwnStage::Live { asked: true }),
                held(Thread::Main, "own-2", OwnStage::Replayed { sent: Some(sent) }),
            ]
            .into(),
        );
        assert_eq!(agent.round_trip(), agent.s);
        agent.s.own_calls.0[2].stage = OwnStage::Replayed { sent: None };
        assert_eq!(agent.round_trip(), agent.s);

        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(
            state["own_calls"],
            json!([
                {"call": "own-1", "server": "brindle-3f9c2a1b", "stage": "live"},
                {"call": "own-1", "server": "brindle-3f9c2a1b", "stage": "asked", "thread": kid.0},
                {"call": "own-2", "server": "brindle-3f9c2a1b", "stage": "replayed"},
            ])
        );
        let file = json!({"name": "a", "path": "a"});
        for (key, value) in [
            ("call", json!("own-9")),
            ("call", json!("own-2")),
            ("call", json!(7)),
            ("server", json!("b".repeat(MAX_SERVER_NAME + 1))),
            ("server", Value::Null),
            ("stage", json!("allowed")),
            ("thread", json!(99)),
            ("thread", json!(-1)),
            // A live call keeps no files, and a caption is one.
            ("files", json!([file])),
        ] {
            let mut odd = state.clone();
            odd["own_calls"][0][key] = value;
            assert_eq!(decode(&rebuild(&odd, &partial), agent.now), Err(Unreadable::Field { name: "own_calls" }), "{}", odd["own_calls"]);
        }
        for files in [json!([]), json!("a"), json!(vec![file; MAX_SENT_FILES + 1]), json!([{"name": "a", "path": "a".repeat(MAX_PATH + 1)}])] {
            let mut odd = state.clone();
            odd["own_calls"][2]["files"] = files;
            assert_eq!(decode(&rebuild(&odd, &partial), agent.now), Err(Unreadable::Field { name: "own_calls" }));
        }
        for whole in [json!({}), json!([1]), json!(vec![state["own_calls"][0].clone(); 2])] {
            let mut odd = state.clone();
            odd["own_calls"] = whole;
            assert_eq!(decode(&rebuild(&odd, &partial), agent.now), Err(Unreadable::Field { name: "own_calls" }));
        }
    }

    /// `agents-permission-rules`, decision 5: what was heard of the calls
    /// that run, in either log, through the checkpoint. A state from before
    /// it, or one that doesn't read, has none, which leaves every running
    /// call in doubt.
    #[test]
    fn the_heard_calls_round_trip_and_bad_ones_are_none() {
        let mut agent = codex_agent();
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "kid", "name": "Kid", "task": "look"})));
        let kid = agent.s.transcript().children().last().expect("a subagent").thread;
        for (session, call) in [("s1", "c-1"), ("s1", "c-2"), ("kid", "c-1")] {
            agent.feed(&line(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
                "update": {"sessionUpdate": "tool_call", "toolCallId": call, "title": "t", "status": "pending"}}})));
        }
        assert_eq!(agent.s.heard_calls.calls.len(), 3);
        assert_eq!(agent.round_trip(), agent.s);
        agent.s.heard_calls.calls[1].mcp = Some(("a \"b\"".into(), "c".into()));
        agent.s.heard_calls.calls[1].loose = true;
        agent.s.heard_calls.calls[2].doubt = true;
        agent.s.heard_calls.calls[2].asked = true;
        agent.s.heard_calls.calls[2].named = true;
        agent.s.heard_calls.calls[2].tool =agent.s.rpc.dialect().own_tool("Bash");
        for lost in [Lost::Unheard, Lost::Any, Lost::None] {
            agent.s.heard_calls.lost = lost;
            assert_eq!(agent.round_trip(), agent.s);
        }
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(
            state["heard_calls"],
            json!([
                {"call": "c-1"},
                {"call": "c-2", "mcp": ["a \"b\"", "c"], "loose": true},
                {"call": "c-1", "thread": kid.0, "tool": "Bash", "doubt": true, "asked": true, "named": true},
            ])
        );
        let read = |state: &Value| decode(&rebuild(state, &partial), agent.now).expect("it reads").heard_calls;
        let mut old = state.clone();
        old.as_object_mut().expect("an object").remove("heard_calls");
        assert_eq!(read(&old), HeardCalls::default());
        let lost = HeardCalls { lost: Lost::Any, ..HeardCalls::default() };
        old["heard_lost"] = json!("later");
        assert_eq!(read(&old), lost);
        for (key, value) in [
            ("call", json!(7)),
            ("call", json!("c".repeat(MAX_HEARD_ID + 1))),
            ("thread", json!(-1)),
            ("tool", json!("Later")),
            ("mcp", json!(["a"])),
            ("mcp", json!(["a", "b".repeat(MAX_HEARD_MCP)])),
            ("doubt", json!("yes")),
            ("asked", Value::Null),
        ] {
            let mut odd = state.clone();
            odd["heard_calls"][0][key] = value;
            assert_eq!(read(&odd), lost, "{}", odd["heard_calls"][0]);
        }
        for whole in [json!({}), json!([1]), json!(vec![state["heard_calls"][0].clone(); MAX_HEARD_CALLS + 1])] {
            let mut odd = state.clone();
            odd["heard_calls"] = whole;
            assert_eq!(read(&odd), lost);
        }
    }

    /// `agents-usage-ledger`, decision 4: the agent process's run, the
    /// agent's name and title, and a continue, through the checkpoint; a
    /// state without them reads with none, and bad ones don't read.
    #[test]
    fn the_usage_facts_round_trip() {
        let mut agent = codex_agent();
        agent.s.set_usage_run(RunId(7));
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["usage"], json!({"run": 7, "agent": "@agentclientprotocol/codex-acp", "title": "Codex"}));
        let back = agent.round_trip();
        assert_eq!(back, agent.s);
        assert_eq!(back.usage_run(), Some(RunId(7)));
        // A continue is kept as one.
        let mut continued = agent.s.clone();
        continued.usage.origin = Origin::Continued;
        let (state_continued, _) = state_of(&encode(&continued).expect("it fits").bytes);
        assert_eq!(state_continued["usage"]["continued"], json!(true));
        // A state written before: no run, an unnamed agent, a new
        // conversation.
        let mut before = state.clone();
        before.as_object_mut().map(|state| state.remove("usage"));
        let decoded = decode(&rebuild(&before, &partial), agent.now).expect("it reads");
        assert_eq!(decoded.usage, UsageFacts::default());
        assert_eq!(decoded.usage_run(), None);
        // Nothing set: left out.
        let mut bare = agent.s.clone();
        bare.usage = UsageFacts::default();
        let (state_bare, _) = state_of(&encode(&bare).expect("it fits").bytes);
        assert!(state_bare.get("usage").is_none());
        // How the profile says its agent is paid for, with the login its
        // process reported and the conversation's total, which are the
        // conversation's (`agents-billing-plan`, decision 9).
        for (setting, word) in [(BillingSetting::Subscription, "subscription"), (BillingSetting::Api, "api")] {
            let mut billed = agent.s.clone();
            billed.set_billing(setting);
            let (state_billed, _) = state_of(&encode(&billed).expect("it fits").bytes);
            assert_eq!(state_billed["usage"]["billing"], json!(word));
            let decoded = decode(&rebuild(&state_billed, &partial), agent.now).expect("it reads");
            assert_eq!(decoded.billing(), setting);
        }
        let login = brindle_transcript::Login { kind: brindle_transcript::AccountKind::ApiKey, plan: None, label: Some("OpenAI API key".into()) };
        agent.step(Input::Login(&login));
        let spent = vec![brindle_transcript::SpentCost {
            billing: brindle_transcript::Billing::Billed,
            currency: "USD".into(),
            nano: brindle_transcript::Nano::new(420_000_000),
        }];
        agent.step(Input::Spent(spent.clone()));
        let back = agent.round_trip();
        assert_eq!(back, agent.s);
        let details = back.transcript().conversation().map(|conversation| conversation.details.clone()).expect("a conversation");
        assert_eq!((details.login, details.spent), (Some(login), spent));
        for bad in [json!({"billing": "free"}), json!({"billing": 1}), json!(7), json!({"run": -1}), json!({"run": "7"}), json!({"agent": 3}),
            json!({"title": "x".repeat(MAX_TEXT + 1)}), json!({"continued": "yes"})] {
            let mut odd = state.clone();
            odd["usage"] = bad.clone();
            assert_eq!(decode(&rebuild(&odd, &partial), agent.now), Err(Unreadable::Field { name: "usage" }), "{bad}");
        }
    }

    /// `agents-billing-plan`, spec "An account with an email": a session's
    /// checkpoint holds the login its agent sent, and nothing of who is
    /// behind the account.
    #[test]
    fn a_checkpoint_holds_the_login_and_never_who_is_behind_it() {
        const STATUSES: [&str; 2] = [
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-auth-status-old.json"),
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-auth-status.json"),
        ];
        for status in STATUSES {
            let account = ["user@example.invalid", "Example Org"];
            assert!(account.iter().all(|named| status.contains(named)), "the fixture names an account");
            // The session reads one that names it; its process's connection
            // reads the others, and hands it the login.
            let mut message: Value = serde_json::from_str(status).expect("the fixture");
            message["params"]["sessionId"] = json!("s1");
            let mut agent = Agent::ready();
            agent.feed(format!("{message}\n").as_bytes());
            let bytes = encode(&agent.s).expect("it fits").bytes;
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains("Claude Max"), "the login is there: {text}");
            for named in account {
                assert!(!text.contains(named), "the checkpoint holds {named}");
            }
        }
    }

    /// `agents-usage-copilot`, decision 3: Copilot's home is a key of the
    /// same map, and a Copilot agent its source.
    #[test]
    fn copilots_home_and_source_round_trip() {
        let mut agent = Agent::new();
        agent.s.set_files_home(
            [(Source::Codex, "/home/u/.codex/sessions".to_owned()), (Source::Copilot, "/home/u/.copilot".to_owned())].into(),
        );
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1,
            "agentInfo": {"name": "Copilot", "title": "Copilot", "version": "1.0.124"}})));
        agent.feed(&result(2, json!({"sessionId": "00000000-0000-4000-8000-000000000001"})));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["files_source"], json!("copilot"));
        assert_eq!(state["files_home"], json!({"codex": "/home/u/.codex/sessions", "copilot": "/home/u/.copilot"}));
        let back = agent.round_trip();
        assert_eq!(back, agent.s);
        assert_eq!(back.files_home(Source::Copilot), FilesHome::Resolved(Some("/home/u/.copilot")));
    }

    #[test]
    fn a_source_a_newer_core_wrote_reads_as_none_and_a_bad_one_doesnt_read() {
        let agent = codex_agent();
        let (good, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let mut state = good.clone();
        state["files_source"] = json!("gemini");
        state["files_home"] = json!({"codex": "/c", "gemini": "/g"});
        let decoded = decode(&rebuild(&state, &partial), agent.now).expect("it reads");
        assert_eq!(decoded.files_source, None);
        assert_eq!(decoded.files_home, Some([(Source::Codex, "/c".to_owned())].into()));
        let refused = |state: &Value, name: &'static str| {
            assert_eq!(decode(&rebuild(state, &partial), agent.now), Err(Unreadable::Field { name }), "{name}");
        };
        let mut state = good.clone();
        state["files_source"] = json!(7);
        refused(&state, "files_source");
        let mut state = good.clone();
        state["files_home"] = json!(["/c"]);
        refused(&state, "files_home");
        let mut state = good.clone();
        state["files_home"] = json!({"codex": 7});
        refused(&state, "files_home");
        let mut state = good;
        state["files_home"] = json!({"codex": "x".repeat(MAX_PATH + 1)});
        refused(&state, "files_home");
    }
}
