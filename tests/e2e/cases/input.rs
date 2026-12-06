//! Text inputs in the settings dialog: `--send` types into the focused
//! input, and the dialog still gets its navigation keys. (The palettes'
//! inputs are `Workspace` tests in `src/workspace/window_tests.rs`.)
//!
//! Steps run 1 s apart starting about 1.5 s after launch, so each dump is
//! taken a second after the last step.

use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

pub fn settings_tab(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run")
        .action("open_settings")
        .action("settings_section_next")
        .action("settings_new")
        .action("settings_next_field")
        .send("zz")
        .dump_at(6.5)
        .run()?;
    let settings = out.dump.settings.as_deref().unwrap_or("");
    ensure!(settings.contains("mode=editor") && settings.contains("field=\"Foreground\""), "dialog: {settings:?}");
    ensure!(settings.contains("invalid=[\"Foreground\"]"), "the edited field isn't invalid: {settings:?}");
    let input = out.dump.input.as_ref().ok_or("no focused input")?;
    ensure!(input.text.starts_with('#') && input.text.ends_with("zz"), "foreground field holds {:?}", input.text);
    ensure!(input.cursor == input.text.len(), "cursor at {} in {:?}", input.cursor, input.text);
    Ok(Outcome::Pass)
}
