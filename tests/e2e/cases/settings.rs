//! The settings dialog's focus rings, in captures, with real key dispatch
//! (`--key`): the lists', the profile editor's Remote select's, and a
//! section button's. (Its sections, stops, keys, previews, cancel, apply,
//! and the file it writes are `Workspace` tests in
//! `src/workspace/window_tests/settings.rs`; the Fonts section's
//! `settings-fonts` is one too.)
//!
//! The test config's one profile, `Shell`, is the default, so the profile
//! list opens on it.

use super::{Shots, step_time};
use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// Opens the profile editor on the `Shell` profile (selected when the
/// dialog opens), with focus on its name field. Two steps.
fn edit_shell(run: Run) -> Run {
    run.action("open_settings").action("settings_edit")
}

// ---- focus stops and rings, with real key dispatch (`--key`) ----
// (`Shots` and its ring check are in `cases/mod.rs`, shared with the zone
// cards' ring.)

/// A list's ring (the profile list's and the theme list's): its width and
/// height ranges in logical pixels. The list fills the settings tab's body,
/// which is the window's, not a modal frame's.
const LIST_RING: ((f32, f32), (f32, f32)) = ((300.0, 960.0), (100.0, 620.0));

/// The profile list shows its ring when the dialog opens; a pointer press
/// hides it and a key (tab to the first button, then shift-tab back) shows
/// it again. After the section action three times to Theme (Profiles, Remotes, Secrets, Theme), the theme list has
/// focus with its ring, and after the previous-section action three times back to
/// Profiles and shift-tab, tab the profile list shows it again.
// Holds the join for: settings-list-stop's ring share (docs/reference/e2e-audit-ledger.md).
pub fn focus_rings(ctx: &Ctx) -> Result<Outcome> {
    let shots = Shots::default();
    let mut run = Run::new(ctx, "run").action("open_settings");
    run = shots.after(run, ctx, 1, "profiles-open");
    run = shots.after(run.modality("pointer"), ctx, 2, "profiles-pointer");
    run = shots.after(run.key("tab").key("shift-tab"), ctx, 4, "profiles-tabbed");
    run = shots.after(run.action("settings_section_next").action("settings_section_next").action("settings_section_next"), ctx, 7, "theme");
    run = shots.after(run.modality("pointer"), ctx, 8, "theme-pointer");
    // Actions leave the pointer modality as it is: shift-tab and tab (the
    // section list and back to the list) are the key presses that show the ring.
    run = run.action("settings_section_prev").action("settings_section_prev").action("settings_section_prev");
    run = shots.after(run.key("shift-tab").key("tab"), ctx, 13, "profiles-back");
    let out = run.dump_at(step_time(13) + 0.8).run()?;
    let settings = out.dump.settings.as_deref().unwrap_or("");
    ensure!(settings.starts_with("section=Profiles mode=list"), "dialog state: {settings:?}");
    ensure!(
        out.dump.focus_stop.as_deref() == Some("list") && out.dump.modality.as_deref() == Some("keyboard"),
        "focus: {:?} {:?} {:?}",
        out.dump.focus,
        out.dump.focus_stop,
        out.dump.modality
    );
    let scale = out.dump.scale()?;
    let (w, h) = LIST_RING;
    shots.expect_ring(ctx, "the profile list on open", ("profiles-open", "profiles-pointer"), scale, w, h)?;
    shots.expect_ring(ctx, "the profile list after a key", ("profiles-pointer", "profiles-tabbed"), scale, w, h)?;
    shots.expect_ring(ctx, "the theme list", ("theme", "theme-pointer"), scale, w, h)?;
    shots.expect_ring(ctx, "the profile list after Theme", ("profiles-pointer", "profiles-back"), scale, w, h)?;
    Ok(Outcome::Pass)
}

/// Tab from the profile editor's name reaches its Remote select, which
/// shows its ring, and hides it after a pointer press.
pub fn editor_select_ring(ctx: &Ctx) -> Result<Outcome> {
    let shots = Shots::default();
    let run = edit_shell(Run::new(ctx, "run")).key("tab");
    let run = shots.after(run, ctx, 3, "remote-key");
    let run = shots.after(run.modality("pointer"), ctx, 4, "remote-pointer");
    let out = run.dump_at(step_time(4) + 0.8).run()?;
    let settings = out.dump.settings.as_deref().unwrap_or("");
    ensure!(settings.contains("mode=editor name=\"Shell\" field=\"Remote\""), "dialog state: {settings:?}");
    ensure!(out.dump.focus_stop.as_deref() == Some("Remote"), "focus stop: {:?}", out.dump.focus_stop);
    let scale = out.dump.scale()?;
    shots.expect_ring(ctx, "the Remote select", ("remote-key", "remote-pointer"), scale, (150.0, 700.0), (36.0, 48.0))?;
    Ok(Outcome::Pass)
}

/// The section a dump shows, from the settings line's `section=`.
fn shown_section(out: &Output) -> String {
    let settings = out.dump.settings.as_deref().unwrap_or("");
    settings.strip_prefix("section=").and_then(|s| s.split(' ').next()).unwrap_or("").to_string()
}

/// One section button's stop, wrapped as a check: that section's button
/// has focus.
fn expect_on_section_button(out: &Output, section: &str, what: &str) -> Result {
    let want = format!("section {section}");
    ensure!(out.dump.focus_stop.as_deref() == Some(want.as_str()), "{what}: focus on {:?}", out.dump.focus_stop);
    Ok(())
}

/// `settings-section-list`'s ring share: shift-tab from the profile list
/// reaches the sidebar's trigger, and a second the last section's button
/// (Usage), which shows its ring after a key and hides it after a pointer
/// press. (Its keys, the hold, and the preview dropped on leaving Theme are
/// the `Workspace` test
/// `a_section_button_switches_sections_unless_an_editor_holds_it`.)
pub fn section_list(ctx: &Ctx) -> Result<Outcome> {
    let shots = Shots::default();
    let run = shots.after(Run::new(ctx, "ring").action("open_settings").key("shift-tab").key("shift-tab"), ctx, 3, "sections-key");
    let run = shots.after(run.modality("pointer"), ctx, 4, "sections-pointer");
    let out = run.dump_at(step_time(4) + 0.8).run()?;
    expect_on_section_button(&out, "Usage", "shift-tab twice from the profile list")?;
    ensure!(shown_section(&out) == "Profiles", "section {:?}", out.dump.settings);
    let scale = out.dump.scale()?;
    shots.expect_ring(ctx, "a section's button", ("sections-key", "sections-pointer"), scale, (200.0, 260.0), (28.0, 46.0))?;
    Ok(Outcome::Pass)
}
