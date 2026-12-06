//! What a launch says when it can't open what was asked for: an unknown
//! profile under `brindle terminal`. (A profile shortcut past the last
//! profile is `workspace/window_tests.rs`'s
//! `a_profile_shortcut_past_the_last_profile_opens_a_tab_saying_so`.)

use super::cli::usage_refusal;
use crate::{Ctx, Outcome, Result, ensure};

/// `brindle terminal wrk`, which no profile is named: the launch exits 2
/// before any window opens (it gets no display), naming `wrk` and listing
/// the profiles; and with a config that doesn't parse, the refusal says the
/// config has an error and lists the default config's profiles.
pub fn unknown_profile(ctx: &Ctx) -> Result<Outcome> {
    let config = ctx.dir.join("config.toml");
    std::fs::write(&config, crate::brindle::config("e2e")).map_err(|e| format!("writing the config: {e}"))?;
    let said = usage_refusal(ctx, "unknown", &config, &["terminal", "wrk"])?;
    ensure!(said.contains("no profile is named \"wrk\" (the profiles are: Shell)"), "the refusal says {said:?}");

    let broken = ctx.dir.join("broken.toml");
    std::fs::write(&broken, "[[profiles]\nname = \"Work\"\n").map_err(|e| format!("writing the config: {e}"))?;
    let said = usage_refusal(ctx, "broken", &broken, &["terminal", "Work"])?;
    ensure!(
        said.contains("no profile is named \"Work\" (the config has an error") && said.ends_with("whose profiles are: Shell)"),
        "the refusal says {said:?}"
    );
    Ok(Outcome::Pass)
}
