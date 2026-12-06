//! An agent's plans on a real core (OpenSpec change `e2e-move-down`, task
//! 3.6): ACP v1's `plan` updates and a named Markdown plan through the
//! client into the zone's plan lines, live, removed, and again after a
//! second client attaches the session mid-turn. The zone, its script's
//! gates and its dump are [`Real`]'s.

use serde_json::json;

use super::sessions::{WORKING, lines};
use super::*;

/// A `send` step of ACP v1's unnamed plan, its `entries` as (text, status),
/// each at priority medium but the first, which is high.
fn plan(entries: &[(&str, &str)]) -> String {
    let entries: Vec<Value> = entries
        .iter()
        .enumerate()
        .map(|(at, (content, status))| json!({"content": content, "status": status, "priority": if at == 0 { "high" } else { "medium" }}))
        .collect();
    update(&json!({"sessionUpdate": "plan", "entries": entries}).to_string())
}

/// A plan of three steps (read, fix, run the tests) with these statuses.
fn steps(statuses: [&str; 3]) -> String {
    plan(&[("Read the test", statuses[0]), ("Fix it", statuses[1]), ("Run the tests", statuses[2])])
}

/// The `--- plan` and `--- plan-item` lines, in order.
fn plan_lines(dump: &str) -> Vec<&str> {
    lines(dump, "--- plan")
}

/// `agent-plan-progress`: the unnamed plan's line follows the agent's three
/// updates through the client, each behind a gate, and after a reply
/// longer than the zone it reads two of three done, the current step the
/// last, with an item line per step (statuses completed, completed,
/// in-progress; priority high, then medium).
#[test]
fn the_plan_line_follows_each_update_the_client_delivers() {
    let long: String = (1..=80).map(|n| format!("Line {n} of the reply.\n\n")).collect();
    let Some(mut real) = Real::new("plan", Some("hi"), None, |files| {
        let mut script = ready_script(files);
        script.extend([
            "expect session/prompt".into(),
            steps(["in_progress", "pending", "pending"]),
            wait_file(&files.gate("one")),
            steps(["completed", "in_progress", "pending"]),
            wait_file(&files.gate("two")),
            steps(["completed", "completed", "in_progress"]),
            says(&long),
            says("Hello!"),
            stop("end_turn"),
        ]);
        script
    }) else {
        return;
    };
    real.until(&[r#"done=0 total=3 open=no current="Read the test""#]);
    real.open("one");
    real.until(&[r#"done=1 total=3 open=no current="Fix it""#]);
    real.open("two");
    let dump = real.until(&[ENDED]);
    let expected = [
        r#"--- plan id="" kind=items done=2 total=3 open=no current="Run the tests""#,
        r#"--- plan-item plan="" index=0 status=completed priority=high "Read the test""#,
        r#"--- plan-item plan="" index=1 status=completed priority=medium "Fix it""#,
        r#"--- plan-item plan="" index=2 status=in-progress priority=medium "Run the tests""#,
    ];
    assert_eq!(plan_lines(&dump), expected, "{dump}");
    assert_eq!(real.delivered("plan"), 3, "{:?}", real.kinds());
    real.stop();
}

/// `agent-plan-restore`'s client half (the relaunch's is held by
/// `agent-quit-restore`): a second client attaching the session mid-plan
/// and mid-turn, after the zone let it go as a quit does, shows the same
/// plan line and items from the core's replay, the turn still working.
#[test]
fn a_plan_shows_again_after_another_client_attaches_mid_turn() {
    let Some(mut real) = Real::new("plan-attach", Some("hi"), None, |files| {
        let mut script = ready_script(files);
        script.extend(["expect session/prompt".into(), steps(["completed", "in_progress", "pending"]), wait_file(&files.gate("never"))]);
        script
    }) else {
        return;
    };
    let line = r#"done=1 total=3 open=no current="Fix it""#;
    let dump = real.until(&[line]);
    let before: Vec<String> = plan_lines(&dump).into_iter().map(str::to_string).collect();
    assert_eq!(before.len(), 4, "the plan and its items: {dump}");
    real.attach_again(&format!("other-{}", std::process::id()));
    let dump = real.until(&[line, WORKING]);
    assert_eq!(plan_lines(&dump), before, "{dump}");
    assert_eq!(real.delivered("plan"), 1, "the replay's plan: {:?}", real.kinds());
    assert_eq!(real.sent("session/prompt"), 1, "the prompt was sent again");
    real.stop();
}

/// `windows-agent-plan`'s client share (its registration is in `win.rs`):
/// a named Markdown plan with a path, through the client, is one plan line
/// with its title (its first heading) and path, closed until Toggle Agent
/// Plan opens it, with no items; after the agent's `plan_removed`, which
/// the next prompt's turn sends, there is no plan line.
#[test]
fn a_markdown_plan_opens_by_its_action_and_goes_when_removed() {
    let content = "# Migration\n\nMove the config, then the state.";
    let Some(mut real) = Real::new("plan-md", Some("hi"), None, |files| {
        let plan = json!({"type": "markdown", "planId": "design", "content": content, "path": "/p/PLAN.md"});
        let mut script = ready_script(files);
        script.extend([
            "expect session/prompt".into(),
            update(&json!({"sessionUpdate": "plan_update", "plan": plan}).to_string()),
            says("Drafted."),
            stop("end_turn"),
            "expect session/prompt".into(),
            update(&json!({"sessionUpdate": "plan_removed", "planId": "design"}).to_string()),
            says("Removed."),
            stop("end_turn"),
        ]);
        script
    }) else {
        return;
    };
    let dump = real.until(&["agent \"Drafted.\"", ENDED]);
    let closed = format!(r#"--- plan id="design" kind=markdown open=no title="Migration" path="/p/PLAN.md" {content:?}"#);
    assert_eq!(plan_lines(&dump), [closed.as_str()], "{dump}");
    real.cx.dispatch_action(ToggleAgentPlan);
    let dump = real.until(&["kind=markdown open=yes"]);
    let open = format!(r#"--- plan id="design" kind=markdown open=yes title="Migration" path="/p/PLAN.md" {content:?}"#);
    assert_eq!(plan_lines(&dump), [open.as_str()], "no items for a text: {dump}");

    real.cx.simulate_input("done");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Removed.\""]);
    assert!(plan_lines(&dump).is_empty(), "removed, no line: {dump}");
    assert_eq!(real.delivered("plan_removed"), 1, "{:?}", real.kinds());
    real.stop();
}
