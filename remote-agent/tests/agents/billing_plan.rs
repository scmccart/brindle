// OpenSpec change `agents-billing-plan`, task 3.1: how an agent is paid
// for, through a real core and holder, with the fake ACP agent scripted to
// send the auth statuses of the fixtures and costs. What the fixtures put in
// place of the account's email, organization and name must reach nothing a
// client is sent, the logs or the ledger's file.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::client::{BillingSetting, UsageBilling, UsageLedger};
use brindle_transcript::{AccountKind, Billing, Login, SessionDetails};

use super::usage_ledger::{ledger, saved_until, update_in};
use super::*;

const CLAUDE_MAX: &str = include_str!("../fixtures/acp/claude-agent-acp-0.118.1-auth-status-old.json");
const RECONSTRUCTED: &str = include_str!("../fixtures/acp/auth-status-reconstructed.json");

/// What the fixtures name an account with.
const ACCOUNT: [&str; 3] = ["user@example.invalid", "Example Org", "Example User"];

/// Claude Max's auth status, as captured.
fn subscription() -> Value {
    serde_json::from_str(CLAUDE_MAX).expect("the fixture")
}

/// An auth status whose active account is an API key, naming its account.
fn api_key() -> Value {
    let all: Value = serde_json::from_str(RECONSTRUCTED).expect("the fixture");
    all["several"].clone()
}

fn send(message: &Value) -> String {
    format!("send {message}")
}

/// A `usage_update` of ACP session `session` whose running cost is `amount`
/// USD.
fn cost(session: &str, amount: f64) -> String {
    let cost = json!({"amount": amount, "currency": "USD"});
    update_in(session, json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200_000, "cost": cost}))
}

/// A script that takes ACP session `session`, sending `status` right behind
/// the greeting's answer, as claude-agent-acp does. The ledger tells
/// conversations apart by the agent's name and this id, and every fake
/// agent has one name.
fn logged_in(dir: &TempDir, name: &str, session: &str, status: &Value) -> AgentScript {
    let (mut script, _) = initialized(&dir.path, name, NEITHER);
    script.step(send(status)).step("expect session/new").step(format!(r#"respond {{"sessionId":"{session}"}}"#));
    script
}

/// One turn of ACP session `session` whose running cost comes to `amount`.
fn turn_costing(script: &mut AgentScript, session: &str, amount: f64) {
    let said = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ok"}});
    script
        .step("expect session/prompt")
        .step(cost(session, amount))
        .step(update_in(session, said))
        .step(stop("end_turn"));
}

fn profiled(script: &Path, profile: &str) -> client::SpawnAgent {
    client::SpawnAgent { profile: Some(profile.into()), ..detached(script) }
}

fn details(log: &Transcript) -> SessionDetails {
    log.conversation().map(|conversation| (*conversation.details).clone()).unwrap_or_default()
}

/// The conversation's total, as nanos in USD each way it was paid for.
fn spent(log: &Transcript) -> Vec<(Billing, u64)> {
    details(log).spent.iter().filter(|cost| cost.currency == "USD").map(|cost| (cost.billing, cost.nano.get())).collect()
}

/// `profile`'s costs in USD: billed, a subscription's, not known.
fn costs_of(ledger: &UsageLedger, profile: &str) -> [u64; 3] {
    let rows = ledger.rows.iter().filter(|row| row.profile.as_deref() == Some(profile));
    rows.fold([0; 3], |[billed, subscription, unknown], row| {
        let usd = |costs: &BTreeMap<String, u64>| costs.get("USD").copied().unwrap_or(0);
        [billed + usd(&row.figures.billed), subscription + usd(&row.figures.subscription), unknown + usd(&row.figures.cost)]
    })
}

/// Nothing of the account is in what `client` was sent for `sessions`, what
/// it is answered, the server's logs, or the ledger's file.
fn assert_names_no_one(dir: &TempDir, client: &mut TestClient, sessions: &[SessionId]) {
    let asked = client::Usage { conversations: true, ..client::Usage::default() };
    let mut seen = vec![("the logs", dir.logs()), ("the ledger's answer", format!("{:?}", client.usage_of(asked).expect("a ledger")))];
    for &session in sessions {
        seen.push(("the events", format!("{:?}", client.events(session))));
    }
    let files = std::fs::read_dir(&dir.path).expect("listed").filter_map(Result::ok).map(|entry| entry.path());
    let ledgers: Vec<PathBuf> =
        files.filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("usage-ledger-"))).collect();
    assert!(!ledgers.is_empty(), "a saved ledger to look in");
    for path in ledgers {
        seen.push(("the ledger's file", String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned()));
    }
    for (what, text) in seen {
        for named in ACCOUNT {
            assert!(!text.contains(named), "{what} holds {named}");
        }
    }
}

/// Specs "A subscription", "An API key" and "An account with an email": the
/// login each agent reports is its conversation's, its cost goes where that
/// says, and the ledger's answer keeps the two apart and names each
/// profile's plan.
#[test]
fn billing_an_api_keys_cost_is_billed_and_a_subscriptions_is_kept_apart() {
    let (mut dir, mut client) = agent_core("billing-apart", &[]);
    let mut sessions = Vec::new();
    for (name, profile, status, amount) in
        [("billing-max", "Claude", subscription(), 1.10), ("billing-key", "Claude API", api_key(), 0.42)]
    {
        let mut script = logged_in(&dir, name, name, &status);
        turn_costing(&mut script, name, amount);
        let (id, _) = spawned(&mut client, &mut dir, profiled(&script.write(), profile));
        client.transcript_until(id, "is ready with its login", |log| ready(log) && details(log).login.is_some());
        client.prompt(id, "hi").unwrap();
        client.transcript_until(id, "has its turn and its total", |log| ended(1)(log) && !spent(log).is_empty());
        sessions.push(id);
    }
    let [max, key] = [sessions[0], sessions[1]].map(|id| client.transcript(id));
    let subscribed = Login { kind: AccountKind::Subscription, plan: Some("max".into()), label: Some("Claude Max".into()) };
    assert_eq!(details(&max).login, Some(subscribed));
    assert_eq!(details(&key).login, Some(Login { kind: AccountKind::ApiKey, plan: None, label: Some("Anthropic API key".into()) }));
    assert_eq!(spent(&max), [(Billing::Subscription, 1_100_000_000)]);
    assert_eq!(spent(&key), [(Billing::Billed, 420_000_000)]);

    let answer = ledger(&mut client);
    assert_eq!(costs_of(&answer, "Claude"), [0, 1_100_000_000, 0]);
    assert_eq!(costs_of(&answer, "Claude API"), [420_000_000, 0, 0]);
    let plans: Vec<_> = answer.plans.iter().map(|plan| (plan.profile.as_deref(), plan.billing, plan.label.as_deref())).collect();
    assert_eq!(
        plans,
        [
            (Some("Claude"), UsageBilling::Subscription, Some("Claude Max")),
            (Some("Claude API"), UsageBilling::Billed, Some("Anthropic API key")),
        ]
    );
    saved_until(&dir.path, "turns", 2);
    assert_names_no_one(&dir, &mut client, &sessions);
}

/// Specs "One model" and "A helper model": a cost and the tokens of the
/// model it names are on one row, and the helper's tokens on its own.
#[test]
fn billing_a_cost_is_on_the_row_of_the_model_it_names() {
    let (mut dir, mut client) = agent_core("billing-model", &[]);
    let mut script = logged_in(&dir, "billing-model", "s1", &api_key());
    let spent_on = json!({"sessionUpdate": "usage_update", "used": 48554, "size": 1_000_000,
        "cost": {"amount": 0.23, "currency": "USD"}, "_meta": {"_claude/model": "claude-opus-5-5"}});
    let models = json!([{"model": "claude-haiku-5-5", "token_count": {"outputTokens": 10}},
        {"model": "claude-opus-5-5", "token_count": {"outputTokens": 900}}]);
    let answer = json!({"stopReason": "end_turn", "_meta": {"quota": {"model_usage": models}}});
    script.step("expect session/prompt").step(update_in("s1", spent_on)).step(said("ok")).step(format!("respond {answer}"));
    let (id, _) = spawned(&mut client, &mut dir, profiled(&script.write(), "Claude"));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has its turn and its total", |log| ended(1)(log) && !spent(log).is_empty());
    let rows: Vec<_> = ledger(&mut client)
        .rows
        .iter()
        .map(|row| (row.model.clone().unwrap_or_default(), row.figures.output, row.figures.turns, row.figures.billed.get("USD").copied()))
        .collect();
    assert_eq!(
        rows,
        [
            ("claude-haiku-5-5".to_owned(), Some(10), None, None),
            ("claude-opus-5-5".to_owned(), Some(900), Some(1), Some(230_000_000)),
        ]
    );
}

/// Specs "The profile decides" and "Set by the profile": `billing` counts
/// over what the agent reports, and where it reports nothing.
#[test]
fn billing_the_profile_decides_over_what_the_agent_reports() {
    let (mut dir, mut client) = agent_core("billing-profile", &[]);
    let mut script = logged_in(&dir, "billing-over", "over", &subscription());
    turn_costing(&mut script, "over", 0.05);
    let spawn = client::SpawnAgent { billing: BillingSetting::Api, ..profiled(&script.write(), "Over") };
    let (over, _) = spawned(&mut client, &mut dir, spawn);
    let (mut quiet, _) = started(&dir.path, "billing-quiet");
    turn_costing(&mut quiet, "s1", 0.07);
    let spawn = client::SpawnAgent { billing: BillingSetting::Subscription, ..profiled(&quiet.write(), "Quiet") };
    let (quiet, _) = spawned(&mut client, &mut dir, spawn);
    for id in [over, quiet] {
        client.transcript_until(id, "is ready", ready);
        client.prompt(id, "hi").unwrap();
        client.transcript_until(id, "has its turn and its total", |log| ended(1)(log) && !spent(log).is_empty());
    }
    assert_eq!(spent(&client.transcript(over)), [(Billing::Billed, 50_000_000)]);
    assert_eq!(details(&client.transcript(over)).login.map(|login| login.kind), Some(AccountKind::Subscription), "as reported");
    assert_eq!(spent(&client.transcript(quiet)), [(Billing::Subscription, 70_000_000)]);
    let answer = ledger(&mut client);
    assert_eq!((costs_of(&answer, "Over"), costs_of(&answer, "Quiet")), ([50_000_000, 0, 0], [0, 70_000_000, 0]));
}

/// Spec "A login changed mid-conversation": 0.10 under a subscription, then
/// 0.25 in all once an API key pays.
#[test]
fn billing_a_login_changed_mid_conversation_splits_its_cost() {
    let (mut dir, mut client) = agent_core("billing-changed", &[]);
    let mut script = logged_in(&dir, "billing-changed", "s1", &subscription());
    script
        .step("expect session/prompt")
        .step(cost("s1", 0.10))
        .step(send(&api_key()))
        .step(cost("s1", 0.25))
        .step(said("ok"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, profiled(&script.write(), "Claude"));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let both = [(Billing::Billed, 150_000_000), (Billing::Subscription, 100_000_000)];
    client.transcript_until(id, "has both parts of its total", |log| ended(1)(log) && spent(log) == both);
    assert_eq!(costs_of(&ledger(&mut client), "Claude"), [150_000_000, 100_000_000, 0]);
}

/// Specs "A continued conversation" (`agent-sessions`) and "Two
/// conversations": 0.30 in the first agent process and 0.12 in the next are
/// 0.42 on the conversation, there as soon as it opens again, beside the
/// process's own 0.12; and a `USAGE` asking for conversations lists it once.
#[test]
fn billing_a_continued_conversation_is_sent_its_total_and_listed() {
    let (mut dir, mut client) = agent_core("billing-continued", &[]);
    let mut first = logged_in(&dir, "billing-first", "s1", &api_key());
    first
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "session_info_update", "title": "Fix the parser"})))
        .step(cost("s1", 0.30))
        .step(said("ok"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, profiled(&first.write(), "Claude API"));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "has its total", |log| ended(1)(log) && spent(log) == [(Billing::Billed, 300_000_000)]);
    let cwd = log.conversation().map(|conversation| conversation.cwd.clone()).expect("the conversation");

    let (mut again, _) = initialized(&dir.path, "billing-again", RESUME_ONLY);
    again.step(send(&api_key())).step("expect session/resume").step("respond {}");
    turn_costing(&mut again, "s1", 0.12);
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd, kept: Vec::new() }),
        ..profiled(&again.write(), "Claude API")
    };
    let (next, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(next, "opens with the total so far", |log| ready(log) && spent(log) == [(Billing::Billed, 300_000_000)]);
    client.prompt(next, "two").unwrap();
    let log = client.transcript_until(next, "has the whole total", |log| {
        turn_is(end(StopReason::EndTurn))(log) && spent(log) == [(Billing::Billed, 420_000_000)]
    });
    assert_eq!(details(&log).cost.map(|cost| cost.amount.to_string()), Some("0.12".into()), "the process's own");
    // The first session still runs the same conversation: its total is the
    // same one.
    let log = client.transcript_until(id, "has the whole total too", |log| spent(log) == [(Billing::Billed, 420_000_000)]);
    assert_eq!(details(&log).cost.map(|cost| cost.amount.to_string()), Some("0.3".into()), "its process's own");

    let day = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() / 86_400);
    let day = u32::try_from(day).expect("a day that fits");
    let ask = |since, until| client::Usage { since, until, conversations: true, ..client::Usage::default() };
    // From yesterday, as the turns may have been on the other side of
    // midnight.
    let answer = client.usage_of(ask(Some(day - 1), None)).expect("a ledger");
    let listed = answer.listed.expect("asked for");
    assert_eq!((listed.len(), answer.more_conversations), (1, 0));
    assert_eq!((listed[0].session.as_str(), listed[0].title.as_deref()), ("s1", Some("Fix the parser")));
    assert_eq!((listed[0].profile.as_deref(), listed[0].figures.billed.get("USD")), (Some("Claude API"), Some(&420_000_000)));
    // Before it: asked for, and none.
    let before = client.usage_of(ask(Some(day - 40), Some(day - 10))).expect("a ledger");
    assert_eq!((before.listed, before.rows.len()), (Some(Vec::new()), 0));
    assert_eq!(ledger(&mut client).listed, None, "not asked for");
    assert_names_no_one(&dir, &mut client, &[id, next]);
}

/// Two sessions run one conversation, and the older one is retitled last:
/// a cost it reports after its turn ended steps the other session with the
/// new total, and that step puts no older title into the ledger, which keeps
/// the newest.
#[test]
fn billing_a_session_stepped_with_a_total_never_puts_its_older_title_in_the_ledger() {
    let (mut dir, mut client) = agent_core("billing-title", &[]);
    let mut first = logged_in(&dir, "billing-title-first", "s1", &api_key());
    first
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "session_info_update", "title": "First"})))
        .step(cost("s1", 0.30))
        .step(said("ok"))
        .step(stop("end_turn"));
    let gate = first.gate();
    first.step(update(json!({"sessionUpdate": "session_info_update", "title": "Newest"}))).step(cost("s1", 0.35));
    let (id, _) = spawned(&mut client, &mut dir, profiled(&first.write(), "Claude API"));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "has its total", |log| ended(1)(log) && spent(log) == [(Billing::Billed, 300_000_000)]);
    let cwd = log.conversation().map(|conversation| conversation.cwd.clone()).expect("the conversation");

    let (mut again, _) = initialized(&dir.path, "billing-title-again", RESUME_ONLY);
    again.step(send(&api_key())).step("expect session/resume").step("respond {}");
    again
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "session_info_update", "title": "Second"})))
        .step(cost("s1", 0.12))
        .step(said("ok"))
        .step(stop("end_turn"));
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd, kept: Vec::new() }),
        ..profiled(&again.write(), "Claude API")
    };
    let (next, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(next, "is ready", ready);
    client.prompt(next, "two").unwrap();
    client.transcript_until(next, "has its turn", |log| ended(1)(log) && spent(log) == [(Billing::Billed, 420_000_000)]);
    gate.open();
    // Its total is the last thing the core does for the cost, the stepping
    // of the other session included.
    client.transcript_until(next, "has the total after the cost", |log| spent(log) == [(Billing::Billed, 470_000_000)]);
    let day = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() / 86_400);
    let day = u32::try_from(day).expect("a day that fits");
    let answer = client.usage_of(client::Usage { since: Some(day - 1), conversations: true, ..client::Usage::default() }).expect("a ledger");
    let listed = answer.listed.expect("asked for");
    assert_eq!((listed.len(), listed[0].title.as_deref()), (1, Some("Newest")));
}

/// Spec "Continued by a process that reports none", and `AGENT_RESTART`'s
/// `billing`: the conversation goes on in a new process with no login known,
/// and what it costs from then on is paid for as its profile now says.
#[test]
fn billing_a_restart_forgets_the_login_and_pays_as_its_profile_now_says() {
    let (mut dir, mut client) = agent_core("billing-restart", &[]);
    let (mut first, _) = initialized(&dir.path, "billing-before", RESUME_ONLY);
    first.step(send(&subscription())).step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    turn_costing(&mut first, "s1", 0.30);
    let gate = first.gate();
    first.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, profiled(&first.write(), "Claude"));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has its first total", |log| ended(1)(log) && spent(log) == [(Billing::Subscription, 300_000_000)]);
    gate.open();
    let log = client.transcript_until(id, "has the agent's exit", agent_exited);
    assert!(details(&log).login.is_some(), "the ended agent's");

    let (mut again, _) = initialized(&dir.path, "billing-after", RESUME_ONLY);
    again.step("expect session/resume").step("respond {}");
    turn_costing(&mut again, "s1", 0.12);
    let agent = client_agent(&again.write());
    let answer = client.request(|req| {
        client::ToCore::AgentRestart(client::AgentRestart {
            req,
            session: id,
            command: agent.command,
            args: agent.args,
            env: agent.env,
            billing: BillingSetting::Api,
            ..client::AgentRestart::default()
        })
    });
    assert!(matches!(answer, ToClient::Ok(_)), "{answer:?}");
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(details(&log).login, None);
    client.prompt(id, "two").unwrap();
    let both = [(Billing::Billed, 120_000_000), (Billing::Subscription, 300_000_000)];
    client.transcript_until(id, "has both parts of its total", |log| ended(2)(log) && spent(log) == both);
}

/// Decision 1: a session that joins a process already logged in holds its
/// login from its start, and both take the next.
#[test]
fn billing_every_session_of_a_shared_process_holds_its_login() {
    let (mut dir, mut client) = agent_core("billing-shared", &[]);
    let mut script = logged_in(&dir, "billing-shared", "s1", &subscription());
    script.step("expect session/new").step(r#"respond {"sessionId":"s2"}"#);
    let gate = script.gate();
    script.step(send(&api_key()));
    let script = script.write();
    let holds = |kind: AccountKind| move |log: &Transcript| ready(log) && details(log).login.is_some_and(|login| login.kind == kind);
    let (a, a_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(a, "holds the login", holds(AccountKind::Subscription));
    let (b, b_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    assert_eq!(a_pid, b_pid, "one agent process");
    client.transcript_until(b, "holds the login too", holds(AccountKind::Subscription));
    gate.open();
    client.transcript_until(a, "holds the next login", holds(AccountKind::ApiKey));
    client.transcript_until(b, "holds the next login", holds(AccountKind::ApiKey));
}

/// Decision 9: a core killed and its next adopting the agent: the login,
/// the total and the profile's `billing` are kept, so a cost before the
/// agent says its login again is still counted as paid for.
#[test]
fn billing_a_killed_core_keeps_the_login_the_total_and_the_setting() {
    let token = "token-billing-killed";
    let (mut dir, mut client) = agent_core("billing-killed", &[]);
    let mut sessions = Vec::new();
    for (name, setting) in [("billing-auto", BillingSetting::Auto), ("billing-set", BillingSetting::Subscription)] {
        let mut script = logged_in(&dir, name, name, &api_key());
        turn_costing(&mut script, name, 0.30);
        turn_costing(&mut script, name, 0.42);
        let spawn = client::SpawnAgent { billing: setting, ..profiled(&script.write(), name) };
        let (id, _) = spawned(&mut client, &mut dir, spawn);
        client.transcript_until(id, "is ready", ready);
        client.prompt(id, "one").unwrap();
        client.transcript_until(id, "has its first total", |log| ended(1)(log) && !spent(log).is_empty());
        sessions.push(id);
    }
    saved_until(&dir.path, "turns", 2);
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    for _ in &sessions {
        client.reconnect_replay();
    }
    let ways = [Billing::Billed, Billing::Subscription];
    for (&id, way) in sessions.iter().zip(ways) {
        let log = client.transcript(id);
        assert_eq!(details(&log).login.map(|login| login.kind), Some(AccountKind::ApiKey));
        assert_eq!(spent(&log), [(way, 300_000_000)]);
        client.prompt(id, "two").unwrap();
        client.transcript_until(id, "has its whole total", |log| ended(2)(log) && spent(log) == [(way, 420_000_000)]);
    }
    assert_names_no_one(&dir, &mut client, &sessions);
}
