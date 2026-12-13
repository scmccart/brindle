// OpenSpec change `agents-usage-codex`, task 3.4: Codex's limits read from
// its rollout beside the agent.

use super::*;

/// A UUIDv7 ACP session id (2026-11-28 UTC), as codex-acp gives.
pub(super) const CODEX_SESSION: &str = "01a2238d-b7e9-7032-a977-e0b568f07971";

/// A detached `SPAWN_AGENT` of `script` with `CODEX_HOME` set to `home`.
pub(super) fn with_codex_home(script: &Path, home: &Path) -> client::SpawnAgent {
    let mut spawn = detached(script);
    spawn.env.insert("CODEX_HOME".into(), home.display().to_string());
    spawn
}

/// A rollout `token_count` line whose `primary` window is at `primary`
/// percent, its `rate_limits` padded by `pad` bytes, as capture C1's.
fn token_count(primary: u64, pad: usize) -> String {
    format!(
        r#"{{"timestamp":"2026-12-11T14:22:{primary:02}.000Z","ordinal":{primary},"type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":14274}}}},"rate_limits":{{"limit_id":"codex","limit_name":null,"primary":{{"used_percent":{primary}.0,"window_minutes":300,"resets_at":1798167105}},"secondary":{{"used_percent":12.0,"window_minutes":10080,"resets_at":1798567105}},"credits":{{"has_credits":false,"unlimited":false,"balance":null}},"plan_type":"plus","pad":"{}"}}}}}}"#,
        "x".repeat(pad)
    )
}

/// Appends `text` to session `session`'s rollout under Codex's home
/// `home`, in its day folder, and gives the file.
pub(super) fn append_rollout(home: &Path, session: &str, text: &str) -> PathBuf {
    let day = home.join("sessions").join("2026").join("11").join("28");
    std::fs::create_dir_all(&day).expect("the day folder");
    let path = day.join(format!("rollout-2026-11-28T14-06-59-{session}.jsonl"));
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).expect("the rollout");
    file.write_all(text.as_bytes()).expect("the rollout's lines");
    path
}

/// What the conversation holds under `files.codex`, when anything.
pub(super) fn codex_files(log: &Transcript) -> Option<Value> {
    log.conversation().and_then(|conversation| conversation.details.files.get("codex").cloned())
}

/// The `primary` share the conversation holds from Codex's rollout.
fn codex_primary(log: &Transcript) -> Option<f64> {
    codex_files(log).and_then(|codex| codex["rate_limits"]["primary"]["used_percent"].as_f64())
}

#[test]
fn codexs_limits_are_read_at_each_turns_end_and_survive_a_core_kill() {
    let token = "token-agent-codex";
    let (mut dir, mut client) = agent_core("agent-codex", &[]);
    let home = dir.path.join("codex-home");
    let script = named_agent(&dir, "codex", "@agentclientprotocol/codex-acp", CODEX_SESSION, 5);
    let (id, pid) = spawned(&mut client, &mut dir, with_codex_home(&script, &home));
    client.transcript_until(id, "is ready", ready);

    // No file yet: the session goes on, and the next turn's end reads the
    // file once it appears, its last line still being written skipped.
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    append_rollout(&home, CODEX_SESSION, &format!("{}\n{}", token_count(42, 0), token_count(57, 0)));
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "holds the complete record's limits", |log| {
        ended(2)(log) && codex_primary(log) == Some(42.0)
    });
    let codex = codex_files(&log).expect("Codex's entry");
    assert_eq!(codex["timestamp"], json!("2026-12-11T14:22:42.000Z"));
    assert_eq!(codex["rate_limits"]["plan_type"], json!("plus"));
    assert_eq!(codex["rate_limits"]["credits"]["has_credits"], json!(false));
    // The limits and their time, and of the record's `info` only the
    // running total, for the usage ledger (`agents-usage-ledger`).
    assert_eq!(codex["total_token_usage"], json!({"total_tokens": 14274}));
    assert_eq!(codex.as_object().map(|entry| entry.len()), Some(3));

    // The record's line ends: a newer one replaces it.
    append_rollout(&home, CODEX_SESSION, "\n");
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "holds the newer limits", |log| ended(3)(log) && codex_primary(log) == Some(57.0));

    // One past 4 KiB is left out and counted; the kept one stays.
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(63, 5 * 1024)));
    client.prompt(id, "four").unwrap();
    let before = client.transcript_until(id, "counts the record left out", |log| ended(4)(log) && omitted(log) == 1);
    assert_eq!(codex_primary(&before), Some(57.0));
    // A round trip: the read's checkpoint is in the holder's connection.
    listed(&mut client, id);

    // A new core adopts the limits, and reads the same Codex home.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(codex_primary(&client.transcript(id)), Some(57.0));
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(71, 0)));
    client.prompt(id, "five").unwrap();
    client.transcript_until(id, "holds the limits the new core read", |log| {
        ended(5)(log) && codex_primary(log) == Some(71.0)
    });
}

#[test]
fn a_continued_codex_conversation_shows_its_limits_once_ready() {
    let (mut dir, mut client) = agent_core("agent-codex-ready", &[]);
    let home = dir.path.join("codex-home");
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(42, 0)));
    let script = named_agent(&dir, "codex-ready", "codex-acp", CODEX_SESSION, 0);
    let (id, _) = spawned(&mut client, &mut dir, with_codex_home(&script, &home));
    let log = client.transcript_until(id, "holds the limits before any prompt", |log| {
        ready(log) && codex_primary(log) == Some(42.0)
    });
    assert!(says(&log).is_empty());
}

#[test]
fn another_sessions_rollout_and_another_agents_read_nothing() {
    let (mut dir, mut client) = agent_core("agent-codex-other", &[]);
    let home = dir.path.join("codex-home");
    // Another session's rollout, in the same folder, with other limits.
    append_rollout(&home, "01a2238d-b7e9-7032-a977-000000000002", &format!("{}\n", token_count(99, 0)));
    // An agent that isn't Codex, whose session id names a rollout.
    append_rollout(&home, "s-fake", &format!("{}\n", token_count(88, 0)));
    let fake = named_agent(&dir, "not-codex", "Fake Agent", "s-fake", 1);
    let (other, _) = spawned(&mut client, &mut dir, with_codex_home(&fake, &home));
    client.transcript_until(other, "is ready", ready);
    client.prompt(other, "hi").unwrap();
    client.transcript_until(other, "has its turn's end", ended(1));

    let script = named_agent(&dir, "codex-other", "@agentclientprotocol/codex-acp", CODEX_SESSION, 2);
    let (id, _) = spawned(&mut client, &mut dir, with_codex_home(&script, &home));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    // Its own file, at last: what it reads is its own, never the other's.
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(42, 0)));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "holds its own limits", |log| ended(2)(log) && codex_primary(log) == Some(42.0));
    let read: Vec<Option<f64>> = client
        .events(id)
        .iter()
        .filter_map(|event| {
            let Event::Conversation { conversation } = event else {
                return None;
            };
            Some(conversation.details.files.get("codex").and_then(|codex| codex["rate_limits"]["primary"]["used_percent"].as_f64()))
        })
        .collect();
    assert!(!read.contains(&Some(99.0)), "another session's limits: {read:?}");
    // The other agent's turn ended before this session started, and its
    // log holds nothing read.
    assert_eq!(codex_files(&client.transcript(other)), None);
}
