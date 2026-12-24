// What a tool's connection to the core can do, whatever it says and in
// whatever order (OpenSpec change `agents-mcp-server`, task 4.3). Any
// program of the user's can be at the other end.

use brindle_remote_protocol::tools::{FileAnswer, ToolSent};

use super::*;

/// Every message a client has sent in a recorded transcript of the client
/// protocol, as its fixtures pin them: every message there is
/// (`every_message_variant_and_form_appears_in_a_transcript`).
fn every_client_message() -> Vec<Frame> {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../remote-protocol/tests/fixtures");
    let mut frames: Vec<Frame> = Vec::new();
    for entry in fs::read_dir(&fixtures).unwrap().flatten() {
        if !entry.file_name().to_string_lossy().starts_with("client-") {
            continue;
        }
        for line in fs::read_to_string(entry.path()).unwrap().lines() {
            let Some(frame) = line.strip_prefix("client ") else {
                continue;
            };
            let parts: Vec<&str> = frame.split(' ').collect();
            let hex = parts.get(2).copied().unwrap_or_default();
            let payload = (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect();
            let frame = Frame::new(u8::from_str_radix(parts[0], 16).unwrap(), payload).unwrap();
            if !frames.contains(&frame) {
                frames.push(frame);
            }
        }
    }
    let kinds: std::collections::BTreeSet<u8> = frames.iter().map(|frame| frame.msg_type).collect();
    assert!(kinds.len() > 30, "{} kinds of message", kinds.len());
    // One of each kind and session is as good as all.
    let mut seen = std::collections::HashMap::<u8, usize>::new();
    frames.retain(|frame| {
        let count = seen.entry(frame.msg_type).or_default();
        *count += 1;
        *count <= 2
    });
    frames
}

const NOTHING_ELSE: &str = "a tool's connection takes the files of one call and nothing else";

/// The spec's "Not a client": with the right token, each message a client
/// can send is refused, a hello first, and nothing it asks happens.
#[test]
fn a_tools_connection_is_refused_everything_a_client_may_ask() {
    let (mut dir, mut client) = agent_core("mcp-not-client", &[]);
    let (mut script, record) = started(&dir.path, "zone");
    script.step("expect session/prompt").step(ask("p1")).step(r#"expect-response "p1""#).step(stop("end_turn"));
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    assert_eq!(id, 1, "the session the recorded messages name");
    client.transcript_until(id, "is ready", ready);
    let server = server_named(&record, 0);
    client.prompt(id, "write").unwrap();
    let before = client.transcript_until(id, "waits on the permission", |log| *log.turn() == TurnState::Blocked);
    let listed = client.list();
    let core = client.core_pid();

    for frame in every_client_message() {
        let mut tool = Tool::welcomed(&server.endpoint, &server.token);
        tool.send_frame(&frame);
        assert_eq!(tool.refused(), NOTHING_ELSE, "message {:#x}", frame.msg_type);
    }
    // A second hello, and what doesn't read.
    let mut tool = Tool::welcomed(&server.endpoint, &server.token);
    tool.send(&mcp::hello(&server.token, 1, 1));
    assert_eq!(tool.refused(), NOTHING_ELSE);
    let mut tool = Tool::welcomed(&server.endpoint, &server.token);
    tool.send_frame(&Frame::new(0xE2, br#"{"call":1,"files":["/p/secret.png"],"caption":7}"#.to_vec()).unwrap());
    assert_eq!(tool.refused(), "bad TOOL_SEND", "the message's name, and nothing that was in it");

    // Behind a call that is taken, a client's messages do nothing either.
    let file = dir.file("a.png", b"x");
    let mut tool = Tool::welcomed(&server.endpoint, &server.token);
    tool.send_call(7, &[&file]);
    for frame in every_client_message() {
        let mut bytes = Vec::new();
        frame.write_to(&mut bytes).unwrap();
        // The core may have closed it already.
        if !tool.write(&bytes) {
            break;
        }
    }
    let log = client.transcript_until(id, "has the call's file", sent_entries(1));

    // One session, still the client's, waiting on its permission, asked
    // nothing, on the same core.
    assert_eq!(*log.turn(), TurnState::Blocked);
    let entries = |log: &Transcript| log.entries().filter(|(_, entry)| !matches!(entry, Entry::Sent { .. })).count();
    assert_eq!(entries(&log), entries(&before));
    assert_eq!(client.list(), listed);
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt"]);
    assert!(responses(&record).is_empty(), "nobody answered the agent");
    assert_eq!(TestClient::hello(&dir.path, "b").core_pid(), core);
}

/// The other way round: a client's connection can't send files.
#[test]
fn a_clients_connection_isnt_a_tools() {
    let (mut dir, mut client) = agent_core("mcp-client", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    let send = ToolToCore::Send(ToolSend::new(1, vec![file], None).unwrap());
    for message in [mcp::hello(&server.token, 1, 1), send] {
        client.send_frame(&message.encode().unwrap());
        let ToClient::Error(error) = client.recv() else {
            panic!("refused");
        };
        assert!(!error.message.contains(&server.token), "{}", error.message);
    }
    client.list();
    assert_eq!(sent(&client.transcript(id)).len(), 0);
}

/// Every type of frame there can be, as the first one and after the hello:
/// a client's hello alone makes a client.
#[test]
fn no_type_of_frame_gives_a_connection_more() {
    let (mut dir, mut client) = agent_core("mcp-types", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    for kind in 0..=u8::MAX {
        for payload in [&b""[..], b"{}", b"\0\0\0\x01\0\0\0\0"] {
            let frame = Frame::new(kind, payload.to_vec()).unwrap();
            let mut tool = Tool::welcomed(&server.endpoint, &server.token);
            tool.send_frame(&frame);
            let refused = tool.refused();
            assert!(refused == NOTHING_ELSE || refused == "bad TOOL_SEND", "{kind:#x}: {refused}");
            // First, it isn't taken for a tool or a client.
            let mut first = Tool::connect(&server.endpoint);
            first.send_frame(&frame);
            let refused = first.refused();
            let expected = match kind {
                0xE0 => "bad TOOL_HELLO",
                _ => "the first message must be HELLO",
            };
            assert_eq!(refused, expected, "{kind:#x}");
        }
    }
    assert_eq!(client.list().len(), 1);
    assert_eq!(sent(&client.transcript(id)).len(), 0);
}

/// The versions are judged before the token, and a token that names nothing
/// gets one answer.
#[test]
fn a_wrong_token_learns_nothing_and_versions_are_negotiated() {
    let (mut dir, mut client) = agent_core("mcp-token", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    assert_eq!(Tool::hello(&server.endpoint, NO_ONES).refused(), OVER);
    let mut near = server.token.clone().into_bytes();
    near[31] = if near[31] == b'0' { b'1' } else { b'0' };
    assert_eq!(Tool::hello(&server.endpoint, std::str::from_utf8(&near).unwrap()).refused(), OVER);
    // A server of a newer build that still speaks this version, and one
    // that doesn't, with the right token and a wrong one.
    let mut newer = Tool::connect(&server.endpoint);
    newer.send(&mcp::hello(&server.token, 1, 9));
    assert!(matches!(newer.recv(), Some(CoreToTool::Welcome(welcome)) if welcome.version == 1));
    for token in [server.token.as_str(), NO_ONES] {
        let mut ahead = Tool::connect(&server.endpoint);
        ahead.send(&mcp::hello(token, 2, 9));
        assert_eq!(ahead.refused(), "no common protocol version: offered 2–9, supported 1");
    }
    // One with fields this build doesn't know.
    let mut later = Tool::connect(&server.endpoint);
    let hello = format!(r#"{{"min":1,"max":2,"token":"{}","build":"x","later":{{"a":[1]}}}}"#, server.token);
    later.send_frame(&Frame::new(0xE0, hello.into_bytes()).unwrap());
    assert!(matches!(later.recv(), Some(CoreToTool::Welcome(_))));
}

/// Two at once for a session, and as many again for the next: what an
/// agent keeps open costs only itself.
#[test]
fn a_sessions_connections_are_bounded_apart_from_the_others() {
    let (mut dir, mut client) = agent_core("mcp-busy", &[]);
    let (_, server) = zone_named(&mut dir, &mut client, "one");
    let (_, other) = zone_named(&mut dir, &mut client, "two");
    let held = [Tool::welcomed(&server.endpoint, &server.token), Tool::welcomed(&server.endpoint, &server.token)];
    assert_eq!(Tool::hello(&server.endpoint, &server.token).refused(), BUSY);
    let _other = Tool::welcomed(&other.endpoint, &other.token);
    drop(held);
    until("the session has room again", TIMEOUT, || {
        let mut tool = Tool::hello(&server.endpoint, &server.token);
        matches!(tool.recv(), Some(CoreToTool::Welcome(_))).then_some(())
    });
}

/// A connection that never says anything, one that stops half way through
/// its first message, one that says hello and no more, and one that stops
/// half way through its call: each is dropped, and the core serves on
/// meanwhile.
#[test]
fn a_connection_that_stops_is_dropped() {
    let (mut dir, mut client) = agent_core("mcp-silent", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let mut hello = Vec::new();
    mcp::hello(&server.token, 1, 1).encode().unwrap().write_to(&mut hello).unwrap();
    let silent = Tool::connect(&server.endpoint);
    let mut half = Tool::connect(&server.endpoint);
    assert!(half.write(&hello[..hello.len() / 2]));
    let greeted = Tool::welcomed(&server.endpoint, &server.token);
    let mut half_a_call = Tool::welcomed(&server.endpoint, &server.token);
    assert!(half_a_call.write(&[0xE2, 0, 0, 1, 0, b'{']));
    // Both of the session's places are held, and nothing else.
    assert_eq!(client.list().len(), 1);
    let (_, other) = zone_named(&mut dir, &mut client, "other");
    let file = dir.file("a.png", b"x");
    assert_eq!(other.start().sent(&[&file]), ("Shown: a.png".into(), false));
    for mut tool in [silent, half, greeted, half_a_call] {
        assert_eq!(tool.recv(), None, "closed without a word");
    }
    assert_eq!(server.start().sent(&[&file]), ("Shown: a.png".into(), false));
    client.transcript_until(id, "has the file", sent_entries(1));
}

/// A frame past the bound, and a flood behind a refusal: the core reads on
/// only within its bounds, and serves the others.
#[test]
fn a_flood_holds_up_nobody() {
    let (mut dir, mut client) = agent_core("mcp-flood", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    let mut oversize = Tool::connect(&server.endpoint);
    oversize.write(&[0xE0, 0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(oversize.recv(), None);
    // Many refused at once that never close: the core doesn't wait for
    // them.
    let refused: Vec<Tool> = (0..40).map(|_| Tool::hello(&server.endpoint, NO_ONES)).collect();
    let began = Instant::now();
    client.list();
    assert!(began.elapsed() < Duration::from_secs(20), "one after the other, they would take 40 s");
    for mut tool in refused {
        assert_eq!(tool.refused(), OVER);
    }
    let answer = refused_flood(&server);
    assert_eq!(answer, OVER);
    client.list();
}

/// Refused connections that a program with no token holds open, more than the
/// core keeps closing at once: each was told why, and so are an ordinary
/// client of another version and an agent whose files were taken.
#[test]
fn connections_held_open_cost_nobody_their_answer() {
    let (mut dir, mut client) = agent_core("mcp-held", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    let mut mcp = server.start();
    #[cfg(target_os = "linux")]
    let open_files = |core: u32| fs::read_dir(format!("/proc/{core}/fd")).unwrap().count();
    #[cfg(target_os = "linux")]
    let before = open_files(client.core_pid());

    let hold = || {
        let mut tool = Tool::hello(&server.endpoint, NO_ONES);
        assert_eq!(tool.refused(), OVER);
        tool
    };
    let mut held: Vec<Tool> = (0..80).map(|_| hold()).collect();
    let mut call = Tool::welcomed(&server.endpoint, &server.token);
    call.send_call(1, &[&file]);
    let shown = CoreToTool::Sent(ToolSent::new(vec![FileAnswer::Shown]).unwrap());
    assert_eq!(call.recv(), Some(shown));
    held.extend((0..80).map(|_| hold()));
    let ahead = client::Hello { min: 98, max: 99, client_version: "test".into(), client_token: "b".into(), linger_secs: 0, process_info: false };
    let told = refused(&server.endpoint, &client::ToCore::Hello(ahead).encode().unwrap());
    let ToClient::Error(told) = ToClient::decode(&told).unwrap() else {
        panic!("{told:?}");
    };
    assert!(told.message.starts_with("no common protocol version: offered 98–99"), "{}", told.message);
    held.extend((0..80).map(|_| hold()));
    assert_eq!(mcp.sent(&[&file]), ("Shown: a.png".into(), false));
    client.transcript_until(id, "has each file once", sent_entries(2));

    // Nothing of them is left in the core once they have gone.
    drop((held, call));
    #[cfg(target_os = "linux")]
    until("the core has closed them", TIMEOUT, || (open_files(client.core_pid()) <= before).then_some(()));
    client.list();
}

/// The core's refusal of a hello with megabytes behind it (`support`'s
/// `refused`).
fn refused_flood(server: &Server) -> String {
    let hello = mcp::hello(NO_ONES, 1, 1).encode().unwrap();
    match CoreToTool::decode(&refused(&server.endpoint, &hello)).unwrap() {
        CoreToTool::Error(error) => error.message,
        other => panic!("{other:?}"),
    }
}

/// The spec's "keep an otherwise unused terminal server running": neither
/// connections that say nothing, one after the other, nor a server whose
/// session is gone.
#[test]
fn tool_connections_dont_keep_an_unused_core() {
    let (mut dir, mut client) = agent_core("mcp-unused", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    let mut mcp = server.start();
    assert!(!mcp.sent(&[&file]).1);
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    client.exit_code(id);
    let core = client.core_pid();
    drop(client);
    let mut open = Vec::new();
    let exited = eventually(TIMEOUT, || {
        // A silent one at every look, and one with the ended session's
        // token.
        if let Ok(silent) = connect(&server.endpoint) {
            open.push(silent);
        }
        if let Ok(stream) = connect(&server.endpoint) {
            let mut stream = stream;
            let _ = mcp::hello(&server.token, 1, 1).encode().unwrap().write_to(&mut stream);
            open.push(stream);
        }
        if open.len() > 40 {
            open.drain(..20);
        }
        !alive(core)
    });
    assert!(exited, "connections kept the core; its log:\n{}", core_messages(&dir).join("\n"));
    // The server is still there, starts no core, and says what is so.
    assert!(mcp.is_running());
    assert_eq!(mcp.sent(&[&file]), (NOT_NOW.into(), true));
    assert!(!core_listens(&dir.path));
}
