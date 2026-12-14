//! `brindle agent -o KEY=VALUE` (OpenSpec change `agents-option-flags`),
//! where only the launched app shows the whole path: the command line's
//! values reach the terminal server's start, which sets them before the
//! first prompt. (The parsing, the layers and the hand-off are unit tests;
//! a launch's values for its first conversation alone are a `Workspace`
//! test.) And a profile's remembered options (OpenSpec change
//! `agents-option-memory`), whose whole path, a choice kept in the state
//! directory across a quit and sent by the next launch, only two launches
//! show. The fake ACP agent plays the agent.

use std::path::Path;

use super::agent::{HELLO, READY, Script, gate, says, stop, waited};
use crate::brindle::{Run, state_dir};
use crate::{Ctx, Outcome, Result, ensure};

/// The modes the fake agent offers at `session/new`.
const MODES: &str =
    r#"{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}]}"#;

/// The requests the agent recorded in `received`, each its method and its
/// params.
fn received(received: &Path) -> Result<Vec<(String, serde_json::Value)>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let mut requests = Vec::new();
    for line in text.lines() {
        let value: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if let Some(method) = value["method"].as_str() {
            requests.push((method.to_string(), value["params"].clone()));
        }
    }
    Ok(requests)
}

/// `agent-option-flags`: `brindle agent Fake -o mode=plan -o speed=fast -p
/// hi`, a profile with no options. The mode's set reaches the agent before
/// the prompt, the zone shows `plan` and the notice for `speed`, which the
/// agent doesn't offer, and the prompt is answered.
pub fn option_flags(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("received.jsonl");
    std::fs::remove_file(&record).ok();
    let profile = Script::initialized(&record, "{}")
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"s1","modes":{MODES}}}"#))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .profile(ctx, "flags")?;
    let out = Run::new(ctx, "flags")
        .config(&profile)
        .agent("Fake")
        .arg("-o")
        .arg("mode=plan")
        .arg("-o")
        .arg("speed=fast")
        .first_prompt("hi")
        .dump_when(&format!("agent {HELLO:?}"))
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    let requests = received(&record)?;
    let methods: Vec<&str> = requests.iter().map(|(method, _)| method.as_str()).collect();
    ensure!(
        methods == ["initialize", "session/new", "session/set_mode", "session/prompt"],
        "the mode set before the prompt: {methods:?}"
    );
    ensure!(requests[2].1["modeId"] == "plan", "the mode asked: {:?}", requests[2].1);
    ensure!(
        out.dump.agent.iter().any(|line| line.starts_with("option ") && line.contains("category=mode") && line.contains("current=\"plan\"")),
        "the zone shows plan: {:?}",
        out.dump.agent
    );
    let entries = out.dump.agent_entries();
    let missed = r#"notice level=warn "the starting option \"speed\" isn't one the agent offers""#;
    ensure!(entries.contains(&missed), "the notice for speed: {entries:?}");
    ensure!(entries.last() == Some(&format!("agent {HELLO:?}").as_str()), "the prompt answered: {entries:?}");
    Ok(Outcome::Pass)
}

/// The fake agent's one option, its model, at `model`.
fn model_offered(model: &str) -> String {
    format!(
        r#"[{{"id":"model","name":"Model","category":"model","type":"select","currentValue":"{model}","options":[{{"value":"sonnet","name":"Sonnet"}},{{"value":"opus","name":"Opus"}}]}}]"#
    )
}

/// `agent-option-memory`: a profile with `remember_options = true`. In the
/// first launch the user sets the model to Opus in the options palette,
/// the agent confirms it, and Brindle quits; `agent-options.toml` then
/// holds it, and a `--no-restore` launch of the profile sets it before the
/// first prompt.
pub fn option_memory(ctx: &Ctx) -> Result<Outcome> {
    let (first, second) = (ctx.dir.join("first.jsonl"), ctx.dir.join("second.jsonl"));
    for record in [&first, &second] {
        std::fs::remove_file(record).ok();
    }
    let remembering = "remember_options = true\n";
    let chooser = Script::initialized(&first, "{}")
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"s1","configOptions":{}}}"#, model_offered("sonnet")))
        .step("expect session/set_config_option")
        .step(format!(r#"respond {{"configOptions":{}}}"#, model_offered("opus")))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "chooser")?
        + remembering;
    // The palette's one row is the model, whose choices open at Sonnet:
    // down to Opus sets it.
    Run::new(ctx, "chooser")
        .config(&chooser)
        .agent("Fake")
        .wait_for(READY)
        .action("agent_options")
        .action("picker_confirm")
        .key("down")
        .action("picker_confirm")
        .wait_for("current=\"opus\"")
        .action("quit")
        .expect_exit()
        .dump_at(15.0)
        .run()?;
    let kept = std::fs::read_to_string(state_dir(ctx).join("agent-options.toml"))
        .map_err(|e| format!("reading agent-options.toml: {e}"))?;
    ensure!(
        kept.contains("name = \"Fake\"") && kept.contains("options = { model = \"opus\" }"),
        "the file holds the model: {kept}"
    );

    let starter = Script::initialized(&second, "{}")
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"s1","configOptions":{}}}"#, model_offered("sonnet")))
        .step("expect session/set_config_option")
        .step(format!(r#"respond {{"configOptions":{}}}"#, model_offered("opus")))
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .profile(ctx, "starter")?
        + remembering;
    let out = Run::new(ctx, "starter")
        .config(&starter)
        .agent("Fake")
        .first_prompt("hi")
        .dump_when(&format!("agent {HELLO:?}"))
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    let requests = received(&second)?;
    let methods: Vec<&str> = requests.iter().map(|(method, _)| method.as_str()).collect();
    ensure!(
        methods == ["initialize", "session/new", "session/set_config_option", "session/prompt"],
        "the model set before the prompt: {methods:?}"
    );
    ensure!(
        requests[2].1["configId"] == "model" && requests[2].1["value"] == "opus",
        "the model asked: {:?}",
        requests[2].1
    );
    Ok(Outcome::Pass)
}
