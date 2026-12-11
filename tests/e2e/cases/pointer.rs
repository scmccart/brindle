//! The pointer steps on named elements (OpenSpec change `debug-pointer-hook`,
//! task 6.2): the hook itself, in the launched app. What a press on each
//! element does is a view or `Workspace` test (the `window_tests` and
//! `agent::view` tests that press by name); these runs check that
//! Brindle's own `--click`, `--hover`, `--press` and `--release` with
//! `@NAME` reach those elements, set the pointer modality as a real press
//! does, print the `--- hit` lines, and report a name that isn't painted.

use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// A second local profile, `Other`, for the profile menu: its items are
/// `Shell|Other|-|Settings`, so `menu-item:1` is `Other`.
const OTHER: &str = "\n[[profiles]]\nname = \"Other\"\ncommand = \"bash\"\nargs = [\"--norc\", \"--noprofile\"]\n";

/// With two tabs, `@tab:0` makes the first active, and the press sets the
/// pointer modality where the launch had the keyboard's, with no
/// `--modality`; `--hover @tab:1` after it changes nothing. The dump has
/// the strip's `--- hit` lines. `@profile-menu` then `@menu-item:1` opens
/// `Other`'s tab, and so does the same choice as one gesture (a press on
/// `⌄` held, dragged onto the item and released there). A right-click on
/// `@tab:0` opens its menu, and a double-click on a cell selects its word.
/// An `@confirm:cancel`
/// with no confirmation open presses nothing: `reason=absent`, the
/// modality left the keyboard's.
pub fn element(ctx: &Ctx) -> Result<Outcome> {
    // A hover that changes nothing is an absence, so this run keeps the
    // fixed schedule.
    let out = Run::new(ctx, "tabs")
        .action("new_tab")
        .wait_for_dump("modality=keyboard")
        .click_element("tab:0")
        .hover_element("tab:1")
        .dump_at(5.0)
        .run()?;
    ensure!(out.dump.wait_timeouts.is_empty(), "the launch's modality wasn't the keyboard's: {:?}", out.dump.focus);
    ensure!(out.dump.steps_unstarted == 0, "the dump came before {} of the steps", out.dump.steps_unstarted);
    let active: Vec<bool> = out.dump.tabs.iter().map(|(_, active)| *active).collect();
    ensure!(active == [true, false], "after @tab:0 and a hover on @tab:1, the first tab active: {:?}", out.dump.tabs);
    ensure!(out.dump.modality.as_deref() == Some("pointer"), "the press's modality: {:?}", out.dump.modality);
    ensure!(out.dump.focus.as_deref() == Some("terminal"), "focus after the press: {:?}", out.dump.focus);
    let (first, second) = (out.dump.hit("tab:0"), out.dump.hit("tab:1"));
    let (Some(first), Some(second)) = (first, second) else {
        return Err(format!("no `--- hit tab:0` or `tab:1` lines: {:?}", out.dump.hits));
    };
    ensure!(first.w > 0 && first.h > 0 && second.x >= first.x + first.w, "the tabs' rectangles {first:?} {second:?}");
    ensure!(out.dump.hit("profile-menu").is_some(), "no `--- hit profile-menu`: {:?}", out.dump.hits);

    for (label, run) in [
        ("menu", Run::new(ctx, "menu").config(OTHER).click_element("profile-menu").wait_for_dump("items=Shell|Other|-|Settings").click_element("menu-item:1")),
        (
            "drag",
            Run::new(ctx, "drag")
                .config(OTHER)
                .press_element("profile-menu")
                .wait_for_dump("items=Shell|Other|-|Settings")
                .hover_element("menu-item:1")
                .release_element("menu-item:1"),
        ),
    ] {
        let out = run.dump_when("\"Other\" (active)").dump_at(6.0).run()?;
        ensure!(out.dump.wait_timeouts.is_empty(), "{label}: the press on ⌄ opened no profile menu: {:?}", out.dump.menu);
        ensure!(
            out.dump.tabs.len() == 2 && out.dump.tabs[1] == ("Other".to_string(), true),
            "{label}: Other's tab, second and active: {:?}",
            out.dump.tabs
        );
        ensure!(out.dump.menu.is_empty(), "{label}: the menu is still open: {:?}", out.dump.menu);
    }

    // The right button on a named element, and a cell's double-click
    // (`--double-click`'s second press has a click count of 2).
    let out = Run::new(ctx, "right").right_click_element("tab:0").dump_when("--- focus menu").dump_at(4.0).run()?;
    ensure!(out.dump.menu.first().is_some_and(|header| header.starts_with("items=")), "no menu after a right-click on @tab:0: {:?}", out.dump.menu);
    let out = Run::new(ctx, "double")
        .send("echo pointer-word\r")
        .wait_for("\npointer-word")
        .double_click("3,1")
        .dump_when("--- selection \"pointer-word\"")
        .dump_at(5.0)
        .run()?;
    ensure!(out.dump.selection.as_deref() == Some("pointer-word"), "the double-click's word: {:?}", out.dump.selection);

    // Nothing confirms here, so the name is painted nowhere.
    let out = Run::new(ctx, "miss").click_element("confirm:cancel").expect_miss().dump_at(3.0).run()?;
    let misses = out.dump.pointer_misses();
    ensure!(misses == [("@confirm:cancel".to_string(), "absent".to_string())], "the misses: {misses:?}");
    ensure!(out.dump.tabs.len() == 1 && out.dump.tabs[0].1, "tabs after the miss: {:?}", out.dump.tabs);
    ensure!(out.dump.modality.as_deref() == Some("keyboard"), "a miss pressed nothing, yet the modality is {:?}", out.dump.modality);
    Ok(Outcome::Pass)
}
