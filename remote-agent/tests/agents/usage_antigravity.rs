// OpenSpec change `agents-usage-antigravity`, task 3.1: Antigravity's
// limits read by its own CLI (`agy usage`) through a real core, with a fake
// `agy` shell script on a temporary `PATH`. Linux only: the fake is a
// shell script, and the Windows `.cmd` shim is a Windows check.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use brindle_remote_protocol::client::{QuotaReader, UsageLimits};
use brindle_transcript::QuotaSource;

use super::*;

/// The captured `agy usage --json` and `agy usage` outputs and an offline
/// error, the reader's own fixtures.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/usage/agy/fixtures").join(name)
}

/// A fake `agy` in `dir/bin` running `usage` (what its arguments start
/// with is in `$1 $2`), each call's arguments added to `dir/calls`; any
/// other call starts the fake ACP agent with its arguments, so a session
/// can run it as its agent. Gives the `PATH` that finds it.
fn fake_agy(dir: &TempDir, usage: &str) -> String {
    let bin = dir.path.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let calls = dir.path.join("calls");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\nusage) echo \"$*\" >> '{calls}'\n{usage}\n;;\nesac\nexec '{FAKE_AGENT}' \"$@\"\n",
        calls = calls.display(),
    );
    let agy = bin.join("agy");
    fs::write(&agy, script).unwrap();
    fs::set_permissions(&agy, fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:/usr/bin:/bin", bin.display())
}

/// The `usage` calls the fake was run with so far.
fn calls(dir: &TempDir) -> Vec<String> {
    fs::read_to_string(dir.path.join("calls")).map(|text| text.lines().map(str::to_owned).collect()).unwrap_or_default()
}

/// Settings › Usage's reader of profile `Antigravity`, run as `program`
/// with `path`.
fn reader(program: &str, path: &str) -> QuotaReader {
    QuotaReader {
        profile: "Antigravity".into(),
        program: program.into(),
        env: BTreeMap::from([("PATH".to_string(), path.to_string())]),
    }
}

/// The answer's quota entry for profile `Antigravity`.
fn antigravity(answer: &client::Quota) -> Option<&UsageLimits> {
    answer.limits.iter().find(|limits| limits.profile.as_deref() == Some("Antigravity") && limits.source == "quota")
}

/// A read naming `readers`, and its answer.
fn read_naming(client: &mut TestClient, session: Option<SessionId>, readers: Vec<QuotaReader>) -> client::Quota {
    let req = client.send_quota_read_naming(session, readers);
    client.quota_answer(req)
}

/// The labels of an answered snapshot's pools.
fn pool_labels(entry: &UsageLimits) -> Vec<String> {
    entry.value["pools"].as_array().into_iter().flatten().filter_map(|pool| pool["label"].as_str().map(str::to_owned)).collect()
}

const GROUPS: [&str; 2] = ["Gemini Models", "Claude and GPT models"];

/// Spec "Settings reads Antigravity's limits" and "At most once a minute":
/// the profile's read is answered with `agy usage --json`'s groups, kept in
/// the ledger under `agy`; a second read inside the minute runs nothing.
#[test]
fn antigravity_a_profiles_read_is_answered_and_a_second_runs_nothing() {
    let (dir, mut client) = agent_core("agy-read", &[]);
    let json = fixture("usage-json.stdout.txt");
    let path = fake_agy(&dir, &format!("/bin/cat '{}'; exit 0", json.display()));
    let answer = read_naming(&mut client, None, vec![reader("agy", &path)]);
    let entry = antigravity(&answer).unwrap_or_else(|| panic!("the profile's limits: {answer:?}"));
    assert_eq!(entry.agent, "agy", "no session named the agent");
    assert_eq!(entry.value["source"], QuotaSource::AgyCli.as_str());
    assert_eq!(pool_labels(entry), GROUPS);
    assert_eq!(entry.failed, None);
    let again = read_naming(&mut client, None, vec![reader("agy", &path)]);
    assert_eq!(antigravity(&again).map(pool_labels), Some(GROUPS.map(String::from).to_vec()));
    assert_eq!(calls(&dir), ["usage --json"], "one run inside the minute");
}

/// Spec "An older agy": an exit 2 on `--json` runs `agy usage`, whose
/// table is read.
#[test]
fn antigravity_an_agy_without_json_is_read_from_its_table() {
    let (dir, mut client) = agent_core("agy-text", &[]);
    let text = fixture("usage-text.stdout.txt");
    let usage = format!(
        "if [ \"$2\" = --json ]; then echo 'Error: unknown flag: --json' >&2; exit 2; fi\n/bin/cat '{}'; exit 0",
        text.display()
    );
    let path = fake_agy(&dir, &usage);
    let answer = read_naming(&mut client, None, vec![reader("agy", &path)]);
    let entry = antigravity(&answer).unwrap_or_else(|| panic!("the profile's limits: {answer:?}"));
    assert_eq!(pool_labels(entry), GROUPS);
    assert_eq!(calls(&dir), ["usage --json", "usage"]);
}

/// Spec "A failed read": `agy`'s own error line is the reason, kept in
/// memory and carried on an entry with no value, since no read succeeded.
#[test]
fn antigravity_a_failed_read_says_agys_error() {
    let (dir, mut client) = agent_core("agy-failed", &[]);
    let offline = fixture("offline.stderr.txt");
    let path = fake_agy(&dir, &format!("/bin/cat '{}' >&2; exit 1", offline.display()));
    let answer = read_naming(&mut client, None, vec![reader("agy", &path)]);
    let entry = antigravity(&answer).unwrap_or_else(|| panic!("the failure: {answer:?}"));
    let failed = entry.failed.as_ref().expect("the failure");
    assert!(failed.reason.starts_with("retrieving quota summary: "), "{failed:?}");
    assert_eq!(entry.value, Value::Null, "no read was ever kept");
    assert_eq!(entry.reported_at, failed.at);
}

/// Spec "A read that hangs": `agy` and what it started are stopped and
/// reaped at `AGY_TIME`, and the read failed for taking too long.
#[test]
fn antigravity_a_read_past_its_time_is_stopped_and_reaped() {
    let (dir, mut client) = agent_core("agy-slow", &[]);
    let pids = dir.path.join("pids");
    let path = fake_agy(&dir, &format!("sleep 600 & echo $$ $! > '{}'; wait; exit 0", pids.display()));
    let failed = until("the read fails for its time", TIMEOUT, || {
        let answer = read_naming(&mut client, None, vec![reader("agy", &path)]);
        antigravity(&answer).and_then(|entry| entry.failed.clone())
    });
    assert!(failed.reason.contains("took longer than 10 seconds"), "{failed:?}");
    let pids: Vec<u32> = fs::read_to_string(&pids).unwrap().split_whitespace().map(|pid| pid.parse().unwrap()).collect();
    assert_eq!(pids.len(), 2, "agy and its sleep");
    for pid in pids {
        assert!(!alive(pid), "process {pid} still runs");
    }
}

/// Design decision 8: a core that stops with a read in flight kills `agy`
/// and what it started, long before the read's own deadline; a process
/// group outlives the worker thread whose death signal reaches its leader
/// alone.
#[test]
fn antigravity_a_core_that_stops_mid_read_leaves_no_reader_behind() {
    let (dir, mut client) = agent_core("agy-stop", &[]);
    let pids = dir.path.join("pids");
    let path = fake_agy(&dir, &format!("sleep 600 & echo $$ $! > '{}'; wait; exit 0", pids.display()));
    client.send_quota_read_naming(None, vec![reader("agy", &path)]);
    let pids: Vec<u32> = until("agy and its sleep run", TIMEOUT, || {
        let text = fs::read_to_string(&pids).ok().filter(|text| text.ends_with('\n'))?;
        let pids: Vec<u32> = text.split_whitespace().filter_map(|pid| pid.parse().ok()).collect();
        (pids.len() == 2).then_some(pids)
    });
    let core = client.core_pid();
    client.send(client::ToCore::Stop(client::Request { req: 900 }));
    assert!(client.closes());
    assert!(gone(core), "the core stopped");
    for pid in pids {
        assert!(gone(pid), "process {pid} still runs");
    }
}

/// Spec "Only agy runs": a reader whose program isn't named `agy` never
/// runs, and the read is answered at once.
#[test]
fn antigravity_a_program_not_named_agy_never_runs() {
    let (dir, mut client) = agent_core("agy-other", &[]);
    let path = fake_agy(&dir, "exit 0");
    let other = dir.path.join("bin").join("not-agy");
    fs::copy(dir.path.join("bin").join("agy"), &other).unwrap();
    let answer = read_naming(&mut client, None, vec![reader(&other.display().to_string(), &path)]);
    assert!(answer.limits.is_empty(), "{answer:?}");
    assert!(calls(&dir).is_empty(), "nothing ran");
}

/// Spec "The zone reads its limits": a session's read runs the session's
/// own `agy`, sets the snapshot on its conversation, and keeps it in the
/// ledger under the agent's `initialize` name.
#[test]
fn antigravity_a_sessions_read_reaches_its_conversation() {
    let (mut dir, mut client) = agent_core("agy-session", &[]);
    let json = fixture("usage-json.stdout.txt");
    let path = fake_agy(&dir, &format!("/bin/cat '{}'; exit 0", json.display()));
    let (mut script, _) = initialized(&dir.path, "agy-session", NEITHER);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    let spawn = client::SpawnAgent {
        command: dir.path.join("bin").join("agy").display().to_string(),
        profile: Some("Antigravity".into()),
        env: BTreeMap::from([("PATH".to_string(), path)]),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    let answer = read_naming(&mut client, Some(id), Vec::new());
    let entry = antigravity(&answer).unwrap_or_else(|| panic!("the session's limits: {answer:?}"));
    assert_eq!(entry.agent, "fake", "the agent's initialize name");
    assert_eq!(pool_labels(entry), GROUPS);
    let log = client.transcript_until(id, "holds the snapshot", |log| {
        log.conversation().is_some_and(|conversation| conversation.details.quota.is_some())
    });
    let quota = log.conversation().and_then(|conversation| conversation.details.quota.clone()).unwrap();
    assert_eq!(quota.source, QuotaSource::AgyCli);
    assert_eq!(quota.pools.len(), 2);
}
