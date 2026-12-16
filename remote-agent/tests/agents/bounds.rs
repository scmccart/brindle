// OpenSpec change `agents-bounds-no-silent-loss`, tasks 3.2 and 3.3:
// lines over the 8 MiB bound, and answers Brindle can't read, through a
// real core and holder.

use super::*;

/// The size of each `send-part` piece: under 1 MiB, so no step is long.
const PIECE: usize = 960 * 1024;

/// How many pieces make a line of about 9 MiB.
const PIECES: usize = 10;

/// `script` writes the line `head`, then [`PIECES`] pieces of `x`, then
/// `tail` and its line end: a line of about 9 MiB. The bytes go inside a
/// JSON string, so `head` ends in an open string and `tail` closes it.
fn long_line(script: &mut AgentScript, head: &str, tail: &str) {
    script.step(format!("send-part {head}"));
    let piece = "x".repeat(PIECE);
    for _ in 0..PIECES {
        script.step(format!("send-part {piece}"));
    }
    script.step(format!("send-raw {tail}"));
}

/// The over-long line's length as the notices say it.
fn long_len(head: &str, tail: &str) -> usize {
    head.len() + PIECES * PIECE + tail.len()
}

/// The permission request's fields before its padding, as in `ask`.
const PERMISSION_PARAMS: &str = r#""sessionId":"s1","toolCall":{"toolCallId":"call_1","title":"Write a file"},"options":[{"optionId":"allow-once","name":"Allow","kind":"allow_once"}],"pad":""#;

/// A turn whose agent asks a permission in a line of about 9 MiB, with the
/// request's `id` first or after `params`, then waits for its answer and
/// ends the turn: the core answers `cancelled` and the client is told.
fn an_over_long_permission_request(tag: &str, id_last: bool) {
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, record) = started(&dir.path, tag);
    let (head, tail) = if id_last {
        (
            format!(r#"{{"jsonrpc":"2.0","method":"session/request_permission","params":{{{PERMISSION_PARAMS}"#),
            r#""},"id":"p1"}"#.to_owned(),
        )
    } else {
        (
            format!(r#"{{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{{{PERMISSION_PARAMS}"#),
            r#""}}"#.to_owned(),
        )
    };
    script.step("expect session/prompt");
    long_line(&mut script, &head, &tail);
    script.step(r#"expect-response "p1""#).step(said("went on")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn's end", |log| {
        says(log).contains(&"agent: went on".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(
        responses(&record),
        [json!({"jsonrpc": "2.0", "id": "p1", "result": {"outcome": {"outcome": "cancelled"}}})]
    );
    let said = format!(
        "the agent asked for a permission in a message of {} bytes, over the 8 MiB limit, which was answered cancelled",
        long_len(&head, &tail)
    );
    assert!(notices(&log).contains(&said), "{:?}", notices(&log));
    assert!(permissions(&log).is_empty(), "no entry for it");
}

#[test]
fn an_over_long_permission_request_with_its_id_first_is_answered_cancelled() {
    an_over_long_permission_request("agent-long-permission-first", false);
}

#[test]
fn an_over_long_permission_request_with_its_id_last_is_answered_cancelled() {
    an_over_long_permission_request("agent-long-permission-last", true);
}

#[test]
fn an_over_long_question_is_declined() {
    let tag = "agent-long-question";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, record) = started(&dir.path, tag);
    let head = r#"{"jsonrpc":"2.0","id":"q1","method":"elicitation/create","params":{"sessionId":"s1","mode":"form","message":""#;
    let tail = r#"","requestedSchema":{"type":"object","properties":{}}}}"#;
    script.step("expect session/prompt");
    long_line(&mut script, head, tail);
    script.step(r#"expect-response "q1""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(responses(&record), [json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "decline"}})]);
    let said = format!(
        "the agent asked a question in a message of {} bytes, over the 8 MiB limit, which was declined",
        long_len(head, tail)
    );
    assert!(notices(&log).contains(&said), "{:?}", notices(&log));
}

/// The prompt's request id: the session's second, after `session/new`
/// (its process's connection sent `initialize`).
const PROMPT_ID: u64 = member_id(2);

#[test]
fn an_over_long_prompt_answer_fails_the_turn_with_its_size() {
    let tag = "agent-long-prompt-answer";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, record) = started(&dir.path, tag);
    let head = r#"{"jsonrpc":"2.0","result":{"stopReason":"end_turn","pad":""#;
    let tail = format!(r#""}},"id":{PROMPT_ID}}}"#);
    script.step("expect session/prompt");
    long_line(&mut script, head, &tail);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn failed", |log| matches!(log.turn(), TurnState::Failed { .. }));
    assert_eq!(recorded(&record).last().map(|sent| sent["id"].clone()), Some(json!(PROMPT_ID)));
    assert_eq!(
        *log.turn(),
        TurnState::Failed {
            message: format!(
                "the agent's answer to the prompt was {} bytes, over the 8 MiB limit",
                long_len(head, &tail)
            )
        }
    );
    assert!(notices(&log).iter().all(|notice| !notice.contains("was dropped")), "{:?}", notices(&log));
}

#[test]
fn a_prompt_answered_with_both_result_and_error_fails_the_turn() {
    let tag = "agent-bad-prompt-answer";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, record) = started(&dir.path, tag);
    let answer = json!({"jsonrpc": "2.0", "id": PROMPT_ID, "result": {"stopReason": "end_turn"},
        "error": {"code": -32603, "message": "both"}});
    script.step("expect session/prompt").step(format!("send {answer}"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn failed", |log| matches!(log.turn(), TurnState::Failed { .. }));
    assert_eq!(recorded(&record).last().map(|sent| sent["id"].clone()), Some(json!(PROMPT_ID)));
    assert_eq!(
        *log.turn(),
        TurnState::Failed { message: "the agent's answer to the prompt isn't one Brindle can read".into() }
    );
}

#[test]
fn a_list_answered_in_an_over_long_line_gives_the_request_the_error() {
    let tag = "agent-long-list-answer";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, record) = initialized(&dir.path, tag, LISTS);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/list");
    let head = r#"{"jsonrpc":"2.0","result":{"sessions":[],"pad":""#;
    // The list is the session's second request.
    let tail = format!(r#""}},"id":{}}}"#, member_id(2));
    long_line(&mut script, head, &tail);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    let refusal = client.list_conversations(id, None).unwrap_err();
    assert_eq!(recorded(&record).last().map(|sent| sent["id"].clone()), Some(json!(member_id(2))));
    assert_eq!(
        refusal.message,
        format!(
            "session {id}: the agent's answer to the list was {} bytes, over the 8 MiB limit",
            long_len(head, &tail)
        )
    );
}
