//! A usage refusal run beside a case's windows, for the agent cases that
//! still make one. The command line's own refusals (usage errors, an
//! unknown profile, a removed option, `--list-fault-switches`) are
//! `tests/cli.rs`'s, which runs the built binary with no display (OpenSpec
//! change `e2e-move-down`, design D7).

use std::process::{Command, Stdio};

use crate::brindle::state_dir;
use crate::common::server::{Isolation, isolate};
use crate::{Ctx, Result, ensure};

/// Runs Brindle with `args` and the config at `config`, and no display that
/// could show a window, and returns its `brindle: …` line (log lines, such
/// as a broken config's, may come before it) once it has exited with
/// status 2, as a usage error does; its stderr is kept in `<label>.log`.
pub fn usage_refusal(ctx: &Ctx, label: &str, config: &std::path::Path, args: &[&str]) -> Result<String> {
    usage_refusal_from(ctx, label, config, args, Stdio::null())
}

/// [`usage_refusal`] with `stdin` as Brindle's standard input (`-p -`).
pub fn usage_refusal_from(
    ctx: &Ctx,
    label: &str,
    config: &std::path::Path,
    args: &[&str],
    stdin: Stdio,
) -> Result<String> {
    let stderr = ctx.dir.join(format!("{label}.log"));
    let log = std::fs::File::create(&stderr).map_err(|e| format!("creating {}: {e}", stderr.display()))?;
    let mut command = Command::new(&ctx.bin);
    isolate(
        &mut command,
        &Isolation { config, state_dir: &state_dir(ctx), server_dir: &ctx.server_dir, display: &ctx.display },
    );
    // A window would need a display: none is given.
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    let mut child = command
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("starting {}: {e}", ctx.bin.display()))?;
    let exited = ctx.scale().poll(10.0, &format!("brindle {args:?} exiting"), || child.try_wait().map_err(|e| e.to_string()));
    let status = match exited {
        Ok(status) => status,
        Err(why) => {
            child.kill().ok();
            child.wait().ok();
            return Err(why);
        }
    };
    let text = std::fs::read_to_string(&stderr).map_err(|e| format!("reading {}: {e}", stderr.display()))?;
    ensure!(status.code() == Some(2), "brindle {args:?} exited with {status}; see {label}.log");
    let said = text.lines().find(|line| line.starts_with("brindle: "));
    let said = said.ok_or_else(|| format!("brindle {args:?} printed no `brindle: ` line; see {label}.log"))?;
    Ok(said.to_string())
}
