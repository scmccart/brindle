// OpenSpec change `agents-brindle-instructions`: what Brindle tells an agent
// beside the agent's own instructions.

use super::support::mcp::{server_named, with_tools};
use super::*;

/// What Antigravity offers (1.5.16 and later), as far as this goes.
const TAKES_TEXT: &str = r#"{"loadSession":true,"_meta":{"antigravity":{"systemPrompt":{"append":true}}}}"#;

const TEXT: &str = "You are running in Brindle, a GUI client.\n\
    - Track multi-step work with your plan tool (`update_steps`). Keep it current.";

/// How often the core logged that session `id`'s agent was given the text.
fn logged(dir: &TempDir, id: SessionId) -> usize {
    let line = format!("session {id}: its agent is given Brindle's instructions: {TEXT:?}");
    core_messages(dir).iter().filter(|message| **message == line).count()
}

#[test]
fn only_an_agent_that_takes_instructions_is_given_them_and_a_refusal_costs_one_more_request() {
    let (mut dir, mut client) = agent_core("agent-instructions", &[]);
    let appended = json!({"antigravity": {"systemPrompt": {"append": TEXT}}});

    let (script, record) = continuable(&dir.path, "takes", TAKES_TEXT);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    assert_eq!(sent(&record, "session/new", 0)["params"]["_meta"], appended);
    assert_eq!(logged(&dir, id), 1);

    let (script, record) = continuable(&dir.path, "plain", RESUME_AND_LOAD);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    assert_eq!(sent(&record, "session/new", 0)["params"].get("_meta"), None);
    assert_eq!(logged(&dir, id), 0);

    // One that refuses it starts without it, its file tool offered again.
    let (mut script, record) = initialized(&dir.path, "refuses", TAKES_TEXT);
    script
        .step("expect session/new")
        .step(r#"respond-error -32602 "unknown field""#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = spawned(&mut client, &mut dir, client::SpawnAgent { alone: true, ..with_tools(&script.write()) });
    client.transcript_until(id, "is ready", ready);
    assert_eq!(methods(&record), ["initialize", "session/new", "session/new"]);
    assert_eq!(sent(&record, "session/new", 0)["params"]["_meta"], appended);
    assert_eq!(sent(&record, "session/new", 1)["params"].get("_meta"), None);
    assert_ne!(server_named(&record, 0).token, server_named(&record, 1).token, "a token is one start's");
    assert_eq!(logged(&dir, id), 1);
    let refused = format!("session {id}: its agent refused to start with Brindle's instructions: \"unknown field\"");
    assert!(core_messages(&dir).contains(&refused), "{:?}", core_messages(&dir));
}
