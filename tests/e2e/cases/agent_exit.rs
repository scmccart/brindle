//! `/exit` in an agent zone (OpenSpec change `agents-exit-command`): it
//! closes the zone as Close Zone does, through the confirmation while the
//! agent is busy, and nothing reaches the agent. Played by the fake ACP
//! agent. Each case keeps another tab or zone open, since closing a
//! window's last tab ends the run before its dump.

use super::agent::{Script, agent_has, answered, gate, hello_agent, prompts_sent, says, stop, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// Whether the prompt input's text is empty.
fn input_empty(out: &crate::brindle::Output) -> bool {
    out.dump.input.as_ref().is_some_and(|input| input.text.is_empty())
}

/// An idle agent tab and a shell tab: `/exit` and enter close the agent
/// tab, and the agent got no prompt after the first.
pub fn idle(ctx: &Ctx) -> Result<Outcome> {
    let (profile, received) = hello_agent(ctx)?;
    let out = Run::new(ctx, "idle")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .action("new_tab")
        .action("activate_tab_1")
        .send("/exit")
        .key("enter")
        .dump_after_last_step(2.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 1, "the agent tab closed, the shell tab left: {:?}", out.dump.tabs);
    ensure!(prompts_sent(&received)? == ["hi"], "no prompt reached the agent: {:?}", prompts_sent(&received)?);
    Ok(Outcome::Pass)
}

/// A shell zone beside an idle agent zone: `/exit` leaves the shell zone
/// alone in the tab, with focus.
pub fn split(ctx: &Ctx) -> Result<Outcome> {
    let (profile, _) = hello_agent(ctx)?;
    let out = Run::new(ctx, "split")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .action("split_terminal_right")
        .action("focus_zone_left")
        .send("/exit")
        .key("enter")
        .dump_after_last_step(2.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 1, "the tab stays: {:?}", out.dump.tabs);
    ensure!(out.dump.agent.is_empty(), "the agent zone is gone, the shell's screen dumped: {:?}", out.dump.agent);
    ensure!(out.dump.grid.is_some(), "the shell zone is the one left, with its screen");
    Ok(Outcome::Pass)
}

/// The profile of an agent that holds its turn behind a gate no case opens.
fn held(ctx: &Ctx, name: &str) -> Result<String> {
    let received = ctx.dir.join(format!("{name}.jsonl"));
    Script::ready(&received)
        .step("expect session/prompt")
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, name)
}

/// A working agent: `/exit` opens the close confirmation for the zone and
/// empties the input; escape keeps the zone and the turn; tab and enter
/// close it.
pub fn busy(ctx: &Ctx) -> Result<Outcome> {
    let profile = held(ctx, "busy")?;
    let working = |label: &'static str| {
        Run::new(ctx, label)
            .config(&profile)
            .agent("Fake")
            .first_prompt("hi")
            .wait_for("turn=working")
            .action("new_tab")
            .action("activate_tab_1")
            .send("/exit")
            .key("enter")
    };
    let out = working("asks").dump_after_last_step(2.0).run()?;
    waited(&out)?;
    ensure!(
        out.dump.confirm.as_deref().is_some_and(|line| line.contains("target=zone:1") && line.contains("busy=1:working")),
        "the confirmation: {:?}",
        out.dump.confirm
    );

    let out = working("kept").key("escape").dump_after_last_step(2.0).run()?;
    waited(&out)?;
    ensure!(out.dump.confirm.is_none(), "the confirmation closed: {:?}", out.dump.confirm);
    ensure!(out.dump.tabs.len() == 2, "the agent tab stays: {:?}", out.dump.tabs);
    agent_has(&out, "agent zone=1 state=ready")?;
    ensure!(out.dump.agent_field("turn") == Some("working"), "the turn goes on: {:?}", out.dump.agent);
    ensure!(input_empty(&out), "focus is back in the emptied input: {:?}", out.dump.input);

    let out = working("closed").key("tab").key("enter").dump_after_last_step(2.0).run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 1, "the agent tab closed: {:?}", out.dump.tabs);
    Ok(Outcome::Pass)
}

/// `/e` lists Brindle's `/exit` with its mark; with the agent offering
/// `exit` and `compact`, `/ex` lists Brindle's once, and `/exit` and one
/// enter close the zone with no prompt sent; `/exit now` is refused with
/// its text kept.
pub fn completion(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let offered = r#"send {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"exit","description":"the agent's own"},{"name":"compact","description":"Free up context"}]}}}"#;
    let profile = Script::ready(&received)
        .step(offered)
        .step("expect session/prompt")
        .step(says("Hello!"))
        .step(stop("end_turn"))
        // Each launch's agent is its own (`agents-shared-process`, task 6.3).
        .alone_profile(ctx, "completion")?;
    let rows = Run::new(ctx, "rows")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/ex")
        .dump_when("(Brindle)")
        .dump_at(10.0)
        .run()?;
    waited(&rows)?;
    ensure!(
        rows.dump.completion_rows.iter().filter(|row| row.starts_with("/exit")).count() == 1
            && rows.dump.completion_rows.iter().any(|row| row == "/exit    Close this zone and end its agent  (Brindle)"),
        "Brindle's /exit once: {:?}",
        rows.dump.completion_rows
    );

    let refused = Run::new(ctx, "refused")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .send("/exit now")
        .key("enter")
        .dump_when("takes nothing after it")
        .dump_at(10.0)
        .run()?;
    waited(&refused)?;
    ensure!(refused.dump.tabs.len() == 1, "the zone stays: {:?}", refused.dump.tabs);
    ensure!(
        refused.dump.agent.iter().any(|line| line.contains("refusal=\"/exit takes nothing after it\"")),
        "the refusal: {:?}",
        refused.dump.agent
    );
    ensure!(
        refused.dump.input.as_ref().is_some_and(|input| input.text == "/exit now"),
        "the text kept: {:?}",
        refused.dump.input
    );

    let typed = Run::new(ctx, "typed")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .action("new_tab")
        .action("activate_tab_1")
        .send("/exit")
        .key("enter")
        .dump_after_last_step(2.0)
        .run()?;
    waited(&typed)?;
    ensure!(typed.dump.tabs.len() == 1, "the zone closed: {:?}", typed.dump.tabs);
    Ok(Outcome::Pass)
}
