//! The app icon follows the global theme (OpenSpec change
//! `themed-app-icon`), on Linux: `--install-desktop` writes the config
//! theme's icon (the shipped one into a `--prefix`), a running Brindle
//! rewrites an installed icon when the config's theme changes and leaves a
//! directory with nothing installed alone, a previewed theme reaches the
//! dump's icon but not the file, and the default theme is the shipped icon.
//! Every run's data directory is the case's `desktop`
//! (`BRINDLE_TEST_DESKTOP_DIR`, which `isolate` sets). The colours, the
//! template and the plan are `src/icon/model.rs`'s unit tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::brindle::{Run, config, desktop_dir, state_dir, theme};
use crate::common::server::{Isolation, isolate};
use crate::{Ctx, Outcome, Result, ensure};

/// The installed scalable icon under data directory `data`.
fn icon_file(data: &Path) -> PathBuf {
    data.join("icons/hicolor/scalable/apps/brindle.svg")
}

/// The shipped drawing, as the binary embeds it.
fn shipped() -> Result<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/brindle.svg");
    std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))
}

/// Whether `svg` is the drawing with `tile_top` as its tile's top colour
/// and `coat` as its coat's middle one.
fn drawn_in(svg: &str, tile_top: &str, coat: &str) -> bool {
    svg.contains(&format!("stop-color=\"{tile_top}\"")) && svg.contains(&format!("stop-color=\"{coat}\""))
}

/// Runs `brindle ARGS` (a desktop command, which opens no window) with
/// the test config in `theme_name` and the case's isolation, and waits
/// for it to exit successfully. Returns what it printed.
fn desktop_command(ctx: &Ctx, label: &str, theme_name: &str, args: &[&str]) -> Result<String> {
    let config_path = ctx.dir.join("config.toml");
    std::fs::write(&config_path, config(theme_name)).map_err(|e| e.to_string())?;
    let (out_path, err_path) = (ctx.dir.join(format!("{label}.stdout")), ctx.dir.join(format!("{label}.log")));
    let file = |path: &Path| std::fs::File::create(path).map_err(|e| format!("creating {}: {e}", path.display()));
    let mut command = Command::new(&ctx.bin);
    isolate(
        &mut command,
        &Isolation {
            config: &config_path,
            state_dir: &state_dir(ctx),
            server_dir: &ctx.server_dir,
            desktop_dir: &desktop_dir(ctx),
            display: &ctx.display,
        },
    );
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(file(&out_path)?)
        .stderr(file(&err_path)?)
        .spawn()
        .map_err(|e| format!("starting brindle {}: {e}", args.join(" ")))?;
    let exited = ctx.scale().poll(10.0, &format!("brindle {} exiting", args.join(" ")), || {
        child.try_wait().map_err(|e| e.to_string())
    });
    let status = match exited {
        Ok(status) => status,
        Err(why) => {
            child.kill().ok();
            child.wait().ok();
            return Err(why);
        }
    };
    let printed = std::fs::read_to_string(&out_path).unwrap_or_default() + &std::fs::read_to_string(&err_path).unwrap_or_default();
    ensure!(status.success(), "brindle {} exited with {status}: {}", args.join(" "), printed.trim());
    Ok(printed)
}

/// `--install-desktop` writes the icon in the config theme's colours (the
/// `e2e` theme's background and accent, which has 3:1 on it, so it is the
/// coat's middle colour unchanged); into a `--prefix`, the shipped icon.
pub fn install(ctx: &Ctx) -> Result<Outcome> {
    let data = desktop_dir(ctx);
    desktop_command(ctx, "install", "e2e", &["--install-desktop"])?;
    ensure!(data.join("applications/brindle.desktop").is_file(), "no entry in {}", data.display());
    let svg = std::fs::read_to_string(icon_file(&data)).map_err(|e| format!("the installed icon: {e}"))?;
    ensure!(drawn_in(&svg, &theme::BACKGROUND.hex(), &theme::ACCENT.hex()), "not in the e2e theme's colours:\n{svg}");

    let prefix = ctx.dir.join("prefix");
    let prefix_arg = prefix.to_string_lossy().into_owned();
    desktop_command(ctx, "install-prefix", "e2e", &["--install-desktop", "--prefix", &prefix_arg])?;
    let svg = std::fs::read_to_string(icon_file(&prefix.join("share"))).map_err(|e| format!("the prefix's icon: {e}"))?;
    ensure!(svg == shipped()?, "a --prefix install isn't the shipped icon:\n{svg}");
    Ok(Outcome::Pass)
}

/// An installed icon is rewritten when the case changes the config's
/// theme while Brindle runs: `launcher=updated`, the file in `e2e-alt`'s
/// background.
pub fn follows_config(ctx: &Ctx) -> Result<Outcome> {
    let data = desktop_dir(ctx);
    desktop_command(ctx, "install", "e2e", &["--install-desktop"])?;
    let out = Run::new(ctx, "run").theme_at(2.0, "e2e-alt").dump_at(5.0).run()?;
    ensure!(out.dump.icon_field("launcher") == Some("updated"), "icon line {:?}", out.dump.icon);
    ensure!(out.dump.icon_field("window") == Some("none"), "icon line {:?}", out.dump.icon);
    let svg = std::fs::read_to_string(icon_file(&data)).map_err(|e| format!("the installed icon: {e}"))?;
    ensure!(drawn_in(&svg, &theme::ALT_BACKGROUND.hex(), &theme::ACCENT.hex()), "not rewritten to e2e-alt:\n{svg}");
    Ok(Outcome::Pass)
}

/// With nothing installed in the data directory, the refresh skips and
/// writes nothing there.
pub fn not_installed(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run").dump_when("launcher=skipped:not-installed").dump_at(6.0).run()?;
    ensure!(out.dump.icon_field("window") == Some("none"), "icon line {:?}", out.dump.icon);
    let data = desktop_dir(ctx);
    let written = std::fs::read_dir(&data).map(|entries| entries.count()).unwrap_or(0);
    ensure!(written == 0, "{written} entries written in {}", data.display());
    Ok(Outcome::Pass)
}

/// A theme previewed in the settings dialog (down in its Theme list
/// selects `e2e-alt`) is the dump's icon, and the installed file keeps the
/// config theme's colours.
pub fn preview(ctx: &Ctx) -> Result<Outcome> {
    let data = desktop_dir(ctx);
    desktop_command(ctx, "install", "e2e", &["--install-desktop"])?;
    let before = std::fs::read_to_string(icon_file(&data)).map_err(|e| format!("the installed icon: {e}"))?;
    let tile = format!("tile={},", theme::ALT_BACKGROUND.hex());
    let out = Run::new(ctx, "run")
        .action("open_settings")
        .action("settings_section_next")
        .action("settings_down")
        .wait_for_dump("selected=\"e2e-alt\"")
        .dump_when(&tile)
        .dump_when("launcher=unchanged")
        .dump_at(8.0)
        .run()?;
    ensure!(out.dump.icon_field("kind") == Some("themed"), "icon line {:?}", out.dump.icon);
    let after = std::fs::read_to_string(icon_file(&data)).map_err(|e| format!("the installed icon: {e}"))?;
    ensure!(after == before, "the preview rewrote the installed icon:\n{after}");
    Ok(Outcome::Pass)
}

/// The default theme is the shipped icon, and Linux sets no window icon.
pub fn shipped_icon(ctx: &Ctx) -> Result<Outcome> {
    let out = Run::new(ctx, "run").initial_theme("brindle-dark").dump_when("--- icon kind=shipped").dump_at(6.0).run()?;
    ensure!(
        out.dump.icon.as_deref().is_some_and(|line| line.starts_with("kind=shipped window=none ")),
        "icon line {:?}",
        out.dump.icon
    );
    Ok(Outcome::Pass)
}
