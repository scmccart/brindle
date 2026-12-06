//! An agent's slash commands and its session's options (OpenSpec change
//! `agents-commands`): the completion list above the prompt input on
//! Windows, the options palette, the refusals, and the values set back on a
//! continue, each played by the fake ACP agent. The option commands, Next
//! Agent Mode, the lists after an attach and a continue, and the starting
//! values are `src/agent/view/tests/real_core/options.rs`'s.

use std::path::Path;

use serde_json::{Value, json};

use super::agent::{
    EXITED, READY, RESUME, Script, answered, continued, from_shell, gate, has_notice, prompts_sent, recorded_count,
    records, says, stop, touch, waited,
};
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// What `--wait-for` waits for while a turn runs.
const WORKING: &str = "turn=working";

/// What `--wait-for` waits for once the agent's lists are in: its two
/// commands and the model option at Opus.
const LISTED: &str = "commands count=2";

/// How long a notice shows on the window's config line
/// (`workspace::notices::NOTICE_LIFETIME`, 10 s), on Brindle's own clock;
/// the dump comes this long after the last step, well within it.
const NOTICE_SHOWN: f64 = 3.0;

/// A `send` step of a `session/update` whose `update` is `update`.
fn update(update: Value) -> String {
    format!("send {}", json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}))
}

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
    let commands: Vec<Value> =
        names.iter().map(|name| json!({"name": name, "description": format!("Runs {name}")})).collect();
    update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}))
}

/// An agent offering `capabilities` that answers `session/new` with the
/// options in mode `default` (the model at Opus, Fast off) and sends the
/// commands `names`; the case adds the rest.
fn offering(received: &Path, capabilities: &str, names: &[&str]) -> Script {
    let answer = json!({"sessionId": "s1", "modes": modes_in("default"), "configOptions": config_options("opus", false)});
    Script::initialized(received, capabilities)
        .step("expect session/new")
        .step(format!("respond {answer}"))
        .step(commands_step(names))
}

/// The `--- option` line of option `id`, without its `option id="ID" `.
fn option_line<'a>(out: &'a Output, id: &str) -> Option<&'a str> {
    let prefix = format!("option id={id:?} ");
    out.dump.agent.iter().find_map(|line| line.strip_prefix(prefix.as_str()))
}

/// The `--- completion` line, without its `completion`.
fn completion(out: &Output) -> Option<&str> {
    out.dump.agent.iter().find_map(|line| line.strip_prefix("completion"))
}

/// The `params` of each message with `method` the agent's record holds.
fn params_of(received: &Path, method: &str) -> Result<Vec<Value>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let mut found = Vec::new();
    for line in text.lines() {
        let value: Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if value["method"] == method {
            found.push(value["params"].clone());
        }
    }
    Ok(found)
}

/// The values of option `config` the agent was asked to set, in order.
fn config_sets(received: &Path, config: &str) -> Result<Vec<Value>> {
    let sets = params_of(received, "session/set_config_option")?;
    Ok(sets.into_iter().filter(|p| p["configId"] == config).map(|p| p["value"].clone()).collect())
}

/// The modes the agent was asked to set, in order.
fn mode_sets(received: &Path) -> Result<Vec<String>> {
    let sets = params_of(received, "session/set_mode")?;
    Ok(sets.iter().map(|p| p["modeId"].as_str().unwrap_or_default().to_string()).collect())
}

/// 7.1: `/` lists the commands, typing narrows them, down and enter take
/// one (its name and a space written in, the list gone), and enter then
/// sends `/name …` as a prompt. During a turn, escape closes the list and
/// the turn goes on, and tab, with no list, moves focus to the queue row.
/// Only Windows runs it (`windows-agent-command-completion`): on Linux,
/// `agent-command-completion` moved to `src/agent/view/tests.rs`'s
/// `the_command_list_takes_the_prompt_inputs_keys`, and its client share
/// to `src/agent/view/tests/real_core/options.rs`'s
/// `the_agents_commands_are_listed_and_a_chosen_one_goes_as_a_prompt`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn command_completion(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = offering(&received, "{}", &["compact", "context"])
        .step("expect session/prompt")
        .step(says("Hello!"))
        .step(stop("end_turn"))
        .profile(ctx, "completion")?;
    let started = |label| Run::new(ctx, label).config(&profile).agent("Fake").wait_for(READY).wait_for(LISTED);

    let out = started("slash").send("/").dump_at(6.0).run()?;
    waited(&out)?;
    ensure!(completion(&out) == Some(" query=\"\" highlighted=0"), "the list on `/`: {:?}", out.dump.agent);
    ensure!(
        out.dump.completion_rows.iter().take(2).eq(["/compact    Runs compact", "/context    Runs context"].iter()),
        "the agent's commands first: {:?}",
        out.dump.completion_rows
    );
    ensure!(out.dump.completion_rows.iter().any(|row| row.starts_with("/model")), "and Brindle's: {:?}", out.dump.completion_rows);

    let out = started("narrow").send("/co").key("down").dump_at(7.0).run()?;
    waited(&out)?;
    ensure!(completion(&out) == Some(" query=\"co\" highlighted=1"), "narrowed, down once: {:?}", out.dump.agent);
    ensure!(out.dump.completion_rows.len() == 2, "only the two commands: {:?}", out.dump.completion_rows);

    let out = started("send")
        .send("/co")
        .key("down")
        .key("enter")
        .send("now")
        .key("enter")
        .dump_when(&answered())
        .dump_at(12.0)
        .run()?;
    waited(&out)?;
    ensure!(prompts_sent(&received)? == ["/context now"], "sent: {:?}", prompts_sent(&received)?);
    ensure!(completion(&out).is_none(), "no list once sent: {:?}", out.dump.agent);

    let held = ctx.dir.join("held.jsonl");
    let profile = offering(&held, "{}", &["compact", "context"])
        .step("expect session/prompt")
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "held")?;
    let out = Run::new(ctx, "escape")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(WORKING)
        .wait_for(LISTED)
        .send("next")
        .key("enter")
        .wait_for("queued waiting")
        .send("/co")
        .key("escape")
        .key("tab")
        .dump_at(10.0)
        .run()?;
    waited(&out)?;
    ensure!(completion(&out).is_none(), "escape closed the list: {:?}", out.dump.agent);
    // With the list closed, tab is the zone's again: the queue row's button.
    ensure!(out.dump.focus_stop.as_deref() == Some("queued:remove"), "tab: {:?}", out.dump.focus_stop);
    ensure!(out.dump.agent_field("turn") == Some("working"), "the turn goes on: {:?}", out.dump.agent);
    ensure!(recorded_count(&held, "session/cancel") == 0, "a cancel was sent");
    Ok(Outcome::Pass)
}

/// The options palette's steps choosing Sonnet: its rows are Mode, Model,
/// Fast; down to Model opens its choices, down to Sonnet sets it.
fn chosen(run: Run<'_>) -> Run<'_> {
    run.action("agent_options").key("down").action("picker_confirm").key("down").action("picker_confirm")
}

/// 7.2: the options in the dump; `agent_options` lists them, a select's row
/// lists its choices, and a choice sets it: the value changes only once
/// the agent answers (held behind a gate), and the options follow an
/// update the agent sends on its own.
pub fn option_set(ctx: &Ctx) -> Result<Outcome> {
    let go = gate(ctx, "answer");
    let script = |received: &Path| {
        offering(received, "{}", &["compact", "review"])
            .step("expect session/set_config_option")
            .step(format!("wait-file {}", go.display()))
            .step(format!("respond {}", json!({"configOptions": config_options("sonnet", false)})))
            .step(update(json!({"sessionUpdate": "config_option_update", "configOptions": config_options("sonnet", true)})))
    };
    let received = ctx.dir.join("held.jsonl");
    let profile = script(&received).profile(ctx, "held")?;
    std::fs::remove_file(&go).ok();
    let out = Run::new(ctx, "listed")
        .config(&profile)
        .agent("Fake")
        .wait_for(READY)
        .wait_for(LISTED)
        .action("agent_options")
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    ensure!(
        option_line(&out, "mode") == Some("category=mode kind=select current=\"default\" name=\"Mode\" choices=2"),
        "mode: {:?}",
        out.dump.agent
    );
    ensure!(
        option_line(&out, "model") == Some("category=model kind=select current=\"opus\" name=\"Model\" choices=2"),
        "model: {:?}",
        out.dump.agent
    );
    ensure!(
        option_line(&out, "fast") == Some("category=other:speed kind=toggle current=off name=\"Fast\""),
        "fast: {:?}",
        out.dump.agent
    );
    let rows: Vec<&str> = out.dump.palette.iter().skip(1).map(String::as_str).collect();
    ensure!(rows == ["Mode: Default", "Model: Opus", "Fast: off"], "the palette: {:?}", out.dump.palette);

    let out = chosen(Run::new(ctx, "held").config(&profile).agent("Fake").wait_for(READY).wait_for(LISTED))
        .dump_at(9.0)
        .run()?;
    waited(&out)?;
    ensure!(config_sets(&received, "model")? == [json!("sonnet")], "{:?}", config_sets(&received, "model")?);
    ensure!(option_line(&out, "model").is_some_and(|line| line.contains("current=\"opus\"")), "before the answer: {:?}", out.dump.agent);
    ensure!(out.dump.palette.is_empty(), "the palette closed: {:?}", out.dump.palette);

    let received = ctx.dir.join("answered.jsonl");
    let profile = script(&received).profile(ctx, "answered")?;
    let run = chosen(Run::new(ctx, "answered").config(&profile).agent("Fake").wait_for(READY).wait_for(LISTED));
    let out = from_shell(run, &touch(&go), true).wait_for("current=\"sonnet\"").wait_for("current=on").dump_at(14.0).run()?;
    waited(&out)?;
    ensure!(option_line(&out, "model").is_some_and(|line| line.contains("current=\"sonnet\"")), "{:?}", out.dump.agent);
    ensure!(option_line(&out, "fast").is_some_and(|line| line.contains("current=on")), "the agent's own update: {:?}", out.dump.agent);
    Ok(Outcome::Pass)
}

/// 7.4: a second set while one is unanswered is refused by the server,
/// its reason on the window's config line; the agent's own refusal is a
/// notice in the conversation, the value unchanged.
pub fn option_refused(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("held.jsonl");
    let profile = offering(&received, "{}", &["compact", "review"])
        .step("expect session/set_config_option")
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "held")?;
    let out = Run::new(ctx, "second")
        .config(&profile)
        .agent("Fake")
        .wait_for(READY)
        .wait_for(LISTED)
        .send("/model sonnet")
        .key("enter")
        .send("/mode plan")
        .key("enter")
        .dump_after_last_step(NOTICE_SHOWN)
        .run()?;
    waited(&out)?;
    let line = out.dump.config.as_deref().unwrap_or_default();
    ensure!(
        line.contains("Mode wasn't changed") && line.contains("hasn't been answered yet"),
        "config line {:?}",
        out.dump.config
    );
    ensure!(mode_sets(&received)?.is_empty(), "the second set reached the agent");

    let received = ctx.dir.join("refused.jsonl");
    let profile = offering(&received, "{}", &["compact", "review"])
        .step("expect session/set_config_option")
        .step(r#"respond-error -32602 "model unavailable""#)
        .profile(ctx, "refused")?;
    let out = Run::new(ctx, "agent")
        .config(&profile)
        .agent("Fake")
        .wait_for(READY)
        .wait_for(LISTED)
        .send("/model sonnet")
        .key("enter")
        .dump_when("model unavailable")
        .dump_at(8.0)
        .run()?;
    waited(&out)?;
    ensure!(has_notice(&out, "didn't change Model") && has_notice(&out, "model unavailable"), "{:?}", out.dump.agent);
    ensure!(option_line(&out, "model").is_some_and(|line| line.contains("current=\"opus\"")), "{:?}", out.dump.agent);
    Ok(Outcome::Pass)
}

/// agents-option-restore 3.2: the user sets the model in the options
/// palette and steps the mode, the agent exits, and Continue conversation
/// starts one that answers `session/resume` with its own defaults: the
/// server sets the model, then the mode, back before the agent is ready,
/// the zone's options show Sonnet and Plan, and the conversation says
/// both were set back, with no second `Mode:` notice.
pub fn option_set_back(ctx: &Ctx) -> Result<Outcome> {
    let go = gate(ctx, "exit");
    let first = |received: &Path| {
        offering(received, RESUME, &["compact", "review"])
            .step("expect session/prompt")
            .step(says("Hello!"))
            .step(stop("end_turn"))
            .step("expect session/set_config_option")
            .step(format!("respond {}", json!({"configOptions": config_options("sonnet", false)})))
            .step("expect session/set_mode")
            .step("respond {}")
            .step(format!("wait-file {}", go.display()))
            .step("exit 1")
    };
    let next = |received: &Path| {
        let answer = json!({"modes": modes_in("default"), "configOptions": config_options("opus", false)});
        Script::initialized(received, RESUME)
            .step("expect session/resume")
            .step(format!("respond {answer}"))
            .step(commands_step(&["compact", "review"]))
            .step("expect session/set_config_option")
            .step(format!("respond {}", json!({"configOptions": config_options("sonnet", false)})))
            .step("expect session/set_mode")
            .step("respond {}")
    };

    let (one, two) = records(ctx);
    let (profile, swap) = continued(ctx, first(&one), next(&two), &touch(&go))?;
    let run = Run::new(ctx, "continued").config(&profile).agent("Fake").first_prompt("hi").wait_for(&answered());
    let run = chosen(run).wait_for("current=\"sonnet\"").action("agent_next_mode").wait_for("current=\"plan\"");
    let out = from_shell(run, &swap, true)
        .wait_for(EXITED)
        .action("agent_continue")
        .wait_for(READY)
        .wait_for("it was set back to Plan")
        .dump_at(18.0)
        .run()?;
    waited(&out)?;
    ensure!(config_sets(&one, "model")? == [json!("sonnet")], "the user's set: {:?}", config_sets(&one, "model")?);
    ensure!(mode_sets(&one)? == ["plan"], "the user's mode: {:?}", mode_sets(&one)?);
    let methods = methods_sent(&two)?;
    let expected = ["initialize", "session/resume", "session/set_config_option", "session/set_mode"];
    ensure!(methods == expected, "methods: {methods:?}");
    ensure!(config_sets(&two, "model")? == [json!("sonnet")], "{:?}", config_sets(&two, "model")?);
    ensure!(mode_sets(&two)? == ["plan"], "{:?}", mode_sets(&two)?);
    ensure!(out.dump.agent_field("state") == Some("ready"), "agent: {:?}", out.dump.agent);
    ensure!(option_line(&out, "model").is_some_and(|line| line.contains("current=\"sonnet\"")), "{:?}", out.dump.agent);
    ensure!(option_line(&out, "mode").is_some_and(|line| line.contains("current=\"plan\"")), "{:?}", out.dump.agent);
    ensure!(
        has_notice(&out, "the agent didn't keep the conversation's Model; it was set back to Sonnet"),
        "{:?}",
        out.dump.agent
    );
    ensure!(
        has_notice(&out, "the agent didn't keep the conversation's Mode; it was set back to Plan"),
        "{:?}",
        out.dump.agent
    );
    let modes = out.dump.agent_entries().into_iter().filter(|e| e.starts_with("notice ") && e.contains("Mode: ")).count();
    ensure!(modes == 1, "the user's mode notice alone: {:?}", out.dump.agent);
    Ok(Outcome::Pass)
}

/// The methods the agent was sent, in order, from its record.
fn methods_sent(received: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let mut methods = Vec::new();
    for line in text.lines() {
        let value: Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if let Some(method) = value["method"].as_str() {
            methods.push(method.to_string());
        }
    }
    Ok(methods)
}
