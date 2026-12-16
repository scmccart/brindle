//! The agent zone's start (OpenSpec change `agents-fast-start`), where only
//! the launched app shows the result: a prompt typed while the agent starts
//! is queued and sent once it is ready, and the startup block's steps follow
//! the start. (The model's rules and the view's rows are unit and view
//! tests; the core's queue is a real-role test.) The fake ACP agent plays
//! the agent, gated by files the case creates.

use std::path::{Path, PathBuf};

use super::agent::{HELLO, Script, gate, says, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// The `Fake` profile running `script`, with `options` as its `options`
/// table's body (empty for none).
fn profile(ctx: &Ctx, script: &Path, options: &str) -> String {
    let options = if options.is_empty() { String::new() } else { format!("options = {{ {options} }}\n") };
    format!(
        "\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\n{options}",
        ctx.fake_agent.display(),
        script.display()
    )
}

/// The `Fake` profile running `script` through `cmd /c`, as a Windows
/// agent installed as a batch file runs; only `win.rs`'s case uses it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn cmd_profile(ctx: &Ctx, script: &Path) -> String {
    format!(
        "\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = 'cmd'\nargs = ['/c', '{}', '{}']\n",
        ctx.fake_agent.display(),
        script.display()
    )
}

/// The methods the agent was sent, in order, from its record.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn methods(received: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let mut methods = Vec::new();
    for line in text.lines() {
        let value: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if let Some(method) = value["method"].as_str() {
            methods.push(method.to_string());
        }
    }
    Ok(methods)
}

/// Creates `file`, which opens the gate a fake agent's `wait-file` waits on.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn open(file: &Path) -> Result {
    std::fs::write(file, "").map_err(|e| format!("opening the gate {}: {e}", file.display()))?;
    Ok(())
}

/// An agent held before it answers `initialize` until `gate_file` exists,
/// then ready, answering its first prompt with [`HELLO`].
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn held_at_initialize(received: &Path, gate_file: &Path) -> Script {
    Script(vec![
        format!("record {}", received.display()),
        format!("wait-file {}", gate_file.display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        "expect session/prompt".into(),
        says(HELLO),
        stop("end_turn"),
    ])
}

/// `agent-type-while-starting`: with the agent held before `initialize`,
/// a prompt typed and sent shows as waiting while the dump says the input
/// is `starting` and the launching step runs; once the gate opens the
/// prompt is sent after `session/new`, once, and answered.
pub fn type_while_starting(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let closed = gate(ctx, "never");
    let script = held_at_initialize(&received, &closed).write(ctx, "held")?;
    let out = Run::new(ctx, "held")
        .config(&profile(ctx, &script, ""))
        .agent("Fake")
        .send("early")
        .key("enter")
        .dump_when("queued waiting \"early\"")
        .dump_at(10.0)
        .run()?;
    waited(&out)?;
    ensure!(
        matches!(out.dump.agent_field("state"), Some("connecting" | "starting")),
        "the agent hasn't answered: {:?}",
        out.dump.agent
    );
    let steps = out.dump.agent_startup();
    ensure!(
        steps.iter().any(|step| step.starts_with("step=launching state=running")),
        "the launching step runs: {steps:?}"
    );
    ensure!(out.dump.agent.iter().any(|line| line == "prompt status=starting"), "the input takes typing: {:?}", out.dump.agent);
    ensure!(out.dump.agent_entries().is_empty(), "nothing in the conversation yet: {:?}", out.dump.agent);

    let received = ctx.dir.join("open.jsonl");
    let opened = gate(ctx, "open");
    let script = held_at_initialize(&received, &opened).write(ctx, "open")?;
    let out = Run::new(ctx, "open")
        .config(&profile(ctx, &script, ""))
        .agent("Fake")
        .send("early")
        .key("enter")
        .call_at(3.0, move |_| open(&opened))
        .dump_at(8.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.agent_entries() == ["user \"early\"", "agent \"Hello!\""], "entries: {:?}", out.dump.agent);
    ensure!(out.dump.agent_startup().is_empty(), "the startup block is gone: {:?}", out.dump.agent_startup());
    ensure!(methods(&received)? == ["initialize", "session/new", "session/prompt"], "methods: {:?}", methods(&received)?);
    Ok(Outcome::Pass)
}

/// The modes a fake agent offers at `session/new`.
const MODES: &str =
    r#"{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}]}"#;

/// `agent-start-stages`: a profile with `options = { mode = "plan" }` and an
/// agent held at `session/new` and at the mode's set shows the opening step
/// with the pending option, then the applying step, then neither once ready.
pub fn start_stages(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("stages.jsonl");
    let (new_gate, mode_gate): (PathBuf, PathBuf) = (gate(ctx, "new"), gate(ctx, "mode"));
    let script = Script(vec![
        format!("record {}", received.display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        format!("wait-file {}", new_gate.display()),
        format!(r#"respond {{"sessionId":"s1","modes":{MODES}}}"#),
        "expect session/set_mode".into(),
        format!("wait-file {}", mode_gate.display()),
        "respond {}".into(),
    ])
    .write(ctx, "stages")?;
    // Each run's agent is its own (`agents-shared-process`, task 6.3): a
    // launch would otherwise join the agent process the run before left.
    let profile = |ctx: &Ctx, script: &Path| super::agent::alone(profile(ctx, script, r#"mode = "plan""#));
    let opening = Run::new(ctx, "opening")
        .config(&profile(ctx, &script))
        .agent("Fake")
        .dump_when("step=opening state=running")
        .dump_at(10.0)
        .run()?;
    waited(&opening)?;
    // The agent answers `session/new` once its gate exists, and the mode's
    // set once the second does: each later run starts with its gate open.
    open(&new_gate)?;
    ensure!(
        opening.dump.agent_pending_options() == ["key=\"mode\" value=\"plan\""],
        "the pending option: {:?}",
        opening.dump.agent_pending_options()
    );
    let applying = Run::new(ctx, "applying")
        .config(&profile(ctx, &script))
        .agent("Fake")
        .dump_when("step=applying state=running")
        .dump_at(10.0)
        .run()?;
    waited(&applying)?;
    open(&mode_gate)?;
    let steps = applying.dump.agent_startup();
    ensure!(
        steps.iter().any(|step| step.starts_with("step=applying state=running")),
        "the applying step runs: {steps:?}"
    );
    ensure!(
        steps.iter().any(|step| step.starts_with("step=launching state=done")),
        "the launching step is done: {steps:?}"
    );
    let ready = Run::new(ctx, "ready")
        .config(&profile(ctx, &script))
        .agent("Fake")
        .dump_when("state=ready")
        .dump_at(10.0)
        .run()?;
    waited(&ready)?;
    ensure!(ready.dump.agent_startup().is_empty(), "no startup lines once ready: {:?}", ready.dump.agent_startup());
    ensure!(ready.dump.agent_pending_options().is_empty(), "no pending option: {:?}", ready.dump.agent_pending_options());
    Ok(Outcome::Pass)
}
