//! Files an agent sends (OpenSpec change `agents-mcp-server`, task 6.2): the
//! fake ACP agent names itself as Claude's adapter does, asks permission for
//! Brindle's own `send_files`, and calls the MCP server it was given with two
//! files. The case shows the rows, the call's line saying Brindle allowed it,
//! and, for this machine's files, a press on a row giving its path to the
//! program `BRINDLE_FOLDER_OPENER` names (never a file manager). The same on
//! a remote is `remote::agent_send_files`.

use std::path::Path;

use serde_json::{Value, json};

use super::agent::{Script, says, stop, waited};
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// What the second file's name is, with the characters a command line makes
/// something of.
pub(super) const ODD: &str = "it's, a \"b\" -x.txt";

/// A `send` of a `session/update` of `s1`.
fn update(update: Value) -> String {
    format!("send {}", json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}))
}

/// The files' arguments to `send_files`.
pub(super) fn input(files: &[&str]) -> Value {
    json!({"files": files, "caption": "Two files"})
}

/// A script of an agent that names itself `claude-agent-acp`, takes one
/// prompt, and in its turn calls `send_files` of the server it was given
/// with `files`, asking permission for it first, as Claude's adapter does.
/// The conversation names the server at each start, so the script writes
/// `<mcp-server>` for it.
pub(super) fn sender(received: &Path, told: &Path, files: &[&str]) -> Script {
    let name = "mcp__<mcp-server>__send_files";
    let input = input(files);
    let call = |status: &str| {
        update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "brindle: send_files", "status": status,
            "name": name, "rawInput": input, "_meta": {"claudeCode": {"toolName": name}}}))
    };
    let ask = json!({"jsonrpc": "2.0", "id": "p1", "method": "session/request_permission", "params": {"sessionId": "s1",
        "toolCall": {"toolCallId": "c1", "title": "brindle: send_files", "rawInput": input},
        "options": [{"optionId": "once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "no", "name": "Reject", "kind": "reject_once"}]}});
    Script(vec![
        format!("record {}", received.display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"@agentclientprotocol/claude-agent-acp","version":"0.119.2"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        // As an agent opens its servers with its conversation: Brindle
        // allows a call only once its own server has said it is there.
        "mcp-start".into(),
        "expect session/prompt".into(),
        format!("record-mcp {}", told.display()),
        call("pending"),
        format!("send {ask}"),
        r#"expect-response "p1""#.into(),
        format!("mcp-call send_files {input}"),
        update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"})),
        says("Sent."),
        stop("end_turn"),
    ])
}

/// The entry the dump's `--- entry N sent` line names.
pub(super) fn sent_entry(out: &Output) -> Result<u64> {
    let line = out.dump.agent.iter().find_map(|line| line.strip_prefix("entry ")?.split_once(" sent ")).ok_or("no sent entry")?;
    line.0.parse().map_err(|_| format!("entry {:?}", line.0))
}

/// The case's checks of what the dump shows of a send of `a` and `b`.
pub(super) fn check_dump(out: &Output, a: &str, b: &str) -> Result {
    let entry = sent_entry(out)?;
    let lines = out.dump.agent_sent(entry);
    let want = |index: usize, name: &str, path: &str, bytes: u64| format!("index={index} name={name:?} path={path:?} bytes={bytes}");
    ensure!(lines.len() == 2, "two files: {:?}", out.dump.agent);
    ensure!(lines[0] == want(0, "a.png", a, 3), "the first file: {:?}", lines[0]);
    ensure!(lines[1] == want(1, ODD, b, 4), "the second file: {:?}", lines[1]);
    ensure!(
        out.dump.agent.iter().any(|line| line.starts_with("entry ") && line.contains(" sent files=2 state=looked \"Two files\"")),
        "the entry's line: {:?}",
        out.dump.agent
    );
    Ok(())
}

/// A turn in which the agent sends two files of this machine: the dump has
/// a line for each, the call's line says Brindle allowed it with nothing
/// waiting, and a press on the odd name's row, then the first's, gives their
/// real paths, each as the one argument, to the folder opener, and nothing
/// to the link opener.
pub fn local(ctx: &Ctx) -> Result<Outcome> {
    let files = ctx.dir.join("files");
    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    let (a, b) = (files.join("a.png"), files.join(ODD));
    std::fs::write(&a, b"123").map_err(|e| e.to_string())?;
    std::fs::write(&b, b"1234").map_err(|e| e.to_string())?;
    let (a, b) = (a.display().to_string(), b.display().to_string());
    let (received, told, log) = (ctx.dir.join("received.jsonl"), ctx.dir.join("told.jsonl"), ctx.dir.join("opened.log"));
    let script = sender(&received, &told, &[&a, &b]).write(ctx, "sender")?;
    let profile = format!(
        "\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\nshare_process = false\n",
        ctx.fake_agent.display(),
        script.display()
    );
    // Records what it is given, one argument a line after the count.
    let opener = super::links::script(ctx, "folder-opener", &format!("printf '%s\\n' \"$#\" \"$@\" >> '{}'\n", log.display()))?;
    let link = ctx.dir.join("link.log");
    let link_opener = super::links::script(ctx, "link-opener", &format!("echo opened >> '{}'\n", link.display()))?;

    // The entry's number: the prompt, the call, the request, then the files.
    let out = Run::new(ctx, "send")
        .config(&profile)
        .agent("Fake")
        .env("BRINDLE_FOLDER_OPENER", &opener.display().to_string())
        .env("BRINDLE_LINK_OPENER", &link_opener.display().to_string())
        .first_prompt("send them")
        .wait_for(&format!("agent {:?}", "Sent."))
        .click_element("sent:4.1")
        .click_element("sent:4.0")
        .dump_at(25.0)
        .run()?;
    waited(&out)?;
    check_dump(&out, &a, &b)?;
    ensure!(
        out.dump.agent.iter().any(|line| line.starts_with("entry 2 tool ") && line.contains(" allowed-by=brindle ")),
        "the call's line says Brindle allowed it: {:?}",
        out.dump.agent
    );
    ensure!(!out.dump.agent.iter().any(|line| line.contains("outcome=pending")), "nothing waits: {:?}", out.dump.agent);
    let told = std::fs::read_to_string(&told).map_err(|e| format!("reading what the agent was told: {e}"))?;
    ensure!(told.contains("Shown: a.png"), "what the agent was told: {told}");
    let opened = std::fs::read_to_string(&log).map_err(|e| format!("the folder opener never ran: {e}"))?;
    let real = |path: &str| std::fs::canonicalize(path).map(|path| path.display().to_string()).map_err(|e| e.to_string());
    let want = format!("1\n{}\n1\n{}\n", real(&b)?, real(&a)?);
    ensure!(opened == want, "the folder opener's arguments: {opened:?}, wanted {want:?}");
    ensure!(!link.exists(), "no link was opened");
    Ok(Outcome::Pass)
}
