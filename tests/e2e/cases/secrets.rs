//! Environment secrets (OpenSpec change `env-secrets`, task 7.1): a profile
//! that maps a variable to a secret starts after the unlock with the
//! variable set, and a dismissed prompt starts it without, saying so on its
//! tab and in the window's warning. The store is the stand-in a fixture file
//! describes (`BRINDLE_TEST_SECRET_STORE`, a debug build's fault switch), so
//! no keyring or prompt of the desktop is touched. What the unlock does to
//! several waiting starts, the settings and the palette is
//! `src/workspace/window_tests/`'s.

use std::path::PathBuf;

use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// The secret the fixture holds, mapped by the profile below.
const VALUE: &str = "sk-e2e-1";

/// A profile that runs bash with `E2E_KEY` mapped to the secret `e2e-key`.
const KEYED: &str = "\n[[profiles]]\nname = \"Keyed\"\ncommand = \"bash\"\nargs = [\"--norc\", \"--noprofile\"]\nsecrets = { E2E_KEY = \"e2e-key\" }\n";

/// A fixture file whose one prompt does `prompt`, over a locked store
/// holding [`VALUE`] as `e2e-key`.
fn fixture(ctx: &Ctx, label: &str, prompt: &str) -> Result<PathBuf> {
    let path = ctx.dir.join(format!("{label}-secrets.json"));
    let text = format!("{{\"locked\": true, \"prompts\": [\"{prompt}\"], \"secrets\": {{\"e2e-key\": \"{VALUE}\"}}}}");
    std::fs::write(&path, text).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(path)
}

/// The tab waits for the stand-in's unlock, which it accepts, and its shell
/// then has `E2E_KEY` set (`env` says so); no warning shows. A second run
/// whose prompt is dismissed starts the tab without the variable: its screen
/// says `E2E_KEY isn't set: secrets are locked`, `env` lacks it, and the
/// window warns with Unlock.
pub fn locked_restore(ctx: &Ctx) -> Result<Outcome> {
    let unlocked = Run::new(ctx, "unlocked")
        .config(KEYED)
        .profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &fixture(ctx, "accept", "accept")?.display().to_string())
        .wait_for("$")
        .send("env | grep E2E_KEY\r")
        .wait_for(&format!("E2E_KEY={VALUE}"))
        .dump_at(10.0)
        .run()?;
    ensure!(
        unlocked.dump.screen.iter().any(|row| row.contains(&format!("E2E_KEY={VALUE}"))),
        "the unlocked tab's env lacks the variable: {:?}",
        unlocked.dump.screen
    );
    ensure!(unlocked.dump.secrets.is_none(), "a warning shows after an accepted prompt: {:?}", unlocked.dump.secrets);

    let dismissed = Run::new(ctx, "dismissed")
        .config(KEYED)
        .profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &fixture(ctx, "dismiss", "dismiss")?.display().to_string())
        .wait_for("$")
        .send("env | grep -c E2E_KEY\r")
        .dump_at(10.0)
        .run()?;
    let screen = dismissed.dump.screen.join("\n");
    ensure!(screen.contains("E2E_KEY isn't set: secrets are locked"), "the unset line is missing:\n{screen}");
    ensure!(!screen.contains(VALUE), "the value reached the screen:\n{screen}");
    let warning = dismissed.dump.secrets.clone().unwrap_or_default();
    ensure!(warning.starts_with("warning=\"Secrets are locked") && warning.ends_with("unlock=true"), "the warning: {warning:?}");
    Ok(Outcome::Pass)
}
