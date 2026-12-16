// OpenSpec change `agents-login`, task 5.3: terminal login methods, and a
// restart while the agent needs a login (decision 8).

use super::*;

#[test]
fn initialize_advertises_terminal_logins_and_a_terminal_method_is_the_clients_to_run() {
    let (mut dir, mut client) = agent_core("agent-login-terminal", &[]);
    let (mut script, record) = offering_logins(&dir.path, "login-terminal", NEITHER, TERMINAL_LOGIN);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let log = client.transcript_until(id, "needs a login", needs_any_login);

    // `auth.terminal` and boolean options (`agents-commands`), and no `fs`
    // or `terminal` capability.
    assert_eq!(sent(&record, "initialize", 0)["params"]["clientCapabilities"], capabilities());
    let terminal = LoginMethod {
        id: "cli-login".into(),
        name: "Log in from the terminal".into(),
        description: None,
        kind: LoginKind::Terminal {
            args: vec!["login".into()],
            env: [("LOGIN_MODE".to_owned(), "device".to_owned())].into(),
        },
    };
    let AgentState::LoginRequired { methods: offered, .. } = log.agent() else {
        panic!("{:?}", log.agent());
    };
    assert_eq!(offered.iter().map(|method| method.id.as_str()).collect::<Vec<_>>(), ["oauth-personal", "cli-login"]);
    assert_eq!(offered[1], terminal);

    let refusal = client.login(id, "cli-login").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: login method \"cli-login\" runs in a terminal, which Brindle opens"));
    assert!(needs_any_login(&client.transcript(id)));
    assert_eq!(methods(&record), ["initialize", "session/new"]);
}

#[test]
fn a_restart_while_a_login_is_needed_at_the_start_runs_a_new_agent_with_session_new() {
    let (mut dir, mut client) = agent_core("agent-login-restart-new", &[]);
    let (mut script, first) = offering_logins(&dir.path, "restart-new", NEITHER, TERMINAL_LOGIN);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "needs a login", needs_any_login);

    let (mut again, record) = offering_logins(&dir.path, "restart-new-again", NEITHER, TERMINAL_LOGIN);
    again
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("logged in"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    let info = listed(&mut client, id).expect("listed");
    assert_ne!(info.pid, old, "a new agent process");
    assert!(info.command.contains("restart-new-again.script"), "{}", info.command);
    assert!(gone(old), "the old agent was hung up");

    // No exit in the log, and no `EXIT`: the session went on.
    let events = client.events(id);
    assert_in_order(&events, &[
        "state LoginRequired",
        &format!("notice {RESTARTED_AFTER_LOGIN}"),
        "state Starting",
        "conversation s1",
        "state Ready",
    ]);
    let states = agent_states(&events);
    assert!(!states.iter().any(|state| matches!(state, AgentState::Exited { .. })), "{states:?}");
    assert!(exits_of(&mut client, id).is_empty());
    // The new agent was sent `initialize` with `auth.terminal`, then
    // `session/new`; the old one nothing more.
    assert_eq!(methods(&first), ["initialize", "session/new"]);
    assert_eq!(methods(&record), ["initialize", "session/new"]);
    assert_eq!(sent(&record, "initialize", 0)["params"]["clientCapabilities"], capabilities());

    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: logged in"]);
}

#[test]
fn a_restart_after_a_prompts_login_demand_takes_up_the_same_session_keeping_the_log() {
    let (mut dir, mut client) = agent_core("agent-login-restart-resume", &[]);
    let (mut script, first) = offering_logins(&dir.path, "restart-resume", RESUME_AND_LOAD, TERMINAL_LOGIN);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/prompt");
    let gate = script.gate();
    script.step(r#"respond-error -32000 "session expired""#);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.prompt(id, "two").unwrap();
    client.prompt(id, "three").unwrap();
    gate.open();
    let before = client.transcript_until(id, "needs a login", needs_any_login);
    assert_eq!(*before.slot(), held("three", HoldReason::LoginRequired));

    let (mut again, record) = initialized(&dir.path, "restart-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("third"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert!(gone(old), "the old agent was hung up");
    assert!(exits_of(&mut client, id).is_empty());

    // The same ACP session is taken up, and the log and the held prompt
    // are kept.
    assert_eq!(methods(&record), ["initialize", "session/resume"]);
    assert_eq!(sent(&record, "session/resume", 0)["params"]["sessionId"], json!("s1"));
    assert_eq!(says(&log), says(&before));
    assert_eq!(*log.slot(), held("three", HoldReason::LoginRequired));
    assert_in_order(&client.events(id), &[
        "state LoginRequired",
        &format!("notice {RESTARTED_AFTER_LOGIN}"),
        "state Starting",
        "conversation s1",
        "state Ready",
    ]);

    client.resend(id).unwrap();
    client.transcript_until(id, "has the resent prompt's turn", |log| says(log).contains(&"agent: third".to_owned()));
    prompted(&record, &["three"]);
    assert_eq!(prompts(&first), ["one", "two"]);
}

/// A terminal login's restart moves the session to a new agent process at
/// once, without waiting for the old one to exit (OpenSpec change
/// `agents-shared-process`, decision 9): a close right after it ends the
/// session, and the old process, retired, ends with it.
#[test]
fn a_close_right_after_a_terminal_logins_restart_ends_the_session() {
    let (mut dir, mut client) = agent_core("agent-login-restart-closed", &[]);
    let (mut script, _) = offering_logins(&dir.path, "restart-closed", NEITHER, TERMINAL_LOGIN);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    // Past the demand it waits here, reading nothing: the hang-up doesn't
    // end it until the gate opens.
    let gate = script.gate();
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "needs a login", needs_any_login);

    let (again, _record) = offering_logins(&dir.path, "restart-closed-again", NEITHER, TERMINAL_LOGIN);
    client.restart(id, &again.write()).unwrap();
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    gate.open();
    exit_of(&mut client, id);
    assert!(gone(old));
    assert!(listed(&mut client, id).is_none());
}
