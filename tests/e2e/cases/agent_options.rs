//! `brindle agent -o KEY=VALUE` (OpenSpec change `agents-option-flags`),
//! where only the launched app shows the whole path: the command line's
//! values reach the terminal server's start, which sets them before the
//! first prompt. (The parsing, the layers and the hand-off are unit tests;
//! a launch's values for its first conversation alone are a `Workspace`
//! test.) The fake ACP agent plays the agent.

use std::path::Path;

use super::agent::{HELLO, Script, says, stop, waited};
use crate::brindle::Run;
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
