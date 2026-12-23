// OpenSpec change `agents-login`, task 5.1: logging the agent in through
// the core.

use super::*;

/// The agent states from the first that needs a login on.
fn from_login(events: &[Event]) -> Vec<AgentState> {
    agent_states(events)
        .into_iter()
        .skip_while(|state| !matches!(state, AgentState::LoginRequired { .. }))
        .collect()
}

#[test]
fn login_required_by_session_new_refuses_prompts() {
    let (mut dir, mut client) = agent_core("agent-login-new", &[]);
    let (script, _) = login_at_start(&dir, "login-new");
    let (id, pid) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    let refusal = client.prompt(id, "hi").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));
    assert!(alive(pid), "the session stays running");
}

#[test]
fn login_demanded_by_a_prompt_holds_the_waiting_one() {
    let (mut dir, mut client) = agent_core("agent-login-prompt", &[]);
    let (mut script, record) = offering_logins(&dir.path, "login-prompt", NEITHER, TWO_LOGINS);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/prompt");
    let gate = script.gate();
    script.step(r#"respond-error -32000 "session expired""#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();

    let wanted = needs_login("session expired");
    let log = client.transcript_until(id, "needs a login", |log| *log.agent() == wanted);
    assert!(matches!(log.turn(), TurnState::Failed { .. }), "{:?}", log.turn());
    assert_eq!(*log.slot(), held("two", HoldReason::LoginRequired));
    assert_in_order(&client.events(id), &["queue held two LoginRequired", "turn Failed", "state LoginRequired"]);
    let refusal = client.resend(id).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));
    client.unqueue(id).unwrap();
    assert_eq!(prompts(&record), ["one"]);
}

#[test]
fn a_login_at_the_start_sends_authenticate_then_session_new_and_takes_prompts() {
    let (mut dir, mut client) = agent_core("agent-login-start", &[]);
    let (mut script, record) = login_at_start(&dir, "login-start");
    script.step("expect authenticate");
    let gate = script.gate();
    script
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("logged in"))
        .step(stop("end_turn"));
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    client.login(id, "oauth-personal").unwrap();
    let wanted = logging_in("oauth-personal", "Log in with Google");
    client.transcript_until(id, "is logging in", |log| *log.agent() == wanted);
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Working));
    let refusal = client.prompt(id, "too soon").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent is logging in"));
    let refusal = client.login(id, "api-key").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a login is already running"));
    gate.open();

    client.transcript_until(id, "is ready", ready);
    assert_eq!(
        from_login(&client.events(id)),
        [
            needs_login("log in first"),
            logging_in("oauth-personal", "Log in with Google"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()), steering: false },
        ]
    );
    assert_in_order(&client.events(id), &["state LoggingIn", "state Starting", "conversation s1", "state Ready"]);
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "session/new"]);
    let authenticate = sent(&record, "authenticate", 0);
    assert_eq!(
        (authenticate["id"].clone(), authenticate["params"].clone()),
        (json!(member_id(2)), json!({"methodId": "oauth-personal"}))
    );
    assert_eq!(sent(&record, "session/new", 1)["id"], json!(member_id(3)));

    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: logged in"]);
}

#[test]
fn a_failed_login_offers_the_methods_again() {
    let (mut dir, mut client) = agent_core("agent-login-failed", &[]);
    let (mut script, record) = login_at_start(&dir, "login-failed");
    script
        .step("expect authenticate")
        .step(r#"respond-error -32603 "browser login timed out""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    client.login(id, "api-key").unwrap();
    let wanted = needs_login("browser login timed out");
    client.transcript_until(id, "needs a login again", |log| *log.agent() == wanted);
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));

    client.login(id, "oauth-personal").unwrap();
    client.transcript_until(id, "is ready", ready);
    assert_eq!(
        from_login(&client.events(id)),
        [
            needs_login("log in first"),
            logging_in("api-key", "API Key"),
            needs_login("browser login timed out"),
            logging_in("oauth-personal", "Log in with Google"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()), steering: false },
        ]
    );
    let chosen: Vec<Value> = (0..2).map(|n| sent(&record, "authenticate", n)["params"]["methodId"].clone()).collect();
    assert_eq!(chosen, [json!("api-key"), json!("oauth-personal")]);
}

#[test]
fn a_cancelled_login_sends_cancel_request_and_ignores_the_late_answer() {
    let (mut dir, mut client) = agent_core("agent-login-cancel", &[]);
    let (mut script, record) = login_at_start(&dir, "login-cancel");
    // The late answer to the cancelled `authenticate` (the session's
    // second request), then a request of the agent's own: its answer,
    // recorded, says the core has read the late one.
    let ping = json!({"jsonrpc": "2.0", "id": "ping", "method": "_vendor/ping", "params": {}});
    script
        .step("expect authenticate")
        .step("expect $/cancel_request")
        .step(format!("respond-to {} {{}}", member_id(2)))
        .step(format!("send {ping}"))
        .step(r#"expect-response "ping""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    client.login(id, "oauth-personal").unwrap();
    let wanted = logging_in("oauth-personal", "Log in with Google");
    client.transcript_until(id, "is logging in", |log| *log.agent() == wanted);
    client.cancel(id);
    let wanted = needs_login("log in first");
    client.transcript_until(id, "needs a login again", |log| *log.agent() == wanted);

    // The agent was told which request was cancelled, and its late `{}`
    // started nothing.
    answered(&record, 1);
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "$/cancel_request"]);
    let authenticate = sent(&record, "authenticate", 0)["id"].clone();
    assert_eq!(sent(&record, "$/cancel_request", 0)["params"], json!({"requestId": authenticate}));
    assert!(sent(&record, "$/cancel_request", 0).get("id").is_none(), "a notification");
    assert_eq!(*client.transcript(id).agent(), needs_login("log in first"));

    // Choosing again is taken.
    client.login(id, "api-key").unwrap();
    client.transcript_until(id, "is ready", ready);
    assert_eq!(
        from_login(&client.events(id)),
        [
            needs_login("log in first"),
            logging_in("oauth-personal", "Log in with Google"),
            needs_login("log in first"),
            logging_in("api-key", "API Key"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()), steering: false },
        ]
    );
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "authenticate", "$/cancel_request", "authenticate", "session/new"]
    );
}

#[test]
fn a_login_after_a_prompts_demand_carries_on_and_the_held_prompt_goes_by_a_resend() {
    let (mut dir, mut client) = agent_core("agent-login-resend", &[]);
    let (mut script, record) = offering_logins(&dir.path, "login-resend", NEITHER, TWO_LOGINS);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/prompt");
    let gate = script.gate();
    script
        .step(r#"respond-error -32000 "session expired""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("sent again"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();
    let wanted = needs_login("session expired");
    client.transcript_until(id, "needs a login", |log| *log.agent() == wanted);

    client.login(id, "oauth-personal").unwrap();
    let log = client.transcript_until(id, "is ready again", ready);
    assert_in_order(&client.events(id), &["state LoginRequired", "state LoggingIn", "state Ready"]);
    // Neither prompt went again on its own, and no new session was made.
    assert_eq!(*log.slot(), held("two", HoldReason::LoginRequired));
    assert!(matches!(log.turn(), TurnState::Failed { .. }), "{:?}", log.turn());
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt", "authenticate"]);

    client.resend(id).unwrap();
    let log = client.transcript_until(id, "has the resent prompt's turn", |log| {
        says(log).contains(&"agent: sent again".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(*log.slot(), Slot::Empty);
    prompted(&record, &["one", "two"]);
    assert_eq!(sent(&record, "session/prompt", 1)["params"]["sessionId"], json!("s1"));
}

#[test]
fn a_login_for_an_unknown_method_or_while_ready_is_refused() {
    let (mut dir, mut client) = agent_core("agent-login-refused", &[]);
    let (mut script, record) = login_at_start(&dir, "login-refused");
    script.step("expect authenticate").step("respond {}").step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    let refusal = client.login(id, "no-such-method").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent offers no login method \"no-such-method\""));
    assert_eq!(*client.transcript(id).agent(), needs_login("log in first"));

    // The one login that went out is the next one's.
    client.login(id, "api-key").unwrap();
    client.transcript_until(id, "is ready", ready);
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "session/new"]);
    assert_eq!(sent(&record, "authenticate", 0)["params"]["methodId"], json!("api-key"));

    let refusal = client.login(id, "api-key").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't waiting for a login"));
    let terminal = client.list().into_iter().find(|info| info.session == id).expect("listed");
    assert_eq!(terminal.agent.map(|agent| agent.activity), Some(AgentActivity::Idle));
}

#[test]
fn the_session_list_shows_each_agents_activity() {
    let (mut dir, mut client) = agent_core("agent-activities", &[]);
    // Starting: initialize never answered.
    let mut starting = AgentScript::new(&dir.path, "starting");
    starting.step("expect initialize");
    let (starting, _) = spawned(&mut client, &mut dir, client_agent(&starting.write()));
    // A new session, ready.
    let (script, _) = agent_script(&dir, "new", &[]);
    let (new, _) = spawned(&mut client, &mut dir, client_agent(&script));
    // Waiting on a permission.
    let (script, _) = asks_permission(&dir, "blocked");
    let (blocked_id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    // A turn ended with each stop reason that tells.
    let stopped = |client: &mut TestClient, dir: &mut TempDir, reason: &str| {
        let (mut script, _) = started(&dir.path, reason);
        script.step("expect session/prompt");
        if reason == "cancelled" {
            script.step("expect session/cancel");
        }
        script.step(stop(reason));
        spawned(client, dir, client_agent(&script.write())).0
    };
    let done = stopped(&mut client, &mut dir, "end_turn");
    let refused = stopped(&mut client, &mut dir, "refusal");
    let cancelled = stopped(&mut client, &mut dir, "cancelled");

    client.transcript_until(new, "is ready", ready);
    for id in [blocked_id, done, refused, cancelled] {
        client.transcript_until(id, "is ready", ready);
        client.prompt(id, "go").unwrap();
    }
    client.transcript_until(blocked_id, "waits on the permission", blocked);
    client.transcript_until(done, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    client.transcript_until(refused, "has the turn's end", turn_is(end(StopReason::Refusal)));
    client.cancel(cancelled);
    client.transcript_until(cancelled, "has the turn's end", turn_is(end(StopReason::Cancelled)));

    for (id, activity) in [
        (starting, AgentActivity::Working),
        (new, AgentActivity::Idle),
        (blocked_id, AgentActivity::Blocked),
        (done, AgentActivity::Done),
        (refused, AgentActivity::Error),
        (cancelled, AgentActivity::Idle),
    ] {
        assert_eq!(activity_of(&mut client, id), Some(activity), "session {id}");
    }
}

#[test]
fn a_line_that_isnt_json_is_a_notice_and_the_session_carries_on() {
    let (mut dir, mut client) = agent_core("agent-not-json", &[]);
    let (mut script, _) = started(&dir.path, "not-json");
    script
        .step("expect session/prompt")
        .step("send-raw hello world")
        .step(said("still fine"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: still fine"]);
    let notices = notices(&log);
    assert!(
        notices.iter().any(|notice| notice.contains("wasn't an ACP message")),
        "{notices:?}"
    );
}

/// Every event the client folds is decoded with `Event::from_value` and
/// must encode back to the very JSON it came as (the test client's
/// `fold`): so each is one of protocol 4's forms. This run has the
/// conversation, a turn, a queue, a permission, a cancel and an exit; the
/// trim's are in
/// [`a_log_past_16_mib_drops_its_oldest_entries`].
#[test]
fn every_event_of_a_session_decodes_as_protocol_4s() {
    let (mut dir, mut client) = agent_core("agent-decodes", &[]);
    let (mut script, _) = started(&dir.path, "decodes");
    script
        .step("expect session/prompt")
        .step(said("thinking"))
        .step(said(" aloud"))
        .step(ask("perm-1"))
        .step("expect session/cancel")
        .step(r#"expect-response "perm-1""#)
        .step(stop("cancelled"))
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "tool_call", "toolCallId": "call_2",
                            "title": "Run tests", "kind": "execute", "status": "in_progress"})))
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_2", "status": "failed"})))
        .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hmm"}})))
        .step("send-raw not json")
        .step("stderr fake: giving up")
        .step("exit 3");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    client.cancel(id);
    client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::Cancelled)));
    client.resend(id).unwrap();
    assert_eq!(exit_of(&mut client, id).code, Some(3));

    let events = client.events(id);
    let mut kinds: Vec<&str> = events.iter().map(kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(
        kinds,
        ["added", "agent", "answered", "appended", "conversation", "queue", "tool_changed", "turn"]
    );
}

/// The client's log, and a fresh attach's, after an agent said 17
/// messages of 1 MiB each in one turn.
#[test]
fn a_log_past_16_mib_drops_its_oldest_entries() {
    const MESSAGES: usize = 17;
    let (mut dir, mut client) = agent_core("agent-trim", &[]);
    let (mut script, _) = started(&dir.path, "trim");
    // Each message exactly 1 MiB, the most one entry holds
    // (`agents-event-bounds` decision 2), so each stays one entry.
    let text = |n: usize| format!("{n:02}:{}", "x".repeat(1024 * 1024 - 3));
    script.step("expect session/prompt");
    for n in 0..MESSAGES {
        // A thought between two messages makes each its own entry.
        script
            .step(said(&text(n)))
            .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}})));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "talk").unwrap();
    let live = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));

    assert!(live.dropped() > 0, "nothing was dropped");
    assert!(live.encoded_len() <= 16 * 1024 * 1024, "{}", live.encoded_len());
    let messages: Vec<String> = says(&live).into_iter().filter(|line| line.starts_with("agent: ")).collect();
    assert!(messages.len() < MESSAGES, "{} messages kept", messages.len());
    assert_eq!(messages.last(), Some(&format!("agent: {}", text(MESSAGES - 1))), "the latest is intact");
    assert!(says(&live).iter().all(|line| line != "user: talk"), "the oldest entry went first");
    let dropped = live.dropped();
    assert!(live.entries().next().is_some_and(|(first, _)| first.0 == dropped + 1));

    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let events = later.events(id);
    assert!(
        matches!(events.first(), Some(Event::Trimmed { dropped: replayed, .. }) if *replayed == dropped),
        "the replay starts with {:?}",
        events.first().map(shape)
    );
    // A fresh attach gets the newest page (agents-log-paging): the newest
    // entries as the live copy holds them, behind a window over the rest.
    let paged = later.transcript(id);
    let window = paged.window().expect("a 1 MiB entry passes a page");
    let held: Vec<_> = paged.entries().map(|(id, entry)| (id, entry.clone())).collect();
    let newest: Vec<_> = live
        .entries()
        .filter(|(id, _)| *id >= window.from)
        .map(|(id, entry)| (id, entry.clone()))
        .collect();
    assert_eq!(held, newest);
    assert_eq!(window.earlier as usize + held.len(), live.entries().count());
    assert_eq!(paged.dropped(), dropped);
}
