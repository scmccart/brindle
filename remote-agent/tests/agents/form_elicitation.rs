//! OpenSpec change `agents-form-elicitation`, tasks 3.1 and 3.2: an
//! agent's form held as a question by a real core, answered by
//! `AGENT_REPLY` from the attached client alone, across a client's absence
//! and a core's kill, withdrawn by the agent, cancelled by a stop, and
//! refused past the cap or in URL mode.

use std::collections::BTreeMap;

use brindle_remote_protocol::client::Reply;
use brindle_transcript::{FormValue, QuestionOutcome};

use support::fake_agent::{cancel_request, elicit, fruit_form};

use super::*;

/// The log's questions, each as its entry and outcome.
fn questions(log: &Transcript) -> Vec<(u64, Option<QuestionOutcome>)> {
    log.entries()
        .filter_map(|(id, entry)| match entry {
            Entry::Question { outcome, .. } => Some((id.0, outcome.clone())),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        })
        .collect()
}

/// Whether the log holds a question still waiting, its turn blocked.
fn asking(log: &Transcript) -> bool {
    blocked(log) && questions(log).iter().any(|(_, outcome)| outcome.is_none())
}

/// The one question's entry; the log holds exactly one.
fn the_question(log: &Transcript) -> u64 {
    let asked = questions(log);
    let [(entry, _)] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    *entry
}

/// A submit of `values`, by field key.
fn submit(values: &[(&str, Value)]) -> Reply {
    Reply::Submit {
        values: values.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect(),
    }
}

/// What the agent was answered for its request `id`: the response's
/// `result`.
fn result_sent(response: &Value, id: &str) -> Value {
    assert_eq!(response["id"], json!(id), "{response}");
    response["result"].clone()
}

/// A script whose first prompt asks [`fruit_form`] as request `q1` and,
/// once it is answered, ends the turn with `end_turn`.
fn asks_fruit(dir: &TempDir, name: &str) -> (PathBuf, PathBuf) {
    let (mut script, record) = started(&dir.path, name);
    script
        .step("expect session/prompt")
        .step(elicit("q1", fruit_form()))
        .step(r#"expect-response "q1""#)
        .step(said("done"))
        .step(stop("end_turn"));
    (script.write(), record)
}

/// Task 3.1 and 3.2: a form waits with no client, a client without the
/// session attached is refused, and the client attaching later answers it.
#[test]
fn a_form_waits_for_a_client_and_is_answered_after_an_attach() {
    let (mut dir, mut client) = agent_core("agent-form-detached", &[]);
    let (script, record) = asks_fruit(&dir, "form-detached");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();
    let log = client.transcript_until(id, "waits on the question", asking);
    let entry = the_question(&log);

    // Only the client that has the session attached may answer.
    let mut other = TestClient::hello(&dir.path, "other");
    let refusal = other.answer_question(id, entry, submit(&[("fruit", json!("apple"))])).unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
    drop(other);
    drop(client);

    let mut later = TestClient::hello(&dir.path, "later");
    assert!(eventually(TIMEOUT, || listed(&mut later, id).is_some_and(|info| !info.attached)));
    assert_eq!(activity_of(&mut later, id), Some(AgentActivity::Blocked));
    later.attach_agent(id).unwrap();
    // Nobody answered it meanwhile.
    assert_eq!(questions(&later.transcript(id)), [(entry, None)]);
    assert!(responses(&record).is_empty());

    later.answer_question(id, entry, submit(&[("fruit", json!("pear")), ("note", json!("ripe"))])).unwrap();
    let answers = answered(&record, 1);
    assert_eq!(
        result_sent(&answers[0], "q1"),
        json!({"action": "accept", "content": {"fruit": "pear", "note": "ripe"}})
    );
    let log = later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let values = BTreeMap::from([
        ("fruit".to_owned(), FormValue::Text("pear".into())),
        ("note".to_owned(), FormValue::Text("ripe".into())),
    ]);
    assert_eq!(questions(&log), [(entry, Some(QuestionOutcome::Answered { values }))]);
    assert_in_order(&later.events(id), &["replied Answered", "turn Working", "agent done"]);
}

/// Task 3.2: a reply the form refuses, one naming an entry that isn't a
/// question, and one to a question already answered are refused naming
/// it, and the agent is answered once.
#[test]
fn a_reply_to_an_answered_question_is_refused_naming_it() {
    let (mut dir, mut client) = agent_core("agent-form-twice", &[]);
    let (script, record) = asks_fruit(&dir, "form-twice");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();
    let log = client.transcript_until(id, "waits on the question", asking);
    let entry = the_question(&log);
    let user = log
        .entries()
        .find_map(|(id, entry)| matches!(entry, Entry::User { .. }).then_some(id.0))
        .expect("the prompt's entry");

    let missing = client.answer_question(id, entry, submit(&[("note", json!("ripe"))])).unwrap_err();
    assert_eq!(missing.message, format!("session {id}: question {entry}: field `fruit` is required"));
    let wrong = client.answer_question(id, entry, submit(&[("fruit", json!("plum"))])).unwrap_err();
    assert_eq!(wrong.message, format!("session {id}: question {entry}: field `fruit` isn't one of its choices"));
    let not_one = client.answer_question(id, user, Reply::Skip).unwrap_err();
    assert_eq!(not_one.message, format!("session {id}: entry {user} isn't a question"));

    client.answer_question(id, entry, Reply::Skip).unwrap();
    let again = client.answer_question(id, entry, submit(&[("fruit", json!("apple"))])).unwrap_err();
    assert_eq!(again.message, format!("session {id}: question {entry} was already answered"));
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(questions(&log), [(entry, Some(QuestionOutcome::Skipped))]);
    let answers = answered(&record, 1);
    assert_eq!(answers.len(), 1);
    assert_eq!(result_sent(&answers[0], "q1"), json!({"action": "decline"}));
}

/// Task 3.2: the core is killed while a form waits; the next core adopts
/// the question with the agent's request id, and the reply goes to it once.
#[test]
fn a_waiting_form_survives_a_core_kill_and_is_answered_once() {
    let token = "token-agent-form-killed";
    let (mut dir, mut client) = agent_core("agent-form-killed", &[]);
    let (script, record) = asks_fruit(&dir, "form-killed");
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();
    // The question is checkpointed on arrival, before the client hears of it.
    let entry = the_question(&client.transcript_until(id, "waits on the question", asking));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the question back", asking);
    assert_eq!(questions(&log), [(entry, None)]);
    assert!(responses(&record).is_empty());

    client.answer_question(id, entry, submit(&[("fruit", json!("apple"))])).unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let values = BTreeMap::from([("fruit".to_owned(), FormValue::Text("apple".into()))]);
    assert_eq!(questions(&log), [(entry, Some(QuestionOutcome::Answered { values }))]);
    let answers = responses(&record);
    assert_eq!(answers.len(), 1, "answered once: {answers:?}");
    assert_eq!(result_sent(&answers[0], "q1"), json!({"action": "accept", "content": {"fruit": "apple"}}));
}

/// Task 3.2: the agent withdraws its waiting form with `$/cancel_request`;
/// the question reads withdrawn, the agent is answered `cancel` once, and
/// the turn goes on.
#[test]
fn a_form_the_agent_withdraws_is_answered_cancel_and_recorded_withdrawn() {
    let (mut dir, mut client) = agent_core("agent-form-withdrawn", &[]);
    let (mut script, record) = started(&dir.path, "form-withdrawn");
    script.step("expect session/prompt").step(elicit("q1", fruit_form()));
    let gate = script.gate();
    script
        .step(cancel_request("q1"))
        .step(r#"expect-response "q1""#)
        .step(said("never mind"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();
    let entry = the_question(&client.transcript_until(id, "waits on the question", asking));

    gate.open();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(questions(&log), [(entry, Some(QuestionOutcome::Withdrawn))]);
    assert_eq!(says(&log), ["user: ask", "agent: never mind"]);
    assert_in_order(&client.events(id), &["replied Withdrawn", "turn Working", "agent never mind"]);
    let answers = responses(&record);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(result_sent(&answers[0], "q1"), json!({"action": "cancel"}));
    let refused = client.answer_question(id, entry, Reply::Skip).unwrap_err();
    assert_eq!(refused.message, format!("session {id}: question {entry} was already answered"));
}

/// Task 3.2: a stop while a form waits sends `session/cancel` and answers
/// the form `cancel`, recorded cancelled.
#[test]
fn a_cancel_answers_a_waiting_form_cancel() {
    let (mut dir, mut client) = agent_core("agent-form-cancel", &[]);
    let (mut script, record) = started(&dir.path, "form-cancel");
    script
        .step("expect session/prompt")
        .step(elicit("q1", fruit_form()))
        .step("expect session/cancel")
        .step(r#"expect-response "q1""#)
        .step(stop("cancelled"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();
    let entry = the_question(&client.transcript_until(id, "waits on the question", asking));
    client.cancel(id);

    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::Cancelled)));
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt", "session/cancel"]);
    let answers = responses(&record);
    assert_eq!(result_sent(&answers[0], "q1"), json!({"action": "cancel"}));
    assert_eq!(questions(&log), [(entry, Some(QuestionOutcome::Cancelled))]);
}

/// Task 3.2: with ten permissions and six questions waiting, the cap of
/// sixteen is full, so a seventh question is answered `cancel` at once
/// with a notice, and the others keep waiting.
#[test]
fn a_form_past_the_cap_is_answered_cancel_with_permissions_waiting() {
    let (mut dir, mut client) = agent_core("agent-form-cap", &[]);
    let (mut script, record) = started(&dir.path, "form-cap");
    script.step("expect session/prompt");
    for n in 0..10 {
        script.step(ask(&format!("p{n}")));
    }
    for n in 0..7 {
        script.step(elicit(&format!("q{n}"), fruit_form()));
    }
    script.step(r#"expect-response "q6""#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();

    let log = client.transcript_until(id, "has every request", |log| questions(log).len() == 7);
    let answers = answered(&record, 1);
    assert_eq!(result_sent(&answers[0], "q6"), json!({"action": "cancel"}));
    let asked = questions(&log);
    assert!(asked[..6].iter().all(|(_, outcome)| outcome.is_none()), "{asked:?}");
    let (past, outcome) = &asked[6];
    assert_eq!(*outcome, Some(QuestionOutcome::Cancelled));
    assert!(permissions(&log).iter().all(|(_, entry)| matches!(entry, Entry::Permission { outcome: None, .. })));
    assert_eq!(permissions(&log).len(), 10);
    assert!(blocked(&log));
    let notice = format!("more than 16 requests were waiting on a person, so question {past} was answered cancel");
    assert!(
        log.entries().any(|(_, entry)| matches!(entry, Entry::Notice { text, .. } if *text == notice)),
        "no notice {notice:?}"
    );
}

/// Task 3.2: a URL-mode request is refused `-32602` and shows nothing.
#[test]
fn a_url_mode_request_is_refused_invalid_params() {
    let (mut dir, mut client) = agent_core("agent-form-url", &[]);
    let (mut script, record) = started(&dir.path, "form-url");
    let url = json!({"sessionId": "s1", "mode": "url", "message": "Sign in", "url": "https://example.com/login",
                     "elicitationId": "e1"});
    script
        .step("expect session/prompt")
        .step(elicit("u1", url))
        .step(r#"expect-response "u1""#)
        .step(said("done"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "sign in").unwrap();

    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let answers = answered(&record, 1);
    assert_eq!(answers[0]["id"], json!("u1"));
    assert_eq!(
        answers[0]["error"],
        json!({"code": -32602, "message": "Brindle offers form elicitation only"})
    );
    assert!(questions(&log).is_empty());
    assert_eq!(says(&log), ["user: sign in", "agent: done"]);
}
