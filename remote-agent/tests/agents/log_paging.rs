// OpenSpec change `agents-log-paging`, tasks 3.2–3.4: paged replays,
// fetches and appended checkpoints.

use super::*;

/// A titled session whose one turn said [`MESSAGES`] messages of 64 KiB
/// (4 MiB), still attached; gives the session and the log its client
/// folded.
fn long_session(client: &mut TestClient, dir: &mut TempDir, name: &str) -> (SessionId, Transcript) {
    long_session_then(client, dir, name, |_| {})
}

/// [`long_session`], with `then` adding the agent's steps after its turn.
fn long_session_then(
    client: &mut TestClient,
    dir: &mut TempDir,
    name: &str,
    then: impl FnOnce(&mut AgentScript),
) -> (SessionId, Transcript) {
    let (mut script, _) = started(&dir.path, name);
    script.step("expect session/prompt").step(title(Some("Long talk")));
    long_reply(&mut script, MESSAGES, MESSAGE_BYTES);
    script.step(stop("end_turn"));
    then(&mut script);
    let (id, _) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "talk").unwrap();
    let live = client.transcript_until(id, "has the turn's end", |log| {
        said_all(MESSAGES)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    assert!(live.window().is_none(), "the live client holds every entry");
    assert!(live.encoded_len() > 4 * 1024 * 1024, "{}", live.encoded_len());
    (id, live)
}

#[test]
fn a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back() {
    let (mut dir, mut client) = agent_core("agent-page", &[]);
    let (id, live) = long_session(&mut client, &mut dir, "page");
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let events = later.events(id);
    let page = later.transcript(id);
    let window = page.window().expect("a 4 MiB log is paged");
    assert!(events.iter().any(|event| matches!(event, Event::Window { .. })));
    assert!(page.encoded_len() <= brindle_transcript::PAGE_BYTES, "{}", page.encoded_len());
    // The state events follow the entries (an empty slot has none).
    for wanted in ["conversation", "turn", "agent"] {
        assert!(events.iter().any(|event| kind(event) == wanted), "no {wanted} in the page");
    }
    assert_eq!(title_of(&page), Some("Long talk"), "the page carries the title");
    assert_eq!(*page.turn(), end(StopReason::EndTurn));
    let newest: Vec<_> = held_entries(&live).into_iter().filter(|(id, _)| *id >= window.from).collect();
    assert_eq!(held_entries(&page), newest);
    assert_eq!(window.earlier as usize + page.entries().count(), live.entries().count());

    // Fetched back to the start, a page at a time, it is the live log.
    let whole = later.fetch_to_start(id);
    assert!(whole.window().is_none());
    assert_eq!(held_entries(&whole), held_entries(&live));
    assert_contiguous_from_1(&whole);

    // Only the attached client may fetch, and only from an agent session.
    let refusal = client.fetch(id, 5, 1024).unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
    let (terminal, _) = later.spawn(client::Spawn { policy: client::Policy::Detach, ..programs::sleeps() });
    let refusal = later.fetch(terminal, 5, 1024).unwrap_err();
    assert_eq!(refusal.message, format!("session {terminal} isn't an agent session"));
    later.send(client::ToCore::Close(client::SessionRef { session: terminal }));

    // A smaller page when asked for one.
    later.detach(id);
    let mut small = TestClient::hello(&dir.path, "small");
    small.attach_agent_paged(id, Some(16_384)).unwrap();
    let small_page = small.transcript(id);
    assert!(small_page.encoded_len() <= 16_384, "{}", small_page.encoded_len());
    assert!(small_page.entries().count() < page.entries().count());
}

#[test]
fn a_short_sessions_replay_is_its_whole_log() {
    let (mut dir, mut client) = agent_core("agent-page-short", &[]);
    let (mut script, _) = started(&dir.path, "short");
    script.step("expect session/prompt").step(said("hello")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let live = client.transcript_until(id, "has the turn", ended(1));
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert!(later.events(id).iter().all(|event| !matches!(event, Event::Window { .. })));
    assert_eq!(later.transcript(id), live);
    // A fetch before its first entry is answered with nothing more.
    assert_eq!(later.fetch(id, 1, 1024).unwrap(), (Vec::new(), false));
}

#[test]
fn a_pending_permission_behind_2_mib_is_in_the_page_and_answerable() {
    let (mut dir, mut client) = agent_core("agent-page-permission", &[]);
    let (mut script, _) = started(&dir.path, "page-permission");
    script.step("expect session/prompt").step(ask("perm-1"));
    long_reply(&mut script, 32, MESSAGE_BYTES);
    script
        .step(r#"expect-response "perm-1""#)
        .step(said("done"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the reply, still blocked", |log| said_all(32)(log) && blocked(log));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let page = later.transcript(id);
    let window = page.window().expect("2 MiB passes a page");
    let pending = permissions(&page);
    assert_eq!(pending.len(), 1, "the pending permission is in the page");
    let entry = pending[0].0;
    // The request named a tool call the log didn't have, which was added
    // right before it (`agents-tool-content` decision 7): the page starts
    // at that tool entry.
    assert!(matches!(page.entry(EntryId(entry - 1)), Some(Entry::Tool { .. })));
    assert_eq!(window.from, EntryId(entry - 1), "the page starts at its tool entry");
    later.answer(id, entry, Some("allow-once")).unwrap();
    let log = later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(says(&log).last().map(String::as_str), Some("agent: done"));
}

#[test]
fn a_tool_call_finished_outside_the_page_is_fetched_as_it_stands_now() {
    let (mut dir, mut client) = agent_core("agent-page-tool", &[]);
    let (mut script, _) = started(&dir.path, "page-tool");
    script.step("expect session/prompt").step(update(json!({"sessionUpdate": "tool_call",
        "toolCallId": "c1", "title": "Run", "kind": "execute", "status": "in_progress"})));
    long_reply(&mut script, 32, MESSAGE_BYTES);
    let gate = script.gate();
    script
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"})))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the reply", said_all(32));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let tool_in = |log: &Transcript| {
        log.entries().find_map(|(_, entry)| match entry {
            Entry::Tool { status, .. } => Some(*status),
            _ => None,
        })
    };
    assert_eq!(tool_in(&later.transcript(id)), None, "the tool call is before the page");
    gate.open();
    later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let whole = later.fetch_to_start(id);
    assert_eq!(tool_in(&whole), Some(ToolStatus::Completed));
    assert_contiguous_from_1(&whole);
}

#[test]
fn an_ended_agents_session_is_fetched_from_before_and_after_it_is_continued() {
    let (mut dir, mut client) = agent_core("agent-page-ended", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "page-ended", RESUME_AND_LOAD);
    let (events, more) = client.fetch(id, 2, 1024).unwrap();
    assert!(!more);
    assert!(matches!(events.as_slice(), [Event::Added { entry: Entry::User { text, .. }, .. }] if text == "one"));

    let (mut again, _) = initialized(&dir.path, "page-ended-again", RESUME_ONLY);
    again.step("expect session/resume").step("respond {}");
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    let (events, more) = client.fetch(id, 2, 1024).unwrap();
    assert!(!more);
    assert_eq!(events.len(), 1);
}

#[test]
fn appended_checkpoints_survive_a_core_kill_and_fetch_back_to_the_same_log() {
    let token = "token-agent-page-kill";
    let (mut dir, mut client) = agent_core("agent-page-kill", &[]);
    let mut prompted = None;
    let (id, _) = long_session_then(&mut client, &mut dir, "page-kill", |script| {
        script.step("expect session/prompt");
        prompted = Some(script.reached());
    });
    // The turn's end reaching the client says nothing of the holder: the
    // core may still have megabytes of checkpoints queued for it, which a
    // SIGKILL loses (design decision 10). A prompt's checkpoint and then its
    // bytes are queued behind them, and the holder handles its messages in
    // order, so once the agent has the prompt the holder stores the whole log.
    client.prompt(id, "again").unwrap();
    reaches(&prompted.expect("the script was built"));
    let live = client.transcript_until(id, "has the prompt", |log| {
        says(log).last().map(String::as_str) == Some("user: again")
    });
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    // Its owner gets it back with the newest page.
    let (start, _) = client.reconnect_replay();
    assert_eq!(start.session, id);
    assert!(client.transcript(id).window().is_some());
    let whole = client.fetch_to_start(id);
    assert_eq!(held_entries(&whole), held_entries(&live), "the same entries with the same ids");
    assert_eq!(title_of(&whole), Some("Long talk"));
}

#[test]
fn a_continued_sessions_first_checkpoint_is_whole_and_keeps_its_earlier_entries() {
    let token = "token-agent-page-continued";
    let (mut dir, mut client) = agent_core("agent-page-continued", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "continued", RESUME_AND_LOAD);
    let (mut again, _) = initialized(&dir.path, "continued-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("second"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", ended(2));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(says(&log), ["user: one", "agent: first", "user: two", "agent: second"]);
}

#[test]
fn a_fetch_read_with_its_attach_is_refused_until_the_replay_ends() {
    let (mut dir, mut client) = agent_core("agent-page-pending", &[]);
    let (mut script, _) = started(&dir.path, "page-pending");
    script.step("expect session/prompt").step(said("hello")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let live = client.transcript_until(id, "has the turn", ended(1));
    client.detach(id);

    // The attach makes this client the session's owner, so its replay
    // waits for the new meta to reach the holder's socket, which the core
    // writes only after it has read both messages.
    let mut later = TestClient::hello(&dir.path, "later");
    let (answer, _) = later.attach_agent_and_fetch(id, 1, 1024);
    let refusal = answer.expect_err("a fetch before the replay ends");
    assert_eq!(refusal.session, Some(id));
    assert_eq!(refusal.message, format!("session {id}'s replay hasn't ended"));
    assert_eq!(later.transcript(id), live);
    assert_eq!(later.fetch(id, 1, 1024).unwrap(), (Vec::new(), false), "answered once it has");
}

/// How many bytes of `AGENT_FETCH`es
/// [`a_client_that_asks_without_reading_has_its_requests_left_unread_until_it_reads`]
/// writes at most. A core that stops taking the requests of a client over
/// its high mark takes about 1.5 MiB of them: the requests whose answers
/// fill its 1 MiB queue and the client's socket, one turn's 1 MiB read
/// budget and what the socket buffers.
#[cfg(unix)]
const UNREAD_FETCHES_CAP: usize = 4 * 1024 * 1024;

/// OpenSpec change `agents-client-request-marks` (C-6). Linux only: the
/// Windows support client's pipe writes wait until they complete, so it
/// can't tell a core that stopped reading it from a slow one.
#[cfg(unix)]
#[test]
fn a_client_that_asks_without_reading_has_its_requests_left_unread_until_it_reads() {
    let (mut dir, mut client) = agent_core("agent-unread", &[]);
    let (mut script, _) = started(&dir.path, "unread");
    script.step("expect session/prompt").step(said("hello")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has the turn", ended(1));
    let mut other = TestClient::hello(&dir.path, "other");

    // Fetches of the whole log, written in batches and none of their
    // answers read, until the core takes no more or the cap is reached.
    // Their ids are past the support client's own.
    const FIRST: brindle_remote_protocol::RequestId = 1 << 40;
    let fetch = |req| {
        let message = client::ToCore::AgentFetch(client::AgentFetch { req, session: id, before: u64::MAX, max_bytes: 1024, thread: None });
        let mut bytes = Vec::new();
        message.encode().unwrap().write_to(&mut bytes).unwrap();
        bytes
    };
    let mut pending = Vec::new();
    let mut asked = 0u64;
    let mut written = 0usize;
    let stalled = loop {
        if pending.is_empty() {
            if written >= UNREAD_FETCHES_CAP {
                break false;
            }
            for _ in 0..1024 {
                pending.extend(fetch(FIRST + asked));
                asked += 1;
            }
        }
        let mut took = client.write_without_waiting(&pending);
        if took == 0 {
            // The socket is full. The poll that finds the other client's
            // `LIST` comes after that, so a core still reading this client
            // reads from it in the same turn, before it answers the `LIST`.
            assert!(!other.list().is_empty(), "the other client's LIST lists the session");
            took = client.write_without_waiting(&pending);
            if took == 0 {
                break true;
            }
        }
        pending.drain(..took);
        written += took;
    };
    assert!(
        stalled,
        "the core took {written} bytes of fetches ({asked} of them) from a client that read none of its answers"
    );
    // Stalled, the client is left alone; another is answered.
    assert!(!other.list().is_empty(), "the other client's LIST lists the session");

    // Read, the client is answered every fetch, in the order sent, and its
    // writes are taken again.
    let mut answered = Vec::new();
    while answered.len() < asked as usize {
        if !pending.is_empty() {
            let took = client.write_without_waiting(&pending);
            pending.drain(..took);
        }
        match client.recv() {
            ToClient::AgentPage(page) => {
                assert_eq!(page.session, id);
                if page.last.is_some() {
                    answered.push(page.req);
                }
            }
            ToClient::Error(error) => panic!("a fetch was refused: {}", error.message),
            _ => {}
        }
    }
    let expected: Vec<_> = (0..asked).map(|n| FIRST + n).collect();
    assert!(answered == expected, "{} fetches answered out of the order sent", answered.len());
    assert!(pending.is_empty(), "every fetch was written");
}

#[test]
fn checkpoints_are_appended_to_the_holders_base_and_adopted_as_one_blob() {
    let token = "token-agent-page-append";
    let (mut dir, mut client) = agent_core("agent-page-append", &[]);
    let (mut script, _) = started(&dir.path, "page-append");
    script.step("expect session/prompt");
    long_reply(&mut script, 16, MESSAGE_BYTES);
    script.step(stop("end_turn")).step("expect session/prompt");
    let second = script.reached();
    let reply = script.gate();
    script
        .step(said("short"))
        .step(stop("end_turn"))
        .step("expect session/prompt");
    let third = script.reached();
    let gate = script.gate();
    script.step(said("third")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", |log| {
        said_all(16)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    // The agent read the second prompt, so the holder has every
    // checkpoint the core queued before its bytes, the first turn's end
    // among them; the client seeing the turn end says nothing of that.
    client.prompt(id, "two").unwrap();
    reaches(&second);

    // The next core knows nothing of what the holder stores, so its first
    // checkpoint is a base of the whole 1 MiB log; the second turn's are
    // far smaller, so they are appended to it.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    reply.open();
    client.transcript_until(id, "has the second turn", |log| {
        says(log).contains(&"agent: short".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    client.prompt(id, "three").unwrap();
    // The agent read the prompt, so the holder has every checkpoint the
    // core queued before its bytes.
    reaches(&third);
    let records = stored_records(&dir, &mut client, id);
    assert_eq!(records.first(), Some(&('B', 0)), "{records:?}");
    assert!(records.len() >= 2, "no segment was appended: {records:?}");
    for (at, record) in records.iter().enumerate().skip(1) {
        assert_eq!(*record, ('S', at as u32), "{records:?}");
    }

    // The base and its segments adopt as the log they were written from.
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    assert!(client.transcript(id).window().is_some(), "a 1 MiB log is paged");
    gate.open();
    client.transcript_until(id, "has the third turn", |log| {
        says(log).contains(&"agent: third".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    let whole = client.fetch_to_start(id);
    assert_contiguous_from_1(&whole);
    let said = says(&whole);
    assert_eq!(said.len(), 1 + 16 + 4, "{said:?}");
    assert_eq!(said[0], "user: one");
    assert!(said[1..17].iter().all(|line| line.starts_with("agent: 0")), "{said:?}");
    assert_eq!(said[17..], ["user: two", "agent: short", "user: three", "agent: third"]);
}
