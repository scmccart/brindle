// OpenSpec change `agents-usage-ledger`, task 4.3: Claude's transcript read
// beside the agent, its sums in the conversation and the usage ledger.

use super::usage_ledger::{ledger, saved_until, totals, totals_until};
use super::*;

/// A UUIDv4 ACP session id, as claude-agent-acp gives.
const CLAUDE_SESSION: &str = "00000000-0000-4000-8000-0000000000c1";

const CLAUDE_AGENT: &str = "@agentclientprotocol/claude-agent-acp";

const MODEL: &str = "claude-sonnet-5-5";

/// A detached `SPAWN_AGENT` of `script` working in `cwd`, with
/// `CLAUDE_CONFIG_DIR` set to `home`.
fn with_claude_home(script: &Path, home: &Path, cwd: &Path) -> client::SpawnAgent {
    let mut spawn = detached(script);
    spawn.env.insert("CLAUDE_CONFIG_DIR".into(), home.display().to_string());
    spawn.cwd = Some(cwd.display().to_string());
    spawn
}

/// Claude's project folder for a conversation working in `cwd`: every
/// character but an ASCII letter or digit as `-`, one per UTF-16 unit
/// (capture U1).
fn project_folder(cwd: &str) -> String {
    cwd.chars()
        .flat_map(|c| match c.is_ascii_alphanumeric() {
            true => vec![c],
            false => vec!['-'; c.len_utf16()],
        })
        .collect()
}

/// The transcript of session `session` working in the log's conversation's
/// folder, in Claude's `home`; its folder made.
fn transcript_of(home: &Path, log: &Transcript, session: &str) -> PathBuf {
    let cwd = log.conversation().map(|conversation| conversation.cwd.clone()).expect("the conversation");
    let folder = home.join("projects").join(project_folder(&cwd));
    std::fs::create_dir_all(&folder).expect("the project folder");
    folder.join(format!("{session}.jsonl"))
}

/// One line of response `request` as U1's: `input` and `output` tokens,
/// 100 read from the cache, and 20 written to it for five minutes.
fn response(request: &str, input: u64, output: u64) -> String {
    let line = json!({"parentUuid": "<redacted>", "message": {"model": MODEL, "role": "assistant",
        "content": [{"type": "text", "text": "<redacted>"}],
        "usage": {"input_tokens": input, "output_tokens": output, "cache_read_input_tokens": 100,
                  "cache_creation_input_tokens": 20,
                  "cache_creation": {"ephemeral_5m_input_tokens": 20, "ephemeral_1h_input_tokens": 0}}},
        "requestId": request, "type": "assistant", "timestamp": "2026-12-13T16:35:23.953Z"});
    format!("{line}\n")
}

/// A user message and a tool's output, as a transcript holds between
/// responses.
fn between() -> String {
    let user = json!({"type": "user", "message": {"role": "user", "content": "<redacted>"}, "timestamp": "2026-12-13T16:35:20.000Z"});
    let tool = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "<redacted>"}]}});
    format!("{user}\n{tool}\n")
}

fn append_to(path: &Path, text: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("the transcript");
    file.write_all(text.as_bytes()).expect("the transcript's lines");
}

/// What the conversation holds under `files.claude`, when anything.
fn claude_files(log: &Transcript) -> Option<Value> {
    log.conversation().and_then(|conversation| conversation.details.files.get("claude").cloned())
}

fn claude_requests(log: &Transcript) -> Option<u64> {
    claude_files(log).and_then(|claude| claude["requests"].as_u64())
}

/// Spec "A turn ends", "Only the sums" and "Core killed after a read": a
/// response written on three lines counts once, only sums are kept, and a
/// new core counts nothing twice; the ledger takes the requests, and the
/// tokens the answers didn't carry.
#[test]
fn claude_transcripts_sums_are_read_at_a_turns_end_and_survive_a_core_kill() {
    let token = "token-claude-transcript";
    let (mut dir, mut client) = agent_core("claude-transcript", &[]);
    let home = dir.path.join("claude-home");
    let work = dir.path.join("my work.v2");
    std::fs::create_dir_all(&work).expect("the working directory");
    let script = named_agent(&dir, "claude", CLAUDE_AGENT, CLAUDE_SESSION, 2);
    let (id, pid) = spawned(&mut client, &mut dir, with_claude_home(&script, &home, &work));
    let log = client.transcript_until(id, "is ready", ready);
    let transcript = transcript_of(&home, &log, CLAUDE_SESSION);
    append_to(&transcript, &between());
    append_to(&transcript, &response("req-1", 3, 10));
    append_to(&transcript, &response("req-1", 3, 20));
    append_to(&transcript, &response("req-1", 3, 30));
    append_to(&transcript, &between());
    append_to(&transcript, &response("req-2", 5, 40));

    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "holds the two responses' sums", |log| ended(1)(log) && claude_requests(log) == Some(2));
    let claude = claude_files(&log).expect("Claude's entry");
    assert_eq!(
        claude["models"],
        json!({MODEL: {"requests": 2, "input": 8, "output": 70, "cache_read": 200, "cache_write_5m": 40, "cache_write_1h": 0}})
    );
    // Only the sums and the newest response's time: nothing of the
    // messages, the tool's output or the paths.
    let mut keys: Vec<&str> = claude.as_object().map(|entry| entry.keys().map(String::as_str).collect()).unwrap_or_default();
    keys.sort_unstable();
    assert_eq!(keys, ["models", "requests", "timestamp"]);
    assert!(!claude.to_string().contains("redacted"));
    let sum = totals_until(&mut client, "the ledger holds the requests", |sum| sum.requests == Some(2));
    assert_eq!((sum.input, sum.output, sum.cache_read, sum.cache_write), (Some(8), Some(70), Some(200), Some(40)));
    saved_until(&dir.path, "requests", 2);

    // A new core adopts the sums, and reads the transcript from its start
    // again: each response counts once, in the conversation and the ledger.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(claude_requests(&client.transcript(id)), Some(2));
    append_to(&transcript, &response("req-3", 1, 5));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "holds the third response once", |log| ended(2)(log) && claude_requests(log) == Some(3));
    let sum = totals_until(&mut client, "the ledger holds three requests", |sum| sum.requests == Some(3));
    assert_eq!((sum.input, sum.output), (Some(9), Some(75)));
}

/// Spec "Another agent", "An id that names another folder" and "No file":
/// no transcript is read for an agent that isn't Claude or for an id that
/// isn't a single file name, and a missing one leaves the session going on.
/// And the ledger's "A conversation Brindle didn't start": the transcript
/// in `projects/` that no session of this core started counts nothing.
#[test]
fn claude_another_agent_an_id_naming_another_folder_and_no_file_read_no_transcript() {
    let (mut dir, mut client) = agent_core("claude-other", &[]);
    let home = dir.path.join("claude-home");
    let work = dir.path.join("work");
    std::fs::create_dir_all(&work).expect("the working directory");

    // An agent that isn't Claude, whose session id names a transcript.
    let fake = named_agent(&dir, "not-claude", "Fake Agent", "s-fake", 1);
    let (other, _) = spawned(&mut client, &mut dir, with_claude_home(&fake, &home, &work));
    let log = client.transcript_until(other, "is ready", ready);
    append_to(&transcript_of(&home, &log, "s-fake"), &response("req-1", 3, 10));
    client.prompt(other, "hi").unwrap();
    client.transcript_until(other, "has its turn's end", ended(1));

    // A Claude whose session id climbs out of its project folder, to a
    // transcript in `projects/`.
    std::fs::create_dir_all(home.join("projects")).expect("the projects folder");
    append_to(&home.join("projects").join("other.jsonl"), &response("req-1", 3, 10));
    let climbing = named_agent(&dir, "claude-climbing", CLAUDE_AGENT, "../other", 1);
    let (id, _) = spawned(&mut client, &mut dir, with_claude_home(&climbing, &home, &work));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has its turn's end", ended(1));

    // A Claude of its own with no transcript yet: nothing, and its next
    // prompt is taken; then its transcript is read, so the reads ran.
    let script = named_agent(&dir, "claude-own", CLAUDE_AGENT, CLAUDE_SESSION, 3);
    let (own, _) = spawned(&mut client, &mut dir, with_claude_home(&script, &home, &work));
    let log = client.transcript_until(own, "is ready", ready);
    client.prompt(own, "one").unwrap();
    client.transcript_until(own, "has the first turn's end", ended(1));
    client.prompt(own, "two").unwrap();
    let log_two = client.transcript_until(own, "takes its next prompt", ended(2));
    assert_eq!(claude_files(&log_two), None);
    append_to(&transcript_of(&home, &log, CLAUDE_SESSION), &response("req-1", 3, 10));
    client.prompt(own, "three").unwrap();
    client.transcript_until(own, "holds its own sums", |log| ended(3)(log) && claude_requests(log) == Some(1));

    assert_eq!(claude_files(&client.transcript(other)), None);
    assert_eq!(claude_files(&client.transcript(id)), None);
    let answer = ledger(&mut client);
    assert_eq!(totals(&answer).requests, Some(1), "only its own: {answer:?}");
}
