//! Agent profiles in the settings dialog (OpenSpec change
//! `settings-agent-profiles`), where only the launched app shows the
//! result: a profile made in the dialog started by its action with the
//! option it holds reaching the agent, and a save while a zone of the
//! profile runs. (The editor's fields, marks and writes are `Workspace`
//! tests in `src/workspace/window_tests/settings.rs`.) The fake ACP agent
//! plays the agents.

use std::path::Path;

use super::agent::{Script, gate, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// What the fake agent offers: a `fast` toggle, off.
const OFFERED: &str = r#"[{"id":"fast","name":"Fast","category":"speed","type":"boolean","currentValue":false}]"#;

/// A fake agent that names itself `name` and offers [`OFFERED`].
fn offering(received: &Path, name: &str) -> Script {
    Script(vec![
        format!("record {}", received.display()),
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"{name}","version":"1.0"}}}}"#),
        "expect session/new".into(),
        format!(r#"respond {{"sessionId":"s1","configOptions":{OFFERED}}}"#),
    ])
}

/// The script held open until the end of the run.
fn held(ctx: &Ctx, script: Script) -> Script {
    script.step(format!("wait-file {}", gate(ctx, "never").display()))
}

/// The dialog's keys from a new profile's name to its agent: Type chosen
/// as `agent`, then the command and the arguments typed.
fn new_agent<'a>(run: Run<'a>, command: &Path, script: &Path) -> Run<'a> {
    run.action("open_settings")
        .action("settings_new")
        .action("settings_next_field")
        .action("list_down")
        .action("list_down")
        .action("list_confirm")
        .action("settings_next_field")
        .action("settings_next_field")
        .send(&command.display().to_string())
        .action("settings_next_field")
        .send(&format!("'{}'", script.display()))
}

/// `agent-settings-profile-new`: New with Type `agent` is saved only once it
/// has a command (the editor says `can_save=false` before), with an option
/// `fast` = `true` added by its row; the saved profile is opened by its
/// `new_tab_with_profile_2` action, and its fake agent, which expects the
/// option set before it is ready, gets it.
pub fn new_profile(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let script = held(
        ctx,
        offering(&received, "Fake Agent")
            .step("expect session/set_config_option")
            .step(format!(r#"respond {{"configOptions":{}}}"#, OFFERED.replace("false", "true"))),
    )
    .write(ctx, "new")?;
    let before = Run::new(ctx, "before")
        .action("open_settings")
        .action("settings_new")
        .action("settings_next_field")
        .action("list_down")
        .action("list_down")
        .action("list_confirm")
        .dump_after_last_step(2.0)
        .run()?;
    let line = before.dump.settings.clone().unwrap_or_default();
    ensure!(line.contains("kind=agent") && line.contains("invalid=[\"Command\"] can_save=false"), "the new agent: {line}");

    // Directory, Ask for directory, the Environment and Secrets lists' Add
    // buttons (a new profile has no rows), then Add option.
    let out = new_agent(Run::new(ctx, "new"), &ctx.fake_agent, &script)
        .action("settings_next_field")
        .action("settings_next_field")
        .action("settings_next_field")
        .action("settings_next_field")
        .action("settings_next_field")
        .key("enter")
        .send("fast")
        .action("settings_next_field")
        .send("true")
        .action("settings_confirm")
        .key("escape")
        .action("new_tab_with_profile_2")
        // The new profile has no cwd: the palette asks, and the first row
        // (the shell's directory) starts it.
        .wait_for_dump("--- palette directory")
        .action("list_confirm")
        .wait_for("name=\"Fake Agent\"")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let seen = std::fs::read_to_string(&received).map_err(|e| format!("reading what the agent got: {e}"))?;
    ensure!(
        seen.contains("session/set_config_option") && seen.contains("\"fast\""),
        "the agent wasn't sent the option:\n{seen}"
    );
    Ok(Outcome::Pass)
}

/// `agent-settings-profile-zones`: a zone of the `Fake` profile is ready
/// when its arguments are changed in the dialog to a second script and
/// saved and the settings tab closed; the zone stays ready on its session,
/// and a split runs the second script, whose agent the dump names.
pub fn zones(ctx: &Ctx) -> Result<Outcome> {
    let first_record = ctx.dir.join("first.jsonl");
    let first = held(ctx, offering(&first_record, "First Agent")).write(ctx, "first")?;
    let second = held(ctx, offering(&ctx.dir.join("second.jsonl"), "Second Agent")).write(ctx, "second")?;
    let profile = format!(
        "\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\n",
        ctx.fake_agent.display(),
        first.display()
    );
    let out = Run::new(ctx, "zones")
        .config(&profile)
        .agent("Fake")
        .wait_for("name=\"First Agent\"")
        .action("open_settings")
        .action("settings_last")
        .action("settings_edit")
        .action("settings_next_field")
        .action("settings_next_field")
        .action("settings_next_field")
        .action("text_input_select_all")
        .send(&format!("'{}'", second.display()))
        .action("settings_confirm")
        // Saving keeps the settings tab: close it to split the zone.
        .action("close_tab")
        .action("split_agent_right")
        .wait_for("name=\"Second Agent\"")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.zones.as_deref().is_some_and(|zones| zones.contains("count=2")), "two zones: {:?}", out.dump.zones);
    let started = std::fs::read_to_string(&first_record).map_err(|e| format!("reading what the first agent got: {e}"))?;
    ensure!(started.matches("\"initialize\"").count() == 1, "the first agent was restarted:\n{started}");
    Ok(Outcome::Pass)
}
