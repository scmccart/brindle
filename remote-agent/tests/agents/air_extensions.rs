// `agents-air-extensions` task 6.2: AIR's records through the core. The
// captures hold no failure and no load, so those records are built from
// the AIR doc's shapes (design decisions 7 and 10); the compaction is
// claude-agent-acp 0.115.1's own lines.

use super::*;

/// An AIR `_meta` holding a `sessionFailure` record of incident `id`.
fn air_failure(id: &str, revision: u64, severity: &str, title: &str) -> Value {
    json!({"jetbrains": {"air": {"version": 1, "sessionFailure": {
        "id": id, "revision": revision, "category": "service", "severity": severity,
        "title": title, "details": "Try again in a moment", "actions": ["retry", "new_session"]}}}})
}

/// The log's failure entries: their incidents, revisions, severities and
/// titles.
fn failures_of(log: &Transcript) -> Vec<(String, u64, Severity, String)> {
    log.entries()
        .filter_map(|(_, entry)| {
            let Entry::Failure(failure) = entry else { return None };
            Some((failure.incident.clone(), failure.revision, failure.severity, failure.title.clone()))
        })
        .collect()
}

/// The user entry whose text is `text`.
fn user_entry(log: &Transcript, text: &str) -> EntryId {
    log.entries()
        .find_map(|(entry, kept)| matches!(kept, Entry::User { text: said, .. } if said == text).then_some(entry))
        .unwrap_or_else(|| panic!("no user entry {text:?}"))
}

#[test]
fn air_initialize_carries_the_declaration() {
    let (mut dir, mut client) = agent_core("agent-air-initialize", &[]);
    let (script, record) = agent_script(&dir, "air-initialize", &[]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    let initialize = &recorded(&record)[0];
    assert_eq!(initialize["method"], "initialize");
    let offered = &initialize["params"]["clientCapabilities"];
    assert_eq!(*offered, capabilities());
    assert_eq!(
        offered["_meta"]["jetbrains"]["air"]["capabilities"],
        json!([
            "diffPatch",
            "sessionFailure",
            "recommendedValue",
            "loadReplayEnd",
            "planContentDelta",
            "sessionIndex",
            "sessionRewind",
            "asyncTasks",
            "nativeSubagentSessions",
            "backgroundSubagents"
        ])
    );
}

/// An error record on a prompt's answer (`end_turn`) fails the turn as a
/// JSON-RPC error does, so the waiting prompt is held, never sent to the
/// failed agent.
#[test]
fn air_an_error_record_on_a_prompts_answer_holds_the_waiting_prompt() {
    let (mut dir, mut client) = agent_core("agent-air-hold", &[]);
    let answer = json!({"stopReason": "end_turn", "_meta": air_failure("down-1", 1, "error", "The service is down")});
    let (script, record, gate) = gated_turn(&dir, "air-hold", &[format!("respond {answer}")], 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();

    let hold = held("two", HoldReason::Failed);
    let log = client.transcript_until(id, "holds the prompt", |log| {
        *log.slot() == hold && matches!(log.turn(), TurnState::Failed { .. })
    });
    assert_eq!(*log.turn(), TurnState::Failed { message: "The service is down".into() });
    assert_eq!(failures_of(&log), [("down-1".into(), 1, Severity::Error, "The service is down".into())]);
    assert_in_order(&client.events(id), &["failure The service is down", "queue held two Failed", "turn Failed"]);
    assert_eq!(prompts(&record), ["one"]);
}

/// A warning record during the turn, then a higher revision of the same
/// incident on the prompt's answer: one entry, revised in place. Retry
/// (`AGENT_RETRY`) then sends the turn's prompt again, and the agent
/// receives it.
#[test]
fn air_a_revised_failure_is_one_entry_and_its_retry_reaches_the_agent() {
    let (mut dir, mut client) = agent_core("agent-air-retry", &[]);
    let (mut script, record) = started(&dir.path, "air-retry");
    let answer = json!({"stopReason": "end_turn", "_meta": air_failure("busy-1", 2, "error", "Overloaded")});
    script
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "session_info_update",
            "_meta": air_failure("busy-1", 1, "warning", "Retrying")})))
        .step(format!("respond {answer}"))
        .step("expect session/prompt")
        .step(said("retried"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();

    let log = client.transcript_until(id, "has the failed turn", |log| matches!(log.turn(), TurnState::Failed { .. }));
    assert_eq!(failures_of(&log), [("busy-1".into(), 2, Severity::Error, "Overloaded".into())]);
    assert_in_order(&client.events(id), &["failure Retrying", "revised 2 Overloaded", "turn Failed"]);

    client.retry(id, user_entry(&log, "one").0).unwrap();
    let log = client.transcript_until(id, "has the retried turn", ended(1));
    assert_eq!(says(&log), ["user: one", "user: one", "agent: retried"]);
    assert_eq!(prompts(&record), ["one", "one"]);
}

/// The example `docs/reference/e2e.md` ("The fake ACP agent") gives of a
/// script sending a captured AIR line: keep the two the same.
const DOCUMENTED_AIR_STEP: &str = r#"send {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"compaction_update","compactionId":"cec64e63-1169-4a48-b348-44a2c1576c36","status":"in_progress","_meta":{"jetbrains":{"air":{"version":1,"contextCompaction":{"version":1}}}}}}}"#;

/// claude-agent-acp's `/compact` (`compaction_update` in progress, its
/// summary, then AIR's facts) is one compaction entry.
#[test]
fn air_a_captured_compaction_is_one_entry_with_its_facts() {
    let (mut dir, mut client) = agent_core("agent-air-compact", &[]);
    let (mut script, _) = started(&dir.path, "air-compact");
    script.step("expect session/prompt");
    let lines = captured("claude-agent-acp-0.115.1-air-compact", |line| {
        update_of(line)["sessionUpdate"] == "compaction_update"
    });
    // `docs/reference/e2e.md`'s example of a captured AIR line sent.
    assert_eq!(lines[0], DOCUMENTED_AIR_STEP);
    for line in lines {
        script.step(line);
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "/compact").unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));

    let compactions: Vec<&Entry> =
        log.entries().map(|(_, entry)| entry).filter(|entry| matches!(entry, Entry::Compaction { .. })).collect();
    let [Entry::Compaction { status, facts, error, summary, .. }] = compactions[..] else {
        panic!("{compactions:?}");
    };
    assert_eq!(*status, CompactionStatus::Completed);
    assert_eq!(
        *facts,
        CompactionFacts { trigger: Some(CompactionTrigger::Manual), before: Some(46657), after: Some(15585), took_ms: Some(5432) }
    );
    assert_eq!(*error, None);
    assert!(summary.starts_with("1. Primary Request and Intent:"), "{summary}");
    assert_in_order(&client.events(id), &["compaction ", "compacted Completed", "compacted Completed"]);
}

/// AIR's `loadReplayEnd` before the load's answer: what the agent sends
/// after it is live, shown and not counted in the muted replay.
#[test]
fn air_updates_after_a_loads_replay_end_are_live() {
    let (mut dir, mut client) = agent_core("agent-air-replay-end", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "air-replay-end", LOAD_ONLY);

    let (mut again, record) = initialized(&dir.path, "air-replay-end-again", LOAD_ONLY);
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(said("first"))
        .step(update(json!({"sessionUpdate": "session_info_update",
            "_meta": {"jetbrains": {"air": {"version": 1, "loadReplayEnd": true}}}})))
        .step(said("live"))
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert_eq!(says(&log), ["user: one", "agent: first", "agent: live"]);
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 2 updates wasn't shown")
    );
}
