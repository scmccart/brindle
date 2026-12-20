//! One Brindle per state directory: a later launch without debug options
//! hands its request to the running one and exits, and the running one
//! opens it in its window.

use std::path::PathBuf;
use std::process::Command;

use crate::brindle::{Run, desktop_dir, state_dir};
use crate::common::server::{Isolation, isolate};
use crate::{Ctx, Outcome, Result, Scale, ensure};

/// A later launch from `cwd`, sharing the case's state directory. The
/// agent cases hand launches over with it too.
#[derive(Clone)]
pub(super) struct Launcher {
    bin: PathBuf,
    state: PathBuf,
    config: PathBuf,
    server_dir: PathBuf,
    desktop: PathBuf,
    /// The case's display, so a launch that fails to hand itself over opens
    /// there, never on the user's desktop.
    display: String,
    log: PathBuf,
    scale: Scale,
}

impl Launcher {
    pub(super) fn of(ctx: &Ctx) -> Self {
        Self {
            bin: ctx.bin.clone(),
            state: state_dir(ctx),
            config: ctx.dir.join("config.toml"),
            server_dir: ctx.server_dir.clone(),
            desktop: desktop_dir(ctx),
            display: ctx.display.clone(),
            log: ctx.dir.join("launches.log"),
            scale: ctx.scale(),
        }
    }

    /// Runs `brindle ARGS` in `cwd` and waits for it to exit, which it must
    /// do with status 0 within 8 s (stretched). It passes no debug option,
    /// so it hands itself to the running Brindle.
    pub(super) fn launch(&self, cwd: &std::path::Path, args: &[&str]) -> Result {
        self.launch_with(cwd, args, &[])
    }

    /// [`Launcher::launch`] with the variables `vars` set for the launch
    /// alone, such as the stand-in secret store, so a launch that fails to
    /// hand itself over reads no store of the desktop.
    pub(super) fn launch_with(&self, cwd: &std::path::Path, args: &[&str], vars: &[(&str, &std::path::Path)]) -> Result {
        let (status, _) = self.exit_with(cwd, args, std::process::Stdio::null(), vars)?;
        ensure!(status == Some(0), "brindle {args:?} exited with {status:?}; see launches.log");
        Ok(())
    }

    /// Runs `brindle ARGS` in `cwd` as [`Launcher::launch`] does, and
    /// returns its exit code once it has exited and what it printed to
    /// stderr (also appended to `launches.log`).
    fn exit_of(&self, cwd: &std::path::Path, args: &[&str]) -> Result<(Option<i32>, String)> {
        self.exit_with(cwd, args, std::process::Stdio::null(), &[])
    }

    /// Runs `brindle secret ARGS` in `cwd` as [`Launcher::exit_of`] does,
    /// with `stdin` as its standard input (none when `None`) and the
    /// stand-in store the fixture `store` describes, never the desktop's
    /// (`BRINDLE_TEST_SECRET_STORE`): its exit code and stderr.
    pub(super) fn secret(
        &self,
        cwd: &std::path::Path,
        args: &[&str],
        stdin: Option<&std::path::Path>,
        store: &std::path::Path,
    ) -> Result<(Option<i32>, String)> {
        let stdin = match stdin {
            Some(path) => std::fs::File::open(path).map_err(|e| format!("opening {}: {e}", path.display()))?.into(),
            None => std::process::Stdio::null(),
        };
        let args: Vec<&str> = ["secret"].into_iter().chain(args.iter().copied()).collect();
        self.exit_with(cwd, &args, stdin, &[("BRINDLE_TEST_SECRET_STORE", store)])
    }

    /// `brindle secret list` in `cwd` over the stand-in store `store`, as
    /// [`Launcher::secret`] runs it: its exit code, what it printed to
    /// stdout (the names), and its stderr.
    pub(super) fn secret_list(&self, cwd: &std::path::Path, store: &std::path::Path) -> Result<(Option<i32>, String, String)> {
        let path = self.log.with_file_name("secret-list.stdout");
        let file = std::fs::File::create(&path).map_err(|e| format!("creating {}: {e}", path.display()))?;
        let (status, stderr) = self.exit_capturing(
            cwd,
            &["secret", "list"],
            std::process::Stdio::null(),
            file.into(),
            &[("BRINDLE_TEST_SECRET_STORE", store)],
        )?;
        let stdout = std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        Ok((status, stdout, stderr))
    }

    /// [`Launcher::exit_of`] with the standard input `stdin` and the
    /// variables `vars` set for the launch alone.
    fn exit_with(
        &self,
        cwd: &std::path::Path,
        args: &[&str],
        stdin: std::process::Stdio,
        vars: &[(&str, &std::path::Path)],
    ) -> Result<(Option<i32>, String)> {
        self.exit_capturing(cwd, args, stdin, std::process::Stdio::null(), vars)
    }

    /// [`Launcher::exit_with`], its standard output going to `stdout`.
    fn exit_capturing(
        &self,
        cwd: &std::path::Path,
        args: &[&str],
        stdin: std::process::Stdio,
        stdout: std::process::Stdio,
        vars: &[(&str, &std::path::Path)],
    ) -> Result<(Option<i32>, String)> {
        let mut command = Command::new(&self.bin);
        isolate(
            &mut command,
            &Isolation {
                config: &self.config,
                state_dir: &self.state,
                server_dir: &self.server_dir,
                desktop_dir: &self.desktop,
                display: &self.display,
            },
        );
        command.envs(vars.iter().copied());
        let mut child = command
            .args(args)
            .current_dir(cwd)
            .stdin(stdin)
            .stdout(stdout)
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("launching {args:?}: {e}"))?;
        let exited = self.scale.poll(8.0, &format!("brindle {args:?} exiting"), || child.try_wait().map_err(|e| e.to_string()));
        let status = match exited {
            Ok(status) => status,
            Err(why) => {
                child.kill().ok();
                child.wait().ok();
                return Err(format!("{why}: it opened a Brindle of its own?"));
            }
        };
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            std::io::Read::read_to_string(&mut pipe, &mut stderr).map_err(|e| e.to_string())?;
        }
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(&self.log).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut log, format!("--- brindle {args:?}: {status}\n{stderr}").as_bytes())
            .map_err(|e| e.to_string())?;
        Ok((status.code(), stderr))
    }

    /// Runs `brindle ARGS` in `cwd`, which must be refused with status 2,
    /// and returns the first line it printed.
    pub(super) fn refused(&self, cwd: &std::path::Path, args: &[&str]) -> Result<String> {
        let (status, stderr) = self.exit_of(cwd, args)?;
        ensure!(status == Some(2), "brindle {args:?} exited with {status:?}, not 2: {stderr:?}");
        Ok(stderr.lines().next().unwrap_or_default().to_string())
    }
}

/// A plain launch beside the running Brindle exits and opens nothing; a
/// `brindle terminal -e` launch from a shell in another directory exits,
/// and its command runs there, in a new active tab of the running Brindle.
// Holds the join for: instance-terminal-tab (docs/reference/e2e-audit-ledger.md).
pub fn second_launch(ctx: &Ctx) -> Result<Outcome> {
    let launcher = Launcher::of(ctx);
    let elsewhere = ctx.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).map_err(|e| e.to_string())?;
    let cwd = elsewhere.clone();
    let out = Run::new(ctx, "run")
        .profile("Shell")
        .default_profile("Shell")
        .send("echo first-tab\r")
        .call_at(2.0, move |_| {
            launcher.launch(&cwd, &[])?;
            launcher.launch(&cwd, &["terminal", "-e", "sh", "-c", "echo forwarded-$((40+2)) in $(pwd); exec sleep 100"])
        })
        .wait_for("forwarded-42")
        .dump_at(10.0)
        .run()?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "tabs: {:?}", out.dump.tabs);
    let shown = out.dump.screen.concat();
    ensure!(shown.contains(&format!("forwarded-42 in {}", elsewhere.display())), "screen: {:?}", out.dump.screen);
    Ok(Outcome::Pass)
}

/// A forwarded `brindle terminal wrk` is refused by the running Brindle,
/// with its profiles, and the launch exits 2 with the window unchanged.
/// Once the running Brindle has reloaded a config that adds `Logs`, a
/// forwarded `brindle terminal Logs` opens that profile's tab.
// Holds the join for: agent-launch-kinds's handed runs (docs/reference/e2e-audit-ledger.md).
pub fn unknown_profile(ctx: &Ctx) -> Result<Outcome> {
    let launcher = Launcher::of(ctx);
    let cwd = ctx.dir.clone();
    let config = ctx.dir.join("config.toml");
    let scale = ctx.scale();
    let out = Run::new(ctx, "run")
        .profile("Shell")
        .default_profile("Shell")
        .call_at(2.0, move |_| {
            let said = launcher.refused(&cwd, &["terminal", "wrk"])?;
            ensure!(said.contains("no profile is named \"wrk\" (the profiles are: Shell)"), "the refusal says {said:?}");
            let mut text = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
            text += "\n[[profiles]]\nname = \"Logs\"\ncommand = \"sh\"\nargs = [\"-c\", \"echo logs-$((1+1)); exec sleep 100\"]\n";
            std::fs::write(&config, text).map_err(|e| e.to_string())?;
            // Refused until the running Brindle has reloaded the file.
            scale.poll(10.0, "the running Brindle taking `terminal Logs`", || match launcher.exit_of(&cwd, &["terminal", "Logs"])? {
                (Some(0), _) => Ok(Some(())),
                (Some(2), _) => Ok(None),
                (status, stderr) => Err(format!("brindle terminal Logs exited with {status:?}: {stderr:?}")),
            })
        })
        .wait_for("logs-2")
        .dump_at(10.0)
        .run()?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "tabs: {:?}", out.dump.tabs);
    ensure!(out.dump.screen.iter().any(|l| l.contains("logs-2")), "screen: {:?}", out.dump.screen);
    ensure!(out.dump.wait_timeouts.is_empty(), "waits that gave up: {:?}", out.dump.wait_timeouts);
    Ok(Outcome::Pass)
}

/// `brindle --attach ID` beside the running Brindle opens that detached
/// session there.
pub fn attach(ctx: &Ctx) -> Result<Outcome> {
    Run::new(ctx, "first").keep_detached().profile("Shell").send("echo attach-$((1+1))\r").dump_when("attach-2").dump_at(4.0).run()?;
    let helper = ctx.helper.clone();
    let server_dir = ctx.server_dir.clone();
    let listed = Command::new(&helper)
        .arg("list")
        .env("BRINDLE_SERVER_DIR", &server_dir)
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&listed.stdout).into_owned();
    let id = text
        .lines()
        .find(|l| l.split('\t').nth(2) == Some("detached"))
        .and_then(|l| l.split('\t').next())
        .ok_or_else(|| format!("no detached session: {text:?}"))?
        .to_string();
    let launcher = Launcher::of(ctx);
    let cwd = ctx.dir.clone();
    let out = Run::new(ctx, "run")
        .keep_detached()
        .profile("Shell")
        .default_profile("Shell")
        .call_at(2.0, move |_| launcher.launch(&cwd, &["--attach", &id]))
        .wait_for("attach-2")
        .dump_at(8.0)
        .run()?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "tabs: {:?}", out.dump.tabs);
    ensure!(out.dump.screen.iter().any(|l| l.contains("attach-2")), "screen: {:?}", out.dump.screen);
    Ok(Outcome::Pass)
}
