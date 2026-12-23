//! An agent's slash commands and its session's options on a real core
//! (OpenSpec change `e2e-move-down`, task 3.6): the completion list over
//! the commands the client delivered, Brindle's option commands and
//! Next Agent Mode reaching the agent through the client, the lists again
//! after a second client attaches the session and after a continue, and a
//! profile's starting values set by the core before the first prompt goes.
//! The zone, its script's gates and its dump are [`Real`]'s.

use std::path::Path;

use serde_json::json;

use super::continues::{EXITED, RESUME, continues, initialized, messages, sent_in};
use super::sessions::{WORKING, has_notice, lines, record};
use super::*;
use crate::actions::{AgentContinue, AgentNextMode};
use brindle_remote_protocol::client::{StartingOption, StartingValue};

/// What the dump shows once the agent's two commands are in.
const LISTED: &str = "--- commands count=2";

/// v1's `modes`, in mode `current`: Default and Plan.
fn modes_in(current: &str) -> Value {
    json!({"currentModeId": current, "availableModes": [
        {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]})
}

/// The config options: a model select at `model` and a `fast` toggle `fast`.
fn config_options(model: &str, fast: bool) -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
         "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]},
        {"id": "fast", "name": "Fast", "category": "speed", "type": "boolean", "currentValue": fast}])
}

/// A `send` step of the agent's commands `names`, each with a description.
fn commands_step(names: &[&str]) -> String {
    let commands: Vec<Value> = names.iter().map(|name| json!({"name": name, "description": format!("Runs {name}")})).collect();
    update(&json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}).to_string())
}

/// A `respond` step answering a set with the options at `model` and `fast`.
fn options_answer(model: &str, fast: bool) -> String {
    format!("respond {}", json!({"configOptions": config_options(model, fast)}))
}

/// An agent offering `capabilities` that answers `session/new` with the
/// options in mode `default` (the model at Opus, Fast off) and sends the
/// commands `names`; the test adds the rest.
fn offering(files: &Files, capabilities: &str, names: &[&str]) -> Vec<String> {
    let answer = json!({"sessionId": "s1", "modes": modes_in("default"), "configOptions": config_options("opus", false)});
    let mut steps = initialized(&files.received(), capabilities);
    steps.extend(["expect session/new".into(), format!("respond {answer}"), commands_step(names)]);
    steps
}

/// The `params` of each message of `method` `path`'s agent was sent.
fn params_of(path: &Path, method: &str) -> Vec<Value> {
    record(path).into_iter().filter(|message| message["method"] == method).map(|message| message["params"].clone()).collect()
}

/// The values of option `id` the agent was asked to set, in order.
pub(super) fn config_sets(path: &Path, id: &str) -> Vec<Value> {
    params_of(path, "session/set_config_option").into_iter().filter(|p| p["configId"] == id).map(|p| p["value"].clone()).collect()
}

/// The modes the agent was asked to set, in order.
fn mode_sets(path: &Path) -> Vec<String> {
    params_of(path, "session/set_mode").iter().map(|p| p["modeId"].as_str().unwrap_or_default().to_string()).collect()
}

/// The methods the agent was sent, in order.
fn methods(path: &Path) -> Vec<String> {
    record(path).iter().filter_map(|message| message["method"].as_str().map(str::to_string)).collect()
}

/// The `--- option` line of option `id`, after its `option id="ID" `.
fn option_line<'a>(dump: &'a str, id: &str) -> Option<&'a str> {
    let prefix = format!("--- option id={id:?} ");
    dump.lines().find_map(|line| line.strip_prefix(prefix.as_str()))
}

/// Whether option `id`'s line holds `text`.
fn option_has(dump: &str, id: &str, text: &str) -> bool {
    option_line(dump, id).is_some_and(|line| line.contains(text))
}

/// The `--- completion` line, and the rows after it, the dump's last.
pub(super) fn completion(dump: &str) -> Option<(&str, Vec<&str>)> {
    let mut rest = dump.lines().skip_while(|line| !line.starts_with("--- completion"));
    let head = rest.next()?;
    Some((head, rest.take_while(|line| !line.starts_with("--- ")).collect()))
}

/// The completion rows' labels: each row's text before its first gap.
fn labels(dump: &str) -> Vec<&str> {
    completion(dump).map(|(_, rows)| rows.iter().filter_map(|row| row.split("  ").next()).collect()).unwrap_or_default()
}

/// A starting value of `option`, a text.
fn text_value(option: &str, text: &str) -> StartingOption {
    StartingOption { option: option.into(), value: StartingValue::Text { text: text.into() } }
}

impl Real {
    /// As [`Real::new`], the spawn request carrying the profile's starting
    /// values `options`, as `agent::spawn::agent_spawn_request` puts them
    /// (its unit tests hold the profile's table becoming them).
    fn starting_with(tag: &str, first: &str, options: Vec<StartingOption>, steps: impl FnOnce(&Files) -> Vec<String>) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let files = Files { work: core.work().to_path_buf() };
        let script = core.agent_script(&steps(&files));
        let request = crate::agent::spawn::AgentSpawnRequest { options, ..core.agent_request(&script) };
        let mut real = Self::with_request(core, files, request, Some(first), None);
        real.until_running();
        Some(real)
    }

    /// Empties the prompt input.
    fn clear(&mut self) {
        self.view.update(self.cx, |view, cx| view.prompt.update(cx, |prompt, cx| prompt.set_text("", cx)));
        settle(self.cx);
    }
}

/// `windows-agent-command-completion` (deleted, as the Windows job runs
/// this): the agent's commands, through the client, are the list on
/// `/`, first and before Brindle's; `/co` and down highlight the second,
/// enter takes it, and the prompt goes as `/context now`. During a turn,
/// with a prompt waiting, escape closes the list, tab reaches the queue
/// row, and no cancel goes.
#[test]
fn the_agents_commands_are_listed_and_a_chosen_one_goes_as_a_prompt() {
    let Some(mut real) = Real::new("commands", None, None, |files| {
        let mut steps = offering(files, "{}", &["compact", "context"]);
        steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn")]);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    real.until(&[READY, LISTED]);
    real.cx.simulate_input("/");
    let dump = real.until(&["--- completion"]);
    let (head, rows) = completion(&dump).unwrap();
    assert_eq!(head, "--- completion query=\"\" highlighted=0", "{dump}");
    assert_eq!(rows[..2], ["/compact    Runs compact", "/context    Runs context"], "the agent's first: {dump}");
    assert!(rows.iter().any(|row| row.starts_with("/model")), "and Brindle's: {dump}");
    assert_eq!(real.delivered("commands"), 1, "{:?}", real.kinds());

    real.clear();
    real.cx.simulate_input("/co");
    real.cx.simulate_keystrokes("down");
    let dump = real.until(&["--- completion query=\"co\" highlighted=1"]);
    assert_eq!(completion(&dump).unwrap().1.len(), 2, "only the two commands: {dump}");
    real.cx.simulate_keystrokes("enter");
    settle(real.cx);
    assert_eq!(real.draft(), "/context ");
    real.cx.simulate_input("now");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    assert_eq!(real.prompts_sent(), ["/context now"]);
    assert!(completion(&dump).is_none(), "no list once sent: {dump}");

    real.cx.simulate_input("hi");
    real.cx.simulate_keystrokes("enter");
    real.until(&[WORKING]);
    real.cx.simulate_input("next");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"next\""]);
    real.cx.simulate_input("/co");
    real.until(&["--- completion"]);
    real.cx.simulate_keystrokes("escape");
    let dump = real.until_that("the list closed", |dump| completion(dump).is_none());
    real.cx.simulate_keystrokes("tab");
    assert_eq!(real.focused(), "queued:send-now", "with the list closed, tab is the zone's");
    assert_eq!(field(&dump, "turn"), Some("working"), "{dump}");
    assert_eq!(real.sent("session/cancel"), 0, "a cancel was sent");
    real.stop();
}

/// `agent-option-command`: `/mo` lists `/mode` and `/model`; `/mode `
/// lists the choices, the current one highlighted; `/model gpt` keeps its
/// text with the reason beside it and sends nothing. `/model so` and ` /mode
/// plan` reach the agent through the client as one `set_config_option`
/// (sonnet) and one `set_mode` (plan), with no entry and the input
/// emptied, the zone's options following the answers; ` /compact` reaches
/// the agent as a prompt. During a turn `/mode default` sets at once and
/// queues nothing.
#[test]
fn a_typed_option_command_sets_the_option_and_the_rest_go_to_the_agent() {
    let Some(mut real) = Real::new("opt-cmd", None, None, |files| {
        let mut steps = offering(files, "{}", &["compact", "review"]);
        steps.extend([
            "expect session/set_config_option".into(),
            options_answer("sonnet", false),
            "expect session/set_mode".into(),
            "respond {}".into(),
            "expect session/prompt".into(),
            says("Hello!"),
            stop("end_turn"),
            "expect session/prompt".into(),
            "expect session/set_mode".into(),
            "respond {}".into(),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    let received = real.files.received();
    real.until(&[READY, LISTED]);
    real.cx.simulate_input("/mo");
    let dump = real.until(&["--- completion"]);
    let mut listed = labels(&dump);
    listed.sort_unstable();
    assert_eq!(listed, ["/mode", "/model"], "`/mo` lists: {dump}");

    real.clear();
    real.cx.simulate_input("/mode ");
    let dump = real.until(&["--- completion command=\"mode\""]);
    assert_eq!(completion(&dump), Some(("--- completion command=\"mode\" query=\"\" highlighted=0", vec!["Default", "Plan"])), "{dump}");

    real.clear();
    real.cx.simulate_input("/model gpt");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["has no choice"]);
    assert_eq!(real.draft(), "/model gpt", "the text stays");
    assert!(lines(&dump, "--- prompt ").iter().any(|line| line.contains("refusal=") && line.contains("has no choice")), "{dump}");
    assert!(config_sets(&received, "model").is_empty(), "a set went");

    real.clear();
    real.cx.simulate_input("/model so");
    real.cx.simulate_keystrokes("enter");
    real.until_that("the model at Sonnet", |dump| option_has(dump, "model", "current=\"sonnet\""));
    assert_eq!(real.draft(), "", "the input emptied");
    real.cx.simulate_input(" /mode plan");
    real.cx.simulate_keystrokes("enter");
    real.until_that("the mode at Plan", |dump| option_has(dump, "mode", "current=\"plan\""));
    // Enter would take the highlighted command: escape closes the list.
    real.cx.simulate_input(" /compact");
    real.cx.simulate_keystrokes("escape enter");
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    assert_eq!(config_sets(&received, "model"), [json!("sonnet")]);
    assert_eq!(mode_sets(&received), ["plan"]);
    assert_eq!(real.prompts_sent(), ["/compact"]);
    assert_eq!(messages(&dump), ["user \"/compact\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(real.draft(), "", "the input emptied");
    assert!(real.delivered("options") >= 2, "the answers' options: {:?}", real.kinds());

    // During a turn a set goes at once and nothing is queued.
    real.cx.simulate_input("hi");
    real.cx.simulate_keystrokes("enter");
    real.until(&[WORKING]);
    real.cx.simulate_input("/mode default");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until_that("the mode at Default", |dump| option_has(dump, "mode", "current=\"default\""));
    assert_eq!(mode_sets(&received), ["plan", "default"]);
    assert!(!dump.contains("--- queued"), "something was queued: {dump}");
    assert_eq!(field(&dump, "turn"), Some("working"), "{dump}");
    assert_eq!(real.draft(), "", "the input emptied");
    real.stop();
}

/// `agent-option-command`'s shadowed run: an agent command named `model`
/// is the agent's, Brindle's listed beside it as `/brindle:model`; `/model
/// x` goes to the agent as a prompt, and `/brindle:model so` and
/// `/brindle:mode plan` set the options through the client.
#[test]
fn an_agent_command_named_like_an_option_shadows_brindles() {
    let Some(mut real) = Real::new("shadowed", None, None, |files| {
        let mut steps = offering(files, "{}", &["compact", "model"]);
        steps.extend([
            "expect session/prompt".into(),
            says("Hello!"),
            stop("end_turn"),
            "expect session/set_config_option".into(),
            options_answer("sonnet", false),
            "expect session/set_mode".into(),
            "respond {}".into(),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    let received = real.files.received();
    real.until(&[READY, LISTED]);
    real.cx.simulate_input("/mod");
    let dump = real.until(&["--- completion"]);
    let listed = labels(&dump);
    assert!(["/model", "/brindle:model", "/mode"].iter().all(|label| listed.contains(label)), "{dump}");

    real.clear();
    real.cx.simulate_input("/model x");
    real.cx.simulate_keystrokes("enter");
    real.until(&["agent \"Hello!\"", ENDED]);
    real.cx.simulate_input("/brindle:model so");
    real.cx.simulate_keystrokes("enter");
    real.until_that("the model at Sonnet", |dump| option_has(dump, "model", "current=\"sonnet\""));
    real.cx.simulate_input("/brindle:mode plan");
    real.cx.simulate_keystrokes("enter");
    real.until_that("the mode at Plan", |dump| option_has(dump, "mode", "current=\"plan\""));
    assert_eq!(real.prompts_sent(), ["/model x"], "the agent's command");
    assert_eq!(config_sets(&received, "model"), [json!("sonnet")]);
    assert_eq!(mode_sets(&received), ["plan"]);
    real.stop();
}

/// `agent-option-modes`: an agent offering modes alone shows one option,
/// the mode; Next Agent Mode twice sends `set_mode` plan, then default,
/// wrapping, through the client, each answered change a `Mode:` notice.
#[test]
fn next_mode_steps_the_agents_mode_and_wraps() {
    let Some(mut real) = Real::new("modes", None, None, |files| {
        let mut steps = initialized(&files.received(), "{}");
        let answer = json!({"sessionId": "s1", "modes": modes_in("default")});
        steps.extend(["expect session/new".into(), format!("respond {answer}")]);
        steps.extend(["expect session/set_mode".into(), "respond {}".into(), "expect session/set_mode".into(), "respond {}".into()]);
        steps
    }) else {
        return;
    };
    real.until_that("ready, the mode at Default", |dump| dump.contains(READY) && option_has(dump, "mode", "current=\"default\""));
    real.cx.dispatch_action(AgentNextMode);
    real.until_that("the Plan notice", |dump| has_notice(dump, "Mode: Plan"));
    real.cx.dispatch_action(AgentNextMode);
    let dump = real.until_that("the Default notice", |dump| has_notice(dump, "Mode: Default"));
    assert_eq!(lines(&dump, "--- option ").len(), 1, "one option: {dump}");
    assert!(option_has(&dump, "mode", "current=\"default\""), "{dump}");
    assert_eq!(mode_sets(&real.files.received()), ["plan", "default"]);
    real.stop();
}

/// `agent-option-restore`'s client half (the relaunch's is held by
/// `agent-quit-restore`): a second client attaching the session after the
/// zone let it go as a quit does shows the same commands and option lines,
/// the core's replay carrying both lists, and the agent started once.
#[test]
fn the_lists_show_again_after_another_client_attaches() {
    let Some(mut real) = Real::new("opt-attach", None, None, |files| {
        let mut steps = offering(files, "{}", &["compact", "review"]);
        steps.push(wait_file(&files.gate("never")));
        steps
    }) else {
        return;
    };
    let listed = |dump: &str| -> Vec<String> {
        dump.lines().filter(|line| line.starts_with("--- commands ") || line.starts_with("--- option ")).map(str::to_string).collect()
    };
    let dump = real.until_that("both lists", |dump| dump.contains(READY) && listed(dump).len() == 4);
    let before = listed(&dump);
    real.attach_again(&format!("other-{}", std::process::id()));
    let dump = real.until_that("both lists again", |dump| listed(dump).len() == 4);
    assert_eq!(listed(&dump), before, "{dump}");
    assert_eq!((real.delivered("commands"), real.delivered("options")), (1, 1), "the replay: {:?}", real.kinds());
    assert_eq!(real.sent("initialize"), 1, "the agent was started again");
    real.stop();
}

/// `agent-option-continue`: an exited zone shows no options, no commands
/// and no list on `/`; continued, an agent resuming in Plan brings the
/// lists back through the client, and the core sets the conversation's
/// mode back to Default (one `set_mode`, `session/resume` once), with the
/// set-back notice and no `Mode:` notice.
#[test]
fn a_continue_brings_the_lists_back_and_sets_the_mode_back() {
    let first = |files: &Files| {
        let mut steps = offering(files, RESUME, &["compact", "review"]);
        steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn"), wait_file(&files.gate("exit")), "exit 1".into()]);
        steps
    };
    let next = |files: &Files| {
        let answer = json!({"modes": modes_in("plan"), "configOptions": config_options("opus", false)});
        let mut steps = initialized(&files.second(), RESUME);
        steps.extend(["expect session/resume".into(), format!("respond {answer}"), commands_step(&["compact", "review"])]);
        steps.extend(["expect session/set_mode".into(), "respond {}".into()]);
        steps
    };
    let Some(mut real) = Real::continuing("opt-cont", continues("hi", false), first, next) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED, LISTED]);
    real.open("exit");
    real.until(&[EXITED]);
    real.cx.simulate_input("/");
    let dump = real.until_that("the lists gone", |dump| !dump.contains("--- option ") && !dump.contains("--- commands "));
    assert!(completion(&dump).is_none(), "a list on `/` while exited: {dump}");

    real.clear();
    real.cx.dispatch_action(AgentContinue);
    let dump = real.until(&[READY, LISTED, "it was set back to Default"]);
    assert!(option_line(&dump, "model").is_some(), "the options back: {dump}");
    assert!(option_has(&dump, "mode", "current=\"default\""), "{dump}");
    assert!(!has_notice(&dump, "Mode: "), "a mode notice: {dump}");
    let second = real.files.second();
    assert_eq!(mode_sets(&second), ["default"]);
    assert_eq!(sent_in(&second, "session/resume"), 1, "not continued by resume");
    real.stop();
}

/// `agent-option-defaults`' held run: while a starting value is being set
/// (its answer held), the zone says the agent is starting, with its lists,
/// and the launch's first prompt isn't sent.
#[test]
fn a_starting_value_being_set_holds_the_first_prompt() {
    let Some(mut real) = Real::starting_with("defaults-held", "hi", vec![text_value("mode", "plan")], |files| {
        let mut steps = offering(files, "{}", &["compact", "review"]);
        steps.extend(["expect session/set_mode".into(), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    let received = real.files.received();
    let dump = real.until_that("starting, the mode being set", |dump| {
        dump.contains("state=starting") && dump.contains(LISTED) && mode_sets(&received) == ["plan"]
    });
    assert!(option_has(&dump, "mode", "current=\"default\""), "{dump}");
    assert!(real.prompts_sent().is_empty(), "a prompt was sent");
    real.stop();
}

/// `agent-option-defaults`: with model, fast and mode as starting values
/// (the request in the table's sorted order), the agent is sent
/// `initialize`, `session/new`, the model's set, Fast's, the mode's, then
/// the first prompt; the zone shows Sonnet, Plan and on, a `Mode: Plan`
/// notice, and the turn.
#[test]
fn starting_values_are_set_model_first_before_the_first_prompt() {
    let options = vec![
        StartingOption { option: "fast".into(), value: StartingValue::Flag { on: true } },
        text_value("mode", "Plan"),
        text_value("model", "sonnet"),
    ];
    let Some(mut real) = Real::starting_with("defaults", "hi", options, |files| {
        let mut steps = offering(files, "{}", &["compact", "review"]);
        steps.extend([
            "expect session/set_config_option".into(),
            options_answer("sonnet", false),
            "expect session/set_config_option".into(),
            options_answer("sonnet", true),
            "expect session/set_mode".into(),
            "respond {}".into(),
            "expect session/prompt".into(),
            says("Hello!"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let received = real.files.received();
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    let expected = ["initialize", "session/new", "session/set_config_option", "session/set_config_option", "session/set_mode", "session/prompt"];
    assert_eq!(methods(&received), expected);
    assert_eq!(config_sets(&received, "model"), [json!("sonnet")]);
    assert_eq!(config_sets(&received, "fast"), [json!(true)]);
    assert!(option_has(&dump, "model", "current=\"sonnet\""), "{dump}");
    assert!(option_has(&dump, "mode", "current=\"plan\""), "{dump}");
    assert!(option_has(&dump, "fast", "current=on"), "{dump}");
    assert!(has_notice(&dump, "Mode: Plan"), "no mode notice: {dump}");
    assert_eq!(messages(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    real.stop();
}

/// `agent-option-defaults-refused`: a starting option the agent doesn't
/// offer (`speed`) and a mode it refuses are warning notices ahead of the
/// first prompt, which is still sent and answered; the mode stays Default.
#[test]
fn starting_values_that_cant_be_set_are_notices_before_the_first_prompt() {
    let options = vec![text_value("mode", "plan"), text_value("speed", "fast")];
    let Some(mut real) = Real::starting_with("defaults-no", "hi", options, |files| {
        let mut steps = offering(files, "{}", &["compact", "review"]);
        steps.extend([
            "expect session/set_mode".into(),
            r#"respond-error -32602 "plan mode is off""#.into(),
            "expect session/prompt".into(),
            says("Hello!"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    let logged = entries(&dump);
    let at = |wanted: &[&str]| logged.iter().position(|entry| wanted.iter().all(|part| entry.contains(part)));
    let missing = at(&["notice level=warn", "starting option", "speed", "isn't one the agent offers"]);
    let refused = at(&["notice level=warn", "the agent didn't change Mode to Plan: plan mode is off"]);
    let prompt = at(&["user \"hi\""]);
    assert!(missing.is_some() && refused.is_some() && prompt.is_some() && missing < prompt && refused < prompt, "{dump}");
    assert!(option_has(&dump, "mode", "current=\"default\""), "{dump}");
    assert_eq!(real.prompts_sent(), ["hi"]);
    assert_eq!(messages(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    real.stop();
}
