// OpenSpec change `agents-usage-copilot`, task 3.4: Copilot's credits
// summed from its event log beside the agent.

use super::*;

/// A UUIDv4 ACP session id, as Copilot gives.
pub(super) const COPILOT_SESSION: &str = "00000000-0000-4000-8000-000000000001";

/// A detached `SPAWN_AGENT` of `script` whose home (`HOME`, and
/// `USERPROFILE` on Windows) is `home`, so Copilot's is `home/.copilot`.
pub(super) fn with_home(script: &Path, home: &Path) -> client::SpawnAgent {
    let mut spawn = detached(script);
    spawn.env.insert("HOME".into(), home.display().to_string());
    spawn.env.insert("USERPROFILE".into(), home.display().to_string());
    spawn
}

/// A `session.usage_record` line as capture P1's, with `nano` AI credits
/// (`totalNanoAiu`) and `cost`.
pub(super) fn usage_record(nano: u64, cost: f64) -> String {
    format!(
        r#"{{"type":"session.usage_record","data":{{"apiCallIdFromUsageId":true,"usage":{{"model":"mai-code-2-flash","aiCreditsStatus":"complete","copilotUsage":{{"tokenDetails":[],"totalNanoAiu":{nano}}},"cost":{cost},"inputTokens":17960,"outputTokens":5}}}},"id":"<redacted>","timestamp":"2026-12-11T14:40:04.786Z","parentId":"<redacted>"}}"#
    ) + "\n"
}

/// Session `session`'s `events.jsonl` in Copilot's home under `home`.
pub(super) fn copilot_log(home: &Path, session: &str) -> PathBuf {
    let dir = home.join(".copilot").join("session-state").join(session);
    std::fs::create_dir_all(&dir).expect("the session's folder");
    dir.join("events.jsonl")
}

pub(super) fn append_to(path: &Path, text: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("the log");
    file.write_all(text.as_bytes()).expect("the log's lines");
}

/// What the conversation holds under `files.copilot`, when anything.
fn copilot_files(log: &Transcript) -> Option<Value> {
    log.conversation().and_then(|conversation| conversation.details.files.get("copilot").cloned())
}

/// The credits and records the conversation holds from Copilot's log.
fn copilot_sums(log: &Transcript) -> Option<(u64, u64)> {
    copilot_files(log).and_then(|copilot| Some((copilot["credits_nano"].as_u64()?, copilot["records"].as_u64()?)))
}

/// Every `copilot` entry the session's conversation events held, in order.
fn copilot_entries(client: &TestClient, id: SessionId) -> Vec<Value> {
    client
        .events(id)
        .iter()
        .filter_map(|event| {
            let Event::Conversation { conversation } = event else {
                return None;
            };
            conversation.details.files.get("copilot").cloned()
        })
        .collect()
}

#[test]
fn copilots_credits_are_summed_at_each_turns_end_and_survive_a_core_kill() {
    let token = "token-agent-copilot";
    let (mut dir, mut client) = agent_core("agent-copilot", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    let script = named_agent(&dir, "copilot", "Copilot", COPILOT_SESSION, 5);
    let (id, pid) = spawned(&mut client, &mut dir, with_home(&script, &home));
    client.transcript_until(id, "is ready", ready);

    // No file yet: the session goes on, and the next turn's end reads the
    // file once it appears, a record still being written left for later.
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    let third = usage_record(250_000_000, 1.0);
    let (head, tail) = third.split_at(80);
    append_to(&log_file, "{\"type\":\"session.start\",\"data\":{}}\n");
    append_to(&log_file, &usage_record(500_000_000, 1.0));
    append_to(&log_file, "{\"type\":\"user.message\",\"data\":{\"content\":\"hi\"}}\n");
    append_to(&log_file, &usage_record(750_000_000, 0.33));
    append_to(&log_file, head);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "holds the two complete records' sums", |log| {
        ended(2)(log) && copilot_sums(log) == Some((1_250_000_000, 2))
    });
    let copilot = copilot_files(&log).expect("Copilot's entry");
    assert_eq!(copilot["cost"].as_f64(), Some(1.33));
    assert_eq!(copilot["status"], json!("complete"));
    // Only the sums and the newest model: nothing of the messages, and of
    // the records' tokens only their sums (`agents-usage-ledger`).
    let mut keys: Vec<&str> = copilot.as_object().map(|entry| entry.keys().map(String::as_str).collect()).unwrap_or_default();
    keys.sort_unstable();
    assert_eq!(keys, ["cost", "credits_nano", "model", "records", "status", "timestamp", "tokens"]);
    assert_eq!(copilot["tokens"], json!({"input": 35_920, "output": 10}));
    assert_eq!(copilot["model"], json!("mai-code-2-flash"));
    // A round trip: the read's checkpoint is in the holder's connection.
    listed(&mut client, id);

    // A new core adopts the sums, and reads the log from its start again:
    // the finished record is counted once.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(copilot_sums(&client.transcript(id)), Some((1_250_000_000, 2)));
    append_to(&log_file, tail);
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "holds the third record once", |log| {
        ended(3)(log) && copilot_sums(log) == Some((1_500_000_000, 3))
    });

    // Replaced by a shorter file: summed from its start.
    std::fs::write(&log_file, usage_record(100_000_000, 1.0)).expect("replaced");
    client.prompt(id, "four").unwrap();
    client.transcript_until(id, "holds the new file's sums", |log| {
        ended(4)(log) && copilot_sums(log) == Some((100_000_000, 1))
    });
    let seen: Vec<Option<u64>> = copilot_entries(&client, id).iter().map(|entry| entry["records"].as_u64()).collect();
    assert!(!seen.contains(&Some(4)), "a record counted twice: {seen:?}");
}

#[test]
fn a_continued_copilot_conversation_shows_its_credits_once_ready() {
    let (mut dir, mut client) = agent_core("agent-copilot-ready", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    append_to(&log_file, &(usage_record(500_000_000, 1.0) + &usage_record(750_000_000, 1.0)));
    let script = named_agent(&dir, "copilot-ready", "Copilot", COPILOT_SESSION, 0);
    let (id, _) = spawned(&mut client, &mut dir, with_home(&script, &home));
    let log = client.transcript_until(id, "holds the sums before any prompt", |log| {
        ready(log) && copilot_sums(log) == Some((1_250_000_000, 2))
    });
    assert!(says(&log).is_empty());
}

#[test]
fn a_copilot_log_past_one_read_is_summed_whole_and_sent_once() {
    let (mut dir, mut client) = agent_core("agent-copilot-long", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    // A record, 65 MiB of tool output, then another: past `MAX_READ`.
    let mut file = std::fs::File::create(&log_file).expect("the log");
    file.write_all(usage_record(500_000_000, 1.0).as_bytes()).expect("the first record");
    let filler = format!("{{\"type\":\"tool.execution_complete\",\"data\":{{\"output\":\"{}\"}}}}\n", "x".repeat(64 * 1024 - 80));
    let lines = 65 * 1024 * 1024 / filler.len() + 1;
    for _ in 0..lines {
        file.write_all(filler.as_bytes()).expect("the filler");
    }
    file.write_all(usage_record(750_000_000, 1.0).as_bytes()).expect("the last record");
    drop(file);
    let script = named_agent(&dir, "copilot-long", "Copilot", COPILOT_SESSION, 0);
    let (id, _) = spawned(&mut client, &mut dir, with_home(&script, &home));
    client.transcript_until(id, "holds both records' sums", |log| copilot_sums(log) == Some((1_250_000_000, 2)));
    let seen: Vec<Option<u64>> = copilot_entries(&client, id).iter().map(|entry| entry["records"].as_u64()).collect();
    assert_eq!(seen, [Some(2)], "never a sum of part of the file");
}

#[test]
fn another_agent_and_an_id_naming_another_folder_read_no_copilot_log() {
    let (mut dir, mut client) = agent_core("agent-copilot-other", &[]);
    let home = dir.path.join("home");
    // An agent that isn't Copilot, whose session id names a log.
    append_to(&copilot_log(&home, "s-fake"), &usage_record(500_000_000, 1.0));
    let fake = named_agent(&dir, "not-copilot", "Fake Agent", "s-fake", 1);
    let (other, _) = spawned(&mut client, &mut dir, with_home(&fake, &home));
    client.transcript_until(other, "is ready", ready);
    client.prompt(other, "hi").unwrap();
    client.transcript_until(other, "has its turn's end", ended(1));
    // A Copilot whose session id climbs out of `session-state`, to a
    // folder that holds a log.
    let outside = home.join(".copilot").join("x");
    std::fs::create_dir_all(&outside).expect("the folder");
    append_to(&outside.join("events.jsonl"), &usage_record(900_000_000, 1.0));
    let climbing = named_agent(&dir, "copilot-climbing", "Copilot", "../x", 1);
    let (id, _) = spawned(&mut client, &mut dir, with_home(&climbing, &home));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has its turn's end", ended(1));

    // A Copilot of its own, read after both: the reads ran.
    append_to(&copilot_log(&home, COPILOT_SESSION), &usage_record(250_000_000, 1.0));
    let script = named_agent(&dir, "copilot-own", "Copilot", COPILOT_SESSION, 1);
    let (own, _) = spawned(&mut client, &mut dir, with_home(&script, &home));
    client.transcript_until(own, "holds its own sums", |log| ready(log) && copilot_sums(log) == Some((250_000_000, 1)));
    assert_eq!(copilot_files(&client.transcript(other)), None);
    assert_eq!(copilot_files(&client.transcript(id)), None);
}
