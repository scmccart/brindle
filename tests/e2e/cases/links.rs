//! Clickable links: ctrl-hover underlines a link, and an opener that can't
//! run is a notice on the window's config line (Windows only now). The
//! mouse is driven with Brindle's `--hover`/`--click` hooks. (Refused
//! links, a dismissed notice, and an expired one are
//! `workspace/window_tests.rs`'s `ctrl_clicks_on_refused_links_say_why_on_the_config_line`,
//! `dismissing_notices_drops_a_links_notice_and_keeps_a_config_finding`, and
//! `a_refused_links_notice_goes_once_its_lifetime_has_passed`; the clicks
//! handed to the opener, those a mouse-reporting program gets, and a
//! failing opener are its `ctrl_clicks_hand_plain_osc8_and_wrapped_links_to_the_opener`,
//! `a_ctrl_click_on_a_link_opens_it_unreported_while_other_clicks_are_reported`,
//! and `an_opener_that_cannot_run_says_so_on_the_config_line`, OpenSpec
//! change `e2e-move-down`, task 8.3.)

use std::path::PathBuf;

use crate::brindle::{Run, theme};
use crate::capture::Cells;
use crate::{Ctx, Outcome, Result, ensure};

/// A shell script in the case directory.
fn script(ctx: &Ctx, name: &str, body: &str) -> Result<PathBuf> {
    let path = ctx.dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

/// In a local shell, ctrl-hover over an OSC 8 link reports it and
/// underlines its cells, its blank ones too, and not another link's. (The
/// ctrl-clicks that hand links to the opener, a plain click that doesn't,
/// and the hovered link are `workspace/window_tests.rs`'s
/// `ctrl_clicks_hand_plain_osc8_and_wrapped_links_to_the_opener`; the
/// hovered link is checked here too, so the capture is of the hover.)
pub fn local_click(ctx: &Ctx) -> Result<Outcome> {
    let show = script(
        ctx,
        "show",
        "clear\n\
         printf 'see https://example.com/plain.\\n'\n\
         printf '\\033]8;;https://example.com/osc8\\033\\\\go  here\\033]8;;\\033\\\\\\n'\n\
         printf '\\033]8;;https://example.com/other\\033\\\\a  b\\033]8;;\\033\\\\\\n'\n",
    )?;
    let out = Run::new(ctx, "run")
        .profile("Shell")
        .send(&format!("sh {}\r", show.display()))
        .hover("ctrl-0,1")
        // Late in the hover step, so the repaint has landed even under load.
        .capture_at(2.9)
        .dump_at(3.2)
        .run()?;

    let screen = &out.dump.screen;
    ensure!(screen.first().map(String::as_str) == Some("see https://example.com/plain."), "screen {screen:?}");
    ensure!(
        out.dump.link.as_deref() == Some("https://example.com/osc8"),
        "hovered link {:?}",
        out.dump.link
    );

    // The hovered link's blank cells (between "go" and "here") get an
    // underline; the same gap in the other, unhovered link doesn't.
    let image = out.image.as_ref().ok_or("no capture")?;
    let cells = Cells::from_pane(out.dump.grid()?, 0, 0);
    let gap = cells.rect(2, 1, 2, 1);
    image.expect("underline under the hovered link", gap, theme::FOREGROUND, ((gap.x1 - gap.x0) * 3 / 4) as usize)?;
    image.expect_none("no underline under another link", cells.rect(1, 2, 2, 1), theme::FOREGROUND)?;
    Ok(Outcome::Pass)
}

// The rest of this file is `opener_fails`', which only `win.rs` registers
// now: kept for the Windows session to run its replacement there and
// delete it (OpenSpec change `e2e-move-down`, task 8.3).

/// `text` without its whitespace, so a line the terminal wrapped reads as
/// it was written.
#[cfg_attr(not(windows), allow(dead_code))]
fn squeezed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// When a notice case dumps, unscaled, after its last step: well within a
/// notice's 10 s lifetime (`workspace::notices::NOTICE_LIFETIME`, on
/// Brindle's own clock, which `BRINDLE_E2E_SLOW` doesn't stretch) of its
/// clicks, and late enough that a slow first prompt (`Run::prompt`, a
/// `--wait-for` on Windows) holding the steps back still leaves the last
/// step before the dump (`Run::dump_after_last_step`).
#[cfg_attr(not(windows), allow(dead_code))]
const NOTICE_SHOWN: f64 = 4.0;

/// Writes `lines` (escapes and all) to `name` in the case directory, after a
/// clear screen and a cursor home, and gives the command that prints the
/// file in the tab's shell, so the lines start at the top-left cell: `cat`
/// in bash, `[Console]::Out.Write` in PowerShell. Nothing is typed but the
/// file's path, so `--send` rewrites none of the escapes.
#[cfg_attr(not(windows), allow(dead_code))]
fn shows(ctx: &Ctx, name: &str, lines: &[&str]) -> Result<String> {
    let path = ctx.dir.join(name);
    std::fs::write(&path, format!("\x1b[2J\x1b[H{}\r\n", lines.join("\r\n"))).map_err(|e| e.to_string())?;
    let path = path.display().to_string();
    Ok(if cfg!(windows) {
        format!("[Console]::Out.Write([IO.File]::ReadAllText('{}'))\r", path.replace('\\', "/"))
    } else {
        format!("cat '{path}'\r")
    })
}

/// The config line, which a case expects to show.
#[cfg_attr(not(windows), allow(dead_code))]
fn config_line(out: &crate::brindle::Output) -> Result<&str> {
    out.dump.config.as_deref().ok_or_else(|| format!("no --- config line; screen {:?}", out.dump.screen))
}

/// The screen holds none of Brindle's notices: they are the config line's.
#[cfg_attr(not(windows), allow(dead_code))]
fn screen_untouched(out: &crate::brindle::Output) -> Result {
    let text = out.dump.screen.join("\n");
    ensure!(!squeezed(&text).contains(&squeezed("couldn't open")), "a notice was written into the terminal: {text:?}");
    Ok(())
}

/// An opener that can't run: a ctrl-click on a link says on the config line
/// that it couldn't be opened, with the link and the cause. Windows only:
/// on Linux it is `an_opener_that_cannot_run_says_so_on_the_config_line`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn opener_fails(ctx: &Ctx) -> Result<Outcome> {
    let missing = ctx.dir.join("no-such-opener");
    let print = shows(ctx, "link.txt", &["see https://example.com/fails"])?;
    let out = Run::new(ctx, "run")
        .env("BRINDLE_LINK_OPENER", &missing.display().to_string())
        .prompt()
        .send(&print)
        .wait_for("example.com/fails")
        .click("ctrl-10,0")
        .dump_after_last_step(NOTICE_SHOWN)
        .run()?;
    ensure!(out.dump.wait_timeouts.is_empty(), "waits that gave up: {:?}; screen {:?}", out.dump.wait_timeouts, out.dump.screen);
    let line = config_line(&out)?;
    ensure!(line.contains("couldn't open https://example.com/fails"), "the config line doesn't name the link: {line:?}");
    ensure!(line.contains("no-such-opener"), "the config line doesn't name the opener: {line:?}");
    screen_untouched(&out)?;
    Ok(Outcome::Pass)
}
