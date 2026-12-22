//! The background indicator (OpenSpec change `server-tray-indicator`) on
//! Linux, through its stand-in: with `BRINDLE_TRAY_LOG` set, the tray Brindle
//! starts shows nothing and appends what it would show to that file
//! (`shown …`, `menu …`, `hidden`, `exit <reason>`; `src/tray/model.rs`'s
//! `log_lines`), so the cases need no StatusNotifierItem host.
//!
//! The generated config turns the tray off; these runs turn it on
//! ([`Run::tray`]). The tray inherits the run's isolation, so it uses the
//! case's server directory, and the stop step waits for it to notice the
//! server is gone (`common::server::stop`). Every wait polls through the
//! case's [`Scale`] and is gated on the stand-in's file or the process list.

use std::path::PathBuf;
use std::process::Command;

use super::Gate;
use super::agent::{Script, ask};
use crate::brindle::{Run, TRAY_OFF, TRAY_ON};
use crate::{Ctx, Outcome, Result, Scale, ensure};

/// How long a session takes to show once its owner left: the model's
/// `SETTLE_SECS` (10 s) and a poll (2 s), with room.
const SETTLED: f64 = 30.0;

/// How long the tray keeps going without a core: the model's `GONE_LIMIT`
/// (15 s) and a reconnect, with room.
const GONE: f64 = 25.0;

/// The stand-in's file in the case directory.
#[derive(Clone)]
struct TrayLog {
    path: PathBuf,
    scale: Scale,
}

impl TrayLog {
    fn of(ctx: &Ctx) -> Self {
        Self { path: ctx.dir.join("tray.lines"), scale: ctx.scale() }
    }

    /// The value of `BRINDLE_TRAY_LOG` for a run.
    fn env(&self) -> String {
        self.path.display().to_string()
    }

    fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(&self.path).unwrap_or_default().lines().map(str::to_string).collect()
    }

    /// Polls the file until `ok` holds for its lines.
    fn wait(&self, secs: f64, what: &str, ok: impl Fn(&[String]) -> bool) -> Result<Vec<String>> {
        self.scale.poll(secs, what, || {
            let lines = self.lines();
            Ok(ok(&lines).then_some(lines))
        })
        .map_err(|why| format!("{why}; the tray wrote {:?}", self.lines()))
    }

    /// Waits for the last view to be shown with these counts.
    fn shows(&self, secs: f64, terminals: usize, agents: usize, attention: usize) -> Result<Vec<String>> {
        let prefix = format!("shown terminals={terminals} agents={agents} attention={attention} ");
        self.wait(secs, &format!("`{prefix}…`"), |lines| last_view(lines).is_some_and(|view| view.starts_with(&prefix)))
    }

    /// Waits for the tray's exit line with `reason`.
    fn exits(&self, secs: f64, reason: &str) -> Result<Vec<String>> {
        let line = format!("exit {reason}");
        self.wait(secs, &format!("`{line}`"), |lines| lines.last().is_some_and(|last| *last == line))
    }
}

/// The last `shown …` or `hidden` line.
fn last_view(lines: &[String]) -> Option<&str> {
    lines.iter().rev().map(String::as_str).find(|line| line.starts_with("shown ") || *line == "hidden")
}

/// The case's tray processes.
fn trays(ctx: &Ctx) -> Vec<u32> {
    trays_in(&ctx.server_dir)
}

/// A command for the tab that prints `tray-2` once a tray has started: the
/// tray's process opens `tray.log` in the server directory as it comes up.
fn wait_for_tray(dir: &std::path::Path) -> String {
    // `send` reads backslashes as escapes, so the path is written with `/`.
    let log = dir.join("tray.log").display().to_string().replace('\\', "/");
    if cfg!(windows) {
        format!("while (-not (Test-Path '{log}')) {{ Start-Sleep -Milliseconds 100 }}; 'tray-' + (1+1)")
    } else {
        format!("while [ ! -e '{log}' ]; do sleep 0.1; done; echo tray-$((1+1))")
    }
}

fn trays_in(dir: &std::path::Path) -> Vec<u32> {
    crate::server_processes(dir).into_iter().filter(|(_, role)| role == crate::TRAY).map(|(pid, _)| pid).collect()
}

/// Waits for exactly one tray, and returns its pid.
fn one_tray(scale: Scale, dir: &std::path::Path) -> Result<u32> {
    scale.poll(10.0, "one tray process", || {
        let pids = trays_in(dir);
        ensure!(pids.len() <= 1, "more than one tray: {pids:?}");
        Ok(pids.first().copied())
    })
}

/// The case's core, when one runs.
fn core(ctx: &Ctx) -> Option<u32> {
    crate::server_processes(&ctx.server_dir).into_iter().find(|(_, role)| role == "serve").map(|(pid, _)| pid)
}

/// Runs `brindle-remote ARGS` against the case's server.
fn helper(ctx: &Ctx, args: &[&str]) -> Result {
    let out = Command::new(&ctx.helper)
        .args(args)
        .env("BRINDLE_SERVER_DIR", &ctx.server_dir)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("running {}: {e}", ctx.helper.display()))?;
    ensure!(out.status.success(), "brindle-remote {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}

fn kill(pid: u32) -> Result {
    let status = Command::new("kill").args(["-KILL", &pid.to_string()]).status().map_err(|e| e.to_string())?;
    ensure!(status.success(), "kill -KILL {pid}: {status}");
    Ok(())
}

/// Rewrites the run's config file with `[server] tray` set to `on`.
fn set_tray(config: &std::path::Path, on: bool) -> Result {
    let text = std::fs::read_to_string(config).map_err(|e| format!("reading {}: {e}", config.display()))?;
    let (from, to) = if on { (TRAY_OFF, TRAY_ON) } else { (TRAY_ON, TRAY_OFF) };
    ensure!(text.contains(from), "the config has no {from:?}");
    std::fs::write(config, text.replacen(from, to, 1)).map_err(|e| format!("writing {}: {e}", config.display()))
}

/// A run with the tray on and its stand-in, leaving its sessions detached.
fn run<'a>(ctx: &'a Ctx, label: &'static str, log: &TrayLog) -> Run<'a> {
    Run::new(ctx, label).tray().keep_detached().env("BRINDLE_TRAY_LOG", &log.env())
}

/// Two local tabs, then a quit: the tray, started with the first, shows
/// both terminals once they settle, with the tooltip and the menu's rows.
pub fn quit_shows_sessions(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    // The run quits once the tray is up, however long its start takes.
    run(ctx, "two", &log)
        .action("new_tab_with_profile_1")
        .prompt()
        .send(&format!("{}\r", wait_for_tray(&ctx.server_dir)))
        .dump_when("tray-2")
        .dump_at(15.0)
        .run()?;
    let lines = log.shows(SETTLED, 2, 0, 0)?;
    let tooltip = "tooltip=\"Brindle: 2 terminals in the background\"";
    ensure!(last_view(&lines).is_some_and(|view| view.ends_with(tooltip)), "no {tooltip}: {lines:?}");
    for row in ["menu open \"Open Brindle\"", "menu end stop sessions=2 \"Stop Terminal Server\""] {
        ensure!(lines.iter().any(|line| line == row), "no {row:?}: {lines:?}");
    }
    let sessions = lines.iter().filter(|line| line.starts_with("menu session id=")).count();
    ensure!(sessions == 2, "{sessions} session rows: {lines:?}");
    ensure!(trays(ctx).len() == 1, "trays: {:?}", trays(ctx));
    Ok(Outcome::Pass)
}

/// A relaunch that attaches the background sessions hides the indicator,
/// the same tray process going on; the relaunch's quit shows it again.
pub fn relaunch_hides(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    run(ctx, "first", &log).dump_at(3.0).run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    let tray = one_tray(ctx.scale(), &ctx.server_dir)?;
    let (watched, dir, scale) = (log.clone(), ctx.server_dir.clone(), ctx.scale());
    run(ctx, "again", &log)
        .restore()
        .call_at(2.0, move |_| {
            watched.wait(10.0, "`hidden`", |lines| last_view(lines) == Some("hidden"))?;
            let now = one_tray(scale, &dir)?;
            ensure!(now == tray, "tray {now}, not {tray}");
            Ok(())
        })
        .dump_at(6.0)
        .run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    ensure!(trays(ctx) == [tray], "trays: {:?}, not [{tray}]", trays(ctx));
    Ok(Outcome::Pass)
}

/// An agent blocked on a permission when Brindle quits: the indicator
/// counts it and says it needs you.
pub fn agent_waiting(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    let received = ctx.dir.join("received.jsonl");
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(ask("p1"))
        .step(format!("wait-file {}", ctx.dir.join("never").display()))
        .profile(ctx, "waiting")?;
    run(ctx, "agent", &log)
        .config(&profile)
        .agent("Fake")
        .first_prompt("one")
        .dump_when("outcome=pending")
        .dump_at(12.0)
        .run()?;
    let lines = log.shows(SETTLED, 0, 1, 1)?;
    let tooltip = "tooltip=\"Brindle: 1 agent in the background · 1 agent needs you\"";
    ensure!(last_view(&lines).is_some_and(|view| view.ends_with(tooltip)), "no {tooltip}: {lines:?}");
    ensure!(
        lines.iter().any(|line| line.starts_with("menu session id=") && line.ends_with(" · waiting for you\"")),
        "no waiting row: {lines:?}"
    );
    Ok(Outcome::Pass)
}

/// Brindle killed (SIGKILL) with a local tab: the tray, outside its process
/// tree, shows the session once its owner's absence has settled.
pub fn brindle_killed(ctx: &Ctx) -> Result<Outcome> {
    killed(ctx, kill)
}

/// Windows: Brindle's whole process tree ended (`taskkill /T /F`) with a
/// local tab: the tray, started through its launch step outside the tree
/// and any job, shows the session.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn process_tree(ctx: &Ctx) -> Result<Outcome> {
    if let Some(outcome) = elevated_starts_none(ctx)? {
        return Ok(outcome);
    }
    killed(ctx, |pid| {
        let status = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        ensure!(status.success(), "taskkill /T /F /PID {pid}: {status}");
        Ok(())
    })
}

/// Brindle ended by `end` once its tray runs; the tray shows the session.
fn killed(ctx: &Ctx, end: fn(u32) -> Result) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    let (scale, dir) = (ctx.scale(), ctx.server_dir.clone());
    run(ctx, "killed", &log)
        .call_at(3.0, move |brindle| {
            one_tray(scale, &dir)?;
            end(brindle)
        })
        .expect_killed()
        .dump_at(20.0)
        .run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    Ok(Outcome::Pass)
}

/// Windows: [`quit_shows_sessions`], the tray running from its stable copy
/// under the case's server directory (`<BRINDLE_SERVER_DIR>\tray`), which
/// the packaged zip's binary makes too.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn quit_shows_sessions_windows(ctx: &Ctx) -> Result<Outcome> {
    if let Some(outcome) = elevated_starts_none(ctx)? {
        return Ok(outcome);
    }
    quit_shows_sessions(ctx)?;
    let copy = ctx.server_dir.join("tray").join("brindle.exe");
    ensure!(copy.is_file(), "no stable copy at {}", copy.display());
    Ok(Outcome::Pass)
}

/// Windows, run elevated (CI's runners, which can't start an unelevated
/// Brindle): an elevated Brindle's server has no indicator
/// (`tray::start::Skip::Elevated`), so a run with the tray on and a local
/// tab left behind starts none and its stand-in writes nothing. `None`
/// when unelevated: the case goes on to its tray.
#[cfg(windows)]
fn elevated_starts_none(ctx: &Ctx) -> Result<Option<Outcome>> {
    if !crate::winproc::elevated().map_err(|e| format!("reading this process's token: {e}"))? {
        return Ok(None);
    }
    let log = TrayLog::of(ctx);
    run(ctx, "elevated", &log).dump_at(3.0).run()?;
    let dir = ctx.server_dir.clone();
    let mut seen = Vec::new();
    ctx.scale().observe_for(4.0, || seen.extend(trays_in(&dir)));
    ensure!(seen.is_empty(), "an elevated Brindle started trays: {seen:?}");
    ensure!(!log.path.exists(), "the tray wrote {:?}", log.lines());
    Ok(Some(Outcome::Pass))
}

#[cfg(not(windows))]
fn elevated_starts_none(_: &Ctx) -> Result<Option<Outcome>> {
    Ok(None)
}

/// The last background session's program exits: the tray exits
/// (`no-sessions`), and the core and holders go after it, the tray having
/// kept nothing running.
pub fn last_session_ends(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    let gate = Gate::new(ctx, "end");
    run(ctx, "last", &log).send(&format!("{}; exit\r", gate.wait())).dump_at(3.0).run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    std::fs::write(&gate.0, "").map_err(|e| format!("opening the gate: {e}"))?;
    log.exits(15.0, "no-sessions")?;
    let lines = log.lines();
    ensure!(lines.iter().rev().nth(1).map(String::as_str) == Some("hidden"), "no `hidden` before the exit: {lines:?}");
    let dir = ctx.server_dir.clone();
    ctx.scale().poll(15.0, "the core, holders and tray gone", || {
        Ok(crate::server_processes(&dir).is_empty().then_some(()))
    })?;
    Ok(Outcome::Pass)
}

/// `brindle-remote stop` while the indicator shows: the tray exits within
/// `GONE_LIMIT` (`server-gone`), starting no core.
pub fn server_stopped(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    run(ctx, "stopped", &log).dump_at(3.0).run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    helper(ctx, &["stop"])?;
    log.exits(GONE, "server-gone")?;
    let dir = ctx.server_dir.clone();
    ctx.scale().poll(5.0, "the tray gone", || Ok(trays_in(&dir).is_empty().then_some(())))?;
    ensure!(core(ctx).is_none(), "a core runs: {:?}", crate::server_processes(&ctx.server_dir));
    Ok(Outcome::Pass)
}

/// The core killed while the indicator shows, and started again by a
/// second Brindle: the tray keeps what it showed (no `hidden` line), is the
/// same process, and counts the second run's tab after its quit.
pub fn core_restart(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    run(ctx, "first", &log).dump_at(3.0).run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    let tray = one_tray(ctx.scale(), &ctx.server_dir)?;
    let old = core(ctx).ok_or("no core")?;
    kill(old)?;
    // A launch that restores nothing starts a core and opens a tab of its
    // own, leaving the first run's session in the background.
    run(ctx, "second", &log).dump_at(4.0).run()?;
    let lines = log.shows(SETTLED, 2, 0, 0)?;
    ensure!(!lines.iter().any(|line| line == "hidden" || line.starts_with("exit ")), "the tray hid or left: {lines:?}");
    ensure!(core(ctx).is_some_and(|now| now != old), "the core wasn't restarted: {:?}", core(ctx));
    ensure!(trays(ctx) == [tray], "trays: {:?}, not [{tray}]", trays(ctx));
    Ok(Outcome::Pass)
}

/// `tray = false` (the generated config's own): a quit with local tabs
/// starts no tray and writes no stand-in file.
pub fn off(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    Run::new(ctx, "off").keep_detached().env("BRINDLE_TRAY_LOG", &log.env()).dump_at(3.0).run()?;
    let dir = ctx.server_dir.clone();
    let mut seen = Vec::new();
    ctx.scale().observe_for(2.0, || seen.extend(trays_in(&dir)));
    ensure!(seen.is_empty(), "trays ran: {seen:?}");
    ensure!(!log.path.exists(), "the tray wrote {:?}", log.lines());
    Ok(Outcome::Pass)
}

/// The key changed while things run: Brindle starts a tray when a reload
/// turns it on, and the tray exits (`turned-off`) when the file turns it
/// off again.
pub fn turned_off_live(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    let config = ctx.dir.join("config.toml");
    let (written, scale, dir) = (config.clone(), ctx.scale(), ctx.server_dir.clone());
    Run::new(ctx, "live")
        .keep_detached()
        .env("BRINDLE_TRAY_LOG", &log.env())
        .call_at(2.0, move |_| {
            ensure!(trays_in(&dir).is_empty(), "a tray before the reload: {:?}", trays_in(&dir));
            set_tray(&written, true)?;
            one_tray(scale, &dir).map(drop)
        })
        .dump_at(5.0)
        .run()?;
    log.shows(SETTLED, 1, 0, 0)?;
    set_tray(&config, false)?;
    log.exits(10.0, "turned-off")?;
    let dir = ctx.server_dir.clone();
    ctx.scale().poll(5.0, "the tray gone", || Ok(trays_in(&dir).is_empty().then_some(())))?;
    Ok(Outcome::Pass)
}

/// Five local tabs, each ensuring a tray: one tray process runs.
pub fn one_process(ctx: &Ctx) -> Result<Outcome> {
    let log = TrayLog::of(ctx);
    let (scale, dir) = (ctx.scale(), ctx.server_dir.clone());
    let mut five = run(ctx, "five", &log);
    for _ in 0..4 {
        five = five.action("new_tab_with_profile_1");
    }
    five.call_at(6.0, move |_| {
        one_tray(scale, &dir)?;
        let mut most = 0;
        scale.observe_for(1.0, || most = most.max(trays_in(&dir).len()));
        ensure!(most == 1, "{most} trays at once");
        Ok(())
    })
    .dump_at(8.0)
    .run()?;
    log.shows(SETTLED, 5, 0, 0)?;
    ensure!(trays(ctx).len() == 1, "trays: {:?}", trays(ctx));
    Ok(Outcome::Pass)
}
