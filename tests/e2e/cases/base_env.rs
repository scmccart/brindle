//! A start that waits while the base environment can't be read (OpenSpec
//! change `windows-env-from-registry`, task 2.4, decision 4), on Linux and
//! Windows alike. The read is the debug-only stand-in
//! `BRINDLE_TEST_BASE_ENV=<n>` (a fault switch), which fails the first `n`
//! reads, as Windows failing to build the environment block does. What the
//! waiting zones, two windows, restored tabs and secrets do with it is
//! `src/workspace/window_tests/base_env.rs`'s.

use crate::brindle::{PROMPT, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// A typed line whose answer, `base-42`, isn't in the line itself: bash's
/// arithmetic expansion, or PowerShell's subexpression.
const ECHO: &str = if cfg!(windows) { "echo base-$(6*7)\r" } else { "echo base-$((6*7))\r" };

/// The shell's prompt, which the first tab shows once its program started.
const SHELL_PROMPT: &str = if cfg!(windows) { PROMPT } else { "$" };

/// Brindle starts with the stand-in failing its first read: the first tab
/// shows the overlay (`--- waiting-env`) and no shell runs. The step that
/// waits for that line is what orders the press after the failed read, and
/// the second read is the stand-in's to let work, so nothing here waits on
/// a clock or a file: the zone's Check again (`--click @unlock-waiting`)
/// reads again, and the shell starts and answers a typed line.
pub fn check_again(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "waits")
        .env("BRINDLE_TEST_BASE_ENV", "1")
        .wait_for_dump("--- waiting-env")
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
