//! An agent's plans (OpenSpec change `agents-plans`): the plan's line above
//! the prompt input following the agent, a Markdown plan and its removal,
//! a dismissal that holds until the agent changes the plan, a relaunch,
//! and `[agent] plan_details`, each played by the fake ACP agent.

use serde_json::{Value, json};

use super::agent::{READY, Script, answered, from_shell, gate, says, stop, touch, waited};
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// A `send` step of a `session/update` whose `update` is `update`.
fn update(update: Value) -> String {
    format!(
        "send {}",
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}})
    )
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
    plan(&[
        ("Read the test", statuses[0]),
        ("Fix it", statuses[1]),
        ("Run the tests", statuses[2]),
    ])
}

/// The `--- plan` lines, without their `plan `.
fn plan_lines(out: &Output) -> Vec<&str> {
    out.dump
        .agent
        .iter()
        .filter_map(|line| line.strip_prefix("plan "))
        .collect()
}

/// The `--- plan-item` lines, without their `plan-item `.
fn plan_items(out: &Output) -> Vec<&str> {
    out.dump
        .agent
        .iter()
        .filter_map(|line| line.strip_prefix("plan-item "))
        .collect()
}

/// What `--wait-for` waits for once the agent has said `text`.
fn said(text: &str) -> String {
    format!("agent {text:?}")
}

/// 7.1: the plan's line and its items follow the agent's updates, each
/// behind a gate, and the line is still there after a reply longer than
/// the zone.
pub fn progress(ctx: &Ctx) -> Result<Outcome> {
    let (one, two) = (gate(ctx, "one"), gate(ctx, "two"));
    let received = ctx.dir.join("received.jsonl");
    let long: String = (1..=80)
        .map(|n| format!("Line {n} of the reply.\n\n"))
        .collect();
    let profile = Script::initialized(&received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(steps(["in_progress", "pending", "pending"]))
        .step(format!("wait-file {}", one.display()))
        .step(steps(["completed", "in_progress", "pending"]))
        .step(format!("wait-file {}", two.display()))
        .step(steps(["completed", "completed", "in_progress"]))
        .step(says(&long))
        .step(says("Hello!"))
        .step(stop("end_turn"))
        .profile(ctx, "progress")?;
    let run = Run::new(ctx, "progress")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(r#"done=0 total=3 open=no current="Read the test""#);
    let run =
        from_shell(run, &touch(&one), true).wait_for(r#"done=1 total=3 open=no current="Fix it""#);
    // The reply is one message, so the turn's end says it has all come.
    let out = from_shell(run, &touch(&two), false)
        .wait_for("turn=ended:end_turn")
        .dump_at(16.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out) == [r#"id="" kind=items done=2 total=3 open=no current="Run the tests""#],
        "the line after the long reply: {:?}",
        out.dump.agent
    );
    ensure!(
        plan_items(&out)
            == [
                r#"plan="" index=0 status=completed priority=high "Read the test""#,
                r#"plan="" index=1 status=completed priority=medium "Fix it""#,
                r#"plan="" index=2 status=in-progress priority=medium "Run the tests""#,
            ],
        "the items: {:?}",
        plan_items(&out)
    );
    Ok(Outcome::Pass)
}

/// 7.2: a named Markdown plan with a path, its title its first heading,
/// opened by `toggle_agent_plan`; then the agent removes it.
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
    let started = |label| {
        Run::new(ctx, label)
            .config(&profile)
            .agent("Fake")
            .first_prompt("hi")
            .wait_for(&said("Drafted."))
    };

    let out = started("shown")
        .action("toggle_agent_plan")
        .wait_for("open=yes")
        .dump_at(8.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out)
            == [
                r##"id="design" kind=markdown open=yes title="Migration" path="/p/PLAN.md" "# Migration\n\nMove the config, then the state.""##
            ],
        "the Markdown plan: {:?}",
        out.dump.agent
    );
    ensure!(
        plan_items(&out).is_empty(),
        "no items for a text: {:?}",
        plan_items(&out)
    );

    let out = started("removed")
        .send("done")
        .key("enter")
        .wait_for(&said("Removed."))
        .dump_at(10.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out).is_empty(),
        "removed, no line: {:?}",
        out.dump.agent
    );
    Ok(Outcome::Pass)
}

/// 7.3: a finished plan stays after the turn ends and after the next
/// prompt; `agent_dismiss_plan` removes it, the agent sending it again
/// unchanged doesn't bring it back, and it stays dismissed across a quit
/// and relaunch; sent with a status changed, it shows again.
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
    ensure!(
        plan_lines(&out).is_empty(),
        "dismissed, and the unchanged plan kept away: {:?}",
        out.dump.agent
    );

    let out = Run::new(ctx, "relaunch")
        .config(&profile)
        .restore()
        .keep_detached()
        .wait_for(&said("Unchanged."))
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out).is_empty(),
        "still dismissed after a relaunch: {:?}",
        out.dump.agent
    );

    let out = Run::new(ctx, "changed")
        .config(&profile)
        .restore()
        .wait_for(&said("Unchanged."))
        .send("change")
        .key("enter")
        .wait_for(&said("Changed."))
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

/// 7.4: quit mid-plan and relaunch, and the restored zone shows the same
/// plan.
pub fn restore(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = Script::initialized(&received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(steps(["completed", "in_progress", "pending"]))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "restore")?;
    let line = r#"done=1 total=3 open=no current="Fix it""#;
    let out = Run::new(ctx, "mid-plan")
        .config(&profile)
        .agent("Fake")
        .keep_detached()
        .first_prompt("hi")
        .wait_for(line)
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    let (before, items) = (plan_lines(&out).join("\n"), plan_items(&out).join("\n"));
    ensure!(
        before.contains(line) && !items.is_empty(),
        "the plan: {:?}",
        out.dump.agent
    );

    let out = Run::new(ctx, "relaunch")
        .config(&profile)
        .restore()
        .wait_for(line)
        .wait_for(READY)
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out).join("\n") == before,
        "restored: {:?}, before {before:?}",
        plan_lines(&out)
    );
    ensure!(
        plan_items(&out).join("\n") == items,
        "its items: {:?}",
        plan_items(&out)
    );
    ensure!(
        out.dump.agent_field("turn") == Some("working"),
        "mid-turn still: {:?}",
        out.dump.agent
    );
    Ok(Outcome::Pass)
}

/// 7.5: `plan_details = "open"` shows the items at once; `toggle_agent_plan`
/// closes it and it stays closed across an update; a bad value shows the
/// config line.
pub fn settings(ctx: &Ctx) -> Result<Outcome> {
    let next = gate(ctx, "next");
    let received = ctx.dir.join("received.jsonl");
    let profile = Script::initialized(&received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(steps(["in_progress", "pending", "pending"]))
        .step(format!("wait-file {}", next.display()))
        .step(steps(["completed", "in_progress", "pending"]))
        .step(says("Hello!"))
        .step(stop("end_turn"))
        .profile(ctx, "settings")?;
    let config = format!("\n[agent]\nplan_details = \"open\"\n{profile}");
    let started = |label| {
        Run::new(ctx, label)
            .config(&config)
            .agent("Fake")
            .first_prompt("hi")
    };

    let out = started("open")
        .wait_for("done=0 total=3 open=yes")
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out)
            .iter()
            .all(|line| line.contains(" open=yes")),
        "open at once: {:?}",
        out.dump.agent
    );

    let run = started("closed")
        .wait_for("done=0 total=3 open=yes")
        .action("toggle_agent_plan")
        .wait_for("open=no");
    let out = from_shell(run, &touch(&next), true)
        .wait_for(&answered())
        .dump_at(10.0)
        .run()?;
    waited(&out)?;
    ensure!(
        plan_lines(&out) == [r#"id="" kind=items done=1 total=3 open=no current="Fix it""#],
        "closed by hand, still closed after the update: {:?}",
        out.dump.agent
    );

    // A config that doesn't load is the defaults', so no `Fake` profile: a
    // terminal tab (the implicit `Shell`) shows the line.
    let out = Run::new(ctx, "bad")
        .config("\n[agent]\nplan_details = \"wide\"\n")
        .dump_at(3.0)
        .run()?;
    let line = out.dump.config.as_deref().unwrap_or_default();
    ensure!(
        line.contains("agent.plan_details") && line.contains("`open` or `closed`"),
        "config line {:?}",
        out.dump.config
    );
    Ok(Outcome::Pass)
}
