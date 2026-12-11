//! Registers Brindle with freedesktop launchers: `--install-desktop` writes a
//! desktop entry, the scalable icon and the background indicator's symbolic
//! glyphs into the XDG data directory, and `--uninstall-desktop` removes
//! them. On Windows they create and remove a
//! per-user Start Menu shortcut instead (`start_menu` below); installing
//! itself there is WinGet's job.
//!
//! Linux finds an app's icon through its desktop entry and the icon theme,
//! never through the executable, so this is what puts Brindle in launchers and
//! gives its windows an icon. Both files are embedded so that a plain
//! `cargo install` can register itself. Runs before GPUI starts, so it works
//! without a display.
//!
//! The icon follows the config's global theme (OpenSpec change
//! `themed-app-icon`): the install writes the themed icon, and a running
//! Brindle rewrites it where Brindle is installed ([`launcher_facts`],
//! [`apply_launcher_plan`], over `icon::model`'s plan), and on Windows sets
//! each window's own icon ([`set_window_icon`]). `BRINDLE_TEST_DESKTOP_DIR`
//! (the `stand_in` values here) replaces the user's data directory and
//! Start Menu folder for tests.

// The Linux functions are compiled everywhere so their tests run on every
// platform; Windows runs its own.
#![cfg_attr(windows, allow(dead_code))]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, anyhow};

use crate::icon::model::{
    self, AppIcon, Installed, LauncherBytes, LauncherFacts, LauncherFile, LauncherPlan, WindowIcon, WindowIconState,
};

/// Whether Brindle sets its windows' own icons here: on Windows; Linux
/// windows take the desktop entry's icon by their app id.
pub const WINDOW_ICONS: bool = cfg!(windows);

/// What `--install-desktop` and `--uninstall-desktop` are given besides
/// the request: the config theme's icon, the test stand-in, and on
/// Windows where the shortcut's generated icon goes, or why it keeps the
/// executable's ([`model::shortcut_icon_dir`]).
#[derive(Clone, Debug)]
pub struct Install {
    pub icon: AppIcon,
    pub stand_in: Option<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub icons_dir: Result<PathBuf, String>,
}

/// Where a running Brindle's launcher refresh looks and writes, gathered
/// in `main`.
#[derive(Clone, Debug)]
pub struct LauncherPlace {
    /// This Brindle holds its state directory's lock.
    pub instance: bool,
    pub elevated: bool,
    /// `BRINDLE_TEST_DESKTOP_DIR`.
    pub stand_in: Option<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub state_dir: Option<PathBuf>,
}

/// Must match the `app_id` passed to GPUI: the compositor matches windows to
/// `<app_id>.desktop`, and X11 docks use `WM_CLASS` (also the app id).
const APP_ID: &str = "brindle";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopCommand {
    Install,
    Uninstall,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub command: DesktopCommand,
    pub prefix: Option<PathBuf>,
}

/// Validates the desktop options gathered by the argument parser. `Ok(None)`
/// means no desktop command was given; `Err` is a usage error.
pub fn request(
    install: bool,
    uninstall: bool,
    prefix: Option<PathBuf>,
) -> Result<Option<Request>, &'static str> {
    request_on(install, uninstall, prefix, cfg!(windows))
}

/// [`request`] for Windows (`windows`) or elsewhere, so both are tested
/// everywhere.
fn request_on(
    install: bool,
    uninstall: bool,
    prefix: Option<PathBuf>,
    windows: bool,
) -> Result<Option<Request>, &'static str> {
    if windows && prefix.is_some() && (install || uninstall) {
        return Err("--prefix isn't used on Windows: install Brindle with WinGet (winget install scmccart.brindle), or run brindle.exe from anywhere");
    }
    let command = match (install, uninstall) {
        (true, true) => return Err("--install-desktop and --uninstall-desktop are exclusive"),
        (true, false) => DesktopCommand::Install,
        (false, true) => DesktopCommand::Uninstall,
        (false, false) if prefix.is_some() => {
            return Err("--prefix needs --install-desktop or --uninstall-desktop");
        }
        (false, false) => return Ok(None),
    };
    Ok(Some(Request { command, prefix }))
}

/// Runs a validated request: the Start Menu shortcut on Windows.
#[cfg(windows)]
pub fn run(request: &Request, how: &Install) -> Result<()> {
    match request.command {
        DesktopCommand::Install => {
            let exe = std::env::current_exe().context("can't locate the running binary")?;
            start_menu::install(&exe, how)
        }
        DesktopCommand::Uninstall => start_menu::uninstall(how),
    }
}

/// Runs a validated request against the real data directory (or the
/// stand-in).
#[cfg(not(windows))]
pub fn run(request: &Request, how: &Install) -> Result<()> {
    let data = data_dir(request.prefix.as_deref(), how.stand_in.as_deref())?;
    match request.command {
        DesktopCommand::Install => {
            let exe = std::env::current_exe()
                .and_then(|exe| exe.canonicalize())
                .context("can't locate the running binary")?;
            let icon = installed_icon(request.prefix.is_some(), how.icon);
            install(&data, &exe, model::svg(&icon).as_bytes())
        }
        DesktopCommand::Uninstall => uninstall(&data),
    }
}

/// `<prefix>/share`, else the stand-in, else the user's XDG data directory
/// (`$XDG_DATA_HOME`, else `~/.local/share`).
pub fn data_dir(prefix: Option<&Path>, stand_in: Option<&Path>) -> Result<PathBuf> {
    match (prefix, stand_in) {
        (Some(prefix), _) => Ok(prefix.join("share")),
        (None, Some(stand_in)) => Ok(stand_in.to_path_buf()),
        (None, None) => dirs::data_dir().ok_or_else(|| anyhow!("can't determine the XDG data directory")),
    }
}

/// The icon an install writes: the shipped one into a `--prefix`, whose
/// install may serve other users, else the config theme's.
fn installed_icon(prefix: bool, icon: AppIcon) -> AppIcon {
    if prefix { AppIcon::Shipped } else { icon }
}

pub fn entry_path(data: &Path) -> PathBuf {
    data.join("applications").join(format!("{APP_ID}.desktop"))
}

pub fn icon_path(data: &Path) -> PathBuf {
    data.join("icons/hicolor/scalable/apps").join(format!("{APP_ID}.svg"))
}

/// The background indicator's symbolic glyphs (`src/tray/start.rs`'s
/// `GLYPHS`), each with its path under `data`, so panels recolour them as
/// they do other symbolic icons.
pub fn tray_icons(data: &Path) -> Vec<(PathBuf, &'static str)> {
    let dir = data.join("icons/hicolor/symbolic/apps");
    crate::tray::start::GLYPHS.iter().map(|(name, glyph)| (dir.join(format!("{name}.svg")), *glyph)).collect()
}

/// Writes the desktop entry for `exe` and `svg` as the scalable icon.
pub fn install(data: &Path, exe: &Path, svg: &[u8]) -> Result<()> {
    if exe.to_str().is_none() {
        return Err(anyhow!("binary path {} is not valid UTF-8", exe.display()));
    }
    let entry = entry_path(data);
    write_atomic(&entry, desktop_entry(&quote_exec(exe)).as_bytes())?;
    println!("installed {}", entry.display());
    let icon = icon_path(data);
    write_atomic(&icon, svg)?;
    println!("installed {}", icon.display());
    for (path, glyph) in tray_icons(data) {
        write_atomic(&path, glyph.as_bytes())?;
        println!("installed {}", path.display());
    }
    refresh_caches(data);
    Ok(())
}

/// Gathers the launcher refresh's facts on Linux, and the bytes it would
/// write: Brindle's entry in the user's data directory (or the stand-in),
/// and whether its icon already holds `icon`. Nothing is read for a
/// Brindle that isn't the instance or runs elevated: the plan skips it.
#[cfg(not(windows))]
pub fn launcher_facts(place: &LauncherPlace, icon: &AppIcon) -> Result<(LauncherFacts, LauncherBytes), String> {
    let mut facts = unread_facts(place);
    if !place.instance || place.elevated {
        return Ok((facts, Vec::new()));
    }
    let data = data_dir(None, place.stand_in.as_deref()).map_err(|err| format!("{err:#}"))?;
    let (installed, current, bytes) = entry_facts(&data, icon)?;
    facts.installed = installed;
    facts.current = current;
    Ok((facts, bytes))
}

/// Applies a launcher plan on Linux: the icon's SVG through
/// [`write_atomic`], then the caches as an install refreshes them and a
/// touch of `icons/hicolor`, so icon-theme watchers rescan.
#[cfg(not(windows))]
pub fn apply_launcher_plan(place: &LauncherPlace, plan: &LauncherPlan, bytes: &LauncherBytes) -> Result<(), String> {
    let data = data_dir(None, place.stand_in.as_deref()).map_err(|err| format!("{err:#}"))?;
    entry_apply(&data, plan, bytes)
}

/// Linux sets no window icon: windows take the desktop entry's.
#[cfg(not(windows))]
pub fn set_window_icon(_window: &gpui::Window, _icon: &WindowIcon) -> WindowIconState {
    WindowIconState::NotSet
}

/// The facts before anything is read: what `place` says, nothing found.
fn unread_facts(place: &LauncherPlace) -> LauncherFacts {
    LauncherFacts {
        instance: place.instance,
        elevated: place.elevated,
        stand_in: place.stand_in.is_some(),
        installed: Installed::Nothing,
        current: false,
    }
}

/// Whether Brindle's entry is in `data`, whether its icon already holds
/// `icon`'s bytes, and those bytes.
fn entry_facts(data: &Path, icon: &AppIcon) -> Result<(Installed, bool, LauncherBytes), String> {
    if !entry_path(data).is_file() {
        return Ok((Installed::Nothing, false, Vec::new()));
    }
    let bytes = model::launcher_bytes(icon, &model::launcher_kinds(Installed::Entry)).map_err(|err| err.to_string())?;
    let current = bytes.iter().all(|(kind, bytes)| {
        entry_file(data, *kind).is_some_and(|path| std::fs::read(path).is_ok_and(|on_disk| on_disk == bytes.as_ref()))
    });
    Ok((Installed::Entry, current, bytes))
}

/// Where a Linux launcher file goes in `data`; `None` for the Windows ones.
fn entry_file(data: &Path, kind: LauncherFile) -> Option<PathBuf> {
    match kind {
        LauncherFile::Svg => Some(icon_path(data)),
        LauncherFile::Ico | LauncherFile::Png => None,
    }
}

fn entry_apply(data: &Path, plan: &LauncherPlan, bytes: &LauncherBytes) -> Result<(), String> {
    let files = match plan {
        LauncherPlan::Write { files, .. } => files,
        LauncherPlan::Skip(_) | LauncherPlan::Unchanged => return Ok(()),
    };
    for kind in files {
        let path = entry_file(data, *kind).ok_or_else(|| format!("{kind:?} isn't a Linux launcher file"))?;
        let (_, contents) =
            bytes.iter().find(|(had, _)| had == kind).ok_or_else(|| format!("no bytes for {}", path.display()))?;
        write_atomic(&path, contents).map_err(|err| format!("{err:#}"))?;
    }
    refresh_caches(data);
    let hicolor = data.join("icons/hicolor");
    if let Err(err) = std::fs::File::open(&hicolor).and_then(|dir| dir.set_modified(std::time::SystemTime::now())) {
        log::debug!("touching {}: {err}", hicolor.display());
    }
    Ok(())
}

pub fn uninstall(data: &Path) -> Result<()> {
    let tray = tray_icons(data).into_iter().map(|(path, _)| path);
    for path in [entry_path(data), icon_path(data)].into_iter().chain(tray) {
        match std::fs::remove_file(&path) {
            Ok(()) => println!("removed {}", path.display()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).with_context(|| format!("can't remove {}", path.display())),
        }
    }
    refresh_caches(data);
    Ok(())
}

/// Writes through a temporary sibling and a rename, so a desktop environment
/// watching the directory never reads a half-written entry.
fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let dir = path.parent().expect("install paths have a parent");
    std::fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
    let name = path.file_name().expect("install paths have a file name").to_string_lossy();
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, contents)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            std::fs::remove_file(&tmp).ok();
        })
        .with_context(|| format!("can't write {}", path.display()))
}

pub fn desktop_entry(exec: &str) -> String {
    format!(
        "[Desktop Entry]
Type=Application
Name=Brindle
GenericName=Terminal
Comment=GPU-accelerated terminal emulator
Exec={exec}
Icon={APP_ID}
Terminal=false
Categories=System;TerminalEmulator;
Keywords=shell;prompt;command;commandline;cmd;terminal;
StartupWMClass={APP_ID}
StartupNotify=false
"
    )
}

/// Quotes a path for an `Exec` key. The Desktop Entry spec's argument quoting
/// applies first (double quotes when a reserved character is present, with
/// `"` `` ` `` `$` `\` escaped inside), then the general string escaping
/// (`\` becomes `\\`). `%` starts a field code, so it is doubled.
pub fn quote_exec(path: &Path) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];
    let path = path.to_string_lossy().replace('%', "%%");
    let arg = if path.contains(RESERVED) {
        let mut quoted = String::from("\"");
        for c in path.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
        quoted
    } else {
        path
    };
    arg.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

/// Refreshes desktop caches without ever making lookup worse: the icon cache
/// is only rebuilt where one already exists, because a cache that goes stale
/// hides icons other apps install later. Failures are only warnings.
fn refresh_caches(data: &Path) {
    let applications = data.join("applications");
    if applications.is_dir() {
        run_tool("update-desktop-database", &["-q".as_ref(), applications.as_os_str()]);
    }
    let hicolor = data.join("icons/hicolor");
    if hicolor.join("icon-theme.cache").exists() {
        let args = ["-q".as_ref(), "-t".as_ref(), "-f".as_ref(), hicolor.as_os_str()];
        run_tool("gtk-update-icon-cache", &args);
    }
}

fn run_tool(name: &str, args: &[&OsStr]) {
    let Some(tool) = find_on_path(name) else {
        return;
    };
    match Command::new(&tool).args(args).status() {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("{name} exited with {status}"),
        Err(err) => log::warn!("couldn't run {name}: {err}"),
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// A Windows `path` without the `\\?\` that `canonicalize` puts before it:
/// `\\?\UNC\server\share` becomes `\\server\share`, and `\\?\C:\x` becomes
/// `C:\x`. `None` when it has no such prefix. The path is text, so this is
/// tested on every platform.
#[cfg_attr(not(windows), allow(dead_code))]
fn without_verbatim_prefix(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    Some(match rest.strip_prefix(r"UNC\") {
        Some(unc) => format!(r"\\{unc}"),
        None => rest.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("brindle-desktop-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn plain_path_is_not_quoted() {
        assert_eq!(quote_exec(Path::new("/home/u/.cargo/bin/brindle")), "/home/u/.cargo/bin/brindle");
    }

    #[test]
    fn path_with_space_is_quoted() {
        assert_eq!(quote_exec(Path::new("/opt/my apps/brindle")), "\"/opt/my apps/brindle\"");
    }

    #[test]
    fn quoted_specials_are_escaped_then_string_escaped() {
        // Quoting gives `"/a\"b\$c\\d"`; string escaping then doubles each `\`.
        assert_eq!(quote_exec(Path::new(r#"/a"b$c\d"#)), r#""/a\\"b\\$c\\\\d""#);
    }

    #[test]
    fn percent_is_doubled() {
        assert_eq!(quote_exec(Path::new("/opt/100%/brindle")), "/opt/100%%/brindle");
    }

    #[test]
    fn entry_names_the_app() {
        let entry = desktop_entry("/usr/bin/brindle");
        assert!(entry.starts_with("[Desktop Entry]\n"));
        for line in [
            "Exec=/usr/bin/brindle",
            "Icon=brindle",
            "StartupWMClass=brindle",
            "StartupNotify=false",
            "Terminal=false",
        ] {
            assert!(entry.lines().any(|l| l == line), "missing {line}");
        }
    }

    const ICON: &[u8] = model::SHIPPED_SVG.as_bytes();

    #[test]
    fn prefix_targets_share() {
        let data = data_dir(Some(Path::new("/usr/local")), None).unwrap();
        assert_eq!(entry_path(&data), Path::new("/usr/local/share/applications/brindle.desktop"));
        assert_eq!(
            icon_path(&data),
            Path::new("/usr/local/share/icons/hicolor/scalable/apps/brindle.svg")
        );
        let tray: Vec<PathBuf> = tray_icons(&data).into_iter().map(|(path, _)| path).collect();
        assert_eq!(
            tray,
            [
                Path::new("/usr/local/share/icons/hicolor/symbolic/apps/brindle-tray-symbolic.svg"),
                Path::new("/usr/local/share/icons/hicolor/symbolic/apps/brindle-tray-attention-symbolic.svg"),
            ]
        );
    }

    #[test]
    fn no_prefix_uses_xdg_data_dir() {
        assert_eq!(data_dir(None, None).unwrap(), dirs::data_dir().unwrap());
    }

    /// `BRINDLE_TEST_DESKTOP_DIR` replaces the user's data directory, and
    /// not a `--prefix`.
    #[test]
    fn the_stand_in_replaces_the_data_directory_without_a_prefix() {
        let stand_in = Path::new("/tmp/case-1/desktop");
        assert_eq!(data_dir(None, Some(stand_in)).unwrap(), stand_in);
        assert_eq!(data_dir(Some(Path::new("/usr/local")), Some(stand_in)).unwrap(), Path::new("/usr/local/share"));
    }

    fn tokyo() -> AppIcon {
        AppIcon::for_theme(&crate::theme::builtin_theme("tokyo-night").unwrap())
    }

    /// The install writes the config theme's icon, and the shipped one into
    /// a `--prefix`.
    #[test]
    fn install_writes_the_themed_icon_and_a_prefix_the_shipped_one() {
        assert_eq!(installed_icon(true, tokyo()), AppIcon::Shipped);
        assert_eq!(installed_icon(false, tokyo()), tokyo());
        let data = scratch("themed");
        let exe = Path::new("/opt/brindle/bin/brindle");
        install(&data, exe, model::svg(&tokyo()).as_bytes()).unwrap();
        let svg = std::fs::read_to_string(icon_path(&data)).unwrap();
        assert!(svg.contains("stop-color=\"#1a1b26\"") && svg.contains("stop-color=\"#7aa2f7\""), "{svg}");
        // A reinstall in the default theme overwrites it.
        install(&data, exe, ICON).unwrap();
        assert_eq!(std::fs::read(icon_path(&data)).unwrap(), ICON);
        uninstall(&data).unwrap();
        assert!(!icon_path(&data).exists() && !entry_path(&data).exists());
        std::fs::remove_dir_all(&data).ok();
    }

    fn place(stand_in: &Path) -> LauncherPlace {
        LauncherPlace { instance: true, elevated: false, stand_in: Some(stand_in.to_path_buf()), state_dir: None }
    }

    /// A running Brindle's refresh on Linux: nothing where no entry is
    /// installed, the themed SVG over an installed one, then unchanged.
    #[test]
    fn the_launcher_refresh_rewrites_an_installed_icon_only() {
        let data = scratch("refresh");
        std::fs::create_dir_all(&data).unwrap();
        let (installed, current, bytes) = entry_facts(&data, &tokyo()).unwrap();
        assert_eq!((installed, current, bytes.len()), (Installed::Nothing, false, 0));
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0, "nothing created");

        install(&data, Path::new("/usr/bin/brindle"), ICON).unwrap();
        let (installed, current, bytes) = entry_facts(&data, &tokyo()).unwrap();
        assert_eq!((installed, current), (Installed::Entry, false));
        let facts = LauncherFacts { installed, current, ..unread_facts(&place(&data)) };
        let plan = model::launcher_plan(&facts);
        assert_eq!(plan, LauncherPlan::Write { files: vec![LauncherFile::Svg], retarget: false, toast: false });
        entry_apply(&data, &plan, &bytes).unwrap();
        assert_eq!(std::fs::read(icon_path(&data)).unwrap(), model::svg(&tokyo()).as_bytes());
        let (_, current, _) = entry_facts(&data, &tokyo()).unwrap();
        assert!(current, "the second refresh finds the icon current");
        let (_, current, _) = entry_facts(&data, &AppIcon::Shipped).unwrap();
        assert!(!current, "back to the default theme rewrites it");
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn install_reinstall_uninstall() {
        let data = scratch("cycle");
        let exe = Path::new("/opt/brindle/bin/brindle");
        install(&data, exe, ICON).unwrap();
        install(&data, exe, ICON).unwrap();
        let entry = std::fs::read_to_string(entry_path(&data)).unwrap();
        assert!(entry.contains("Exec=/opt/brindle/bin/brindle\n"));
        assert_eq!(std::fs::read(icon_path(&data)).unwrap(), ICON);
        let tray = tray_icons(&data);
        assert_eq!(tray.len(), 2);
        for (path, glyph) in &tray {
            assert_eq!(std::fs::read_to_string(path).unwrap(), *glyph, "{}", path.display());
        }
        // No temp files left behind.
        let leftovers = std::fs::read_dir(data.join("applications"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);

        uninstall(&data).unwrap();
        assert!(!entry_path(&data).exists());
        assert!(!icon_path(&data).exists());
        assert!(tray.iter().all(|(path, _)| !path.exists()));
        uninstall(&data).unwrap();
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn install_never_creates_an_icon_cache() {
        let data = scratch("cache");
        install(&data, Path::new("/usr/bin/brindle"), ICON).unwrap();
        assert!(!data.join("icons/hicolor/icon-theme.cache").exists());
        std::fs::remove_dir_all(&data).ok();
    }

    // `/proc` refuses new files on Linux; elsewhere it is an ordinary path.
    #[cfg(target_os = "linux")]
    #[test]
    fn unwritable_target_names_the_path() {
        let err = install(Path::new("/proc/brindle"), Path::new("/usr/bin/brindle"), ICON).unwrap_err();
        assert!(format!("{err:#}").contains("/proc/brindle"), "{err:#}");
    }

    #[test]
    fn prefix_is_rejected_on_windows() {
        let prefix = Some(PathBuf::from(r"C:\Tools"));
        let err = request_on(true, false, prefix.clone(), true).unwrap_err();
        assert!(err.contains("winget install"), "{err}");
        assert!(request_on(false, true, prefix.clone(), true).is_err());
        // Without a desktop command it is the usual stray-prefix error.
        assert_eq!(request_on(false, false, prefix.clone(), true), request_on(false, false, prefix, false));
        assert_eq!(
            request_on(true, false, None, true),
            Ok(Some(Request { command: DesktopCommand::Install, prefix: None }))
        );
    }

    #[test]
    fn a_verbatim_disk_path_loses_its_prefix() {
        assert_eq!(
            without_verbatim_prefix(r"\\?\C:\Users\me\AppData\Local\brindle\brindle.exe").as_deref(),
            Some(r"C:\Users\me\AppData\Local\brindle\brindle.exe")
        );
    }

    #[test]
    fn a_verbatim_unc_path_becomes_a_unc_path() {
        assert_eq!(
            without_verbatim_prefix(r"\\?\UNC\server\share\brindle.exe").as_deref(),
            Some(r"\\server\share\brindle.exe")
        );
    }

    #[test]
    fn a_plain_path_is_left_alone() {
        for plain in [r"C:\Tools\brindle.exe", r"\\server\share\brindle.exe", r"\\.\pipe\x", "/usr/bin/brindle", ""] {
            assert_eq!(without_verbatim_prefix(plain), None, "{plain}");
        }
    }

    #[test]
    fn request_validation() {
        let request = |install, uninstall, prefix| request_on(install, uninstall, prefix, false);
        assert_eq!(request(false, false, None), Ok(None));
        assert_eq!(
            request(true, false, None),
            Ok(Some(Request { command: DesktopCommand::Install, prefix: None }))
        );
        let prefix = Some(PathBuf::from("/usr/local"));
        assert_eq!(
            request(false, true, prefix.clone()),
            Ok(Some(Request { command: DesktopCommand::Uninstall, prefix: prefix.clone() }))
        );
        assert!(request(false, false, prefix).is_err());
        assert!(request(true, true, None).is_err());
    }

    /// The generated icons on Windows: the themed `.ico` and PNG written
    /// into the icons directory, left alone when they already hold the
    /// bytes, and replaced by another theme's.
    #[cfg(windows)]
    #[test]
    fn the_generated_icons_are_written_where_they_differ() {
        let dir = scratch("generated").join("icons");
        let themed = |name: &str| AppIcon::for_theme(&crate::theme::builtin_theme(name).expect("a built-in theme"));
        let (first, second) = (themed("tokyo-night"), themed("gruvbox-dark"));
        let ico = start_menu::write_generated(&dir, &first).expect("writing the icons");
        let (want_ico, png) = start_menu::generated(&dir);
        assert_eq!(ico, want_ico);
        let bytes = |icon: &AppIcon| model::launcher_bytes(icon, &[LauncherFile::Ico, LauncherFile::Png]).expect("rendering");
        let expected = bytes(&first);
        assert_eq!(std::fs::read(&ico).unwrap(), &*expected[0].1);
        assert_eq!(std::fs::read(&png).unwrap(), &*expected[1].1);
        let written = std::fs::metadata(&ico).unwrap().modified().unwrap();
        start_menu::write_generated(&dir, &first).expect("writing the same icons");
        assert_eq!(std::fs::metadata(&ico).unwrap().modified().unwrap(), written, "the same bytes were written again");
        start_menu::write_generated(&dir, &second).expect("writing another theme's icons");
        assert_eq!(std::fs::read(&ico).unwrap(), &*bytes(&second)[0].1);
        std::fs::remove_dir_all(dir.parent().unwrap()).ok();
    }
}

/// The per-user Start Menu shortcut that stands in for the desktop entry.
#[cfg(windows)]
mod start_menu {
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::{Path, PathBuf};

    use anyhow::{Context as _, Result, anyhow};
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile,
        STGM_READ, STGM_READWRITE,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify, SHGetKnownFolderPath,
        ShellLink,
    };

    use super::Install;
    use crate::icon::model::{self, AppIcon, LauncherFile};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::core::{HSTRING, Interface as _};

    /// `Brindle.lnk` in the stand-in, else in the user's Start Menu
    /// Programs folder.
    pub(super) fn shortcut_path(stand_in: Option<&Path>) -> Result<PathBuf> {
        if let Some(dir) = stand_in {
            return Ok(dir.join("Brindle.lnk"));
        }
        // SAFETY: the returned string is copied, then freed as documented.
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)
                .context("can't find the Start Menu Programs folder")?;
            let dir = path.to_string().map_err(|err| anyhow!("Start Menu Programs folder: {err}"));
            CoTaskMemFree(Some(path.0 as *const _));
            Ok(PathBuf::from(dir?).join("Brindle.lnk"))
        }
    }

    /// The generated icons in `icons_dir`: the `.ico` and the toast's PNG.
    pub(super) fn generated(icons_dir: &Path) -> (PathBuf, PathBuf) {
        (icons_dir.join(model::ICO_NAME), icons_dir.join(model::PNG_NAME))
    }

    /// Writes `icon`'s `.ico` and PNG into `icons_dir` where the bytes on
    /// disk differ, returning the `.ico`'s path; `Err` names the step or
    /// path that failed.
    pub(super) fn write_generated(icons_dir: &Path, icon: &AppIcon) -> Result<PathBuf, String> {
        let bytes = model::launcher_bytes(icon, &[LauncherFile::Ico, LauncherFile::Png]).map_err(|err| err.to_string())?;
        let (ico, png) = generated(icons_dir);
        std::fs::create_dir_all(icons_dir).map_err(|err| format!("can't create {}: {err}", icons_dir.display()))?;
        for (kind, contents) in &bytes {
            let path = match kind {
                LauncherFile::Ico => &ico,
                LauncherFile::Png => &png,
                LauncherFile::Svg => continue,
            };
            write_if_different(path, contents)?;
        }
        Ok(ico)
    }

    /// Replaces `path` with `contents` unless it already holds them.
    pub(super) fn write_if_different(path: &Path, contents: &[u8]) -> Result<(), String> {
        if std::fs::read(path).is_ok_and(|on_disk| on_disk == contents) {
            return Ok(());
        }
        crate::win::write_replacing(path, contents).map_err(|err| format!("can't write {}: {err}", path.display()))
    }

    /// What the shortcut at `path` says: its AppUserModelID and its icon
    /// location. `Ok(None)` when there is no file there.
    pub(super) fn read(path: &Path) -> Result<Option<(String, String)>, String> {
        if !path.is_file() {
            return Ok(None);
        }
        let failed = |err: windows::core::Error| format!("reading {}: {err}", path.display());
        // SAFETY: COM calls on objects created here, on this thread; the
        // buffer outlives the call that fills it.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok();
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
            let file: IPersistFile = link.cast().map_err(failed)?;
            file.Load(&HSTRING::from(path.as_os_str()), STGM_READ).map_err(failed)?;
            let properties: IPropertyStore = link.cast().map_err(failed)?;
            let app_id = properties.GetValue(&PKEY_AppUserModel_ID).map_err(failed)?.to_string();
            let mut buffer = [0u16; 1024];
            let mut index = 0;
            link.GetIconLocation(&mut buffer, &mut index).map_err(failed)?;
            let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Ok(Some((app_id, String::from_utf16_lossy(&buffer[..end]))))
        }
    }

    /// Points the shortcut at `path` at the icon `ico`, and asks the shell
    /// to show both again.
    pub(super) fn retarget(path: &Path, ico: &Path) -> Result<(), String> {
        let failed = |err: windows::core::Error| format!("retargeting {}: {err}", path.display());
        // SAFETY: COM calls on objects created here, on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok();
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
            let file: IPersistFile = link.cast().map_err(failed)?;
            file.Load(&HSTRING::from(path.as_os_str()), STGM_READWRITE).map_err(failed)?;
            link.SetIconLocation(&HSTRING::from(ico.as_os_str()), 0).map_err(failed)?;
            file.Save(&HSTRING::from(path.as_os_str()), true).map_err(failed)?;
        }
        Ok(())
    }

    /// Asks the shell to read `path` (a shortcut or an icon) again.
    pub(super) fn changed(path: &Path) {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` is a NUL-terminated path that outlives the call.
        unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(wide.as_ptr().cast()), None) };
    }

    /// The file behind `exe`, through any symlinks, without the `\\?\` that
    /// `canonicalize` adds.
    fn resolved(exe: &Path) -> PathBuf {
        let Ok(path) = std::fs::canonicalize(exe) else { return exe.to_path_buf() };
        match path.to_str().and_then(super::without_verbatim_prefix) {
            Some(plain) => PathBuf::from(plain),
            None => path,
        }
    }

    /// Writes `Brindle.lnk` for `exe`, its icon the generated `.ico` in the
    /// config theme's colours, else (elevated, unknown elevation, no state
    /// directory, a failed write) the executable's, with a warning.
    pub fn install(exe: &Path, how: &Install) -> Result<()> {
        let path = shortcut_path(how.stand_in.as_deref())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
        }
        let icon = match how.icons_dir.as_ref().map_err(String::clone).and_then(|dir| write_generated(dir, &how.icon)) {
            Ok(ico) => ico,
            Err(why) => {
                eprintln!("brindle: warning: {why}; the shortcut uses the executable's icon");
                resolved(exe)
            }
        };
        // SAFETY: COM calls on objects created here, on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok();
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).context("creating a shortcut")?;
            // The shortcut starts `exe` as given, so it follows WinGet's
            // symlink across upgrades, but the shell reads no icon through a
            // symlink, so the executable's icon comes from the file it
            // resolves to.
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
            link.SetDescription(&HSTRING::from("Brindle terminal"))?;
            // The same identity as Brindle's windows and toasts, so the
            // taskbar groups them under this shortcut.
            let properties: IPropertyStore = link.cast()?;
            properties.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(crate::win::APP_ID))?;
            properties.Commit()?;
            let file: IPersistFile = link.cast()?;
            file.Save(&HSTRING::from(path.as_os_str()), true).with_context(|| format!("can't write {}", path.display()))?;
        }
        println!("installed {}", path.display());
        Ok(())
    }

    /// Removes `Brindle.lnk`, the generated icons, and (but for the
    /// stand-in) what toasts registered.
    pub fn uninstall(how: &Install) -> Result<()> {
        let mut paths = vec![shortcut_path(how.stand_in.as_deref())?];
        if let Ok(dir) = &how.icons_dir {
            let (ico, png) = generated(dir);
            paths.extend([ico, png]);
        }
        for path in paths {
            match std::fs::remove_file(&path) {
                Ok(()) => println!("removed {}", path.display()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err).with_context(|| format!("can't remove {}", path.display())),
            }
        }
        // What toasts registered for this user (see `notify`).
        if how.stand_in.is_none() {
            crate::win::unregister_app_id().context("removing Brindle's notification registration")?;
        }
        Ok(())
    }
}

/// Gathers the launcher refresh's facts on Windows, and the bytes it would
/// write: a Start Menu `Brindle.lnk` carrying Brindle's identity (in the
/// stand-in, if set), where its icon points, and whether the generated
/// files already hold `icon`. Nothing is read for a Brindle that isn't the
/// instance or runs elevated: the plan skips it.
#[cfg(windows)]
pub fn launcher_facts(place: &LauncherPlace, icon: &AppIcon) -> Result<(LauncherFacts, LauncherBytes), String> {
    let mut facts = unread_facts(place);
    if !place.instance || place.elevated {
        return Ok((facts, Vec::new()));
    }
    let state = place.state_dir.as_deref().ok_or("no state directory for the generated icons")?;
    let (ico, png) = start_menu::generated(&state.join(model::ICONS_DIR));
    let shortcut = start_menu::shortcut_path(place.stand_in.as_deref()).map_err(|err| format!("{err:#}"))?;
    let Some((app_id, location)) = start_menu::read(&shortcut)? else {
        return Ok((facts, Vec::new()));
    };
    if app_id != crate::win::APP_ID {
        return Ok((facts, Vec::new()));
    }
    facts.installed = Installed::Shortcut(model::shortcut_icon(&location, &ico.to_string_lossy()));
    let bytes = model::launcher_bytes(icon, &model::launcher_kinds(facts.installed)).map_err(|err| err.to_string())?;
    facts.current = bytes.iter().all(|(kind, contents)| {
        let path = match kind {
            LauncherFile::Ico => &ico,
            LauncherFile::Png => &png,
            LauncherFile::Svg => return false,
        };
        std::fs::read(path).is_ok_and(|on_disk| on_disk == contents.as_ref())
    });
    Ok((facts, bytes))
}

/// Applies a launcher plan on Windows: the generated files where they
/// differ, the shortcut pointed at the `.ico`, the shell asked to show
/// both again, and the PNG made the toasts' icon.
#[cfg(windows)]
pub fn apply_launcher_plan(place: &LauncherPlace, plan: &LauncherPlan, bytes: &LauncherBytes) -> Result<(), String> {
    let (files, retarget, toast) = match plan {
        LauncherPlan::Write { files, retarget, toast } => (files, *retarget, *toast),
        LauncherPlan::Skip(_) | LauncherPlan::Unchanged => return Ok(()),
    };
    let state = place.state_dir.as_deref().ok_or("no state directory for the generated icons")?;
    let icons = state.join(model::ICONS_DIR);
    let (ico, png) = start_menu::generated(&icons);
    std::fs::create_dir_all(&icons).map_err(|err| format!("can't create {}: {err}", icons.display()))?;
    for kind in files {
        let path = match kind {
            LauncherFile::Ico => &ico,
            LauncherFile::Png => &png,
            LauncherFile::Svg => return Err("an SVG isn't a Windows launcher file".into()),
        };
        let (_, contents) =
            bytes.iter().find(|(had, _)| had == kind).ok_or_else(|| format!("no bytes for {}", path.display()))?;
        start_menu::write_if_different(path, contents)?;
    }
    let shortcut = start_menu::shortcut_path(place.stand_in.as_deref()).map_err(|err| format!("{err:#}"))?;
    if retarget {
        start_menu::retarget(&shortcut, &ico)?;
    }
    start_menu::changed(&ico);
    start_menu::changed(&shortcut);
    if toast {
        crate::win::register_app_id(Some(&png)).map_err(|err| format!("setting the toasts' icon to {}: {err}", png.display()))?;
    }
    Ok(())
}

/// Sets the window's own icon on Windows: the themed ladder's sizes for
/// the window's DPI, or none, which puts the executable's (the class
/// icon) back. A failure leaves the class icon, and is logged.
#[cfg(windows)]
pub fn set_window_icon(window: &gpui::Window, icon: &WindowIcon) -> WindowIconState {
    let Some(hwnd) = crate::win::hwnd(window) else {
        return WindowIconState::Failed;
    };
    let icons = match icon {
        WindowIcon::Shipped => None,
        WindowIcon::Themed(_) => {
            let (small_metric, big_metric) = crate::win::icon_metrics(hwnd);
            let (small, big) = model::window_sizes(small_metric, big_metric);
            match (icon.png(small), icon.png(big)) {
                (Some(small_png), Some(big_png)) => Some(((small, small_png), (big, big_png))),
                (None, _) | (_, None) => {
                    log::warn!("the themed window icon has no images");
                    return WindowIconState::Failed;
                }
            }
        }
    };
    match crate::win::set_window_icons(hwnd, icons) {
        Ok(()) if icons.is_some() => WindowIconState::Themed,
        Ok(()) => WindowIconState::Exe,
        Err(err) => {
            log::warn!("setting the window's icon: {err}");
            WindowIconState::Failed
        }
    }
}
