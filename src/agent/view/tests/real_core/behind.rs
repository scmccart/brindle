//! An enter pressed before the core's answer to the last prompt reached the
//! zone (OpenSpec change `agents-enter-while-sending`): the [`Tap`] holds
//! the client's answers back as a slow link does, while the core and the
//! agent go on.

use super::attach::{embedded, embedding, prompt_parts};
use super::*;

/// What the dump shows while the turn runs and its prompt isn't answered.
const UNANSWERED: [&str; 2] = ["turn=working", "--- prompt status=submitted"];

/// The spec's "Queued behind the turn" and "Typed after the enter": the
/// second prompt goes to the core's queue by itself once the first is
/// answered, and reaches the agent once, after the turn.
#[test]
fn an_enter_before_the_answer_queues_its_prompt_at_the_answer() {
    let Some(mut real) = Real::new("behind", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("end")), stop("end_turn")]);
        steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&["--- prompt status=ready"]);
    real.answers.hold();
    real.cx.simulate_input("one");
    real.cx.simulate_keystrokes("enter");
    real.until(&UNANSWERED);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.cx.simulate_input(" three");
    let dump = real.until(&UNANSWERED);
    assert!(!dump.contains("--- queued") && !dump.contains("refusal="), "{dump}");
    assert_eq!(real.draft(), "onetwo three");

    real.answers.let_go();
    real.until(&["--- queued waiting \"two\"", "--- prompt status=streaming"]);
    assert_eq!(real.draft(), " three");
    assert_eq!(real.prompts_sent(), ["one"]);
    real.open("end");
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    assert_eq!(entries(&dump), ["user \"one\"", "user \"two\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "two"], "each once");
    assert_eq!(real.draft(), " three");
    real.stop();
}

/// `/clear`, confirmed, during a prompt's upload: the upload stops, and
/// that prompt never reaches the new conversation, whose first prompt is
/// the next one entered, with the attachment left in the row.
#[test]
fn a_clear_during_an_upload_leaves_the_new_conversation_without_its_prompt() {
    let Some(mut real) = Real::new("behind-clear", None, None, |files| {
        let mut steps = embedding(files);
        steps.extend(["expect session/new".into(), r#"respond {"sessionId":"s2"}"#.into()]);
        steps.extend(["expect session/prompt".into(), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&["--- prompt status=ready"]);
    real.answers.hold();
    real.attach_output("echo a", "a-out");
    real.cx.simulate_input("one");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- prompt status=sending"]);
    real.cx.simulate_keystrokes("ctrl-a");
    real.cx.simulate_input("/clear");
    let mut asks = real.cx.events::<crate::agent::AgentAsk, _>(&real.agent);
    real.cx.simulate_keystrokes("enter");
    assert_eq!(asks.try_recv().ok(), Some(crate::agent::AgentAsk::ConfirmClear));
    // As the window's confirmation does.
    real.agent.update(real.cx, |agent, cx| agent.clear(cx));
    settle(real.cx);
    real.answers.let_go();
    let received = real.files.received();
    real.until_that("the new conversation", |dump| {
        dump.contains("--- prompt status=ready") && super::sessions::record(&received).iter().filter(|message| message["method"] == "session/new").count() == 2
    });
    assert_eq!(real.prompts_sent(), Vec::<String>::new());
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["user attachments=1 \"two\"", ENDED]);
    assert_eq!(entries(&dump).len(), 1, "{dump}");
    let prompts = prompt_parts(&real.files.received());
    assert_eq!(prompts.iter().map(|parts| embedded(parts)).collect::<Vec<_>>(), [["a-out"]], "one prompt, with what was left");
    real.stop();
}

/// The spec's "Two prompts with uploads": entered while the first prompt's
/// text uploads, the second goes after it with its own.
#[test]
fn an_enter_during_the_uploads_sends_its_own_after_them() {
    let Some(mut real) = Real::new("behind-uploads", None, None, |files| {
        let mut steps = embedding(files);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("end")), stop("end_turn")]);
        steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&["--- prompt status=ready"]);
    real.answers.hold();
    real.attach_output("echo a", "a-out");
    real.cx.simulate_input("one");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- prompt status=sending"]);
    real.attach_output("echo b", "b-out");
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.attach_output("echo c", "c-out");

    real.answers.let_go();
    real.until(&["--- queued waiting attachments=1 \"two\"", "--- prompt status=streaming"]);
    real.open("end");
    real.until(&["agent \"Hello!\"", ENDED]);
    let prompts = prompt_parts(&real.files.received());
    let texts: Vec<_> = prompts.iter().map(|parts| embedded(parts)).collect();
    assert_eq!(texts, [["a-out"], ["b-out"]]);
    assert_eq!(real.draft(), "");
    let left = real.agent.read_with(real.cx, |agent, _| agent.model().drafts());
    assert_eq!(left.iter().map(|draft| draft.name()).collect::<Vec<_>>(), ["echo c"]);
    real.stop();
}
