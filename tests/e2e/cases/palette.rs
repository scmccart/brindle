//! The command palette: a zone command run from it acts like its shortcut,
//! and a tab lists the commands that apply to it. (Running a general
//! command is `input-palette-run`.) The `--key` cases press real keys
//! through gpui's keymap: dismissal and focus return, the one-overlay rule
//! with the settings dialog, Tab staying in the palette, wrapping, home and
//! end in the filter, and a prompt reached from the list.
//! `palette-fits-window` checks the panel's size in window captures.

use crate::brindle::{Input, Output, Run, state_dir, theme};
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
    ensure!(
        out.dump.palette.is_empty(),
        "the palette is still open: {:?}",
        out.dump.palette
    );
    ensure!(
        out.dump.zones.as_deref() == Some("count=2 active=2"),
        "zones after the split: {:?}",
        out.dump.zones
    );
    ensure!(
        out.dump
            .zone_list
            .iter()
            .any(|z| z.starts_with("id=2 rect=0.5,0,0.5,1") && z.ends_with(" active")),
        "the new zone isn't the active right half: {:?}",
        out.dump.zone_list
    );
    ensure!(
        out.dump.focus.as_deref() == Some("terminal"),
        "focus after the split: {:?}",
        out.dump.focus
    );
    Ok(Outcome::Pass)
}

// ---- keys through gpui's own dispatch (`--key`) ----

/// When step `step` (counted from 1) runs: Brindle runs its steps one
/// second apart, the first 1.5 s in.
fn step_time(step: usize) -> f64 {
    0.5 + step as f64
}

fn expect_focus(out: &Output, place: &str, what: &str) -> Result {
    ensure!(
        out.dump.focus.as_deref() == Some(place),
        "{what}: focus {:?}, want {place}",
        out.dump.focus
    );
    Ok(())
}

fn expect_closed(out: &Output, what: &str) -> Result {
    ensure!(
        out.dump.palette.is_empty(),
        "{what}: the palette is still open: {:?}",
        out.dump.palette
    );
    ensure!(
        out.dump.settings.is_none(),
        "{what}: the settings dialog is open: {:?}",
        out.dump.settings
    );
    Ok(())
}

/// ctrl-shift-p opens the command palette with focus in it, and escape
/// closes it with focus back on the tab's terminal. The one-overlay rule,
/// by key both ways: the palette replaces the settings dialog and the
/// dialog the palette, and closing what replaced the other still gives
/// focus back to the tab.
pub fn escape(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "open")
        .key("ctrl-shift-p")
        .dump_at(step_time(1) + 1.0)
        .run()?;
    ensure!(
        out.dump
            .palette
            .first()
            .is_some_and(|l| l.starts_with("list query=\"\" highlighted=")),
        "palette {:?}",
        out.dump.palette
    );
    expect_focus(&out, "palette", "with the palette open")?;

    let out = Run::new(ctx, "escape")
        .key("ctrl-shift-p")
        .key("escape")
        .dump_at(step_time(2) + 1.0)
        .run()?;
    expect_closed(&out, "escape")?;
    expect_focus(&out, "terminal", "after escape")?;

    let out = Run::new(ctx, "over-settings")
        .action("open_settings")
        .key("ctrl-shift-p")
        .dump_at(step_time(2) + 1.0)
        .run()?;
    ensure!(
        out.dump.settings.is_none(),
        "the dialog stayed open under the palette: {:?}",
        out.dump.settings
    );
    ensure!(
        !out.dump.palette.is_empty(),
        "the palette didn't open over the dialog"
    );
    expect_focus(&out, "palette", "the palette over the dialog")?;
    let out = Run::new(ctx, "over-settings-escape")
        .action("open_settings")
        .key("ctrl-shift-p")
        .key("escape")
        .dump_at(step_time(3) + 1.0)
        .run()?;
    expect_closed(&out, "escape from the palette that replaced the dialog")?;
    expect_focus(
        &out,
        "terminal",
        "after the palette that replaced the dialog",
    )?;

    let out = Run::new(ctx, "settings-over")
        .key("ctrl-shift-p")
        .key("ctrl-shift-,")
        .key("escape")
        .dump_at(step_time(3) + 1.0)
        .run()?;
    expect_closed(&out, "escape from the dialog that replaced the palette")?;
    expect_focus(
        &out,
        "terminal",
        "after the dialog that replaced the palette",
    )?;
    Ok(Outcome::Pass)
}

/// Tab and shift-tab keep focus in the palette's filter, with its text.
pub fn tab_stays(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run")
        .key("ctrl-shift-p")
        .send("split")
        .key("tab")
        .key("shift-tab")
        .key("tab")
        .dump_at(step_time(5) + 1.0)
        .run()?;
    expect_focus(&out, "palette", "after tab and shift-tab")?;
    let want = Input {
        text: "split".into(),
        cursor: 5,
        selection: (5, 5),
    };
    ensure!(
        out.dump.input.as_ref() == Some(&want),
        "input {:?}, want {want:?}",
        out.dump.input
    );
    ensure!(
        out.dump
            .palette
            .first()
            .is_some_and(|l| l.starts_with("list query=\"split\" highlighted=")),
        "palette {:?}",
        out.dump.palette
    );
    ensure!(
        !out.dump.screen.iter().any(|l| l.contains("spl")),
        "typed into the terminal: {:?}",
        out.dump.screen
    );
    Ok(Outcome::Pass)
}

/// The font-size commands, which the filter `font size` leaves alone in
/// this order.
const FONT_SIZE: [&str; 3] = [
    "Increase Font Size",
    "Decrease Font Size",
    "Reset Font Size",
];

/// Up from the first row highlights the last, and down from the last the
/// first, shown by what enter then runs: with `font size` listing Increase,
/// Decrease and Reset, up twice from Increase is Decrease (without wrapping
/// it would stay on Increase), and down three times is Increase again
/// (without wrapping it would stop on Reset, which changes nothing).
pub fn wrap(ctx: &Ctx) -> Result<Outcome> {
    let listed = Run::new(ctx, "listed")
        .key("ctrl-shift-p")
        .send("font size")
        .dump_at(step_time(2) + 1.0)
        .run()?;
    let labels: Vec<&str> = listed
        .dump
        .palette
        .iter()
        .skip(1)
        .map(|r| label(r))
        .collect();
    ensure!(
        labels == FONT_SIZE,
        "rows for \"font size\": {:?}",
        listed.dump.palette
    );
    let before = listed.dump.grid()?.cell_width;

    let up = Run::new(ctx, "up")
        .key("ctrl-shift-p")
        .send("font size")
        .key("up")
        .key("up")
        .key("enter")
        .dump_at(step_time(5) + 1.0)
        .run()?;
    expect_closed(&up, "enter")?;
    expect_focus(&up, "terminal", "after running a command")?;
    let after = up.dump.grid()?.cell_width;
    ensure!(
        after < before,
        "up, up from the first row didn't run Decrease Font Size: cell width {before} then {after}"
    );

    let down = Run::new(ctx, "down")
        .key("ctrl-shift-p")
        .send("font size")
        .key("down")
        .key("down")
        .key("down")
        .key("enter")
        .dump_at(step_time(6) + 1.0)
        .run()?;
    let after = down.dump.grid()?.cell_width;
    ensure!(
        after > before,
        "down past the last row didn't run Increase Font Size: cell width {before} then {after}"
    );

    // Home and end leave the highlight alone: Increase, the first row, still
    // runs (had end gone to the list, Reset would run and change nothing).
    let edges = Run::new(ctx, "home-end")
        .key("ctrl-shift-p")
        .send("font size")
        .key("home")
        .key("end")
        .key("enter")
        .dump_at(step_time(5) + 1.0)
        .run()?;
    let after = edges.dump.grid()?.cell_width;
    ensure!(
        after > before,
        "home, end moved the highlight off the first row: cell width {before} then {after}"
    );
    Ok(Outcome::Pass)
}

/// Home and end move the filter's caret, not the highlight.
pub fn home_end(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "home")
        .key("ctrl-shift-p")
        .send("split")
        .key("home")
        .send("x")
        .dump_at(step_time(4) + 1.0)
        .run()?;
    let want = Input {
        text: "xsplit".into(),
        cursor: 1,
        selection: (1, 1),
    };
    ensure!(
        out.dump.input.as_ref() == Some(&want),
        "after home: input {:?}, want {want:?}",
        out.dump.input
    );
    expect_focus(&out, "palette", "after home")?;

    let out = Run::new(ctx, "end")
        .key("ctrl-shift-p")
        .send("split")
        .key("home")
        .key("end")
        .dump_at(step_time(4) + 1.0)
        .run()?;
    let want = Input {
        text: "split".into(),
        cursor: 5,
        selection: (5, 5),
    };
    ensure!(
        out.dump.input.as_ref() == Some(&want),
        "after end: input {:?}, want {want:?}",
        out.dump.input
    );
    Ok(Outcome::Pass)
}

/// A command that asks for text, run from the palette: the prompt has
/// focus, enter submits it, and focus is back on the tab after.
pub fn prompt_focus(ctx: &Ctx) -> Result<Outcome> {
    let pick = |label: &'static str| {
        Run::new(ctx, label)
            .key("ctrl-shift-p")
            .send("rename tab")
            .key("enter")
    };
    let out = pick("asks").dump_at(step_time(3) + 1.0).run()?;
    let prompt = out.dump.palette.first().map(String::as_str).unwrap_or("");
    ensure!(
        prompt.starts_with("prompt \"Rename tab\""),
        "palette {:?}",
        out.dump.palette
    );
    expect_focus(&out, "palette", "in the prompt")?;
    ensure!(out.dump.input.is_some(), "the prompt's input has no focus");

    // The prompt opens with the current title selected, so typing replaces it.
    let out = pick("submits")
        .send("renamed")
        .key("enter")
        .dump_at(step_time(5) + 1.0)
        .run()?;
    expect_closed(&out, "after submitting")?;
    expect_focus(&out, "terminal", "after submitting")?;
    let title = out.dump.tabs.first().map(|(t, _)| t.as_str()).unwrap_or("");
    ensure!(
        title == "renamed",
        "tab titles after submitting: {:?}",
        out.dump.tabs
    );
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
                run = if image.pixel(x, y).near(theme::CHROME_BORDER, 6) {
                    run + 1
                } else {
                    0
                };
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
    ensure!(
        rows.len() >= 2,
        "{width}x{height}: panel edges at rows {rows:?}, want its top and bottom in the window"
    );
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    ensure!(
        top > 0 && bottom + 1 < image.height,
        "{width}x{height}: panel rows {top}..={bottom} reach the window's edge"
    );
    let extent = (bottom - top) as f32 / scale;
    ensure!(
        extent <= PANEL_MAX_HEIGHT && extent <= height * 0.85,
        "{width}x{height}: the panel is {extent} px tall (rows {top}..={bottom}), want at most {PANEL_MAX_HEIGHT} and 85% of the window"
    );
    // Not every command fits under the cap, so the list is at it.
    ensure!(
        extent >= 300.0,
        "{width}x{height}: the panel is only {extent} px tall, want the list at its 300 px cap"
    );
    Ok(())
}

/// The command palette, which lists more commands than its 300 px list
/// shows, stays inside the window: at the default size and in a smaller
/// window (restored at 560x440), its panel is the filter and the capped
/// list, centred, not stretched past the window's top and bottom by every
/// row's height.
pub fn fits_window(ctx: &Ctx) -> Result<Outcome> {
    fn open(run: Run<'_>) -> Run<'_> {
        run.action("open_command_palette")
            .capture_at(step_time(1) + 1.5)
            .dump_at(step_time(1) + 2.0)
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

/// The palette's rows, opened with no filter.
fn rows(out: &Output) -> Result<&[String]> {
    let (header, rows) = out
        .dump
        .palette
        .split_first()
        .ok_or("the palette isn't open")?;
    ensure!(
        header.starts_with("list query=\"\" highlighted="),
        "palette header {header:?}"
    );
    Ok(rows)
}

fn label(row: &str) -> &str {
    row.split("  ").next().unwrap_or(row)
}

/// A local tab lists the zone commands with their shortcuts and the tab's
/// own commands, and no tmux commands at all.
pub fn lists_for_tab(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "local")
        .action("open_command_palette")
        .dump_at(3.5)
        .run()?;
    let local = rows(&out)?;
    let listed: Vec<&str> = local
        .iter()
        .map(|r| label(r))
        .filter(|l| l.starts_with("tmux: "))
        .collect();
    ensure!(
        listed.is_empty(),
        "tmux commands in a local tab: {listed:?}"
    );
    ensure!(
        local
            .iter()
            .any(|r| r == "Split Terminal Right  [ctrl-shift-e]"),
        "local tab rows: {local:?}"
    );
    ensure!(
        local
            .iter()
            .any(|r| r == "Split Terminal Down  [ctrl-shift-o]"),
        "local tab rows: {local:?}"
    );
    ensure!(
        local.iter().any(|r| r == "Split Right With Profile…"),
        "local tab rows: {local:?}"
    );
    // The config has no agent profile, so the agent splits aren't listed.
    ensure!(
        !local.iter().any(|r| label(r).starts_with("Split Agent")),
        "local tab rows: {local:?}"
    );
    ensure!(
        local.iter().any(|r| r == "Close Zone  [ctrl-shift-x]"),
        "local tab rows: {local:?}"
    );
    ensure!(
        local.iter().any(|r| label(r) == "Focus Zone Left"),
        "local tab rows: {local:?}"
    );
    ensure!(
        local.iter().any(|r| label(r) == "Clear Scrollback"),
        "local tab rows: {local:?}"
    );
    ensure!(
        local.iter().any(|r| label(r) == "Rename Tab"),
        "local tab rows: {local:?}"
    );
    Ok(Outcome::Pass)
}
