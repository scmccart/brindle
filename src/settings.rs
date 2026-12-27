//! App-wide settings shared by every window, stored as a GPUI global.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use brindle_remote_protocol::client::RulesForm;
use gpui::{App, Font, FontFallbacks, FontFeatures, Global, Pixels, SharedString, px};

use crate::config::{Config, ConfigFinding, ConfigReport, FontConfig, config_line};
use crate::permission_rules::{self, Warned};
use crate::theme::Theme;

pub struct Settings {
    pub config: Config,
    /// The config file: `main` reads [`Config::path`] once and every reload
    /// keeps it, so the settings dialog, the editor command, the file watch
    /// and the reload worker read and write this one (a test's, in its own
    /// directory; OpenSpec change `e2e-move-down`, design D6).
    config_path: PathBuf,
    /// What opens a clicked link: `main` reads it once
    /// ([`LinkOpener`]) and every reload keeps it, so a terminal, an agent
    /// zone and the link confirmation open with this one (a test's, a
    /// program of its own; OpenSpec change `e2e-move-down`, design D8). The
    /// desktop's until it is set.
    link_opener: LinkOpener,
    /// What shows a sent file in its folder, read once from
    /// `BRINDLE_FOLDER_OPENER` as the link opener is ([`FolderOpener`];
    /// OpenSpec change `agents-mcp-server`, decision 14). Never the link
    /// opener, which is often a browser.
    folder_opener: FolderOpener,
    /// Where downloads of sent files go, read once from
    /// `BRINDLE_SESSIONS_DIR` ([`SessionsDir`]; OpenSpec change
    /// `agents-sent-files`, decision 8). None until it is set, so a test
    /// never writes under the real home, and with no home directory.
    sessions_dir: Option<SessionsDir>,
    /// Brindle's state directory, read once by `main`, which no permission
    /// rule may allow an agent to touch (OpenSpec change
    /// `agents-permission-rules`, decision 9). None until it is set.
    state_dir: Option<PathBuf>,
    /// Error from the last config load, which made the defaults apply.
    config_error: Option<String>,
    /// What the config's file says that Brindle didn't use as written.
    config_findings: Vec<ConfigFinding>,
    /// What its permission rules are warned of ([`Settings::rule_notices`]).
    rule_warnings: Vec<Warned>,
    /// Window notices that aren't about the config (Brindle can't save its
    /// session), at the end of the config line. Set at launch and kept
    /// across reloads.
    notices: Vec<String>,
    /// The window's transient notices (a link Brindle didn't open), after
    /// `notices` on the config line until the window drops them. The
    /// workspace keeps them (`workspace::notices::Notices`) and sets them
    /// again after a reload, which makes settings without them.
    transient_notices: Vec<String>,
    /// The window's config line (the error, the findings and the notices,
    /// worded by [`config_line`]); the config's part shows until the file
    /// is fixed. Built when the settings or the notices change, so drawing
    /// only reads it.
    pub config_line: Option<SharedString>,
    /// Font size change from ctrl-+ / ctrl-- (applies to all tabs).
    pub zoom: f32,
    font: Font,
    /// Proportional font for tabs and other chrome.
    ui_font_family: SharedString,
    /// The installed families when the config was loaded, which a preview
    /// resolves against.
    installed: Vec<String>,
    /// The settings dialog's unapplied font changes, read before the config.
    preview: Option<Preview>,
}

impl Global for Settings {}

/// What opens a clicked link: the desktop's opener, or a program. `main`
/// reads it once (`links::opener_from_env`, from `BRINDLE_LINK_OPENER`) into
/// [`Settings`], and `links::open` runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkOpener {
    /// `xdg-open`, or on Windows the shell's handler for the link.
    Desktop,
    /// This program, run with the link as its one argument.
    Program(String),
}

/// What shows a file in its folder: the system's file manager, or a program
/// that tests record with. `main` reads it once (`links::folder_opener_from_env`,
/// from `BRINDLE_FOLDER_OPENER`) into [`Settings`]. It is a type of its own,
/// so a program meant for links (often a browser, which would open the file)
/// can't be given a file's path by mistake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderOpener {
    /// The desktop's file manager: Explorer, or the portal's `OpenDirectory`.
    Desktop,
    /// This program, run with the file's path as its one argument.
    Program(String),
}

/// Where downloads of the files agents send go: `below`, one folder in
/// another, in `base`. The links that lead to `base` are the user's own; no
/// folder from there on may be one (`downloads`). `main` reads it once
/// (`downloads::dir_from_env`, from `BRINDLE_SESSIONS_DIR`) into [`Settings`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionsDir {
    pub base: PathBuf,
    pub below: Vec<OsString>,
}

/// A font family the settings dialog chooses: Brindle's built-in list (no
/// `family` key in the config), or one installed family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FamilyChoice {
    Default,
    Family(String),
}

/// The Fonts section's unapplied changes. Each field is `None` when it
/// isn't changed, so the config's value (resolved as on a load) applies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontPreview {
    pub terminal_family: Option<FamilyChoice>,
    pub size: Option<f32>,
    pub line_height: Option<f32>,
    pub ui_family: Option<FamilyChoice>,
}

/// A [`FontPreview`] with its families resolved.
struct Preview {
    fonts: FontPreview,
    font: Option<Font>,
    ui_font_family: Option<SharedString>,
}

/// A change to the zoom ([`Settings::zoomed`]): by some points (ctrl-+,
/// ctrl--), or back to none (ctrl-0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    By(f32),
    Reset,
}

/// See [`Settings::chrome_theme`]; set with the tokens.
struct ChromeTheme(Theme);

impl Global for ChromeTheme {}

/// Glyph sources tried when the primary font lacks a character.
const FALLBACK_FAMILIES: &[&str] = &[
    "Symbols Nerd Font Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Noto Sans Symbols 2",
    "Noto Sans Symbols",
    "Noto Color Emoji",
    "Noto Sans CJK SC",
];

/// The chrome's families when `[ui_font]` names none that is installed:
/// Linux desktops' UI fonts, then Windows'.
pub const BUILTIN_UI_FAMILIES: &[&str] = &[
    "Inter",
    "Cantarell",
    "Ubuntu Sans",
    "Ubuntu",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Segoe UI Variable Text",
    "Segoe UI",
];

/// The common monospace families the terminal tries when `[font]` names
/// none that is installed: Linux's, then Windows' (Cascadia Mono ships with
/// Windows 11).
const TERMINAL_FALLBACKS: &[&str] =
    &["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono", "Ubuntu Mono", "Cascadia Mono", "Consolas"];

/// The families GPUI's own fallback stack names, in its order
/// (`TextSystem::new`, gpui 0.3.0), with the two it reads its own names as:
/// IBM Plex Sans for `.SystemUIFont` and `.ZedSans`, Lilex for `.ZedMono`.
/// What `.SystemUIFont` and `monospace` resolved to
/// before them, so a machine that worked keeps its font.
const GPUI_FALLBACKS: &[&str] =
    &["IBM Plex Sans", "Lilex", "Helvetica", "Segoe UI", "Ubuntu", "Adwaita Sans", "Cantarell", "Noto Sans", "DejaVu Sans", "Arial"];

/// No installed family can be loaded as a text font, so Brindle can't draw
/// anything: its text is the one line `main` prints before it exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoUsableFonts;

impl std::fmt::Display for NoUsableFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "no usable font is installed; install one, such as fonts-dejavu-core (Debian and Ubuntu), \
             dejavu-sans-fonts (Fedora), or ttf-dejavu (Arch)",
        )
    }
}

impl std::error::Error for NoUsableFonts {}

/// Where Brindle's own files are on this machine: its config directory, and its
/// state directory. A config file somewhere else (`--config`) counts by itself,
/// since the directory it is in may be the user's home.
fn own_places(config: &Path, state: Option<&Path>) -> Vec<String> {
    let config = match config.parent() {
        Some(dir) if dir.file_name().is_some_and(|name| name == "brindle") => dir,
        Some(_) | None => config,
    };
    let places = [Some(config), state].into_iter().flatten();
    places.filter(|place| !place.as_os_str().is_empty()).map(|place| place.to_string_lossy().into_owned()).collect()
}

/// The two families a config resolves to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Families {
    terminal: String,
    ui: String,
}

/// The terminal's and the chrome's families for `config` among the
/// `installed` ones: each the first that `can_load` accepts
/// ([`resolve_family`], [`resolve_ui_family`]). When only one of the two
/// finds a family, both use it; when neither does, no family loads at all.
fn resolve_families(
    config: &Config,
    installed: &[String],
    can_load: impl Fn(&str) -> bool,
) -> Result<Families, NoUsableFonts> {
    let terminal = resolve_family(&config.font.family, installed, &can_load);
    let ui = resolve_ui_family(&config.ui_font.family, installed, &can_load);
    match (terminal, ui) {
        (Some(terminal), Some(ui)) => Ok(Families { terminal, ui }),
        (Some(only), None) | (None, Some(only)) => Ok(Families { terminal: only.clone(), ui: only }),
        (None, None) => Err(NoUsableFonts),
    }
}

impl Settings {
    /// The settings for `config`, read from the file at `config_path`, its
    /// fonts resolved against the `installed` families, of which `can_load`
    /// says which the text system can use. Refused when none can be.
    pub fn try_new(
        config: Config,
        report: ConfigReport,
        installed: Vec<String>,
        can_load: impl Fn(&str) -> bool,
        config_path: PathBuf,
    ) -> Result<Self, NoUsableFonts> {
        let families = resolve_families(&config, &installed, can_load)?;
        Ok(Self::with_families(config, report, installed, families, config_path))
    }

    /// [`Settings::try_new`] for a test whose installed families are a
    /// list it names, all of which load; with no family listed, the
    /// placeholders a window test that draws no text can do without.
    #[cfg(test)]
    pub fn new(config: Config, report: ConfigReport, installed: Vec<String>, config_path: PathBuf) -> Self {
        let families = resolve_families(&config, &installed, |_| true)
            .unwrap_or_else(|_| Families { terminal: "monospace".into(), ui: ".SystemUIFont".into() });
        Self::with_families(config, report, installed, families, config_path)
    }

    fn with_families(
        config: Config,
        report: ConfigReport,
        installed: Vec<String>,
        families: Families,
        config_path: PathBuf,
    ) -> Self {
        let font = terminal_font(families.terminal, &installed);
        let ui_font_family = families.ui;
        let config_line = config_line(report.error.as_deref(), &report.findings, &[]).map(SharedString::from);
        Self {
            config,
            config_path,
            link_opener: LinkOpener::Desktop,
            folder_opener: FolderOpener::Desktop,
            sessions_dir: None,
            state_dir: None,
            config_error: report.error,
            config_findings: report.findings,
            rule_warnings: report.rule_warnings,
            notices: Vec::new(),
            transient_notices: Vec::new(),
            config_line,
            zoom: 0.0,
            font,
            ui_font_family: ui_font_family.into(),
            installed,
            preview: None,
        }
    }

    /// The zoom after `change` from `zoom`, kept within −10 to 60 points
    /// (a terminal's size is clamped again, in [`Settings::font_size`]).
    pub fn zoomed(zoom: f32, change: Zoom) -> f32 {
        match change {
            Zoom::By(points) => (zoom + points).clamp(-10.0, 60.0),
            Zoom::Reset => 0.0,
        }
    }

    /// Whether the last config load failed, so the default config applies.
    pub fn has_config_error(&self) -> bool {
        self.config_error.is_some()
    }

    /// [`Settings::try_new`] with the families the platform has installed
    /// ([`installed_families`]) and the ones its text system can load
    /// ([`can_load_family`]), logging the two it resolved.
    pub fn from_platform(
        config: Config,
        report: ConfigReport,
        config_path: PathBuf,
        cx: &App,
    ) -> Result<Self, NoUsableFonts> {
        let probe = |family: &str| can_load_family(cx.text_system(), family);
        Ok(Self::try_new(config, report, installed_families(cx), probe, config_path)?.logged())
    }

    /// [`Settings::from_platform`] for a config reloaded while Brindle runs.
    /// Fonts that were usable at launch can be gone (a package removed), and
    /// then the families `previous` uses stay, as the config's other
    /// changes apply.
    pub fn reloaded(config: Config, report: ConfigReport, config_path: PathBuf, previous: &Self, cx: &App) -> Self {
        let installed = installed_families(cx);
        let families =
            resolve_families(&config, &installed, |family| can_load_family(cx.text_system(), family)).unwrap_or_else(|why| {
                log::warn!("{why}; the families in use stay");
                Families { terminal: previous.font.family.to_string(), ui: previous.ui_font_family.to_string() }
            });
        Self::with_families(config, report, installed, families, config_path).logged()
    }

    /// These settings, once their two families are in the log.
    fn logged(self) -> Self {
        let (font_family, ui_font_family): (&str, &str) = (&self.font.family, &self.ui_font_family);
        log::info!("using font family {font_family:?}");
        log::info!("using UI font family {ui_font_family:?}");
        self
    }

    /// Adds the keybindings the config couldn't bind (known only once
    /// [`crate::actions::bind_keys`] has run, after these settings were
    /// made) to the config line.
    pub fn add_binding_findings(&mut self, findings: Vec<ConfigFinding>) {
        self.config_findings.extend(findings);
        self.reword_config_line();
    }

    /// These settings with `notices` at the end of the config line.
    pub fn with_notices(mut self, notices: Vec<String>) -> Self {
        self.notices = notices;
        self.reword_config_line();
        self
    }

    /// These settings with `opener` opening clicked links.
    pub fn with_link_opener(mut self, opener: LinkOpener) -> Self {
        self.link_opener = opener;
        self
    }

    /// Makes `opener` open clicked links from now on: a test's, set on the
    /// settings its window runs with.
    #[cfg(test)]
    pub fn set_link_opener(&mut self, opener: LinkOpener) {
        self.link_opener = opener;
    }

    /// These settings with `opener` showing sent files in their folders.
    pub fn with_folder_opener(mut self, opener: FolderOpener) -> Self {
        self.folder_opener = opener;
        self
    }

    /// Makes `opener` show sent files from now on: a test's.
    #[cfg(all(test, unix))]
    pub fn set_folder_opener(&mut self, opener: FolderOpener) {
        self.folder_opener = opener;
    }

    /// What shows a sent file in its folder ([`Settings::with_folder_opener`]).
    pub fn folder_opener(&self) -> &FolderOpener {
        &self.folder_opener
    }

    /// These settings with downloads of sent files going to `dir`.
    pub fn with_sessions_dir(mut self, dir: Option<SessionsDir>) -> Self {
        self.sessions_dir = dir;
        self
    }

    /// Where downloads of sent files go ([`Settings::with_sessions_dir`]).
    pub fn sessions_dir(&self) -> Option<&SessionsDir> {
        self.sessions_dir.as_ref()
    }

    /// These settings with Brindle's state in `dir`.
    pub fn with_state_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.state_dir = dir;
        self
    }

    /// Brindle's state directory ([`Settings::with_state_dir`]).
    pub fn state_dir(&self) -> Option<&Path> {
        self.state_dir.as_deref()
    }

    /// The permission rules of a session started with the profile called
    /// `profile`, on this machine or on the remote called `remote` (OpenSpec
    /// change `agents-permission-rules`, decision 8). With a config that can't
    /// be read, both lists are broken. A session on this machine is told where
    /// Brindle's own files are; a remote has none of them, and its server adds
    /// its own.
    pub fn rules_form(&self, profile: &str, remote: Option<&str>) -> RulesForm {
        let own = match remote {
            None => own_places(&self.config_path, self.state_dir.as_deref()),
            Some(_) => Vec::new(),
        };
        self.config.rules_form(!self.has_config_error(), profile, remote.unwrap_or("local"), own)
    }

    /// What the notice line says of the permission rules after this load
    /// (OpenSpec change `agents-permission-rules`, decisions 6 and 9): the
    /// warnings that `before`, the settings that a reload replaces, didn't
    /// have, and what changed since. A list with an error is on the config
    /// line.
    pub fn rule_notices(&self, before: Option<&Self>) -> Vec<String> {
        let change = before.and_then(|before| {
            let had_rules = before.config.rule_lists().iter().any(|(_, list)| !list.is_empty());
            if self.has_config_error() {
                return had_rules.then(|| "Permission rules allow nothing until the config can be read".to_owned());
            }
            permission_rules::change_notice(&before.config.rule_lists(), &self.config.rule_lists())
        });
        permission_rules::notices(&self.rule_warnings, before.map_or(&[], |before| &before.rule_warnings), change)
    }

    /// What opens a clicked link ([`Settings::with_link_opener`]).
    pub fn link_opener(&self) -> &LinkOpener {
        &self.link_opener
    }

    /// The window notices on the config line ([`Settings::with_notices`]).
    pub fn notices(&self) -> &[String] {
        &self.notices
    }

    /// Makes `texts` the transient notices at the end of the config line,
    /// after the window notices ([`Settings::with_notices`]).
    pub fn set_transient_notices(&mut self, texts: Vec<String>) {
        if self.transient_notices != texts {
            self.transient_notices = texts;
            self.reword_config_line();
        }
    }

    fn reword_config_line(&mut self) {
        let notices: Vec<String> = self.notices.iter().chain(&self.transient_notices).cloned().collect();
        self.config_line =
            config_line(self.config_error.as_deref(), &self.config_findings, &notices).map(SharedString::from);
    }

    /// Makes the config's global theme the active `brindle-ui` token set,
    /// and the chrome's family (preview included) its font.
    pub fn apply_ui_theme(cx: &mut App) {
        let theme = Self::get(cx).config.theme(None);
        Self::set_ui_theme(&theme, cx);
        Self::apply_ui_font(cx);
    }

    /// Makes `theme` the active token set (a preview, or the config's theme),
    /// and the theme chrome takes its status colours from
    /// ([`Settings::chrome_theme`]).
    pub fn set_ui_theme(theme: &Theme, cx: &mut App) {
        brindle_ui::UiTheme::set(theme.ui_tokens(), cx);
        cx.set_global(ChromeTheme(theme.clone()));
    }

    /// Makes [`Settings::ui_font_family`] (preview included) the family the
    /// chrome draws in, `brindle-ui`'s own roots included.
    pub fn apply_ui_font(cx: &mut App) {
        let family = Self::get(cx).ui_font_family();
        if cx.try_global::<brindle_ui::UiFont>().map(|font| &font.family) != Some(&family) {
            brindle_ui::UiFont::set(family, cx);
        }
    }

    /// The theme the window chrome's tokens come from: the config's global
    /// theme, or the one the settings dialog previews. The strip and the
    /// zone headers draw program status dots in its colours
    /// ([`Theme::status_color`]), so a tab's own theme never tints them.
    pub fn chrome_theme(cx: &App) -> &Theme {
        &cx.global::<ChromeTheme>().0
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    /// The config file these settings were read from, which the settings
    /// dialog writes, the editor command opens, and a reload reads again.
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    /// The config path for a test's settings when the test never reads or
    /// writes the file: the empty path, which names no file, so a dialog
    /// opened by mistake fails to write rather than writing anywhere.
    #[cfg(test)]
    pub fn unused_config_path() -> PathBuf {
        PathBuf::new()
    }

    /// The terminal font (built once; cloning is cheap), or the previewed one.
    pub fn font(&self) -> Font {
        match self.preview.as_ref().and_then(|p| p.font.as_ref()) {
            Some(font) => font.clone(),
            None => self.font.clone(),
        }
    }

    /// A terminal's font size: its profile's, else the previewed or the
    /// configured size, plus the zoom.
    pub fn font_size(&self, profile_size: Option<f32>) -> Pixels {
        let size = self.preview.as_ref().and_then(|p| p.fonts.size).unwrap_or(self.config.font.size);
        px((profile_size.unwrap_or(size) + self.zoom).clamp(5.0, 96.0))
    }

    /// The terminal's line height, as a multiple of its font size: the
    /// previewed one, else the configured one.
    pub fn line_height(&self) -> f32 {
        self.preview.as_ref().and_then(|p| p.fonts.line_height).unwrap_or(self.config.font.line_height)
    }

    /// The chrome's family: the previewed one, else the configured one.
    pub fn ui_font_family(&self) -> SharedString {
        match self.preview.as_ref().and_then(|p| p.ui_font_family.as_ref()) {
            Some(family) => family.clone(),
            None => self.ui_font_family.clone(),
        }
    }

    pub fn font_preview(&self) -> Option<&FontPreview> {
        self.preview.as_ref().map(|p| &p.fonts)
    }

    /// The installed families, as GPUI listed them when the config was
    /// loaded.
    pub fn installed_fonts(&self) -> &[String] {
        &self.installed
    }

    /// Shows `preview`'s fonts in place of the config's, or, with `None` (or
    /// a preview that changes nothing), the config's again. The caller
    /// re-fits the grids (`cx.refresh_windows()`) and applies the UI font
    /// ([`Settings::apply_ui_font`]).
    pub fn set_font_preview_on_platform(&mut self, preview: Option<FontPreview>, cx: &App) {
        let text_system = cx.text_system();
        self.set_font_preview(preview, |family| can_load_family(text_system, family));
    }

    /// [`Settings::set_font_preview_on_platform`] with `can_load` saying
    /// which families can be used. A family that `can_load` refuses is
    /// resolved as a config naming it is: to the next one that loads.
    pub fn set_font_preview(&mut self, preview: Option<FontPreview>, can_load: impl Fn(&str) -> bool) {
        let installed = &self.installed;
        self.preview = preview.filter(|p| *p != FontPreview::default()).map(|fonts| {
            let font = fonts.terminal_family.as_ref().and_then(|choice| {
                let family = match choice {
                    FamilyChoice::Default => resolve_family(&FontConfig::default().family, installed, &can_load),
                    FamilyChoice::Family(name) => resolve_family(std::slice::from_ref(name), installed, &can_load),
                };
                family.map(|family| terminal_font(family, installed))
            });
            let ui_font_family = fonts.ui_family.as_ref().and_then(|choice| {
                let preferred = match choice {
                    FamilyChoice::Default => Vec::new(),
                    FamilyChoice::Family(name) => vec![name.clone()],
                };
                resolve_ui_family(&preferred, installed, &can_load).map(SharedString::from)
            });
            Preview { fonts, font, ui_font_family }
        });
    }
}

/// The names `TextSystem::all_font_names` adds to the platform's list
/// whether or not the platform has them: its fallback stack and
/// `.SystemUIFont` (gpui 0.2.2, `text_system.rs`).
const GPUI_ADDED_NAMES: &[&str] = &[
    ".ZedMono",
    ".ZedSans",
    "Helvetica",
    "Segoe UI",
    "Ubuntu",
    "Adwaita Sans",
    "Cantarell",
    "Noto Sans",
    "DejaVu Sans",
    "Arial",
    ".SystemUIFont",
];

/// The installed families: GPUI's list, keeping a name it adds itself
/// ([`GPUI_ADDED_NAMES`], several of which are built-in UI families) only
/// when the platform has that family.
fn installed_families(cx: &App) -> Vec<String> {
    let text_system = cx.text_system();
    without_unverified(text_system.all_font_names(), |name| platform_has_family(text_system, name))
}

/// `names` without the [`GPUI_ADDED_NAMES`] that `has` says aren't
/// installed.
fn without_unverified(mut names: Vec<String>, has: impl Fn(&str) -> bool) -> Vec<String> {
    names.retain(|name| !GPUI_ADDED_NAMES.contains(&name.as_str()) || has(name));
    names
}

/// Whether DirectWrite's system font collection has `family`. When
/// DirectWrite can't answer, the family stays listed (see [`has_or_keep`]),
/// and the first failure is logged: font enumeration belongs to no tab.
#[cfg(windows)]
fn platform_has_family(_: &gpui::TextSystem, family: &str) -> bool {
    static LOGGED: std::sync::Once = std::sync::Once::new();
    let (has, failure) = has_or_keep(crate::win::has_font_family(family));
    if let Some(error) = failure {
        LOGGED.call_once(|| log::warn!("can't tell whether {family:?} is installed, so it stays listed: {error}"));
    }
    has
}

/// Whether a family is installed, given what asking the platform gave. A
/// platform that can't answer keeps the family: hiding one the user may
/// have chosen is the worse fallback. The error is returned for the caller
/// to log.
#[cfg(any(windows, test))]
fn has_or_keep(asked: std::io::Result<bool>) -> (bool, Option<std::io::Error>) {
    match asked {
        Ok(has) => (has, None),
        Err(error) => (true, Some(error)),
    }
}

/// Whether the platform has `family`. GPUI's Linux text system fails to
/// load a family it hasn't got, and `resolve_font` then resolves a
/// fallback, so the resolved font is the family's own only when it is
/// installed. GPUI's own names (`.ZedMono`) aren't families.
#[cfg(not(windows))]
fn platform_has_family(text_system: &gpui::TextSystem, family: &str) -> bool {
    if family.starts_with('.') {
        return false;
    }
    let resolve = std::panic::AssertUnwindSafe(|| {
        let id = text_system.resolve_font(&gpui::font(family.to_string()));
        text_system.get_font_for_id(id).is_some_and(|font| font.family == family)
    });
    // `resolve_font` panics when not even GPUI's fallbacks load.
    std::panic::catch_unwind(resolve).unwrap_or(false)
}

thread_local! {
    /// Whether this thread is inside [`can_load_family`]'s probe.
    static PROBING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn probing_here() -> bool {
    PROBING.try_with(std::cell::Cell::get).unwrap_or(false)
}

/// The flag [`PROBING`] set for as long as this lives, which a panic ends
/// too. It restores what it found, so a probe inside a probe is no end of
/// the outer one.
struct Probing {
    was: bool,
}

impl Probing {
    fn start() -> Self {
        Probing { was: PROBING.replace(true) }
    }
}

impl Drop for Probing {
    fn drop(&mut self) {
        PROBING.try_with(|probing| probing.set(self.was)).ok();
    }
}

/// Puts in front of the panic hook, once, one that says nothing for a panic
/// on a thread that is probing, and passes every other to the hook it found.
fn silence_probes() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !probing_here() {
                previous(info);
            }
        }));
    });
}

/// Whether the text system can use `family` as a font: [`platform_has_family`]
/// that says nothing when it panics. The panic hook prints a message and,
/// with `RUST_BACKTRACE`, a backtrace even when `catch_unwind` takes the
/// panic, and a family that doesn't load (an emoji font alone, say) is a
/// refusal Brindle reports in a line of its own. Only the panics of the
/// probing thread are silenced ([`silence_probes`]).
fn can_load_family(text_system: &gpui::TextSystem, family: &str) -> bool {
    silence_probes();
    let _probing = Probing::start();
    platform_has_family(text_system, family)
}

/// The terminal font in `family`: no ligatures, and the installed glyph
/// fallbacks.
fn terminal_font(family: String, installed: &[String]) -> Font {
    // Only installed ones: GPUI logs an error for each missing family.
    let fallbacks = FALLBACK_FAMILIES
        .iter()
        .filter(|f| **f != family && installed.iter().any(|have| have == **f))
        .map(|f| f.to_string())
        .collect();
    Font {
        family: family.into(),
        // Ligatures would break the one-glyph-per-cell grid.
        features: FontFeatures::disable_ligatures(),
        fallbacks: Some(FontFallbacks::from_fonts(fallbacks)),
        weight: Default::default(),
        style: Default::default(),
    }
}

/// The first of `preferred` that is installed, matched case-insensitively,
/// in its installed spelling.
pub fn first_installed(preferred: &[String], installed: &[String]) -> Option<String> {
    preferred
        .iter()
        .find_map(|want| installed.iter().find(|have| have.eq_ignore_ascii_case(want)))
        .cloned()
}

/// How a family's name reads, which orders the families that are tried
/// when neither list has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    /// Monospace: "Fira Code", "Courier Prime".
    Monospaced,
    /// Anything else that reads as text.
    Proportional,
    /// Only emoji, symbols, or icons, which a person can't read text in.
    Symbols,
}

impl Look {
    fn of(name: &str) -> Self {
        let lower = name.to_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        if says(&["emoji", "symbol", "icon", "dingbat", "wingding", "webding"]) {
            Look::Symbols
        } else if says(&["mono", "code", "courier", "consol", "fixed", "typewriter", "lilex"]) {
            Look::Monospaced
        } else {
            Look::Proportional
        }
    }
}

/// The installed families that read as `look`, in their order. Not GPUI's
/// own names (`.ZedMono`) or Windows' vertical variants (`@MS Gothic`),
/// which no list may offer.
fn looking(installed: &[String], look: Look) -> impl Iterator<Item = &String> {
    installed.iter().filter(move |name| offered(name) && Look::of(name) == look)
}

fn offered(name: &str) -> bool {
    !name.trim().is_empty() && !name.starts_with('.') && !name.starts_with('@')
}

/// The first of `candidates` that `can_load` accepts, each tried once.
fn first_loading<'a>(candidates: impl Iterator<Item = &'a String>, can_load: impl Fn(&str) -> bool) -> Option<String> {
    let mut tried = std::collections::HashSet::new();
    candidates.filter(|name| tried.insert(name.as_str())).find(|name| can_load(name)).cloned()
}

/// The families of `wanted` that are installed, matched case-insensitively,
/// in their installed spelling.
fn installed_of<'a>(wanted: impl Iterator<Item = &'a String> + 'a, installed: &'a [String]) -> impl Iterator<Item = &'a String> {
    wanted.filter_map(|want| installed.iter().find(|have| have.eq_ignore_ascii_case(want)))
}

/// The terminal font's family: the first of these that is installed and
/// that `can_load` accepts: `preferred` (`[font]`'s list), a common
/// monospace family ([`TERMINAL_FALLBACKS`]), a family named "mono", another
/// that reads as monospace, one of [`GPUI_FALLBACKS`], a proportional one,
/// one of symbols. `None` when no installed family loads. Where the first candidate loads, it is
/// the only one tried.
fn resolve_family(preferred: &[String], installed: &[String], can_load: impl Fn(&str) -> bool) -> Option<String> {
    let candidates = installed_of(preferred.iter(), installed)
        .chain(TERMINAL_FALLBACKS.iter().filter_map(|want| installed.iter().find(|have| have.as_str() == *want)))
        .chain(installed.iter().filter(|name| offered(name) && Look::of(name) != Look::Symbols && name.to_lowercase().contains("mono")))
        .chain(looking(installed, Look::Monospaced))
        .chain(GPUI_FALLBACKS.iter().filter_map(|want| installed.iter().find(|have| have.as_str() == *want)))
        .chain(looking(installed, Look::Proportional))
        .chain(looking(installed, Look::Symbols));
    first_loading(candidates, can_load)
}

/// The chrome's family: the first of these that is installed and that
/// `can_load` accepts: `preferred` (`[ui_font]`'s list), [`BUILTIN_UI_FAMILIES`],
/// [`GPUI_FALLBACKS`], a proportional family, a monospace one, one of symbols. `None` when no
/// installed family loads. Where the first candidate loads, it is the only
/// one tried.
pub fn resolve_ui_family(preferred: &[String], installed: &[String], can_load: impl Fn(&str) -> bool) -> Option<String> {
    let candidates = installed_of(preferred.iter(), installed)
        .chain(BUILTIN_UI_FAMILIES.iter().filter_map(|want| installed.iter().find(|have| have.as_str() == *want)))
        .chain(GPUI_FALLBACKS.iter().filter_map(|want| installed.iter().find(|have| have.as_str() == *want)))
        .chain(looking(installed, Look::Proportional))
        .chain(looking(installed, Look::Monospaced))
        .chain(looking(installed, Look::Symbols));
    first_loading(candidates, can_load)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::builtin_theme;
    use brindle_ui::ActiveTheme;
    use std::{sync::mpsc, thread, time::Duration};

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// A text system that loads every family it is asked about.
    fn loads(_: &str) -> bool {
        true
    }

    /// The terminal font draws without ligatures, and falls back to the
    /// glyph families of `FALLBACK_FAMILIES` that are installed, in that
    /// list's order, never to its own family. Installed names match
    /// exactly.
    #[test]
    fn the_terminal_font_falls_back_to_the_installed_glyph_families_but_its_own() {
        let fallbacks = |font: &Font| font.fallbacks.as_ref().map(|list| list.fallback_list().to_vec());
        let installed =
            names(&["Noto Color Emoji", "DejaVu Sans Mono", "Arial", "Symbols Nerd Font Mono", "noto sans mono"]);
        let font = terminal_font("DejaVu Sans Mono".into(), &installed);
        assert_eq!(font.family.to_string(), "DejaVu Sans Mono");
        assert_eq!(font.features, FontFeatures::disable_ligatures());
        assert_eq!(fallbacks(&font), Some(names(&["Symbols Nerd Font Mono", "Noto Color Emoji"])));

        // A family that isn't a glyph family keeps every installed one.
        let font = terminal_font("Iosevka".into(), &installed);
        assert_eq!(fallbacks(&font), Some(names(&["Symbols Nerd Font Mono", "DejaVu Sans Mono", "Noto Color Emoji"])));

        // Nothing installed: no fallbacks.
        let font = terminal_font("Iosevka".into(), &[]);
        assert_eq!(fallbacks(&font), Some(Vec::new()));
        assert_eq!(font.features, FontFeatures::disable_ligatures());
    }

    /// GPUI lists its fallback stack's names (Cantarell, Segoe UI, …) on
    /// every machine; only the ones the platform has are installed, so a
    /// missing Cantarell neither wins the built-in UI list nor shows in a
    /// family list.
    #[test]
    fn names_gpui_adds_count_only_when_the_platform_has_them() {
        let listed = names(&[".SystemUIFont", "Arial", "Cantarell", "Consolas", "Noto Sans", "Segoe UI", ".ZedMono"]);
        let has = |name: &str| ["Arial", "Segoe UI"].contains(&name);
        let installed = without_unverified(listed, has);
        assert_eq!(installed, names(&["Arial", "Consolas", "Segoe UI"]));
        assert_eq!(resolve_ui_family(&[], &installed, loads).as_deref(), Some("Segoe UI"));
        assert_eq!(resolve_ui_family(&names(&["Noto Sans", "Arial"]), &installed, loads).as_deref(), Some("Arial"));
        // Nothing installed at all: no family.
        assert_eq!(resolve_ui_family(&[], &without_unverified(names(&["Cantarell"]), |_| false), loads), None);
        // None of the built-in list: whatever else is installed.
        assert_eq!(resolve_ui_family(&[], &without_unverified(names(&["Cantarell", "Consolas"]), |_| false), loads).as_deref(), Some("Consolas"));
    }

    /// A platform that can't say keeps the family listed, with its error.
    #[test]
    fn a_family_stays_listed_when_the_platform_cant_answer() {
        assert!(matches!(has_or_keep(Ok(true)), (true, None)));
        assert!(matches!(has_or_keep(Ok(false)), (false, None)));
        let (kept, error) = has_or_keep(Err(std::io::Error::other("no factory")));
        assert!(kept);
        assert_eq!(error.map(|e| e.to_string()).as_deref(), Some("no factory"));
    }

    /// `agents-permission-rules`, decision 9: the config's directory, or the
    /// file alone where the directory isn't Brindle's (one in the home would
    /// count the whole home), and the state directory.
    #[test]
    fn brindles_own_places_are_its_config_and_its_state() {
        let of = |config: &str, state: Option<&str>| own_places(Path::new(config), state.map(Path::new));
        let state = "/home/u/.local/state/brindle";
        assert_eq!(of("/home/u/.config/brindle/config.toml", Some(state)), ["/home/u/.config/brindle", state]);
        assert_eq!(of("/home/u/try.toml", None), ["/home/u/try.toml"]);
        assert!(of("", None).is_empty());
    }

    /// The config line is built with the settings, and the bindings
    /// `bind_keys` couldn't bind join it afterwards.
    #[test]
    fn the_config_line_has_the_findings_and_the_bindings_added_later() {
        let finding = ConfigFinding::UnknownTheme { name: "x".into(), profile: None };
        let report = ConfigReport { findings: vec![finding], ..ConfigReport::default() };
        let mut settings = Settings::new(Config::default(), report, names(&["DejaVu Sans Mono"]), Settings::unused_config_path());
        assert_eq!(settings.config_line.as_ref().map(|line| line.as_ref()), Some("Config: unknown theme \"x\", using brindle-dark"));
        let binding = ConfigFinding::UnknownAction { keys: "ctrl-shift-y".into(), action: "nope".into() };
        settings.add_binding_findings(vec![binding]);
        let line: &str = settings.config_line.as_ref().unwrap();
        assert!(line.contains("unknown theme") && line.contains("ctrl-shift-y"), "{line}");
        let clean = Settings::new(Config::default(), ConfigReport::default(), names(&["DejaVu Sans Mono"]), Settings::unused_config_path());
        assert_eq!(clean.config_line, None);
    }

    /// A window notice ends the config line, and stays there when bindings
    /// add findings.
    #[test]
    fn notices_end_the_config_line() {
        let notice = crate::session::NO_STATE_DIR.to_string();
        let mut settings = Settings::new(Config::default(), ConfigReport::default(), names(&["DejaVu Sans Mono"]), Settings::unused_config_path())
            .with_notices(vec![notice.clone()]);
        assert_eq!(settings.config_line.as_ref().map(|line| line.as_ref()), Some(notice.as_str()));
        settings.add_binding_findings(vec![ConfigFinding::UnknownAction { keys: "ctrl-y".into(), action: "nope".into() }]);
        let line: &str = settings.config_line.as_ref().unwrap();
        assert!(line.starts_with("Config: ") && line.ends_with(&notice), "{line}");
        assert_eq!(settings.notices(), [notice]);
    }

    /// Transient notices come after the window notices and go without
    /// them; the config's findings and the window notices stay.
    #[test]
    fn transient_notices_follow_the_window_notices_and_go_alone() {
        let finding = ConfigFinding::UnknownTheme { name: "x".into(), profile: None };
        let report = ConfigReport { findings: vec![finding], ..ConfigReport::default() };
        let notice = crate::session::NO_STATE_DIR.to_string();
        let mut settings =
            Settings::new(Config::default(), report, names(&["DejaVu Sans Mono"]), Settings::unused_config_path()).with_notices(vec![notice.clone()]);
        let before = settings.config_line.clone();
        settings.set_transient_notices(vec!["couldn't open a".into(), "couldn't open b".into()]);
        let line: &str = settings.config_line.as_ref().unwrap();
        assert!(line.starts_with("Config: unknown theme"), "{line}");
        assert!(line.ends_with(&format!("{notice}; couldn't open a; couldn't open b")), "{line}");
        settings.set_transient_notices(Vec::new());
        assert_eq!(settings.config_line, before);
        assert_eq!(settings.notices(), [notice]);

        let mut clean = Settings::new(Config::default(), ConfigReport::default(), names(&["DejaVu Sans Mono"]), Settings::unused_config_path());
        clean.set_transient_notices(vec!["couldn't open a".into()]);
        assert_eq!(clean.config_line.as_ref().map(|line| line.as_ref()), Some("couldn't open a"));
        clean.set_transient_notices(Vec::new());
        assert_eq!(clean.config_line, None);
    }

    /// Every Windows has Segoe UI; no machine has the made-up family.
    #[cfg(windows)]
    #[test]
    fn directwrite_has_segoe_ui_and_not_a_made_up_family() {
        assert!(crate::win::has_font_family("Segoe UI").unwrap());
        assert!(!crate::win::has_font_family("Nonexistent Brindle Font").unwrap());
    }

    #[test]
    fn the_ui_family_is_the_first_installed_of_the_config_list() {
        let installed = names(&["Arial", "Inter", "Segoe UI", "Consolas"]);
        // Matched case-insensitively, in the installed spelling.
        assert_eq!(resolve_ui_family(&names(&["Missing", "arial"]), &installed, loads).as_deref(), Some("Arial"));
        assert_eq!(resolve_ui_family(&names(&["Segoe UI", "Arial"]), &installed, loads).as_deref(), Some("Segoe UI"));
    }

    #[test]
    fn a_ui_list_with_nothing_installed_falls_back_to_the_builtin_list() {
        let installed = names(&["Arial", "Segoe UI"]);
        assert_eq!(resolve_ui_family(&names(&["Nonexistent"]), &installed, loads).as_deref(), Some("Segoe UI"));
        assert_eq!(resolve_ui_family(&names(&["Nonexistent"]), &names(&["Inter", "Segoe UI"]), loads).as_deref(), Some("Inter"));
    }

    #[test]
    fn an_empty_ui_list_takes_the_builtin_list() {
        assert_eq!(resolve_ui_family(&[], &names(&["Cantarell", "Segoe UI"]), loads).as_deref(), Some("Cantarell"));
        assert_eq!(resolve_ui_family(&[], &names(&["Arial"]), loads).as_deref(), Some("Arial"), "no built-in family: a proportional one");
    }

    #[test]
    fn the_terminal_family_falls_back_as_before() {
        let installed = names(&["Cascadia Mono", "Consolas", "Arial"]);
        assert_eq!(resolve_family(&names(&["consolas"]), &installed, loads).as_deref(), Some("Consolas"));
        assert_eq!(resolve_family(&names(&["Nonexistent"]), &installed, loads).as_deref(), Some("Cascadia Mono"));
        assert_eq!(resolve_family(&[], &names(&["Iosevka Mono"]), loads).as_deref(), Some("Iosevka Mono"));
        assert_eq!(first_installed(&names(&["Nonexistent", "cascadia mono"]), &installed).as_deref(), Some("Cascadia Mono"));
        assert_eq!(first_installed(&names(&["Nonexistent"]), &installed), None);
    }

    /// The families of the investigation's machines (OpenSpec change
    /// `start-with-few-fonts`): what each lone family, or none, gives the
    /// chrome and the terminal, where `loads` says which can be loaded.
    #[test]
    fn a_few_fonts_still_give_both_families() {
        let both = |installed: &[&str], can_load: &dyn Fn(&str) -> bool| {
            let config = Config::default();
            let installed = names(installed);
            (resolve_ui_family(&config.ui_font.family, &installed, can_load), resolve_family(&config.font.family, &installed, can_load))
        };
        let some = |family: &str| Some(family.to_string());
        // Nothing installed: nothing to use.
        assert_eq!(both(&[], &loads), (None, None));
        // A lone monospace family serves both.
        assert_eq!(both(&["DejaVu Sans Mono"], &loads), (some("DejaVu Sans Mono"), some("DejaVu Sans Mono")));
        assert_eq!(both(&["Ubuntu Mono"], &loads), (some("Ubuntu Mono"), some("Ubuntu Mono")));
        // A lone proportional family serves both too, in the terminal the
        // one that GPUI's `monospace` used to fall back to.
        assert_eq!(both(&["Lato"], &loads), (some("Lato"), some("Lato")));
        assert_eq!(both(&["Liberation Sans"], &loads), (some("Liberation Sans"), some("Liberation Sans")));
        // The chrome takes a proportional family over a monospace one that
        // sorts first, and the terminal the reverse.
        assert_eq!(both(&["Fira Code", "Lato"], &loads), (some("Lato"), some("Fira Code")));
        assert_eq!(both(&["Courier Prime", "Lato"], &loads), (some("Lato"), some("Courier Prime")));
        // A family that can't be loaded is passed over, an emoji one too.
        let no_emoji = |family: &str| family != "Noto Color Emoji";
        assert_eq!(both(&["Noto Color Emoji"], &no_emoji), (None, None));
        assert_eq!(both(&["Noto Color Emoji", "Lato"], &no_emoji), (some("Lato"), some("Lato")));
        // Where only a symbol family loads, it still serves.
        assert_eq!(both(&["Noto Color Emoji"], &loads), (some("Noto Color Emoji"), some("Noto Color Emoji")));
        // But a symbol family comes after a family that reads as text.
        assert_eq!(both(&["Noto Color Emoji", "Symbols Nerd Font Mono", "Zilla Slab"], &loads), (some("Zilla Slab"), some("Zilla Slab")));
        // GPUI's own names and Windows' vertical variants are no candidates.
        assert_eq!(both(&[".ZedMono", ".SystemUIFont", "@MS Gothic", " "], &loads), (None, None));
    }

    /// The probe's silence is a flag of the probing thread alone: set while
    /// it probes, cleared after it, and cleared by a panic too, and never
    /// seen by another thread, whose panics the hook passes on.
    #[test]
    fn only_the_probing_thread_is_silenced() {
        assert!(!probing_here());
        {
            let _probing = Probing::start();
            assert!(probing_here());
            // Another thread, meanwhile, isn't probing.
            assert!(!thread::spawn(probing_here).join().unwrap());
            // A probe inside a probe leaves the outer one running.
            drop(Probing::start());
            assert!(probing_here());
        }
        assert!(!probing_here());
        let panicked = std::panic::catch_unwind(|| {
            let _probing = Probing::start();
            std::panic::resume_unwind(Box::new("a probe's panic"));
        });
        assert!(panicked.is_err());
        assert!(!probing_here(), "a panic clears it too");
    }

    /// Where nothing of the built-in list is installed, a machine that
    /// worked before gets the family GPUI's own fallback stack gave
    /// `.SystemUIFont` and `monospace` (Helvetica, Segoe UI, Ubuntu, Adwaita
    /// Sans, Cantarell, Noto Sans, DejaVu Sans, Arial, in that order), not
    /// the first family in the alphabet; a family that can't draw Latin text
    /// (the probe refuses it: no glyph `m`) isn't one either way.
    #[test]
    fn gpuis_fallback_stack_comes_before_any_other_family() {
        let installed = names(&["Abyssinica SIL", "Adwaita Sans", "Noto Sans Arabic"]);
        let no_arabic = |family: &str| family != "Noto Sans Arabic";
        assert_eq!(resolve_ui_family(&[], &installed, no_arabic).as_deref(), Some("Adwaita Sans"));
        assert_eq!(resolve_family(&[], &installed, no_arabic).as_deref(), Some("Adwaita Sans"));
        // The stack's order decides among its own families.
        let installed = names(&["Arial", "Adwaita Sans", "Helvetica", "Zilla Slab"]);
        assert_eq!(resolve_ui_family(&[], &installed, loads).as_deref(), Some("Helvetica"));
        assert_eq!(resolve_ui_family(&[], &names(&["Arial", "Adwaita Sans", "Zilla Slab"]), loads).as_deref(), Some("Adwaita Sans"));
        // The families GPUI's own names stand for come before the stack.
        let installed = names(&["Adwaita Sans", "IBM Plex Sans", "Lilex"]);
        assert_eq!(resolve_ui_family(&[], &installed, loads).as_deref(), Some("IBM Plex Sans"));
        assert_eq!(resolve_family(&[], &installed, loads).as_deref(), Some("Lilex"));
        // A monospace family still comes first in the terminal, and the
        // chrome still prefers the stack to it.
        let installed = names(&["Adwaita Sans", "Fira Code"]);
        assert_eq!(resolve_family(&[], &installed, loads).as_deref(), Some("Fira Code"));
        assert_eq!(resolve_ui_family(&[], &installed, loads).as_deref(), Some("Adwaita Sans"));
    }

    /// A configured family that can't be loaded gives way to the next,
    /// then to the fallbacks.
    #[test]
    fn a_configured_family_that_cant_load_is_passed_over() {
        let installed = names(&["Noto Color Emoji", "Cantarell", "DejaVu Sans Mono", "Fira Code"]);
        let no_emoji = |family: &str| family != "Noto Color Emoji";
        assert_eq!(resolve_ui_family(&names(&["Noto Color Emoji"]), &installed, no_emoji).as_deref(), Some("Cantarell"));
        assert_eq!(resolve_family(&names(&["noto color emoji", "Fira Code"]), &installed, no_emoji).as_deref(), Some("Fira Code"));
        assert_eq!(resolve_family(&names(&["Noto Color Emoji"]), &installed, no_emoji).as_deref(), Some("DejaVu Sans Mono"));
    }

    /// Where today's choice loads, it is made with one probe, so a machine
    /// with the usual fonts pays for no more than the family it uses, and
    /// gets the same two.
    #[test]
    fn the_usual_fonts_cost_one_probe_each_and_give_what_they_gave() {
        use std::cell::RefCell;
        let installed = names(&["Cantarell", "DejaVu Sans", "DejaVu Sans Mono", "Fira Code", "Liberation Mono", "Noto Sans"]);
        let asked = RefCell::new(Vec::new());
        let probe = |family: &str| {
            asked.borrow_mut().push(family.to_string());
            true
        };
        assert_eq!(resolve_family(&[], &installed, probe).as_deref(), Some("DejaVu Sans Mono"));
        assert_eq!(asked.take(), ["DejaVu Sans Mono"]);
        assert_eq!(resolve_ui_family(&[], &installed, probe).as_deref(), Some("Cantarell"));
        assert_eq!(asked.take(), ["Cantarell"]);
        assert_eq!(resolve_family(&names(&["fira code"]), &installed, probe).as_deref(), Some("Fira Code"));
        assert_eq!(asked.take(), ["Fira Code"]);
        // A family named "mono" still wins over another monospace one.
        let installed = names(&["Courier Prime", "JetBrains Mono", "Lato"]);
        assert_eq!(resolve_family(&[], &installed, loads).as_deref(), Some("JetBrains Mono"));
        // Each family is tried once, though several lists name it.
        let installed = names(&["DejaVu Sans", "DejaVu Sans Mono"]);
        let never = |family: &str| {
            asked.borrow_mut().push(family.to_string());
            false
        };
        assert_eq!(resolve_family(&[], &installed, never), None);
        assert_eq!(asked.take(), ["DejaVu Sans Mono", "DejaVu Sans"]);
    }

    /// No installed family that loads is a refusal with the one line, and
    /// the fonts a machine has are enough to start.
    #[test]
    fn settings_start_with_one_usable_font_and_are_refused_with_none() {
        let try_new = |installed: &[&str], can_load: &dyn Fn(&str) -> bool| {
            Settings::try_new(Config::default(), ConfigReport::default(), names(installed), can_load, Settings::unused_config_path())
        };
        let settings = try_new(&["DejaVu Sans Mono"], &loads).unwrap();
        assert_eq!((settings.font().family.as_ref(), settings.ui_font_family().as_ref()), ("DejaVu Sans Mono", "DejaVu Sans Mono"));
        assert_eq!(try_new(&[], &loads).err(), Some(NoUsableFonts));
        assert_eq!(try_new(&["Noto Color Emoji"], &|_| false).err(), Some(NoUsableFonts));

        let line = NoUsableFonts.to_string();
        assert!(!line.contains('\n'), "{line}");
        for package in ["fonts-dejavu-core", "dejavu-sans-fonts", "ttf-dejavu"] {
            assert!(line.contains(package), "{package} in {line}");
        }
    }

    /// A previewed family that can't be loaded is resolved as a config
    /// naming it would be, to the next family that loads, instead of
    /// naming a family GPUI would panic on.
    #[test]
    fn a_previewed_family_that_cant_load_gives_way_to_one_that_does() {
        let installed = ["DejaVu Sans Mono", "Lato", "Noto Color Emoji"];
        let mut settings =
            Settings::new(Config::default(), ConfigReport::default(), names(&installed), Settings::unused_config_path());
        let (font, ui) = (settings.font(), settings.ui_font_family());
        let no_emoji = |family: &str| family != "Noto Color Emoji";
        settings.set_font_preview(
            Some(FontPreview {
                terminal_family: Some(FamilyChoice::Family("Noto Color Emoji".into())),
                ui_family: Some(FamilyChoice::Family("Noto Color Emoji".into())),
                ..Default::default()
            }),
            no_emoji,
        );
        // The preview is there, and the fonts in it are the ones the
        // config's own resolution gives.
        assert!(settings.font_preview().is_some());
        assert_eq!(settings.ui_font_family(), ui);
        assert_eq!(settings.font().family.as_ref(), "DejaVu Sans Mono", "the next family that loads");
        assert_eq!(settings.font().fallbacks, font.fallbacks);
        settings.set_font_preview(
            Some(FontPreview { ui_family: Some(FamilyChoice::Family("Lato".into())), ..Default::default() }),
            no_emoji,
        );
        assert_eq!(settings.ui_font_family().as_ref(), "Lato");
    }

    /// The shape of GPUI's Linux text system, which a test gives a set of
    /// families: a name is matched only against them, with no generic names
    /// and no `.SystemUIFont`, and a family that `cant_be_primary` lists
    /// (an emoji font, which has no `m`) is installed but fails to load.
    #[cfg(not(windows))]
    struct FewFonts {
        installed: Vec<&'static str>,
        cant_be_primary: Vec<&'static str>,
    }

    #[cfg(not(windows))]
    impl gpui::PlatformTextSystem for FewFonts {
        fn add_fonts(&self, _: Vec<std::borrow::Cow<'static, [u8]>>) -> anyhow::Result<()> {
            Ok(())
        }
        fn all_font_names(&self) -> Vec<String> {
            self.installed.iter().map(|family| family.to_string()).collect()
        }
        fn font_id(&self, font: &Font) -> anyhow::Result<gpui::FontId> {
            let family = font.family.as_ref();
            match self.installed.iter().position(|have| *have == family) {
                Some(index) if !self.cant_be_primary.contains(&family) => Ok(gpui::FontId(index)),
                Some(_) => anyhow::bail!("{family} has no glyph for m"),
                None => anyhow::bail!("no family named {family}"),
            }
        }
        fn font_metrics(&self, _: gpui::FontId) -> gpui::FontMetrics {
            unreachable!("a family is resolved, never measured")
        }
        fn typographic_bounds(&self, _: gpui::FontId, _: gpui::GlyphId) -> anyhow::Result<gpui::Bounds<f32>> {
            unreachable!("a family is resolved, never measured")
        }
        fn advance(&self, _: gpui::FontId, _: gpui::GlyphId) -> anyhow::Result<gpui::Size<f32>> {
            unreachable!("a family is resolved, never measured")
        }
        fn glyph_for_char(&self, _: gpui::FontId, _: char) -> Option<gpui::GlyphId> {
            unreachable!("a family is resolved, never measured")
        }
        fn glyph_raster_bounds(&self, _: &gpui::RenderGlyphParams) -> anyhow::Result<gpui::Bounds<gpui::DevicePixels>> {
            unreachable!("a family is resolved, never drawn")
        }
        fn rasterize_glyph(
            &self,
            _: &gpui::RenderGlyphParams,
            _: gpui::Bounds<gpui::DevicePixels>,
        ) -> anyhow::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
            unreachable!("a family is resolved, never drawn")
        }
        fn layout_line(&self, _: &str, _: Pixels, _: &[gpui::FontRun]) -> gpui::LineLayout {
            unreachable!("a family is resolved, never laid out")
        }
        fn recommended_rendering_mode(&self, _: gpui::FontId, _: Pixels) -> gpui::TextRenderingMode {
            gpui::TextRenderingMode::PlatformDefault
        }
    }

    /// With each set of few fonts of the investigation behind a real GPUI
    /// `TextSystem`, the families Brindle picks resolve to themselves, and
    /// GPUI's `resolve_font` doesn't panic, where the families it used to
    /// pick (`.SystemUIFont`, `monospace`) do. With no family that loads, no
    /// start is made.
    #[cfg(not(windows))]
    #[test]
    fn the_families_picked_from_few_fonts_resolve_where_the_old_ones_panicked() {
        let machines: [(&[&'static str], &[&'static str]); 6] = [
            (&["DejaVu Sans Mono"], &[]),
            (&["Lato"], &[]),
            (&["Liberation Sans"], &[]),
            (&["Ubuntu Mono"], &[]),
            (&["Noto Color Emoji", "Lato"], &["Noto Color Emoji"]),
            (&["Liberation Mono", "Liberation Sans"], &[]),
        ];
        for (installed, cant_be_primary) in machines {
            let fake = FewFonts { installed: installed.to_vec(), cant_be_primary: cant_be_primary.to_vec() };
            let text_system = gpui::TextSystem::new(std::sync::Arc::new(fake));
            let probe = |family: &str| platform_has_family(&text_system, family);
            let settings = Settings::try_new(
                Config::default(),
                ConfigReport::default(),
                text_system.all_font_names(),
                probe,
                Settings::unused_config_path(),
            )
            .unwrap_or_else(|why| panic!("{installed:?}: {why}"));
            for font in [settings.font(), gpui::font(settings.ui_font_family())] {
                let id = text_system.resolve_font(&font);
                let resolved = text_system.get_font_for_id(id).map(|font| font.family);
                assert_eq!(resolved, Some(font.family.clone()), "{installed:?}: {:?} resolved to another family", font.family);
            }
            if installed.len() == 1 {
                // The old last resorts name families GPUI can't load, and
                // its fallback stack has none of these either.
                for old in [".SystemUIFont", "monospace"] {
                    let resolve = std::panic::AssertUnwindSafe(|| text_system.resolve_font(&gpui::font(old)));
                    assert!(std::panic::catch_unwind(resolve).is_err(), "{installed:?}: {old} resolved");
                }
            }
        }

        let none = FewFonts { installed: vec!["Noto Color Emoji"], cant_be_primary: vec!["Noto Color Emoji"] };
        let text_system = gpui::TextSystem::new(std::sync::Arc::new(none));
        let refused = Settings::try_new(
            Config::default(),
            ConfigReport::default(),
            text_system.all_font_names(),
            |family| platform_has_family(&text_system, family),
            Settings::unused_config_path(),
        );
        assert_eq!(refused.err(), Some(NoUsableFonts));
    }

    /// Runs `check` inside a GPUI app that opens no window and needs no
    /// display, with the platform's own text system: Linux's headless app
    /// has one, and Windows' doesn't (gpui 0.3.0 gives it a no-op one), so
    /// there the windowed platform runs, never opening a window. The event
    /// loop doesn't return on `quit`, so the app lives on its own thread,
    /// leaked once the verdict is in.
    fn in_headless_app(check: impl FnOnce(&mut App) + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            #[cfg(windows)]
            let app = gpui_platform::application();
            #[cfg(not(windows))]
            let app = gpui_platform::headless();
            app.run(move |cx: &mut App| {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(cx)));
                tx.send(outcome.map_err(|e| {
                    e.downcast_ref::<String>()
                        .cloned()
                        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default()
                }))
                .ok();
            });
        });
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(())) => {}
            Ok(Err(message)) => panic!("{message}"),
            Err(_) => panic!("the headless app never ran the check"),
        }
    }

    /// A preview re-themes the components, and cancelling it (applying the
    /// config's theme again) brings back the tokens from before.
    #[test]
    fn cancelling_a_preview_restores_the_tokens() {
        in_headless_app(|cx| {
            let config = Config::default();
            let config_theme = config.theme(None);
            cx.set_global(Settings::from_platform(config, ConfigReport::default(), Settings::unused_config_path(), cx).unwrap());

            Settings::apply_ui_theme(cx);
            let before = cx.ui_theme();
            assert_eq!(before, config_theme.ui_tokens());

            let preview = builtin_theme("brindle-light").unwrap();
            assert_ne!(preview, config_theme);
            assert_eq!(*Settings::chrome_theme(cx), config_theme);
            Settings::set_ui_theme(&preview, cx);
            assert_eq!(cx.ui_theme(), preview.ui_tokens());
            assert_ne!(cx.ui_theme(), before);
            // Chrome's status colours follow the preview too.
            assert_eq!(*Settings::chrome_theme(cx), preview);

            Settings::apply_ui_theme(cx);
            assert_eq!(cx.ui_theme(), before);
            assert_eq!(*Settings::chrome_theme(cx), config_theme);
        });
    }

    /// `ui-font-config`: in a headless app, whose text system is the
    /// platform's own (its installed families), the chrome's family with
    /// no `[ui_font]` is the built-in list's first installed family (Segoe
    /// UI on Windows), and so it is with a list naming only a missing
    /// family; a missing family then an installed one (the terminal's,
    /// else another the platform lists) gives that one, and the terminal
    /// font is unchanged. What the dump's
    /// `--- fonts` line prints is these two families.
    #[test]
    fn the_ui_family_resolves_against_the_platforms_installed_families() {
        const MISSING: &str = "Nonexistent Brindle Font";
        in_headless_app(|cx| {
            let settings = |toml: &str, cx: &App| {
                let config = Config::parse(toml).expect("the test config").config;
                Settings::from_platform(config, ConfigReport::default(), Settings::unused_config_path(), cx).unwrap()
            };
            let installed = installed_families(cx);
            let default = settings("", cx);
            let (builtin, terminal) = (default.ui_font_family().to_string(), default.font().family.to_string());
            let first_builtin = BUILTIN_UI_FAMILIES.iter().find(|family| installed.iter().any(|have| have == *family));
            match first_builtin {
                Some(family) => assert_eq!(builtin, *family, "no [ui_font]; installed {installed:?}"),
                None => assert!(installed.contains(&builtin), "no built-in family: an installed one, not {builtin:?}; installed {installed:?}"),
            }
            if cfg!(windows) {
                assert!(builtin.starts_with("Segoe UI"), "no [ui_font] on Windows: {builtin:?}");
            }

            let missing = settings(&format!("[ui_font]\nfamily = [{MISSING:?}]\n"), cx);
            assert_eq!(missing.ui_font_family().to_string(), builtin, "a list of only a missing family");

            // The terminal's family where it is installed and isn't the
            // built-in UI one, else any other family the platform lists:
            // every platform lists more than one, so this always runs.
            let other = if terminal != builtin && installed.contains(&terminal) {
                terminal.clone()
            } else {
                installed
                    .iter()
                    .find(|family| **family != builtin)
                    .cloned()
                    .unwrap_or_else(|| panic!("the platform lists no family but the built-in UI one: {installed:?}"))
            };
            let listed = settings(&format!("[ui_font]\nfamily = [{MISSING:?}, {other:?}]\n"), cx);
            assert_eq!(listed.ui_font_family().to_string(), other, "a missing family, then {other:?}");
            assert_eq!(listed.font().family.to_string(), terminal, "the terminal font changed");
        });
    }

    /// A font preview is read before the config, a profile's size still
    /// wins over its size, and clearing it brings back the config's fonts.
    #[test]
    fn a_font_preview_overrides_the_config_until_cleared() {
        let mut settings =
            Settings::new(
                Config::default(),
                ConfigReport::default(),
                names(&["Cascadia Mono", "Consolas", "Arial", "Segoe UI"]),
                Settings::unused_config_path(),
            );
        let (font, ui) = (settings.font(), settings.ui_font_family());
        // The config's lists, resolved against the installed families.
        assert_eq!(font.family.as_ref(), "Cascadia Mono");
        assert_eq!(ui.as_ref(), "Segoe UI");
        settings.set_font_preview(Some(FontPreview {
            terminal_family: Some(FamilyChoice::Family("Consolas".into())),
            size: Some(20.0),
            line_height: Some(1.5),
            ui_family: Some(FamilyChoice::Family("Arial".into())),
        }), loads);
        assert_eq!(settings.font().family.as_ref(), "Consolas");
        assert_eq!(settings.font_size(None), px(20.0));
        assert_eq!(settings.font_size(Some(11.0)), px(11.0));
        assert_eq!(settings.line_height(), 1.5);
        assert_eq!(settings.ui_font_family().as_ref(), "Arial");
        assert!(settings.font_preview().is_some());

        // Only what the preview changes is overridden.
        settings.set_font_preview(Some(FontPreview { size: Some(18.0), ..Default::default() }), loads);
        assert_eq!(settings.font(), font);
        assert_eq!(settings.ui_font_family(), ui);
        assert_eq!(settings.line_height(), 1.25);
        settings.set_font_preview(Some(FontPreview {
            ui_family: Some(FamilyChoice::Default),
            ..Default::default()
        }), loads);
        assert_eq!(settings.ui_font_family().as_ref(), "Segoe UI");

        settings.set_font_preview(None, loads);
        assert_eq!(settings.font(), font);
        assert_eq!(settings.font_size(None), px(14.0));
        assert_eq!(settings.ui_font_family(), ui);
        // A preview that changes nothing is none.
        settings.set_font_preview(Some(FontPreview::default()), loads);
        assert!(settings.font_preview().is_none());
    }

    /// A terminal's size, its profile's or the config's plus the zoom,
    /// stays within 5 to 96 pixels.
    #[test]
    fn font_sizes_are_clamped_to_5_to_96() {
        let mut settings = Settings::new(Config::default(), ConfigReport::default(), names(&["DejaVu Sans Mono"]), Settings::unused_config_path());
        assert_eq!(settings.font_size(Some(1.0)), px(5.0));
        assert_eq!(settings.font_size(Some(200.0)), px(96.0));
        assert_eq!(settings.font_size(Some(12.0)), px(12.0));

        settings.zoom = 10.0;
        assert_eq!(settings.font_size(Some(1.0)), px(11.0));
        assert_eq!(settings.font_size(Some(90.0)), px(96.0));
        assert_eq!(settings.font_size(None), px(24.0));
        settings.zoom = -20.0;
        assert_eq!(settings.font_size(Some(12.0)), px(5.0));
        assert_eq!(settings.font_size(Some(200.0)), px(96.0));
    }

    /// ctrl-+ and ctrl-- step the zoom a point, kept within −10 to 60
    /// (`Workspace::change_font_size` before this function); ctrl-0 resets.
    #[test]
    fn the_zoom_steps_within_its_bounds_and_resets() {
        let before = |zoom: f32, delta: Option<f32>| match delta {
            Some(d) => (zoom + d).clamp(-10.0, 60.0),
            None => 0.0,
        };
        for zoom in [-10.0, -9.0, 0.0, 3.0, 59.0, 60.0] {
            for (change, delta) in [(Zoom::By(1.0), Some(1.0)), (Zoom::By(-1.0), Some(-1.0)), (Zoom::Reset, None)] {
                assert_eq!(Settings::zoomed(zoom, change), before(zoom, delta), "{zoom} {change:?}");
            }
        }
        assert_eq!(Settings::zoomed(0.0, Zoom::By(1.0)), 1.0);
        assert_eq!(Settings::zoomed(60.0, Zoom::By(1.0)), 60.0, "the top");
        assert_eq!(Settings::zoomed(-10.0, Zoom::By(-1.0)), -10.0, "the bottom");
        assert_eq!(Settings::zoomed(-3.0, Zoom::Reset), 0.0);
    }
}
