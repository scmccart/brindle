//! An agent's earlier conversations (OpenSpec change `agents-session-list`):
//! `brindle agent -c` and `-r`, each played by the fake ACP agent answering
//! `session/list`. The conversations palette, the choosing screen, and their
//! failures are `src/workspace/window_tests/agents.rs`'s (OpenSpec change
//! `e2e-move-down`, task 4.4).

use std::path::Path;

use serde_json::{Value, json};

use super::agent::{READY, Script, recorded_count, sessions_listed, waited};
use super::cli::usage_refusal;
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// `agentCapabilities` offering `session/list` and `session/resume`.
const LISTS: &str = r#"{"sessionCapabilities":{"list":{},"resume":{}}}"#;

/// What `--wait-for` waits for once the palette has listed.
const LISTED: &str = "state=listed";

/// The case directory, where every agent here works and every listed
/// conversation was had.
fn dir(ctx: &Ctx) -> String {
    ctx.dir.display().to_string()
}

/// A conversation of the case directory, as `session/list` gives one.
fn entry(ctx: &Ctx, id: &str, title: Option<&str>) -> Value {
    let mut entry = json!({ "sessionId": id, "cwd": dir(ctx) });
    if let Some(title) = title {
        entry["title"] = json!(title);
    }
    entry
}

/// A `respond` step answering `session/list` with `sessions` and `next`.
fn listed(sessions: Vec<Value>, next: Option<&str>) -> String {
    let mut result = json!({ "sessions": sessions });
    if let Some(next) = next {
        result["nextCursor"] = json!(next);
    }
    format!("respond {result}")
}

/// An agent started to choose: it lists `sessions`, then continues the
/// one chosen by `session/resume`.
fn chooser(received: &Path, sessions: Vec<Value>) -> Script {
    Script::initialized(received, LISTS)
        .step("expect session/list")
        .step(listed(sessions, None))
        .step("expect session/resume")
        .step("respond {}")
}

/// The `--- prompt` line of the agent zone, without its prefix.
fn prompt_line(out: &Output) -> &str {
    out.dump
        .agent
        .iter()
        .find_map(|line| line.strip_prefix("prompt "))
        .unwrap_or("")
}

/// Whether the agent's record has `method` with `id` as its `sessionId`.
fn continued_with(received: &Path, method: &str, id: &str) -> bool {
    let text = std::fs::read_to_string(received).unwrap_or_default();
    text.lines().any(|l| {
        l.contains(&format!("\"method\":\"{method}\""))
            && l.contains(&format!("\"sessionId\":\"{id}\""))
    })
}

/// 7.4 for both platforms: `brindle agent Fake -c` continues the first
/// listed conversation, with one start of the agent. Its Windows case,
/// `windows-agent-continue-latest`, goes once the Windows job runs
/// `src/workspace/window_tests/agents.rs::an_agent_launched_to_continue_resumes_the_first_listed_conversation`.
pub fn continue_latest(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("latest.jsonl");
    let profile = chooser(
        &received,
        vec![entry(ctx, "c1", Some("First")), entry(ctx, "c2", None)],
    )
    .profile(ctx, "latest")?;
    let out = Run::new(ctx, "latest")
        .config(&profile)
        .agent("Fake")
        .arg("-d")
        .arg(&dir(ctx))
        .arg("-c")
        .dump_when(READY)
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent_field("state") == Some("ready"),
        "{:?}",
        out.dump.agent
    );
    ensure!(
        continued_with(&received, "session/resume", "c1"),
        "the first listed wasn't continued"
    );
    ensure!(
        recorded_count(&received, "initialize") == 1
            && recorded_count(&received, "session/new") == 0,
        "one start, no new conversation"
    );
    Ok(Outcome::Pass)
}

/// 7.4: `-c`, and with none listed the choosing screen with its reason,
/// then New conversation; `-r` opening the list on the zone, a choice
/// taken in it, escape leaving the choosing screen; `-c -r` a usage error;
/// a quit while choosing leaving nothing to restore.
pub fn cli(ctx: &Ctx) -> Result<Outcome> {
    continue_latest(ctx)?;
    let none = |received: &Path, label: &'static str| -> Result<String> {
        Script::initialized(received, LISTS)
            .step("expect session/list")
            .step(listed(Vec::new(), None))
            .step("expect session/new")
            .step(r#"respond {"sessionId":"s9"}"#)
            .profile(ctx, label)
    };
    let received = ctx.dir.join("none.jsonl");
    let reason = "reason=\"no earlier conversation in ";
    let out = Run::new(ctx, "none")
        .config(&none(&received, "none")?)
        .agent("Fake")
        .arg("-d")
        .arg(&dir(ctx))
        .arg("-c")
        .wait_for(reason)
        .key("tab")
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent_field("state") == Some("choosing"),
        "{:?}",
        out.dump.agent
    );
    ensure!(
        prompt_line(&out).contains(reason)
            && prompt_line(&out).ends_with("actions=conversations,new"),
        "{:?}",
        out.dump.agent
    );
    ensure!(
        out.dump.focus_stop.as_deref() == Some("conversations"),
        "{:?}",
        out.dump.focus_stop
    );
    let received = ctx.dir.join("anew.jsonl");
    let out = Run::new(ctx, "anew")
        .config(&none(&received, "anew")?)
        .agent("Fake")
        .arg("-d")
        .arg(&dir(ctx))
        .arg("-c")
        .wait_for(reason)
        .key("tab")
        .key("tab")
        .key("enter")
        .dump_when(READY)
        .dump_at(7.0)
        .run()?;
    waited(&out)?;
    ensure!(
        recorded_count(&received, "session/new") == 1,
        "New conversation started one"
    );

    let list = |label: &'static str| -> Result<Run<'_>> {
        let received = ctx.dir.join(format!("{label}.jsonl"));
        let profile =
            chooser(&received, vec![entry(ctx, "c1", Some("First"))]).profile(ctx, label)?;
        Ok(Run::new(ctx, label)
            .config(&profile)
            .agent("Fake")
            .arg("-d")
            .arg(&dir(ctx))
            .arg("-r")
            .wait_for(LISTED))
    };
    let out = list("resume")?
        .action("picker_confirm")
        .dump_when(READY)
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.tabs.len() == 1 && out.dump.zones.is_none(),
        "taken in the tab: {:?}",
        out.dump.tabs
    );
    ensure!(
        continued_with(&ctx.dir.join("resume.jsonl"), "session/resume", "c1"),
        "c1 wasn't resumed"
    );
    let out = list("escape")?.key("escape").dump_at(5.0).run()?;
    waited(&out)?;
    ensure!(
        out.dump.palette.is_empty() && out.dump.agent_field("state") == Some("choosing"),
        "{:?} {:?}",
        out.dump.palette,
        out.dump.agent
    );
    ensure!(
        prompt_line(&out).contains("reason=\"choose a conversation, or start a new one\""),
        "{:?}",
        out.dump.agent
    );

    let said = usage_refusal(
        ctx,
        "both",
        &ctx.dir.join("config.toml"),
        &["agent", "Fake", "-c", "-r"],
    )?;
    ensure!(said.contains("-c and -r can't be given together"), "{said}");

    // A quit while choosing closes the session: nothing is left detached.
    let out = list("quit")?
        .key("escape")
        .dump_at(4.0)
        .keep_detached()
        .run()?;
    waited(&out)?;
    sessions_listed(ctx, 0)?;
    Ok(Outcome::Pass)
}
