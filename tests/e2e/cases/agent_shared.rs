//! Shared agent processes (OpenSpec change `agents-shared-process`): two
//! zones of one agent profile run as two ACP sessions of one fake agent
//! process, through `main`, the window, the client, and a real core. (Which
//! process a start joins, routing, leaving, and warmth are the core's
//! pure policy and real-role tests: `remote-agent/tests/agents/shared_process.rs`.)

use std::path::Path;

use serde_json::json;

use super::agent::{Script, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// `agentCapabilities` of an agent that closes its conversations, so a
/// zone leaving a shared process sends `session/close`.
const CLOSES: &str = r#"{"sessionCapabilities":{"close":{}}}"#;

/// A `send` step of an agent message chunk saying `text` in ACP session
/// `session`.
fn says_in(session: &str, text: &str) -> String {
    let update = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}});
    format!("send {update}")
}

/// The agent sessions `brindle-remote list --json` shows in the case's
/// server: each one's id and pid.
fn agent_sessions(ctx: &Ctx) -> Result<Vec<(u64, u64)>> {
    let out = std::process::Command::new(&ctx.helper)
        .args(["list", "--json"])
        .env("BRINDLE_SERVER_DIR", &ctx.server_dir)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("running {}: {e}", ctx.helper.display()))?;
    ensure!(out.status.success(), "brindle-remote list --json: {}", String::from_utf8_lossy(&out.stderr).trim());
    let listed: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("list --json {:?}: {e}", String::from_utf8_lossy(&out.stdout)))?;
    Ok(listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|session| !session["agent"].is_null())
        .filter_map(|session| Some((session["session"].as_u64()?, session["pid"].as_u64()?)))
        .collect())
}

/// Whether process `pid` still runs.
fn alive(pid: u64) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// `agent-shared-process`: a prompt in a `Fake` zone and one in its split
/// are both answered by one agent process (one `initialize`, and both
/// zones' sessions listed with one pid); `/exit` in the split sends its
/// conversation's `session/close` and leaves the first zone answering; and
/// once the last zone's session is closed (the run's quit leaves it
/// detached, and the harness closes it) no agent is left: the core, with
/// no session and no client, ends the process it kept warm.
pub fn shared_process(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let profile = Script::initialized(&record, CLOSES)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect-in s1 session/prompt")
        .step(says_in("s1", "One"))
        .step(r#"respond-in s1 {"stopReason":"end_turn"}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#)
        .step("expect-in s2 session/prompt")
        .step(says_in("s2", "Two"))
        .step(r#"respond-in s2 {"stopReason":"end_turn"}"#)
        .step("expect-in s2 session/close")
        .step("respond-in s2 {}")
        .step("expect-in s1 session/prompt")
        .step(says_in("s1", "Three"))
        .step(stop("end_turn"))
        .profile(ctx, "shared")?;
    let both = Run::new(ctx, "both")
        .config(&profile)
        .agent("Fake")
        .first_prompt("one")
        .keep_detached()
        .wait_for("agent \"One\"")
        .action("split_agent_right")
        .wait_for("conversation entries=0")
        .send("two")
        .key("enter")
        .dump_when("agent \"Two\"")
        .dump_at(20.0)
        .run()?;
    waited(&both)?;
    ensure!(both.dump.zones.as_deref() == Some("count=2 active=2"), "zones: {:?}", both.dump.zones);
    let listed = agent_sessions(ctx)?;
    ensure!(listed.len() == 2, "two agent sessions: {listed:?}");
    let pid = listed[0].1;
    ensure!(pid != 0 && listed.iter().all(|(_, other)| *other == pid), "one agent pid for both: {listed:?}");
    let greeted = methods_sent(&record)?.iter().filter(|(method, _)| method == "initialize").count();
    ensure!(greeted == 1, "one initialize for both zones: {greeted}");

    let out = Run::new(ctx, "exit")
        .config(&profile)
        .restore()
        .wait_for_dump("--- zones count=2")
        .action("focus_zone_right")
        .send("/exit")
        .key("enter")
        .send("three")
        .key("enter")
        .dump_when("agent \"Three\"")
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.zones.is_none(), "one zone left: {:?}", out.dump.zones);
    let entries = out.dump.agent_entries();
    ensure!(entries.last() == Some(&"agent \"Three\""), "the first zone answers: {entries:?}");
    let closed = methods_sent(&record)?;
    ensure!(closed.iter().any(|(method, session)| method == "session/close" && session == "s2"), "the split's conversation closed: {closed:?}");

    // The run's quit left the first zone's session detached, which the
    // harness closed; the core then exits within seconds, ending the
    // process it kept warm.
    ctx.scale().poll(20.0, "no agent left", || Ok((!alive(pid)).then_some(())))?;
    Ok(Outcome::Pass)
}

/// Each message the agent was sent, as `(method, its sessionId)`.
fn methods_sent(record: &Path) -> Result<Vec<(String, String)>> {
    let text = std::fs::read_to_string(record).map_err(|e| format!("reading {}: {e}", record.display()))?;
    Ok(text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|message| {
            let method = message["method"].as_str().unwrap_or_default().to_string();
            let session = message["params"]["sessionId"].as_str().unwrap_or_default().to_string();
            (method, session)
        })
        .collect())
}
