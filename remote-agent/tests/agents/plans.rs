// OpenSpec change `agents-plans`, tasks 3.1–3.3: the agent's plans through
// a real core and holder.

use super::*;

/// The log's plans as `id done/total` (or `id markdown`), in order.
fn plans_of(log: &Transcript) -> Vec<String> {
    log.plans().iter().map(|plan| format!("{} {}", plan.id, plan_progress(plan))).collect()
}

fn plans_are(wanted: &'static [&'static str]) -> impl FnMut(&Transcript) -> bool {
    move |log| plans_of(log) == wanted
}

/// Task 3.1: each update replaces the plan the client holds, a named plan
/// is removed by its id, a finished plan stays through a new prompt, and a
/// client that attaches later is replayed the plans.
#[test]
fn a_plan_reaches_the_client_each_update_replacing_it_and_a_later_attach_gets_it() {
    let (mut dir, mut client) = agent_core("agent-plans", &[]);
    let (mut script, _) = started(&dir.path, "plans");
    script
        .step("expect session/prompt")
        .step(plan(&[("Read the test", "in_progress"), ("Fix it", "pending")]))
        .step(named_plan("design", &[("Sketch", "pending")]))
        .step(plan(&[("Read the test", "completed"), ("Fix it", "in_progress")]))
        .step(plan_removed("design"))
        .step(plan(&[("Read the test", "completed"), ("Fix it", "completed")]))
        .step(said("done"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("again"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(plans_of(&log), [" 2/2"]);
    assert_in_order(&client.events(id), &[
        r#"plan "" 0/2"#,
        r#"plan "design" 0/1"#,
        r#"plan "" 1/2"#,
        r#"plan removed "design""#,
        r#"plan "" 2/2"#,
    ]);
    // Finished, it stays through the next prompt and its turn.
    client.prompt(id, "two").unwrap();
    let live = client.transcript_until(id, "has the second turn's end", ended(2));
    assert_eq!(plans_of(&live), [" 2/2"]);
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(later.transcript(id), live);
    assert_eq!(later.events(id).iter().filter(|event| kind(event) == "plan").count(), 1);
}

/// Task 3.1: a dismissal reaches the attached client and a later one's
/// replay, the agent isn't told, the plan stays away when the agent sends
/// it unchanged and comes back when the agent changes it; dismissing all,
/// and a plan the session doesn't hold.
#[test]
fn a_dismissed_plan_stays_away_until_the_agent_changes_it() {
    let (mut dir, mut client) = agent_core("agent-plans-dismiss", &[]);
    let (mut script, record) = started(&dir.path, "dismiss");
    script
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Fix it", "in_progress")]))
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Fix it", "in_progress")]))
        .step(said("same"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Fix it", "completed")]))
        .step(said("changed"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "has the first turn's end", |log| {
        matches!(log.turn(), TurnState::Ended { .. }) && log.plans().len() == 2
    });
    assert_eq!(plans_of(&log), ["steps 0/1", "design markdown"]);

    client.dismiss_plan(id, Some("steps")).unwrap();
    client.transcript_until(id, "has put the checklist away", plans_are(&["design markdown"]));
    assert!(client.events(id).iter().any(|event| shape(event) == r#"plan removed "steps""#));
    assert_eq!(
        client.dismiss_plan(id, Some("steps")).unwrap_err().message,
        format!("session {id}: the session has no plan \"steps\"")
    );
    // The agent isn't told.
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt"]);
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(plans_of(&later.transcript(id)), ["design markdown"]);
    // Sent unchanged, it stays away.
    later.prompt(id, "two").unwrap();
    // (The first turn said nothing, so this is the agent's first message.)
    let log = later.transcript_until(id, "has the second turn's end", ended(1));
    assert_eq!(plans_of(&log), ["design markdown"]);
    // Every plan put away, then none left to put away.
    later.dismiss_plan(id, None).unwrap();
    later.transcript_until(id, "holds no plan", plans_are(&[]));
    assert_eq!(
        later.dismiss_plan(id, None).unwrap_err().message,
        format!("session {id}: the session has no plan")
    );
    // Changed, it is back.
    later.prompt(id, "three").unwrap();
    let log = later.transcript_until(id, "has the third turn's end", ended(2));
    assert_eq!(plans_of(&log), ["steps 1/1"]);
    assert_eq!(prompts(&record), ["one", "two", "three"]);
}

/// A detached session whose agent sent an unnamed plan and checklist
/// `steps` in its first turn, `steps` then dismissed, and that sends
/// `steps` unchanged in its second turn. Gives the session, its agent's
/// pid and the log.
fn with_a_dismissed_plan(client: &mut TestClient, dir: &mut TempDir, name: &str) -> (SessionId, u32, Transcript) {
    let (mut script, _) = started(&dir.path, name);
    script
        .step("expect session/prompt")
        .step(plan(&[("Fix it", "in_progress")]))
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(said("same"))
        .step(stop("end_turn"));
    let (id, pid) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's plans", |log| {
        matches!(log.turn(), TurnState::Ended { .. }) && log.plans().len() == 2
    });
    client.dismiss_plan(id, Some("steps")).unwrap();
    let log = client.transcript_until(id, "has put the checklist away", plans_are(&[" 0/1"]));
    listed(client, id);
    (id, pid, log)
}

/// Task 3.2: the plans and the dismissed record survive a core kill.
#[test]
fn plans_and_a_dismissal_survive_a_core_kill() {
    let token = "token-agent-plans-kill";
    let (mut dir, mut client) = agent_core("agent-plans-kill", &[]);
    let (id, pid, before) = with_a_dismissed_plan(&mut client, &mut dir, "plans-kill");

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(client.transcript(id), before);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn's end", ended(1));
    assert_eq!(plans_of(&log), [" 0/1"], "the dismissed checklist stays away");
}

/// Task 3.3: the plans stay through the agent's exit, a stopped agent's
/// plan can be dismissed, and a Continue by resume keeps them.
#[test]
fn plans_stay_through_an_exit_and_a_continue_by_resume() {
    let (mut dir, mut client) = agent_core("agent-plans-resume", &[]);
    let (mut script, _) = continuable(&dir.path, "plans-resume", RESUME_AND_LOAD);
    script
        .step("expect session/prompt")
        .step(plan(&[("Fix it", "completed")]))
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(said("first"))
        .step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    gate.open();
    let log = kept(&mut client, id, "has the agent's exit", agent_exited);
    assert_eq!(plans_of(&log), [" 1/1", "design markdown"]);
    client.dismiss_plan(id, Some("design")).unwrap();
    client.transcript_until(id, "has put the text away", plans_are(&[" 1/1"]));

    let (mut again, _) = initialized(&dir.path, "plans-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(said("second"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(plans_of(&log), [" 1/1"]);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn", ended(2));
    assert_eq!(plans_of(&log), [" 1/1"], "the dismissed text sent unchanged stays away");
}

/// Task 3.3: a muted `session/load` replay leaves one copy of each plan,
/// brings back no dismissed one, and isn't counted among the updates it
/// left out.
#[test]
fn a_muted_loads_replayed_plans_apply_once_uncounted() {
    let (mut dir, mut client) = agent_core("agent-plans-load", &[]);
    let (mut script, _) = continuable(&dir.path, "plans-load", LOAD_ONLY);
    script
        .step("expect session/prompt")
        .step(plan(&[("Fix it", "in_progress")]))
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(said("first"))
        .step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    gate.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);
    client.dismiss_plan(id, Some("steps")).unwrap();
    client.transcript_until(id, "has put the checklist away", plans_are(&[" 0/1"]));

    let (mut again, _) = initialized(&dir.path, "plans-load-again", LOAD_ONLY);
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(plan(&[("Fix it", "in_progress")]))
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(said("first"))
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(plans_of(&log), [" 0/1"]);
    assert_eq!(says(&log), ["user: one", "agent: first"]);
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 2 updates wasn't shown")
    );
}

/// Task 3.3: a load into a fresh log (a conversation continued by a new
/// session) rebuilds the plans from its replay.
#[test]
fn a_load_into_a_fresh_log_rebuilds_the_plans() {
    let (mut dir, mut client) = agent_core("agent-plans-fresh", &[]);
    let (mut script, _) = initialized(&dir.path, "plans-fresh", RESUME_AND_LOAD);
    script
        .step("expect session/load")
        .step(user_said("hi"))
        .step(plan(&[("Fix it", "completed"), ("Ship it", "pending")]))
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(said("hello"))
        .step("respond {}");
    let cwd = dir.path.display().to_string();
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd, kept: Vec::new() }),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(plans_of(&log), [" 1/2", "design markdown"]);
    let design = log.plan("design").expect("the text");
    assert!(matches!(&design.body, brindle_transcript::PlanBody::Markdown { text, path: Some(path), cut: false }
        if text == "# Migration" && path == "/p/PLAN.md"));
}

/// Task 3.3: a client attaching to a conversation longer than a page gets
/// the newest page of entries and the plans whole.
#[test]
fn an_attach_to_a_long_conversation_gets_the_plans_whole() {
    let (mut dir, mut client) = agent_core("agent-plans-page", &[]);
    let (mut script, _) = started(&dir.path, "plans-page");
    script.step("expect session/prompt").step(plan(&[("Fix it", "in_progress")]));
    long_reply(&mut script, MESSAGES, MESSAGE_BYTES);
    script.step(markdown_plan("design", "# Migration", "/p/PLAN.md")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "talk").unwrap();
    let live = client.transcript_until(id, "has the turn's end", |log| {
        said_all(MESSAGES)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(plans_of(&live), [" 0/1", "design markdown"]);
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let page = later.transcript(id);
    assert!(page.window().is_some(), "a 4 MiB log is paged");
    assert_eq!(page.plans(), live.plans());
    let whole = later.fetch_to_start(id);
    assert_eq!(whole.plans(), live.plans(), "a fetch brings no plan twice");
}
