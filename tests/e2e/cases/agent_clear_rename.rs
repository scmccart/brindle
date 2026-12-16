//! `/clear` and `/rename` in an agent zone (OpenSpec change
//! `agents-clear-rename`): a clear starts a new conversation on the running
//! agent (or a restarted one, for an agent that holds one conversation a
//! process), asking first while the agent works; a rename names the
//! conversation through its title, or through the agent's own `/rename`.
//! Played by the fake ACP agent. (The confirmation's focus and keys, the
//! tab's manual title and the rename prompt are `Workspace` tests in
//! `src/workspace/window_tests/agents.rs`; these run the real core.)

use std::path::Path;

use super::agent::{HELLO, Script, agent_has, answered, prompts_sent, says, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// `agentCapabilities` of an agent that lists, closes and titles its
/// conversations.
const LISTS_AND_CLOSES: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"list":{},"close":{},"title":{}}}"#;

/// What the new conversation's turn answers.
const FRESH: &str = "Fresh start";

/// A `send` step streaming `text` into the agent's message in conversation
/// `session`.
fn says_in(session: &str, text: &str) -> String {
    says(text).replace(r#""sessionId":"s1""#, &format!(r#""sessionId":"{session}""#))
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

/// The methods the agent was sent, in order.
fn methods(path: &Path) -> Result<Vec<String>> {
    Ok(received(path)?.into_iter().map(|(method, _)| method).collect())
}

/// An agent offering `capabilities`, ready in `s1` with its first prompt
/// answered [`HELLO`].
fn first_turn(received: &Path, capabilities: &str) -> Script {
    Script::initialized(received, capabilities)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
}

/// The clear's second conversation, `s2`, on the same process, the old one
/// closed, then a turn answered [`FRESH`].
fn second_conversation(script: Script) -> Script {
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/prompt")
        .step(says_in("s2", FRESH))
        .step(stop("end_turn"))
}

/// The dump line of the new conversation's answer.
fn fresh() -> String {
    format!("agent {FRESH:?}")
}

/// `agent-clear-idle`: `/clear` at an idle agent that lists its
/// conversations starts `s2` on the same process and closes `s1`; the zone
/// shows no earlier entries, the notice line says where the earlier
/// conversation is, and the next prompt goes to `s2`.
pub fn idle(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let profile = second_conversation(first_turn(&record, LISTS_AND_CLOSES)).profile(ctx, "idle")?;
    let out = Run::new(ctx, "idle")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/clear")
        .key("enter")
        .wait_for_dump("conversation entries=0")
        .send("again")
        .key("enter")
        .dump_when(&fresh())
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    let entries = format!("user \"again\"|{}", fresh());
    ensure!(out.dump.agent_entries().join("|") == entries, "only the new conversation: {:?}", out.dump.agent);
    let config = out.dump.config.clone().unwrap_or_default();
    ensure!(config.contains("The earlier one is under Agent Conversations"), "the notice line: {config:?}");
    let seen = received(&record)?;
    let names: Vec<&str> = seen.iter().map(|(method, _)| method.as_str()).collect();
    ensure!(
        names == ["initialize", "session/new", "session/prompt", "session/new", "session/close", "session/prompt"],
        "what the agent was sent: {names:?}"
    );
    ensure!(seen[4].1["sessionId"] == "s1" && seen[5].1["sessionId"] == "s2", "closed s1, prompted s2: {seen:?}");
    ensure!(prompts_sent(&record)? == ["hi", "again"], "no /clear prompt: {:?}", prompts_sent(&record)?);
    Ok(Outcome::Pass)
}

/// `agent-clear-busy`: `/clear` while the agent works opens the clear
/// confirmation, the turn going on; tab and enter cancel the turn, which
/// ends `cancelled`, and the zone then shows the new conversation.
pub fn busy(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let script = Script::initialized(&record, LISTS_AND_CLOSES)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(says("partial"))
        .step("expect session/cancel")
        .step(stop("cancelled"))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#)
        .step("expect session/close")
        .step("respond {}");
    let profile = script.profile(ctx, "busy")?;
    let working = |label: &'static str| {
        Run::new(ctx, label)
            .config(&profile)
            .agent("Fake")
            .first_prompt("hi")
            .wait_for("turn=working")
            .wait_for("agent \"partial\"")
            .send("/clear")
            .key("enter")
    };
    let asks = working("asks").dump_after_last_step(2.0).run()?;
    waited(&asks)?;
    ensure!(
        asks.dump.confirm.as_deref().is_some_and(|line| line.starts_with("clear target=zone:1 busy=1:working")),
        "the confirmation: {:?}",
        asks.dump.confirm
    );
    ensure!(asks.dump.agent_field("turn") == Some("working"), "the turn goes on: {:?}", asks.dump.agent);

    std::fs::remove_file(&record).ok();
    let cleared = working("cleared").key("tab").key("enter").dump_when("conversation entries=0").dump_at(20.0).run()?;
    waited(&cleared)?;
    ensure!(cleared.dump.confirm.is_none(), "the confirmation closed: {:?}", cleared.dump.confirm);
    agent_has(&cleared, "agent zone=1 state=ready")?;
    let names = methods(&record)?;
    ensure!(
        names == ["initialize", "session/new", "session/prompt", "session/cancel", "session/new", "session/close"],
        "the turn cancelled before the new conversation: {names:?}"
    );
    Ok(Outcome::Pass)
}

/// `agent-clear-options`: the profile's option `fast`, set at the start, is
/// set again on the clear's new conversation, which offers it off.
pub fn options(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let offered = |on: bool| format!(r#"[{{"id":"fast","name":"Fast","category":"speed","type":"boolean","currentValue":{on}}}]"#);
    let script = Script::initialized(&record, LISTS_AND_CLOSES)
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"s1","configOptions":{}}}"#, offered(false)))
        .step("expect session/set_config_option")
        .step(format!(r#"respond {{"configOptions":{}}}"#, offered(true)))
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"s2","configOptions":{}}}"#, offered(false)))
        .step("expect session/set_config_option")
        .step(format!(r#"respond {{"configOptions":{}}}"#, offered(true)))
        .step("expect session/close")
        .step("respond {}");
    let profile = script.profile(ctx, "options")? + "\n[profiles.options]\nfast = true\n";
    let out = Run::new(ctx, "options")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/clear")
        .key("enter")
        .dump_when("conversation entries=0")
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    let sets: Vec<serde_json::Value> =
        received(&record)?.into_iter().filter(|(method, _)| method == "session/set_config_option").map(|(_, params)| params).collect();
    ensure!(sets.len() == 2, "set at the start and again: {sets:?}");
    ensure!(sets[1]["sessionId"] == "s2" && sets[1]["configId"] == "fast" && sets[1]["value"] == true, "set again on s2: {sets:?}");
    ensure!(methods(&record)?.last().map(String::as_str) == Some("session/close"), "s1 closed after: {:?}", methods(&record)?);
    Ok(Outcome::Pass)
}

/// A script whose first run is ready in `s1`, answers its first prompt,
/// then refuses a second conversation; its later runs (the clear's
/// restart, the same command) play `again` after `initialize`'s answer.
fn one_session_per_process(ctx: &Ctx, record: &Path, again: Script) -> Result<String> {
    let ran = ctx.dir.join("first.ran");
    std::fs::remove_file(&ran).ok();
    let mut script = Script(vec![format!("record {}", record.display()), format!("once {}", ran.display())]);
    script.0.extend(first_turn(record, super::agent::RESUME).0.into_iter().skip(1));
    script = script.step("expect session/new").step(r#"respond-error -32603 "only one session per process""#).step("again");
    script.0.extend(again.0);
    script.profile(ctx, "one-session")
}

/// `agent-clear-restart`: an agent that refuses a second conversation is
/// started again for the clear: a notice says so, the zone shows the new
/// conversation, and the next prompt goes to the new agent's `s2`.
pub fn restart(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let again = Script(vec![
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s2"}"#.into(),
        "expect session/prompt".into(),
        says_in("s2", FRESH),
        stop("end_turn"),
    ]);
    let profile = one_session_per_process(ctx, &record, again)?;
    let out = Run::new(ctx, "restart")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/clear")
        .key("enter")
        .wait_for_dump("so Brindle restarted it")
        .wait_for_dump("state=ready")
        .send("again")
        .key("enter")
        .dump_when(&fresh())
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent.iter().any(|line| line.contains("couldn't start a second conversation") && line.contains("so Brindle restarted it")),
        "the restart's notice: {:?}",
        out.dump.agent
    );
    ensure!(out.dump.agent_entries().iter().all(|entry| !entry.contains(HELLO)), "the old turn cut: {:?}", out.dump.agent);
    let names = methods(&record)?;
    ensure!(
        names == ["initialize", "session/new", "session/prompt", "session/new", "initialize", "session/new", "session/prompt"],
        "what the agents were sent: {names:?}"
    );
    Ok(Outcome::Pass)
}

/// `agent-clear-restart-fails`: when the clear's restart fails, the zone
/// keeps the old conversation, uncut, the agent exited, and says the
/// conversation wasn't cleared and can be continued.
pub fn restart_fails(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let again = Script(vec!["expect initialize".into(), r#"respond-error -32603 "broken install""#.into(), "exit 1".into()]);
    let profile = one_session_per_process(ctx, &record, again)?;
    let out = Run::new(ctx, "fails")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/clear")
        .key("enter")
        .dump_when("state=exited")
        .dump_when("wasn't cleared, and can be continued")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let entries = out.dump.agent_entries();
    ensure!(
        entries.contains(&"user \"hi\"") && entries.iter().any(|entry| *entry == answered()),
        "the old conversation kept: {:?}",
        out.dump.agent
    );
    Ok(Outcome::Pass)
}

/// `agent-rename-title`: `/rename Build` at an agent whose conversation
/// takes a title names it with `session/set_title`, sends no prompt, and
/// the tab reads `Build`.
pub fn rename_title(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let profile = first_turn(&record, LISTS_AND_CLOSES)
        .step("expect session/set_title")
        .step(r#"respond {"title":"Build"}"#)
        .profile(ctx, "title")?;
    let out = Run::new(ctx, "title")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/rename Build")
        .key("enter")
        .dump_when("\"Build\"")
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.iter().any(|(title, active)| *active && title.contains("Build")), "the tab: {:?}", out.dump.tabs);
    let seen = received(&record)?;
    let titled = seen.iter().find(|(method, _)| method == "session/set_title").map(|(_, params)| params.clone());
    ensure!(titled.is_some_and(|params| params["title"] == "Build"), "set_title Build: {seen:?}");
    ensure!(prompts_sent(&record)? == ["hi"], "no prompt: {:?}", prompts_sent(&record)?);
    Ok(Outcome::Pass)
}

/// `agent-rename-command`: at an agent with its own `rename` command and no
/// title, `/rename Build` sends it the prompt `/rename Build`, which the
/// conversation shows with the agent's reply, and the tab reads `Build`.
pub fn rename_command(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let offered = r#"send {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"rename","description":"Rename the session"}]}}}"#;
    let profile = first_turn(&record, super::agent::RESUME)
        .step(offered)
        .step("expect session/prompt")
        .step(says("Renamed"))
        .step(stop("end_turn"))
        .profile(ctx, "command")?;
    let out = Run::new(ctx, "command")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/rename Build")
        .key("enter")
        .dump_when("agent \"Renamed\"")
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    ensure!(prompts_sent(&record)? == ["hi", "/rename Build"], "the agent's own command: {:?}", prompts_sent(&record)?);
    ensure!(out.dump.agent_entries().contains(&"user \"/rename Build\""), "shown: {:?}", out.dump.agent);
    ensure!(out.dump.tabs.iter().any(|(title, active)| *active && title.contains("Build")), "the tab: {:?}", out.dump.tabs);
    Ok(Outcome::Pass)
}

/// `agent-rename-none`: at an agent that neither takes a title nor offers
/// `rename`, `/ren` lists no `/rename`, and `/brindle:rename Build` is
/// refused beside the input with its text kept, the agent sent nothing.
pub fn rename_none(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    // Each launch's agent is its own (`agents-shared-process`, task 6.3).
    let profile = first_turn(&record, super::agent::NEITHER).alone_profile(ctx, "none")?;
    let rows = Run::new(ctx, "rows")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/ren")
        .dump_after_last_step(2.0)
        .run()?;
    waited(&rows)?;
    ensure!(!rows.dump.completion_rows.iter().any(|row| row.starts_with("/rename")), "no /rename: {:?}", rows.dump.completion_rows);

    std::fs::remove_file(&record).ok();
    let refused = Run::new(ctx, "refused")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/brindle:rename Build")
        .key("enter")
        .dump_when("can't rename its conversation")
        .dump_at(10.0)
        .run()?;
    waited(&refused)?;
    ensure!(
        refused.dump.agent.iter().any(|line| line.contains("refusal=\"this agent can't rename its conversation\"")),
        "the refusal: {:?}",
        refused.dump.agent
    );
    ensure!(
        refused.dump.input.as_ref().is_some_and(|input| input.text == "/brindle:rename Build"),
        "the text kept: {:?}",
        refused.dump.input
    );
    ensure!(prompts_sent(&record)? == ["hi"], "nothing sent: {:?}", prompts_sent(&record)?);
    Ok(Outcome::Pass)
}
