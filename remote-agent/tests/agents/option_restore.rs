// OpenSpec change `agents-option-restore`: a continue sets back the
// conversation's values the agent didn't keep.

use super::*;

const SET_BACK_MODEL: &str = "the agent didn't keep the conversation's Model; it was set back to Sonnet";
/// An agent with the options whose client sets the model to Sonnet and
/// the mode to Plan, one turn, then an exit once the gate opens.
fn sonnet_plan_then_exit(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> SessionId {
    let (id, gate) = sonnet_plan(client, dir, name, capabilities);
    gate.open();
    client.transcript_until(id, "has the agent's exit", agent_exited);
    id
}

/// [`sonnet_plan_then_exit`] up to the exit, which the gate given opens.
fn sonnet_plan(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> (SessionId, Gate) {
    let (mut script, _) = with_options(&dir.path, name, capabilities);
    script
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "offers its options and commands", offers);
    client.set_option(id, "model", choice("sonnet")).unwrap();
    client.transcript_until(id, "has the model set", |log| current(log, "model").as_deref() == Some("sonnet"));
    client.set_option(id, "mode", choice("plan")).unwrap();
    client.transcript_until(id, "says the mode changed", noticed("Mode: Plan"));
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    (id, gate)
}

/// The sets the agent was sent, as `(configId or "mode", value)`.
fn sets_sent(record: &Path) -> Vec<(String, Value)> {
    recorded(record)
        .iter()
        .filter_map(|line| match line["method"].as_str()? {
            "session/set_config_option" => {
                Some((line["params"]["configId"].as_str()?.to_owned(), line["params"]["value"].clone()))
            }
            "session/set_mode" => Some(("mode".to_owned(), line["params"]["modeId"].clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_resume_that_forgets_the_model_and_mode_gets_both_set_back_before_it_is_ready() {
    let (mut dir, mut client) = agent_core("agent-restore-resume", &[]);
    let id = sonnet_plan_then_exit(&mut client, &mut dir, "restore-resume", RESUME_ONLY);
    let (mut again, record) = initialized(&dir.path, "restore-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step(options_answer("default", false))
        .step("expect session/set_config_option");
    let held = again.gate();
    again
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    // The model's set is out: the agent isn't ready, and a prompt is queued
    // (`agents-fast-start`), which this case takes back to send its own.
    client.transcript_until(id, "has the resume's options", |log| current(log, "model").as_deref() == Some("opus"));
    client.prompt(id, "two").unwrap();
    client.unqueue(id).unwrap();
    assert!(!ready(&client.transcript(id)));
    held.open();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(sets_sent(&record), [("model".to_owned(), json!("sonnet")), ("mode".to_owned(), json!("plan"))]);
    let said = notices(&log);
    assert_eq!(said.iter().filter(|text| text.starts_with("Mode")).count(), 1, "the user's alone: {said:?}");
    assert!(said.contains(&SET_BACK_MODEL.to_owned()) && said.contains(&SET_BACK_MODE.to_owned()), "{said:?}");
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/set_config_option", "session/set_mode"]);
}

#[test]
fn a_load_that_keeps_the_mode_and_forgets_the_model_gets_only_the_model_set() {
    let (mut dir, mut client) = agent_core("agent-restore-load", &[]);
    let id = sonnet_plan_then_exit(&mut client, &mut dir, "restore-load", LOAD_ONLY);
    let (mut again, record) = initialized(&dir.path, "restore-load-again", LOAD_ONLY);
    // The replay's empty mode, as Copilot sends one, changes nothing kept.
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(update(json!({"sessionUpdate": "current_mode_update", "currentModeId": ""})))
        .step(said("first"))
        .step(options_answer("plan", false))
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(sets_sent(&record), [("model".to_owned(), json!("sonnet"))]);
    let said = notices(&log);
    assert!(said.contains(&SET_BACK_MODEL.to_owned()), "{said:?}");
    assert!(!said.iter().any(|text| text.contains("no longer offers")), "{said:?}");
    assert_eq!(said.iter().filter(|text| text.starts_with("Mode")).count(), 1, "{said:?}");
}

#[test]
fn a_load_that_keeps_both_gets_no_set() {
    let (mut dir, mut client) = agent_core("agent-restore-kept", &[]);
    let id = sonnet_plan_then_exit(&mut client, &mut dir, "restore-kept", LOAD_ONLY);
    let (mut again, record) = initialized(&dir.path, "restore-kept-again", LOAD_ONLY);
    let answer = json!({"modes": modes_in("plan"), "configOptions": config_options("sonnet")});
    again.step("expect session/load").step(user_said("one")).step(said("first")).step(format!("respond {answer}"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert!(!notices(&log).iter().any(|text| text.contains("set back")), "{:?}", notices(&log));
}

#[test]
fn values_kept_across_a_core_kill_are_set_back_after_the_agent_exits() {
    let token = "token-agent-restore-kill";
    let (mut dir, mut client) = agent_core("agent-restore-kill", &[]);
    let (id, gate) = sonnet_plan(&mut client, &mut dir, "restore-kill", RESUME_ONLY);
    // The kept values are the checkpoint's: a new core adopts them.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    client.transcript_until(id, "is ready", ready);
    gate.open();
    client.transcript_until(id, "has the agent's exit", agent_exited);
    let (mut again, record) = initialized(&dir.path, "restore-kill-again", RESUME_ONLY);
    let answer = json!({"modes": modes_in("plan"), "configOptions": config_options("opus")});
    again
        .step("expect session/resume")
        .step(format!("respond {answer}"))
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(sets_sent(&record), [("model".to_owned(), json!("sonnet"))]);
}

#[test]
fn a_load_in_the_same_mode_fills_the_lists_from_its_answer_with_no_mode_notice() {
    let (mut dir, mut client) = agent_core("agent-options-load", &[]);
    let id = options_then_exit(&mut client, &mut dir, "options-load", LOAD_ONLY);
    let (mut again, _) = initialized(&dir.path, "options-load-again", LOAD_ONLY);
    // The replay's mode update counts for nothing; the answer stands.
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})))
        .step(said("first"))
        .step(options_answer("default", false));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(log.options().len(), 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert!(notices(&log).iter().all(|text| !text.starts_with("Mode")), "{:?}", notices(&log));
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 2 updates wasn't shown")
    );
}

#[test]
fn an_attach_to_a_conversation_longer_than_a_page_gets_both_lists() {
    let (mut dir, mut client) = agent_core("agent-options-paged", &[]);
    let (mut script, _) = with_options(&dir.path, "options-paged", RESUME_AND_LOAD);
    script.step("expect session/prompt");
    for n in 0..40 {
        script.step(user_said(&format!("{n} {}", "u".repeat(1000))));
        script.step(said(&format!("{n} {}", "a".repeat(1000))));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "offers its options and commands", offers);
    client.prompt(id, "go").unwrap();
    let live = client.transcript_until(id, "has the turn", |log| {
        matches!(log.turn(), TurnState::Ended { .. }) && log.entries().count() > 60
    });
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent_paged(id, Some(16_384)).unwrap();
    let page = later.transcript(id);
    assert!(page.window().is_some(), "a page, not the whole log");
    assert!(page.entries().count() < live.entries().count());
    assert_eq!(page.options(), live.options());
    assert_eq!(page.commands(), live.commands());
}
