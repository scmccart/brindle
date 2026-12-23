//! A prompt's attachments (OpenSpec change `agents-prompt-context`): a
//! terminal's last command's output sent to an agent zone and restored,
//! and an `@` word's file on Windows. The queue, the settings, a long
//! output's link, and the `@` word on Linux are
//! `src/agent/view/tests/real_core/attach.rs`'s; a file attached by its
//! path, the output's target, the notices when there is none, and the
//! bounds `src/workspace/window_tests/agents.rs`'s. The agent zones run
//! the fake ACP agent (`Case::needs_fake_agent`), which records the
//! `session/prompt` parts it was sent; the kept texts are read from the
//! case's cache directory (`common::server::cache_dir`).

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::agent::{READY, Script, gate, says, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// An agent that takes embedded context, as every captured agent does.
pub(super) const EMBEDS: &str = r#"{"promptCapabilities":{"embeddedContext":true}}"#;

/// An agent named `name` that records what it is sent in `received`,
/// takes embedded context and is ready at once.
pub(super) fn ready(received: &Path, name: &str) -> Script {
    Script(vec![
        format!("record {}", received.display()),
        "expect initialize".into(),
        format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"{name}","version":"1.0"}},"agentCapabilities":{EMBEDS}}}"#
        ),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
    ])
}

/// `script`'s agent answering each of `turns` prompts with `Hello!`
/// (`agent::answered`). Only `win.rs`'s cases use it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn answering(script: Script, turns: usize) -> Script {
    (0..turns).fold(script, |script, _| script.step("expect session/prompt").step(says("Hello!")).step(stop("end_turn")))
}

/// An agent profile `name` running `script` from `LABEL.script`, as TOML
/// for the test config.
pub(super) fn profile(ctx: &Ctx, name: &str, label: &str, script: Script) -> Result<String> {
    let path = script.write(ctx, label)?;
    Ok(format!(
        "\n[[profiles]]\nname = \"{name}\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\n",
        ctx.fake_agent.display(),
        path.display()
    ))
}

/// The Shell profile's bash with Brindle's integration loaded and a plain
/// prompt, so a command's output is marked.
fn integrated(ctx: &Ctx) -> String {
    format!("PS1='$ '; eval \"$({} --shell-integration bash)\"; clear\r", ctx.bin.display())
}

/// A new Shell tab (tab `tab` once open) with integration, running
/// `command` until its output shows `shown`; then Send Last Command Output
/// to Agent.
pub(super) fn send_output<'a>(ctx: &Ctx, run: Run<'a>, first: bool, tab: usize, command: &str, shown: &str) -> Run<'a> {
    let run = if first { run.action("new_tab").send(&integrated(ctx)) } else { run.action(&format!("activate_tab_{tab}")) };
    run.send(&format!("{command}\r")).wait_for(shown).action("send_last_output_to_agent")
}

/// Attach File… with `path` typed into its prompt. Only `win.rs`'s cases
/// use it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn attach_file<'a>(run: Run<'a>, path: &str) -> Run<'a> {
    run.action("agent_attach_file").send(path).action("picker_confirm")
}

/// The parts of each `session/prompt` the agent recording in `received`
/// was sent, in order.
pub(super) fn prompt_parts(received: &Path) -> Result<Vec<Vec<Value>>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let mut prompts = Vec::new();
    for line in text.lines() {
        let value: Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if value["method"] == "session/prompt" {
            prompts.push(value["params"]["prompt"].as_array().cloned().unwrap_or_default());
        }
    }
    Ok(prompts)
}

/// Every kept text file under `root` (each store's files but its
/// `expires` marker), sorted.
fn kept_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(stores) = std::fs::read_dir(root) else { return files };
    for store in stores.flatten() {
        let Ok(entries) = std::fs::read_dir(store.path()) else { continue };
        files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n != "expires")));
    }
    files.sort();
    files
}

/// The case's default attachments directory.
fn attachments_root(ctx: &Ctx) -> PathBuf {
    crate::common::server::cache_dir(&ctx.server_dir).join("attachments")
}

/// The texts kept under `root`, sorted.
fn kept_texts(root: &Path) -> Vec<String> {
    let mut texts: Vec<String> = kept_files(root).iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect();
    texts.sort();
    texts
}

/// A prompt part of `kind` (`text`, `resource`, `resource_link`). Only
/// `win.rs`'s cases use it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn parts_of<'a>(parts: &'a [Value], kind: &str) -> Vec<&'a Value> {
    parts.iter().filter(|part| part["type"] == kind).collect()
}

/// The spec's restore: quit with a sent prompt's attachment in the
/// conversation and a waiting prompt's; the relaunched zone shows both,
/// and the session's attachment directory still holds their texts.
// Holds the join for: terminal-to-agent-output (docs/reference/e2e-audit-ledger.md).
pub fn restore(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("restore.jsonl");
    let script = ready(&received, "Fake Agent")
        .step("expect session/prompt")
        .step(format!("wait-file {}", gate(ctx, "never").display()));
    let config = profile(ctx, "Fake", "restore", script)?;
    let waiting = "queued waiting attachments=1 \"two\"";
    let run = Run::new(ctx, "live").config(&config).agent("Fake").keep_detached().wait_for(READY);
    // Streaming only once `one` is answered: enter sends nothing before.
    let run = send_output(ctx, run, true, 2, "echo a-$((0+1))", "a-1").send("one").key("enter").wait_for("--- prompt status=streaming");
    let out = send_output(ctx, run, false, 2, "echo b-$((1+1))", "b-2")
        .send("two")
        .key("enter")
        .dump_when(waiting)
        .dump_at(18.0)
        .run()?;
    waited(&out)?;
    let out = Run::new(ctx, "restored").config(&config).restore().dump_when(waiting).dump_at(6.0).run()?;
    waited(&out)?;
    ensure!(out.dump.agent_entry(1) == Some("user attachments=1 \"one\""), "restored: entries {:?}", out.dump.agent);
    let attached = out.dump.agent_attached(1);
    ensure!(
        attached.len() == 1 && attached[0].ends_with(r#"name="echo a-$((0+1))" bytes=3 state=closed"#),
        "restored: attached {attached:?}"
    );
    let root = attachments_root(ctx);
    ensure!(kept_texts(&root) == ["a-1", "b-2"], "restored: kept {:?}", kept_files(&root));
    ensure!(prompt_parts(&received)?.len() == 1, "restored: prompts {:?}", prompt_parts(&received)?);
    Ok(Outcome::Pass)
}

/// The dump parser's attachment lines (`--self-test`).
pub fn self_test() -> Result {
    let dump = crate::brindle::Dump::parse(concat!(
        "--- tab 1 \"Fake Agent\" (active)\n",
        "--- agent zone=1 state=ready\n",
        "--- entry 1 user attachments=2 \"why?\"\n",
        "--- attached entry=1 index=0 kind=text id=3 name=\"cargo test\" bytes=6 state=closed\n",
        "--- attached entry=1 index=1 kind=link path=\"src/a.rs\" name=\"a.rs\"\n",
        "--- conversation entries=1 at=end earlier=none\n",
        "--- draft index=0 kind=link path=\"b.rs\" name=\"b.rs\"\n",
        "--- prompt status=ready\n",
    ));
    ensure!(
        dump.agent_attached(1)
            == [
                "index=0 kind=text id=3 name=\"cargo test\" bytes=6 state=closed",
                "index=1 kind=link path=\"src/a.rs\" name=\"a.rs\""
            ],
        "attached {:?}",
        dump.agent
    );
    ensure!(dump.agent_draft() == ["index=0 kind=link path=\"b.rs\" name=\"b.rs\""], "draft {:?}", dump.agent);
    ensure!(dump.agent_entry(1) == Some("user attachments=2 \"why?\""), "entry {:?}", dump.agent);
    Ok(())
}
