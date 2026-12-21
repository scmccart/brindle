//! Environment secrets (OpenSpec changes `env-secrets`, task 7.1,
//! `secrets-unlock-on-request`, task 5.1, and
//! `secrets-editors-and-global-switch`, task 3.5): no start shows an unlock
//! prompt. A restore over a locked store holding a secret the tabs map
//! keeps their programs waiting, each tab's zone saying so, and the window
//! warns with Unlock; the zone's Unlock, pressed with `--click
//! @unlock-waiting`, shows the one prompt, and the program then starts with
//! the variable. A locked store holding no Brindle secret warns of
//! nothing. `brindle secret set` beside a running Brindle hands the value
//! to it, which stores it only while unlocked. The store is the stand-in a
//! fixture file describes (`BRINDLE_TEST_SECRET_STORE`, a debug build's
//! fault switch), so no keyring or prompt of the desktop is touched, and
//! the dump's `--- secret-store prompts=N` counts the prompts it showed.
//! What the unlock does to the settings, the palette and every waiting
//! start is `src/workspace/window_tests/`'s.

use std::path::PathBuf;

use super::instance::Launcher;
use crate::brindle::{Run, state_dir};
use crate::{Ctx, Outcome, Result, ensure};

/// The secret the fixture holds, mapped by the profile below.
const VALUE: &str = "sk-e2e-1";

/// A profile that runs bash with `E2E_KEY` mapped to the secret `e2e-key`.
const KEYED: &str = "\n[[profiles]]\nname = \"Keyed\"\ncommand = \"bash\"\nargs = [\"--norc\", \"--noprofile\"]\nsecrets = { E2E_KEY = \"e2e-key\" }\n";

/// A profile that prints `E2E_KEY`, mapped to the secret `handed`, as
/// `shown-VALUE`.
const SHOWN: &str = "\n[[profiles]]\nname = \"Shown\"\ncommand = \"sh\"\nargs = [\"-c\", \"echo shown-$E2E_KEY; exec sleep 100\"]\nsecrets = { E2E_KEY = \"handed\" }\n";

/// The value `brindle secret set handed` pipes in.
const HANDED: &str = "sk-handed-2";

/// The dump line of a start that waits for `E2E_KEY` while secrets are locked.
const WAITING: &str = "--- waiting-secrets vars=E2E_KEY reason=locked";

/// A fixture file of a locked store whose prompts accept, holding `secrets`
/// (a JSON object's members).
fn fixture(ctx: &Ctx, label: &str, secrets: &str) -> Result<PathBuf> {
    let path = ctx.dir.join(format!("{label}-secrets.json"));
    let text = format!("{{\"locked\": true, \"prompts\": [\"accept\"], \"secrets\": {{{secrets}}}}}");
    std::fs::write(&path, text).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(path)
}

/// The fixture holding [`VALUE`] as `e2e-key`.
fn holding(ctx: &Ctx, label: &str) -> Result<String> {
    Ok(fixture(ctx, label, &format!("\"e2e-key\": \"{VALUE}\""))?.display().to_string())
}

/// A restore of two `Keyed` tabs over a locked store holding their secret
/// starts neither: the active tab's zone waits (`--- waiting-secrets`), no
/// program ran, no prompt showed, and the window warns with Unlock. In a
/// second run, the zone's Unlock (`--click @unlock-waiting`) shows the one
/// prompt, which accepts, and the program then starts with `E2E_KEY` set.
pub fn locked_restore(ctx: &Ctx) -> Result<Outcome> {
    let dir = state_dir(ctx);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tab = format!("\n[[windows.tabs]]\nkind = \"local\"\nprofile = \"Keyed\"\ncwd = \"{}\"\n", ctx.dir.display());
    let state = format!("version = 1\n\n[[windows]]\nactive = 0\n{tab}{tab}");
    std::fs::write(dir.join("session.toml"), state).map_err(|e| e.to_string())?;
    let restored = Run::new(ctx, "restored")
        .config(KEYED)
        .restore()
        .default_profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &holding(ctx, "restored")?)
        .wait_for_dump(WAITING)
        .dump_at(8.0)
        .run()?;
    ensure!(restored.dump.tabs.len() == 2, "the restored tabs: {:?}", restored.dump.tabs);
    ensure!(
        restored.dump.waiting_secrets.as_deref() == Some("vars=E2E_KEY reason=locked"),
        "the waiting line: {:?}",
        restored.dump.waiting_secrets
    );
    let screen = restored.dump.screen.join("\n");
    ensure!(!screen.contains(VALUE), "the value reached the screen:\n{screen}");
    ensure!(restored.dump.secret_store_prompts == Some(0), "prompts shown: {:?}", restored.dump.secret_store_prompts);
    let warning = restored.dump.secrets.clone().unwrap_or_default();
    ensure!(warning.starts_with("warning=\"Secrets are locked") && warning.ends_with("unlock=true"), "the warning: {warning:?}");

    let unlocked = Run::new(ctx, "unlocked")
        .config(KEYED)
        .profile("Keyed")
        .default_profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &holding(ctx, "unlocked")?)
        .wait_for_dump(WAITING)
        .click_element("unlock-waiting")
        // The stand-in counts the prompt as it opens the store.
        .wait_for_dump("--- secret-store prompts=1")
        .wait_for("$")
        .send("env | grep E2E_KEY\r")
        .wait_for(&format!("E2E_KEY={VALUE}"))
        .dump_at(10.0)
        .run()?;
    ensure!(
        unlocked.dump.screen.iter().any(|row| row.contains(&format!("E2E_KEY={VALUE}"))),
        "the waiting tab's env lacks the variable: {:?}",
        unlocked.dump.screen
    );
    ensure!(unlocked.dump.waiting_secrets.is_none(), "the tab waits after the unlock: {:?}", unlocked.dump.waiting_secrets);
    ensure!(unlocked.dump.secret_store_prompts == Some(1), "prompts shown: {:?}", unlocked.dump.secret_store_prompts);
    ensure!(unlocked.dump.secrets.is_none(), "a warning shows after the unlock: {:?}", unlocked.dump.secrets);
    Ok(Outcome::Pass)
}

/// A start whose secret a locked store, holding no Brindle secret, lacks:
/// it starts at once, no prompt shows, and the window warns of nothing.
pub fn none_set(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "empty")
        .config(KEYED)
        .profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &fixture(ctx, "empty", "")?.display().to_string())
        .wait_for("$")
        .send("echo started-$((6*7))\r")
        .wait_for("started-42")
        .dump_at(8.0)
        .run()?;
    ensure!(out.dump.screen.iter().any(|row| row.contains("started-42")), "the tab didn't start: {:?}", out.dump.screen);
    ensure!(out.dump.secret_store_prompts == Some(0), "prompts shown: {:?}", out.dump.secret_store_prompts);
    ensure!(out.dump.secrets.is_none(), "a warning shows with no secret held: {:?}", out.dump.secrets);
    Ok(Outcome::Pass)
}

/// `brindle secret set handed` beside a running Brindle, whose own store
/// (to a new process, always locked) can't take it: while the running
/// Brindle's secrets are locked it exits 1 saying so and nothing is stored;
/// once its Unlock was asked for, the running Brindle stores the value, the
/// command exits 0, and a `Shown` tab handed over after it starts with the
/// value. `brindle secret list` over a store that, as Linux's, isn't
/// listed while locked (review S5) is handed over too: refused while the
/// running Brindle is locked, its names once unlocked. No prompt shows but
/// the one asked for.
pub fn cli_hand_off(ctx: &Ctx) -> Result<Outcome> {
    let value = ctx.dir.join("handed-value");
    std::fs::write(&value, format!("{HANDED}\n")).map_err(|e| e.to_string())?;
    // The command's own store: locked, so it hands the write over.
    let own = fixture(ctx, "cli", "")?;
    // A locked one that isn't listed while locked, so `list` hands over.
    let unlisted = ctx.dir.join("cli-unlisted-secrets.json");
    std::fs::write(&unlisted, "{\"locked\": true, \"lists_while_locked\": false, \"secrets\": {\"own\": \"x\"}}")
        .map_err(|e| format!("writing {}: {e}", unlisted.display()))?;
    let cwd = ctx.dir.clone();
    let set = {
        let (launcher, cwd, value, own) = (Launcher::of(ctx), cwd.clone(), value.clone(), own.clone());
        move || launcher.secret(&cwd, &["set", "handed"], Some(&value), &own)
    };
    let list = {
        let (launcher, cwd, unlisted) = (Launcher::of(ctx), cwd.clone(), unlisted.clone());
        move || launcher.secret_list(&cwd, &unlisted)
    };
    let (launcher, scale) = (Launcher::of(ctx), ctx.scale());

    let refused = set.clone();
    let refused_list = list.clone();
    let locked = Run::new(ctx, "locked")
        .config(&format!("{KEYED}{SHOWN}"))
        .profile("Keyed")
        .default_profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &holding(ctx, "locked")?)
        .wait_for_dump(WAITING)
        .call_at(2.0, move |_| {
            let (status, stderr) = refused()?;
            ensure!(status == Some(1), "brindle secret set while locked exited with {status:?}: {stderr:?}");
            ensure!(stderr.contains("secrets are locked; unlock them in Brindle"), "it said {stderr:?}");
            ensure!(!stderr.contains(HANDED), "the value reached stderr: {stderr:?}");
            let (status, stdout, stderr) = refused_list()?;
            ensure!(status == Some(1), "brindle secret list while locked exited with {status:?}: {stderr:?}");
            ensure!(stderr.contains("secrets are locked; unlock them in Brindle"), "list said {stderr:?}");
            ensure!(stdout.is_empty(), "list printed {stdout:?}");
            Ok(())
        })
        .dump_at(5.0)
        .run()?;
    ensure!(locked.dump.secret_store_prompts == Some(0), "prompts shown: {:?}", locked.dump.secret_store_prompts);

    let out = Run::new(ctx, "unlocked")
        .config(&format!("{KEYED}{SHOWN}"))
        .profile("Keyed")
        .default_profile("Keyed")
        .env("BRINDLE_TEST_SECRET_STORE", &holding(ctx, "unlocked")?)
        .wait_for_dump(WAITING)
        .action("unlock_secrets")
        .call_at(2.0, move |_| {
            // Locked until the running Brindle's unlock has answered.
            scale.poll(8.0, "the running Brindle taking `secret set handed`", || match set()? {
                (Some(0), _) => Ok(Some(())),
                (Some(1), stderr) if stderr.contains("secrets are locked") => Ok(None),
                (status, stderr) => Err(format!("brindle secret set exited with {status:?}: {stderr:?}")),
            })?;
            // The running Brindle's names, not the command's own store's.
            let (status, stdout, stderr) = list()?;
            ensure!(status == Some(0), "brindle secret list while unlocked exited with {status:?}: {stderr:?}");
            ensure!(stdout == "e2e-key\nhanded\n", "list printed {stdout:?}");
            launcher.launch_with(&cwd, &["terminal", "Shown"], &[("BRINDLE_TEST_SECRET_STORE", &own)])
        })
        .wait_for(&format!("shown-{HANDED}"))
        .dump_at(10.0)
        .run()?;
    ensure!(out.dump.screen.iter().any(|row| row.contains(&format!("shown-{HANDED}"))), "screen: {:?}", out.dump.screen);
    ensure!(out.dump.secret_store_prompts == Some(1), "prompts shown: {:?}", out.dump.secret_store_prompts);
    Ok(Outcome::Pass)
}
