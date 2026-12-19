//! The directory palette (OpenSpec changes `agents-directory-picker` and
//! `profiles-ask-directory`): an agent profile opened from the window with
//! no `cwd`, or a terminal profile with `ask_cwd = true`, asks where first.
//! Each case keeps a shell tab open, since the palette asks only a window
//! that has a tab, and the agent cases play the agent with the fake ACP
//! agent.

use std::path::{Path, PathBuf};

use super::agent::{READY, Script, agent_has, waited};
use crate::brindle::{Output, Run, state_dir};
use crate::{Ctx, Outcome, Result, ensure};

/// The `Fake` agent profile, which records what it is sent in `received`.
fn fake(ctx: &Ctx, received: &Path) -> Result<String> {
    Script::ready(received).profile(ctx, "agent")
}

/// A directory `name` in the case directory, made.
fn dir(ctx: &Ctx, name: &str) -> Result<PathBuf> {
    let dir = ctx.dir.join(name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
    std::fs::canonicalize(&dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// A run whose shell tab is in `shell` and which then opens the `Fake`
/// profile (the second) from the window, waiting for its palette.
fn asking<'a>(ctx: &'a Ctx, label: &'static str, profile: &str, shell: &Path) -> Run<'a> {
    Run::new(ctx, label)
        .config(profile)
        .send(&format!("cd '{}' && echo moved-$((6*7))\r", shell.display()))
        .wait_for("moved-42")
        .action("new_tab_with_profile_2")
        .wait_for_dump("--- palette directory profile=\"Fake\"")
}

/// `path` as the palette's rows show it: under the home directory with `~`.
fn shown(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.as_deref().and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The open directory palette's rows, each `label  detail`.
fn palette_rows(out: &Output) -> Vec<&str> {
    out.dump.palette.iter().skip_while(|line| !line.starts_with("list ")).skip(1).map(String::as_str).collect()
}

/// The `session/new` the agent was sent: its working directory.
fn started_in(received: &Path) -> Result<String> {
    let sent = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let new = sent.lines().find(|line| line.contains("\"session/new\"")).ok_or_else(|| format!("no session/new: {sent:?}"))?;
    let value: serde_json::Value = serde_json::from_str(new).map_err(|e| format!("{new}: {e}"))?;
    value["params"]["cwd"].as_str().map(str::to_string).ok_or_else(|| format!("no cwd in {new}"))
}

/// `agent-directory-palette`: the agent profile opened from a window that
/// has a shell tab asks first, with the shell's directory as the first row
/// and nothing started; enter starts the agent there (the zone and the
/// fake agent say so) and records it, so the next run lists it as recent.
pub fn palette(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = fake(ctx, &received)?;
    let shell = dir(ctx, "shell-dir")?;

    let asked = asking(ctx, "asks", &profile, &shell).dump_when("active zone").dump_when("--- focus palette").dump_at(20.0).run()?;
    waited(&asked)?;
    ensure!(
        asked.dump.palette.first().is_some_and(|line| line.starts_with("directory profile=\"Fake\" lookups=")),
        "the directory palette's line: {:?}",
        asked.dump.palette
    );
    ensure!(asked.dump.tabs.len() == 1, "no tab before a choice: {:?}", asked.dump.tabs);
    ensure!(asked.dump.focus.as_deref() == Some("palette"), "focus: {:?}", asked.dump.focus);
    let rows = palette_rows(&asked);
    ensure!(
        rows.first().is_some_and(|row| row.starts_with(&shown(&shell)) && row.ends_with("active zone")),
        "the shell's directory first: {rows:?}"
    );
    ensure!(rows.last().is_some_and(|row| row.starts_with("~") && row.ends_with("home directory")), "home last: {rows:?}");
    ensure!(!received.exists(), "the agent started before a choice");

    let chosen = asking(ctx, "chosen", &profile, &shell).action("list_confirm").wait_for(READY).dump_after_last_step(4.0).run()?;
    waited(&chosen)?;
    ensure!(chosen.dump.tabs.len() == 2 && chosen.dump.tabs[1].1, "the agent tab is the active second tab: {:?}", chosen.dump.tabs);
    agent_has(&chosen, "agent zone=1 state=ready")?;
    ensure!(
        chosen.dump.agent_field("cwd") == Some(&format!("{:?}", shell.display().to_string())),
        "the zone's directory: {:?}",
        chosen.dump.agent
    );
    ensure!(started_in(&received)? == shell.display().to_string(), "the agent's session/new cwd: {:?}", started_in(&received));

    // The next run, in another directory: the first one is a recent row.
    let elsewhere = dir(ctx, "elsewhere")?;
    let again = asking(ctx, "recent", &profile, &elsewhere).dump_when("recent").dump_at(20.0).run()?;
    waited(&again)?;
    let rows = palette_rows(&again);
    ensure!(
        rows.first().is_some_and(|row| row.starts_with(&shown(&elsewhere)) && row.ends_with("active zone")),
        "the shell's directory first: {rows:?}"
    );
    ensure!(
        rows.iter().any(|row| row.starts_with(&shown(&shell)) && row.ends_with("recent")),
        "the chosen directory is recent: {rows:?}"
    );
    Ok(Outcome::Pass)
}

/// `agent-directory-typed`: a typed path lists its folders, tab completes
/// what they share, and enter on a folder starts the agent there; a path
/// that isn't there is shown `not found` and enter does nothing.
pub fn typed(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = fake(ctx, &received)?;
    let shell = dir(ctx, "shell-dir")?;
    let tree = dir(ctx, "tree")?;
    for name in ["alpha", "alpine", "beta"] {
        dir(ctx, &format!("tree/{name}"))?;
    }
    let tree_text = tree.display().to_string();

    let listed = asking(ctx, "listed", &profile, &shell)
        .send(&format!("{tree_text}/al"))
        .wait_for_dump(&format!("{tree_text}/alpine"))
        .key("tab")
        .dump_when(&format!("query=\"{tree_text}/alp\""))
        .dump_at(20.0)
        .run()?;
    waited(&listed)?;
    let rows = palette_rows(&listed);
    ensure!(
        [("alpha", true), ("alpine", true), ("beta", false)]
            .iter()
            .all(|(name, listed)| rows.iter().any(|row| row.starts_with(&format!("{tree_text}/{name}"))) == *listed),
        "the folders that start with `al`: {rows:?}"
    );
    ensure!(
        listed.dump.palette.iter().any(|line| line.contains(&format!("query=\"{tree_text}/alp\""))),
        "tab completed to what the folders share: {:?}",
        listed.dump.palette
    );

    let chosen = asking(ctx, "chosen", &profile, &shell)
        .send(&format!("{tree_text}/alph"))
        .wait_for_dump(&format!("{tree_text}/alpha"))
        .action("list_down")
        .action("list_confirm")
        .wait_for(READY)
        .dump_after_last_step(2.0)
        .run()?;
    waited(&chosen)?;
    ensure!(started_in(&received)? == format!("{tree_text}/alpha"), "the agent started in {:?}", started_in(&received));

    let missing = asking(ctx, "missing", &profile, &shell)
        .send(&format!("{tree_text}/nowhere"))
        .wait_for_dump("typed=missing")
        .action("list_confirm")
        .dump_after_last_step(2.0)
        .run()?;
    waited(&missing)?;
    ensure!(
        palette_rows(&missing).iter().any(|row| row.starts_with(&format!("{tree_text}/nowhere")) && row.ends_with("not found")),
        "the typed row says so: {:?}",
        palette_rows(&missing)
    );
    ensure!(missing.dump.tabs.len() == 1, "enter on it started nothing: {:?}", missing.dump.tabs);
    ensure!(missing.dump.focus.as_deref() == Some("palette"), "the palette is still open: {:?}", missing.dump.focus);
    Ok(Outcome::Pass)
}

/// `terminal-asks-directory` (OpenSpec change `profiles-ask-directory`): a
/// terminal profile with `ask_cwd = true`, opened from the profile's
/// shortcut in a window with a shell tab, shows the directory palette and
/// no new tab; a typed directory chosen with enter starts a shell whose
/// `pwd` prints it.
pub fn terminal_asks(ctx: &Ctx) -> Result<Outcome> {
    let shell = dir(ctx, "shell-dir")?;
    let there = dir(ctx, "project-dir")?;
    let profile = "\n[[profiles]]\nname = \"Project\"\ncommand = \"bash\"\nargs = [\"--norc\", \"--noprofile\"]\nask_cwd = true\n";
    let asked = Run::new(ctx, "asks")
        .config(profile)
        .send(&format!("cd '{}' && echo moved-$((6*7))\r", shell.display()))
        .wait_for("moved-42")
        .action("new_tab_with_profile_2")
        .wait_for_dump("--- palette directory profile=\"Project\"")
        .dump_when("active zone")
        .dump_when("--- focus palette")
        .dump_at(20.0)
        .run()?;
    waited(&asked)?;
    ensure!(asked.dump.tabs.len() == 1, "no tab before a choice: {:?}", asked.dump.tabs);
    ensure!(asked.dump.focus.as_deref() == Some("palette"), "focus: {:?}", asked.dump.focus);
    let rows = palette_rows(&asked);
    ensure!(
        rows.first().is_some_and(|row| row.starts_with(&shown(&shell)) && row.ends_with("active zone")),
        "the shell's directory first: {rows:?}"
    );

    // The shell compares its `pwd` (a long path would wrap on screen), and
    // the marker is assembled by the shell, so the wait can't match its
    // echo of the command.
    let printed = "pwd-is-chosen-42";
    let chosen = Run::new(ctx, "chosen")
        .config(profile)
        .send(&format!("cd '{}' && echo moved-$((6*7))\r", shell.display()))
        .wait_for("moved-42")
        .action("new_tab_with_profile_2")
        .wait_for_dump("--- palette directory profile=\"Project\"")
        .send(&there.display().to_string())
        .wait_for_dump("typed=dir")
        .action("list_confirm")
        .send(&format!("[ \"$(pwd)\" = '{}' ] && echo pwd-is-chosen-$((6*7))\r", there.display()))
        .dump_when(printed)
        .dump_at(20.0)
        .run()?;
    waited(&chosen)?;
    ensure!(chosen.dump.tabs.len() == 2 && chosen.dump.tabs[1].1, "the new tab is the active second: {:?}", chosen.dump.tabs);
    ensure!(chosen.dump.screen.iter().any(|line| line.trim_end() == printed), "the shell's directory: {:?}", chosen.dump.screen);
    Ok(Outcome::Pass)
}

/// `agent-directory-escape`: escape closes the palette, drops the launch
/// (no tab, nothing started) and gives focus back to the shell.
pub fn escape(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = fake(ctx, &received)?;
    let shell = dir(ctx, "shell-dir")?;
    let out = asking(ctx, "escape", &profile, &shell).key("escape").dump_after_last_step(2.0).run()?;
    waited(&out)?;
    ensure!(out.dump.palette.is_empty(), "the palette closed: {:?}", out.dump.palette);
    ensure!(out.dump.tabs.len() == 1, "no tab: {:?}", out.dump.tabs);
    ensure!(out.dump.focus.as_deref() == Some("terminal"), "focus is back in the shell: {:?}", out.dump.focus);
    ensure!(!received.exists(), "the agent started");
    Ok(Outcome::Pass)
}

/// `agent-directory-cli`: `brindle agent` never asks, and starts in the
/// directory it ran in, which is then a recent directory.
pub fn cli(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = fake(ctx, &received)?;
    let shell = dir(ctx, "shell-dir")?;
    let from = dir(ctx, "launched-from")?;
    let launcher = super::instance::Launcher::of(ctx);
    let cwd = from.clone();
    let out = Run::new(ctx, "launch")
        .config(&profile)
        .call_at(2.0, move |_| launcher.launch(&cwd, &["agent", "Fake"]))
        .wait_for(READY)
        .dump_after_last_step(4.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.palette.is_empty(), "no palette for brindle agent: {:?}", out.dump.palette);
    ensure!(out.dump.tabs.len() == 2, "the agent tab opened: {:?}", out.dump.tabs);
    ensure!(started_in(&received)? == from.display().to_string(), "the agent started in {:?}", started_in(&received));

    let again = asking(ctx, "recent", &profile, &shell).dump_when("recent").dump_at(20.0).run()?;
    waited(&again)?;
    ensure!(
        palette_rows(&again).iter().any(|row| row.starts_with(&shown(&from)) && row.ends_with("recent")),
        "the launch's directory is recent: {:?}",
        palette_rows(&again)
    );
    Ok(Outcome::Pass)
}

/// `agent-directory-recent-gone`: a recent directory removed since is
/// listed `not found` and enter on it does nothing; `picker_kill` forgets
/// it, and the file is rewritten without it.
pub fn recent_gone(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = fake(ctx, &received)?;
    let shell = dir(ctx, "shell-dir")?;
    let there = dir(ctx, "still-there")?;
    let gone = ctx.dir.join("removed-since");
    let state = state_dir(ctx);
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let file = state.join("recent-dirs.toml");
    let text = |dirs: &[&Path]| {
        let list: Vec<String> = dirs.iter().map(|dir| format!("{:?}", dir.display().to_string())).collect();
        format!("version = 1\n\n[[hosts]]\ndirs = [{}]\n", list.join(", "))
    };
    std::fs::write(&file, text(&[&gone, &there])).map_err(|e| e.to_string())?;

    let listed = asking(ctx, "shown", &profile, &shell).dump_when("not found").dump_at(20.0).run()?;
    waited(&listed)?;
    let gone_text = gone.display().to_string();
    ensure!(
        palette_rows(&listed).iter().any(|row| row.starts_with(&shown(&gone)) && row.ends_with("not found")),
        "the removed directory is listed gone: {:?}",
        palette_rows(&listed)
    );
    ensure!(
        palette_rows(&listed).iter().any(|row| row.starts_with(&shown(&there)) && row.ends_with("recent")),
        "the other one is still recent: {:?}",
        palette_rows(&listed)
    );

    // Highlight the gone row (the first after the shell's), enter does nothing, kill forgets it.
    let forgotten = asking(ctx, "forgotten", &profile, &shell)
        .wait_for_dump("not found")
        .action("list_down")
        .action("list_confirm")
        .action("picker_kill")
        .wait_for_dump("--- palette directory")
        .dump_after_last_step(4.0)
        .run()?;
    waited(&forgotten)?;
    ensure!(forgotten.dump.tabs.len() == 1, "enter on a removed directory started nothing: {:?}", forgotten.dump.tabs);
    ensure!(
        !palette_rows(&forgotten).iter().any(|row| row.starts_with(&shown(&gone))),
        "the removed directory is forgotten: {:?}",
        palette_rows(&forgotten)
    );
    let saved = std::fs::read_to_string(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
    ensure!(!saved.contains(&gone_text) && saved.contains(&there.display().to_string()), "the file rewritten:\n{saved}");
    Ok(Outcome::Pass)
}
