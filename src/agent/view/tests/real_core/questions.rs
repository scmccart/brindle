//! An agent's form on a real core (OpenSpec change
//! `agents-form-elicitation`, tasks 4.1 and 4.3): the agent's
//! `elicitation/create` through the client into a waiting question that
//! blocks the zone, answered by the zone's reply, which reaches the agent as
//! its form's values. (A second reply's refusal is the client's test,
//! `a_question_reply_goes_out_and_a_refusal_comes_back`.)
//! The zone, its script's gates and its dump are [`Real`]'s.

use serde_json::json;

use super::*;

/// A `send` step of the agent's form request `id` for `s1`: `Name it`,
/// one optional text field `name` whose default is `Ada`.
fn asks_name(id: &str) -> String {
    let params = json!({"sessionId": "s1", "mode": "form", "message": "Name it", "requestedSchema": {
        "type": "object",
        "properties": {"name": {"type": "string", "title": "Name", "default": "Ada"}},
    }});
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params});
    format!("send {message}")
}

/// A `send` step of Antigravity's form request `id` for `s1` with `count`
/// questions, as `antigravity-1.6.1-question-form-3` has it: a select
/// `q<n>` (a multi-select for every second one) and a text field
/// `q<n>_other` after it, no `_meta` and no `required`.
fn asks_like_antigravity(id: &str, count: usize) -> String {
    let mut properties = serde_json::Map::new();
    for n in 1..=count {
        let question = format!("Question {n}?");
        let choices = json!([{"const": "1", "title": "Blue"}, {"const": "2", "title": "Green"}]);
        let select = if n % 2 == 1 {
            json!({"type": "string", "title": question, "oneOf": choices})
        } else {
            json!({"type": "array", "title": question, "items": {"anyOf": choices}})
        };
        properties.insert(format!("q{n}"), select);
        properties.insert(
            format!("q{n}_other"),
            json!({"type": "string", "title": "Other", "description": format!("Optional free-form answer to: {question}")}),
        );
    }
    let params = json!({"sessionId": "s1", "toolCallId": "t1", "mode": "form", "message": format!("The agent has {count} questions."),
        "requestedSchema": {"type": "object", "properties": properties}});
    format!("send {}", json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params}))
}

/// The user's bug on a real core: six questions from Antigravity, each
/// with its `Other` as a text field of its own and no mark, are six steps
/// and a review in the zone, not twelve, and the reply reaches the agent
/// under the keys of the fields that were sent.
#[test]
fn antigravitys_six_questions_with_other_fields_are_six_steps() {
    let Some(mut real) = Real::new("question-agy", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            asks_like_antigravity("q1", 6),
            r#"expect-response "q1""#.into(),
            says("Thanks"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&["state=ready"]);
    real.agent.update(real.cx, |agent, cx| agent.prompt("go", false, cx));
    let dump = real.until(&["status=blocked"]);
    let entry = real.agent.read_with(real.cx, |agent, _| agent.model().waiting_questions());
    let [entry] = entry.as_slice() else { panic!("one question waits: {dump}") };
    let entry = *entry;
    let (tabs, counter) = real.agent.read_with(real.cx, |agent, _| {
        let tabs = agent.model().question_step_tabs(entry).expect("a stepped card");
        (tabs.tabs.len(), tabs.counter.words())
    });
    assert_eq!((tabs, counter.as_str()), (7, "1 of 6"), "six questions and a review: {dump}");

    real.agent.update(real.cx, |agent, cx| agent.reply(entry, true, cx));
    real.until(&["agent \"Thanks\"", ENDED]);
    let responses: Vec<Value> = real.received().into_iter().filter(|message| message["id"] == "q1").collect();
    assert_eq!(responses, [json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "accept", "content": {}}})]);
    real.stop();
}

/// The agent's form blocks the zone and notifies once; the zone's submit
/// goes as `AGENT_REPLY` and reaches the agent as `accept` with the
/// draft's values; the turn then ends, and nothing is left to answer.
#[test]
fn a_form_blocks_the_zone_and_its_reply_reaches_the_agent() {
    let Some(mut real) = Real::new("question", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            asks_name("q1"),
            r#"expect-response "q1""#.into(),
            says("Thanks"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let notices = Arc::new(Mutex::new(Vec::new()));
    let heard = notices.clone();
    let _subscription = real.cx.update(|_, cx| {
        cx.subscribe(&real.agent, move |_, event: &crate::zone_feed::ZoneEvent, _| {
            if let crate::zone_feed::ZoneEvent::Status(Some(notice)) = event {
                heard.lock().push((notice.title.clone(), notice.body.clone()));
            }
        })
    });
    real.until(&["state=ready"]);
    real.agent.update(real.cx, |agent, cx| agent.prompt("go", false, cx));
    let dump = real.until(&["status=blocked"]);
    assert_eq!(*notices.lock(), [("Fake needs an answer".to_string(), "Name it\nName".to_string())], "{dump}");
    let entry = real.agent.read_with(real.cx, |agent, _| agent.model().waiting_questions());
    let [entry] = entry.as_slice() else { panic!("one question waits: {dump}") };
    let entry = *entry;

    real.agent.update(real.cx, |agent, cx| agent.reply(entry, true, cx));
    real.until(&["agent \"Thanks\"", ENDED]);
    let responses: Vec<Value> = real.received().into_iter().filter(|message| message["id"] == "q1").collect();
    assert_eq!(responses, [json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "accept", "content": {"name": "Ada"}}})]);
    assert_eq!(notices.lock().len(), 2, "the question's, then the turn's done: {:?}", notices.lock());

    // Answered: nothing waits, and a second reply has nothing to send.
    real.agent.read_with(real.cx, |agent, _| {
        assert!(agent.model().waiting_questions().is_empty());
        assert_eq!(agent.model().question_draft(entry), None, "its draft went");
    });
    assert_eq!(field(&real.dump(), "status"), Some("done"));
    drop(_subscription);
    real.stop();
}
