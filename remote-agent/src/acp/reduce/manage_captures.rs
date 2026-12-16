//! The session-management captures R1–R4 and R6 (OpenSpec change
//! `agents-air-session-management`, "Capture results") replayed through
//! the reducer: the capture's prompts, rewinds, forks, lists, archives and
//! renames sent as the client's commands, a request Brindle refuses before
//! sending (the busy captures' mid-turn rewind, a rewind of a cursor no
//! entry holds) skipped with its answer, and the agent's lines fed.

use brindle_remote_protocol::serde_json::{self, Value};
use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::{Continuation, Conversation, Entry, EntryId, PointUse, TurnState};

use super::harness::*;
use super::rewind::REWOUND;
use super::*;

macro_rules! capture {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../../../tests/fixtures/acp/", $name, ".log")) as &[u8])
    };
}

const CAPTURES: [(&str, &[u8]); 33] = [
    capture!("claude-agent-acp-0.117.1-air-cursors"),
    capture!("claude-agent-acp-0.117.1-air-cursors-load"),
    capture!("claude-agent-acp-0.117.1-air-cursors-nocursors"),
    capture!("claude-agent-acp-0.117.1-air-cursors-nocursors-load"),
    capture!("codex-acp-2.14.0-air-cursors"),
    capture!("codex-acp-2.14.0-air-cursors-load"),
    capture!("claude-agent-acp-0.117.1-air-rewind"),
    capture!("claude-agent-acp-0.117.1-air-rewind-busy"),
    capture!("claude-agent-acp-0.117.1-air-rewind-background"),
    capture!("claude-agent-acp-0.117.1-air-rewind-compaction"),
    capture!("codex-acp-2.14.0-air-rewind"),
    capture!("codex-acp-2.14.0-air-rewind-busy"),
    capture!("codex-acp-2.14.0-air-rewind-background"),
    capture!("claude-agent-acp-0.117.1-air-fork"),
    capture!("claude-agent-acp-0.117.1-air-fork-load-1"),
    capture!("claude-agent-acp-0.117.1-air-fork-load-2"),
    capture!("codex-acp-2.14.0-air-fork"),
    capture!("codex-acp-2.14.0-air-fork-load-1"),
    capture!("codex-acp-2.14.0-air-fork-load-2"),
    capture!("antigravity-1.5.27-air-fork"),
    capture!("antigravity-1.5.27-air-fork-load-1"),
    capture!("antigravity-1.5.27-air-fork-load-2"),
    capture!("copilot-1.0.124-air-fork"),
    capture!("claude-agent-acp-0.117.1-air-index-setup"),
    capture!("claude-agent-acp-0.117.1-air-index"),
    capture!("claude-agent-acp-0.117.1-air-index-running"),
    capture!("claude-agent-acp-0.117.1-air-index-load-archived"),
    capture!("codex-acp-2.14.0-air-index-setup"),
    capture!("codex-acp-2.14.0-air-index"),
    capture!("codex-acp-2.14.0-air-index-running"),
    capture!("codex-acp-2.14.0-air-index-load-archived"),
    capture!("antigravity-1.5.27-air-others"),
    capture!("copilot-1.0.124-air-others"),
];

fn capture(name: &str) -> &'static [u8] {
    CAPTURES.iter().find(|(own, _)| *own == name).map(|(_, log)| *log).expect("a capture")
}

/// What a replay left: the agent, every client request's answer the
/// reducer gave (`Output::managed` and `Output::listed`), and the
/// requests skipped.
struct Replayed {
    agent: Agent,
    managed: Vec<Managed>,
    listed: Vec<ListAnswer>,
    skipped: Vec<String>,
}

fn sent_lines(log: &[u8]) -> impl Iterator<Item = Value> + '_ {
    log.split(|b| *b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter_map(|line| line.strip_prefix(b"c>a\t"))
        .map(|line| serde_json::from_slice::<Value>(line).expect("a client line"))
}

/// The session a capture starts: a load's conversation (a fresh log), a
/// choosing session when it lists first, else a new one; in the capture's
/// Windows directory.
fn start(log: &[u8]) -> Agent {
    let first = sent_lines(log).find(|line| line["method"] != "initialize");
    let method = first.as_ref().and_then(|line| line["method"].as_str()).unwrap_or("session/new").to_owned();
    let cwd = first
        .as_ref()
        .and_then(|line| line["params"]["cwd"].as_str())
        .unwrap_or(r"C:\scratch")
        .to_owned();
    let mut agent = Agent::in_dir(&cwd);
    let version = || "0.3.0".to_owned();
    agent.s = match method.as_str() {
        "session/load" => {
            let id = first.as_ref().and_then(|line| line["params"]["sessionId"].as_str()).expect("an id");
            let conversation = Conversation {
                id: id.to_owned(),
                cwd: cwd.clone(),
                ..conversation_s1(Continuation::ResumeAndLoad)
            };
            AgentSession::continuing(conversation, version(), PathStyle::Windows)
        }
        "session/list" => AgentSession::choosing(cwd, version(), PathStyle::Windows),
        _ => AgentSession::new(cwd, version(), PathStyle::Windows),
    };
    agent.step(Input::Spawned);
    agent
}

/// The user entry whose point is cursor `cursor`, if one is.
fn pointed_at(agent: &Agent, cursor: &str) -> Option<EntryId> {
    agent.s.transcript.entries().find_map(|(id, entry)| match entry {
        Entry::User { point: Some(point), .. } if point.cursor == cursor => Some(id),
        _ => None,
    })
}

/// The id of the request `out` wrote, if it wrote one.
fn written_id(out: &Output) -> Option<u64> {
    out.stdin
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find_map(|line| line["id"].as_u64())
}

fn replay(log: &[u8]) -> Replayed {
    let mut agent = start(log);
    let (mut managed, mut listed) = (Vec::new(), Vec::new());
    let mut ours: Vec<(Value, u64)> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    let mut skipped_methods = Vec::new();
    let mut req: RequestId = 100;
    for line in log.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(sent) = line.strip_prefix(b"c>a\t") {
            let sent: Value = serde_json::from_slice(sent).expect("a client line");
            let id = sent["id"].clone();
            let params = &sent["params"];
            let method = sent["method"].as_str().expect("the captures answer no agent request");
            req += 1;
            // The core's own requests, written by the step before; a later
            // `session/new` is a clear on the running agent.
            let ready = matches!(agent.s.phase(), Phase::Ready { .. });
            if matches!(method, "initialize" | "session/load") || (method == "session/new" && !ready) {
                ours.push((id, agent.last(method)["id"].as_u64().expect("an id")));
                continue;
            }
            let out = match method {
                "session/new" => Some(agent.cmd(Command::Clear)),
                "session/prompt" => {
                    let text = params["prompt"][0]["text"].as_str().expect("text");
                    Some(agent.prompt(text))
                }
                "_session/rewind" => {
                    let cursor = params["cursorId"].as_str().expect("a cursor");
                    pointed_at(&agent, cursor).map(|entry| agent.cmd(Command::Rewind { req, entry }))
                }
                "session/fork" => match params["cursorId"].as_str() {
                    None => Some(agent.cmd(Command::Fork { req, entry: None })),
                    Some(cursor) => pointed_at(&agent, cursor)
                        .map(|entry| agent.cmd(Command::Fork { req, entry: Some(entry) })),
                },
                "session/list" => {
                    let archived = params["_meta"]["jetbrains"]["air"]["list"]["archived"] == "archived";
                    // The client passes Brindle's cursor, which wraps the
                    // agent's (`agents-bounds-no-silent-loss`, decision 10).
                    let cursor = params["cursor"]
                        .as_str()
                        .map(|agent| ListCursor { agent: Some(agent.to_owned()), skip: 0 }.encode());
                    Some(agent.cmd(Command::List { req, cursor, archived }))
                }
                "_session/archive" | "_session/unarchive" => Some(agent.cmd(Command::Archive {
                    req,
                    conversation: params["sessionId"].as_str().expect("an id").to_owned(),
                    archived: method == "_session/archive",
                })),
                "_session/rename" => Some(agent.cmd(Command::Rename {
                    req,
                    conversation: params["sessionId"].as_str().expect("an id").to_owned(),
                    title: params["title"].as_str().expect("a title").to_owned(),
                })),
                // The reducer closes a fork's session on its own.
                "session/close" => {
                    let session = &params["sessionId"];
                    let own = agent
                        .sent
                        .iter()
                        .rev()
                        .find(|line| line["method"] == "session/close" && line["params"]["sessionId"] == *session);
                    match own.and_then(|line| line["id"].as_u64()) {
                        Some(own) => ours.push((id, own)),
                        None => {
                            skipped.push(id);
                            skipped_methods.push(method.to_owned());
                        }
                    }
                    continue;
                }
                other => panic!("a request the replay doesn't send: {other}"),
            };
            let own = match out {
                // Refused before it was sent: no entry holds the cursor.
                None => None,
                Some(out) => {
                    managed.extend(out.managed.iter().cloned());
                    listed.extend(out.listed.iter().cloned());
                    match out.reply {
                        Some(Ok(())) => written_id(&out).or_else(|| (method == "session/new").then(|| agent.last(method)["id"].as_u64().expect("an id"))),
                        Some(Err(_)) | None => None,
                    }
                }
            };
            match own {
                Some(own) => ours.push((id, own)),
                None => {
                    skipped.push(id);
                    skipped_methods.push(method.to_owned());
                }
            }
        } else if let Some(from_agent) = line.strip_prefix(b"a>c\t") {
            let mut bytes = from_agent.to_vec();
            if let Ok(mut message) = serde_json::from_slice::<Value>(from_agent)
                && message.get("method").is_none()
                && let Some(id) = message.get("id").cloned()
            {
                if skipped.contains(&id) {
                    continue;
                }
                if let Some((_, own)) = ours.iter().find(|(captured, _)| *captured == id) {
                    message["id"] = Value::from(*own);
                }
                bytes = message.to_string().into_bytes();
            }
            bytes.push(b'\n');
            let out = agent.step(Input::Stdout(&bytes));
            managed.extend(out.managed);
            listed.extend(out.listed);
        }
    }
    Replayed {
        agent,
        managed,
        listed,
        skipped: skipped_methods,
    }
}

fn user_points(agent: &Agent) -> Vec<(String, Option<PointUse>)> {
    agent
        .s
        .transcript
        .entries()
        .filter_map(|(_, entry)| match entry {
            Entry::User { text, point, .. } => Some((text.clone(), point.as_ref().map(|point| point.uses))),
            _ => None,
        })
        .collect()
}

fn failures(agent: &Agent) -> usize {
    agent.entries().iter().filter(|entry| matches!(entry, Entry::Failure(_))).count()
}

/// Task 3.8: every capture replays with no fault, its client's fold
/// agreeing; each session is ready (or choosing, for the index's lists)
/// with no turn running, but Codex's archived load, which is refused.
#[test]
fn every_session_management_capture_replays() {
    for (name, log) in CAPTURES {
        let Replayed { agent, .. } = replay(log);
        let refused = name == "codex-acp-2.14.0-air-index-load-archived";
        let settled = match agent.s.phase() {
            Phase::Ready { .. } | Phase::Choosing { .. } => !refused,
            Phase::Exited | Phase::Refused => refused,
            _ => name.starts_with("copilot-1.0.124-air-fork"),
        };
        assert!(settled, "{name}: {:?}", agent.s.phase());
        assert!(!matches!(agent.turn_state(), TurnState::Working | TurnState::Blocked), "{name}");
        assert_eq!(failures(&agent), 0, "{name}");
    }
}

/// R1 live: every prompt but the first gets its point, fork and rewind;
/// the end cursors are ignored. Without the client capability, none.
#[test]
fn r1s_live_prompts_but_the_first_get_their_points() {
    use PointUse::ForkAndRewind as Both;
    for name in ["claude-agent-acp-0.117.1-air-cursors", "codex-acp-2.14.0-air-cursors"] {
        let points = user_points(&replay(capture(name)).agent);
        assert!(points.len() >= 2, "{name}: {points:?}");
        assert_eq!(points[0].1, None, "{name}: the first prompt has no cursor");
        assert!(points[1..].iter().all(|(_, uses)| *uses == Some(Both)), "{name}: {points:?}");
    }
    let points = user_points(&replay(capture("claude-agent-acp-0.117.1-air-cursors-nocursors")).agent);
    assert!(points.iter().all(|(_, uses)| uses.is_none()), "{points:?}");
}

/// R1 replay: a shown load places each `before:` cursor on its replayed
/// user message, and the end cursor is ignored.
#[test]
fn r1s_shown_replays_place_the_replayed_cursors() {
    for name in ["claude-agent-acp-0.117.1-air-cursors-load", "codex-acp-2.14.0-air-cursors-load"] {
        let points = user_points(&replay(capture(name)).agent);
        assert!(points.len() >= 2, "{name}: {points:?}");
        assert_eq!(points[0].1, None, "{name}");
        assert!(points[1..].iter().all(|(_, uses)| uses.is_some_and(PointUse::rewinds)), "{name}: {points:?}");
    }
}

/// R2: the rewind cuts "Say three" with its notice and answers `OK`; the
/// prompt after it gets its point (anchored after the last agent message
/// before the cut); a made-up and a cut cursor are never sent, since no
/// entry holds them.
#[test]
fn r2s_rewind_cuts_and_the_next_prompt_gets_its_point() {
    for name in ["claude-agent-acp-0.117.1-air-rewind", "codex-acp-2.14.0-air-rewind"] {
        let Replayed { agent, managed, skipped, .. } = replay(capture(name));
        let points = user_points(&agent);
        let texts: Vec<&str> = points.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(texts, ["Say one", "Say two", "Say four"], "{name}");
        assert_eq!(points[2].1, Some(PointUse::ForkAndRewind), "{name}");
        assert!(agent.notices().iter().any(|notice| notice == REWOUND), "{name}");
        assert_eq!(managed.iter().map(|m| &m.result).collect::<Vec<_>>(), [&Ok(Settled::Done)], "{name}");
        assert_eq!(skipped, ["_session/rewind", "_session/rewind"], "{name}");
    }
}

/// R2's refusals: busy never goes (a turn runs, so Brindle refuses it),
/// backgroundWork and beforeCompaction come back in words and cut nothing.
#[test]
fn r2s_refusals_cut_nothing() {
    for name in ["claude-agent-acp-0.117.1-air-rewind-busy", "codex-acp-2.14.0-air-rewind-busy"] {
        let Replayed { managed, skipped, .. } = replay(capture(name));
        assert_eq!(skipped, ["_session/rewind"], "{name}");
        assert!(managed.is_empty(), "{name}");
    }
    let words = [
        ("claude-agent-acp-0.117.1-air-rewind-background", "background work is running, and rewinding would stop it"),
        ("codex-acp-2.14.0-air-rewind-background", "background work is running, and rewinding would stop it"),
        ("claude-agent-acp-0.117.1-air-rewind-compaction", "this message is before the conversation was compacted"),
    ];
    for (name, said) in words {
        let replayed = replay(capture(name));
        let before = replay_up_to(capture(name), "_session/rewind");
        assert_eq!(replayed.agent.entries(), before, "{name}: nothing cut");
        assert_eq!(
            replayed.managed.iter().map(|m| m.result.clone()).collect::<Vec<_>>(),
            [Err(said.to_owned())],
            "{name}"
        );
    }
}

/// The log a capture leaves just before its first `method` request.
fn replay_up_to(log: &[u8], method: &str) -> Vec<Entry> {
    let lines: Vec<&[u8]> = log.split(|b| *b == b'\n').collect();
    let at = lines
        .iter()
        .position(|line| {
            line.strip_prefix(b"c>a\t")
                .and_then(|line| serde_json::from_slice::<Value>(line).ok())
                .is_some_and(|line| line["method"] == method)
        })
        .expect("the request");
    replay(&lines[..at].join(&b'\n')).agent.entries()
}

/// R3: a whole fork and one at "Say two"'s cursor each answer with the new
/// conversation, closed on this agent; the source's log is as it was, the
/// fork's updates (another session id) not applied.
#[test]
fn r3s_forks_answer_and_leave_the_source_unchanged() {
    for name in ["claude-agent-acp-0.117.1-air-fork", "codex-acp-2.14.0-air-fork", "antigravity-1.5.27-air-fork"] {
        let log = capture(name);
        let Replayed { agent, managed, skipped, .. } = replay(log);
        let forked: Vec<&str> = managed
            .iter()
            .map(|m| match &m.result {
                Ok(Settled::Forked { id, .. }) => id.as_str(),
                other => panic!("{name}: {other:?}"),
            })
            .collect();
        let closed: Vec<String> = sent_lines(log)
            .filter(|line| line["method"] == "session/close")
            .map(|line| line["params"]["sessionId"].as_str().expect("an id").to_owned())
            .collect();
        // Antigravity offers no cursors: its second fork names none.
        assert_eq!(forked, closed, "{name}");
        assert!(skipped.is_empty(), "{name}: {skipped:?}");
        let texts: Vec<String> = user_points(&agent).into_iter().map(|(text, _)| text).collect();
        assert_eq!(texts, ["Say one", "Say two", "Say three"], "{name}");
        assert_eq!(agent.entries(), replay_up_to(log, "session/fork"), "{name}: the source as it was");
    }
}

/// R4: the index's pages of two, the archived list, the rows' facts, and
/// the archives and renames answered; Codex refuses a rename of an
/// archived conversation, and both refuse an unknown one.
#[test]
fn r4s_index_lists_and_tidies() {
    for name in ["claude-agent-acp-0.117.1-air-index", "codex-acp-2.14.0-air-index"] {
        let Replayed { listed, managed, skipped, .. } = replay(capture(name));
        assert!(skipped.is_empty(), "{name}: {skipped:?}");
        let pages: Vec<&super::list::Page> =
            listed.iter().map(|answer| answer.result.as_ref().expect("a page")).collect();
        assert!(pages.iter().all(|page| page.index), "{name}");
        assert_eq!(pages[0].conversations.len(), 2, "{name}");
        assert!(pages[0].next.is_some(), "{name}: a second page");
        assert!(pages[2].conversations.is_empty() && pages[2].next.is_none(), "{name}: none archived yet");
        assert!(pages[3].conversations.iter().all(|row| row.archived), "{name}: the archived list");
        assert!(!pages[3].conversations.is_empty(), "{name}");
        let results: Vec<Result<(), String>> = managed.iter().map(|m| m.result.clone().map(|_| ())).collect();
        let rename_archived = if name.starts_with("codex") {
            Err(super::rename::ARCHIVED_RENAME.to_owned())
        } else {
            Ok(())
        };
        assert_eq!(
            results,
            [
                Ok(()),
                Ok(()),
                rename_archived,
                Ok(()),
                Err("Session not found: 00000000-0000-4000-8000-000000000000".to_owned())
            ],
            "{name}"
        );
    }
    // Codex's rows carry no state; Claude's do.
    let rows = |name| {
        replay(capture(name)).listed[0].result.as_ref().expect("a page").conversations.clone()
    };
    assert!(rows("codex-acp-2.14.0-air-index").iter().all(|row| row.state.is_none()));
    assert!(rows("claude-agent-acp-0.117.1-air-index").iter().all(|row| row.state.is_some()));
}

/// R4: Codex refuses to load an archived conversation, in its details'
/// words; Claude loads it.
#[test]
fn r4s_archived_load_is_refused_in_codexs_words() {
    let agent = replay(capture("codex-acp-2.14.0-air-index-load-archived")).agent;
    let AgentState::Failed { message } = agent.agent_state() else {
        panic!("{:?}", agent.agent_state());
    };
    assert!(message.starts_with("the agent couldn't continue the conversation: Internal error: session "), "{message}");
    assert!(message.contains("is archived"), "{message}");
    let agent = replay(capture("claude-agent-acp-0.117.1-air-index-load-archived")).agent;
    assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
}

/// R6: Copilot and Antigravity start, answer and list with the
/// declaration, and send no cursor.
#[test]
fn r6s_other_agents_start_answer_and_list() {
    for name in ["antigravity-1.5.27-air-others", "copilot-1.0.124-air-others"] {
        let Replayed { agent, listed, .. } = replay(capture(name));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{name}");
        assert!(user_points(&agent).iter().all(|(_, uses)| uses.is_none()), "{name}");
        let page = listed[0].result.as_ref().expect("a page");
        assert!(!page.index, "{name}");
        assert_eq!(page.conversations.len(), 1, "{name}");
    }
}
