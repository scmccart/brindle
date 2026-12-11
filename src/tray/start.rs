//! What Brindle decides before it starts a tray, and the names the
//! platforms' seams use (OpenSpec change `server-tray-indicator`, decisions
//! 4, 8 and 9): whether to start one, the Windows copy's plan and its
//! set-aside names, and which glyph a taskbar theme shows. Pure, and tested
//! on every platform: Windows names are strings here, never `Path`
//! (`fcis R7`).

/// Whether Brindle starts a tray for this machine's server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartPlan {
    /// Probe the tray's lock, and start one when it is free.
    Start,
    /// Start none, for this reason.
    Skip(Skip),
}

/// Why Brindle starts no tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// `[server] tray = false`.
    TurnedOff,
    /// An elevated Brindle's server has no indicator.
    Elevated,
    /// No zone runs on this machine's server.
    NoLocalZone,
    /// This platform has no indicator.
    Unsupported,
}

/// Whether Brindle starts a tray: with the setting on, unelevated, with a
/// zone on this machine's server, on a platform that has one.
pub fn start_plan(tray: bool, elevated: bool, has_local: bool, supported: bool) -> StartPlan {
    if !supported {
        StartPlan::Skip(Skip::Unsupported)
    } else if !tray {
        StartPlan::Skip(Skip::TurnedOff)
    } else if elevated {
        StartPlan::Skip(Skip::Elevated)
    } else if !has_local {
        StartPlan::Skip(Skip::NoLocalZone)
    } else {
        StartPlan::Start
    }
}

/// The tray's copy of `brindle.exe` on Windows, and the image name the
/// copy keeps.
#[cfg_attr(not(windows), allow(dead_code))]
pub const TRAY_IMAGE: &str = "brindle.exe";

/// What to do with the tray's stable copy before a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum CopyPlan {
    /// The copy is this build: run it.
    Use,
    /// There is none: copy this build there.
    Place,
    /// It is another build (or unreadable): set it aside, which Windows
    /// allows while it runs, and copy this build there.
    Replace,
}

/// The plan for a copy whose build is `existing` (`None` when there is no
/// copy, `Some(None)` when it can't be read) for Brindle's build `own`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn copy_plan(existing: Option<Option<&str>>, own: &str) -> CopyPlan {
    match existing {
        None => CopyPlan::Place,
        Some(Some(build)) if build == own => CopyPlan::Use,
        Some(_) => CopyPlan::Replace,
    }
}

/// The name a replaced copy is renamed to, by process `pid`'s `n`th:
/// `brindle.exe.old-<pid>-<n>`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn set_aside_name(pid: u32, n: u64) -> String {
    format!("{TRAY_IMAGE}.old-{pid}-{n}")
}

/// Whether `name`, a file in the tray's directory, is a copy set aside
/// ([`set_aside_name`]), to remove once nothing runs it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_set_aside(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(&format!("{TRAY_IMAGE}.old-")) else {
        return false;
    };
    let mut parts = rest.split('-');
    let numbers = parts.by_ref().take(2).filter(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    numbers.count() == 2 && parts.next().is_none()
}

/// Where the tray's copy goes: `tray` in the server directory when
/// `BRINDLE_SERVER_DIR` names one, else `brindle\tray` under
/// `%LOCALAPPDATA%`. Joined with `\`, as Windows writes it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn tray_dir(server_dir: Option<&str>, local_app_data: &str) -> String {
    let join = |base: &str, rest: &str| format!("{}\\{rest}", base.trim_end_matches(['\\', '/']));
    match server_dir {
        Some(dir) => join(dir, "tray"),
        None => join(local_app_data, "brindle\\tray"),
    }
}

/// The taskbar's theme, which the Windows glyph follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum PanelTheme {
    Light,
    Dark,
}

/// One of the four Windows glyphs: light or dark, with or without the
/// attention dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Glyph {
    Light,
    Dark,
    LightAttention,
    DarkAttention,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Glyph {
    /// Its icon resource in `brindle.exe` (`assets/windows/brindle.rc`):
    /// Brindle's own icon is 1.
    pub fn resource(self) -> u16 {
        match self {
            Glyph::Light => 2,
            Glyph::Dark => 3,
            Glyph::LightAttention => 4,
            Glyph::DarkAttention => 5,
        }
    }
}

/// The glyph a taskbar of `theme` shows: a light glyph on a dark taskbar,
/// a dark one on a light taskbar, with the dot while an agent waits.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn glyph(theme: PanelTheme, waiting: bool) -> Glyph {
    match (theme, waiting) {
        (PanelTheme::Dark, false) => Glyph::Light,
        (PanelTheme::Dark, true) => Glyph::LightAttention,
        (PanelTheme::Light, false) => Glyph::Dark,
        (PanelTheme::Light, true) => Glyph::DarkAttention,
    }
}

/// The theme `SystemUsesLightTheme` says: 0 is dark, anything else light;
/// none read (an older Windows) is dark, Windows' taskbar default.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn panel_theme_of(system_uses_light_theme: Option<u32>) -> PanelTheme {
    match system_uses_light_theme {
        Some(0) | None => PanelTheme::Dark,
        Some(_) => PanelTheme::Light,
    }
}

/// The Linux item's icon names, which the panel looks up in the icon theme
/// or in the directory the item names (`IconThemePath`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const ICON_NAME: &str = "brindle-tray-symbolic";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const ATTENTION_ICON_NAME: &str = "brindle-tray-attention-symbolic";

/// The Linux glyphs by icon name, as the tray writes them for
/// `IconThemePath` and `--install-desktop` installs them under
/// `hicolor/symbolic/apps/`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const GLYPHS: [(&str, &str); 2] = [
    (ICON_NAME, include_str!("../../assets/tray/brindle-tray.svg")),
    (ATTENTION_ICON_NAME, include_str!("../../assets/tray/brindle-tray-attention.svg")),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whether_brindle_starts_a_tray() {
        assert_eq!(start_plan(true, false, true, true), StartPlan::Start);
        assert_eq!(start_plan(false, false, true, true), StartPlan::Skip(Skip::TurnedOff));
        assert_eq!(start_plan(true, true, true, true), StartPlan::Skip(Skip::Elevated));
        assert_eq!(start_plan(true, false, false, true), StartPlan::Skip(Skip::NoLocalZone));
        assert_eq!(start_plan(true, false, true, false), StartPlan::Skip(Skip::Unsupported));
    }

    #[test]
    fn the_copy_plan() {
        assert_eq!(copy_plan(None, "b1"), CopyPlan::Place);
        assert_eq!(copy_plan(Some(Some("b1")), "b1"), CopyPlan::Use);
        assert_eq!(copy_plan(Some(Some("b0")), "b1"), CopyPlan::Replace);
        assert_eq!(copy_plan(Some(None), "b1"), CopyPlan::Replace, "unreadable");
    }

    #[test]
    fn set_aside_names() {
        assert_eq!(set_aside_name(4242, 0), "brindle.exe.old-4242-0");
        assert_ne!(set_aside_name(7, 1), set_aside_name(8, 1));
        assert!(is_set_aside(&set_aside_name(7, 12)));
        for name in ["brindle.exe", "brindle.exe.old-", "brindle.exe.old-7", "brindle.exe.old-7-", "brindle.exe.old-7-x",
            "brindle.exe.old-7-1-2", "brindle.exe.7-1.tmp", "other.exe.old-7-1"]
        {
            assert!(!is_set_aside(name), "{name}");
        }
    }

    #[test]
    fn the_tray_directory() {
        assert_eq!(tray_dir(None, r"C:\Users\u\AppData\Local"), r"C:\Users\u\AppData\Local\brindle\tray");
        assert_eq!(tray_dir(Some(r"D:\e2e\case\server\"), r"C:\L"), r"D:\e2e\case\server\tray");
    }

    #[test]
    fn glyphs_follow_the_taskbar() {
        assert_eq!(glyph(PanelTheme::Dark, false), Glyph::Light);
        assert_eq!(glyph(PanelTheme::Dark, true), Glyph::LightAttention);
        assert_eq!(glyph(PanelTheme::Light, false), Glyph::Dark);
        assert_eq!(glyph(PanelTheme::Light, true), Glyph::DarkAttention);
        let resources = [Glyph::Light, Glyph::Dark, Glyph::LightAttention, Glyph::DarkAttention].map(Glyph::resource);
        assert_eq!(resources, [2, 3, 4, 5]);
        assert_eq!(panel_theme_of(Some(0)), PanelTheme::Dark);
        assert_eq!(panel_theme_of(Some(1)), PanelTheme::Light);
        assert_eq!(panel_theme_of(None), PanelTheme::Dark);
    }
}
