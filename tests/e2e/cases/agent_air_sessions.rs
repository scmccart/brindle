//! Managing an agent's conversations (OpenSpec change
//! `agents-air-session-management`): Rewind and Fork under a user message
//! and in their palettes, and the conversations palette's archived stage
//! and row menu (gap G24). Played by the fake ACP agent declaring AIR's
//! index, archive, rename and rewind and offering `session/fork`, through
//! the real core. (The confirmation's focus, the restored draft, the fork's
//! question, the row menu on each stage and the refused archive of an open
//! row are `Workspace` tests in `src/workspace/window_tests/agents.rs`;
//! the requests and refusals are the helper's, in
//! `remote-agent/tests/agents/session_management.rs`.)

use std::path::Path;

use serde_json::json;

use super::agent::{Script, prompts_sent, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// `agentCapabilities` of an agent that resumes, lists, forks and closes
/// its conversations.
const MANAGES: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"list":{},"fork":{},"close":{}}}"#;

/// The AIR capabilities of an agent that manages its conversations, in its
/// `initialize` answer's own `_meta` (design decision 2).
const MANAGES_AIR: &str =
    r#"{"jetbrains":{"air":{"version":1,"capabilities":["sessionIndex","sessionArchive","sessionRename","sessionRewind"]}}}"#;

/// The user entry of the second prompt, `two`, which has a point: entry 1
/// is `one`, entry 2 its answer.
const TWO: u64 = 3;

/// The notice a rewind adds.
const REWOUND: &str = "Rewound the conversation. Files the removed turns changed weren't changed back.";

/// The `initialize` answer of an agent named `name` that manages its
/// conversations.
fn initialize_answer(name: &str) -> String {
    format!(
        r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"{name}","version":"1.0"}},"agentCapabilities":{MANAGES},"_meta":{MANAGES_AIR}}}"#
    )
}

/// An agent that records what it is sent in `received` and manages its
/// conversations; the case adds the rest.
fn declaring(received: &Path) -> Script {
    Script(vec![format!("record {}", received.display()), "expect initialize".into(), initialize_answer("Fake Agent")])
}

/// A `send` step of a `session/update` in `s1`.
fn update(update: serde_json::Value) -> String {
    format!("send {}", json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}))
}

/// A `send` step of an agent message chunk carrying message id `message`,
/// as both adapters send each chunk.
fn said_as(message: &str, text: &str) -> String {
    update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, "messageId": message}))
}

/// A `send` step of a `cursor_update` announcing cursor `id`, anchored
/// after agent message `message`, allowing fork, and rewind when `rewind`.
fn cursor_after(id: &str, message: &str, rewind: bool) -> String {
    let capabilities = if rewind { json!({"fork": {}, "rewind": {}}) } else { json!({"fork": {}}) };
    update(json!({"sessionUpdate": "cursor_update", "cursorId": id, "capabilities": capabilities,
                  "anchor": {"type": "agent_message", "messageId": message, "position": "after"}}))
}

/// The steps after `initialize` of an agent ready in `s1` that answers
/// prompts `one` and `two` with messages `m1` and `m2` as both adapters
/// do: each turn ends with an end cursor (fork only) after its message, and
/// the second prompt gets cursor `c2` (fork and rewind) after `m1`.
fn two_turns(script: Script) -> Script {
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said_as("m1", "One"))
        .step(cursor_after("e1", "m1", false))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(cursor_after("c2", "m1", true))
        .step(said_as("m2", "Two"))
        .step(cursor_after("e2", "m2", false))
        .step(stop("end_turn"))
}

/// A run of the `Fake` profile in `profile` that sends `one`, then `two`,
/// and waits for the second turn's end: the second message's Fork, drawn
/// only once no turn runs (its `--- hit` line, which a run with an element
/// step prints; the case adds one).
fn after_two_turns<'a>(ctx: &'a Ctx, label: &'static str, profile: &str) -> Run<'a> {
    Run::new(ctx, label)
        .config(profile)
        .agent("Fake")
        .first_prompt("one")
        .wait_for("agent \"One\"")
        .send("two")
        .key("enter")
        .wait_for("agent \"Two\"")
        .wait_for_dump(&format!("hit 1/fork:{TWO} "))
}

/// The messages the agent was sent, as `(method, params)`, in order.
fn received(path: &Path) -> Result<Vec<(String, serde_json::Value)>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    text.lines()
        .map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
            Ok((value["method"].as_str().unwrap_or_default().to_string(), value["params"].clone()))
        })
        .collect()
}

/// The params of the `n`th message `method` the agent was sent.
fn sent(path: &Path, method: &str, n: usize) -> Result<serde_json::Value> {
    let seen = received(path)?;
    let found = seen.iter().filter(|(name, _)| name == method).nth(n).map(|(_, params)| params.clone());
    found.ok_or_else(|| format!("no {method} #{n} in {:?}", seen.iter().map(|(name, _)| name).collect::<Vec<_>>()))
}

/// The methods the agent was sent, in order.
fn methods(path: &Path) -> Result<Vec<String>> {
    Ok(received(path)?.into_iter().map(|(method, _)| method).collect())
}

/// `agent-rewind`: a press on the second message's Rewind opens the
/// confirmation; Rewind in it sends `_session/rewind` at its cursor, the
/// zone drops the message and its answer and adds the notice, and the
/// message's text comes back into the empty input, where enter sends it
/// again.
pub fn rewind(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let profile = two_turns(declaring(&record))
        .step("expect _session/rewind")
        .step(r#"respond {"rewound":true}"#)
        .step("expect session/prompt")
        .step(cursor_after("c3", "m1", true))
        .step(said_as("m3", "Two again"))
        .step(stop("end_turn"))
        // Each launch's agent is its own (`agents-shared-process`, task 6.3).
        .alone_profile(ctx, "rewind")?;
    let asks = after_two_turns(ctx, "asks", &profile)
        .click_element(&format!("rewind:{TWO}"))
        .dump_when(&format!("confirm rewind target=zone:1 entry={TWO}"))
        .dump_when("focus confirm stop=cancel")
        .dump_at(20.0)
        .run()?;
    waited(&asks)?;
    ensure!(asks.dump.focus_stop.as_deref() == Some("cancel"), "Cancel has focus: {:?}", asks.dump.focus_stop);
    ensure!(
        asks.dump.agent_entries().contains(&"user point=fork,rewind \"two\""),
        "the second message's point: {:?}",
        asks.dump.agent
    );
    ensure!(!methods(&record)?.contains(&"_session/rewind".to_string()), "nothing sent before the answer");

    std::fs::remove_file(&record).ok();
    let out = after_two_turns(ctx, "rewound", &profile)
        .click_element(&format!("rewind:{TWO}"))
        .wait_for_dump("confirm rewind")
        .key("tab")
        .key("enter")
        .wait_for_dump("text=\"two\"")
        .key("enter")
        .dump_when("agent \"Two again\"")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.confirm.is_none(), "the confirmation closed: {:?}", out.dump.confirm);
    let entries = out.dump.agent_entries();
    ensure!(
        entries.first() == Some(&"user \"one\"")
            && entries.get(1) == Some(&"agent \"One\"")
            && entries.iter().any(|entry| entry.contains(REWOUND))
            && entries.last() == Some(&"agent \"Two again\""),
        "cut, with the notice, then the next turn: {entries:?}"
    );
    ensure!(!entries.contains(&"agent \"Two\""), "the rewound answer is gone: {entries:?}");
    ensure!(sent(&record, "_session/rewind", 0)? == json!({"sessionId": "s1", "cursorId": "c2"}), "rewound at c2");
    ensure!(prompts_sent(&record)? == ["one", "two", "two"], "sent again: {:?}", prompts_sent(&record)?);
    Ok(Outcome::Pass)
}

/// `agent-rewind-refused`: an agent declining a rewind for its background
/// work cuts nothing, and the notice line says why; one that doesn't know
/// the cursor says so in a notice, and the message loses its point.
pub fn rewind_refused(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let profile = two_turns(declaring(&record))
        .step("expect _session/rewind")
        .step(r#"respond {"rewound":false,"reason":"backgroundWork"}"#)
        .step("expect _session/rewind")
        .step(r#"respond-error -32602 "Invalid params" {"cursorId":"c2"}"#)
        .profile(ctx, "refused")?;
    let out = after_two_turns(ctx, "refused", &profile)
        .click_element(&format!("rewind:{TWO}"))
        .wait_for_dump("confirm rewind")
        .key("tab")
        .key("enter")
        .wait_for_dump("background work is running, and rewinding would stop it")
        .click_element(&format!("rewind:{TWO}"))
        .wait_for_dump("confirm rewind")
        .key("tab")
        .key("enter")
        .dump_when("the agent didn't rewind: Invalid params")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let entries = out.dump.agent_entries();
    ensure!(
        entries.starts_with(&["user \"one\"", "agent \"One\"", "user \"two\"", "agent \"Two\""]),
        "nothing cut, and the point gone: {entries:?}"
    );
    ensure!(!entries.iter().any(|entry| entry.contains(REWOUND)), "no rewind notice: {entries:?}");
    let rewinds = methods(&record)?.iter().filter(|method| *method == "_session/rewind").count();
    ensure!(rewinds == 2, "two rewinds sent: {rewinds}");
    Ok(Outcome::Pass)
}

/// What the fork's conversation replays as its zone loads it, so the new
/// zone's log reads apart from the source zone's.
const FORKED: &str = "Forked here";

/// The dump text of the fork's zone once its load replayed.
fn fork_replayed() -> String {
    format!("agent {FORKED:?}")
}

/// A script that plays `first` after `initialize`'s answer, then serves
/// the fork's zone in the same agent process (OpenSpec change
/// `agents-shared-process`, decision 8: a sharing profile's fork continues
/// in the process that made it): `session/load` of `fork`, replaying
/// [`FORKED`] in it, with no second `initialize`.
fn forking(ctx: &Ctx, record: &Path, first: Script, fork: &str) -> Result<String> {
    let replay = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": fork,
        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": FORKED}}}});
    let mut script = declaring(record);
    script.0.extend(first.0);
    script
        .step(format!("expect-in {fork} session/load"))
        .step(format!("send {replay}"))
        .step(format!("respond-in {fork} {{}}"))
        .profile(ctx, "fork")
}

/// The fork's zone joined the source's agent process: the agent was
/// greeted once.
fn one_process(record: &Path) -> Result<()> {
    let greeted = methods(record)?.iter().filter(|method| *method == "initialize").count();
    ensure!(greeted == 1, "one initialize for both zones: {greeted}");
    Ok(())
}

/// `agent-fork-message`: a press on the second message's Fork sends
/// `session/fork` at its cursor and closes the new conversation; the
/// question where it opens comes up, and Split Right opens a zone that
/// loads it in the source's agent process.
pub fn fork_message(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let first = two_turns(Script(Vec::new()))
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f1"}"#)
        .step("expect session/close")
        .step("respond {}");
    let profile = forking(ctx, &record, first, "f1")?;
    let out = after_two_turns(ctx, "fork", &profile)
        .click_element(&format!("fork:{TWO}"))
        .wait_for_dump("Split Right")
        .key("enter")
        .dump_when("zones count=2")
        .dump_when(&fork_replayed())
        .dump_when(super::agent::READY)
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let fork = sent(&record, "session/fork", 0)?;
    ensure!(fork["sessionId"] == "s1" && fork["cursorId"] == "c2", "forked at c2: {fork}");
    ensure!(sent(&record, "session/close", 0)?["sessionId"] == "f1", "the fork closed");
    ensure!(sent(&record, "session/load", 0)?["sessionId"] == "f1", "the new zone loads the fork");
    one_process(&record)?;
    ensure!(out.dump.palette.is_empty(), "the question closed: {:?}", out.dump.palette);
    Ok(Outcome::Pass)
}

/// `agent-fork-whole`: Fork Agent Conversation… lists the whole
/// conversation first, which forks with no cursor; New Tab opens a tab
/// that loads the fork in the source's agent process.
pub fn fork_whole(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let first = two_turns(Script(Vec::new()))
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f2"}"#)
        .step("expect session/close")
        .step("respond {}");
    let profile = forking(ctx, &record, first, "f2")?;
    let out = after_two_turns(ctx, "whole", &profile)
        // An element step, so the dump prints the `--- hit` line
        // `after_two_turns` waits for.
        .hover_element("prompt")
        .action("agent_fork")
        .wait_for_dump("Whole conversation")
        .key("enter")
        .wait_for_dump("New Tab")
        .key("down")
        .key("down")
        .key("enter")
        .dump_when("tab 2 \"Fake\" (active)")
        .dump_when(&fork_replayed())
        .dump_when(super::agent::READY)
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let fork = sent(&record, "session/fork", 0)?;
    ensure!(fork["sessionId"] == "s1" && fork.get("cursorId").is_none(), "the whole conversation forked: {fork}");
    ensure!(sent(&record, "session/load", 0)?["sessionId"] == "f2", "the new tab loads the fork");
    one_process(&record)?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "a new tab, active: {:?}", out.dump.tabs);
    Ok(Outcome::Pass)
}

/// A `respond` step listing `rows` (id, title, archived, state) in
/// `cwd` with AIR's row facts.
fn listing(cwd: &str, rows: &[(&str, &str, bool, Option<&str>)]) -> String {
    let rows: Vec<serde_json::Value> = rows
        .iter()
        .map(|(id, title, archived, state)| {
            let mut air = json!({"version": 1, "archived": archived, "lastPromptAt": "2026-12-10T09:00:00Z"});
            if let Some(state) = state {
                air["state"] = json!(state);
            }
            json!({"sessionId": id, "cwd": cwd, "title": title, "updatedAt": "2026-12-10T09:05:00Z",
                   "_meta": {"jetbrains": {"air": air}}})
        })
        .collect();
    format!("respond {}", json!({"sessions": rows}))
}

/// The directory a `-r` launch's chooser lists in, with no `-d` and no
/// profile `cwd`: the one Brindle was started in, the suite's own. The
/// palette shows only the rows of its directory.
fn launch_dir() -> Result<String> {
    let dir = std::env::current_dir().map_err(|e| format!("the current directory: {e}"))?;
    Ok(dir.display().to_string())
}

/// `agent-conversations-archived`: with the agent's index, the list ends
/// with Archived conversations…, which lists the archived ones; choosing
/// one unarchives it, says so, and the zone loads it.
pub fn conversations_archived(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let cwd = launch_dir()?;
    let profile = declaring(&record)
        .step("expect session/list")
        .step(listing(&cwd, &[("c8", "Tidy the docs", false, Some("idle"))]))
        .step("expect session/list")
        .step(listing(&cwd, &[("c7", "Fix the upload test", true, None)]))
        .step("expect _session/unarchive")
        .step("respond {}")
        .step("expect session/load")
        .step("respond {}")
        .profile(ctx, "archived")?;
    let out = Run::new(ctx, "archived")
        .config(&profile)
        .agent("Fake")
        .arg("-r")
        .wait_for_dump("Archived conversations…")
        .send("Archived")
        .key("enter")
        .wait_for_dump("archived=yes")
        .wait_for_dump("Fix the upload test")
        .key("enter")
        .dump_when("Unarchived Fix the upload test")
        .dump_when("state=ready")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let list = |n| sent(&record, "session/list", n).map(|params| params["_meta"]["jetbrains"]["air"]["list"]["archived"].clone());
    ensure!(list(0)? == "unarchived" && list(1)? == "archived", "the two stages: {:?}, {:?}", list(0), list(1));
    ensure!(sent(&record, "_session/unarchive", 0)? == json!({"sessionId": "c7"}), "unarchived c7");
    ensure!(sent(&record, "session/load", 0)?["sessionId"] == "c7", "then loaded it");
    ensure!(out.dump.palette.is_empty(), "the palette closed: {:?}", out.dump.palette);
    Ok(Outcome::Pass)
}

/// `agent-conversations-archive-rename`: shift-F10 on a row opens its menu,
/// Rename… and Archive; Archive sends `_session/archive`, the notice says
/// where it went and the list comes again. A right press on a row opens the
/// same menu, whose Rename… asks for the title in the "Rename conversation"
/// prompt and sends `_session/rename`, and the list comes again.
pub fn conversations_archive_rename(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let cwd = launch_dir()?;
    let profile = declaring(&record)
        .step("expect session/list")
        .step(listing(&cwd, &[("c7", "Fix the upload test", false, Some("requires_action")), ("c8", "Tidy the docs", false, None)]))
        .step("expect _session/archive")
        .step("respond {}")
        .step("expect session/list")
        .step(listing(&cwd, &[("c8", "Tidy the docs", false, Some("running"))]))
        .step("expect _session/rename")
        .step("respond {}")
        .step("expect session/list")
        .step(listing(&cwd, &[("c8", "Docs tidied", false, None)]))
        .profile(ctx, "archive")?;
    let out = Run::new(ctx, "archive")
        .config(&profile)
        .agent("Fake")
        .arg("-r")
        .wait_for_dump("needs input")
        .key("shift-f10")
        .wait_for_dump("menu items=Rename…|Archive highlighted=none row=0")
        .key("down")
        .key("down")
        .key("enter")
        .wait_for_dump("Archived Fix the upload test. It's under Archived conversations…")
        .wait_for_dump("running")
        .right_click_element("palette-row:0")
        .wait_for_dump("highlighted=none row=0")
        .key("down")
        .key("enter")
        .wait_for_dump("Rename conversation")
        .key("ctrl-a")
        .send("Docs tidied")
        .key("enter")
        .dump_when("Docs tidied  ")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    ensure!(sent(&record, "_session/archive", 0)? == json!({"sessionId": "c7"}), "archived c7");
    ensure!(sent(&record, "_session/rename", 0)? == json!({"sessionId": "c8", "title": "Docs tidied"}), "renamed c8");
    ensure!(
        methods(&record)? == ["initialize", "session/list", "_session/archive", "session/list", "_session/rename", "session/list"],
        "what the agent was sent: {:?}",
        methods(&record)?
    );
    ensure!(out.dump.menu.is_empty(), "the menu closed: {:?}", out.dump.menu);
    ensure!(out.dump.palette.iter().any(|row| row.starts_with("Docs tidied")), "the renamed row: {:?}", out.dump.palette);
    Ok(Outcome::Pass)
}
