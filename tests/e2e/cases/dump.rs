//! The debug dump's grid line, which every pixel case relies on, and its
//! `--wait-for` lines, and the ready-paced runs of `--dump-when`.

use std::time::{Duration, Instant};

use super::cells;
use crate::brindle::{Run, theme};
use crate::{Ctx, Outcome, Result, ensure};

/// A red cell printed at column 5 of row 2 is found where the dumped grid
/// geometry says that cell is, and its neighbours aren't red. (Octal
/// escapes: `--send` turns a backslash-n or -e into a real control.)
pub fn grid_geometry(ctx: &Ctx) -> Result<Outcome> {
    let print = r"clear; printf '\012\012     \033[41m \033[0m\012'\r";
    let out = Run::new(ctx, "run").send(print).capture_at(3.5).dump_at(5.0).run()?;
    let image = out.image.as_ref().unwrap();
    let cells = cells(&out)?;
    let red = cells.rect(5, 2, 1, 1);
    let area = ((red.x1 - red.x0) * (red.y1 - red.y0)) as usize;
    image.expect("cell 5,2", red, theme::RED, area * 3 / 4)?;
    for (col, row) in [(4, 2), (6, 2), (5, 1), (5, 3)] {
        image.expect_none(&format!("cell {col},{row}"), cells.rect(col, row, 1, 1), theme::RED)?;
    }
    Ok(Outcome::Pass)
}

/// A `--wait-for` whose text never appears gives up after 30 step
/// intervals (3 s at 0.1 s), and the dump names it. The text is one no
/// program prints, so nothing depends on the shell.
pub fn wait_for_timeout(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run").step_interval(0.1).wait_for("NEVER").dump_at(6.0).run()?;
    ensure!(out.dump.wait_timeouts == ["NEVER"], "timeouts {:?}", out.dump.wait_timeouts);
    ensure!(out.dump.wait_pending.is_empty(), "pending {:?}", out.dump.wait_pending);
    let raw = std::fs::read_to_string(ctx.dir.join("run.dump")).map_err(|e| e.to_string())?;
    ensure!(raw.lines().any(|l| l == "--- wait-for timeout \"NEVER\""), "no timeout line in the dump:\n{raw}");
    Ok(Outcome::Pass)
}

/// A `--wait-for` still waiting when the dump is taken (its limit is 30
/// step intervals, long past the dump) is reported as pending.
pub fn wait_for_pending(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run").wait_for("NEVER").dump_at(3.0).run()?;
    ensure!(out.dump.wait_pending == ["NEVER"], "pending {:?}", out.dump.wait_pending);
    ensure!(out.dump.wait_timeouts.is_empty(), "timeouts {:?}", out.dump.wait_timeouts);
    let raw = std::fs::read_to_string(ctx.dir.join("run.dump")).map_err(|e| e.to_string())?;
    ensure!(raw.lines().any(|l| l == "--- wait-for pending \"NEVER\""), "no pending line in the dump:\n{raw}");
    Ok(Outcome::Pass)
}

/// A wait that finds its text leaves neither line, nor does a dump with no
/// `--wait-for` step.
pub fn wait_for_clean(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "found").send("echo clean-$((1+1))\r").wait_for("clean-2").dump_at(5.0).run()?;
    ensure!(out.dump.wait_pending.is_empty() && out.dump.wait_timeouts.is_empty(), "found wait left lines in {:?}", out.dump);
    let out = Run::new(ctx, "none").dump_at(2.0).run()?;
    ensure!(out.dump.wait_pending.is_empty() && out.dump.wait_timeouts.is_empty(), "wait lines in {:?}", out.dump);
    let raw = std::fs::read_to_string(ctx.dir.join("none.dump")).map_err(|e| e.to_string())?;
    ensure!(!raw.contains("--- wait-for"), "wait lines in the dump:\n{raw}");
    Ok(Outcome::Pass)
}

/// The raw dump a run saved (`<label>.dump`), for the lines `Dump` folds
/// away and for a run `Run::run` failed.
fn raw_dump(ctx: &Ctx, label: &str) -> Result<String> {
    std::fs::read_to_string(ctx.dir.join(format!("{label}.dump"))).map_err(|e| format!("{label}.dump: {e}"))
}

/// A run's log (`<label>.log`).
fn run_log(ctx: &Ctx, label: &str) -> Result<String> {
    std::fs::read_to_string(ctx.dir.join(format!("{label}.log"))).map_err(|e| format!("{label}.log: {e}"))
}

/// `--dump-when` (OpenSpec change `e2e-wait-backoff`): a run dumps as soon
/// as its text shows after the last step, long before its deadline, and
/// says nothing of `--dump-when`; with two texts, it waits for both.
pub fn dump_when_early(ctx: &Ctx) -> Result<Outcome> {
    let started = Instant::now();
    let out = Run::new(ctx, "early").send("echo ready-$((1+1))\r").dump_when("ready-2").dump_at(20.0).run()?;
    let took = started.elapsed();
    ensure!(out.dump.screen.iter().any(|l| l == "ready-2"), "screen {:?}", out.dump.screen);
    ensure!(!raw_dump(ctx, "early")?.contains("--- dump-when"), "a dump-when line in early.dump");
    let deadline = Duration::from_secs_f64(ctx.secs(20.0));
    ensure!(took < deadline, "the run took {took:?}, not less than its {deadline:?} deadline");

    let out = Run::new(ctx, "both")
        .send("echo a-$((1+1))\r")
        .send("echo b-$((2+2))\r")
        .dump_when("a-2")
        .dump_when("b-4")
        .dump_at(20.0)
        .run()?;
    for text in ["a-2", "b-4"] {
        ensure!(out.dump.screen.iter().any(|l| l == text), "no {text} on the screen {:?}", out.dump.screen);
    }
    Ok(Outcome::Pass)
}

/// The condition is checked only after the last step: focus is on the
/// terminal before the palette opens too, but the dump is the one after
/// escape closed it.
pub fn dump_when_after_steps(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run")
        .action("open_command_palette")
        .key("escape")
        .dump_when("--- focus terminal")
        .dump_at(10.0)
        .run()?;
    ensure!(out.dump.palette.is_empty(), "the palette shows: {:?}", out.dump.palette);
    ensure!(out.dump.focus.as_deref() == Some("terminal"), "focus {:?}", out.dump.focus);
    let log = run_log(ctx, "run")?;
    ensure!(log.contains("--dump-when: dumped") && log.contains(": matched"), "no matched note in run.log:\n{log}");
    Ok(Outcome::Pass)
}

/// A text that never shows: the dump comes at the deadline, ending with its
/// timeout line, and the run fails naming it. With a wait still pending at
/// the deadline, the wait's line comes first.
pub fn dump_when_timeout(ctx: &Ctx) -> Result<Outcome> {
    let failed = Run::new(ctx, "never").dump_when("NEVER").dump_at(3.0).run().err().unwrap_or_default();
    ensure!(failed.contains("\"NEVER\"") && failed.contains("never.dump"), "the run gave {failed:?}");
    let raw = raw_dump(ctx, "never")?;
    ensure!(raw.lines().last() == Some("--- dump-when timeout \"NEVER\""), "the last line of never.dump:\n{raw}");
    ensure!(raw.contains("--- screen "), "never.dump has no screen:\n{raw}");

    let failed = Run::new(ctx, "pending").wait_for("NEVER").dump_when("NEVER").dump_at(3.0).run().err().unwrap_or_default();
    ensure!(failed.contains("\"NEVER\""), "the run gave {failed:?}");
    let raw = raw_dump(ctx, "pending")?;
    let tail: Vec<&str> = raw.lines().rev().take(2).collect();
    ensure!(
        tail == ["--- dump-when timeout \"NEVER\"", "--- wait-for pending \"NEVER\""],
        "the last lines of pending.dump:\n{raw}"
    );
    Ok(Outcome::Pass)
}

/// Ready pacing: the step after a wait runs at once, though at the
/// interval's spacing it would be due long after the deadline; plain steps
/// keep the interval, so the second `--send` hasn't run by the deadline.
/// The interval is far longer than the deadline, so no timing is asserted.
pub fn dump_when_pacing(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "fast")
        .step_interval(10.0)
        .wait_for_dump("--- screen ")
        .send("echo fast-$((2+2))\r")
        .dump_when("fast-4")
        .dump_at(8.0)
        .run()?;
    ensure!(out.dump.screen.iter().any(|l| l == "fast-4"), "screen {:?}", out.dump.screen);

    let out = Run::new(ctx, "plain")
        .step_interval(10.0)
        .wait_for_dump("--- screen ")
        .send("echo one-$((0+1))\r")
        .send("echo two-$((1+1))\r")
        .dump_when("one-1")
        .dump_at(8.0)
        .run()?;
    ensure!(out.dump.screen.iter().any(|l| l == "one-1"), "screen {:?}", out.dump.screen);
    ensure!(!out.dump.screen.iter().any(|l| l.contains("two-")), "the second send ran: {:?}", out.dump.screen);
    let log = run_log(ctx, "plain")?;
    ensure!(log.contains(": deadline"), "no deadline note in plain.log:\n{log}");
    Ok(Outcome::Pass)
}

/// A wait for a text that already showed before the step it follows is
/// logged, as is such a `--dump-when` text; a wait for a fresh one isn't.
pub fn dump_when_stale(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run")
        .send("echo mark-$((3+3))\r")
        .wait_for("mark-6")
        .send("true\r")
        .wait_for("mark-6")
        .dump_when("mark-6")
        .dump_at(10.0)
        .run()?;
    ensure!(out.dump.wait_timeouts.is_empty() && out.dump.wait_pending.is_empty(), "waits left in {:?}", out.dump);
    let log = run_log(ctx, "run")?;
    let count = |what: &str| log.lines().filter(|l| l.contains(what)).count();
    ensure!(count("--wait-for \"mark-6\" already showed") == 1, "not one stale --wait-for in run.log:\n{log}");
    ensure!(count("--dump-when \"mark-6\" already showed") == 1, "not one stale --dump-when in run.log:\n{log}");
    Ok(Outcome::Pass)
}

/// `--wait-for-dump` waits for any line of the dump: the palette's focus,
/// so the text typed after it goes into the palette's input; and a line
/// that never shows has its own timeout line.
pub fn wait_for_dump(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "palette")
        .action("open_command_palette")
        .wait_for_dump("--- focus palette")
        .send("split")
        .dump_at(6.0)
        .run()?;
    let input = out.dump.input.as_ref().ok_or("no input line in the dump")?;
    ensure!(input.text == "split", "the input holds {:?}", input.text);
    ensure!(!out.dump.screen.iter().any(|l| l.contains("split")), "typed into the terminal: {:?}", out.dump.screen);

    let out = Run::new(ctx, "never").step_interval(0.1).wait_for_dump("NEVER").dump_at(6.0).run()?;
    ensure!(out.dump.wait_timeouts == ["NEVER"], "timeouts {:?}", out.dump.wait_timeouts);
    let raw = raw_dump(ctx, "never")?;
    ensure!(raw.lines().any(|l| l == "--- wait-for-dump timeout \"NEVER\""), "no timeout line in never.dump:\n{raw}");
    ensure!(!raw.contains("--- wait-for timeout"), "a --wait-for line in never.dump:\n{raw}");
    Ok(Outcome::Pass)
}
