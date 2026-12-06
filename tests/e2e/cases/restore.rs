//! Session restore: a plain launch reopens the tabs recorded in the state
//! file, in one window, with fallbacks for what changed meanwhile. (A state
//! file of two windows, and one or a config from a version with tmux
//! support, are `main.rs`'s and `workspace/window_tests.rs`'s tests.)

use std::path::{Path, PathBuf};

use super::multi_window::two_processes;
use crate::brindle::{Run, state_dir};
use crate::{Ctx, Outcome, Result, ensure};

fn state_text(ctx: &Ctx) -> Result<String> {
    std::fs::read_to_string(state_dir(ctx).join("session.toml")).map_err(|e| format!("reading the state: {e}"))
}

fn write_state(ctx: &Ctx, text: &str) -> Result {
    let dir = state_dir(ctx);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("session.toml"), text).map_err(|e| e.to_string())
}

fn dir(ctx: &Ctx, name: &str) -> Result<PathBuf> {
    let dir = ctx.dir.join(name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn local(profile: &str, cwd: &Path) -> String {
    format!("[[windows.tabs]]\nkind = \"local\"\nprofile = \"{profile}\"\ncwd = \"{}\"\n", cwd.display())
}

fn state(active: usize, tabs: &[String]) -> String {
    format!("version = 1\n\n[[windows]]\nwidth = 1000.0\nheight = 660.0\nactive = {active}\n\n{}", tabs.join("\n"))
}

fn titles(tabs: &[(String, bool)]) -> Vec<String> {
    tabs.iter().map(|(t, active)| if *active { format!("{t}*") } else { t.clone() }).collect()
}

/// Two local tabs in different directories, the first active: quitting
/// records them, and the next plain launch brings them back.
// Holds the join for: restore-merge-windows and tmux-legacy-config (docs/reference/e2e-audit-ledger.md).
pub fn local_tabs(ctx: &Ctx) -> Result<Outcome> {
    let (a, b) = (dir(ctx, "dir a")?, dir(ctx, "dir-b")?);
    let quote = |p: &Path| format!("'{}'", p.display());
    Run::new(ctx, "record")
        // The next run attaches the same shells, in their directories.
        .keep_detached()
        .restore()
        .default_profile("Shell")
        .send(&format!("cd {}\r", quote(&a)))
        .action("rename_tab")
        .send("  server  ")
        .action("picker_confirm")
        .action("new_tab")
        .send(&format!("cd {}\r", quote(&b)))
        .action("prev_tab")
        .dump_at(9.0)
        .run()?;
    let recorded = state_text(ctx)?;
    ctx.save("recorded.toml", &recorded);
    for want in [
        format!("cwd = \"{}\"", a.display()),
        format!("cwd = \"{}\"", b.display()),
        "title = \"server\"".to_string(),
        "active = 0".to_string(),
        "width = 1000.0".to_string(),
        "height = 660.0".to_string(),
    ] {
        ensure!(recorded.contains(&want), "the state lacks {want:?}:\n{recorded}");
    }
    ensure!(recorded.find(&a.display().to_string()) < recorded.find(&b.display().to_string()), "tab order:\n{recorded}");

    let out = Run::new(ctx, "restore").restore().default_profile("Shell").send("pwd\r").dump_at(4.0).run()?;
    ensure!(titles(&out.dump.tabs) == ["server*", "bash"], "restored tabs {:?}", out.dump.tabs);
    ensure!(printed_pwd(&out.dump.screen, &a), "pwd in the active tab: {:?}", out.dump.screen);
    // The size comes back as it was: the window doesn't grow per restore.
    let again = state_text(ctx)?;
    ensure!(again.contains("width = 1000.0") && again.contains("height = 660.0"), "size after restore:\n{again}");
    Ok(Outcome::Pass)
}

/// A missing profile and a deleted directory fall back to the default
/// profile in the home directory; bad state files and `--no-restore` give
/// a normal launch.
pub fn fallbacks(ctx: &Ctx) -> Result<Outcome> {
    let home = dir(ctx, "home")?;
    let gone = ctx.dir.join("deleted");
    write_state(ctx, &state(0, &[local("Removed", &gone), local("Shell", &ctx.dir)]))?;
    let out = Run::new(ctx, "fallback")
        .restore()
        .default_profile("Shell")
        .env("HOME", &home.display().to_string())
        .send("pwd\r")
        .dump_at(4.0)
        .run()?;
    ensure!(titles(&out.dump.tabs) == ["bash*", "bash"], "restored tabs {:?}", out.dump.tabs);
    ensure!(printed_pwd(&out.dump.screen, &home), "pwd: {:?}", out.dump.screen);
    // The restored tab of the removed profile (the active one) says so.
    let text = out.dump.screen.join("\n");
    ensure!(
        text.contains("this tab's profile \"Removed\" is gone from the config; using Shell"),
        "the restored tab doesn't say its profile is gone: {text:?}"
    );

    for (label, text, log) in [
        ("corrupt", "this is [not a state file", "not a valid state file"),
        ("version", "version = 99\n[[windows]]\n", "unknown format version 99"),
    ] {
        write_state(ctx, text)?;
        let out = Run::new(ctx, label).restore().default_profile("Shell").dump_at(3.0).run()?;
        ensure!(out.dump.tabs.len() == 1, "{label}: tabs {:?}", out.dump.tabs);
        let log_text = std::fs::read_to_string(ctx.dir.join(format!("{label}.log"))).unwrap_or_default();
        ensure!(log_text.contains(log), "{label}: the log doesn't say {log:?}");
    }

    write_state(ctx, &state(0, &[local("Shell", &ctx.dir), local("Shell", &ctx.dir)]))?;
    let out = Run::new(ctx, "no-restore").restore().default_profile("Shell").arg("--no-restore").dump_at(3.0).run()?;
    ensure!(out.dump.tabs.len() == 1, "--no-restore: tabs {:?}", out.dump.tabs);
    Ok(Outcome::Pass)
}

/// The files under `dir` (recursively) named `session.toml` or
/// `session.lock`.
fn state_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("reading {}: {e}", dir.display()))?.path();
        if path.is_dir() {
            found.extend(state_files(&path)?);
        } else if path.file_name().is_some_and(|name| name == "session.toml" || name == "session.lock") {
            found.push(path);
        }
    }
    Ok(found)
}

/// With no state directory (no `BRINDLE_STATE_DIR`, `XDG_STATE_HOME` or
/// `HOME`), a plain launch opens a default tab, its window says the session
/// can't be saved, and nothing is written where it started.
pub fn no_state_dir(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "no-state").restore().default_profile("Shell").no_state_dir().dump_at(4.0).run()?;
    ensure!(out.dump.tabs.len() == 1, "tabs {:?}", out.dump.tabs);
    let line = out.dump.config.as_deref().unwrap_or_default();
    ensure!(line.contains("can't save its session"), "config line {:?}", out.dump.config);
    // The dump came after several of the once-a-second records, and the
    // quit records once more.
    let written = state_files(&ctx.dir)?;
    ensure!(written.is_empty(), "state written without a state directory: {written:?}");
    Ok(Outcome::Pass)
}

/// A plain restore launch whose steps close its only window, so it quits
/// without ever dumping: the dump is due only if the window doesn't close.
fn until_window_closes<'a>(ctx: &'a Ctx, label: &'static str) -> Run<'a> {
    Run::new(ctx, label).restore().dump_at(20.0).expect_exit()
}

/// The only tab exiting closes the window and quits: nothing is left to
/// restore, and the next launch is a normal one without complaints.
pub fn forget_on_exit(ctx: &Ctx) -> Result<Outcome> {
    write_state(ctx, &state(0, &[local("Shell", &ctx.dir)]))?;
    until_window_closes(ctx, "exit").send("exit\r").run()?;
    let text = state_text(ctx)?;
    ctx.save("after-exit.toml", &text);
    ensure!(!text.contains("[[windows"), "a window is still recorded:\n{text}");

    let out = Run::new(ctx, "next").restore().default_profile("Shell").dump_at(3.0).run()?;
    ensure!(out.dump.tabs.len() == 1, "next launch: tabs {:?}", out.dump.tabs);
    let log = std::fs::read_to_string(ctx.dir.join("next.log")).unwrap_or_default();
    ensure!(!log.contains("ignoring session state"), "an empty state is reported as bad:\n{log}");
    Ok(Outcome::Pass)
}

/// Closing the last window while it still has tabs (the close button, or
/// close_window) quits and keeps the tabs for the next launch.
pub fn close_window(ctx: &Ctx) -> Result<Outcome> {
    let kept = dir(ctx, "kept")?;
    // cd at ~1.5 s, recorded by the 2 s poll, window closed at ~2.5 s.
    let cd = format!("cd '{}'\r", kept.display());
    // The next run, `reopen`, attaches the session this quit left detached.
    until_window_closes(ctx, "close").keep_detached().send(&cd).action("close_window").run()?;
    let text = state_text(ctx)?;
    ctx.save("after-close.toml", &text);
    ensure!(text.matches("kind = \"local\"").count() == 1, "recorded tabs:\n{text}");
    ensure!(text.contains(&format!("cwd = \"{}\"", kept.display())), "recorded directory:\n{text}");

    let out = Run::new(ctx, "reopen").restore().default_profile("Shell").send("pwd\r").dump_at(4.0).run()?;
    ensure!(out.dump.tabs.len() == 1, "reopened tabs {:?}", out.dump.tabs);
    ensure!(printed_pwd(&out.dump.screen, &kept), "pwd: {:?}", out.dump.screen);
    Ok(Outcome::Pass)
}

/// A second Brindle started while one runs neither restores nor records.
pub fn second_instance(ctx: &Ctx) -> Result<Outcome> {
    let recorded = state(1, &[local("Shell", &ctx.dir), local("Shell", &ctx.dir)]);
    write_state(ctx, &recorded)?;
    let first = Run::new(ctx, "first").restore().default_profile("Shell").dump_at(7.0);
    let second = Run::new(ctx, "second").restore().default_profile("Shell").dump_at(3.0);
    let (first, second) = two_processes(ctx, first, second)?;
    ensure!(titles(&first.dump.tabs) == ["bash", "bash*"], "first: {:?}", first.dump.tabs);
    ensure!(second.dump.tabs.len() == 1, "second: {:?}", second.dump.tabs);
    let log = std::fs::read_to_string(ctx.dir.join("second.log")).unwrap_or_default();
    ensure!(log.contains("another Brindle owns the session"), "the second run doesn't say why it didn't restore");
    // The first process's two tabs are what's recorded.
    let text = state_text(ctx)?;
    ensure!(text.matches("kind = \"local\"").count() == 2, "recorded:\n{text}");
    Ok(Outcome::Pass)
}

/// Whether `pwd` printed `dir`, which may wrap over several rows in a long
/// checkout path.
fn printed_pwd(screen: &[String], dir: &std::path::Path) -> bool {
    screen.concat().contains(&format!("$ pwd{}bash-", dir.display()))
}
