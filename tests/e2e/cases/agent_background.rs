//! An agent's background work (OpenSpec change
//! `agents-air-background-work`, and `agents-breadcrumb-menus` for the
//! line's menus): a subagent's conversation opened from its line and left
//! again, a subagent's permission request marking the conversation menu
//! and answered in its conversation or, as its request in the main
//! conversation, from there, and a backgrounded tool call's task stopped
//! from its sheet. Played by the fake ACP agent declaring AIR's async
//! tasks and native subagents, through the real core. (The line, the
//! hidden input, each scroll position, the menus' rows and buttons, and
//! the palette's actions are
//! view and `Workspace` tests in `src/agent/view/tests/background.rs` and
//! `src/workspace/window_tests/agents.rs`; the watches, the subagent's
//! answer and the stop are the helper's, in
//! `remote-agent/tests/agents/background_work.rs`.)

use std::path::Path;

use serde_json::{Value, json};

use super::agent::{ENDED, Script, gate, stop, waited};
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// The AIR declarations of an agent with background work, in its
/// `initialize` answer's own `_meta`: async tasks and native and
/// background subagents, as both adapters declare them.
const BACKGROUND_AIR: &str =
    r#"{"jetbrains":{"air":{"version":1,"capabilities":["asyncTasks","nativeSubagentSessions","backgroundSubagents"]}}}"#;

/// The main conversation's tool call that starts the subagent, entry 2
/// after the user's prompt: what a subagent's line is.
const CALL: u64 = 2;

/// The subagent's permission request in its own conversation: after the
/// relayed prompt (1) and its tool call (2).
const ASKED: u64 = 3;

/// An agent that records what it is sent in `received`, declares
/// background work and is ready in `s1`; the case adds the rest.
fn declaring(received: &Path) -> Script {
    Script(vec![
        format!("record {}", received.display()),
        "expect initialize".into(),
        format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{{}},"_meta":{BACKGROUND_AIR}}}"#
        ),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
    ])
}

/// A `send` step of a `session/update` for ACP session `session`: a
/// subagent's own traffic comes on its session (capture B3).
fn update_on(session: &str, update: Value) -> String {
    format!("send {}", json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}))
}

/// A `send` step of a tool call `call` titled `title` in session
/// `session`, running, whose parent tool use is `parent` when given (how
/// Claude's subagent's calls name the call that started it).
fn call(session: &str, call: &str, title: &str, parent: Option<&str>) -> String {
    let mut update = json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": "execute",
                            "status": "in_progress"});
    if let Some(parent) = parent {
        update["_meta"] = json!({"claudeCode": {"toolName": "Bash", "parentToolUseId": parent}});
    }
    update_on(session, update)
}

/// A `send` step of `subagent_spawned` on `s1` announcing child session
/// `child` named `name`, relaying `prompt` (B3).
fn subagent(child: &str, name: &str, prompt: &str) -> String {
    update_on(
        "s1",
        json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child, "name": name, "task": prompt,
               "prompt": prompt, "capabilities": {}}),
    )
}

/// A `send` step of an agent message chunk on session `session`.
fn said_on(session: &str, text: &str) -> String {
    update_on(session, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}))
}

/// A `send` step of a permission request with the JSON-RPC id `id` on
/// child session `child` about its tool call `call`, offering `allow-once`
/// and `reject` (B3).
fn child_ask(child: &str, id: &str, call: &str) -> String {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "sessionId": child,
        "toolCall": {"toolCallId": call, "title": "echo child"},
        "options": [
            {"optionId": "allow-once", "name": "Yes", "kind": "allow_once"},
            {"optionId": "reject", "name": "No", "kind": "reject_once"},
        ],
    }});
    format!("send {message}")
}

/// The dump's lines starting with `prefix`, without it.
fn lines<'a>(out: &'a Output, prefix: &str) -> Vec<&'a str> {
    out.dump.agent.iter().filter_map(|line| line.strip_prefix(prefix)).collect()
}

/// The params of each message `method` the agent was sent, in order.
fn sent(path: &Path, method: &str) -> Result<Vec<Value>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let mut found = Vec::new();
    for line in text.lines() {
        let value: Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if value["method"] == method {
            found.push(value["params"].clone());
        }
    }
    Ok(found)
}

/// `agent-subagent-open`: a subagent's line, its parent's tool call,
/// opens its conversation in the zone (the dump's `--- shown`, its own
/// entries, focus on the conversation in the input's place, the menu's
/// row checked); Back to Main Conversation shows the main one again with
/// focus back in the input. The turn and the subagent run all through.
pub fn subagent_open(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&received).ok();
    let profile = declaring(&received)
        .step("expect session/prompt")
        .step(call("s1", "toolu_1", "Explore the repository", None))
        .step(subagent("c1", "Explore", "List the files."))
        .step(call("c1", "toolu_2", "ls", Some("toolu_1")))
        .step(said_on("c1", "Found three files."))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "open")?;
    let linked = format!("child thread=1 parent=main name=\"Explore\" state=running call={CALL}");
    let out = Run::new(ctx, "open")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("go")
        .wait_for(&linked)
        .wait_for("line conversation=\"Main conversation\" menu")
        .click_element(&format!("tool:{CALL}"))
        .wait_for_dump("--- shown thread=1 name=\"Explore\"")
        .wait_for_dump("agent \"Found three files.\"")
        .wait_for_dump("--- focus agent stop=conversation")
        .wait_for_dump("menu-item conversation 2 \"Explore\" checked mark=\"running\"")
        .action("agent_back_to_main")
        .dump_when("--- shown main")
        .dump_when("--- focus agent stop=prompt")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let entries = out.dump.agent_entries();
    ensure!(entries.first() == Some(&"user \"go\""), "the main conversation's entries again: {entries:?}");
    ensure!(!entries.iter().any(|entry| entry.contains("Found three files.")), "not the subagent's: {entries:?}");
    ensure!(
        lines(&out, "menu-item ").contains(&"conversation 0 \"Main conversation\" checked"),
        "the main row checked: {:?}",
        out.dump.agent
    );
    Ok(Outcome::Pass)
}

/// A `send` step of the root SendMessage call `call` as Claude opens it,
/// then of its input naming subagent `to` and the message `text`, and then
/// of its end (a resume it causes comes on its own, in `subagent_spawned`,
/// before that).
fn send_message(call: &str, to: &str, text: &str) -> [String; 3] {
    [
        update_on(
            "s1",
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "SendMessage", "kind": "other",
                   "status": "pending", "content": [], "_meta": {"claudeCode": {"toolName": "SendMessage"}}}),
        ),
        update_on(
            "s1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                   "rawInput": {"to": to, "message": text, "summary": "s", "type": "message", "recipient": to,
                                "recipient_kind": "name", "content": text}}),
        ),
        update_on("s1", json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed"})),
    ]
}

/// `agent-subagent-spawn-line` (OpenSpec change of that name): a subagent
/// no call started has a line of its own in the main conversation, and a
/// message to it a line where it was sent: the row of the SendMessage call
/// that names it, whether or not it resumes the subagent, and a line of its
/// own for a resume no call sent (`agents-messaged-line-from-call`). Each
/// line, pressed, shows the subagent's conversation. The fake agent
/// announces `lister` with a task and says a line (it keeps running), has a
/// SendMessage call and a resume of it under `c1:generation:2` with another
/// name, a second call with no resume, as Claude queues one, and then a
/// resume under `c1:generation:3` with no call; the dump holds the four
/// entries (start 2, calls 3 and 4, message 5) and no other message, and
/// the pointer, on each of their lines, shows the subagent, Back to Main
/// Conversation coming back each time.
pub fn subagent_spawn_line(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&received).ok();
    let [call_opened, call_input, call_done] = send_message("toolu_1", "lister", "Count them");
    let [queued_opened, queued_input, queued_done] = send_message("toolu_2", "lister", "Sort them");
    let profile = declaring(&received)
        .step("expect session/prompt")
        .step(subagent("c1", "lister", "List files in directory"))
        .step(said_on("c1", "Found three files."))
        .step(call_opened)
        .step(call_input)
        .step(subagent("c1:generation:2", "Counter", "Count them"))
        .step(call_done)
        .step(queued_opened)
        .step(queued_input)
        .step(queued_done)
        .step(subagent("c1:generation:3", "Again", "Count them again"))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "spawn-line")?;
    let mut run = Run::new(ctx, "spawn-line")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("go")
        .wait_for("subagent thread=1 name=\"lister\" state=running task=\"List files in directory\"")
        .wait_for("hint=message thread=1 message=\"Count them\"")
        .wait_for("hint=message thread=1 message=\"Sort them\"")
        .wait_for("subagent-message thread=1 name=\"lister\" task=\"Count them again\"")
        .wait_for_dump("hit 1/subagent:2 ")
        .wait_for_dump("hit 1/tool:3 ")
        .wait_for_dump("hit 1/tool:4 ")
        .wait_for_dump("hit 1/subagent-message:5 ");
    for element in ["subagent:2", "tool:3", "tool:4", "subagent-message:5"] {
        run = run
            .click_element(element)
            .wait_for_dump("--- shown thread=1 name=\"lister\"")
            .action("agent_back_to_main")
            .wait_for_dump("--- shown main");
    }
    let out = run.dump_when("--- shown main").dump_at(30.0).run()?;
    waited(&out)?;
    let entries = lines(&out, "entry ");
    ensure!(
        entries.iter().filter(|line| line.contains("subagent-message thread=1")).count() == 1
            // The task it was started with, whatever it was sent since.
            && entries.iter().any(|line| line.starts_with("2 subagent thread=1 ") && line.contains(" task=\"List files in directory\"")),
        "the entries: {entries:?}"
    );
    ensure!(lines(&out, "shown ") == ["main"], "back in the main conversation: {:?}", out.dump.agent);
    Ok(Outcome::Pass)
}

/// An agent whose subagent `Runner` asks for permission to run a command
/// (request `p1`, answered with `allow-once`), then says `Ran it.`; the
/// turn is held so the subagent runs all through.
fn asking(ctx: &Ctx, name: &str) -> Result<(std::path::PathBuf, String)> {
    let received = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&received).ok();
    let profile = declaring(&received)
        .step("expect session/prompt")
        .step(call("s1", "toolu_1", "Run echo in a subagent", None))
        .step(subagent("c1", "Runner", "Run echo child."))
        .step(call("c1", "toolu_2", "echo child", Some("toolu_1")))
        .step(child_ask("c1", "p1", "toolu_2"))
        .step(r#"expect-response "p1""#)
        .step(said_on("c1", "Ran it."))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, name)?;
    Ok((received, profile))
}

/// That the agent was sent exactly one answer to request `p1`, `allow-once`.
fn answered_once(received: &Path) -> Result<()> {
    let answers: Vec<Value> = std::fs::read_to_string(received)
        .map_err(|e| format!("reading {}: {e}", received.display()))?
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["id"] == "p1" && message.get("method").is_none())
        .collect();
    ensure!(
        answers.len() == 1 && answers[0]["result"]["outcome"] == json!({"outcome": "selected", "optionId": "allow-once"}),
        "the agent got the answer once: {answers:?}"
    );
    Ok(())
}

/// `agent-subagent-attention`: a subagent's permission request marks the
/// conversation menu's row of the subagent, and the main conversation
/// shows it as a request of its own; the menu's row opens the subagent's
/// conversation, where the same request is answered, and the agent gets
/// the answer.
pub fn subagent_attention(ctx: &Ctx) -> Result<Outcome> {
    let (received, profile) = asking(ctx, "attention")?;
    let out = Run::new(ctx, "attention")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("go")
        .wait_for("child thread=1 parent=main name=\"Runner\" state=blocked")
        .wait_for("menu-item conversation 2 \"Runner\" mark=\"Waiting for approval\"")
        .click_element("breadcrumb-conversation")
        .wait_for_dump("hit breadcrumb-conversation-item:2 ")
        .click_element("breadcrumb-conversation-item:2")
        .wait_for_dump("--- shown thread=1 name=\"Runner\"")
        .wait_for_dump("outcome=pending")
        .answer_request(&format!("permission:{ASKED}:allow-once"))
        .dump_when("agent \"Ran it.\"")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let child = lines(&out, "child thread=1 ");
    ensure!(child == ["parent=main name=\"Runner\" state=running call=2"], "running again: {child:?}");
    ensure!(
        out.dump.agent.iter().any(|line| line.starts_with("entry ") && line.contains("outcome=selected:allow-once")),
        "answered in the subagent's conversation: {:?}",
        out.dump.agent
    );
    let row = lines(&out, "menu-item conversation 2 ");
    ensure!(row == ["\"Runner\" checked mark=\"running\""], "the row shown, its state again: {row:?}");
    answered_once(&received)?;
    Ok(Outcome::Pass)
}

/// `agent-subagent-ask-main`: a subagent's permission request is drawn at
/// the end of the main conversation, titled with the subagent (the dump's
/// `--- ask`), and the zone is blocked while the main turn runs; its
/// button, pressed with the main conversation still shown, answers it
/// with its thread, the agent gets the answer once, and the request, with
/// its `--- ask` line, goes.
pub fn subagent_ask_main(ctx: &Ctx) -> Result<Outcome> {
    let (received, profile) = asking(ctx, "ask-main")?;
    let ask = format!("ask:1:{ASKED}:allow-once");
    let out = Run::new(ctx, "ask-main")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("go")
        .wait_for(&format!("ask thread=1 entry={ASKED} title=\"Runner asks"))
        .wait_for_dump(&format!("hit 1/{ask} "))
        .answer_request(&ask)
        .dump_when("child thread=1 parent=main name=\"Runner\" state=running")
        .dump_when("--- shown main")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    ensure!(lines(&out, "ask ").is_empty(), "the request went with its answer: {:?}", out.dump.agent);
    ensure!(lines(&out, "shown ") == ["main"], "the main conversation stayed shown: {:?}", out.dump.agent);
    answered_once(&received)?;
    Ok(Outcome::Pass)
}

/// `agent-background-task-stop`: a backgrounded tool call's line opens its
/// sheet with Stop while its task runs; after the turn ends the
/// background-work menu lists the task, its row opens the same sheet, and
/// Stop asks the agent to stop it, which it does: Stop goes, and focus
/// stays in the sheet, on its close.
pub fn background_task_stop(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&received).ok();
    let backgrounded = update_on(
        "s1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_1",
               "_meta": {"jetbrains": {"air": {"asyncTasks": {"backgrounded": true}}}}}),
    );
    let spawned = update_on(
        "s1",
        json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "b1", "name": "Ping localhost", "taskType": "shell",
               "description": "Ping localhost", "showInTranscript": false, "canStop": true, "toolCallId": "call_1"}),
    );
    // Its output so far, which its sheet shows.
    let ping = update_on(
        "s1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "call_1", "title": "ping localhost", "kind": "execute",
               "status": "in_progress",
               "content": [{"type": "content", "content": {"type": "text", "text": "PING localhost (127.0.0.1)"}}]}),
    );
    let profile = declaring(&received)
        .step("expect session/prompt")
        .step(ping)
        .step(backgrounded)
        .step(spawned)
        .step(said_on("s1", "Pinging in the background."))
        .step(stop("end_turn"))
        // B2: the state update, then the answer.
        .step("expect _session/async_task/stop")
        .step(update_on("s1", json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": "stopped"})))
        .step(r#"respond {"stopped":true}"#)
        .profile(ctx, "stop")?;
    let running = format!("task id=\"b1\" kind=shell state=running call={CALL}");
    let out = Run::new(ctx, "stop")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("go")
        .wait_for(&running)
        .wait_for("agent \"Pinging in the background.\"")
        .wait_for("line conversation=\"Main conversation\" tasks=\"1 task\"")
        // The working row leaves with the turn, which moves the line too.
        .wait_for(ENDED)
        .click_element(&format!("tool:{CALL}"))
        .wait_for_dump("status=in_progress open=yes")
        .wait_for_dump("hit 1/sheet:stop ")
        .click_element("sheet:close")
        .click_element("breadcrumb-tasks")
        .wait_for_dump("hit breadcrumb-tasks-item:1 ")
        // The task's row opens its call's sheet, Stop in its footer.
        .click_element("breadcrumb-tasks-item:1")
        .wait_for_dump("status=in_progress open=yes")
        .wait_for_dump("hit 1/sheet:stop ")
        .click_element("sheet:stop")
        .dump_when("task id=\"b1\" kind=shell state=stopped")
        // Stop went with focus on it (the `--- hit` lines are the last
        // painted frame's, which may come before the stop's, so Stop's
        // absence is the view test's).
        .dump_when("--- focus agent stop=sheet:close")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let stops = sent(&received, "_session/async_task/stop")?;
    ensure!(stops == [json!({"sessionId": "s1", "asyncTaskId": "b1"})], "one stop of b1: {stops:?}");
    ensure!(
        lines(&out, "line ") == ["conversation=\"Main conversation\" tasks=\"Tasks\""],
        "nothing runs: {:?}",
        out.dump.agent
    );
    ensure!(out.dump.focus_stop.as_deref() == Some("sheet:close"), "focus stays in the sheet: {:?}", out.dump.focus_stop);
    Ok(Outcome::Pass)
}
