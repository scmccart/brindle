// OpenSpec change `agents-prompt-context`, tasks 3.1–3.3: a prompt's
// attachments through the core.

use super::*;

/// An agent that takes embedded context in prompts.
const EMBEDS: &str = r#"{"promptCapabilities":{"embeddedContext":true}}"#;

/// A fake agent offering `capabilities` that takes session `s1` and
/// answers one prompt per entry of `answers`, as [`agent_script`]'s.
fn attaching_agent(dir: &TempDir, name: &str, capabilities: &str, answers: &[&str]) -> (PathBuf, PathBuf) {
    let (mut script, record) = initialized(&dir.path, name, capabilities);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    for answer in answers {
        script.step("expect session/prompt").step(said(answer)).step(stop("end_turn"));
    }
    (script.write(), record)
}

/// The parts of each prompt the agent was sent.
fn prompt_parts(record: &Path) -> Vec<Vec<Value>> {
    recorded(record)
        .into_iter()
        .filter(|value| value["method"] == "session/prompt")
        .map(|value| value["params"]["prompt"].as_array().cloned().unwrap_or_default())
        .collect()
}

/// The core's attachments directory, in its `BRINDLE_CACHE_DIR`.
fn attachments_root(dir: &TempDir) -> PathBuf {
    dir.path.join("cache").join("attachments")
}

/// The store directories in `root`, sorted.
fn stores_in(root: &Path) -> Vec<PathBuf> {
    let mut stores: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|entries| entries.filter_map(Result::ok).map(|entry| entry.path()).filter(|path| path.is_dir()).collect())
        .unwrap_or_default();
    stores.sort();
    stores
}

/// The one store the core made.
fn the_store(dir: &TempDir) -> PathBuf {
    match &stores_in(&attachments_root(dir))[..] {
        [store] => store.clone(),
        other => panic!("expected one store, found {other:?}"),
    }
}

/// The attachments of the log's `n`th user entry.
fn user_attachments(log: &Transcript, n: usize) -> Vec<Attachment> {
    log.entries()
        .filter(|(_, entry)| matches!(entry, Entry::User { .. }))
        .nth(n)
        .map(|(_, entry)| entry.attachments().to_vec())
        .unwrap_or_default()
}

fn kept_text(id: u64, name: &str, text: &str) -> Attachment {
    Attachment::Text { id: AttachmentId(id), name: name.into(), bytes: text.len() as u64, at: None }
}

/// A part's URI ends in the store's file for `id`.
fn names_kept(part: &Value, store: &Path, id: u64) -> bool {
    let name = store.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    part["uri"].as_str().or(part["resource"]["uri"].as_str()).is_some_and(|uri| {
        uri.starts_with("file:///") && uri.ends_with(&format!("/{name}/{id}"))
    })
}

#[test]
fn an_attached_text_is_embedded_when_small_and_linked_to_its_kept_file_when_large() {
    let (mut dir, mut client) = agent_core("attach-embed", &[]);
    let (script, record) = attaching_agent(&dir, "embed", EMBEDS, &["read them"]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    let small = "fn main() {}\n";
    // One byte over what is embedded (64 KiB).
    let large = format!("{}\n", "x".repeat(64 * 1024));
    client.attach_text(id, 1, "main.rs", small).unwrap();
    client.attach_text(id, 2, "cargo test", &large).unwrap();
    client.prompt_with(id, "look", vec![text(1), text(2), link("notes.md")]).unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(
        user_attachments(&log, 0),
        [
            kept_text(1, "main.rs", small),
            kept_text(2, "cargo test", &large),
            Attachment::Link { path: "notes.md".into(), name: "notes.md".into(), at: None },
        ]
    );

    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1", "2"]);
    assert_eq!(std::fs::read_to_string(store.join("2")).unwrap(), large);
    let parts = &prompt_parts(&record)[0];
    assert_eq!(parts.len(), 4, "{parts:?}");
    assert_eq!(parts[0], json!({"type": "text", "text": "look"}));
    assert_eq!(parts[1]["type"], "resource");
    assert_eq!(parts[1]["resource"]["mimeType"], "text/plain");
    assert_eq!(parts[1]["resource"]["text"], small);
    assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
    assert_eq!(parts[2]["type"], "resource_link");
    assert_eq!(parts[2]["name"], "cargo test");
    assert!(names_kept(&parts[2], &store, 2), "{}", parts[2]);
    // A link's relative path is the agent's directory's.
    assert_eq!(parts[3]["type"], "resource_link");
    assert!(parts[3]["uri"].as_str().is_some_and(|uri| uri.starts_with("file:///") && uri.ends_with("/notes.md")), "{}", parts[3]);

    // Each reads back, from its attacher and after another attach.
    assert_eq!(client.read_attachment(id, 1).unwrap(), small);
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(user_attachments(&later.transcript(id), 0).len(), 3);
    assert_eq!(later.read_attachment(id, 2).unwrap(), large);
    assert_eq!(later.read_attachment(id, 1).unwrap(), small);
}

#[test]
fn an_agent_without_embedded_context_is_sent_a_link_to_the_kept_text() {
    let (mut dir, mut client) = agent_core("attach-no-embed", &[]);
    let (script, record) = agent_script(&dir, "no-embed", &["ok"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "output", "hello\n").unwrap();
    client.prompt_with(id, "see", vec![text(1)]).unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));
    let store = the_store(&dir);
    let parts = &prompt_parts(&record)[0];
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert_eq!(parts[1]["type"], "resource_link");
    assert_eq!(parts[1]["name"], "output");
    assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
}

#[test]
fn each_attachment_refusal_says_why_and_a_refused_prompt_leaves_no_file() {
    let (mut dir, mut client) = agent_core("attach-refusals", &[]);
    // The agent isn't ready until the test opens the gate.
    let (mut script, record) = initialized(&dir.path, "refusals", "{}");
    script.step("expect session/new");
    let gate = script.gate();
    script
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("ok"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let refusal = |result: Result<(), client::ErrorMessage>| result.unwrap_err().message;

    client.attach_text(id, 1, "a", "one\n").unwrap();
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1"]);
    assert_eq!(
        refusal(client.attach_text(id, 1, "b", "two\n")),
        format!("session {id}: upload 1 is already on this connection")
    );
    let nine = (0..9).map(|n| link(&format!("f{n}"))).collect();
    assert_eq!(
        refusal(client.prompt_with(id, "hi", nine)),
        format!("session {id}: a prompt takes at most 8 attachments, not 9")
    );
    // Refused at its begin, before any byte is sent (`agents-prompt-images`).
    assert_eq!(
        refusal(client.upload_begin(id, 2, client::UploadKind::Text, "big", 5 * 1024 * 1024 + 1)),
        format!("session {id}: the attached text is 5242881 bytes, over the limit of 5242880 (5 MiB)")
    );
    assert_eq!(
        client.read_attachment(id, 3).unwrap_err().message,
        format!("session {id}: the session keeps no attachment 3")
    );
    assert_eq!(files_in(&store), ["1"], "nothing refused was kept");

    // The agent isn't ready, so a first prompt is queued with its upload
    // (`agents-fast-start`); a refused prompt's uploads go, files and all,
    // whatever refused it.
    client.prompt_with(id, "hi", vec![text(1)]).unwrap();
    assert_eq!(files_in(&store), ["1"]);
    client.attach_text(id, 2, "b", "two\n").unwrap();
    assert_eq!(
        refusal(client.prompt_with(id, "again", vec![text(2)])),
        format!("session {id}: a prompt is already queued")
    );
    assert_eq!(files_in(&store), ["1"], "the refused prompt's upload went");
    assert_eq!(
        refusal(client.prompt_with(id, "again", vec![text(2)])),
        format!("session {id}: this connection holds no upload 2")
    );
    client.attach_text(id, 3, "c", "three\n").unwrap();
    assert_eq!(
        refusal(client.prompt_with(id, "again", vec![text(3), text(7)])),
        format!("session {id}: this connection holds no upload 7")
    );
    assert_eq!(files_in(&store), ["1"]);

    gate.open();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    // Ids are never reused: the refused prompts' 2 and 3 stay taken.
    assert_eq!(user_attachments(&log, 0), [kept_text(1, "a", "one\n")]);
    assert_eq!(files_in(&store), ["1"]);
    assert_eq!(prompts(&record), ["hi"]);
}

/// Removes a kept text behind the core's back (read-only on Windows).
fn remove_behind(file: &Path) {
    #[cfg(windows)]
    {
        let mut permissions = std::fs::metadata(file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(file, permissions).unwrap();
    }
    std::fs::remove_file(file).unwrap();
}

/// The marker's keep time in `store`, in seconds since the epoch.
fn marker_of(store: &Path) -> u64 {
    let text = std::fs::read_to_string(store.join("expires")).expect("a marker");
    text.trim().parse().unwrap_or_else(|_| panic!("a marker of {text:?}"))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Task 3.2: a discarded prompt's text goes.
#[test]
fn a_discarded_prompt_leaves_no_kept_text() {
    let (mut dir, mut client) = agent_core("attach-discard", &[]);
    let (script, _, gate) = gated_turn(&dir, "attach-discard", &[stop("end_turn")], 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.attach_text(id, 1, "notes", "queued\n").unwrap();
    client.prompt_with(id, "two", vec![text(1)]).unwrap();
    let log = client.transcript_until(id, "has the prompt waiting", |log| *log.slot() != Slot::Empty);
    assert_eq!(log.slot().attachments(), [kept_text(1, "notes", "queued\n")]);
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1"]);
    client.unqueue(id).unwrap();
    holds(&store, &[]);
    gate.open();
}

/// Task 3.2: an entry the log drops past its 16 MiB takes its text.
#[test]
fn a_trimmed_entry_leaves_no_kept_text() {
    const MESSAGES: usize = 17;
    let (mut dir, mut client) = agent_core("attach-trim", &[]);
    let (mut script, _) = started(&dir.path, "attach-trim");
    let text_of = |n: usize| format!("{n:02}:{}", "x".repeat(1024 * 1024 - 3));
    script.step("expect session/prompt");
    for n in 0..MESSAGES {
        script
            .step(said(&text_of(n)))
            .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}})));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "notes", "trimmed\n").unwrap();
    client.prompt_with(id, "talk", vec![text(1)]).unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert!(says(&log).iter().all(|line| line != "user: talk"), "the user entry was trimmed");
    holds(&the_store(&dir), &[]);
}

/// Task 3.2: what a connection attached and no prompt took goes when it
/// detaches the session or closes.
#[test]
fn untaken_uploads_go_when_their_connection_detaches_or_closes() {
    let (mut dir, mut client) = agent_core("attach-untaken", &[]);
    let (script, _) = agent_script(&dir, "untaken", &[]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "one\n").unwrap();
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1"]);
    client.detach(id);
    holds(&store, &[]);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    later.attach_text(id, 1, "b", "two\n").unwrap();
    assert_eq!(files_in(&store), ["2"]);
    drop(later);
    holds(&store, &[]);
}

/// Task 3.2: a text the store lost is left out of the prompt, with a
/// notice naming it.
#[test]
fn a_text_gone_from_its_store_is_left_out_with_a_notice() {
    let (mut dir, mut client) = agent_core("attach-gone", &[]);
    let (script, record) = attaching_agent(&dir, "gone", EMBEDS, &["without it"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "build log", "lost\n").unwrap();
    remove_behind(&the_store(&dir).join("1"));
    client.prompt_with(id, "look", vec![text(1)]).unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(user_attachments(&log, 0), [kept_text(1, "build log", "lost\n")]);
    let notices = notices(&log);
    assert!(
        notices.iter().any(|notice| notice == "the attached text \"build log\" is no longer kept, so the prompt went without it"),
        "{notices:?}"
    );
    assert_eq!(prompt_parts(&record)[0], [json!({"type": "text", "text": "look"})]);
    let refusal = client.read_attachment(id, 1).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: attachment 1 is no longer kept"));
}

/// Task 3.2: a closed session's store stays with its marker for its keep
/// time; with 0 days it goes with the session.
#[test]
fn a_closed_sessions_store_keeps_its_marker_and_with_0_days_goes() {
    let (mut dir, mut client) = agent_core("attach-close", &[]);
    let (script, _) = agent_script(&dir, "close", &["kept", "gone"]);
    let (kept_id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    // A process of its own: the script serves one session per run
    // (OpenSpec change `agents-shared-process`).
    let zero = client::SpawnAgent { attachments_keep_days: Some(0), alone: true, ..client_agent(&script) };
    let (gone_id, _) = spawned(&mut client, &mut dir, zero);
    for id in [kept_id, gone_id] {
        client.transcript_until(id, "is ready", ready);
    }
    client.attach_text(kept_id, 1, "a", "kept\n").unwrap();
    let kept_store = the_store(&dir);
    // Upload numbers are the connection's, whichever session they're for.
    client.attach_text(gone_id, 2, "b", "gone\n").unwrap();
    let gone_store = stores_in(&attachments_root(&dir))
        .into_iter()
        .find(|store| *store != kept_store)
        .expect("the second session's store");
    for (id, upload) in [(kept_id, 1), (gone_id, 2)] {
        client.prompt_with(id, "hi", vec![text(upload)]).unwrap();
        client.transcript_until(id, "has the turn's end", ended(1));
    }

    let before = unix_now();
    for id in [kept_id, gone_id] {
        client.send(client::ToCore::Close(client::SessionRef { session: id }));
        exit_of(&mut client, id);
    }
    holds(&kept_store, &["1", "expires"]);
    let until = marker_of(&kept_store);
    assert!(
        (before + 14 * 86_400..=unix_now() + 14 * 86_400).contains(&until),
        "kept until {until}, closed at {before}"
    );
    assert!(eventually(TIMEOUT, || !gone_store.exists()), "the 0-day store outlived its session");
}

/// Task 3.2: a core's start sweeps its attachments directory: a store
/// whose marker's time has passed goes, one before it stays, and so does
/// a directory that isn't a store.
#[test]
fn a_core_start_removes_a_store_whose_time_has_passed() {
    let mut dir = TempDir::new("attach-sweep");
    let root = attachments_root(&dir);
    let past = root.join("20200101-0123456789abcdef");
    let future = root.join("20200101-fedcba9876543210");
    let other = root.join("mine");
    for (store, marker) in [(&past, "1000\n"), (&future, "99999999999\n")] {
        std::fs::create_dir_all(store).unwrap();
        std::fs::write(store.join("1"), "text\n").unwrap();
        std::fs::write(store.join("expires"), marker).unwrap();
    }
    std::fs::create_dir_all(&other).unwrap();
    start_core(&dir.path, &[]).unwrap();
    let client = TestClient::hello(&dir.path, "token-attach-sweep");
    dir.track(client.core_pid());
    assert!(eventually(TIMEOUT, || !past.exists()), "the passed store is still there");
    assert_eq!(files_in(&future), ["1", "expires"]);
    assert!(other.exists());
}

/// Task 3.2: a session whose spawn names its attachments directory keeps
/// its text there, not in the cache.
#[test]
fn a_session_with_its_own_attachments_directory_keeps_its_text_there() {
    let (mut dir, mut client) = agent_core("attach-own-dir", &[]);
    let (script, _) = agent_script(&dir, "own-dir", &[]);
    let own = dir.path.join("own");
    let spawn = client::SpawnAgent { attachments_dir: Some(own.display().to_string()), ..client_agent(&script) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "here\n").unwrap();
    let [store] = &stores_in(&own)[..] else {
        panic!("one store in {}: {:?}", own.display(), stores_in(&own));
    };
    assert_eq!(std::fs::read_to_string(store.join("1")).unwrap(), "here\n");
    assert!(stores_in(&attachments_root(&dir)).is_empty());
}

/// Task 3.2: a waiting prompt's text survives a core's kill, and is read
/// again for the prompt the next core sends.
#[test]
fn a_waiting_prompt_keeps_its_attachment_across_a_core_restart() {
    let token = "token-attach-killed";
    let (mut dir, mut client) = agent_core("attach-killed", &[]);
    let (mut script, record) = initialized(&dir.path, "attach-killed", EMBEDS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(ask("perm-1"))
        .step(r#"expect-response "perm-1""#);
    let gate = script.gate();
    script.step(said("first turn")).step(stop("end_turn"));
    let finished = script.reached();
    script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    client.attach_text(id, 1, "notes", "across the kill\n").unwrap();
    client.prompt_with(id, "two", vec![text(1)]).unwrap();
    // The answer's bytes follow the waiting prompt's checkpoint.
    client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
    answered(&record, 1);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        reaches(&finished);
    });
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the second turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(user_attachments(&log, 1), [kept_text(1, "notes", "across the kill\n")]);
    let parts = &prompt_parts(&record)[1];
    assert_eq!(parts[1]["resource"]["text"], "across the kill\n", "{parts:?}");
    assert_eq!(files_in(&the_store(&dir)), ["1"]);
    assert_eq!(client.read_attachment(id, 1).unwrap(), "across the kill\n");
}

/// The connection's upload `upload`, placed at byte `at` of the prompt.
fn text_at(upload: u64, at: u64) -> client::PromptAttachment {
    client::PromptAttachment::Upload { upload, at: Some(at) }
}

/// OpenSpec change `agents-prompt-paste-attachment`, task 3.4: a placed text
/// reaches the agent between the text before it and the text after,
/// embedded or as a link to its file; the entry keeps the place, for a later
/// client too; and a place outside the text is refused, with nothing sent
/// and its upload removed.
#[test]
fn a_placed_text_reaches_the_agent_at_its_place() {
    for (name, capabilities, kind) in [("placed", EMBEDS, "resource"), ("placed-link", "{}", "resource_link")] {
        let (mut dir, mut client) = agent_core(&format!("attach-{name}"), &[]);
        let (script, record) = attaching_agent(&dir, name, capabilities, &["fixed"]);
        let (id, _) = spawned(&mut client, &mut dir, detached(&script));
        client.transcript_until(id, "is ready", ready);
        client.attach_text(id, 1, "pasted text", "1\n2\n").unwrap();
        let store = the_store(&dir);
        let refusal = client.prompt_with(id, "hi", vec![text_at(1, 9)]).unwrap_err();
        assert_eq!(refusal.message, format!("session {id}: an attachment's place 9 isn't in the prompt's text"));
        holds(&store, &[]);
        client.attach_text(id, 2, "pasted text", "1\n2\n").unwrap();
        client.prompt_with(id, "look at  and fix it", vec![text_at(2, 8)]).unwrap();
        let log = client.transcript_until(id, "has the turn's end", ended(1));
        let placed = [kept_text(2, "pasted text", "1\n2\n").placed(Some(8))];
        assert_eq!(user_attachments(&log, 0), placed);

        let prompts = prompt_parts(&record);
        assert_eq!(prompts.len(), 1, "the refused prompt wasn't sent");
        let [before, block, after] = &prompts[0][..] else {
            panic!("not three blocks: {prompts:?}");
        };
        assert_eq!(*before, json!({"type": "text", "text": "look at "}));
        assert_eq!(*after, json!({"type": "text", "text": " and fix it"}));
        assert_eq!(block["type"], kind);
        assert!(names_kept(block, &store, 2), "{block}");

        client.detach(id);
        let mut later = TestClient::hello(&dir.path, "later");
        later.attach_agent(id).unwrap();
        assert_eq!(user_attachments(&later.transcript(id), 0), placed);
    }
}

/// The same task: the places of an entry and of the waiting prompt survive a
/// core's kill, and the next core sends the prompt with its own.
#[test]
fn places_survive_a_core_restart() {
    let token = "token-attach-placed-killed";
    let (mut dir, mut client) = agent_core("attach-placed-killed", &[]);
    let (mut script, record) = initialized(&dir.path, "attach-placed-killed", EMBEDS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(ask("perm-1"))
        .step(r#"expect-response "perm-1""#);
    let gate = script.gate();
    script.step(said("first turn")).step(stop("end_turn"));
    let finished = script.reached();
    script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "pasted text", "one\n").unwrap();
    client.prompt_with(id, "see  first", vec![text_at(1, 4)]).unwrap();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    client.attach_text(id, 2, "pasted text", "two\n").unwrap();
    client.prompt_with(id, "then  please", vec![text_at(2, 5)]).unwrap();
    // The answer's bytes follow the waiting prompt's checkpoint.
    client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
    answered(&record, 1);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        reaches(&finished);
    });
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the second turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(user_attachments(&log, 0), [kept_text(1, "pasted text", "one\n").placed(Some(4))]);
    assert_eq!(user_attachments(&log, 1), [kept_text(2, "pasted text", "two\n").placed(Some(5))]);
    let parts = &prompt_parts(&record)[1];
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert_eq!((&parts[0]["text"], &parts[2]["text"]), (&json!("then "), &json!(" please")));
    assert_eq!(parts[1]["resource"]["text"], "two\n");
}

/// Task 3.2a: an agent's exit leaves its session's texts in place and
/// readable, with 0 days too; a held prompt's text reaches the agent a
/// continue starts; and closing the session then ends its store.
#[test]
fn an_agents_exit_keeps_its_texts_and_a_continue_sends_the_held_one() {
    const CAPABILITIES: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{}},"promptCapabilities":{"embeddedContext":true}}"#;
    let (mut dir, mut client) = agent_core("attach-continue", &[]);
    let (mut script, first) = continuable(&dir.path, "attach-continue", CAPABILITIES);
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step("exit 1");
    let spawn = client::SpawnAgent { attachments_keep_days: Some(0), ..client_agent(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "sent\n").unwrap();
    client.prompt_with(id, "fix it", vec![text(1)]).unwrap();
    client.attach_text(id, 2, "b", "held\n").unwrap();
    client.prompt_with(id, "next", vec![text(2)]).unwrap();
    prompted(&first, &["fix it"]);
    gate.open();
    let log = kept(&mut client, id, "has the agent's exit", agent_exited);
    assert_eq!(*log.slot(), Slot::Held {
        text: "next".into(),
        reason: HoldReason::AgentStopped,
        attachments: vec![kept_text(2, "b", "held\n")],
    });
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1", "2"], "an exit removes nothing");
    assert_eq!(client.read_attachment(id, 1).unwrap(), "sent\n");
    assert_eq!(client.read_attachment(id, 2).unwrap(), "held\n");

    let (mut again, record) = initialized(&dir.path, "attach-continue-again", CAPABILITIES);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("done"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    client.resend(id).unwrap();
    client.transcript_until(id, "has the resent prompt's turn", |log| says(log).contains(&"agent: done".to_owned()));
    let parts = &prompt_parts(&record)[0];
    assert_eq!(parts[0]["text"], "next");
    assert_eq!(parts[1]["resource"]["text"], "held\n", "{parts:?}");

    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(eventually(TIMEOUT, || !store.exists()), "the 0-day store outlived its session");
}

/// Task 3.2a: a prompt refused because the agent needs a login leaves no
/// upload or file behind.
#[test]
fn a_prompt_refused_for_a_login_leaves_no_upload() {
    let (mut dir, mut client) = agent_core("attach-login", &[]);
    let (script, _) = login_at_start(&dir, "attach-login");
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");
    client.attach_text(id, 1, "a", "for later\n").unwrap();
    let store = the_store(&dir);
    let refusal = client.prompt_with(id, "hi", vec![text(1)]).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    assert_eq!(files_in(&store), Vec::<String>::new());
    let refusal = client.prompt_with(id, "hi", vec![text(1)]).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: this connection holds no upload 1"));
}

/// Task 3.2a: a text on an entry an attach left out of its page, and a
/// fetch brought in, can be read.
#[test]
fn a_kept_text_on_a_fetched_entry_can_be_read() {
    let (mut dir, mut client) = agent_core("attach-fetch", &[]);
    let (script, _) = agent_script(&dir, "attach-fetch", &["first", "second"]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "early\n").unwrap();
    client.prompt_with(id, "one", vec![text(1)]).unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", ended(2));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent_paged(id, Some(64)).unwrap();
    let page = later.transcript(id);
    assert!(page.window().is_some(), "the first entries are left out of a 64-byte page");
    assert!(says(&page).iter().all(|line| line != "user: one"), "{:?}", says(&page));
    let whole = later.fetch_to_start(id);
    assert_eq!(user_attachments(&whole, 0), [kept_text(1, "a", "early\n")]);
    assert_eq!(later.read_attachment(id, 1).unwrap(), "early\n");
}

/// Task 3.3: the store's directories are the user's alone, and a kept
/// text can't be written.
#[test]
fn a_kept_text_is_the_users_alone_and_read_only() {
    let (mut dir, mut client) = agent_core("attach-private", &[]);
    let (script, _) = agent_script(&dir, "attach-private", &[]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "secret\n").unwrap();
    let store = the_store(&dir);
    let file = store.join("1");
    assert!(std::fs::metadata(&file).unwrap().permissions().readonly());
    assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err(), "a kept text opens for writing");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&attachments_root(&dir)), 0o700);
        assert_eq!(mode(&store), 0o700);
        assert_eq!(mode(&file), 0o400);
    }
    #[cfg(windows)]
    {
        use brindle_remote_protocol::win::{Dacl, SYSTEM_SID, own_sid};
        let private = |path: &Path| Dacl::of_path(path).unwrap().allows_only(&[&own_sid().unwrap(), SYSTEM_SID]);
        assert!(private(&attachments_root(&dir)));
        assert!(private(&store));
        // A file takes its DACL from its directory by inheritance, and an
        // inherited DACL is never protected: it holds exactly the two
        // entries it inherits, and no other kind.
        let dacl = Dacl::of_path(&file).unwrap();
        let mut found: Vec<&str> = dacl.allowed.iter().map(|ace| ace.sid.as_str()).collect();
        found.sort_unstable();
        let own = own_sid().unwrap();
        let mut wanted = [own.as_str(), SYSTEM_SID];
        wanted.sort_unstable();
        assert!(dacl.others == 0 && found == wanted, "{dacl:?}");
    }
}

/// OpenSpec change `agents-prompt-images`, tasks 3.1 and 3.2: images and
/// large texts uploaded in pieces, sent to the agent, kept and read back.
mod images {
    use super::*;
    use support::fake_agent::{hash, png_bytes, prompt_summaries};

    /// What an agent that takes images offers, embedded texts too.
    const SEES: &str = r#"{"promptCapabilities":{"embeddedContext":true,"image":true}}"#;
    const MIB: usize = 1024 * 1024;

    /// A fake agent offering `capabilities`, its prompts summed up, that
    /// answers `answers` prompts; gives the script, the summaries' file.
    fn summing_agent(dir: &TempDir, name: &str, capabilities: &str, answers: &[&str]) -> (PathBuf, PathBuf) {
        let (mut script, _) = initialized(&dir.path, name, capabilities);
        let summaries = script.record_prompts();
        script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
        for answer in answers {
            script.step("expect session/prompt").step(said(answer)).step(stop("end_turn"));
        }
        (script.write(), summaries)
    }

    fn upload(upload: u64) -> client::PromptAttachment {
        client::PromptAttachment::Upload { upload, at: None }
    }

    fn kept_image(id: u64, name: &str, bytes: usize) -> Attachment {
        Attachment::Image {
            id: AttachmentId(id),
            name: name.into(),
            kind: brindle_transcript::ImageType::Png,
            bytes: bytes as u64,
            at: None,
        }
    }

    /// Task 3.1: a 5 MiB image (the most there may be) goes to an agent
    /// that takes images as image content whose bytes have the same hash,
    /// is kept exactly as sent, and reads back the same a piece at a time.
    #[test]
    fn a_5_mib_image_reaches_the_agent_with_the_same_hash_and_reads_back_in_pieces() {
        let (mut dir, mut client) = agent_core("image-5mib", &[]);
        let (script, summaries) = summing_agent(&dir, "image-5mib", SEES, &["a cat"]);
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
        client.transcript_until(id, "is ready", ready);
        let image = png_bytes(5 * MIB, 1);
        client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
        client.prompt_with(id, "what is this?", vec![upload(1)]).unwrap();
        let log = client.transcript_until(id, "has the turn's end", ended(1));
        assert_eq!(user_attachments(&log, 0), [kept_image(1, "shot.png", image.len())]);
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts[0], json!({"type": "text", "bytes": 13}));
        assert_eq!(
            parts[1],
            json!({"type": "image", "mimeType": "image/png", "bytes": image.len(), "hash": hash(&image)})
        );
        let store = the_store(&dir);
        assert_eq!(std::fs::read(store.join("1")).unwrap(), image, "kept as sent");
        assert!(std::fs::metadata(store.join("1")).unwrap().permissions().readonly());
        let read = client.read_bytes(id, 1).unwrap();
        assert_eq!((read.len(), hash(&read)), (image.len(), hash(&image)));
        // A read from past the end is empty, with the whole length.
        assert_eq!(client.read_piece(id, 1, image.len() as u64).unwrap(), (Vec::new(), image.len() as u64));
    }

    /// Task 3.1: an agent that doesn't take images gets a link to the kept
    /// file, which has the image's hash.
    #[test]
    fn an_agent_without_images_gets_a_link_to_the_kept_image() {
        let (mut dir, mut client) = agent_core("image-link", &[]);
        let (script, summaries) = summing_agent(&dir, "image-link", EMBEDS, &["can't see it"]);
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
        client.transcript_until(id, "is ready", ready);
        let image = png_bytes(300 * 1024, 2);
        client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
        client.prompt_with(id, "look", vec![upload(1)]).unwrap();
        client.transcript_until(id, "has the turn's end", ended(1));
        let store = the_store(&dir);
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts[1]["type"], "resource_link", "{parts:?}");
        assert_eq!(parts[1]["name"], "shot.png");
        assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
        assert_eq!(hash(&std::fs::read(store.join("1")).unwrap()), hash(&image));
    }

    /// Task 3.1: 8 MiB of images in one prompt (a line of about 11 MiB)
    /// reaches an agent that reads its stdin only later, whole.
    #[test]
    fn eight_mib_of_images_reach_a_slow_reading_agent_whole() {
        let (mut dir, mut client) = agent_core("image-8mib", &[]);
        let (mut script, _) = initialized(&dir.path, "image-8mib", SEES);
        let summaries = script.record_prompts();
        script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
        // It reads nothing more until the prompt has gone to its holder.
        let gate = script.gate();
        script.step("expect session/prompt").step(said("two pictures")).step(stop("end_turn"));
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
        client.transcript_until(id, "is ready", ready);
        let (one, two) = (png_bytes(4 * MIB, 3), png_bytes(4 * MIB, 4));
        client.upload(id, 1, client::UploadKind::Png, "one.png", &one).unwrap();
        client.upload(id, 2, client::UploadKind::Png, "two.png", &two).unwrap();
        client.prompt_with(id, "compare", vec![upload(1), upload(2)]).unwrap();
        gate.open();
        client.transcript_until(id, "has the turn's end", ended(1));
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert_eq!((parts[1]["bytes"].clone(), parts[1]["hash"].clone()), (json!(one.len()), json!(hash(&one))));
        assert_eq!((parts[2]["bytes"].clone(), parts[2]["hash"].clone()), (json!(two.len()), json!(hash(&two))));
    }

    /// Task 3.1 (design decision 3): a 3 MiB text, controls and all, is
    /// kept exactly as sent and linked, since it is past what is embedded;
    /// it reads back as sent.
    #[test]
    fn a_3_mib_text_is_kept_exactly_as_sent_and_linked() {
        let (mut dir, mut client) = agent_core("text-3mib", &[]);
        let (script, summaries) = summing_agent(&dir, "text-3mib", EMBEDS, &["read it"]);
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
        client.transcript_until(id, "is ready", ready);
        let line = "\u{1b}[31merror\u{1b}[0m: é\u{7}\n";
        let text = line.repeat(3 * MIB / line.len());
        client.attach_text(id, 1, "cargo test", &text).unwrap();
        client.prompt_with(id, "why?", vec![upload(1)]).unwrap();
        client.transcript_until(id, "has the turn's end", ended(1));
        let store = the_store(&dir);
        assert_eq!(std::fs::read(store.join("1")).unwrap(), text.as_bytes(), "kept as sent, not cleaned");
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts[1]["type"], "resource_link", "{parts:?}");
        assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
        assert_eq!(client.read_attachment(id, 1).unwrap(), text);
    }

    /// Task 3.2: a wrong type, an incomplete upload, a second upload on
    /// one connection and a connection closed mid-upload each leave no
    /// file, and the refusals say why.
    #[test]
    fn a_failed_or_abandoned_upload_leaves_no_file() {
        let (mut dir, mut client) = agent_core("image-failures", &[]);
        let (script, _) = agent_script(&dir, "image-failures", &[]);
        let (id, _) = spawned(&mut client, &mut dir, detached(&script));
        client.transcript_until(id, "is ready", ready);
        let refusal = |result: Result<(), client::ErrorMessage>| result.unwrap_err().message;

        let jpeg = b"\xff\xd8\xff\xe0 not a png at all";
        assert_eq!(
            refusal(client.upload(id, 1, client::UploadKind::Png, "a.png", jpeg)),
            format!("session {id}: upload 1's bytes are a JPEG image, not a PNG")
        );
        let store = the_store(&dir);
        assert_eq!(files_in(&store), Vec::<String>::new());

        client.upload_begin(id, 2, client::UploadKind::Png, "b.png", 64).unwrap();
        client.upload_pieces(id, 2, &png_bytes(20, 5));
        assert_eq!(
            refusal(client.upload_end(id, 2)),
            format!("session {id}: upload 2 is incomplete: 20 of its 64 bytes arrived")
        );
        assert_eq!(files_in(&store), Vec::<String>::new());

        client.upload_begin(id, 3, client::UploadKind::Png, "c.png", 8).unwrap();
        assert_eq!(
            refusal(client.upload_begin(id, 4, client::UploadKind::Png, "d.png", 8)),
            format!("session {id}: upload 3 is still being sent on this connection; one upload goes at a time")
        );
        client.upload_pieces(id, 3, &png_bytes(8, 6));
        client.upload_end(id, 3).unwrap();
        assert_eq!(files_in(&store), ["3"], "ids stay taken: 1 and 2 were refused");

        let text = b"not \xff utf-8";
        assert_eq!(
            refusal(client.upload(id, 5, client::UploadKind::Text, "e.txt", text)),
            format!("session {id}: upload 5 isn't text: its bytes aren't UTF-8")
        );
        assert_eq!(files_in(&store), ["3"]);

        // A connection that goes mid-upload abandons it, and its untaken
        // upload goes with it.
        client.upload_begin(id, 6, client::UploadKind::Png, "f.png", 4 * MIB).unwrap();
        client.upload_pieces(id, 6, &png_bytes(MIB, 7));
        holds(&store, &["3", "5"]);
        drop(client);
        holds(&store, &[]);
    }

    /// Task 3.2 (design decision 10): a waiting prompt keeps its image
    /// across a core's kill, and the next core sends it read again.
    #[test]
    fn a_waiting_prompt_keeps_its_image_across_a_core_restart() {
        let token = "token-image-killed";
        let (mut dir, mut client) = agent_core("image-killed", &[]);
        let (mut script, record) = initialized(&dir.path, "image-killed", SEES);
        let summaries = script.record_prompts();
        script
            .step("expect session/new")
            .step(r#"respond {"sessionId":"s1"}"#)
            .step("expect session/prompt")
            .step(ask("perm-1"))
            .step(r#"expect-response "perm-1""#);
        let gate = script.gate();
        script.step(said("first turn")).step(stop("end_turn"));
        let finished = script.reached();
        script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
        let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
        client.transcript_until(id, "is ready", ready);
        client.prompt(id, "one").unwrap();
        let log = client.transcript_until(id, "waits on the permission", blocked);
        let image = png_bytes(MIB + 7, 8);
        client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
        client.prompt_with(id, "two", vec![upload(1)]).unwrap();
        client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
        answered(&record, 1);

        let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
            gate.open();
            reaches(&finished);
        });
        client.reconnect_replay();
        let log = client.transcript_until(id, "has the second turn's end", |log| {
            says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
        });
        assert_eq!(user_attachments(&log, 1), [kept_image(1, "shot.png", image.len())]);
        let parts = &prompt_summaries(&summaries)[1];
        assert_eq!(parts[1]["hash"], json!(hash(&image)), "{parts:?}");
        assert_eq!(files_in(&the_store(&dir)), ["1"]);
    }

    /// Task 3.2 (design decision 10): an upload in flight when the core is
    /// killed leaves nothing once the next core has adopted the session.
    #[test]
    fn an_upload_in_flight_at_a_core_restart_leaves_nothing_after_adoption() {
        let token = "token-image-in-flight";
        let (mut dir, mut client) = agent_core("image-in-flight", &[]);
        let (script, _) = agent_script(&dir, "image-in-flight", &[]);
        let (id, _) = spawned(&mut client, &mut dir, detached(&script));
        client.transcript_until(id, "is ready", ready);
        client.upload_begin(id, 1, client::UploadKind::Png, "shot.png", 2 * MIB).unwrap();
        client.upload_pieces(id, 1, &png_bytes(MIB, 9));
        let store = the_store(&dir);
        holds(&store, &["1"]);
        let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
        client.reconnect_replay();
        holds(&store, &[]);
        // The connection that returned uploads again.
        client.attach_text(id, 1, "notes", "after\n").unwrap();
        assert_eq!(files_in(&store).len(), 1, "{:?}", files_in(&store));
    }
}
