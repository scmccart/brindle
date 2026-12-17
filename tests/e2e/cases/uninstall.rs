//! Uninstalling with a terminal server running (OpenSpec change
//! `bundle-uninstaller-and-signed-winget`): the uninstall script, and the
//! one-command installer's uninstall option, against a scratch prefix
//! holding this run's Brindle and helper, and the case's own server
//! directory. A Brindle run leaves a detached session and, where one starts,
//! its tray; the server they use is the one the scripts must stop.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::brindle::{Run, desktop_dir, listed_sessions, state_dir};
use crate::common::server::{Isolation, isolate};
use crate::{Ctx, Outcome, Result, ensure};

/// A scratch install: where the scripts look for `brindle` and the helper.
struct Install {
    prefix: PathBuf,
    brindle: PathBuf,
    helper: PathBuf,
}

impl Install {
    fn of(ctx: &Ctx) -> Self {
        let prefix = ctx.dir.join("prefix");
        let bin = if cfg!(windows) { prefix.clone() } else { prefix.join("bin") };
        let exe = |name: &str| bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Self { brindle: exe("brindle"), helper: exe("brindle-remote"), prefix }
    }

    fn place(&self, ctx: &Ctx) -> Result {
        let bin = self.brindle.parent().expect("a binary's directory");
        std::fs::create_dir_all(bin).map_err(|e| format!("creating {}: {e}", bin.display()))?;
        copy(&ctx.bin, &self.brindle)?;
        copy(&ctx.helper, &self.helper)
    }

    fn whole(&self) -> bool {
        self.brindle.is_file() && self.helper.is_file()
    }

    fn gone(&self) -> bool {
        !self.brindle.exists() && !self.helper.exists()
    }
}

fn copy(from: &Path, to: &Path) -> Result {
    std::fs::copy(from, to).map(drop).map_err(|e| format!("copying {} to {}: {e}", from.display(), to.display()))
}

#[derive(Clone, Copy)]
enum Choice {
    None,
    Force,
    KeepServer,
}

#[derive(Clone, Copy)]
enum Script {
    Uninstall,
    OneCommand,
}

/// Runs an uninstall of `install` with no terminal to ask on, and returns
/// whether it succeeded and what it printed.
fn uninstall(ctx: &Ctx, install: &Install, script: Script, option: Choice) -> Result<(bool, String)> {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    let mut command;
    if cfg!(windows) {
        command = Command::new("pwsh");
        command.args(["-NoProfile", "-NonInteractive", "-File"]);
        match script {
            Script::Uninstall => command.arg(scripts.join("uninstall.ps1")),
            Script::OneCommand => command.arg(scripts.join("get.ps1")).arg("-Uninstall"),
        };
        command.arg("-Prefix").arg(&install.prefix);
        match option {
            Choice::None => &mut command,
            Choice::Force => command.arg("-Force"),
            Choice::KeepServer => command.arg("-KeepServer"),
        };
    } else {
        // `setsid` leaves the script no controlling terminal, so it can't
        // ask even when the suite runs in one.
        command = Command::new("setsid");
        command.args(["-w", "sh"]);
        match script {
            Script::Uninstall => command.arg(scripts.join("uninstall.sh")),
            Script::OneCommand => command.arg(scripts.join("get.sh")).arg("--uninstall"),
        };
        match option {
            Choice::None => &mut command,
            Choice::Force => command.arg("--force"),
            Choice::KeepServer => command.arg("--keep-server"),
        };
        command.env("PREFIX", &install.prefix);
    }
    isolate(
        &mut command,
        &Isolation {
            config: &ctx.dir.join("config.toml"),
            state_dir: &state_dir(ctx),
            server_dir: &ctx.server_dir,
            desktop_dir: &desktop_dir(ctx),
            display: &ctx.display,
        },
    );
    let out = command.stdin(Stdio::null()).output().map_err(|e| format!("running the uninstall: {e}"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Ok((out.status.success(), said))
}

/// A long-running program installed as the prefix's `brindle`, ended on drop.
struct StandIn(Child);

impl StandIn {
    fn start(install: &Install) -> Result<Self> {
        std::fs::remove_file(&install.brindle).map_err(|e| e.to_string())?;
        let mut command = Command::new(&install.brindle);
        if cfg!(windows) {
            let root = std::env::var_os("SystemRoot").ok_or("no SystemRoot")?;
            copy(&Path::new(&root).join("System32").join("PING.EXE"), &install.brindle)?;
            command.args(["-n", "600", "127.0.0.1"]);
        } else {
            // bash, waiting on a pipe this holds: `sleep` can be a multicall
            // binary, which refuses to run under another name.
            copy(Path::new("/bin/bash"), &install.brindle)?;
            command.args(["-c", "read _"]).stdin(Stdio::piped());
        }
        let child = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        child.map(Self).map_err(|e| format!("starting the stand-in: {e}"))
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

pub fn stops_server(ctx: &Ctx) -> Result<Outcome> {
    let tray_log = ctx.dir.join("tray.lines");
    Run::new(ctx, "session")
        .tray()
        .keep_detached()
        .env("BRINDLE_TRAY_LOG", &tray_log.display().to_string())
        .dump_at(4.0)
        .run()?;
    let sessions = || -> Result<usize> { Ok(listed_sessions(ctx)?.len()) };
    ensure!(sessions()? == 1, "the run left {} sessions, not 1", sessions()?);
    let install = Install::of(ctx);
    install.place(ctx)?;

    for script in [Script::Uninstall, Script::OneCommand] {
        let (ok, said) = uninstall(ctx, &install, script, Choice::None)?;
        ensure!(!ok && said.contains("1 session still running"), "not refused with a session running: {said}");
        ensure!(install.whole() && sessions()? == 1, "a refused uninstall changed something: {said}");
    }

    let running = StandIn::start(&install)?;
    let (ok, said) = uninstall(ctx, &install, Script::Uninstall, Choice::Force)?;
    ensure!(!ok && said.contains("Brindle is running"), "not refused with Brindle running: {said}");
    ensure!(install.whole() && sessions()? == 1, "a refused uninstall changed something: {said}");
    drop(running);
    install.place(ctx)?;

    let (ok, said) = uninstall(ctx, &install, Script::Uninstall, Choice::KeepServer)?;
    ensure!(ok && install.gone(), "keeping the server didn't uninstall: {said}");
    ensure!(sessions()? == 1, "keeping the server ended its session: {said}");
    install.place(ctx)?;

    let (ok, said) = uninstall(ctx, &install, Script::Uninstall, Choice::Force)?;
    ensure!(ok && install.gone(), "a forced uninstall didn't uninstall: {said}");
    ctx.scale().poll(5.0, "no core, holder or tray left", || {
        Ok(crate::server_processes(&ctx.server_dir).is_empty().then_some(()))
    })?;
    Ok(Outcome::Pass)
}
