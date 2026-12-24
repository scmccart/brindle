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
/// (`agent::answered`).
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

/// `agents-prompt-paste-attachment` 6.1: a shell's 301 lines of output
/// copied (`copy_last_output`) and pasted into the agent zone's prompt after
/// `look at ` is attached as `pasted text`, its marker in the text; after
/// the rest of the sentence and enter the agent gets the text before the
/// marker, the attachment as embedded text, then the text after, and the
/// user entry lists it at its place. Pasting twice with nothing between puts
/// the lines in the prompt and no attachment in the draft.
pub fn paste_attach(ctx: &Ctx) -> Result<Outcome> {
    let load = integrated(ctx);
    // 1 to 300 and a line of `done-5`, the last line end copied off: 1,098 bytes.
    paste_attach_in(ctx, PasteIn { load: &load, tab_ready: None, command: "seq 1 300; echo done-$((2+3))\r", shown: "done-5", bytes: Some(1098) })
}

/// How [`paste_attach_in`] makes the output it pastes: the shell's
/// integration (typed first), the text its tab shows once it is ready for
/// it, the command that prints 301 lines ending in `shown`, and the
/// attachment's size when the platform's line ends make it known.
pub(super) struct PasteIn<'a> {
    pub load: &'a str,
    pub tab_ready: Option<&'a str>,
    pub command: &'a str,
    pub shown: &'a str,
    pub bytes: Option<usize>,
}

/// A run of the agent zone (tab 1) that opens a shell tab, prints the
/// output [`PasteIn`] names there, copies it, and comes back to the agent.
fn copied<'a>(ctx: &'a Ctx, config: &'a str, shell: &PasteIn<'_>, label: &'static str) -> Run<'a> {
    let run = Run::new(ctx, label).config(config).agent("Fake").wait_for(READY).action("new_tab");
    let run = match shell.tab_ready {
        Some(ready) => run.wait_for(ready),
        None => run,
    };
    run.send(shell.load).send(shell.command).wait_for(shell.shown).action("copy_last_output").action("activate_tab_1")
}

/// `look at `, a paste, and ` and fix it`, typed into the agent's prompt.
fn typed(run: Run<'_>) -> Run<'_> {
    run.send("look at ").action("text_input_paste").send(" and fix it")
}

/// [`paste_attach`] with `shell`'s command and its tab's readiness (`win.rs`
/// runs it with PowerShell).
pub(super) fn paste_attach_in(ctx: &Ctx, shell: PasteIn<'_>) -> Result<Outcome> {
    let received = ctx.dir.join("paste.jsonl");
    // Each run's agent has the script to itself: a run soon after another
    // would join the warm process whose one session is used up.
    let config = super::agent::alone(profile(ctx, "Fake", "paste", answering(ready(&received, "Fake Agent"), 1))?);
    let marker = "pasted text \u{b7} 301 lines";
    let shown = format!("--- input text=\"look at [[{marker}]] and fix it\"");

    let out = typed(copied(ctx, &config, &shell, "attached")).dump_when(&shown).dump_at(25.0).run()?;
    waited(&out)?;
    let draft = out.dump.agent_draft();
    let [line] = draft.as_slice() else { return Err(format!("the draft: {draft:?}")) };
    let size = shell.bytes.map_or(String::new(), |bytes| format!(" bytes={bytes}"));
    let head = format!("index=0 kind=text name=\"pasted text\"{size}");
    ensure!(line.starts_with(&head) && line.contains(" lines=301 at=8 "), "the draft line: {line:?}, wanted {head:?} … lines=301 at=8");

    let out = typed(copied(ctx, &config, &shell, "sent")).key("enter").dump_when(&super::agent::answered()).dump_at(30.0).run()?;
    waited(&out)?;
    ensure!(out.dump.agent_entry(1) == Some("user attachments=1 \"look at  and fix it\""), "the entry: {:?}", out.dump.agent);
    let attached = out.dump.agent_attached(1);
    let [row] = attached.as_slice() else { return Err(format!("attached {attached:?}")) };
    ensure!(row.contains("kind=text") && row.contains("name=\"pasted text\"") && row.contains(" at=8 "), "the attached line: {row:?}");
    let prompts = prompt_parts(&received)?;
    let [parts] = prompts.as_slice() else { return Err(format!("prompts {prompts:?}")) };
    let kinds: Vec<&str> = parts.iter().map(|part| part["type"].as_str().unwrap_or_default()).collect();
    ensure!(kinds == ["text", "resource", "text"], "the prompt's blocks: {parts:?}");
    ensure!(parts[0]["text"] == "look at " && parts[2]["text"] == " and fix it", "the prompt's text: {parts:?}");
    let text = parts[1]["resource"]["text"].as_str().unwrap_or_default();
    ensure!(text.lines().count() == 301 && text.starts_with("1") && text.trim_end().ends_with(shell.shown), "the attached text: {text:?}");

    // The same paste twice, nothing between: the text goes in, the
    // attachment goes.
    let out = copied(ctx, &config, &shell, "again")
        .action("text_input_paste")
        .action("text_input_paste")
        .dump_when("--- input text=\"1")
        .dump_at(25.0)
        .run()?;
    waited(&out)?;
    let input = out.dump.input.as_ref().map(|input| input.text.as_str()).unwrap_or_default();
    ensure!(input.lines().count() == 301 && !input.contains("[["), "the prompt after two pastes: {} lines", input.lines().count());
    ensure!(out.dump.agent_draft().is_empty(), "the draft: {:?}", out.dump.agent_draft());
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
