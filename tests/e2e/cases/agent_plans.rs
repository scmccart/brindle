//! An agent's plans (OpenSpec change `agents-plans`): a Markdown plan and
//! its removal on Windows, and a dismissal that holds until the agent
//! changes the plan, across a relaunch, each played by the fake ACP agent.
//! A plan's progress and its replay to another client are
//! `src/agent/view/tests/real_core/plans.rs`'s.

use serde_json::{Value, json};

use super::agent::{Script, answered, says, stop, waited};
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// A `send` step of a `session/update` whose `update` is `update`.
fn update(update: Value) -> String {
    format!("send {}", json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}))
}

/// A `send` step of ACP v1's unnamed plan, its `entries` as (text, status),
/// each at priority medium but the first, which is high.
fn plan(entries: &[(&str, &str)]) -> String {
    let entries: Vec<Value> = entries
        .iter()
        .enumerate()
        .map(|(at, (content, status))| {
            json!({"content": content, "status": status, "priority": if at == 0 { "high" } else { "medium" }})
        })
        .collect();
    update(json!({"sessionUpdate": "plan", "entries": entries}))
}

/// A plan of three steps (read, fix, run the tests) with these statuses.
fn steps(statuses: [&str; 3]) -> String {
    plan(&[("Read the test", statuses[0]), ("Fix it", statuses[1]), ("Run the tests", statuses[2])])
}

/// The `--- plan` lines, without their `plan `.
fn plan_lines(out: &Output) -> Vec<&str> {
    out.dump.agent.iter().filter_map(|line| line.strip_prefix("plan ")).collect()
}

/// The `--- plan-item` lines, without their `plan-item `.
fn plan_items(out: &Output) -> Vec<&str> {
    out.dump.agent.iter().filter_map(|line| line.strip_prefix("plan-item ")).collect()
}

/// What `--wait-for` waits for once the agent has said `text`.
fn said(text: &str) -> String {
    format!("agent {text:?}")
}

/// 7.2: a named Markdown plan with a path, its title its first heading,
/// opened by `toggle_agent_plan`; then the agent removes it. Only Windows
/// runs it (`windows-agent-plan`): on Linux, `agent-plan-markdown` was
/// covered in parts, its join held by `agent-plan-dismiss`, and the client
/// share is `src/agent/view/tests/real_core/plans.rs`'s
/// `a_markdown_plan_opens_by_its_action_and_goes_when_removed`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn markdown(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let content = "# Migration\n\nMove the config, then the state.";
    let profile = Script::initialized(&received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "plan_update",
            "plan": {"type": "markdown", "planId": "design", "content": content, "path": "/p/PLAN.md"}})))
        .step(says("Drafted."))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "plan_removed", "planId": "design"})))
        .step(says("Removed."))
        .step(stop("end_turn"))
        .profile(ctx, "markdown")?;
    let started = |label| Run::new(ctx, label).config(&profile).agent("Fake").first_prompt("hi").wait_for(&said("Drafted."));

    let out = started("shown").action("toggle_agent_plan").dump_when("open=yes").dump_at(8.0).run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out)
            == [r##"id="design" kind=markdown open=yes title="Migration" path="/p/PLAN.md" "# Migration\n\nMove the config, then the state.""##],
        "the Markdown plan: {:?}",
        out.dump.agent
    );
    ensure!(plan_items(&out).is_empty(), "no items for a text: {:?}", plan_items(&out));

    let out = started("removed").send("done").key("enter").wait_for(&said("Removed.")).dump_at(10.0).run()?;
    waited(&out)?;
    ensure!(plan_lines(&out).is_empty(), "removed, no line: {:?}", out.dump.agent);
    Ok(Outcome::Pass)
}

/// 7.3: a finished plan stays after the turn ends and after the next
/// prompt; `agent_dismiss_plan` removes it, the agent sending it again
/// unchanged doesn't bring it back, and it stays dismissed across a quit
/// and relaunch; sent with a status changed, it shows again.
// Holds the join for: agent-plan-markdown (docs/reference/e2e-audit-ledger.md).
pub fn dismiss(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let done = steps(["completed", "completed", "completed"]);
    let profile = Script::initialized(&received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(done.clone())
        .step(says("Hello!"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(says("Second."))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(done)
        .step(says("Unchanged."))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(steps(["completed", "completed", "cancelled"]))
        .step(says("Changed."))
        .step(stop("end_turn"))
        .profile(ctx, "dismiss")?;
    const FINISHED: &str = "done=3 total=3";

    let out = Run::new(ctx, "dismissed")
        .config(&profile)
        .agent("Fake")
        .keep_detached()
        .first_prompt("hi")
        .wait_for(&answered())
        .wait_for(FINISHED)
        .send("next")
        .key("enter")
        .wait_for(&said("Second."))
        // Still shown after the turn ended and the next prompt.
        .wait_for(FINISHED)
        .action("agent_dismiss_plan")
        .send("again")
        .key("enter")
        .wait_for(&said("Unchanged."))
        .dump_at(14.0)
        .run()?;
    waited(&out)?;
    ensure!(plan_lines(&out).is_empty(), "dismissed, and the unchanged plan kept away: {:?}", out.dump.agent);

    let out = Run::new(ctx, "relaunch").config(&profile).restore().keep_detached().wait_for(&said("Unchanged.")).dump_at(6.0).run()?;
    waited(&out)?;
    ensure!(plan_lines(&out).is_empty(), "still dismissed after a relaunch: {:?}", out.dump.agent);

    let out = Run::new(ctx, "changed")
        .config(&profile)
        .restore()
        .wait_for(&said("Unchanged."))
        .send("change")
        .key("enter")
        .dump_when(&said("Changed."))
        .dump_at(8.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out) == [r#"id="" kind=items done=2 total=3 open=no"#],
        "changed, shown again: {:?}",
        out.dump.agent
    );
    Ok(Outcome::Pass)
}
