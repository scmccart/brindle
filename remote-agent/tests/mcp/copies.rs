// The copies of the files an agent sent, through a real core and a real
// holder (OpenSpec change `agents-sent-files`, tasks 2.2, 2.3 and 2.5).

use brindle_transcript::{NotKept, SentCopy, SentFile, SentId};
use support::fake_agent::{MANAGES, MANAGES_AIR, cursor_after, declaring, said_as};

use super::files::{as_claude, own_call};
use super::*;

const MIB: u64 = 1024 * 1024;

/// The first bytes of a PNG of `width` by `height` pixels.
fn png(width: u32, height: u32) -> Vec<u8> {
    [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &width.to_be_bytes(), &height.to_be_bytes()].concat()
}

/// `len` bytes that differ from place to place, after a PNG's first ones.
fn picture(len: usize) -> Vec<u8> {
    let mut bytes = png(640, 480);
    bytes.extend((bytes.len()..len).map(|n| (n / 3 + n / 1_021) as u8));
    bytes
}

/// The file `name` in the directory, `len` long, with `head` first. Where
/// the file system can, the rest takes no room.
fn sized(dir: &TempDir, name: &str, head: &[u8], len: u64) -> String {
    let path = dir.file(name, head);
    fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(len).unwrap();
    path
}

/// The directories in the core's attachments directory that hold sent
/// files: their marker names the core.
fn sent_stores(dir: &Path) -> Vec<PathBuf> {
    let listed = fs::read_dir(dir.join("cache").join("attachments"));
    let mut stores: Vec<PathBuf> = listed.map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default();
    stores.retain(|store| fs::read_to_string(store.join("expires")).is_ok_and(|marker| marker.starts_with("0 ")));
    stores.sort();
    stores
}

#[track_caller]
pub fn the_store(dir: &TempDir) -> PathBuf {
    match &sent_stores(&dir.path)[..] {
        [store] => store.clone(),
        other => panic!("not one store: {other:?}"),
    }
}

/// What `store` keeps, but for its marker.
pub fn names(store: &Path) -> Vec<String> {
    let listed = fs::read_dir(store).map(|entries| entries.flatten().collect::<Vec<_>>()).unwrap_or_default();
    let mut names: Vec<String> = listed.iter().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.retain(|name| name != "expires");
    names.sort();
    names
}

/// Waits until `store` keeps `want` and nothing else.
#[track_caller]
fn keeps(store: &Path, want: &[&str]) {
    let kept = eventually(TIMEOUT, || names(store) == want);
    assert!(kept, "{:?}, not {want:?}", names(store));
}

/// The number `file` is kept under.
#[track_caller]
fn number(file: &SentFile) -> u64 {
    let Some((_, SentId(id))) = file.kept() else {
        panic!("not kept: {file:?}");
    };
    id
}

fn copy(file: &SentFile) -> &SentCopy {
    match &file.state {
        SentState::There { copy, .. } => copy,
        SentState::NotShown { why } => panic!("{} isn't shown: {why:?}", file.name),
    }
}

/// Whether it was refused as a copy that is no longer kept.
#[track_caller]
fn is_no_longer_kept(client: &mut TestClient, session: SessionId, id: u64) {
    let refused = client.read_sent(session, id).unwrap_err().message;
    assert_eq!(refused, format!("session {session}: sent file {id} is no longer kept"));
}

/// A core whose copies of the files in the second folder wait after their
/// first piece until the first path exists; none when the build has no such
/// switch.
fn gated(tag: &str) -> Option<(TempDir, TestClient, PathBuf, PathBuf)> {
    let mut dir = TempDir::new(tag);
    let (gate, held) = (dir.path.join("gate"), dir.path.join("gate.copying"));
    fs::create_dir(&held).unwrap();
    start_core(&dir.path, &[("BRINDLE_TEST_LOOK_GATE", gate.to_str().unwrap())]).unwrap();
    let client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    (!skip_without_switch("BRINDLE_TEST_LOOK_GATE")).then_some((dir, client, gate, held))
}

/// The specs' "The original changes", "Across a core restart", "From a
/// remote" (its pieces), and "The agent isn't given the copies".
#[test]
fn a_sent_file_is_kept_as_it_was_and_reads_back() {
    let (mut dir, mut client) = agent_core("sent-kept", &[]);
    let (mut script, record) = initialized(&dir.path, "zone", r#"{"sessionCapabilities":{"additionalDirectories":{}}}"#);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    script.step("expect session/prompt").step(stop("end_turn"));
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let mut mcp = server_named(&record, 0).start();

    let bytes = picture(3 * MIB as usize + 5);
    let (chart, report) = (dir.file("chart.png", &bytes), dir.file("report.pdf", b"%PDF-1.7"));
    assert_eq!(mcp.sent(&[&chart, &report]), ("Shown: chart.png\nShown: report.pdf".into(), false));
    fs::write(&chart, "another").unwrap();
    fs::remove_file(&report).unwrap();
    let log = client.transcript_until(id, "has the files", sent_entries(1));
    let files = sent(&log).remove(0).1;
    let SentCopy::Kept { picture: Some(drawn), .. } = copy(&files[0]) else {
        panic!("{files:?}");
    };
    assert_eq!((drawn.kind().name(), drawn.width(), drawn.height()), ("png", 640, 480));
    assert!(matches!(copy(&files[1]), SentCopy::Kept { picture: None, .. }), "{files:?}");

    let store = the_store(&dir);
    assert_eq!(files[0].kept().unwrap().0.as_str(), store.file_name().unwrap().to_str().unwrap());
    assert_eq!(names(&store), ["1", "2"], "named by the server");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&store), mode(&store.join("1"))), (0o700, 0o400));
    }
    let mut client = {
        assert!(client.read_sent(id, 1).unwrap() == bytes);
        let mut next = restarted(&mut dir, &mut client);
        next.reconnect_replay();
        next
    };
    assert!(client.read_sent(id, 1).unwrap() == bytes, "from the next core");
    assert_eq!(client.read_sent(id, 2).unwrap(), b"%PDF-1.7");
    assert_eq!(client.read_piece_of(client::KeptStore::Sent, id, 2, 8).unwrap(), (vec![], 8), "past its end");
    // Neither its attachments' number nor one that was never given.
    assert!(client.read_bytes(id, 1).is_err());
    for other in [0, 3, u64::MAX] {
        is_no_longer_kept(&mut client, id, other);
    }

    // The agent is told of its attachments' directory, and not of this one.
    client.prompt(id, "thanks").unwrap();
    client.transcript_until(id, "is done", |log| matches!(log.turn(), TurnState::Ended { .. }));
    assert!(news(&record)[0]["params"]["additionalDirectories"][0].is_string());
    let name = store.file_name().unwrap().to_str().unwrap();
    let said = recorded(&record);
    assert!(said.len() >= 3 && said.iter().all(|message| !message.to_string().contains(name)));
}

/// The spec's "Which sent files are images", "Too large", and "An image over
/// the limit".
#[test]
fn what_a_file_is_and_why_it_isnt_a_picture() {
    let (mut dir, mut client) = agent_core("sent-what", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    let paths = [
        sized(&dir, "map.png", &png(640, 480), 80 * MIB),
        dir.file("huge.png", &png(60_000, 60_000)),
        dir.file("cut.png", &png(640, 480)[..20]),
        sized(&dir, "disk.img", b"", if cfg!(unix) { 2048 * MIB } else { 51 * MIB }),
        dir.file("photo.png", b"#!/bin/sh\necho hello\n"),
        dir.file("diagram.svg", b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>"),
        dir.file("empty.png", b""),
    ];
    let told = "Shown: map.png (as a link: over 50 MiB)\n\
        Shown: huge.png (as a link: over 50 megapixels)\n\
        Shown: cut.png (as a link: its dimensions can't be read)\n\
        Shown: disk.img\nShown: photo.png\nShown: diagram.svg\nShown: empty.png";
    assert_eq!(mcp.sent(&paths.each_ref().map(String::as_str)), (told.into(), false));
    let log = client.transcript_until(id, "has the files", sent_entries(1));
    let files = sent(&log).remove(0).1;
    for large in [0, 3] {
        assert_eq!(*copy(&files[large]), SentCopy::NotKept { why: NotKept::TooLarge });
    }
    for file in [1, 2, 4, 5, 6] {
        assert!(matches!(copy(&files[file]), SentCopy::Kept { picture: None, .. }), "{:?}", files[file]);
        let kept = client.read_sent(id, number(&files[file])).unwrap();
        assert!(kept == fs::read(&paths[file]).unwrap(), "{}", files[file].name);
    }
    assert_eq!(names(&the_store(&dir)).len(), 5, "nothing of the large ones");
    // An image that is no picture alone is still shown.
    assert_eq!(mcp.sent(&[&paths[0]]), ("Shown: map.png (as a link: over 50 MiB)".into(), false));
}

/// The spec's "A hostile name", in a directory whose name is one too.
#[cfg(unix)]
#[test]
fn a_hostile_name_names_nothing_of_the_copy() {
    let (mut dir, mut client) = agent_core("sent-hostile", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    fs::create_dir(dir.path.join("-rf $(id)")).unwrap();
    let path = dir.file("-rf $(id)/..\\..\\evil.png", b"evil");
    let before = names(&dir.path);
    let mut mcp = server.start();
    assert_eq!(mcp.sent(&[&path]), ("Shown: evil.png".into(), false));
    client.transcript_until(id, "has the file", sent_entries(1));
    assert_eq!(names(&the_store(&dir)), ["1"]);
    let made: Vec<String> = names(&dir.path).into_iter().filter(|name| !before.contains(name)).collect();
    assert!(made.iter().all(|name| name == "cache"), "written elsewhere: {made:?}");
}

/// The spec's "Making room", "No longer kept", and "Attachments keep their
/// room", with the room really full.
#[test]
fn a_full_store_makes_room_by_its_oldest_copies() {
    let (mut dir, mut client) = agent_core("sent-room", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    let large = sized(&dir, "large.bin", b"", 50 * MIB);
    for _ in 0..5 {
        assert_eq!(mcp.sent(&[&large]), ("Shown: large.bin".into(), false));
    }
    let store = the_store(&dir);
    assert_eq!(names(&store), ["1", "2", "3", "4", "5"]);
    let new = dir.file("new.png", &picture(20 * MIB as usize));
    assert_eq!(mcp.sent(&[&new]), ("Shown: new.png".into(), false));
    let log = client.transcript_until(id, "has them all", sent_entries(6));
    assert_eq!(names(&store), ["2", "3", "4", "5", "6"]);
    // Its entry says what was true when it was made; a read says what is.
    assert_eq!(number(&sent(&log)[0].1[0]), 1);
    is_no_longer_kept(&mut client, id, 1);
    let (first, total) = client.read_piece_of(client::KeptStore::Sent, id, 6, 0).unwrap();
    assert!(total == 20 * MIB && first[..] == picture(first.len())[..]);
    // Another session has room of its own, and so have attachments.
    client.attach_text(id, 1, "notes", &"n".repeat(MIB as usize)).unwrap();
    let (other, server) = zone_named(&mut dir, &mut client, "other");
    assert_eq!(server.start().sent(&[&large]), ("Shown: large.bin".into(), false));
    client.transcript_until(other, "has its file", sent_entries(1));
    assert_eq!(client.read_piece_of(client::KeptStore::Sent, other, 1, 0).unwrap().1, 50 * MIB);
    assert_eq!(names(&store), ["2", "3", "4", "5", "6"]);
}

/// The spec's "A file that grows while it is copied", and one whose path
/// another file takes: what was looked at is what is copied.
#[test]
fn a_file_that_changes_during_the_copy_keeps_what_was_looked_at() {
    let Some((mut dir, mut client, gate, held)) = gated("sent-grows") else {
        return;
    };
    let (id, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    let bytes = picture(MIB as usize + 77);
    let path = held.join("a.png");
    fs::write(&path, &bytes).unwrap();
    let call = mcp.send_files(&[path.to_str().unwrap()], None);
    until("the copy has begun", TIMEOUT, || sent_stores(&dir.path).first().map(|store| names(store)).filter(|names| names == &["1.part"]));
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut file, &bytes).unwrap();
    drop(file);
    fs::rename(&path, held.join("moved.png")).unwrap();
    fs::write(&path, "another").unwrap();
    fs::write(&gate, "").unwrap();
    assert_eq!(mcp.told(call), ("Shown: a.png".into(), false));
    let log = client.transcript_until(id, "has the file", sent_entries(1));
    assert!(client.read_sent(id, number(&sent(&log)[0].1[0])).unwrap() == bytes);
}

/// The spec's "The session ends", also in the middle of a copy: the sent
/// files go, whatever the keep time, and the attachments stay.
#[test]
fn a_closed_session_leaves_no_sent_file() {
    let Some((mut dir, mut client, gate, held)) = gated("sent-close") else {
        return;
    };
    let (id, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    let file = dir.file("a.png", b"x");
    client.attach_text(id, 1, "notes", "kept\n").unwrap();
    assert!(!mcp.sent(&[&file]).1);
    let store = the_store(&dir);
    let slow = held.join("b.png");
    fs::write(&slow, picture(2 * MIB as usize)).unwrap();
    let call = mcp.send_files(&[slow.to_str().unwrap()], None);
    keeps(&store, &["1", "2.part"]);
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    client.exit_code(id);
    assert_eq!(mcp.told(call), (OVER.into(), true));
    // Its thread still writes there.
    assert!(store.exists());
    fs::write(&gate, "").unwrap();
    assert!(eventually(TIMEOUT, || !store.exists()), "{:?}", names(&store));
    let left: Vec<PathBuf> =
        fs::read_dir(dir.path.join("cache").join("attachments")).unwrap().flatten().map(|entry| entry.path()).collect();
    assert_eq!(left.len(), 1, "its attachments' store: {left:?}");
    assert!(fs::read_to_string(left[0].join("expires")).unwrap().trim().parse::<u64>().unwrap() > 0);
}

/// A stop ends every session, and their sent files with them, though no core
/// is left to sweep.
#[test]
fn a_stop_leaves_no_sent_file() {
    let (mut dir, mut client) = agent_core("sent-stop", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    assert!(!server.start().sent(&[&file]).1);
    let store = the_store(&dir);
    assert!(cli(&dir.path, &["stop"]).status.success());
    assert!(gone(client.core_pid()));
    assert!(!store.exists());
}

/// Decision 4: a clear takes the copies its entries named, and the session
/// goes on in the same store with new numbers.
#[test]
fn a_clear_takes_the_copies() {
    let (mut dir, mut client) = agent_core("sent-clear", &[]);
    let (mut script, record) = started(&dir.path, "zone");
    script.step("expect session/new").step(r#"respond {"sessionId":"s2"}"#);
    let script = script.write();
    let (id, pid) = client.spawn_agent(with_tools(&script));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let file = dir.file("a.png", b"x");
    assert!(!server_named(&record, 0).start().sent(&[&file, &file]).1);
    let store = the_store(&dir);
    keeps(&store, &["1", "2"]);
    client.clear(id, &script).unwrap();
    client.transcript_until(id, "is cleared", |log| log.conversation().is_some_and(|held| held.id == "s2"));
    keeps(&store, &[]);
    is_no_longer_kept(&mut client, id, 1);
    assert!(!server_named(&record, 1).start().sent(&[&file]).1);
    client.transcript_until(id, "has the new file", sent_entries(1));
    assert_eq!((the_store(&dir), names(&store)), (store.clone(), vec!["3".to_owned()]));
}

/// The spec's "Rewound": the copies of what was cut go, and no other.
#[test]
fn a_rewind_takes_the_copies_of_what_it_cuts() {
    let (mut dir, mut client) = agent_core("sent-rewind", &[]);
    let (mut script, record) = declaring(&dir.path, "zone", MANAGES, MANAGES_AIR);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said_as("m1", "One"))
        .step(cursor_after("e1", "m1", false))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(cursor_after("c2", "m1", true))
        .step(said_as("m2", "Two"))
        .step(stop("end_turn"))
        .step("expect _session/rewind")
        .step(r#"respond {"rewound":true}"#);
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let mut mcp = server_named(&record, 0).start();
    let file = dir.file("a.png", b"x");
    let turns = |count: usize| {
        move |log: &Transcript| {
            let users = log.entries().filter(|(_, entry)| matches!(entry, Entry::User { .. })).count();
            users == count && matches!(log.turn(), TurnState::Ended { .. })
        }
    };
    for (n, text) in ["one", "two"].into_iter().enumerate() {
        client.prompt(id, text).unwrap();
        client.transcript_until(id, "has the turn", turns(n + 1));
        assert!(!mcp.sent(&[&file]).1);
    }
    let log = client.transcript_until(id, "has both files", sent_entries(2));
    let store = the_store(&dir);
    keeps(&store, &["1", "2"]);
    let two = log.entries().find(|(_, entry)| matches!(entry, Entry::User { text, .. } if text == "two")).unwrap().0;
    client.rewind(id, two.0).unwrap();
    keeps(&store, &["1"]);
    assert_eq!(client.read_sent(id, 1).unwrap(), b"x");
    is_no_longer_kept(&mut client, id, 2);
}

/// Decision 4: an entry trimmed from the log takes its copies with it.
#[test]
fn a_trimmed_entry_takes_its_copies() {
    let (mut dir, mut client) = agent_core("sent-trim", &[]);
    let (mut script, record) = started(&dir.path, "zone");
    script.step("expect session/prompt");
    for n in 0..17 {
        let text = format!("{n:02}:{}", "x".repeat(MIB as usize - 3));
        let next = json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}});
        script.step(said(&text)).step(update(next));
    }
    script.step(stop("end_turn"));
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let mut mcp = server_named(&record, 0).start();
    let file = dir.file("a.png", b"x");
    assert!(!mcp.sent(&[&file]).1);
    let store = the_store(&dir);
    client.prompt(id, "talk").unwrap();
    let log = client.transcript_until(id, "has the turn's end", |log| matches!(log.turn(), TurnState::Ended { .. }));
    assert_eq!(sent(&log).len(), 0, "the entry was trimmed");
    keeps(&store, &[]);
    assert!(!mcp.sent(&[&file]).1);
    keeps(&store, &["2"]);
}

/// The spec's "Another session's file", and what the agent may have put in
/// the place of a copy, since it runs as the same user: nothing but a file's
/// bytes comes out, and the core waits for none of it.
#[test]
fn only_a_copy_that_the_sessions_own_log_names_is_read() {
    let (mut dir, mut client) = agent_core("sent-reads", &[]);
    let (first, server) = zone_named(&mut dir, &mut client, "first");
    let (a, b) = (dir.file("a.txt", b"first's"), dir.file("b.txt", b"secret"));
    assert!(!server.start().sent(&[&a, &b]).1);
    client.transcript_until(first, "has its files", sent_entries(1));
    let store = the_store(&dir);
    let (second, server) = zone_named(&mut dir, &mut client, "second");
    assert!(!server.start().sent(&[&b]).1);
    client.transcript_until(second, "has its file", sent_entries(1));
    assert_eq!(client.read_sent(first, 2).unwrap(), b"secret");
    is_no_longer_kept(&mut client, second, 2);
    assert_eq!(client.read_sent(second, 1).unwrap(), b"secret", "its own of that number");
    // A file in the store that no entry names, its marker's too.
    fs::write(store.join("9"), "planted").unwrap();
    is_no_longer_kept(&mut client, first, 9);
    // One that isn't attached reads nothing.
    let mut stranger = TestClient::hello(&dir.path, "b");
    assert!(stranger.read_sent(first, 1).is_err());

    #[cfg(unix)]
    {
        let copy = store.join("1");
        fs::remove_file(&copy).unwrap();
        assert!(Command::new("mkfifo").arg(&copy).status().unwrap().success());
        is_no_longer_kept(&mut client, first, 1);
        fs::remove_file(&copy).unwrap();
        std::os::unix::fs::symlink(&b, &copy).unwrap();
        is_no_longer_kept(&mut client, first, 1);
        fs::remove_file(&copy).unwrap();
        fs::File::create(&copy).unwrap().set_len(1 << 40).unwrap();
        is_no_longer_kept(&mut client, first, 1);
    }
}

/// The spec's "After a reboot", and "Two terminal servers and one
/// directory".
#[test]
fn what_a_dead_core_left_goes_and_a_live_ones_stays() {
    let (mut dir, mut client) = agent_core("sent-left", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    assert!(!server.start().sent(&[&file]).1);
    let store = the_store(&dir);

    // Another core that keeps its attachments in the same place.
    let cache = dir.path.join("cache");
    let mut other = TempDir::new("sent-other");
    start_core(&other.path, &[("BRINDLE_CACHE_DIR", cache.to_str().unwrap())]).unwrap();
    let mut theirs = TestClient::hello(&other.path, "a");
    other.track(theirs.core_pid());
    let (_, their_server) = zone(&mut other, &mut theirs);
    assert!(!their_server.start().sent(&[&file]).1);
    let stores = sent_stores(&dir.path);
    assert_eq!(stores.len(), 2, "its start and its session's swept neither: {stores:?}");

    // The host goes down with the first one's session, and comes back.
    let core = client.core_pid();
    let holders: Vec<Process> = client.list().iter().filter_map(|session| identify(parent(session.pid)?)).collect();
    kill(core);
    holders.into_iter().for_each(kill_server);
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "b");
    dir.track(client.core_pid());
    assert!(client.list().is_empty(), "no session is left");
    assert!(eventually(TIMEOUT, || !store.exists()), "its core is back, and knows no session of it");
    let left: Vec<PathBuf> = stores.into_iter().filter(|left| *left != store).collect();
    assert_eq!(sent_stores(&dir.path), left);
    assert_eq!(names(&left[0]), ["1"]);
}

/// A core killed in the middle of a copy: the next one is sent the call
/// again, shows the file once, and nothing half written is left.
#[test]
fn a_core_killed_during_a_copy_leaves_nothing_half_written() {
    let Some((mut dir, mut client, gate, held)) = gated("sent-killed") else {
        return;
    };
    let (id, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    let before = dir.file("before.png", b"x");
    assert!(!mcp.sent(&[&before]).1);
    let bytes = picture(2 * MIB as usize);
    let path = held.join("a.png");
    fs::write(&path, &bytes).unwrap();
    let call = mcp.send_files(&[before.as_str(), path.to_str().unwrap()], None);
    let store = the_store(&dir);
    keeps(&store, &["1", "2", "3.part"]);
    kill(client.core_pid());
    assert!(client.closes());
    fs::write(&gate, "").unwrap();
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    client.reconnect_replay();
    assert_eq!(mcp.told(call), ("Shown: before.png\nShown: a.png".into(), false));
    let log = client.transcript_until(id, "has both sends", sent_entries(2));
    let files = sent(&log).remove(1).1;
    assert!(client.read_sent(id, number(&files[1])).unwrap() == bytes);
    assert_eq!(names(&store).len(), 3, "{:?}", names(&store));
}

/// A disk that takes no more, as a limit on how large a file may get plays
/// it: the file is shown without a copy, and the next one that fits is kept.
#[cfg(target_os = "linux")]
#[test]
fn a_copy_the_disk_doesnt_take_fails_alone() {
    let mut dir = TempDir::new("sent-disk");
    let program = dir.path.join("limited");
    let limited = format!("#!/bin/sh\ntrap '' XFSZ\nulimit -f 4096\nexec '{BIN}' \"$@\"\n");
    fs::write(&program, limited).unwrap();
    std::os::unix::fs::PermissionsExt::set_mode(&mut fs::metadata(&program).unwrap().permissions(), 0o700);
    fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    retry_busy_exec(|| start(&program, "serve", &dir.path, &[("BRINDLE_TEST_HOLDER_CORE_ARGS", "--version")])).unwrap();
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    let (id, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    // `ulimit -f` counts 512 bytes or a KiB, by the shell.
    let (large, small) = (dir.file("large.png", &picture(6 * MIB as usize)), dir.file("small.png", &picture(MIB as usize)));
    let told = "Shown: large.png (as a link: it couldn't be copied)\nShown: small.png";
    assert_eq!(mcp.sent(&[&large, &small]), (told.into(), false));
    let log = client.transcript_until(id, "has the files", sent_entries(1));
    let files = sent(&log).remove(0).1;
    assert_eq!(*copy(&files[0]), SentCopy::NotKept { why: NotKept::Failed });
    assert!(client.read_sent(id, number(&files[1])).unwrap() == picture(MIB as usize));
    assert_eq!(names(&the_store(&dir)), ["2"]);
    let log = core_messages(&dir).join("\n");
    assert!(log.contains("a file an agent sent isn't kept") && !log.contains("large.png"), "{log}");
}

/// The spec's "Loaded again": the files are copied as they are then, once
/// the load is over, the newest send first.
#[test]
fn a_conversation_loaded_again_keeps_its_files_again() {
    let (mut dir, mut client) = agent_core("sent-again", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    let (mut script, _) = as_claude(&dir.path, "again");
    script.step("expect session/load");
    for (n, name) in ["old.png", "new.png"].into_iter().enumerate() {
        dir.file(name, name.as_bytes());
        let call = own_call(&server.name, &json!({"files": [name, name]})).replace("\"c1\"", &format!("\"c{n}\""));
        let end = json!({"sessionUpdate": "tool_call_update", "toolCallId": format!("c{n}"), "status": "completed"});
        script.step(call).step(update(end));
    }
    let gate = script.gate();
    script.step("respond {}");
    let spawn = with_tools(&script.write());
    let conversation = client::AgentConversation { id: "s1".into(), cwd: spawn.cwd.clone().unwrap(), kept: Vec::new() };
    let (id, pid) = client.spawn_agent(client::SpawnAgent { conversation: Some(conversation), ..spawn });
    dir.track(pid);
    let entries = |log: &Transcript| log.entries().filter(|(_, entry)| matches!(entry, Entry::Sent { .. })).count();
    let log = client.transcript_until(id, "has the sends", |log| entries(log) == 2);
    assert_eq!(sent(&log).len(), 0, "not looked at while it may still get newer ones");
    gate.open();
    let log = client.transcript_until(id, "has its files", sent_entries(2));
    let files: Vec<SentFile> = sent(&log).into_iter().flat_map(|(_, files)| files).collect();
    // Numbered from the oldest, whichever was copied first.
    assert_eq!(files.iter().map(number).collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(client.read_sent(id, 1).unwrap(), b"old.png");
    assert_eq!(client.read_sent(id, 4).unwrap(), b"new.png");
}
