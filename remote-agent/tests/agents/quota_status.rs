// OpenSpec change `agents-quota-status`, task group 3: the agent's quota
// (ACP's `quota/status` and `quota/status_update`) through a real core and
// holder, with the fake ACP agent scripted to offer it.

use std::time::Instant;

use brindle_transcript::{QuotaSnapshot, Share};

use super::*;

/// What a fake agent offering its quota answers `initialize` with.
const QUOTA: &str = r#"{"quota":{}}"#;

/// A snapshot's params or result: pool `plan` with its five-hour meter at
/// `used` percent.
fn pools(used: f64) -> Value {
    json!({"pools": [{"poolId": "plan", "label": "Plan", "state": "available", "meters": [
        {"meterId": "five_hour", "label": "5h", "usedPercent": used, "window": "PT5H", "status": "ok"}
    ]}]})
}

/// A `send` step of a `quota/status_update` push at `used` percent.
fn push(used: f64) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "quota/status_update", "params": pools(used)});
    format!("send {message}")
}

/// A `respond` step answering `quota/status` at `used` percent.
fn answer(used: f64) -> String {
    format!("respond {}", pools(used))
}

/// A script greeted offering quota that takes `s1`, every message it is
/// sent recorded to the second path given (`record-all`), so a test counts
/// the `quota/status` requests however the steps matched.
fn offering(dir: &TempDir, name: &str, capabilities: &str) -> (AgentScript, PathBuf) {
    let all = dir.path.join(format!("{name}.all.jsonl"));
    let (mut script, _) = initialized(&dir.path, name, capabilities);
    script
        .step(format!("record-all {}", all.display()))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    (script, all)
}

/// How many `quota/status` requests the agent was sent so far.
fn asked(all: &Path) -> usize {
    recorded(all).iter().filter(|value| value["method"] == "quota/status").count()
}

/// The conversation's snapshot, when it has one.
fn quota_of(log: &Transcript) -> Option<QuotaSnapshot> {
    log.conversation().and_then(|conversation| conversation.details.quota.clone())
}

/// The share of the snapshot's first meter, in tenths of a percent.
fn first_share(snapshot: &QuotaSnapshot) -> Option<Share> {
    snapshot.pools.first().and_then(|pool| pool.meters.first()).and_then(|meter| meter.share)
}

/// Whether the conversation's snapshot shows `used` percent.
fn shows(used: u32) -> impl FnMut(&Transcript) -> bool {
    move |log| quota_of(log).as_ref().and_then(first_share) == Some(Share::from_tenths(used * 10))
}

/// The share a `QUOTA` answer's quota entry shows, in whole percent.
fn answered_share(answer: &client::Quota) -> Option<u64> {
    let entry = answer.limits.iter().find(|limits| limits.source == "quota")?;
    entry.value["pools"][0]["meters"][0]["share"].as_u64().map(|tenths| tenths / 10)
}

/// Spec "A push reaches the conversation" and "A turn without a push asks":
/// the greeting's ask is answered; a push during a turn is kept and its
/// turn's end asks nothing; a turn with no push asks, and the answer is the
/// conversation's.
#[test]
fn quota_a_push_and_an_asked_answer_reach_the_conversation() {
    let (mut dir, mut client) = agent_core("quota-push", &[]);
    assert!(client.welcome().quota, "a core that takes QUOTA_READ says so");
    let (mut script, all) = offering(&dir, "quota-push", QUOTA);
    script
        .step("expect quota/status")
        .step(answer(10.0))
        .step("expect session/prompt")
        .step(push(20.0))
        .step(said("one"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("two"))
        .step(stop("end_turn"))
        .step("expect quota/status")
        .step(answer(30.0));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "shows the greeting's answer", |log| ready(log) && shows(10)(log));
    client.prompt(id, "first").unwrap();
    client.transcript_until(id, "shows the push", |log| ended(1)(log) && shows(20)(log));
    assert_eq!(asked(&all), 1, "a turn with a push asks nothing");
    client.prompt(id, "second").unwrap();
    let log = client.transcript_until(id, "shows the turn's answer", |log| ended(2)(log) && shows(30)(log));
    let snapshot = quota_of(&log).expect("the snapshot");
    assert_eq!(snapshot.pools[0].id, "plan");
    assert_eq!(asked(&all), 2);
}

/// Spec "An agent without quota": never asked, and its own limits still
/// go to the ledger.
#[test]
fn quota_an_agent_that_doesnt_offer_it_is_never_asked() {
    let (mut dir, mut client) = agent_core("quota-none", &[]);
    let (mut script, all) = offering(&dir, "quota-none", NEITHER);
    script
        .step("expect session/prompt")
        .step(said("one"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("two"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "first").unwrap();
    client.transcript_until(id, "has its first turn", ended(1));
    assert!(client.quota_read().limits.is_empty(), "answered at once, with nothing to show");
    client.prompt(id, "second").unwrap();
    let log = client.transcript_until(id, "has its second turn", ended(2));
    assert_eq!(asked(&all), 0);
    assert_eq!(quota_of(&log), None);
}

/// Spec "Sessions of one process": a push on a process serving two
/// sessions reaches both conversations.
#[test]
fn quota_a_push_reaches_both_sessions_of_a_shared_process() {
    let (mut dir, mut client) = agent_core("quota-shared", &[]);
    let (mut script, _) = initialized(&dir.path, "quota-shared", QUOTA);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#);
    let gate = script.gate();
    script.step(push(40.0));
    let script = script.write();
    let (a, a_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(a, "is ready", ready);
    let (b, b_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(b, "is ready", ready);
    assert_eq!(a_pid, b_pid, "one agent process");
    gate.open();
    client.transcript_until(a, "shows the push", shows(40));
    client.transcript_until(b, "shows the push", shows(40));
}

/// Spec "A second session joins": a session that joins a process already
/// holding a snapshot holds it from its start, with no push after it.
#[test]
fn quota_a_session_joining_a_process_with_a_snapshot_holds_it() {
    let (mut dir, mut client) = agent_core("quota-joined", &[]);
    let (mut script, all) = offering(&dir, "quota-joined", QUOTA);
    script
        .step("expect quota/status")
        .step(r#"respond {"pools": []}"#)
        .step(push(40.0))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#);
    let script = script.write();
    let (a, a_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(a, "shows the push", |log| ready(log) && shows(40)(log));
    let (b, b_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    assert_eq!(a_pid, b_pid, "one agent process");
    client.transcript_until(b, "holds the process's snapshot", |log| ready(log) && shows(40)(log));
    assert_eq!(asked(&all), 1, "asked only at the greeting");
}

/// Codex answers the greeting's `quota/status` before `session/new`
/// (review M2): the conversation opens holding the snapshot, and the
/// ledger keeps it, so a read within the minute answers with it.
#[test]
fn quota_an_answer_before_the_conversation_opens_reaches_the_ledger() {
    let (mut dir, mut client) = agent_core("quota-early", &[]);
    let (mut script, _) = initialized(&dir.path, "quota-early", QUOTA);
    // The core writes `session/new` (the member's first id), then the
    // greeting's `quota/status`: the agent answers the second first.
    script
        .step("expect session/new")
        .step("expect quota/status")
        .step(answer(17.0))
        .step(format!(r#"respond-to {} {{"sessionId":"s1"}}"#, member_id(1)));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "opens holding the answer", |log| ready(log) && shows(17)(log));
    let answer = client.quota_read();
    assert_eq!(answered_share(&answer), Some(17), "the ledger keeps it: {answer:?}");
}

/// Spec "Fresh limits on request": a read joins the request out to the
/// agent and is answered with its snapshot; a second read within the
/// minute is answered at once, the agent not asked again.
#[test]
fn quota_a_read_is_answered_with_the_agents_new_snapshot_and_a_second_at_once() {
    let (mut dir, mut client) = agent_core("quota-read", &[]);
    let (mut script, all) = offering(&dir, "quota-read", QUOTA);
    script.step("expect quota/status");
    let at_ask = script.reached();
    let gate = script.gate();
    script.step(answer(55.0));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    until("the agent is asked at its greeting", TIMEOUT, || at_ask.exists().then_some(()));
    let req = client.send_quota_read();
    gate.open();
    let answer = client.quota_answer(req);
    assert_eq!(answered_share(&answer), Some(55), "{answer:?}");
    let entry = &answer.limits[0];
    assert_eq!((entry.agent.as_str(), entry.profile.as_deref()), ("fake", None));
    // Within the minute: at once, from the ledger.
    let again = client.quota_read();
    assert_eq!(answered_share(&again), Some(55));
    assert_eq!(asked(&all), 1, "the agent was asked once");
    client.transcript_until(id, "shows the snapshot", shows(55));
}

/// Spec "An agent that never answers": the read is answered after its
/// wait with what the ledger holds; the agent's late answer still lands
/// there.
#[test]
fn quota_a_read_of_an_agent_that_doesnt_answer_is_answered_after_its_wait() {
    let (mut dir, mut client) = agent_core("quota-slow", &[]);
    let (mut script, all) = offering(&dir, "quota-slow", QUOTA);
    script.step("expect quota/status");
    let at_ask = script.reached();
    let gate = script.gate();
    script.step(answer(70.0));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    until("the agent is asked at its greeting", TIMEOUT, || at_ask.exists().then_some(()));
    let began = Instant::now();
    let answer = client.quota_read();
    let waited = began.elapsed();
    assert!(waited >= Duration::from_secs(3), "answered after the wait, not at once: {waited:?}");
    assert_eq!(answered_share(&answer), None, "nothing in the ledger yet: {answer:?}");
    gate.open();
    client.transcript_until(id, "shows the late answer", shows(70));
    let later = client.quota_read();
    assert_eq!(answered_share(&later), Some(70), "the late answer is in the ledger");
    assert_eq!(asked(&all), 1);
}

/// Spec "A read starts nothing": a core with no agent process answers a
/// read at once, and starts none.
#[test]
fn quota_a_read_starts_no_agent_process() {
    let (_dir, mut client) = agent_core("quota-idle", &[]);
    assert!(client.quota_read().limits.is_empty());
    assert!(client.list().is_empty(), "no session started");
    assert!(client.status().holders.iter().all(|holder| holder.sessions == 0), "no holder runs a session");
}

/// Spec "Core killed and adopted": the conversation keeps its snapshot
/// through a SIGKILL of the core, and the adopted process is asked again at
/// the next turn's end.
#[test]
fn quota_a_killed_core_keeps_the_snapshot_and_asks_again_at_the_next_turns_end() {
    let token = "token-quota-restart";
    let (mut dir, mut client) = agent_core("quota-restart", &[]);
    let (mut script, all) = offering(&dir, "quota-restart", QUOTA);
    script
        .step("expect quota/status")
        .step(answer(15.0))
        .step("expect session/prompt")
        .step(said("one"))
        .step(stop("end_turn"))
        .step("expect quota/status")
        .step(answer(25.0));
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "shows the greeting's answer", |log| ready(log) && shows(15)(log));
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert!(shows(15)(&client.transcript(id)), "the snapshot is kept");
    client.prompt(id, "first").unwrap();
    client.transcript_until(id, "shows the turn's answer", |log| ended(1)(log) && shows(25)(log));
    assert_eq!(asked(&all), 2, "asked at the greeting and after the adopted turn");
}
