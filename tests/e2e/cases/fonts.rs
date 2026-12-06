//! Fonts: `[ui_font]` resolves to its first installed family. It reads the
//! dump's `--- fonts` line, and runs on Windows alone now: on Linux it is
//! `src/settings.rs`'s
//! `the_ui_family_resolves_against_the_platforms_installed_families` (a
//! headless app with the platform's fonts, e2e-move-down task 8.4). (The
//! settings dialog's Fonts section is a `Workspace` test.)

use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// A family no machine has.
#[cfg_attr(not(windows), allow(dead_code))]
const MISSING: &str = "Nonexistent Brindle Font";

#[cfg_attr(not(windows), allow(dead_code))]
fn ui_font(families: &[&str]) -> String {
    let list: Vec<String> = families.iter().map(|f| format!("{f:?}")).collect();
    format!("\n[ui_font]\nfamily = [{}]\n", list.join(", "))
}

/// With no `[ui_font]`, and with one naming only a missing family, the
/// chrome uses the built-in list's first installed family; with a missing
/// family then an installed one, it uses the installed one. The installed
/// family is the one the terminal font resolved to, so the case needs no
/// list of the runner's fonts.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn ui_font_config(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "default").run()?;
    let fonts = out.dump.fonts()?;
    let (installed, builtin) = (fonts.terminal.clone(), fonts.ui.clone());
    ensure!(!builtin.is_empty() && builtin != MISSING, "UI font with no [ui_font]: {builtin:?}");
    // Every Windows has Segoe UI and none of the Linux families before it
    // in the built-in list (which GPUI lists whether or not they are
    // installed).
    if cfg!(windows) {
        ensure!(builtin.starts_with("Segoe UI"), "UI font with no [ui_font] on Windows: {builtin:?}");
    }

    let out = Run::new(ctx, "missing").config(&ui_font(&[MISSING])).run()?;
    let ui = &out.dump.fonts()?.ui;
    ensure!(*ui == builtin, "UI font for a list of only a missing family: {ui:?}, not the built-in {builtin:?}");

    if installed == builtin {
        return Ok(Outcome::Skip(format!("the terminal font and the built-in UI font are both {installed:?}")));
    }
    let out = Run::new(ctx, "listed").config(&ui_font(&[MISSING, installed.as_str()])).run()?;
    let fonts = out.dump.fonts()?;
    ensure!(fonts.ui == installed, "UI font for [{MISSING:?}, {installed:?}]: {:?}", fonts.ui);
    ensure!(fonts.terminal == installed, "the terminal font changed: {:?}", fonts.terminal);
    Ok(Outcome::Pass)
}

