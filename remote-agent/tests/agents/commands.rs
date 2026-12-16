// OpenSpec change `agents-commands`: commands and session options.

use super::*;

#[test]
fn a_set_reaches_the_agent_and_its_answer_every_client_that_attaches() {
    let (mut dir, mut client) = agent_core("agent-set-option", &[]);
    let (mut script, record) = with_options(&dir.path, "set-option", RESUME_AND_LOAD);
    script.step("expect session/set_config_option");
    let held = script.gate();
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/set_config_option")
        .step(r#"respond-error -32602 "model unavailable""#)
        .step("expect session/prompt")
        .step(said("working"));
    let mid_turn = script.gate();
    // The prompt is the session's request 5 (`session/new` and the three
    // sets before it; a refused set takes no id), under its slot: its
    // process's connection sent `initialize`.
    script
        .step("expect session/set_mode")
        .step("respond {}")
        .step(format!(r#"respond-to {} {{"stopReason":"end_turn"}}"#, member_id(5)));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "offers its options and commands", offers);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert_eq!(log.commands()[0].hint.as_deref(), Some("what"));

    // Each refusal names the session and why, and sends nothing.
    let refusals = [
        ("speed", choice("x"), format!("session {id}: the agent offers no option \"speed\"")),
        ("model", choice("gpt-5"), format!("session {id}: option \"model\" offers no choice \"gpt-5\"")),
        ("fast", choice("on"), format!("session {id}: option \"fast\" offers no choice \"on\"")),
    ];
    for (option, value, text) in refusals {
        assert_eq!(client.set_option(id, option, value).unwrap_err().message, text);
    }
    // The current value is OK with nothing sent.
    client.set_option(id, "model", choice("opus")).unwrap();

    // A set goes out with its key; another waits for its answer.
    client.set_option(id, "model", choice("sonnet")).unwrap();
    let busy = client.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(busy.message, format!("session {id}: an earlier change of an option hasn't been answered yet"));
    held.open();
    client.transcript_until(id, "has the model set", |log| current(log, "model").as_deref() == Some("sonnet"));
    client.set_option(id, "mode", choice("plan")).unwrap();
    let log = client.transcript_until(id, "says the mode changed", noticed("Mode: Plan"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    // The agent's refusal is a notice; the options stay.
    client.set_option(id, "model", choice("opus")).unwrap();
    let log = client.transcript_until(
        id,
        "says the agent refused",
        noticed("the agent didn't change Model to Opus: model unavailable"),
    );
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));

    // During a turn, too.
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "is working", |log| says(log).contains(&"agent: working".to_owned()));
    mid_turn.open();
    client.set_option(id, "mode", choice("default")).unwrap();
    let live = client.transcript_until(id, "has the turn's end and the mode", |log| {
        ended(1)(log) && current(log, "mode").as_deref() == Some("default")
    });
    let sent = recorded(&record);
    let sets: Vec<(String, Value)> = sent
        .iter()
        .filter(|line| line["method"].as_str().is_some_and(|method| method.starts_with("session/set_")))
        .map(|line| (line["method"].as_str().unwrap_or_default().to_owned(), line["params"].clone()))
        .collect();
    assert_eq!(
        sets,
        [
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "model", "value": "sonnet"})),
            ("session/set_mode".to_owned(), json!({"sessionId": "s1", "modeId": "plan"})),
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "model", "value": "opus"})),
            ("session/set_mode".to_owned(), json!({"sessionId": "s1", "modeId": "default"})),
        ]
    );

    // A client that attaches later gets both lists in the replay.
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let replayed = later.transcript(id);
    assert_eq!(replayed, live);
    assert_eq!(replayed.options(), live.options());
    assert_eq!(replayed.commands(), live.commands());
}

/// `agents-bounds-no-silent-loss` 4.7: lists past one event's room reach
/// the client whole in pages, a select past its bound keeps its current
/// choice with one warning for the rest, and a reattach replays the same.
#[test]
fn long_lists_reach_the_client_in_pages_and_a_reattach_replays_them() {
    let (mut dir, mut client) = agent_core("agent-long-lists", &[]);
    let (script, _) = with_long_lists(&dir.path, "long-lists", RESUME_AND_LOAD);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let live = client.transcript_until(id, "holds both long lists", holds_long_lists);
    let pages = |kind: &str| {
        client
            .events(id)
            .iter()
            .filter(|event| match (event, kind) {
                (Event::Commands { page, .. }, "commands") | (Event::Options { page, .. }, "options") => !page.is_whole(),
                _ => false,
            })
            .count()
    };
    assert!(pages("commands") > 1 && pages("options") > 1, "{} {}", pages("commands"), pages("options"));
    let warnings: Vec<String> = notices(&live).into_iter().filter(|text| text.contains("aren't listed")).collect();
    assert_eq!(warnings, [LONG_MODEL_WARNING]);

    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let replayed = later.transcript(id);
    assert_eq!(replayed.commands(), live.commands());
    assert_eq!(replayed.options(), live.options());
    assert!(holds_long_lists(&replayed));
}

#[test]
fn a_set_needs_protocol_4_and_an_attached_ready_agent() {
    let (mut dir, mut client) = agent_core("agent-set-refused", &[]);
    let (mut script, _) = initialized(&dir.path, "set-refused", RESUME_AND_LOAD);
    script.step("expect session/new");
    let answer = script.gate();
    script.step(options_answer("default", true));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    // Before the start's answer the agent isn't ready.
    let refusal = client.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't ready"));
    answer.open();
    client.transcript_until(id, "is ready", |log| ready(log) && log.options().len() == 3);
    // Only the attached client sets, and a terminal session has none.
    let mut other = TestClient::hello(&dir.path, "other");
    let refusal = other.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
    // Below protocol 4 the message is refused by name.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    let refusal = old.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, "AGENT_SET_OPTION needs client protocol 4");
}

#[test]
fn both_lists_survive_a_core_kill_and_a_set_in_flight_is_dropped() {
    let token = "token-agent-options-kill";
    let (mut dir, mut client) = agent_core("agent-options-kill", &[]);
    let (mut script, record) = with_options(&dir.path, "options-kill", RESUME_AND_LOAD);
    script.step("expect session/set_mode");
    let late = script.gate();
    script.step("respond {}").step("expect session/set_mode").step("respond {}");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let before = client.transcript_until(id, "offers its options and commands", offers);
    client.set_option(id, "mode", choice("plan")).unwrap();

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript(id);
    assert_eq!(log.options(), before.options());
    assert_eq!(log.commands(), before.commands());
    assert_eq!(current(&log, "mode").as_deref(), Some("default"), "the old value until the agent says");
    // The late answer answers nothing the new core sent; a new set goes.
    late.open();
    client.set_option(id, "mode", choice("plan")).unwrap();
    let log = client.transcript_until(id, "says the mode changed", noticed("Mode: Plan"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/new", "session/set_mode", "session/set_mode"]);
}

/// OpenSpec change `agents-option-restore`: a resume in another mode
/// fills both lists again and gets the conversation's mode set back, with
/// no `Mode:` notice.
#[test]
fn an_exit_empties_both_lists_and_a_resume_in_another_mode_gets_it_set_back() {
    let (mut dir, mut client) = agent_core("agent-options-resume", &[]);
    let id = options_then_exit(&mut client, &mut dir, "options-resume", RESUME_AND_LOAD);
    // Both lists were emptied by an event each, with the exit's state.
    let shapes: Vec<String> = client.events(id).iter().map(shape).collect();
    let at = |wanted: &str| shapes.iter().rposition(|shape| shape == wanted);
    let (commands, options) = (at("commands "), at("options "));
    let exited = shapes.iter().rposition(|shape| shape.starts_with("state Exited"));
    assert!(commands.is_some() && options.is_some() && exited.is_some(), "{shapes:#?}");
    assert!(commands < options && options < exited, "{shapes:#?}");
    let mut later = client;
    let refusal = later.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't ready"));

    let (mut again, record) = initialized(&dir.path, "options-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step(options_answer("plan", false))
        .step(commands_step(&["compact"]))
        .step("expect session/set_mode")
        .step("respond {}");
    later.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut later, &mut dir, id);
    let log = if log.commands().is_empty() {
        later.transcript_until(id, "has its commands", |log| log.commands().len() == 1)
    } else {
        log
    };
    assert_eq!(log.options().len(), 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert!(notices(&log).iter().all(|text| !text.starts_with("Mode")), "{:?}", notices(&log));
    assert!(notices(&log).contains(&SET_BACK_MODE_DEFAULT.to_owned()), "{:?}", notices(&log));
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/set_mode"]);
}
