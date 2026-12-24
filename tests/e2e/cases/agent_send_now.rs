//! Sending a queued message now (OpenSpec change
//! `agents-prompt-ghost-text-send-now`): the queue row's Send now, by a
//! pointer press on the element `queued:send-now`, over the real core and
//! the fake ACP agent. An agent that takes a message into its running turn
//! is steered; one that doesn't has its turn stopped and is then sent the
//! message. (Every state of the row and its button, the refusals and the
//! keys are `AgentView` and model tests; the requests are the helper's, in
//! `remote-agent/tests/agents/send_now.rs`.)

use std::path::Path;

use super::agent::{Script, prompts_sent, says, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// The `initialize` answer of an agent that takes a message into its
/// running turn, in the answer's own `_meta`.
const STEERING: &str = r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"},"_meta":{"steering":{"supported":true}}}"#;

/// The `initialize` answer of an agent that takes no message mid-turn.
const NO_STEERING: &str = r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#;

/// An agent that records what it is sent in `received`, answers
/// `initialize` with `answer`, opens `s1`, and has read its first prompt
/// (the turn the case's message waits behind).
fn running_turn(received: &Path, answer: &str) -> Script {
    Script(vec![
        format!("record {}", received.display()),
        "expect initialize".into(),
        answer.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        "expect-in s1 session/prompt".into(),
    ])
}

/// The methods the agent was sent, in order.
fn methods(received: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    text.lines()
        .map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
            Ok(value["method"].as_str().unwrap_or_default().to_string())
        })
        .collect()
}

/// A run of `profile` that sends `one`, queues `two` behind its turn, and
/// presses Send now once the row offers it as `how` (`steer` or `stop`).
fn pressed<'a>(ctx: &'a Ctx, label: &'static str, profile: &str, how: &str) -> Run<'a> {
    Run::new(ctx, label)
        .config(profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("one")
        // Streaming only once `one` is answered: enter before is remembered.
        .wait_for("--- prompt status=streaming")
        .send("two")
        .key("enter")
        .wait_for_dump(&format!("--- send-now how={how}"))
        .click_element("queued:send-now")
}

/// `agent-send-now-steer`: Send now on a message queued behind a running
/// turn of an agent that steers gives the message to that turn: one
/// `_session/steering`, no second prompt, the message in the conversation
/// before the answer, and the row gone.
pub fn steer(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = running_turn(&received, STEERING)
        .step("expect _session/steering")
        .step(r#"respond {"outcome":"injected"}"#)
        .step(says("Both done."))
        .step(r#"respond-in s1 {"stopReason":"end_turn"}"#)
        .alone_profile(ctx, "steer")?;
    let out = pressed(ctx, "steer", &profile, "steer").dump_when("agent \"Both done.\"").dump_at(30.0).run()?;
    waited(&out)?;
    let entries = out.dump.agent_entries();
    ensure!(
        entries == ["user \"one\"", "user steered=yes \"two\"", "agent \"Both done.\""],
        "the message joined the turn, before its answer: {entries:?}"
    );
    ensure!(!out.dump.agent.iter().any(|line| line.starts_with("queued ")), "no row is left: {:?}", out.dump.agent);
    ensure!(prompts_sent(&received)? == ["one"], "no second prompt: {:?}", prompts_sent(&received)?);
    let seen = methods(&received)?;
    ensure!(seen.iter().filter(|method| *method == "_session/steering").count() == 1, "one steer: {seen:?}");
    ensure!(!seen.contains(&"session/cancel".to_string()), "the turn wasn't stopped: {seen:?}");
    Ok(Outcome::Pass)
}

/// `agent-send-now-stop`: with an agent that takes no message mid-turn
/// (steering off), Send now stops the turn and, once it ends, sends the
/// message as the next prompt: `session/cancel`, then `two`, and the row
/// gone.
pub fn stops_then_sends(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = running_turn(&received, NO_STEERING)
        .step("expect session/cancel")
        .step(r#"respond-in s1 {"stopReason":"cancelled"}"#)
        .step("expect session/prompt")
        .step(says("Now this."))
        .step(stop("end_turn"))
        .alone_profile(ctx, "stop")?;
    let out = pressed(ctx, "stop", &profile, "stop").dump_when("agent \"Now this.\"").dump_at(30.0).run()?;
    waited(&out)?;
    ensure!(!out.dump.agent.iter().any(|line| line.starts_with("queued ")), "no row is left: {:?}", out.dump.agent);
    ensure!(prompts_sent(&received)? == ["one", "two"], "the message went as a prompt: {:?}", prompts_sent(&received)?);
    let seen = methods(&received)?;
    ensure!(!seen.contains(&"_session/steering".to_string()), "no steer: {seen:?}");
    let cancel = seen.iter().position(|method| method == "session/cancel");
    let second = seen.iter().rposition(|method| method == "session/prompt");
    ensure!(cancel.is_some() && cancel < second, "stopped, then sent: {seen:?}");
    Ok(Outcome::Pass)
}
