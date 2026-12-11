//! Codex's AIR records on a real core (OpenSpec change `agents-air-codex`,
//! task 5.1): the fake agent sends lines taken from Codex's captures
//! (`remote-agent/tests/fixtures/acp/codex-acp-2.13.0-air-*.log`), each
//! made one for session `s1`, through the core and Brindle's client into
//! the zone: commentary as steps of the turn's group, a stop after
//! commentary, and `/plan` run as the option change it stands for.

use serde_json::json;

use super::options::{completion, config_sets};
use super::sessions::{WORKING, lines};
use super::*;

/// C3's live turn: commentary, a command run, then the final answer.
const LOAD_PHASES: &str = include_str!("../../../../../remote-agent/tests/fixtures/acp/codex-acp-2.13.0-air-load-phases.log");
/// C4: a `session/cancel` after commentary, the command running.
const CANCEL_COMMENTARY: &str =
    include_str!("../../../../../remote-agent/tests/fixtures/acp/codex-acp-2.13.0-air-cancel-commentary.log");
/// C2: `/plan`'s option set on and off.
const PLAN_COMMAND: &str = include_str!("../../../../../remote-agent/tests/fixtures/acp/codex-acp-2.13.0-air-plan-command.log");

/// The lines of `log`, each with its direction (`c>a` or `a>c`) and its
/// message, made one for session `s1` (a notification's
/// `params.sessionId`, an answer's `result.sessionId`).
fn lines_of(log: &str) -> Vec<(&str, Value)> {
    log.lines()
        .filter_map(|line| line.strip_suffix('\r').unwrap_or(line).split_once('\t'))
        .filter_map(|(way, body)| serde_json::from_str::<Value>(body).ok().map(|message| (way, message)))
        .map(|(way, mut message)| {
            for at in ["params", "result"] {
                if message[at].get("sessionId").is_some() {
                    message[at]["sessionId"] = json!("s1");
                }
            }
            (way, message)
        })
        .collect()
}

/// The agent's messages of `log` from after the first client message with
/// `method` (counting `skip` of them first) up to the next client message,
/// in order.
fn after(log: &str, method: &str, skip: usize) -> Vec<Value> {
    let lines = lines_of(log);
    let at = lines
        .iter()
        .enumerate()
        .filter(|(_, (way, message))| *way == "c>a" && message["method"] == method)
        .nth(skip)
        .map(|(at, _)| at)
        .unwrap_or_else(|| panic!("no {method} #{skip}"));
    lines[at + 1..].iter().take_while(|(way, _)| *way == "a>c").map(|(_, message)| message.clone()).collect()
}

/// A `send` step of a notification, or a `respond` step of an answer's
/// result.
fn step(message: &Value) -> String {
    match message.get("result") {
        Some(result) => format!("respond {result}"),
        None => format!("send {message}"),
    }
}

/// Codex's answer to `session/new` in `log` and the commands it sent then,
/// as the fake agent's first steps.
fn codex_ready(files: &Files, log: &str) -> Vec<String> {
    let mut steps = vec![
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
    ];
    steps.extend(after(log, "session/new", 0).iter().map(step));
    steps
}

/// The spec's "Commentary folds into the turn's group" on a real core:
/// while the turn works, the commentary is a step of the live group; the
/// final answer closes it, the commentary folded with the command run, and
/// a press on its line (the model's open) shows its whole text.
#[test]
fn codexs_commentary_is_a_step_of_its_turns_group() {
    let turn = after(LOAD_PHASES, "session/prompt", 0);
    let answer_at = turn
        .iter()
        .position(|message| message.pointer("/params/update/_meta/jetbrains/air/phase") == Some(&json!("final_answer")))
        .expect("an answer");
    let Some(mut real) = Real::new("codex-commentary", Some("run it"), None, |files| {
        let mut steps = ready_script(files);
        steps.push("expect session/prompt".into());
        steps.extend(turn[..answer_at].iter().map(step));
        steps.push(wait_file(&files.gate("answer")));
        steps.extend(turn[answer_at..].iter().map(step));
        steps
    }) else {
        return;
    };
    let dump = real.until(&["agent phase=commentary step=yes open=no", "--- steps key=2 open=true title=\"Working\u{2026}\""]);
    assert_eq!(field(&dump, "turn"), Some("working"), "{dump}");
    real.open("answer");
    let dump = real.until(&["agent phase=final_answer", ENDED]);
    assert!(entry(&dump, 2).starts_with("agent phase=commentary step=yes open=no "), "{dump}");
    let steps = lines(&dump, "--- steps key=2 ");
    assert!(steps.len() == 1 && steps[0].contains("open=false title=\"Took "), "{dump}");
    // The line's press: the view opens the commentary's sheet.
    let view = real.view.clone();
    real.cx.update(|window, cx| {
        view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Commentary { entry: crate::agent::transcript::EntryId(2) }, window, cx));
    });
    let dump = real.until(&["agent phase=commentary step=yes open=yes"]);
    assert!(dump.contains("--- entry 2 agent phase=commentary step=yes open=yes"), "{dump}");
    real.stop();
}

/// Capture C4: a turn the user stops after commentary ends `cancelled` with
/// the commentary its only message, so the commentary is drawn as a
/// message, not a step.
#[test]
fn a_turn_stopped_after_commentary_draws_it_as_a_message() {
    let before = after(CANCEL_COMMENTARY, "session/prompt", 0);
    let rest = after(CANCEL_COMMENTARY, "session/cancel", 0);
    let Some(mut real) = Real::new("codex-cancel", Some("ping"), None, |files| {
        let mut steps = ready_script(files);
        steps.push("expect session/prompt".into());
        steps.extend(before.iter().map(step));
        steps.push("expect session/cancel".into());
        steps.extend(rest.iter().map(step));
        steps
    }) else {
        return;
    };
    real.until(&["agent phase=commentary step=yes", WORKING]);
    real.cx.simulate_keystrokes("escape");
    let dump = real.until(&["turn=ended:cancelled"]);
    let commentary = entries(&dump).into_iter().find(|entry| entry.starts_with("agent ")).expect("the commentary");
    assert!(commentary.starts_with("agent phase=commentary \""), "a message: {dump}");
    assert_eq!(real.sent("session/cancel"), 1);
    real.stop();
}

/// Capture C2 and the spec's "A command that sets an option": `/plan`
/// alone sets `collaboration_mode` to `plan` with no user entry, and its
/// row in the list shows `On`; again, it sets it back to `default`; `/plan
/// x` keeps the text with its reason and sends nothing.
#[test]
fn codexs_plan_command_sets_the_collaboration_mode() {
    let on = after(PLAN_COMMAND, "session/set_config_option", 0);
    let off = after(PLAN_COMMAND, "session/set_config_option", 1);
    let Some(mut real) = Real::new("codex-plan", None, None, |files| {
        let mut steps = codex_ready(files, PLAN_COMMAND);
        steps.push("expect session/set_config_option".into());
        steps.extend(on.iter().map(step));
        steps.push("expect session/set_config_option".into());
        steps.extend(off.iter().map(step));
        steps.push(wait_file(&files.gate("never")));
        steps
    }) else {
        return;
    };
    let received = real.files.received();
    let dump = real.until(&["--- option id=\"collaboration_mode\" "]);
    let commands = lines(&dump, "--- commands ");
    assert!(commands.len() == 1 && commands[0].ends_with(" sets=1"), "{dump}");
    real.cx.simulate_input("/plan");
    real.cx.simulate_keystrokes("escape enter");
    let dump = real.until(&["--- option id=\"collaboration_mode\" category=other:collaboration_mode kind=select current=\"plan\""]);
    assert!(entries(&dump).is_empty(), "no entry: {dump}");
    assert_eq!(real.draft(), "", "the input emptied");
    assert_eq!(config_sets(&received, "collaboration_mode"), [json!("plan")]);
    real.cx.simulate_input("/pla");
    let dump = real.until(&["--- completion"]);
    let (_, rows) = completion(&dump).expect("the list");
    assert!(rows.iter().any(|row| row.starts_with("/plan ") && row.ends_with("  (On)")), "{dump}");
    let badges = real.view.read_with(real.cx, |view, cx| {
        let model = view.agent.read(cx).model();
        model.completion().map(|list| suggestions_of(list).rows.into_iter().map(|row| row.badge).collect::<Vec<_>>())
    });
    assert!(badges.unwrap_or_default().contains(&Some("On".into())), "the badge reads On");
    real.cx.simulate_keystrokes("escape");
    real.view.update(real.cx, |view, cx| view.prompt.update(cx, |prompt, cx| prompt.set_text("", cx)));
    real.cx.simulate_input("/plan");
    real.cx.simulate_keystrokes("escape enter");
    real.until(&["kind=select current=\"default\""]);
    assert_eq!(config_sets(&received, "collaboration_mode"), [json!("plan"), json!("default")]);
    real.cx.simulate_input("/plan the parser");
    real.cx.simulate_keystrokes("escape enter");
    let dump = real.until(&["/plan takes nothing after it"]);
    assert_eq!(real.draft(), "/plan the parser", "the text stays");
    assert!(entries(&dump).is_empty(), "{dump}");
    assert_eq!(real.sent("session/prompt"), 0, "nothing sent");
    real.stop();
}
