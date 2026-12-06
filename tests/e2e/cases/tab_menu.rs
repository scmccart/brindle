//! A tab's menu, opened with the hidden `open_tab_menu` action and driven
//! with `--key` (a right-click on a tab can't be posted on Linux, so that
//! stays a manual check): Move Tab Left, Rename Tab's prompt, and Close
//! Tab. (Its items and their ends, escape, a bound key, and the one-overlay
//! rule with the profile menu are `Workspace` tests in
//! `src/workspace/window_tests.rs`.)

use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// When step `step` (counted from 1) runs: Brindle runs its steps one
/// second apart, the first 1.5 s in.
fn step_time(step: usize) -> f64 {
    0.5 + step as f64
}

/// A run starting in a bash tab titled `first`.
fn shell(run: Run) -> Run {
    run.send("printf '\\033]2;first\\007'\r")
}

/// Three bash tabs titled first, second and third, the third active.
fn three_tabs(run: Run) -> Run {
    shell(run)
        .action("new_tab")
        .send("printf '\\033]2;second\\007'\r")
        .action("new_tab")
        .send("printf '\\033]2;third\\007'\r")
}

/// The steps [`three_tabs`] takes.
const THREE_TABS: usize = 5;

fn expect_focus(out: &Output, place: &str, what: &str) -> Result {
    ensure!(out.dump.focus.as_deref() == Some(place), "{what}: focus {:?}, want {place}", out.dump.focus);
    Ok(())
}

fn expect_closed(out: &Output, what: &str) -> Result {
    ensure!(out.dump.menu.is_empty(), "{what}: the menu is open: {:?}", out.dump.menu);
    Ok(())
}

fn titles(out: &Output) -> Vec<(&str, bool)> {
    out.dump.tabs.iter().map(|(title, active)| (title.as_str(), *active)).collect()
}

/// The spec's "Move left": Move Tab Left (down, down, enter) on the second
/// of three tabs makes it the first, and it stays active with focus in its
/// terminal. Rename Tab (down, enter) opens the rename prompt.
pub fn choose(ctx: &Ctx) -> Result<Outcome> {
    let out = three_tabs(Run::new(ctx, "move-left"))
        .action("activate_tab_2")
        .action("open_tab_menu")
        .key("down")
        .key("down")
        .key("enter")
        .dump_at(step_time(THREE_TABS + 5) + 1.0)
        .run()?;
    expect_closed(&out, "after Move Tab Left")?;
    ensure!(titles(&out) == [("second", true), ("first", false), ("third", false)], "tabs {:?}", out.dump.tabs);
    expect_focus(&out, "terminal", "after Move Tab Left")?;

    let out = shell(Run::new(ctx, "rename"))
        .action("open_tab_menu")
        .key("down")
        .key("enter")
        .dump_at(step_time(4) + 1.0)
        .run()?;
    expect_closed(&out, "after Rename Tab")?;
    let header = out.dump.palette.first().map(String::as_str).unwrap_or("");
    ensure!(header.starts_with("prompt \"Rename tab\" text=\"first\""), "palette after Rename Tab: {:?}", out.dump.palette);
    expect_focus(&out, "palette", "after Rename Tab")?;

    // Close Tab (end, enter) on the last of three tabs closes it, and the
    // tab before it becomes active.
    let out = three_tabs(Run::new(ctx, "close"))
        .action("open_tab_menu")
        .key("end")
        .key("enter")
        .dump_at(step_time(THREE_TABS + 3) + 1.5)
        .run()?;
    expect_closed(&out, "after Close Tab")?;
    ensure!(titles(&out) == [("first", false), ("second", true)], "tabs after Close Tab: {:?}", out.dump.tabs);
    Ok(Outcome::Pass)
}
