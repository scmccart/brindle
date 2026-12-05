//! The command palette: a zone command run from it acts like its shortcut.
//! The `--key` case presses real keys through gpui's keymap: dismissal and
//! focus return, and the one-overlay rule with the settings dialog.
//! `palette-fits-window` checks the panel's size in window captures. (What
//! a tab lists, Tab staying in the palette, wrapping, home and end in the
//! filter, and a prompt reached from the list are `Workspace` tests in
//! `src/workspace/window_tests.rs`.)

use crate::brindle::{Output, Run, state_dir, theme};
use crate::capture::Image;
use crate::{Ctx, Outcome, Result, ensure};

/// "Split Terminal Right" from the palette splits the tab as its shortcut
/// does: two zones side by side, with focus in the new, right one.
pub fn zone_action(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run")
        .action("open_command_palette")
        .send("split terminal right")
        .action("picker_confirm")
        .dump_at(5.0)
        .run()?;
    ensure!(out.dump.palette.is_empty(), "the palette is still open: {:?}", out.dump.palette);
    ensure!(out.dump.zones.as_deref() == Some("count=2 active=2"), "zones after the split: {:?}", out.dump.zones);
    ensure!(
        out.dump.zone_list.iter().any(|z| z.starts_with("id=2 rect=0.5,0,0.5,1") && z.ends_with(" active")),
        "the new zone isn't the active right half: {:?}",
        out.dump.zone_list
    );
    ensure!(out.dump.focus.as_deref() == Some("terminal"), "focus after the split: {:?}", out.dump.focus);
    Ok(Outcome::Pass)
}

// ---- keys through gpui's own dispatch (`--key`) ----

/// When step `step` (counted from 1) runs: Brindle runs its steps one
/// second apart, the first 1.5 s in.
fn step_time(step: usize) -> f64 {
    0.5 + step as f64
}

fn expect_focus(out: &Output, place: &str, what: &str) -> Result {
    ensure!(out.dump.focus.as_deref() == Some(place), "{what}: focus {:?}, want {place}", out.dump.focus);
    Ok(())
}

fn expect_closed(out: &Output, what: &str) -> Result {
    ensure!(out.dump.palette.is_empty(), "{what}: the palette is still open: {:?}", out.dump.palette);
    ensure!(out.dump.settings.is_none(), "{what}: the settings dialog is open: {:?}", out.dump.settings);
    Ok(())
}

/// ctrl-shift-p opens the command palette with focus in it, and escape
/// closes it with focus back on the tab's terminal. The one-overlay rule,
/// by key both ways: the palette replaces the settings dialog and the
/// dialog the palette, and closing what replaced the other still gives
/// focus back to the tab.
pub fn escape(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "open").key("ctrl-shift-p").dump_at(step_time(1) + 1.0).run()?;
    ensure!(out.dump.palette.first().is_some_and(|l| l.starts_with("list query=\"\" highlighted=")), "palette {:?}", out.dump.palette);
    expect_focus(&out, "palette", "with the palette open")?;

    let out = Run::new(ctx, "escape").key("ctrl-shift-p").key("escape").dump_at(step_time(2) + 1.0).run()?;
    expect_closed(&out, "escape")?;
    expect_focus(&out, "terminal", "after escape")?;

    let out = Run::new(ctx, "over-settings")
        .action("open_settings")
        .key("ctrl-shift-p")
        .dump_at(step_time(2) + 1.0)
        .run()?;
    ensure!(out.dump.settings.is_none(), "the dialog stayed open under the palette: {:?}", out.dump.settings);
    ensure!(!out.dump.palette.is_empty(), "the palette didn't open over the dialog");
    expect_focus(&out, "palette", "the palette over the dialog")?;
    let out = Run::new(ctx, "over-settings-escape")
        .action("open_settings")
        .key("ctrl-shift-p")
        .key("escape")
        .dump_at(step_time(3) + 1.0)
        .run()?;
    expect_closed(&out, "escape from the palette that replaced the dialog")?;
    expect_focus(&out, "terminal", "after the palette that replaced the dialog")?;

    let out = Run::new(ctx, "settings-over")
        .key("ctrl-shift-p")
        .key("ctrl-shift-,")
        .key("escape")
        .dump_at(step_time(3) + 1.0)
        .run()?;
    expect_closed(&out, "escape from the dialog that replaced the palette")?;
    expect_focus(&out, "terminal", "after the dialog that replaced the palette")?;
    Ok(Outcome::Pass)
}

// ---- the panel's size, in window captures ----

/// The command list's cap (300 px) under the filter row (36 px), inside
/// the panel's 1 px border, with a few pixels to spare.
const PANEL_MAX_HEIGHT: f32 = 345.0;

/// The rows of `image` that hold a horizontal run of the `border` token at
/// least `min_run` pixels long: the panel's top and bottom edges and the
/// line under its filter. Nothing else in the window is drawn in that
/// colour at that length: the top and bottom edges of an `e2e` tab's card
/// lie under the backdrop, which dims them.
fn border_rows(image: &Image, min_run: u32) -> Vec<u32> {
    (0..image.height)
        .filter(|&y| {
            let (mut run, mut longest) = (0, 0);
            for x in 0..image.width {
                run = if image.pixel(x, y).near(theme::CHROME_BORDER, 6) { run + 1 } else { 0 };
                longest = longest.max(run);
            }
            longest >= min_run
        })
        .collect()
}

/// The open command palette's panel lies inside the window, well short of
/// its height, and at most as tall as the capped list and the filter: its
/// top and bottom edges are both in the capture, with the filter's line
/// between them. `size` is the window's expected logical size, checked
/// first, so a restore that didn't apply can't pass as another size.
fn expect_panel_fits(out: &Output, size: Option<(f32, f32)>) -> Result {
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = out.dump.grid()?.scale;
    let (width, height) = (image.width as f32 / scale, image.height as f32 / scale);
    if let Some((want_w, want_h)) = size {
        ensure!(
            (width - want_w).abs() <= 30.0 && (height - want_h).abs() <= 30.0,
            "window is {width}x{height}, want about {want_w}x{want_h}"
        );
    }
    // The dialog is 32rem wide, or the window less 1rem on each side; the
    // run along its top or bottom edge stops short of its rounded corners.
    let panel_width = (width - 32.0).min(512.0);
    let rows = border_rows(image, (panel_width * 0.85 * scale) as u32);
    ensure!(rows.len() >= 2, "{width}x{height}: panel edges at rows {rows:?}, want its top and bottom in the window");
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    ensure!(top > 0 && bottom + 1 < image.height, "{width}x{height}: panel rows {top}..={bottom} reach the window's edge");
    let extent = (bottom - top) as f32 / scale;
    ensure!(
        extent <= PANEL_MAX_HEIGHT && extent <= height * 0.85,
        "{width}x{height}: the panel is {extent} px tall (rows {top}..={bottom}), want at most {PANEL_MAX_HEIGHT} and 85% of the window"
    );
    // Not every command fits under the cap, so the list is at it.
    ensure!(extent >= 300.0, "{width}x{height}: the panel is only {extent} px tall, want the list at its 300 px cap");
    Ok(())
}

/// The command palette, which lists more commands than its 300 px list
/// shows, stays inside the window: at the default size and in a smaller
/// window (restored at 560x440), its panel is the filter and the capped
/// list, centred, not stretched past the window's top and bottom by every
/// row's height.
pub fn fits_window(ctx: &Ctx) -> Result<Outcome> {
    fn open(run: Run<'_>) -> Run<'_> {
        run.action("open_command_palette").capture_at(step_time(1) + 1.5).dump_at(step_time(1) + 2.0)
    }
    let normal = open(Run::new(ctx, "normal").profile("Shell")).run()?;
    expect_panel_fits(&normal, None)?;

    let dir = state_dir(ctx);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let state = format!(
        "version = 1\n\n[[windows]]\nwidth = 560.0\nheight = 440.0\nactive = 0\n\n[[windows.tabs]]\nkind = \"local\"\nprofile = \"Shell\"\ncwd = \"{}\"\n",
        ctx.dir.display()
    );
    std::fs::write(dir.join("session.toml"), state).map_err(|e| e.to_string())?;
    let small = open(Run::new(ctx, "small").restore().default_profile("Shell")).run()?;
    expect_panel_fits(&small, Some((560.0, 440.0)))?;
    Ok(Outcome::Pass)
}
