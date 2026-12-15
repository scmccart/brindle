// OpenSpec change `agents-option-restore-fresh`: a continue into a new
// session sets back the values its client brings.

use super::*;

const BROUGHT_MODEL: &str = "the conversation's Model was set back to Sonnet, as Brindle last had it";
const BROUGHT_MODE: &str = "the conversation's Mode was set back to Plan, as Brindle last had it";

fn brought(id: &str, name: &str, value: &str, shown: &str) -> client::KeptOption {
    client::KeptOption { id: id.into(), name: name.into(), value: choice(value), shown: shown.into() }
}

fn sonnet() -> client::KeptOption {
    brought("model", "Model", "sonnet", "Sonnet")
}

fn plan() -> client::KeptOption {
    brought("mode", "Mode", "plan", "Plan")
}

/// A `SPAWN_AGENT` of `script` continuing `s1` in `dir`, bringing `kept`.
fn continuing(script: &Path, dir: &TempDir, kept: Vec<client::KeptOption>) -> client::SpawnAgent {
    let cwd = dir.path.display().to_string();
    client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd, kept }),
        ..client_agent(script)
    }
}

/// The sets the agent was sent, as `(configId or "mode", value)`.
fn sets(record: &Path) -> Vec<(String, Value)> {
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
fn a_spawn_continuing_a_conversation_gets_its_brought_values_set_back_before_it_is_ready() {
    let (mut dir, mut client) = agent_core("agent-fresh-spawn", &[]);
    let (mut script, record) = initialized(&dir.path, "fresh-spawn", RESUME_ONLY);
    script
        .step("expect session/resume")
        .step(options_answer("default", false))
        .step("expect session/set_config_option");
    let held = script.gate();
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}");
    let spawn = continuing(&script.write(), &dir, vec![plan(), sonnet()]);
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "has the resume's options", |log| current(log, "model").as_deref() == Some("opus"));
    assert!(!ready(&client.transcript(id)), "not ready while the model's set is out");
    held.open();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(sets(&record), [("model".to_owned(), json!("sonnet")), ("mode".to_owned(), json!("plan"))]);
    let said = notices(&log);
    assert!(said.contains(&BROUGHT_MODEL.to_owned()) && said.contains(&BROUGHT_MODE.to_owned()), "{said:?}");
    assert!(!said.iter().any(|text| text.starts_with("Mode")), "{said:?}");
}

#[test]
fn a_choice_bringing_values_gets_them_set_back_and_one_without_a_conversation_is_refused() {
    let (mut dir, mut client) = agent_core("agent-fresh-choose", &[]);
    let cwd = dir.path.display().to_string();
    let (mut script, record) = initialized(&dir.path, "fresh-choose", LOAD_ONLY);
    script
        .step("expect session/load")
        .step(options_answer("default", false))
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})));
    let spawn = client::SpawnAgent {
        cwd: Some(cwd),
        start: Some(client::SpawnStart::Choose),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is choosing", |log| matches!(log.agent(), AgentState::Choosing { .. }));
    let refusal = client.choose_bringing(id, None, vec![sonnet()]).unwrap_err();
    assert_eq!(
        refusal.message,
        format!("session {id}: values belong to a continued conversation, and a new one was chosen")
    );
    client.choose_bringing(id, Some("s1"), vec![sonnet()]).unwrap();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(methods(&record), ["initialize", "session/load", "session/set_config_option"]);
    assert_eq!(notices(&log).last().map(String::as_str), Some(BROUGHT_MODEL));
}

#[test]
fn values_the_agent_kept_send_no_set() {
    let (mut dir, mut client) = agent_core("agent-fresh-kept", &[]);
    let (mut script, record) = initialized(&dir.path, "fresh-kept", RESUME_ONLY);
    script.step("expect session/resume").step(options_answer("plan", false));
    let spawn = continuing(&script.write(), &dir, vec![plan()]);
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", |log| ready(log) && log.options().len() == 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/resume"]);
    assert!(!notices(&log).iter().any(|text| text.contains("set back")), "{:?}", notices(&log));
}

#[test]
fn a_spawn_past_the_brought_values_bounds_is_refused_and_nothing_starts() {
    let (dir, mut client) = agent_core("agent-fresh-bounds", &[]);
    let many = (0..=client::MAX_STARTING_OPTIONS).map(|n| brought(&format!("o{n}"), "O", "v", "V")).collect();
    let refusal = client.spawn_agent_reply(continuing(Path::new("x"), &dir, many));
    match refusal {
        ToClient::Error(error) => assert_eq!(error.message, "a conversation brings at most 32 values"),
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty());
}
