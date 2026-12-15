// --- Managing conversations (OpenSpec change `agents-air-session-management`,
// tasks 4.3 and 4.4): rewind, fork, archive, rename and the archived list,
// through a real core and holder, the fake agent playing an agent that
// declares AIR's session index, archive, rename and rewind and offers
// `session/fork`.

use brindle_transcript::{Point, PointUse};

use super::support::fake_agent::{MANAGES, MANAGES_AIR, cursor_after, declaring, said_as};
use super::*;

/// The notice a rewind adds (`acp/reduce/rewind.rs`'s `REWOUND`).
const REWOUND: &str = "Rewound the conversation. Files the removed turns changed weren't changed back.";

/// A script whose agent manages its conversations, ready in `s1`, and
/// answers prompts `one`, `two` and `three` with messages `m1`, `m2` and
/// `m3` as both adapters do: each turn ends with an end cursor (fork only)
/// after its last message, and each later prompt gets cursor `c2` or `c3`
/// (fork and rewind) anchored after the previous turn's message. The test
/// adds the rest. Gives it and its record.
fn three_turns(dir: &Path, name: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = declaring(dir, name, MANAGES, MANAGES_AIR);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said_as("m1", "One"))
        .step(cursor_after("e1", "m1", false))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(cursor_after("c2", "m1", true))
        .step(said_as("m2", "Two"))
        .step(cursor_after("e2", "m2", false))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(cursor_after("c3", "m2", true))
        .step(said_as("m3", "Three"))
        .step(stop("end_turn"));
    (script, record)
}

/// Runs the three turns of [`three_turns`]' script on session `id`.
fn take_three_turns(client: &mut TestClient, id: SessionId) -> Transcript {
    client.transcript_until(id, "is ready", ready);
    for (n, text) in ["one", "two", "three"].into_iter().enumerate() {
        client.prompt(id, text).unwrap();
        client.transcript_until(id, "has the turn", ended(n + 1));
    }
    client.transcript(id)
}

/// The id of the user entry `text`.
fn user_entry(log: &Transcript, text: &str) -> u64 {
    log.entries()
        .find_map(|(id, entry)| match entry {
            Entry::User { text: said, .. } if said == text => Some(id.0),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no user entry {text:?} in {:?}", says(log)))
}

/// The point on user entry `text`.
fn point_of(log: &Transcript, text: &str) -> Option<Point> {
    log.entry(EntryId(user_entry(log, text))).and_then(Entry::point).cloned()
}

fn point(cursor: &str, uses: PointUse) -> Option<Point> {
    Some(Point { cursor: cursor.into(), uses })
}

fn rewound(log: &Transcript) -> bool {
    notices(log).iter().any(|notice| notice == REWOUND)
}

#[test]
fn a_rewind_cuts_the_log_and_the_next_prompt_gets_its_point() {
    let (mut dir, mut client) = agent_core("agent-rewind", &[]);
    assert!(client.welcome().manage, "a protocol 4 core manages conversations");
    let (mut script, record) = three_turns(&dir.path, "rewind");
    script
        .step("expect _session/rewind")
        .step(r#"respond {"rewound":true}"#)
        .step("expect session/prompt")
        .step(cursor_after("c4", "m1", true))
        .step(said_as("m4", "Four"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let log = take_three_turns(&mut client, id);
    assert_eq!(point_of(&log, "one"), None, "the first prompt has no cursor");
    assert_eq!(point_of(&log, "two"), point("c2", PointUse::ForkAndRewind));
    assert_eq!(point_of(&log, "three"), point("c3", PointUse::ForkAndRewind));

    client.rewind(id, user_entry(&log, "two")).unwrap();
    // The cut's events came before the `OK`.
    let log = client.transcript(id);
    assert_eq!(says(&log), ["user: one", "agent: One"]);
    assert_eq!(notices(&log), [REWOUND]);
    assert_eq!(sent(&record, "_session/rewind", 0)["params"], json!({"sessionId": "s1", "cursorId": "c2"}));
    assert_in_order(&client.events(id), &["rewound "]);

    // The next prompt's cursor is anchored after `one`'s answer, with only
    // the notice between.
    client.prompt(id, "four").unwrap();
    let log = client.transcript_until(id, "has the turn after the rewind", ended(2));
    assert_eq!(says(&log), ["user: one", "agent: One", "user: four", "agent: Four"]);
    assert_eq!(point_of(&log, "four"), point("c4", PointUse::ForkAndRewind));

    // A client attaching later sees no entry that was cut.
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let log = later.transcript(id);
    assert_eq!(says(&log), ["user: one", "agent: One", "user: four", "agent: Four"]);
    assert_eq!(notices(&log), [REWOUND]);
    assert_eq!(point_of(&log, "four"), point("c4", PointUse::ForkAndRewind));
}

#[test]
fn a_refused_rewind_cuts_nothing() {
    let (mut dir, mut client) = agent_core("agent-rewind-refused", &[]);
    let (mut script, record) = declaring(&dir.path, "refused", MANAGES, MANAGES_AIR);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said_as("m1", "One"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(cursor_after("c2", "m1", true))
        .step(said_as("m2", "Two"));
    let gate = script.gate();
    script
        .step(stop("end_turn"))
        .step("expect _session/rewind")
        .step(r#"respond {"rewound":false,"reason":"backgroundWork"}"#)
        .step("expect _session/rewind")
        .step(r#"respond {"rewound":false,"reason":"quotaHold"}"#)
        .step("expect _session/rewind")
        .step(r#"respond-error -32602 "Invalid params" {"cursorId":"c2"}"#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn's message", |log| {
        says(log).contains(&"agent: Two".to_owned())
    });
    let two = user_entry(&log, "two");

    // While the turn runs: refused before anything is sent.
    let refusal = client.rewind(id, two).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: stop the agent's turn first"));
    gate.open();
    client.transcript_until(id, "has the second turn", ended(2));
    // The first prompt has no point to rewind to.
    let refusal = client.rewind(id, user_entry(&log, "one")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: this message can't be rewound to"));
    assert!(!methods(&record).contains(&"_session/rewind".to_owned()), "{:?}", methods(&record));

    // The agent declines: nothing is cut.
    let refusal = client.rewind(id, two).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: background work is running, and rewinding would stop it"));
    let refusal = client.rewind(id, two).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent didn't rewind: quotaHold"));
    let log = client.transcript(id);
    assert_eq!(says(&log), ["user: one", "agent: One", "user: two", "agent: Two"]);
    assert!(notices(&log).is_empty(), "{:?}", notices(&log));
    assert_eq!(point_of(&log, "two"), point("c2", PointUse::ForkAndRewind));

    // An unknown cursor: a notice with the agent's words, and the point
    // goes.
    let refusal = client.rewind(id, two).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: Invalid params"));
    let log = client.transcript_until(id, "has lost the point", |log| point_of(log, "two").is_none());
    assert_eq!(says(&log), ["user: one", "agent: One", "user: two", "agent: Two"]);
    assert_eq!(notices(&log), ["the agent didn't rewind: Invalid params"]);
    assert_eq!(methods(&record).iter().filter(|method| *method == "_session/rewind").count(), 3);
}

#[test]
fn a_prompt_sent_during_a_rewind_waits_for_its_answer() {
    let (mut dir, mut client) = agent_core("agent-rewind-waits", &[]);
    let (mut script, record) = three_turns(&dir.path, "waits");
    script.step("expect _session/rewind");
    let gate = script.gate();
    script
        .step(r#"respond {"rewound":true}"#)
        .step("expect session/prompt")
        .step(cursor_after("c4", "m1", true))
        .step(said_as("m4", "Four"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let log = take_three_turns(&mut client, id);
    let req = 9_000;
    client.send(client::ToCore::AgentRewind(client::AgentRewind { req, session: id, entry: user_entry(&log, "two") }));
    until("the agent gets the rewind", TIMEOUT, || {
        methods(&record).contains(&"_session/rewind".to_owned()).then_some(())
    });

    // Taken, and held until the agent answers.
    client.prompt(id, "four").unwrap();
    assert_eq!(*client.transcript_until(id, "holds the prompt", slot_is(waiting("four"))).slot(), waiting("four"));
    let refusal = client.rewind(id, user_entry(&log, "three")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a rewind, clear or fork is under way"));
    gate.open();
    match client.reply(req) {
        ToClient::Ok(_) => {}
        other => panic!("expected the rewind's OK, got {other:?}"),
    }
    let log = client.transcript_until(id, "has the held prompt's turn", ended(2));
    assert_eq!(says(&log), ["user: one", "agent: One", "user: four", "agent: Four"]);
    assert_eq!(*log.slot(), Slot::Empty);
    assert_eq!(prompts(&record), ["one", "two", "three", "four"], "sent once, after the answer");
    // The prompt follows the cut and its notice.
    let notice = log.entries().find(|(_, entry)| matches!(entry, Entry::Notice { .. })).map(|(id, _)| id.0);
    assert!(notice.is_some_and(|notice| notice < user_entry(&log, "four")), "{:?}", says(&log));
}

/// The core is killed while a rewind is out; the agent answers while no
/// core runs, and the next core still cuts the log (decision 13).
#[test]
fn a_rewind_out_at_a_core_kill_cuts_the_log_on_the_late_answer() {
    let tag = "agent-rewind-killed";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, record) = three_turns(&dir.path, "killed");
    script.step("expect _session/rewind");
    let gate = script.gate();
    script.step(r#"respond {"rewound":true}"#);
    let answered = script.reached();
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = take_three_turns(&mut client, id);
    client.send(client::ToCore::AgentRewind(client::AgentRewind { req: 9_000, session: id, entry: user_entry(&log, "two") }));
    // The agent has the rewind, so the holder has the checkpoint before it.
    until("the agent gets the rewind", TIMEOUT, || {
        methods(&record).contains(&"_session/rewind".to_owned()).then_some(())
    });

    let mut client = kill_and_restart_core(&mut dir, &mut client, &format!("token-{tag}"), || {
        gate.open();
        reaches(&answered);
    });
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the cut", rewound);
    assert_eq!(says(&log), ["user: one", "agent: One"]);
    assert_eq!(notices(&log), [REWOUND]);
}

/// A chooser of `script`, working in `cwd` (`agents-session-list`).
fn choosing_agent(script: &Path, cwd: &str) -> client::SpawnAgent {
    client::SpawnAgent {
        cwd: Some(cwd.to_owned()),
        start: Some(client::SpawnStart::Choose),
        ..client_agent(script)
    }
}

#[test]
fn a_fork_closes_the_new_conversation_and_names_it_and_the_sources_own_is_refused() {
    let (mut dir, mut client) = agent_core("agent-fork", &[]);
    let (mut script, record) = three_turns(&dir.path, "fork");
    script
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f1"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f2"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/fork")
        .step(r#"respond-error -32603 "Internal error" {"details":"fork failed"}"#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let log = take_three_turns(&mut client, id);
    assert!(log.conversation().is_some_and(|conversation| conversation.fork), "the conversation forks");
    let cwd = log.conversation().map(|conversation| conversation.cwd.clone()).unwrap();
    let before = client.events(id).len();

    let forked = client.fork(id, Some(user_entry(&log, "two"))).unwrap();
    assert_eq!(forked, client::AgentConversation { id: "f1".into(), cwd: cwd.clone(), kept: Vec::new() });
    let whole = client.fork(id, None).unwrap();
    assert_eq!(whole, client::AgentConversation { id: "f2".into(), cwd: cwd.clone(), kept: Vec::new() });
    let refusal = client.fork(id, None).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: Internal error: fork failed"));
    // No fork from a message without a point.
    let refusal = client.fork(id, Some(user_entry(&log, "one"))).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: this message can't be forked from"));

    assert_eq!(
        sent(&record, "session/fork", 0)["params"],
        json!({"sessionId": "s1", "cwd": cwd, "mcpServers": [], "cursorId": "c2"})
    );
    assert_eq!(sent(&record, "session/close", 0)["params"], json!({"sessionId": "f1"}));
    assert_eq!(sent(&record, "session/fork", 1)["params"], json!({"sessionId": "s1", "cwd": cwd, "mcpServers": []}));
    assert_eq!(sent(&record, "session/close", 1)["params"], json!({"sessionId": "f2"}));
    // The source is untouched.
    assert_eq!(client.events(id).len(), before, "{:?}", &client.events(id)[before..]);
    assert_eq!(says(&client.transcript(id)), says(&log));

    // The session's own conversation is archived and renamed in its zone.
    let refusal = client.archive(id, "s1", true).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: close its zone first"));
    let refusal = client.rename(id, "s1", "Mine").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: rename the session's own conversation in its zone"));
    let sent_methods = methods(&record);
    assert!(
        !sent_methods.iter().any(|method| method.starts_with("_session/")),
        "the agent was sent nothing for them: {sent_methods:?}"
    );
}

#[test]
fn an_agent_that_cant_fork_or_rewind_is_refused_by_name() {
    let (mut dir, mut client) = agent_core("agent-manage-refused", &[]);
    // Lists, with no AIR declaration and no fork.
    let (mut script, record) = continuable(&dir.path, "plain", LISTS);
    script.step("expect session/prompt").step(said("One")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "has the turn", ended(1));
    let refusal = client.fork(id, None).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent can't fork conversations"));
    let refusal = client.rewind(id, user_entry(&log, "one")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent can't rewind conversations"));
    let refusal = client.archive(id, "c7", true).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent can't archive conversations"));
    let refusal = client.list_stage(id, None, true).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent can't list archived conversations"));
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt"]);
}

#[test]
fn a_chooser_archives_renames_and_lists_the_archived_conversations() {
    let (mut dir, mut client) = agent_core("agent-archive", &[]);
    let cwd = dir.path.display().to_string();
    let (mut script, record) = declaring(&dir.path, "archive", MANAGES, MANAGES_AIR);
    let row = |id: &str, archived: bool, state: Option<&str>| {
        let mut air = json!({"version": 1, "archived": archived, "lastPromptAt": "2026-12-10T09:00:00Z"});
        if let Some(state) = state {
            air["state"] = json!(state);
        }
        json!({"sessionId": id, "cwd": cwd, "title": id, "updatedAt": "2026-12-10T09:05:00Z",
               "_meta": {"jetbrains": {"air": air}}})
    };
    script
        .step("expect session/list")
        .step(format!("respond {}", json!({"sessions": [row("c7", false, Some("requires_action")), row("c8", false, None)]})))
        .step("expect _session/archive")
        .step("respond {}")
        .step("expect session/list")
        .step(format!("respond {}", json!({"sessions": [row("c7", true, None)], "nextCursor": null})))
        .step("expect _session/rename")
        .step(r#"respond-error -32600 "Invalid request" {"reason":"archived"}"#)
        .step("expect _session/unarchive")
        .step("respond {}")
        .step("expect _session/rename")
        .step("respond {}");
    let (id, _) = spawned(&mut client, &mut dir, choosing_agent(&script.write(), &cwd));
    client.transcript_until(id, "is choosing", |log| matches!(log.agent(), AgentState::Choosing { .. }));

    let listed = client.list_conversations(id, None).unwrap();
    assert!(listed.index, "the agent serves the index");
    assert_eq!(conversation_ids(&listed), ["c7", "c8"]);
    assert_eq!(listed.conversations[0].state, Some(client::RowState::NeedsInput));
    assert_eq!(listed.conversations[0].prompted.as_deref(), Some("2026-12-10T09:00:00Z"));
    assert!(!listed.conversations[0].archived);
    assert_eq!(listed.conversations[1].state, None, "a row without a state");

    client.archive(id, "c7", true).unwrap();
    let archived = client.list_stage(id, None, true).unwrap();
    assert_eq!(conversation_ids(&archived), ["c7"]);
    assert!(archived.conversations[0].archived);
    assert_eq!(archived.next, None, "a null next cursor is the last page");
    let refusal = client.rename(id, "c7", "Renamed").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: an archived conversation can't be renamed"));
    client.archive(id, "c7", false).unwrap();
    // A title that cleans to nothing is refused before anything is sent.
    let refusal = client.rename(id, "c7", "   ").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the title is blank"));
    client.rename(id, "c7", "Renamed").unwrap();

    let sent_list = |n| sent(&record, "session/list", n)["params"].clone();
    assert_eq!(
        sent_list(0),
        json!({"cwd": cwd, "_meta": {"jetbrains": {"air": {"list": {"limit": 100, "archived": "unarchived"}}}}})
    );
    assert_eq!(
        sent_list(1),
        json!({"cwd": cwd, "_meta": {"jetbrains": {"air": {"list": {"limit": 100, "archived": "archived"}}}}})
    );
    assert_eq!(sent(&record, "_session/archive", 0)["params"], json!({"sessionId": "c7"}));
    assert_eq!(sent(&record, "_session/unarchive", 0)["params"], json!({"sessionId": "c7"}));
    assert_eq!(sent(&record, "_session/rename", 1)["params"], json!({"sessionId": "c7", "title": "Renamed"}));
    assert_eq!(
        methods(&record),
        ["initialize", "session/list", "_session/archive", "session/list", "_session/rename", "_session/unarchive", "_session/rename"]
    );
    assert!(!methods(&record).contains(&"session/delete".to_owned()));
    // Still choosing: none of it chose a conversation.
    assert!(matches!(client.transcript(id).agent(), AgentState::Choosing { .. }));
}
