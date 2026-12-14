// OpenSpec change `agents-usage-ledger`, task 4.3: the usage ledger in a
// real core, asked with `USAGE`. Each test's core is started with its own
// `BRINDLE_SERVER_DIR`, so its ledger file is its own, in that directory.

use std::time::{SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::client::{UsageFigures, UsageLedger, UsageRow};

use super::usage_codex::{CODEX_SESSION, append_rollout, codex_files, with_codex_home};
use super::usage_copilot::{COPILOT_SESSION, append_to, copilot_log, usage_record, with_home};
use super::*;

/// Seconds since the epoch by the wall clock.
fn epoch() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Today's UTC day, as `USAGE.since` counts days.
fn today() -> u32 {
    u32::try_from(epoch() / 86_400).expect("a day that fits")
}

/// A `send` step of a `session/update` for ACP session `session`.
pub(super) fn update_in(session: &str, update: Value) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}});
    format!("send {message}")
}

/// A `usage_update` whose running cost is `amount` USD.
fn cost(amount: f64) -> Value {
    json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200_000, "cost": {"amount": amount, "currency": "USD"}})
}

/// A `respond` step ending the prompt's turn with ACP's `usage`, and
/// `meta` as the answer's `_meta` when given.
fn answered(usage: Value, meta: Option<Value>) -> String {
    let mut answer = json!({"stopReason": "end_turn", "usage": usage});
    if let Some(meta) = meta {
        answer["_meta"] = meta;
    }
    format!("respond {answer}")
}

/// A script whose agent answers `initialize` as `name` and takes ACP
/// session `session` with `session/new`; the test adds the turns.
fn named_new(dir: &TempDir, script: &str, name: &str, session: &str) -> AgentScript {
    let mut script = AgentScript::new(&dir.path, script);
    script
        .step("expect initialize")
        .step(format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"{name}","version":"1.0"}}}}"#))
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"{session}"}}"#));
    script
}

/// A script whose agent answers `initialize` as `name`, offering only
/// `session/resume`, and resumes the conversation it is asked to; the test
/// adds the turns.
fn named_resume(dir: &TempDir, script: &str, name: &str) -> AgentScript {
    let mut script = AgentScript::new(&dir.path, script);
    script
        .step("expect initialize")
        .step(format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"{name}","version":"1.0"}},"agentCapabilities":{RESUME_ONLY}}}"#
        ))
        .step("expect session/resume")
        .step("respond {}");
    script
}

/// A detached `SPAWN_AGENT` of `script` continuing conversation `id`,
/// which works in `cwd`.
fn continuing(spawn: client::SpawnAgent, id: &str, cwd: &str) -> client::SpawnAgent {
    client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: id.into(), cwd: cwd.into(), kept: Vec::new() }),
        ..spawn
    }
}

/// The conversation's working directory, once the log has one.
fn cwd_of(log: &Transcript) -> String {
    log.conversation().map(|conversation| conversation.cwd.clone()).expect("the conversation")
}

/// The ledger's answer for all time.
pub(super) fn ledger(client: &mut TestClient) -> UsageLedger {
    client.usage(None).expect("a ledger")
}

fn add(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
    }
}

/// The figures of every row of `ledger`, summed, each absent when no row
/// holds it.
pub(super) fn totals(ledger: &UsageLedger) -> UsageFigures {
    let mut sum = UsageFigures::default();
    for row in &ledger.rows {
        let figures = &row.figures;
        sum.input = add(sum.input, figures.input);
        sum.output = add(sum.output, figures.output);
        sum.cache_read = add(sum.cache_read, figures.cache_read);
        sum.cache_write = add(sum.cache_write, figures.cache_write);
        sum.thinking = add(sum.thinking, figures.thinking);
        sum.requests = add(sum.requests, figures.requests);
        sum.turns = add(sum.turns, figures.turns);
        sum.credits_nano = add(sum.credits_nano, figures.credits_nano);
        sum.premium_milli = add(sum.premium_milli, figures.premium_milli);
        for (currency, amount) in &figures.cost {
            *sum.cost.entry(currency.clone()).or_default() += amount;
        }
    }
    sum
}

/// The ledger's totals once `wanted` holds of them.
pub(super) fn totals_until(client: &mut TestClient, what: &str, wanted: impl Fn(&UsageFigures) -> bool) -> UsageFigures {
    until(what, TIMEOUT, || Some(totals(&ledger(client))).filter(|sum| wanted(sum)))
}

/// The ledger file a core of `dir` saved, decoded, when there is one.
fn saved(dir: &Path) -> Option<Value> {
    let name = std::fs::read_dir(dir).ok()?.filter_map(Result::ok).map(|entry| entry.file_name()).find(|name| {
        let name = name.to_string_lossy();
        name.starts_with("usage-ledger-") && name.ends_with(".json") && !name.contains(".unread-")
    })?;
    serde_json::from_slice(&std::fs::read(dir.join(name)).ok()?).ok()
}

/// Waits until the ledger file of `dir` holds `figure` summed over its
/// rows at `amount`: the core saved it.
pub(super) fn saved_until(dir: &Path, figure: &str, amount: u64) {
    until(&format!("the ledger is saved with {figure} at {amount}"), TIMEOUT, || {
        let ledger = saved(dir)?;
        let sum: u64 = ledger["rows"].as_array()?.iter().filter_map(|row| row["figures"][figure].as_u64()).sum();
        (sum == amount).then_some(())
    });
}

/// Spec "A turn is counted" and "Seven days": a prompt answer's usage, by
/// profile, agent and model, asked for the last seven UTC days, with the
/// limits the agent reported.
#[test]
fn usage_a_turn_is_counted_by_profile_agent_and_model_and_asked_for_seven_days() {
    let (mut dir, mut client) = agent_core("usage-turn", &[]);
    assert!(client.welcome.as_ref().unwrap().usage, "a core with a ledger offers it");
    let (since, asked_at) = (today() - 6, epoch());
    let window = json!({"status": "allowed", "rateLimitType": "five_hour", "utilization": 0.42, "resetsAt": 1_798_207_200});
    let (mut script, _) = started(&dir.path, "usage-turn");
    let tokens = json!({"inputTokens": 1200, "outputTokens": 80});
    script
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "usage_update", "used": 1280, "size": 200_000,
                            "_meta": {"_claude/rateLimit": window}})))
        .step(said("Hello!"))
        .step(answered(tokens.clone(), Some(json!({"quota": {"model_usage": [
            {"model": "claude-sonnet-5-5", "token_count": tokens}]}}))));
    let spawn = client::SpawnAgent { profile: Some("Claude".into()), ..client_agent(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));

    let week = until("the week holds the turn", TIMEOUT, || client.usage(Some(since)).ok().filter(|week| !week.rows.is_empty()));
    let row = UsageRow {
        profile: Some("Claude".into()),
        agent: "fake".into(),
        title: None,
        model: Some("claude-sonnet-5-5".into()),
        figures: UsageFigures { input: Some(1200), output: Some(80), turns: Some(1), ..UsageFigures::default() },
    };
    assert_eq!(week.rows, [row]);
    assert_eq!(week.conversations, 1);
    assert_eq!((week.kept_aside.as_deref(), week.unsaved.as_deref()), (None, None));
    // The limits as the agent sent them, with when.
    assert_eq!(week.limits.len(), 1);
    let limits = &week.limits[0];
    assert_eq!((limits.profile.as_deref(), limits.agent.as_str(), limits.source.as_str()), (Some("Claude"), "fake", "claude"));
    assert_eq!(limits.value, window);
    assert!(limits.reported_at >= asked_at, "reported at {}, asked at {asked_at}", limits.reported_at);

    // All time holds the same; tomorrow nothing.
    assert_eq!(ledger(&mut client).rows, week.rows);
    let tomorrow = client.usage(Some(today() + 1)).expect("a ledger");
    assert!(tomorrow.rows.is_empty(), "{tomorrow:?}");
    assert_eq!(tomorrow.conversations, 0);
}

/// Spec "A continued conversation", "A cost grows" and "A new agent
/// process": a continue in a new agent session adds its own turn, and its
/// process's cost starts again beside the first process's.
#[test]
fn usage_a_continue_adds_its_turn_and_a_new_processs_cost() {
    let (mut dir, mut client) = agent_core("usage-continue", &[]);
    let (mut first, _) = started(&dir.path, "usage-first");
    first
        .step("expect session/prompt")
        .step(update(cost(0.004)))
        .step(update(cost(0.009)))
        .step(answered(json!({"inputTokens": 100, "outputTokens": 10}), None));
    let (id, _) = spawned(&mut client, &mut dir, detached(&first.write()));
    let log = client.transcript_until(id, "is ready", ready);
    let cwd = cwd_of(&log);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", turn_is(end(StopReason::EndTurn)));
    let first_sum = totals_until(&mut client, "the ledger holds the first turn", |sum| sum.turns == Some(1));
    assert_eq!((first_sum.input, first_sum.output), (Some(100), Some(10)));
    assert_eq!(first_sum.cost.get("USD"), Some(&9_000_000), "the cost grew to 0.009, counted once");

    let mut again = named_resume(&dir, "usage-again", "fake");
    again
        .step("expect session/prompt")
        .step(update(cost(0.005)))
        .step(answered(json!({"inputTokens": 50, "outputTokens": 5}), None));
    let (next, _) = spawned(&mut client, &mut dir, continuing(detached(&again.write()), "s1", &cwd));
    client.transcript_until(next, "is ready", ready);
    client.prompt(next, "two").unwrap();
    client.transcript_until(next, "has the continued turn's end", turn_is(end(StopReason::EndTurn)));
    let sum = totals_until(&mut client, "the ledger holds both turns", |sum| sum.turns == Some(2) && sum.cost.get("USD") == Some(&14_000_000));
    assert_eq!((sum.input, sum.output), (Some(150), Some(15)), "the first turn's figures once");
    assert_eq!(ledger(&mut client).conversations, 1);
}

/// Spec "Copilot's credits": Copilot's prompt answers own its tokens, a
/// running total replaced at each answer, and its records fill the credits
/// and requests no answer reports.
#[test]
fn usage_copilots_answers_own_its_tokens_and_its_records_fill_the_credits() {
    let (mut dir, mut client) = agent_core("usage-copilot", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    append_to(&log_file, &(usage_record(500_000_000, 1.0) + &usage_record(750_000_000, 1.0)));
    let mut script = named_new(&dir, "usage-copilot", "Copilot", COPILOT_SESSION);
    for (input, output) in [(18_000, 4), (36_300, 9)] {
        script
            .step("expect session/prompt")
            .step(update_in(COPILOT_SESSION, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ok"}})))
            .step(answered(json!({"inputTokens": input, "outputTokens": output}), None));
    }
    let (id, _) = spawned(&mut client, &mut dir, with_home(&script.write(), &home));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn's end", ended(2));
    let sum = totals_until(&mut client, "the ledger holds both turns", |sum| sum.turns == Some(2));
    assert_eq!(sum.credits_nano, Some(1_250_000_000), "1.25 AI credits from the records");
    assert_eq!(sum.requests, Some(2), "the records' count");
    assert_eq!((sum.input, sum.output), (Some(36_300), Some(9)), "the answers' running total, not the records' tokens");
}

/// One `token_count` line of a Codex rollout whose running total is
/// `input` input tokens, `cached` of them read from the cache, and
/// `output` output tokens.
fn rollout_total(input: u64, cached: u64, output: u64) -> String {
    let line = json!({"timestamp": "2026-12-13T10:00:00.000Z", "type": "event_msg", "payload": {"type": "token_count",
        "info": {"total_token_usage": {"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output,
                                       "total_tokens": input + output}},
        "rate_limits": null}});
    format!("{line}\n")
}

/// Spec "Codex's rollout total": a turn's figures, counted at its end, give
/// way to the rollout's running total, its cached input kept apart.
#[test]
fn usage_codexs_turn_figures_give_way_to_its_rollouts_total() {
    let (mut dir, mut client) = agent_core("usage-codex", &[]);
    let home = dir.path.join("codex-home");
    let mut script = named_new(&dir, "usage-codex", "@agentclientprotocol/codex-acp", CODEX_SESSION);
    script
        .step("expect session/prompt")
        .step(answered(json!({"inputTokens": 3411, "outputTokens": 25}), None))
        .step("expect session/prompt")
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_codex_home(&script.write(), &home));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", turn_is(end(StopReason::EndTurn)));
    let turn = totals_until(&mut client, "the ledger holds the turn's figures", |sum| sum.turns == Some(1));
    assert_eq!((turn.input, turn.cache_read), (Some(3411), None));

    append_rollout(&home, CODEX_SESSION, &rollout_total(14_269, 11_008, 25));
    client.prompt(id, "two").unwrap();
    let sum = totals_until(&mut client, "the ledger holds the rollout's total", |sum| sum.turns == Some(2) && sum.cache_read.is_some());
    assert_eq!((sum.input, sum.cache_read, sum.output), (Some(3261), Some(11_008), Some(25)));
}

/// Spec "A conversation from before the ledger": a continue of a
/// conversation the ledger holds nothing of takes the rollout's first
/// total as already spent, and counts only what it gains.
#[test]
fn usage_a_continue_the_ledger_doesnt_know_counts_only_what_is_new() {
    let (mut dir, mut client) = agent_core("usage-before", &[]);
    let home = dir.path.join("codex-home");
    append_rollout(&home, CODEX_SESSION, &rollout_total(40_000, 0, 0));
    let mut script = named_resume(&dir, "usage-before", "@agentclientprotocol/codex-acp");
    script.step("expect session/prompt").step(stop("end_turn"));
    let cwd = dir.path.display().to_string();
    let spawn = continuing(with_codex_home(&script.write(), &home), CODEX_SESSION, &cwd);
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "has read the rollout's first total", |log| {
        ready(log) && codex_files(log).is_some_and(|codex| codex["total_token_usage"]["input_tokens"] == json!(40_000))
    });
    append_rollout(&home, CODEX_SESSION, &rollout_total(52_000, 0, 0));
    client.prompt(id, "one").unwrap();
    let sum = totals_until(&mut client, "the ledger holds the gain", |sum| sum.turns == Some(1) && sum.input.is_some_and(|input| input > 0));
    assert_eq!(sum.input, Some(12_000));
}

/// Spec "Core killed and adopted": a core killed after its save leaves the
/// ledger in its file; the new core adopts the session and counts nothing
/// twice.
#[test]
fn usage_a_core_killed_after_its_save_counts_nothing_twice() {
    let token = "token-usage-killed";
    let (mut dir, mut client) = agent_core("usage-killed", &[]);
    let (script, _) = agent_script(&dir, "usage-killed", &["one", "two", "three"]);
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn's end", ended(2));
    saved_until(&dir.path, "turns", 2);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(totals(&ledger(&mut client)).turns, Some(2));
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "has the third turn's end", ended(3));
    totals_until(&mut client, "the ledger holds the third turn", |sum| sum.turns == Some(3));
}

/// Spec "An unreadable ledger": kept under another name, never overwritten,
/// a new ledger started, and each reply names it.
#[test]
fn usage_an_unreadable_ledger_is_kept_aside_and_named_in_each_reply() {
    let token = "token-usage-unreadable";
    let (mut dir, mut client) = agent_core("usage-unreadable", &[]);
    let (script, _) = agent_script(&dir, "usage-unreadable", &["one"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));
    saved_until(&dir.path, "turns", 1);

    let server_dir = dir.path.clone();
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        let name = std::fs::read_dir(&server_dir)
            .expect("listed")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("usage-ledger-")))
            .expect("the saved ledger");
        std::fs::write(name, b"not a ledger").expect("spoiled");
    });
    let answer = ledger(&mut client);
    let aside = answer.kept_aside.clone().expect("the reply names the file kept aside");
    assert!(aside.starts_with("usage-ledger-") && aside.contains(".unread-"), "{aside}");
    assert_eq!(std::fs::read(dir.path.join(&aside)).expect("kept"), b"not a ledger");
    assert!(answer.rows.is_empty(), "a new ledger: {answer:?}");
    assert_eq!(ledger(&mut client).kept_aside.as_deref(), Some(aside.as_str()), "said in each reply");
}
