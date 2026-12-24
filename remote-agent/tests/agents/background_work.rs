// --- Background work (OpenSpec change `agents-air-background-work`, tasks
// 4.1–4.3): subagent threads watched per connection, a thread's fetch and
// permission answer, a watch refused, a subagent kept through a core
// restart, a background task stopped and the goal paused and cleared
// through the agent, and a cancel with no turn while a subagent runs,
// through a real core and holder, the fake agent playing the captures'
// shapes (B2, B3, B10, B12).

use brindle_transcript::{ChildEnd, ChildState, GoalStatus, TaskState};

use super::support::fake_agent::{
    BACKGROUND_AIR, child_ask, child_said, declaring, goal, subagent, subagent_ended, task_spawned, task_state,
    update_on,
};
use super::*;

/// A script whose agent declares background work ([`BACKGROUND_AIR`]),
/// ready in `s1`; the test adds the rest. Gives it and its record.
fn background(dir: &Path, name: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = declaring(dir, name, RESUME_AND_LOAD, BACKGROUND_AIR);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    (script, record)
}

/// The state of the subagent on thread `thread`, as the main log holds it.
fn child_state(log: &Transcript, thread: u32) -> Option<ChildState> {
    log.child(brindle_transcript::ThreadId(thread)).map(|child| child.state.clone())
}

/// The log's entries, as `relayed: …`, `agent: …` and their kinds.
fn thread_says(log: &Transcript) -> Vec<String> {
    log.entries()
        .map(|(_, entry)| match entry {
            Entry::Relayed { text } => format!("relayed: {text}"),
            Entry::Agent { text, .. } => format!("agent: {text}"),
            Entry::Tool { .. } => "tool".to_owned(),
            Entry::Permission { .. } => "permission".to_owned(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_subagents_thread_streams_to_the_connection_that_watches_it_alone() {
    let (mut dir, mut client) = agent_core("agent-watch", &[]);
    assert!(client.welcome().background, "a protocol 4 core takes background work");
    let (mut script, _) = background(&dir.path, "watch");
    script
        .step("expect session/prompt")
        .step(subagent("c1", "Explore", "List the files."))
        .step(child_said("c1", "Found three."))
        .step(stop("end_turn"));
    let first = script.gate();
    script.step(child_said("c1", " Then a fourth."));
    let second = script.gate();
    script.step(child_said("c1", " And a fifth.")).step(subagent_ended("c1", "completed"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    // `backgroundSubagents`: the turn ends while the subagent runs.
    let log = client.transcript_until(id, "has its turn's end and a running subagent", |log| {
        child_state(log, 1) == Some(ChildState::Running) && *log.turn() == end(StopReason::EndTurn)
    });
    assert!(says(&log).iter().all(|line| !line.contains("Found")), "{:?}", says(&log));
    assert_eq!(client.thread_frames(id), 0, "nothing of a thread goes to a connection that doesn't watch it");

    assert_eq!(client.watch(id, Some(1)), Ok(false));
    assert_eq!(thread_says(&client.thread(id, 1)), ["relayed: List the files.", "agent: Found three."]);
    first.open();
    client.thread_until(id, 1, "has the subagent's next words", |log| {
        thread_says(log) == ["relayed: List the files.", "agent: Found three. Then a fourth."]
    });

    // Another connection takes the session: the watch was the first's,
    // and the second gets the main log alone until it watches.
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(child_state(&later.transcript(id), 1), Some(ChildState::Running));
    second.open();
    later.transcript_until(id, "has the subagent's end", |log| {
        child_state(log, 1) == Some(ChildState::Ended { end: ChildEnd::Completed })
    });
    // Its words came before its end, and went to no one.
    assert_eq!(later.thread_frames(id), 0);
    assert_eq!(later.watch(id, Some(1)), Ok(false));
    let thread = later.thread(id, 1);
    assert_eq!(
        thread_says(&thread),
        ["relayed: List the files.", "agent: Found three. Then a fourth. And a fifth."]
    );
    assert_eq!(*thread.turn(), end(StopReason::EndTurn));

    // A fetch of the thread's older entries reads its own log.
    let newest = thread.entries().last().map(|(entry, _)| entry.0).expect("an entry");
    let (events, more) = later.fetch_in(id, Some(1), newest, 1).unwrap();
    assert!(!more, "the relayed prompt is its first entry");
    let mut older = Transcript::new();
    for event in &events {
        older.apply(event).unwrap();
    }
    assert_eq!(thread_says(&older), ["relayed: List the files."]);
    assert_eq!(later.watch(id, None), Ok(false));
}

#[test]
fn a_subagents_permission_request_is_answered_in_its_thread() {
    let (mut dir, mut client) = agent_core("agent-child-permission", &[]);
    let (mut script, record) = background(&dir.path, "child-permission");
    let call = json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_2", "title": "echo child", "kind": "execute",
                      "status": "pending", "_meta": {"claudeCode": {"toolName": "Bash", "parentToolUseId": "toolu_1"}}});
    script
        .step("expect session/prompt")
        .step(subagent("c1", "Run echo child", "Run echo child."))
        .step(update_on("c1", call))
        .step(child_ask("c1", "p1", "toolu_2"))
        .step(r#"expect-response "p1""#)
        .step(update_on("c1", json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_2", "status": "completed"})))
        .step(subagent_ended("c1", "completed"))
        .step(said("Both ran."))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    // The subagent waits, not the conversation's turn (decision 3).
    let log = client.transcript_until(id, "has a waiting subagent", |log| child_state(log, 1) == Some(ChildState::Blocked));
    assert_eq!(*log.turn(), TurnState::Working);
    assert!(permissions(&log).is_empty(), "the request is in the subagent's log");

    client.watch(id, Some(1)).unwrap();
    let thread = client.thread(id, 1);
    assert_eq!(thread_says(&thread), ["relayed: Run echo child.", "tool", "permission"]);
    let (entry, _) = permissions(&thread)[0];
    client.answer_in(id, 1, entry, Some("allow-once")).unwrap();
    let response = answered(&record, 1).remove(0);
    assert_eq!(outcome_sent(&response, "p1"), json!({"outcome": "selected", "optionId": "allow-once"}));
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(child_state(&log, 1), Some(ChildState::Ended { end: ChildEnd::Completed }));
    let thread = client.thread_until(id, 1, "has the request answered", |log| *log.turn() == end(StopReason::EndTurn));
    let outcome = permissions(&thread).into_iter().find_map(|(_, entry)| match entry {
        Entry::Permission { outcome, .. } => outcome,
        _ => None,
    });
    assert!(outcome.is_some(), "{thread:#?}");
    // Answered once: again it is refused.
    let refusal = client.answer_in(id, 1, entry, Some("allow-once")).unwrap_err();
    assert!(refusal.message.starts_with(&format!("session {id}: ")), "{}", refusal.message);
}

#[test]
fn a_watch_of_a_thread_not_held_is_refused_and_a_fifth_running_one_is_not() {
    let (mut dir, mut client) = agent_core("agent-watch-refused", &[]);
    let (mut script, _) = background(&dir.path, "watch-refused");
    script.step("expect session/prompt");
    for n in 1..=5 {
        script.step(subagent(&format!("c{n}"), "Worker", "Work."));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has five subagents", |log| log.children().len() == 5);
    // The fifth, started while four run, has a short log of its own
    // (`agents-breadcrumb-menus`, decision 5).
    assert_eq!(client.watch(id, Some(5)), Ok(false));
    let refusal = client.watch(id, Some(9)).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: no subagent thread 9"));
    let refusal = client.fetch_in(id, Some(9), 1, 1024).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: no subagent thread 9"));
    assert_eq!(client.watch(id, Some(4)), Ok(false));
    // Only the connection that has the session may watch it.
    let mut other = TestClient::hello(&dir.path, "other");
    let refusal = other.watch(id, Some(4)).unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
}

/// Task 3.6's real-process test, which waited for the fake agent's
/// subagents: a subagent's log and its waiting request survive a core
/// kill, and the next core takes the answer to the request.
#[test]
fn a_subagents_log_and_waiting_request_survive_a_core_kill() {
    let token = "token-agent-child-killed";
    let (mut dir, mut client) = agent_core("agent-child-killed", &[]);
    let (mut script, record) = background(&dir.path, "child-killed");
    script
        .step("expect session/prompt")
        .step(subagent("c1", "Run echo child", "Run echo child."))
        .step(child_said("c1", "Before the kill."))
        .step(child_ask("c1", "p1", "toolu_2"))
        .step(r#"expect-response "p1""#)
        .step(child_said("c1", " After the answer."))
        .step(subagent_ended("c1", "completed"))
        .step(stop("end_turn"));
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has a waiting subagent", |log| child_state(log, 1) == Some(ChildState::Blocked));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(child_state(&client.transcript(id), 1), Some(ChildState::Blocked));
    // Where it started is in the main log's page
    // (`agents-subagent-spawn-line`, task 2.5).
    let started = Entry::Subagent { thread: brindle_transcript::ThreadId(1) };
    assert_eq!(client.transcript(id).entries().filter(|(_, entry)| **entry == started).count(), 1);
    client.watch(id, Some(1)).unwrap();
    let thread = client.thread(id, 1);
    // The request names a call the log didn't hold, so it gets a line.
    assert_eq!(thread_says(&thread), ["relayed: Run echo child.", "agent: Before the kill.", "tool", "permission"]);
    let (entry, _) = permissions(&thread)[0];
    client.answer_in(id, 1, entry, Some("allow-once")).unwrap();
    let response = answered(&record, 1).remove(0);
    assert_eq!(outcome_sent(&response, "p1"), json!({"outcome": "selected", "optionId": "allow-once"}));
    client.transcript_until(id, "has the turn's end", |log| {
        child_state(log, 1) == Some(ChildState::Ended { end: ChildEnd::Completed }) && *log.turn() == end(StopReason::EndTurn)
    });
    let thread = client.thread(id, 1);
    assert_eq!(thread_says(&thread)[4..], ["agent:  After the answer.".to_owned()]);
}

/// `agents-breadcrumb-menus` task 3.1: a client that watches no subagent is
/// told of one's request, with the call it asks about, and again in its
/// replay after a core restart; its answer settles it, a second is refused,
/// and the session is listed blocked meanwhile, the main turn over.
#[test]
fn a_client_watching_nothing_is_told_of_a_subagents_request_and_again_after_a_restart() {
    let token = "token-agent-child-asks";
    let (mut dir, mut client) = agent_core("agent-child-asks", &[]);
    let (mut script, record) = background(&dir.path, "child-asks");
    let call = json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_2", "title": "Edit src/a.rs", "kind": "edit",
                      "status": "pending", "content": [{"type": "diff", "path": "/w/src/a.rs", "oldText": "a\n", "newText": "b\n"}]});
    script
        .step("expect session/prompt")
        .step(subagent("c1", "Plan", "Plan it."))
        .step(stop("end_turn"))
        .step(update_on("c1", call))
        .step(child_ask("c1", "p1", "toolu_2"))
        .step(r#"expect-response "p1""#)
        .step(child_said("c1", "Thanks."));
    let done = script.gate();
    script.step(subagent_ended("c1", "completed"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    /// The one ask's entry, its call's change checked.
    fn asked(log: &Transcript) -> u64 {
        let [ask] = log.asks() else { panic!("{:?}", log.asks()) };
        assert_eq!(ask.thread, brindle_transcript::ThreadId(1));
        assert!(matches!(&ask.request, Entry::Permission { title, .. } if title == "echo child"));
        assert!(matches!(&ask.call, Some(Entry::Tool { title, content, .. })
            if title == "Edit src/a.rs" && matches!(content.as_slice(), [ToolItem::Diff(_)])));
        ask.entry.0
    }
    let log = client.transcript_until(id, "is told of the request", |log| !log.asks().is_empty());
    let entry = asked(&log);
    assert_eq!(*log.turn(), end(StopReason::EndTurn));
    assert!(permissions(&log).is_empty(), "the main log holds none");
    assert_eq!(client.thread_frames(id), 0, "it watches no subagent");
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Blocked));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    assert_eq!(asked(&client.transcript(id)), entry, "the replay has it once");
    client.answer_in(id, 1, entry, Some("allow-once")).unwrap();
    let response = answered(&record, 1).remove(0);
    assert_eq!(outcome_sent(&response, "p1"), json!({"outcome": "selected", "optionId": "allow-once"}));
    client.transcript_until(id, "is told it is settled", |log| {
        log.asks().is_empty() && child_state(log, 1) == Some(ChildState::Running)
    });
    let refusal = client.answer_in(id, 1, entry, Some("reject")).unwrap_err();
    assert!(refusal.message.contains("already answered"), "{}", refusal.message);
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Done));
    done.open();
    client.transcript_until(id, "has the subagent's end", |log| {
        child_state(log, 1) == Some(ChildState::Ended { end: ChildEnd::Completed })
    });
}

#[test]
fn a_background_task_is_stopped_through_the_agent() {
    let (mut dir, mut client) = agent_core("agent-stop-task", &[]);
    let (mut script, record) = background(&dir.path, "stop-task");
    script
        .step("expect session/prompt")
        .step(task_spawned("b1", "Ping localhost"))
        .step(task_spawned("b2", "Watch the logs"))
        .step(stop("end_turn"))
        // B2: the state update, then the answer.
        .step("expect _session/async_task/stop")
        .step(task_state("b1", "stopped"))
        .step(r#"respond {"stopped":true}"#)
        .step("expect _session/async_task/stop")
        .step(r#"respond {"stopped":false}"#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has two running tasks", |log| {
        log.tasks().len() == 2 && *log.turn() == end(StopReason::EndTurn)
    });

    client.stop_task(id, "b1").unwrap();
    assert_eq!(sent(&record, "_session/async_task/stop", 0)["params"], json!({"sessionId": "s1", "asyncTaskId": "b1"}));
    assert_eq!(client.transcript(id).task("b1").map(|task| task.state), Some(TaskState::Stopped));
    // Refused without asking the agent.
    let refusal = client.stop_task(id, "b1").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: \"Ping localhost\" had already ended"));
    let refusal = client.stop_task(id, "nope").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: no background task nope"));
    // The agent declines.
    let refusal = client.stop_task(id, "b2").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent didn't stop \"Watch the logs\""));
    assert_eq!(methods(&record).iter().filter(|method| *method == "_session/async_task/stop").count(), 2);
    assert_eq!(client.transcript(id).task("b2").map(|task| task.state), Some(TaskState::Running));
}

#[test]
fn the_goal_is_paused_and_cleared_through_the_agent() {
    let (mut dir, mut client) = agent_core("agent-goal", &[]);
    let (mut script, record) = background(&dir.path, "goal");
    script
        .step(goal(Some(("List three fruits", "active", 10))))
        // B12: each action answered `{}`, with the new snapshot.
        .step("expect _session/goal")
        .step(goal(Some(("List three fruits", "paused", 20))))
        .step("respond {}")
        .step("expect _session/goal")
        .step(goal(None))
        .step("respond {}");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "has a goal", |log| log.goal().is_some());

    client.goal(id, client::GoalAction::Pause).unwrap();
    assert_eq!(sent(&record, "_session/goal", 0)["params"], json!({"sessionId": "s1", "action": "pause"}));
    assert_eq!(client.transcript(id).goal().map(|goal| goal.status), Some(GoalStatus::Paused));
    client.goal(id, client::GoalAction::Clear).unwrap();
    assert_eq!(sent(&record, "_session/goal", 1)["params"], json!({"sessionId": "s1", "action": "clear"}));
    assert_eq!(client.transcript(id).goal(), None);
    // With no goal held, refused without asking the agent.
    let refusal = client.goal(id, client::GoalAction::Resume).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent has no goal"));
    assert_eq!(methods(&record).iter().filter(|method| *method == "_session/goal").count(), 2);
}

/// Decision 8 and the user's answer to open question 5: a cancel with no
/// turn sends nothing, whatever runs in the background.
#[test]
fn a_cancel_with_no_turn_sends_nothing_while_a_subagent_runs() {
    let (mut dir, mut client) = agent_core("agent-cancel-background", &[]);
    let (mut script, _) = background(&dir.path, "cancel-background");
    let all = dir.path.join("cancel-background.all.jsonl");
    script
        .step(format!("record-all {}", all.display()))
        .step("expect session/prompt")
        .step(subagent("c1", "Explore", "Look around."))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("Two."))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has its turn's end and a running subagent", |log| {
        child_state(log, 1) == Some(ChildState::Running) && *log.turn() == end(StopReason::EndTurn)
    });
    client.cancel(id);
    // The prompt follows the cancel on the connection, so anything the
    // cancel sent the agent reaches it first.
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", ended(1));
    let read: Vec<String> =
        recorded(&all).iter().filter_map(|value| value["method"].as_str().map(str::to_owned)).collect();
    assert!(read.iter().filter(|method| *method == "session/prompt").count() == 2, "{read:?}");
    assert!(!read.contains(&"session/cancel".to_owned()), "{read:?}");
    assert_eq!(child_state(&client.transcript(id), 1), Some(ChildState::Running));
}
