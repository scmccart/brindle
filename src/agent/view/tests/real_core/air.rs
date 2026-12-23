//! AIR's records on a real core (OpenSpec change `agents-air-extensions`,
//! task 6.3): the fake agent sends lines taken from the AIR captures
//! (`remote-agent/tests/fixtures/acp/*-air-*.log`), each made one for
//! session `s1`, through the core and Brindle's client into the zone. The
//! captures hold no failure, no permission reason and no standard
//! prediction, so those are built from the AIR doc's shapes (design
//! decisions 6 to 8) beside the captured lines.

use serde_json::json;

use super::*;
use crate::agent::commands::Groups;
use crate::agent::model::ShownAction;
use crate::agent::transcript::EntryId;

/// claude-agent-acp 0.115.1 through `scripts/capture-air.py`'s scenarios,
/// with the AIR declaration.
const CLAUDE_OPTIONS: &str = include_str!("../../../../../remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-options.log");
const CLAUDE_EDIT_WRITE: &str =
    include_str!("../../../../../remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-edit-write.log");
const CLAUDE_PLAN: &str = include_str!("../../../../../remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log");
const CLAUDE_COMPACT: &str = include_str!("../../../../../remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-compact.log");
const CLAUDE_SKILLS: &str =
    include_str!("../../../../../remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-mcp-skill.log");
/// codex-acp 2.13.0's, whose predicted prompt comes as `_meta` alone.
const CODEX_SUGGESTION: &str =
    include_str!("../../../../../remote-agent/tests/fixtures/acp/codex-acp-2.13.0-air-suggestion.log");

/// codex-acp 2.14.0's, whose permission requests are titled `Run command?`.
const CODEX_GOAL: &str = include_str!("../../../../../remote-agent/tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log");

/// The messages the agent wrote in `log` that `pick` takes, in order, each
/// made one for session `s1` (a notification's `params.sessionId`, an
/// answer's `result.sessionId`).
fn captured(log: &str, pick: impl Fn(&Value) -> bool) -> Vec<Value> {
    let picked: Vec<Value> = log
        .lines()
        .filter_map(|line| line.strip_suffix('\r').unwrap_or(line).strip_prefix("a>c\t"))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| pick(message))
        .map(|mut message| {
            for at in ["params", "result"] {
                if message[at].get("sessionId").is_some() {
                    message[at]["sessionId"] = json!("s1");
                }
            }
            message
        })
        .collect();
    assert!(!picked.is_empty(), "no captured line picked");
    picked
}

/// A `send` step of `message`, whole.
fn send(message: &Value) -> String {
    format!("send {message}")
}

/// The `session/update`'s kind, else `Null`.
fn kind(message: &Value) -> &Value {
    &message["params"]["update"]["sessionUpdate"]
}

/// The labels of the zone's dropdown of option `id`.
fn menu_labels(real: &mut Real, id: &str) -> Vec<(String, Option<String>)> {
    let menu = real.view.read_with(real.cx, |view, cx| view.prompt.read(cx).footer_menu(id).cloned()).expect("a dropdown");
    let entries = menu.read_with(real.cx, |menu, _| menu.entries().to_vec());
    entries.iter().filter_map(MenuEntry::item).map(|item| (item.label.to_string(), item.mark.as_ref().map(|mark| mark.to_string()))).collect()
}

/// Focuses `handle` in the zone's window, and lets the zone take it.
fn focus(real: &mut Real, handle: &FocusHandle) {
    real.cx.update(|window, cx| window.focus(handle, cx));
    settle(real.cx);
}

/// Claude's options with the AIR declaration: `session/new`'s captured
/// answer names the recommended model and effort, and neither menu has a
/// `Default` row, the recommended choice carrying the `Recommended` mark.
#[test]
fn claudes_options_have_no_default_and_mark_the_recommended_choice() {
    let answer = captured(CLAUDE_OPTIONS, |message| message["id"] == 2 && message["result"]["sessionId"].is_string()).remove(0);
    let Some(mut real) = Real::new("air-options", None, None, |files| {
        vec![
            format!("record {}", files.received().display()),
            "expect initialize".into(),
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
            "expect session/new".into(),
            format!("respond {}", answer["result"]),
        ]
    }) else {
        return;
    };
    let dump = real.until(&["--- option id=\"model\" ", "--- option id=\"effort\" "]);
    let option = |id: &str| dump.lines().find(|line| line.starts_with(&format!("--- option id={id:?} "))).unwrap_or_default().to_string();
    assert!(option("model").contains(" current=\"sonnet\" ") && option("model").ends_with(" recommended=\"opus\""), "{dump}");
    assert!(option("effort").contains(" current=\"medium\" ") && option("effort").ends_with(" recommended=\"medium\""), "{dump}");
    for id in ["model", "effort"] {
        let labels = menu_labels(&mut real, id);
        assert!(!labels.is_empty() && labels.iter().all(|(label, _)| label != "Default"), "{id}: {labels:?}");
        let marked: Vec<&str> = labels.iter().filter(|(_, mark)| mark.as_deref() == Some(RECOMMENDED)).map(|(label, _)| label.as_str()).collect();
        assert_eq!(marked.len(), 1, "{id}: one recommended choice in {labels:?}");
    }
    real.stop();
}

/// The captured Write's Git patch shows as its diff; the same call shape
/// with a patch that isn't one is named as a change that couldn't be
/// shown, never as an empty diff.
#[test]
fn a_patch_shows_as_its_diff_and_an_unreadable_one_is_named() {
    let call = |id: &str| captured(CLAUDE_EDIT_WRITE, move |message| message["params"]["update"]["toolCallId"] == id);
    let readable = call("toolu_01Wo9tYv85VNDrxDT34g87aa");
    let mut unreadable = call("toolu_018Sjt6LCeGmyBxTSmPBxmrE");
    for message in &mut unreadable {
        if let Some(diff) = message.pointer_mut("/params/update/content/0/_meta/jetbrains/air/diffPatch") {
            diff["text"] = json!("not a patch");
        }
    }
    let Some(mut real) = Real::new("air-patch", Some("write two files"), None, |files| {
        let mut steps = ready_script(files);
        steps.push("expect session/prompt".into());
        steps.extend(readable.iter().chain(&unreadable).map(send));
        steps.extend([says("done"), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&[ENDED]);
    assert!(entry(&dump, 2).contains("status=completed") && entry(&dump, 2).contains("\"Write todo.txt\""), "{dump}");
    let shown = items(&dump, 2);
    assert!(
        shown.len() == 1 && shown[0].starts_with("index=0 kind=diff op=add path=") && shown[0].contains("todo.txt\" added=1 removed=0"),
        "{shown:?}"
    );
    let named = items(&dump, 3);
    assert!(
        named.len() == 1 && named[0].starts_with("index=0 kind=text ") && named[0].contains("later.txt couldn't be shown]"),
        "{named:?}"
    );
    real.stop();
}

/// ExitPlanMode's captured permission, its AIR record given a reason: the
/// request reads the record's title, `Ready to code?`, and its reason, drawn
/// in its description slot.
#[test]
fn a_permission_reads_its_records_title_and_reason() {
    let mut asked = captured(CLAUDE_PLAN, |message| message["method"] == "session/request_permission").remove(0);
    asked["params"]["_meta"]["jetbrains"]["air"]["permission"]["description"] = json!("Leaves plan mode to make the change");
    let Some(mut real) = Real::new("air-permission", Some("plan it"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), send(&asked), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["outcome=pending"]);
    let line = entries(&dump).into_iter().find(|line| line.starts_with("permission ")).unwrap_or_default();
    assert!(line.ends_with(" description=\"Leaves plan mode to make the change\" \"Ready to code?\""), "{dump}");
    assert!(real.cx.debug_bounds("item-description").is_some(), "the description slot");
    real.stop();
}

/// An AIR failure record of an error, on a prompt's answer.
fn failure_answer() -> String {
    let failure = json!({"id": "over-1", "revision": 1, "category": "service", "severity": "error",
        "title": "Claude is overloaded", "details": "Try again in a moment.", "actions": ["retry", "new_session"]});
    format!("respond {}", json!({"stopReason": "end_turn", "_meta": {"jetbrains": {"air": {"version": 1, "sessionFailure": failure}}}}))
}

/// A failure on the prompt's answer is an alert offering Retry and New
/// conversation; Retry pressed sends the failed turn's prompt again, and
/// the agent receives it.
#[test]
fn a_failures_alert_retried_reaches_the_agent() {
    let Some(mut real) = Real::new("air-retry", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            failure_answer(),
            "expect session/prompt".into(),
            says("retried"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["--- entry 2 failure "]);
    assert_eq!(
        entry(&dump, 2),
        "failure severity=error category=service revision=1 actions=retry,new_conversation \"Claude is overloaded\"",
        "{dump}"
    );
    assert!(real.cx.debug_bounds("agent-failure").is_some(), "the alert");
    let retry = real
        .view
        .read_with(real.cx, |view, _| view.failure_handle(ShownAction::Retry { prompt: EntryId(1) }).cloned())
        .expect("Retry");
    focus(&mut real, &retry);
    assert_eq!(real.focused(), "failure:2:retry");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"retried\"", ENDED]);
    assert_eq!(entries(&dump)[2..], ["user \"hi\"", "agent \"retried\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["hi", "hi"]);
    real.stop();
}

/// Claude's captured `/compact` is one compaction line, its facts read
/// from AIR's record, drawn as the conversation's marker.
#[test]
fn a_captured_compaction_is_one_line_with_its_facts() {
    let compaction = captured(CLAUDE_COMPACT, |message| kind(message) == "compaction_update");
    let Some(mut real) = Real::new("air-compact", Some("compact it"), None, |files| {
        let mut steps = ready_script(files);
        steps.push("expect session/prompt".into());
        steps.extend(compaction.iter().map(send));
        steps.push(stop("end_turn"));
        steps
    }) else {
        return;
    };
    let dump = real.until(&[ENDED]);
    assert_eq!(entries(&dump).len(), 2, "{dump}");
    let line = entry(&dump, 2);
    assert!(line.starts_with("compaction status=completed trigger=manual before=46657 after=15585 took=5432 summary="), "{dump}");
    assert!(real.cx.debug_bounds("agent-compaction").is_some(), "the marker");
    real.stop();
}

/// Codex's captured requests (OpenSpec change `agents-permission-command`):
/// each is titled `Run command?` and names its command only in the call's
/// raw input. The row shows the command and its directory, for a call that
/// holds a terminal (the write) and one that holds nothing (the read).
#[test]
fn codexs_run_command_request_shows_its_command() {
    for (label, id, command) in [
        ("read", "exec-fd711d32-66c9-4a96-bfd9-eaac25cba8b8", r#"-Command 'Get-Content -Raw notes.txt'"#),
        ("write", "exec-78d33691-6b40-49dc-a8e3-b9069157256d", r#"-Command 'Set-Content -Path notes.txt -Value "- apples`n- bananas`n- oranges"'"#),
    ] {
        let call = captured(CODEX_GOAL, |message| kind(message) == "tool_call" && message["params"]["update"]["toolCallId"] == id);
        let request = captured(CODEX_GOAL, |message| {
            message["method"] == "session/request_permission" && message["params"]["toolCall"]["toolCallId"] == id
        });
        let sent = request[0]["params"]["toolCall"]["rawInput"]["command"].as_str().expect("a command").to_string();
        assert!(sent.ends_with(command), "{sent}");
        let Some(mut real) = Real::new(&format!("codex-ask-{label}"), Some("hi"), None, |files| {
            let mut steps = ready_script(files);
            steps.push("expect session/prompt".into());
            steps.extend(call.iter().chain(&request).map(send));
            steps.push(wait_file(&files.gate("never")));
            steps
        }) else {
            return;
        };
        let dump = real.until(&["outcome=pending"]);
        let line = entry(&dump, 3);
        assert!(line.ends_with("\"Run command?\""), "the agent's own title: {line}");
        assert!(line.contains(&format!(" command={sent:?} cwd=\"C:")), "{label}: {line}");
        assert!(real.cx.debug_bounds("agent-permission-detail").is_some(), "{label}: the command in the row");
        real.stop();
    }
}

/// The predicted prompt in both forms (Codex's captured `_meta` form, then
/// ACP's `prompt_suggestions_update` with the same text) shows one
/// suggestion button; pressed, it reaches the agent as the next prompt.
#[test]
fn a_prediction_in_both_forms_is_one_button_that_sends_it() {
    let meta = captured(CODEX_SUGGESTION, |message| {
        message["params"]["update"]["_meta"]["promptSuggestions"]["suggestions"].as_array().is_some_and(|all| !all.is_empty())
    })
    .remove(0);
    let text = meta["params"]["update"]["_meta"]["promptSuggestions"]["suggestions"][0]["text"].as_str().unwrap().to_string();
    let standard = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {
        "sessionUpdate": "prompt_suggestions_update", "suggestions": [{"prompt": [{"type": "text", "text": text}]}]}}});
    let Some(mut real) = Real::new("air-suggestion", Some("hi"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            says("listed"),
            stop("end_turn"),
            send(&meta),
            send(&standard),
            "expect session/prompt".into(),
            says("added"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["--- suggestion "]);
    let shown: Vec<&str> = dump.lines().filter(|line| line.starts_with("--- suggestion ")).collect();
    assert_eq!(shown, [format!("--- suggestion {text:?}").as_str()], "{dump}");
    assert!(real.cx.debug_bounds("prompt-ghost").is_some(), "ghost text in the input");
    assert_eq!(real.delivered("suggested"), 1, "{:?}", real.kinds());
    // Tab fills the input with it, and enter sends what the person now has.
    let prompt = real.view.read_with(real.cx, |view, cx| view.focus_handle(cx));
    focus(&mut real, &prompt);
    real.cx.simulate_keystrokes("tab");
    assert_eq!(real.draft(), text);
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"added\""]);
    assert!(!dump.contains("--- suggestion "), "the prediction goes once sent: {dump}");
    assert_eq!(real.prompts_sent(), ["hi".to_string(), text]);
    real.stop();
}

/// Claude's captured commands, most of them skills: the slash list groups
/// its rows under Commands and Skills, and the dump counts the skills.
#[test]
fn skills_are_grouped_in_the_slash_list() {
    let commands = captured(CLAUDE_SKILLS, |message| kind(message) == "available_commands_update").pop().unwrap();
    let listed = commands["params"]["update"]["availableCommands"].as_array().unwrap();
    let skills = listed.iter().filter(|command| command["_meta"]["jetbrains"]["air"]["kind"] == "skill").count();
    assert!(skills > 0 && skills < listed.len(), "both kinds captured");
    let Some(mut real) = Real::new("air-skills", None, None, |files| {
        let mut steps = ready_script(files);
        steps.push(send(&commands));
        steps
    }) else {
        return;
    };
    // The list is cut to fit one event (`acp/limits.rs`), so the count is
    // what the core kept, of which some are skills and some not.
    let dump = real.until(&["--- commands count="]);
    let counts: Vec<usize> = dump
        .lines()
        .find_map(|line| line.strip_prefix("--- commands "))
        .map(|line| line.split(' ').filter_map(|field| field.split_once('=')?.1.parse().ok()).collect())
        .unwrap_or_default();
    assert!(matches!(counts[..], [count, kept] if kept > 0 && kept < count), "{dump}");
    real.cx.simulate_input("/");
    real.until(&["--- completion"]);
    let groups = real.agent.read_with(real.cx, |agent, _| agent.model().completion().map(|completion| completion.groups));
    let Some(Groups::CommandsAndSkills { skills: from }) = groups else { panic!("not grouped: {groups:?}") };
    assert!(from > 0, "the commands come first");
    real.stop();
}
