// OpenSpec change `remotes-pace-transfers`, task 3.1: an upload's pieces
// acknowledged and reads with a length, against the real core.

use super::*;

const KIB: usize = 1024;

/// A text of `len` bytes, each piece of which is told apart.
fn numbered(len: usize) -> String {
    let mut text: String = (0..).map(|line| format!("line {line}\n")).take(len / 6 + 1).collect();
    text.truncate(len);
    text
}

/// A session of a fake agent that is ready.
fn session(dir: &mut TempDir, client: &mut TestClient, name: &str) -> SessionId {
    let (script, _) = agent_script(dir, name, &["ok"]);
    let (id, _) = spawned(client, dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    id
}

/// What the core said of upload `upload`'s pieces before its answer to a
/// request sent after them, each as (session, got), in order.
fn acknowledged(client: &mut TestClient, upload: u64) -> Vec<(SessionId, u64)> {
    client.passed_over(|message| match message {
        ToClient::AgentUploadGot(ack) if ack.upload == upload => Some((ack.session, ack.got)),
        _ => None,
    })
}

#[test]
fn each_piece_is_acknowledged_in_order_with_what_arrived() {
    let (mut dir, mut client) = agent_core("paced-acks", &[]);
    assert!(client.welcome().paced, "offered on protocol 4");
    let id = session(&mut dir, &mut client, "acks");
    let text = numbered(100 * KIB);
    client.upload_begin_asking(id, 7, client::UploadKind::Text, "log", text.len(), true).unwrap();
    for piece in text.as_bytes().chunks(40 * KIB) {
        client.upload_pieces(id, 7, piece);
    }
    client.upload_end(id, 7).unwrap();
    let got = [40, 80, 100].map(|kib| (id, kib * KIB as u64));
    assert_eq!(acknowledged(&mut client, 7), got);
    client.prompt_with(id, "look", vec![client::PromptAttachment::Upload { upload: 7, at: None }]).unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));
    assert!(client.read_attachment(id, 1).unwrap() == text, "kept whole");
}

#[test]
fn an_upload_that_didnt_ask_gets_no_acknowledgement() {
    let (mut dir, mut client) = agent_core("paced-unasked", &[]);
    let id = session(&mut dir, &mut client, "unasked");
    client.upload_begin(id, 7, client::UploadKind::Text, "log", 9).unwrap();
    for piece in [b"one", b"two", b"end"] {
        client.upload_pieces(id, 7, piece);
    }
    client.upload_end(id, 7).unwrap();
    assert_eq!(acknowledged(&mut client, 7), []);
}

/// Past its length, not its type, and of a session its client let go of
/// meanwhile: the client counts each piece until it is answered.
#[test]
fn the_pieces_of_a_failed_or_abandoned_upload_are_acknowledged_too() {
    let (mut dir, mut client) = agent_core("paced-failed", &[]);
    let id = session(&mut dir, &mut client, "failed");
    client.upload_begin_asking(id, 7, client::UploadKind::Text, "log", 4, true).unwrap();
    for piece in [b"four", b"more", b"last"] {
        client.upload_pieces(id, 7, piece);
    }
    let refusal = client.upload_end(id, 7).unwrap_err();
    assert!(refusal.message.ends_with("upload 7 got more than its 4 bytes"), "{}", refusal.message);
    assert_eq!(acknowledged(&mut client, 7), [(id, 4), (id, 8), (id, 12)]);

    client.upload_begin_asking(id, 8, client::UploadKind::Text, "log", 8, true).unwrap();
    client.upload_pieces(id, 8, b"four");
    client.detach(id);
    client.upload_pieces(id, 8, b"more");
    client.upload_end(id, 8).unwrap_err();
    assert_eq!(acknowledged(&mut client, 8), [(id, 4), (id, 8)]);
}

/// The spec's "Part of an image", "Several at once", and "Past the end".
#[test]
fn a_read_gets_as_many_bytes_as_it_asked_for_and_several_are_answered_in_order() {
    let (mut dir, mut client) = agent_core("paced-reads", &[]);
    let id = session(&mut dir, &mut client, "reads");
    let text = numbered(128 * KIB);
    client.attach_text(id, 1, "log", &text).unwrap();
    client.prompt_with(id, "look", vec![client::PromptAttachment::Upload { upload: 1, at: None }]).unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));

    let store = client::KeptStore::Attachments;
    let quarter = 32 * KIB as u64;
    let asked: Vec<u64> = (0..4).map(|n| client.start_read(store, id, 1, n * quarter, Some(quarter))).collect();
    // The last is waited for alone: the others were answered before it.
    let last = client.piece_reply(id, 1, 3 * quarter, asked[3]).unwrap();
    let mut pieces = client.passed_over(|message| match message {
        ToClient::Attachment(piece) => Some(piece.clone()),
        _ => None,
    });
    assert_eq!(pieces.iter().map(|piece| piece.req).collect::<Vec<_>>(), asked[..3]);
    assert!(pieces.iter().all(|piece| (piece.data.len() as u64, piece.total) == (quarter, 4 * quarter)));
    let mut whole: Vec<u8> = pieces.drain(..).flat_map(|piece| piece.data).collect();
    whole.extend(last.0);
    assert!(whole == text.as_bytes());

    let end = text.len() as u64;
    for (offset, length, gets) in [(end - 1024, Some(quarter), 1024), (end, Some(1), 0), (0, Some(u64::MAX), end), (0, None, end)] {
        let req = client.start_read(store, id, 1, offset, length);
        let (data, total) = client.piece_reply(id, 1, offset, req).unwrap();
        assert_eq!((data.len() as u64, total), (gets, end), "{offset} {length:?}");
    }
}
