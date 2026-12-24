//! Starting on a machine with few fonts (OpenSpec change
//! `start-with-few-fonts`). GPUI's Linux text system reads the installed
//! families from fontconfig, and honours `FONTCONFIG_FILE`, so a case gives
//! the child process (and only it) a fontconfig file that lists a directory
//! holding the fonts it wants Brindle to see.

use std::path::{Path, PathBuf};

use crate::brindle::{Run, listed_sessions};
use crate::{Ctx, Outcome, Result, ensure};

/// Where Debian's `fonts-dejavu-core`, which the CI jobs install, puts its
/// fonts.
const DEJAVU: &str = "/usr/share/fonts/truetype/dejavu";

/// DejaVu Sans Mono's regular face, which the case needs, and its other
/// faces, which `fonts-dejavu-core` has only in part (the italic ones are in
/// `fonts-dejavu-extra`): the case copies those that are installed, and no
/// other family.
const DEJAVU_MONO: &str = "DejaVuSansMono.ttf";
const DEJAVU_MONO_OTHERS: [&str; 3] = ["DejaVuSansMono-Bold.ttf", "DejaVuSansMono-Oblique.ttf", "DejaVuSansMono-BoldOblique.ttf"];

/// A fontconfig file in the case's directory that lists a directory holding
/// copies of `fonts` (none: an empty one) and a cache directory of its own,
/// and its path, for `FONTCONFIG_FILE`.
fn fontconfig(ctx: &Ctx, name: &str, fonts: &[PathBuf]) -> Result<String> {
    let (dir, cache) = (ctx.dir.join(format!("{name}-fonts")), ctx.dir.join(format!("{name}-fontcache")));
    std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    for font in fonts {
        let file = font.file_name().ok_or_else(|| format!("{} names no file", font.display()))?;
        std::fs::copy(font, dir.join(file)).map_err(|e| format!("copying {}: {e}", font.display()))?;
    }
    let conf = ctx.dir.join(format!("{name}-fonts.conf"));
    let text = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n\
         <fontconfig><dir>{}</dir><cachedir>{}</cachedir></fontconfig>\n",
        dir.display(),
        cache.display()
    );
    std::fs::write(&conf, text).map_err(|e| format!("writing {}: {e}", conf.display()))?;
    conf.to_str().map(str::to_owned).ok_or_else(|| "the case directory isn't UTF-8".to_string())
}

/// With no fonts at all, Brindle says so on one line of standard error,
/// naming the packages that have one, and exits with status 1: no panic,
/// no window (the dump is empty), and no terminal server started (the
/// server's listing, which never starts one, is empty).
pub fn none(ctx: &Ctx) -> Result<Outcome> {
    let conf = fontconfig(ctx, "none", &[])?;
    Run::new(ctx, "none").env("FONTCONFIG_FILE", &conf).expect_refused().run()?;
    let log = std::fs::read_to_string(ctx.dir.join("none.log")).map_err(|e| format!("none.log: {e}"))?;
    ensure!(!log.contains("panicked"), "a panic in none.log:\n{log}");
    let said: Vec<&str> = log.lines().filter(|line| line.starts_with("brindle: ")).collect();
    ensure!(said.len() == 1, "{} lines from brindle in none.log, want one:\n{log}", said.len());
    for package in ["fonts-dejavu-core", "dejavu-sans-fonts", "ttf-dejavu"] {
        ensure!(said[0].contains(package), "the line doesn't name {package}: {:?}", said[0]);
    }
    let sessions = listed_sessions(ctx)?;
    ensure!(sessions.is_empty(), "a terminal server ran: {sessions:?}");
    Ok(Outcome::Pass)
}

/// With DejaVu Sans Mono as the only family, Brindle starts, draws both
/// the chrome and the terminal in it, and shows what a shell prints. It
/// skips where the font files aren't installed.
pub fn lone_monospace(ctx: &Ctx) -> Result<Outcome> {
    let regular = Path::new(DEJAVU).join(DEJAVU_MONO);
    if !regular.is_file() {
        return Ok(Outcome::Skip(format!("{} isn't installed", regular.display())));
    }
    let others = DEJAVU_MONO_OTHERS.iter().map(|file| Path::new(DEJAVU).join(file)).filter(|font| font.is_file());
    let fonts: Vec<PathBuf> = std::iter::once(regular.clone()).chain(others).collect();
    let conf = fontconfig(ctx, "mono", &fonts)?;
    let out = Run::new(ctx, "mono")
        .env("FONTCONFIG_FILE", &conf)
        .send("echo lone-$((6*7))\r")
        .dump_when("lone-42")
        .dump_at(8.0)
        .run()?;
    let fonts = out.dump.fonts()?;
    ensure!(
        fonts.terminal == "DejaVu Sans Mono" && fonts.ui == "DejaVu Sans Mono",
        "the families in use were {fonts:?}, want DejaVu Sans Mono for both"
    );
    ensure!(out.dump.screen.iter().any(|l| l == "lone-42"), "screen {:?}", out.dump.screen);
    let log = std::fs::read_to_string(ctx.dir.join("mono.log")).map_err(|e| format!("mono.log: {e}"))?;
    ensure!(!log.contains("panicked"), "a panic in mono.log:\n{log}");
    Ok(Outcome::Pass)
}
