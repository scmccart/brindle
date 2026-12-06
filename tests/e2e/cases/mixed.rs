//! Tabs of both kinds (OpenSpec change `zones-mixed-tabs`): a mixed tab
//! restored and swept, each zone in its own theme, and a terminal login's
//! zone that splits with nothing. The agent zones run the fake ACP agent
//! (`Case::needs_fake_agent`), from scripts written into the case directory.
//! The split commands of each kind, the palette a split asks with, and the
//! directory a split starts in are `Workspace` tests
//! (`src/workspace/window_tests/agents.rs`, OpenSpec change `e2e-move-down`).

use std::path::{Path, PathBuf};

use super::agent::{READY, Script, TERMINAL_CHOICE, TERMINAL_LOGIN, answered, prompts_sent, says, waited, with_terminal_login};
use crate::brindle::{Output, Run, theme};
use crate::{Ctx, Outcome, Result, ensure};

/// An agent that records what it is sent in `received`, is ready at once,
/// answers its first prompt with `Hello!` ([`answered`]) and then idles
/// until its session ends.
fn hello(received: &Path) -> Script {
    Script::initialized(received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(says("Hello!"))
        .step(r#"respond {"stopReason":"end_turn"}"#)
}

/// An agent profile `name` running [`hello`] from `LABEL.script`, recording
/// in `LABEL.jsonl`, with `extra` TOML lines in its table: the profile's
/// TOML and where its agents record.
fn fake(ctx: &Ctx, name: &str, label: &str, extra: &str) -> Result<(String, PathBuf)> {
    let received = ctx.dir.join(format!("{label}.jsonl"));
    let script = hello(&received).write(ctx, label)?;
    let profile = format!(
        "\n[[profiles]]\nname = \"{name}\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\n{extra}",
        ctx.fake_agent.display(),
        script.display()
    );
    Ok((profile, received))
}

/// The `params` of each `session/new` the agents recording in `received`
/// were sent: one per agent zone started. None when no agent started.
fn sessions_started(received: &Path) -> Result<Vec<serde_json::Value>> {
    let Ok(text) = std::fs::read_to_string(received) else { return Ok(Vec::new()) };
    let mut started = Vec::new();
    for line in text.lines() {
        let value: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if value["method"] == "session/new" {
            started.push(value["params"].clone());
        }
    }
    Ok(started)
}

/// A directory `name` in the case directory, created, with symbolic links
/// resolved (as a shell's `pwd -P` prints it).
fn dir(ctx: &Ctx, name: &str) -> Result<PathBuf> {
    let dir = ctx.dir.join(name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::canonicalize(&dir).map_err(|e| format!("{}: {e}", dir.display()))
}

fn expect_zones(out: &Output, header: &str, lines: &[&str], what: &str) -> Result {
    ensure!(out.dump.zones.as_deref() == Some(header), "{what}: zones {:?}, want {header}", out.dump.zones);
    ensure!(out.dump.zone_list == lines, "{what}: zone lines {:#?}", out.dump.zone_list);
    Ok(())
}

/// The spec's "Mixed tab restored" and "Mixed layout swept": a tab of a
/// shell and an agent zone, quit and relaunched, comes back whole, each zone
/// attached to its own session (the shell's screen kept, the conversation
/// shown and nothing sent again); after a `--no-restore` launch replaced the
/// state file, the next launch sweeps the same sessions back as one tab.
// Holds the join for: zones-agent-beside-shell (docs/reference/e2e-audit-ledger.md).
pub fn mixed_restore(ctx: &Ctx) -> Result<Outcome> {
    let shell_dir = dir(ctx, "shell-dir")?;
    let (profile, received) = fake(ctx, "Fake", "agent", "")?;
    let out = Run::new(ctx, "record")
        .config(&profile)
        .restore()
        .keep_detached()
        .send(&format!("cd '{}'; echo kept-$((2+3))\r", shell_dir.display()))
        .wait_for("kept-5")
        .key("ctrl-shift-alt-e")
        .wait_for(READY)
        .send("hi")
        .key("enter")
        .wait_for(&answered())
        .dump_at(9.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.zones.as_deref() == Some("count=2 active=2"), "recorded zones: {:?}", out.dump.zones);
    let state = std::fs::read_to_string(crate::brindle::state_dir(ctx).join("session.toml")).map_err(|e| e.to_string())?;
    ctx.save("recorded.toml", &state);

    let both = |active: usize| {
        let line = |id: usize, rest: &str| {
            let mark = if id == active { " active" } else { "" };
            format!("id={id} {rest}{mark}")
        };
        [line(1, "rect=0,0,0.5,1 kind=terminal profile=\"Shell\""), line(2, "rect=0.5,0,0.5,1 kind=agent profile=\"Fake\"")]
    };
    let out = Run::new(ctx, "restored")
        .config(&profile)
        .restore()
        .keep_detached()
        .wait_for(&answered())
        .action("focus_zone_left")
        .wait_for("kept-5")
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 1, "restored tabs: {:?}", out.dump.tabs);
    let want = both(1);
    expect_zones(&out, "count=2 active=1", &[&want[0], &want[1]], "restored")?;
    ensure!(sessions_started(&received)?.len() == 1, "the restore started another agent");
    ensure!(prompts_sent(&received)? == ["hi"], "restored: sent {:?}", prompts_sent(&received)?);

    let other = Run::new(ctx, "no-restore").config(&profile).keep_detached().dump_at(3.0).run()?;
    ensure!(other.dump.tabs.len() == 1, "the no-restore run's tabs: {:?}", other.dump.tabs);
    let out = Run::new(ctx, "swept")
        .config(&profile)
        .restore()
        .action("next_tab")
        .wait_for("kept-5")
        .action("focus_zone_right")
        .wait_for(&answered())
        .dump_at(7.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "swept tabs: {:?}", out.dump.tabs);
    let want = both(2);
    expect_zones(&out, "count=2 active=2", &[&want[0], &want[1]], "swept")?;
    ensure!(sessions_started(&received)?.len() == 1, "the sweep started another agent");
    ensure!(prompts_sent(&received)? == ["hi"], "swept: sent {:?}", prompts_sent(&received)?);
    Ok(Outcome::Pass)
}

/// The spec's "Each zone in its own theme" and "A tab follows its active
/// zone": a shell zone in the global `e2e` theme beside an agent zone whose
/// profile's theme is `e2e-agent`, each card and header in its own zone's
/// background, and the tab's face in the active zone's, before and after
/// `focus_zone_left`.
pub fn mixed_themes(ctx: &Ctx) -> Result<Outcome> {
    use super::agent::{parse_zone_rect, window_scale, zone_inner};
    use super::tabs::{STRIP_HEIGHT, Strip};
    use super::zones::{ZONE_ACCENT, expect_dominant};
    let (profile, _) = fake(ctx, "Fake", "themed", "theme = \"e2e-agent\"\n")?;
    let config = format!(
        "{profile}\n[themes.e2e-agent]\nforeground = \"{}\"\nbackground = \"{}\"\naccent = \"{}\"\n",
        theme::ALT_FOREGROUND.hex(),
        theme::ALT_BACKGROUND.hex(),
        ZONE_ACCENT.hex()
    );
    let split = |label| Run::new(ctx, label).config(&config).key("ctrl-shift-alt-e").wait_for(READY);
    let runs = [
        ("agent active", split("agent-active").capture_at(5.0).dump_at(5.5).run()?, theme::ALT_BACKGROUND, "active=2"),
        (
            "shell active",
            split("shell-active").action("focus_zone_left").capture_at(6.0).dump_at(6.5).run()?,
            theme::BACKGROUND,
            "active=1",
        ),
    ];
    for (what, out, face, active) in &runs {
        waited(out)?;
        ensure!(out.dump.zones.as_deref() == Some(&*format!("count=2 {active}")), "{what}: zones {:?}", out.dump.zones);
        let image = out.image.as_ref().ok_or("no capture")?;
        // The agent zone, on the right, has the rightmost card.
        let scale = window_scale(image, theme::ALT_CARD_BORDER)?;
        for (line, background) in out.dump.zone_list.iter().zip([theme::BACKGROUND, theme::ALT_BACKGROUND]) {
            let rect = parse_zone_rect(line).ok_or_else(|| format!("no rect in the zone line {line:?}"))?;
            expect_dominant(image, &format!("{what}: the card of {line:?}"), zone_inner(image, scale, rect), background)?;
            // Between the header's title and its buttons.
            let width = image.width as f32 / scale;
            let [x, y, w, _] = rect;
            let header = Strip::window(image, scale).rect(
                x * width + super::CARD_INSET + 60.0,
                STRIP_HEIGHT + y * (image.height as f32 / scale - STRIP_HEIGHT) + super::CARD_INSET + 4.0,
                w * width - 2.0 * super::CARD_INSET - 160.0,
                20.0,
            );
            expect_dominant(image, &format!("{what}: the header of {line:?}"), header, background)?;
        }
        expect_dominant(image, &format!("{what}: the tab's face"), Strip::window(image, scale).face(0), *face)?;
    }
    Ok(Outcome::Pass)
}

/// The spec's "Login zone can't be split": in a terminal login's zone,
/// which has focus while its program runs, the four split keys and Split
/// Right With Profile… split nothing and open no palette.
pub fn login_no_split(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let env = ctx.dir.join("login.env");
    let never = ctx.dir.join("never");
    let agent = Script::login_at_start(&received, TERMINAL_LOGIN);
    let profile = with_terminal_login(agent, &env, &[format!("wait-file {}", never.display())]).profile(ctx, "login")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .wait_for(TERMINAL_CHOICE)
        .key("tab")
        .key("space")
        .key("tab")
        .key("enter")
        .key("ctrl-shift-e")
        .key("ctrl-shift-o")
        .key("ctrl-shift-alt-e")
        .key("ctrl-shift-alt-o")
        .action("split_right_with_profile")
        .dump_at(12.0)
        .run()?;
    waited(&out)?;
    ensure!(env.exists(), "the login program didn't run");
    ensure!(out.dump.zones.as_deref() == Some("count=2 active=2"), "zones: {:?} {:?}", out.dump.zones, out.dump.zone_list);
    ensure!(out.dump.zone_list[1].contains(" kind=terminal "), "the login zone: {:?}", out.dump.zone_list);
    ensure!(out.dump.palette.is_empty(), "a palette opened: {:?}", out.dump.palette);
    ensure!(out.dump.focus.as_deref() == Some("terminal"), "focus: {:?}", out.dump.focus);
    Ok(Outcome::Pass)
}

