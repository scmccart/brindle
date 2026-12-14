// OpenSpec change `agents-option-defaults`: a profile's starting values.

use super::*;

#[test]
fn starting_values_are_set_in_order_before_the_agent_is_ready_and_then_the_prompt_goes() {
    let (mut dir, mut client) = agent_core("agent-starting", &[]);
    let (mut script, record) = with_options(&dir.path, "starting", RESUME_AND_LOAD);
    script.step("expect session/set_config_option");
    let held = script.gate();
    // The model first, then the mode: request 4; the one the agent
    // doesn't offer is a notice, then the toggle it refuses.
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/set_config_option")
        .step(r#"respond-error -32602 "not on this plan""#)
        .step("expect session/prompt")
        .step(said("planned"))
        .step(stop("end_turn"));
    let spawn = client::SpawnAgent {
        options: vec![
            starting("mode", "Plan"),
            starting("speed", "fast"),
            starting("model", "Sonnet"),
            client::StartingOption { option: "Fast".into(), value: client::StartingValue::Flag { on: true } },
        ],
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    until("the agent gets the model's set", TIMEOUT, || {
        methods(&record).contains(&"session/set_config_option".to_owned()).then_some(())
    });
    // Not ready while a value is set: a prompt is queued (`agents-fast-start`),
    // which this case takes back to send its own once the agent is ready.
    client.prompt(id, "early").unwrap();
    client.unqueue(id).unwrap();
    let log = client.transcript(id);
    assert_eq!(*log.agent(), AgentState::starting_in(StartStage::Applying));
    assert_eq!(log.options().len(), 3);

    held.open();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(current(&log, "fast").as_deref(), Some("false"));
    assert_eq!(
        notices(&log),
        [
            "Mode: Plan",
            "the starting option \"speed\" isn't one the agent offers",
            "the agent didn't change Fast to on: not on this plan",
        ]
    );
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has the turn", ended(1));
    assert_eq!(
        sets(&record),
        [
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "model", "value": "sonnet"})),
            ("session/set_mode".to_owned(), json!({"sessionId": "s1", "modeId": "plan"})),
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "fast", "type": "boolean", "value": true})),
        ]
    );
    assert_eq!(methods(&record).last().map(String::as_str), Some("session/prompt"));
}

#[test]
fn a_continuing_spawn_sends_no_set_and_a_continue_sets_the_kept_value_back() {
    let (mut dir, mut client) = agent_core("agent-starting-continue", &[]);
    // A spawn continuing a conversation.
    let (mut script, record) = initialized(&dir.path, "starting-continuing", RESUME_ONLY);
    script.step("expect session/resume").step(options_answer("default", false));
    let cwd = dir.path.display().to_string();
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd, kept: Vec::new() }),
        options: vec![starting("mode", "plan")],
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", |log| ready(log) && log.options().len() == 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert_eq!(methods(&record), ["initialize", "session/resume"]);

    // A new conversation whose values were set, its agent exited, then
    // continued: the profile's value isn't set again, but the
    // conversation's, which the agent forgot, is set back
    // (agents-option-restore).
    let (mut script, _) = with_options(&dir.path, "starting-set", RESUME_ONLY);
    script.step("expect session/set_mode").step("respond {}");
    let gate = script.gate();
    script.step("exit 1");
    let spawn = client::SpawnAgent { options: vec![starting("mode", "plan")], ..detached(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready in plan", |log| ready(log) && current(log, "mode").as_deref() == Some("plan"));
    gate.open();
    client.transcript_until(id, "has the agent's exit", agent_exited);
    let (mut again, record) = initialized(&dir.path, "starting-set-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step(options_answer("default", false))
        .step("expect session/set_mode")
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/set_mode"]);
    assert_eq!(notices(&log).last().map(String::as_str), Some(SET_BACK_MODE));
}

#[test]
fn a_spawn_past_the_starting_values_bounds_is_refused_and_nothing_starts() {
    let (_dir, mut client) = agent_core("agent-starting-bounds", &[]);
    let options = (0..=client::MAX_STARTING_OPTIONS).map(|n| starting(&format!("o{n}"), "x")).collect();
    let refusal = client.spawn_agent_reply(client::SpawnAgent { options, ..client_agent(Path::new("x")) });
    match refusal {
        ToClient::Error(error) => assert_eq!(error.message, "a session takes at most 32 starting values"),
        other => panic!("expected ERROR, got {other:?}"),
    }
    let refusal = client.spawn_agent_reply(client::SpawnAgent {
        options: vec![starting("mode", "pl\u{1b}an")],
        ..client_agent(Path::new("x"))
    });
    match refusal {
        ToClient::Error(error) => {
            assert_eq!(error.message, "a starting value's option or text holds a control character");
        }
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty());
}

#[test]
fn a_set_out_at_a_core_kill_is_answered_to_the_new_core_and_the_rest_are_set() {
    let token = "token-agent-starting-kill";
    let (mut dir, mut client) = agent_core("agent-starting-kill", &[]);
    let (mut script, record) = with_options(&dir.path, "starting-kill", RESUME_AND_LOAD);
    script.step("expect session/set_config_option");
    let late = script.gate();
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}");
    let spawn = client::SpawnAgent {
        options: vec![starting("mode", "plan"), starting("model", "sonnet")],
        ..detached(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    until("the agent gets the model's set", TIMEOUT, || {
        methods(&record).contains(&"session/set_config_option".to_owned()).then_some(())
    });

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript(id);
    assert_eq!(*log.agent(), AgentState::starting_in(StartStage::Applying));
    assert_eq!(current(&log, "model").as_deref(), Some("opus"), "the old value until the agent says");
    late.open();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "session/set_config_option", "session/set_mode"]
    );
}
