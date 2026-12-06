//! Replies to color queries (OSC 10/11) from a program in a zone split off
//! a local tab: Brindle answers them from the new terminal's theme. (The
//! replies in a tab, to palette queries (OSC 4), and after a reload are
//! `src/workspace/window_tests/fed.rs`'s colour query tests.)

use crate::brindle::{Run, theme};
use crate::capture::Rgb;
use crate::query;
use crate::{Ctx, Outcome, Result, ensure};

fn expect(what: &str, screen: &[String], bg: Rgb, fg: Rgb) -> Result<Outcome> {
    let (got_bg, got_fg) = query::replies(screen);
    ensure!(
        got_bg == bg.report() && got_fg == fg.report(),
        "{what}: replies bg={got_bg:?} fg={got_fg:?}, want {} {}",
        bg.report(),
        fg.report()
    );
    Ok(Outcome::Pass)
}

/// A zone split off the tab answers the same way, in its own terminal.
pub fn split_zone(ctx: &Ctx) -> Result<Outcome> {
    let script = query::script(ctx)?;
    let out = Run::new(ctx, "run")
        .action("split_zone_right")
        .send(&format!("clear; {}\\r", script.display()))
        .dump_at(5.0)
        .run()?;
    ensure!(out.dump.zones.as_deref() == Some("count=2 active=2"), "the split isn't the active zone: {:?}", out.dump.zones);
    expect("in a new zone", &out.dump.screen, theme::BACKGROUND, theme::FOREGROUND)
}
