// --- One way to write a directory (OpenSpec change `directory-normalization`,
// tasks 2.2 and 2.3) ----------------------------------------------------------

use super::*;

/// `dir` as a client might send it, which the host's normal form undoes
/// (`testing R17`, each platform its own): on Linux with `/./` and a
/// trailing `/`; on Windows with `/` separators and a lower-case drive.
fn sent_spelling(dir: &Path) -> String {
    let text = spelled(dir);
    if cfg!(windows) {
        let mut text = text.replace('\\', "/");
        text[..1].make_ascii_lowercase();
        text
    } else {
        format!("{text}/./")
    }
}

/// `dir` as an agent might list it, another spelling of the same
/// directory: on Linux with a trailing `/`; on Windows as a URL's path,
/// `/C:/…` (Antigravity's).
fn listed_spelling(dir: &Path) -> String {
    let text = spelled(dir);
    if cfg!(windows) { format!("/{}", text.replace('\\', "/")) } else { format!("{text}/") }
}

/// A continue sent with the conversation's directory in another spelling
/// gives the agent, the log and the listing the host's normal form.
#[test]
fn a_continued_conversations_directory_is_given_in_the_hosts_form() {
    let (mut dir, mut client) = agent_core("agent-continue-normal", &[]);
    let (mut script, record) = initialized(&dir.path, "normal", RESUME_AND_LOAD);
    script.step("expect session/load").step(said("hello")).step("respond {}");
    let normal = spelled(&dir.path);
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd: sent_spelling(&dir.path), kept: Vec::new() }),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", ready);

    let conversation = log.conversation().expect("the conversation");
    assert_eq!(conversation.cwd, normal);
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert_eq!(recorded(&record)[1]["params"], json!({"sessionId": "s1", "cwd": normal, "mcpServers": []}));
    assert_eq!(listed(&mut client, id).and_then(|info| info.cwd), Some(normal));
}

/// A spawn in another spelling of a directory, required or not, gives the
/// agent the host's normal form in `session/new` and `session/list`, and a
/// list keeps the conversations the agent spells another way still.
#[test]
fn a_spawns_directory_is_given_in_the_hosts_form_and_lists_however_the_agent_spells_it() {
    let (mut dir, mut client) = agent_core("agent-spawn-normal", &[]);
    let normal = spelled(&dir.path);
    for required in [false, true] {
        let name = if required { "required" } else { "asked" };
        let (mut script, record) = initialized(&dir.path, name, LISTS);
        script
            .step("expect session/new")
            .step(r#"respond {"sessionId":"s1"}"#)
            .step("expect session/list")
            .step(list_answer(
                json!([
                    {"sessionId": "s1", "cwd": listed_spelling(&dir.path)},
                    {"sessionId": "s0", "cwd": normal},
                    {"sessionId": "elsewhere", "cwd": spelled(&dir.path.join("elsewhere"))}
                ]),
                None,
            ));
        let spawn = client::SpawnAgent {
            cwd: Some(sent_spelling(&dir.path)),
            cwd_required: required,
            ..client_agent(&script.write())
        };
        let (id, _) = spawned(&mut client, &mut dir, spawn);
        client.transcript_until(id, "is ready", ready);
        let listed_now = client.list_conversations(id, None).unwrap();
        assert_eq!(conversation_ids(&listed_now), ["s1", "s0"], "{name}");

        let sent = recorded(&record);
        assert_eq!(methods(&record), ["initialize", "session/new", "session/list"], "{name}");
        assert_eq!(sent[1]["params"]["cwd"], json!(normal), "{name}");
        assert_eq!(sent[2]["params"], json!({"cwd": normal}), "{name}");
        assert_eq!(listed(&mut client, id).and_then(|info| info.cwd), Some(normal.clone()), "{name}");
    }
}
