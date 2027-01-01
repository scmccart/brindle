//! The user's permission rules (OpenSpec change `agents-permission-rules`),
//! from the config file to the agent: Brindle's config, its real core, and the
//! fake ACP agent. (Which request a rule may decide is `brindle-rules`' and
//! the helper's `acp/reduce/rules.rs`; the core that is killed, the upgrade,
//! and the fork are `remote-agent/tests/agents/permission_rules.rs`; the
//! button, its menu, and each wording are view and model tests.)

use std::path::Path;

use super::agent::{Script, gate, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// A rule of each decision, and a second that allows, for the other part of a
/// joined command. The `ask` one holds a command back that the first `allow`
/// one allows too.
const RULES: &str = r#"
[[agent.rules]]
name = "no removals"
decision = "deny"
when = 'mentions("rm")'

[[profiles.rules]]
name = "tests"
decision = "allow"
when = 'runs("cargo test") or runs("git push")'

[[profiles.rules]]
name = "git reads"
decision = "allow"
when = 'runs("git status")'

[[profiles.rules]]
name = "pushes"
decision = "ask"
when = 'mentions("push")'
"#;

/// A `send` step of the permission request `id`, for running `command`.
fn asks(id: &str, command: &str) -> String {
    let message = serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "sessionId": "s1",
        "toolCall": {"toolCallId": format!("call-{id}"), "title": command, "kind": "execute", "rawInput": {"command": command}},
        "options": [
            {"optionId": "allow-once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"},
        ],
    }});
    format!("send {message}")
}

/// What the agent was told of request `id`, once it was: the option's id.
fn told(received: &Path, id: &str) -> Result<Option<String>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    // The last line may be half written.
    let messages = text.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    let answer = messages.into_iter().find(|message| message["id"] == id && message.get("result").is_some());
    Ok(answer.map(|message| message["result"]["outcome"]["optionId"].as_str().unwrap_or("none").to_owned()))
}

/// `agent-permission-rules`: a rule allows one request, another denies one,
/// and the third holds one for the person though a rule allows it; two rules
/// together allow a joined command, whose line names both (OpenSpec change
/// `agents-rules-joined-commands`, task 7.1); with Brindle closed, a request is allowed all the same; and once the config
/// file changes while Brindle runs, the command whose rule went is asked
/// about. The conversation says each, and that the rules changed.
pub fn permission_rules(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let closed = gate(ctx, "closed");
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(asks("allowed", "cargo test"))
        .step(r#"expect-response "allowed""#)
        .step(asks("denied", "rm -r build"))
        .step(r#"expect-response "denied""#)
        .step(asks("joined", "cargo test && git status"))
        .step(r#"expect-response "joined""#)
        .step(asks("held", "git push"))
        .step(format!("wait-file {}", closed.display()))
        .step(asks("detached", "cargo test --workspace"))
        .step(r#"expect-response "detached""#)
        .step(r#"expect-response "held""#)
        .step(asks("changed", "cargo test"))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "rules")?;
    // `[[agent.rules]]` first: a `[[profiles.rules]]` is the last profile's.
    let config = format!("{profile}\n{RULES}");
    Run::new(ctx, "decided")
        .config(&config)
        .agent("Fake")
        .first_prompt("one")
        .keep_detached()
        .wait_for("--- rules rules=active allow=2 ask=1 deny=1 paused=no")
        .wait_for("outcome=pending")
        .action("quit")
        .expect_exit()
        .dump_at(12.0)
        .run()?;
    ensure!(told(&received, "allowed")?.as_deref() == Some("allow-once"), "the first `cargo test`");
    ensure!(told(&received, "denied")?.as_deref() == Some("reject-once"), "the `rm`");
    ensure!(told(&received, "joined")?.as_deref() == Some("allow-once"), "`cargo test && git status`");
    ensure!(told(&received, "held")?.is_none(), "the `git push` waits for the person");

    // No Brindle runs: the server decides.
    std::fs::write(&closed, "").map_err(|e| format!("writing {}: {e}", closed.display()))?;
    let answer = ctx.scale().poll(10.0, "an answer with Brindle closed", || told(&received, "detached"))?;
    ensure!(answer == "allow-once", "the detached `cargo test`: {answer}");

    let file = ctx.dir.join("config.toml");
    let rewrite = move |_| {
        let text = std::fs::read_to_string(&file).map_err(|e| format!("reading the config: {e}"))?;
        let changed = text.replace(r#"runs("cargo test") or runs("git push")"#, r#"runs("cargo build")"#);
        ensure!(changed != text, "the config has the rule");
        std::fs::write(&file, changed).map_err(|e| format!("writing the config: {e}"))
    };
    let out = Run::new(ctx, "changed")
        .config(&config)
        .restore()
        .call_at(3.0, rewrite)
        .wait_for("Permission rules changed: ")
        // The request that waits is the person's still: Allow.
        .key("tab")
        .key("tab")
        .key("enter")
        .wait_for("outcome=selected:allow-once")
        .wait_for("outcome=pending")
        .dump_at(12.0)
        .run()?;
    waited(&out)?;
    let entries = out.dump.agent_entries();
    let outcome = |title: &str| -> Vec<&str> {
        let of = |entry: &&str| entry.starts_with("permission ") && entry.ends_with(&format!("{title:?}"));
        let word = |entry: &str| entry.split(" outcome=").nth(1).unwrap_or("none").len();
        entries.iter().copied().filter(of).map(|entry| &entry[entry.len() - word(entry)..]).collect()
    };
    let starts = |title: &str, wanted: &[&str]| -> Result {
        let found = outcome(title);
        let is_so = found.len() == wanted.len() && found.iter().zip(wanted).all(|(found, wanted)| found.starts_with(wanted));
        ensure!(is_so, "{title}: {found:?}, not {wanted:?}; the entries: {entries:?}");
        Ok(())
    };
    starts("cargo test", &["rule:allow:\"tests\"", "pending"])?;
    starts("rm -r build", &["rule:deny:\"no removals\""])?;
    starts("cargo test && git status", &["rule:allow:\"tests\",\"git reads\""])?;
    starts("git push", &["selected:allow-once"])?;
    starts("cargo test --workspace", &["rule:allow:\"tests\""])?;
    ensure!(told(&received, "changed")?.is_none(), "the last `cargo test` waits");
    ensure!(
        entries.iter().any(|entry| entry.starts_with("notice ") && entry.contains("Permission rules changed: ")),
        "the conversation says that the rules changed: {entries:?}"
    );
    Ok(Outcome::Pass)
}
