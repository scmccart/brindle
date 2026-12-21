//! A start that waits while the base environment can't be read (OpenSpec
//! change `windows-env-from-registry`, task 2.4, decision 4), on Linux and
//! Windows alike. The read is the debug-only stand-in
//! `BRINDLE_TEST_BASE_ENV=<file>` (a fault switch), which fails until the
//! file exists, as Windows failing to build the environment block does.
//! What the waiting zones, two windows, restored tabs and secrets do with
//! it is `src/workspace/window_tests/base_env.rs`'s.

use crate::brindle::{PROMPT, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// What Brindle logs at warn for each read that failed.
const FAILED_READ: &str = "couldn't read the user's environment variables";

/// A typed line whose answer, `base-42`, isn't in the line itself: bash's
/// arithmetic expansion, or PowerShell's subexpression.
const ECHO: &str = if cfg!(windows) { "echo base-$(6*7)\r" } else { "echo base-$((6*7))\r" };

/// The shell's prompt, which the first tab shows once its program started.
const SHELL_PROMPT: &str = if cfg!(windows) { PROMPT } else { "$" };

/// Brindle starts with the stand-in naming a file that isn't there: the
/// first tab shows the overlay (`--- waiting-env`) and no shell runs. The
/// case's timeline call waits for Brindle's log to say the read failed, and
/// only then creates the file, so the file can't appear before the tab's
/// first read; the zone's Check again (`--click @unlock-waiting`) then
/// reads again, and the shell starts and answers a typed line.
pub fn check_again(ctx: &Ctx) -> Result<Outcome> {
    let ready = ctx.dir.join("base-ready");
    let log = ctx.dir.join("waits.log");
    let (scale, file) = (ctx.scale(), ready.clone());
    let out = Run::new(ctx, "waits")
        .env("BRINDLE_TEST_BASE_ENV", &ready.display().to_string())
        .wait_for_dump("--- waiting-env")
        .call_at(0.0, move |_| {
            scale.poll(20.0, "Brindle's log saying the base environment couldn't be read", || {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                Ok(text.contains(FAILED_READ).then_some(()))
            })?;
            std::fs::write(&file, "ready").map_err(|e| format!("writing {}: {e}", file.display()))
        })
        .click_element("unlock-waiting")
        .wait_for(SHELL_PROMPT)
        .send(ECHO)
        .wait_for("base-42")
        .dump_at(if cfg!(windows) { 30.0 } else { 12.0 })
        .run()?;
    ensure!(
        out.dump.wait_timeouts.is_empty() && out.dump.wait_pending.is_empty(),
        "waits left in {:?}\nthe screen: {:?}",
        out.dump,
        out.dump.screen
    );
    ensure!(out.dump.screen.iter().any(|row| row.contains("base-42")), "the shell never ran: {:?}", out.dump.screen);
    ensure!(out.dump.waiting_env.is_none(), "the tab still waits: {:?}", out.dump.waiting_env);
    Ok(Outcome::Pass)
}
