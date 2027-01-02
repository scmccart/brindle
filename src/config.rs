//! User configuration: fonts, themes, profiles and keybindings.
//!
//! Loaded from `$XDG_CONFIG_HOME/brindle/config.toml`. A commented default
//! file is written on first launch.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use brindle_remote_protocol::client::RulesForm;
use serde::Deserialize;

use crate::permission_rules::{self, Named, RuleList, Warned, line_of};
use crate::secrets::names::{GlobalProblem, GlobalSecret, MapProblem, SecretMap, Written};
use crate::theme::{Theme, builtin_theme};

pub const DEFAULT_CONFIG: &str = include_str!("../assets/default-config.toml");

/// Something Brindle used in place of what the config file says, or ignored
/// in it, though the file is otherwise valid. The window's config line lists
/// each one, with what was used instead, until the file is fixed
/// (`railway R10`).
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigFinding {
    /// A theme name that is neither built in nor under `[themes]`: the
    /// default theme is used. `profile` is the profile that names it, or
    /// `None` for the global `theme`.
    UnknownTheme { name: String, profile: Option<String> },
    /// A value outside its range, clamped to `used`.
    Clamped { key: &'static str, given: f32, used: f32 },
    /// A removed key the file still sets, which is ignored. `hint` says what
    /// to do instead.
    Removed { key: String, profile: Option<String>, hint: Option<&'static str> },
    /// The default file couldn't be written where the config belongs.
    DefaultNotWritten { path: PathBuf, error: String },
    /// A keybinding to a name that is no action: ignored.
    UnknownAction { keys: String, action: String },
    /// A keybinding whose keys can't be parsed: ignored.
    InvalidKeys { keys: String, error: String },
    /// A key only an agent profile takes, set on a terminal profile
    /// `profile`: ignored (OpenSpec change `agents-option-defaults`).
    AgentOnly { key: &'static str, profile: String },
    /// An agent profile's `billing` that is none of `auto`, `subscription`
    /// and `api`: read as `auto` (OpenSpec change `agents-billing-plan`).
    /// `value` is the value as written, cut short.
    InvalidBilling { profile: String, value: String },
    /// A profile with an inline `remote = { … }` table, which is no longer
    /// read: the profile's launches are refused (`RemoteProblem::InlineTable`).
    InlineRemote { profile: String },
    /// A profile naming a remote that no `[remotes.<name>]` defines: its
    /// launches are refused (`RemoteProblem::Unknown`).
    UnknownRemote { name: String, profile: String },
    /// A `[remotes.<name>]` `cwd` that is neither absolute nor `~`-led: it
    /// reads as absent, so its zones start in the home directory
    /// (`remotes-default-directory`).
    RemoteCwd { remote: String, value: String },
    /// A permission rule, or a list of them, that can't be used: while there
    /// is one, no rule allows anything (OpenSpec change
    /// `agents-permission-rules`, decision 2). `profile` has the list, or
    /// `None` for `[[agent.rules]]`; `rule` is its number and name, `None`
    /// for the list; `line` is where it is in the file.
    PermissionRule { profile: Option<String>, rule: Option<(u32, Option<String>)>, line: usize, why: String },
    /// Several agent profiles, `count` of them, are called `name`, and one of
    /// them has permission rules. A session knows its profile by the name
    /// alone, so no rule allows anything in theirs.
    SharedRules { name: String, count: usize },
}

impl fmt::Display for ConfigFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTheme { name, profile } => {
                write!(f, "unknown theme {name:?}")?;
                if let Some(profile) = profile {
                    write!(f, " (profile {profile})")?;
                }
                write!(f, ", using {DEFAULT_THEME}")
            }
            Self::Clamped { key, given, used } => write!(f, "{key} {given} is out of range, using {used}"),
            Self::Removed { key, profile, hint } => {
                if let Some(profile) = profile {
                    write!(f, "profile {profile:?}: ")?;
                }
                write!(f, "{key} is ignored")?;
                match hint {
                    Some(hint) => write!(f, ": {hint}"),
                    None => Ok(()),
                }
            }
            Self::DefaultNotWritten { path, error } => {
                write!(f, "the default config could not be written to {}: {error}", path.display())
            }
            Self::UnknownAction { keys, action } => {
                write!(f, "keybinding {keys:?} names an unknown action {action:?}, ignored")
            }
            Self::InvalidKeys { keys, error } => write!(f, "keybinding {keys:?} is invalid ({error}), ignored"),
            Self::AgentOnly { key, profile } => {
                write!(f, "profile {profile:?}: {key} is ignored: only an agent profile takes it")
            }
            Self::InvalidBilling { profile, value } => {
                write!(f, "profile {profile:?}: billing {value} must be `auto`, `subscription` or `api`, using `auto`")
            }
            Self::InlineRemote { profile } => write!(
                f,
                "profile {profile:?}: an inline remote table is no longer read; move its keys under `[remotes.<name>]` and set `remote = \"<name>\"`; its tabs won't open until then"
            ),
            Self::UnknownRemote { name, profile } => {
                write!(f, "profile {profile:?}: remote {name:?} isn't defined under `[remotes]`; its tabs won't open")
            }
            Self::RemoteCwd { remote, value } => {
                write!(f, "remote `{remote}`: cwd `{value}` must start with `/` or `~`; using `~`")
            }
            Self::PermissionRule { profile, rule, line, why } => {
                match profile {
                    Some(profile) => write!(f, "profile {profile:?}: ")?,
                    None => write!(f, "agent.rules: ")?,
                }
                match rule {
                    Some((number, Some(name))) => write!(f, "permission rule {number} {name:?}")?,
                    Some((number, None)) => write!(f, "permission rule {number}")?,
                    None => write!(f, "the permission rules")?,
                }
                write!(f, " (line {line}) can't be used: {why}; no rule allows anything until it is fixed")
            }
            Self::SharedRules { name, count } => write!(
                f,
                "{count} agent profiles are named {name:?}, so nobody can say whose permission rules a session has; none allows anything until each has its own name"
            ),
        }
    }
}

/// The theme an unknown name falls back to.
const DEFAULT_THEME: &str = "brindle-dark";

/// What the lists show for a profile whose `remote` is an inline table.
pub const INLINE_REMOTE_TEXT: &str = "inline table (not read)";

/// A parsed config and what was used in place of the file's own values.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub config: Config,
    pub findings: Vec<ConfigFinding>,
    /// What a permission rule may do that its writer didn't mean (OpenSpec
    /// change `agents-permission-rules`, decision 6).
    pub rule_warnings: Vec<Warned>,
}

/// What loading the config left to say: the error that made the defaults
/// apply, and the findings of a file that did load (or of the defaults).
#[derive(Debug, Clone, Default)]
pub struct ConfigReport {
    pub error: Option<String>,
    pub findings: Vec<ConfigFinding>,
    /// Said once, as transient notices: a warning stops nothing
    /// ([`Loaded::rule_warnings`]).
    pub rule_warnings: Vec<Warned>,
}

/// The text of the window's config line, or `None` when there is nothing to
/// say. An error gives the banner's text with the findings after it;
/// otherwise the findings follow `Config: `. `notices` are window notices
/// that aren't about the config (Brindle can't save its session, say), and
/// come last.
pub fn config_line(error: Option<&str>, findings: &[ConfigFinding], notices: &[String]) -> Option<String> {
    let found = findings.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
    let mut line = match (error, found.is_empty()) {
        (Some(error), true) => format!("Config error (using defaults): {error}"),
        (Some(error), false) => format!("Config error (using defaults): {error}; {found}"),
        (None, false) => format!("Config: {found}"),
        (None, true) => String::new(),
    };
    for notice in notices {
        if !line.is_empty() {
            line.push_str("; ");
        }
        line.push_str(notice);
    }
    (!line.is_empty()).then_some(line)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Name of the profile used for new tabs and windows.
    pub default_profile: Option<String>,
    pub font: FontConfig,
    /// The window chrome's font (tab strip, menus, dialogs).
    pub ui_font: UiFontConfig,
    /// Name of the default theme (built-in or defined under `[themes]`).
    pub theme: String,
    pub scrollback_lines: usize,
    /// Pixels of padding between the window edge and the terminal grid.
    pub padding: f32,
    pub cursor: CursorConfig,
    /// Copy selected text to the clipboard as soon as a selection is made.
    pub copy_on_select: bool,
    /// What a right-click does in a terminal.
    pub right_click: RightClick,
    /// Allow programs to read the clipboard via OSC 52 (writing is always allowed).
    pub osc52_paste: bool,
    /// The removed `restore_session` key, still accepted so old configs
    /// load: restoring is always on now. Parsing reports that it's ignored.
    #[serde(rename = "restore_session")]
    removed_restore_session: Option<serde::de::IgnoredAny>,
    /// Draw a red bar beside prompts whose command failed (needs shell
    /// integration; see `shell-integration/`).
    pub mark_failed_commands: bool,
    /// The removed `tmux_session_end` key, still accepted (whatever its
    /// value) so old configs load. Parsing reports that it's ignored.
    #[serde(rename = "tmux_session_end")]
    removed_tmux_session_end: Option<toml::Value>,
    /// Desktop notifications from bells, OSC 9/777, kitty's OSC 99 and
    /// program status records.
    pub notifications: NotificationConfig,
    /// Agent zones' settings (OpenSpec change `agents-tool-content`).
    pub agent: AgentConfig,
    /// This machine's terminal server (OpenSpec change
    /// `server-tray-indicator`).
    pub server: ServerConfig,
    pub profiles: Vec<Profile>,
    /// `[remotes.<name>]`: the remotes profiles name with `remote = "<name>"`.
    pub remotes: BTreeMap<RemoteName, Remote>,
    /// `global_secrets`: secrets every program gets under their own names
    /// (OpenSpec change `secrets-editors-and-global-switch`), under a
    /// remote's and a profile's mappings.
    pub global_secrets: GlobalSecrets,
    /// The removed top-level `[secrets]` table (global `VAR = "secret"`
    /// mappings), still accepted whatever it holds so the rest of the config
    /// loads. Parsing reports that it's ignored.
    #[serde(rename = "secrets")]
    removed_secrets: Option<serde::de::IgnoredAny>,
    pub themes: BTreeMap<String, Theme>,
    /// Extra keybindings: `"ctrl-shift-x" = "action_name"`.
    pub keybindings: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_profile: None,
            font: FontConfig::default(),
            ui_font: UiFontConfig::default(),
            theme: "brindle-dark".into(),
            scrollback_lines: 10_000,
            padding: 6.0,
            cursor: CursorConfig::default(),
            copy_on_select: false,
            right_click: RightClick::Nothing,
            osc52_paste: false,
            removed_restore_session: None,
            mark_failed_commands: true,
            removed_tmux_session_end: None,
            notifications: NotificationConfig::default(),
            agent: AgentConfig::default(),
            server: ServerConfig::default(),
            profiles: Vec::new(),
            remotes: BTreeMap::new(),
            global_secrets: GlobalSecrets::default(),
            removed_secrets: None,
            themes: BTreeMap::new(),
            keybindings: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct FontConfig {
    /// Font families in order of preference; the first one installed is used.
    pub family: Vec<String>,
    pub size: f32,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: vec![
                "JetBrains Mono".into(),
                "FiraCode Nerd Font Mono".into(),
                "Hack Nerd Font Mono".into(),
                "DejaVu Sans Mono".into(),
                "Liberation Mono".into(),
                "Noto Sans Mono".into(),
                "Ubuntu Mono".into(),
                "Cascadia Mono".into(),
                "Consolas".into(),
            ],
            size: 14.0,
            line_height: 1.25,
        }
    }
}

/// `[ui_font]`: the chrome's font. Only a family list, like `[font]`'s: the
/// first installed family wins, and an empty list (the default) leaves the
/// choice to Brindle's built-in list (`settings::resolve_ui_family`). It has
/// no size: the chrome's sizes are shadcn's, in rems.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct UiFontConfig {
    /// Font families in order of preference; the first one installed is used.
    pub family: Vec<String>,
}

/// What a right press does in a terminal when the program isn't using the
/// mouse (or shift is held).
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
pub enum RightClick {
    /// Nothing: the default.
    #[default]
    #[serde(rename = "none")]
    Nothing,
    /// Clear any selection and paste the clipboard; with no text on the
    /// clipboard, nothing is pasted and the selection stays.
    #[serde(rename = "paste")]
    Paste,
}

impl RightClick {
    /// `right_click`'s value for it, as the config file spells it.
    pub fn word(self) -> &'static str {
        match self {
            RightClick::Nothing => "none",
            RightClick::Paste => "paste",
        }
    }

    /// The value `word` names, read as a load reads `right_click`, or
    /// `None` for a word it refuses.
    pub fn from_word(word: &str) -> Option<Self> {
        use serde::de::IntoDeserializer as _;
        let word: serde::de::value::StrDeserializer<'_, serde::de::value::Error> = word.into_deserializer();
        Self::deserialize(word).ok()
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CursorShapeConfig {
    #[default]
    Block,
    Beam,
    Underline,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CursorConfig {
    pub shape: CursorShapeConfig,
    pub blink: bool,
}

impl Default for CursorConfig {
    fn default() -> Self {
        Self { shape: CursorShapeConfig::Block, blink: true }
    }
}

/// When a notification is shown for a tab.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NotifyWhen {
    /// Only when the tab isn't in front of the user: it is a background
    /// tab, or its window isn't focused.
    #[default]
    Unfocused,
    /// Also for the tab the user is looking at.
    Always,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct NotificationConfig {
    /// A bell (BEL) raises a notification.
    pub bell: bool,
    /// `OSC 9 ; message`.
    pub osc9: bool,
    /// `OSC 777 ; notify ; title ; body`.
    pub osc777: bool,
    /// kitty's `OSC 99`: notifications, their updates and closes, and the
    /// replies to its queries (off, Brindle answers none of them).
    pub osc99: bool,
    /// A program status record (OSC 7501) that becomes blocked, done or
    /// error.
    pub osc7501: bool,
    /// An agent zone whose status becomes blocked, done or error.
    pub agent: bool,
    pub when: NotifyWhen,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            bell: true,
            osc9: true,
            osc777: true,
            osc99: true,
            osc7501: true,
            agent: true,
            when: NotifyWhen::Unfocused,
        }
    }
}

/// Whether an agent zone's plan is open on its own (`[agent]`'s
/// `plan_details`, OpenSpec change `agents-plans` decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Open,
    Closed,
}

impl Shown {
    /// The value `key` holds, or an error naming the key and both values
    /// (the config line's text for a bad one: TOML's own names neither).
    fn read<'de, D: serde::Deserializer<'de>>(key: &str, deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        match value.as_str() {
            Some("open") => Ok(Self::Open),
            Some("closed") => Ok(Self::Closed),
            Some(_) | None => Err(serde::de::Error::custom(format!(
                "agent.{key} is `open` or `closed`, not {value}"
            ))),
        }
    }
}

/// How much of Brindle's own notices an agent zone's conversation draws
/// (`[agent]`'s `transcript`, OpenSpec change `agents-transcript-verbosity`):
/// `Verbose` every notice, `Normal` all but the server's bookkeeping,
/// `Quiet` only warnings and errors about the conversation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Transcript {
    Quiet,
    #[default]
    Normal,
    Verbose,
}

impl Transcript {
    fn read<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        match value.as_str() {
            Some("quiet") => Ok(Self::Quiet),
            Some("normal") => Ok(Self::Normal),
            Some("verbose") => Ok(Self::Verbose),
            Some(_) | None => Err(serde::de::Error::custom(format!(
                "agent.transcript is `quiet`, `normal` or `verbose`, not {value}"
            ))),
        }
    }
}

fn transcript<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Transcript, D::Error> {
    Transcript::read(deserializer)
}

/// How an agent profile's agent is paid for: its `billing` key (OpenSpec
/// change `agents-billing-plan`, decision 2). With `auto` the agent's own
/// report of its login decides, and Brindle never reads environment
/// variables or credential files to guess.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProfileBilling {
    #[default]
    Auto,
    /// Under a subscription, whatever the agent reports.
    Subscription,
    /// Billed per use, whatever the agent reports.
    Api,
}

impl ProfileBilling {
    /// The `billing` key that says this: none for [`ProfileBilling::Auto`].
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Subscription => Some("subscription"),
            Self::Api => Some("api"),
        }
    }
}

/// A `billing` key as the file wrote it: one of the three values, or what
/// it said in place of one, which loading reports and reads as `auto`
/// rather than refusing the file (`railway R10`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BillingKey {
    Valid(ProfileBilling),
    /// The value as TOML text, cut to [`MAX_INVALID_BILLING`] characters.
    Invalid(String),
}

/// How much of a wrong `billing` value a finding quotes.
const MAX_INVALID_BILLING: usize = 40;

impl<'de> Deserialize<'de> for BillingKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("auto") => Self::Valid(ProfileBilling::Auto),
            Some("subscription") => Self::Valid(ProfileBilling::Subscription),
            Some("api") => Self::Valid(ProfileBilling::Api),
            Some(_) | None => {
                let text = value.to_string();
                match text.char_indices().nth(MAX_INVALID_BILLING) {
                    Some((end, _)) => Self::Invalid(format!("{}…", &text[..end])),
                    None => Self::Invalid(text),
                }
            }
        })
    }
}

/// Whether agents are asked for a predicted next prompt and agent zones
/// show it (`[agent]`'s `prompt_suggestions`, OpenSpec change
/// `agents-air-extensions` decision 8): each prediction costs the agent one
/// more model request per turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Suggestions {
    #[default]
    On,
    Off,
}

impl Suggestions {
    fn read<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        match value.as_bool() {
            Some(true) => Ok(Self::On),
            Some(false) => Ok(Self::Off),
            None => Err(serde::de::Error::custom(format!("agent.prompt_suggestions is `true` or `false`, not {value}"))),
        }
    }
}

fn prompt_suggestions<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Suggestions>, D::Error> {
    Suggestions::read(deserializer).map(Some)
}

/// A removed key, set to anything: `true`, so parsing names it as ignored.
fn removed<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(deserializer)?;
    Ok(true)
}

fn plan_details<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Shown, D::Error> {
    Shown::read("plan_details", deserializer)
}

/// `[agent]`: agent zones' settings, global to every agent profile.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AgentConfig {
    /// The removed `tool_details` and `tool_details_when_done` keys, still
    /// accepted (whatever their value) so old configs load: a tool call's
    /// detail opens in the zone's sheet (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 5). Parsing reports them.
    #[serde(rename = "tool_details", deserialize_with = "removed")]
    removed_tool_details: bool,
    #[serde(rename = "tool_details_when_done", deserialize_with = "removed")]
    removed_tool_details_when_done: bool,
    /// Whether the agent's plan shows its items, or is one line (OpenSpec
    /// change `agents-plans` decision 6).
    #[serde(deserialize_with = "plan_details")]
    pub plan_details: Shown,
    /// Which of Brindle's own notices the conversation draws.
    #[serde(deserialize_with = "transcript")]
    pub transcript: Transcript,
    /// Whether agents predict the next prompt and zones show it, as
    /// written; `None` when the key is absent, which is on
    /// ([`AgentConfig::suggestions`]). Only a written value reaches Codex's
    /// own switch (`AgentSpawnRequest::suggesting`).
    #[serde(deserialize_with = "prompt_suggestions")]
    pub prompt_suggestions: Option<Suggestions>,
    /// Where a local agent's attached text is kept (OpenSpec change
    /// `agents-prompt-context`, decision 1); `None` is the terminal server's
    /// cache directory. A remote profile's is its remote's
    /// `attachments_dir`, never this.
    pub attachments_dir: Option<String>,
    /// How many days a session's attached text stays after the session
    /// ends: [`ATTACHMENTS_KEEP_DAYS`] by default, clamped to
    /// 0–[`MAX_ATTACHMENTS_KEEP_DAYS`] with a finding.
    pub attachments_keep_days: i64,
    /// The program and leading arguments of each read of an agent zone's
    /// git state (OpenSpec change `agents-git-status`), before the read's
    /// own arguments: `["git"]` by default; `["git", "-c",
    /// "core.fsmonitor=false"]` or a wrapper script change what runs. Sent
    /// with each ask, so the zone's host's terminal server runs it. Only in
    /// the config file (no settings dialog row); a value
    /// [`check_git_command`](brindle_remote_protocol::client::check_git_command)
    /// refuses is a config error.
    #[serde(deserialize_with = "git_command")]
    pub git_command: Vec<String>,
    /// `[[agent.rules]]`: the user's permission rules for every agent profile
    /// (OpenSpec change `agents-permission-rules`). Only in the config file.
    pub rules: RuleList,
}

/// `[agent] git_command`' default: `git`, found on the terminal server's
/// `PATH`.
pub fn default_git_command() -> Vec<String> {
    vec![brindle_remote_protocol::client::DEFAULT_GIT_COMMAND.to_owned()]
}

/// `[agent] git_command`: an array of strings that
/// [`check_git_command`](brindle_remote_protocol::client::check_git_command)
/// takes, or an error naming the key (`railway R10`: the config line says
/// it).
fn git_command<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    let words: Option<Vec<String>> =
        value.as_array().and_then(|items| items.iter().map(|item| item.as_str().map(str::to_owned)).collect());
    let Some(words) = words else {
        return Err(serde::de::Error::custom(format!(
            "agent.git_command is an array of strings, the program first (such as [\"git\", \"-c\", \"core.fsmonitor=false\"]), not {value}"
        )));
    };
    brindle_remote_protocol::client::check_git_command(&words)
        .map_err(|why| serde::de::Error::custom(format!("agent.git_command: {why}")))?;
    Ok(words)
}

/// `[server]`: this machine's terminal server.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// Whether the indicator of background sessions shows (the tray icon,
    /// or Linux's notification fallback; OpenSpec change
    /// `server-tray-indicator`). On by default.
    #[serde(deserialize_with = "server_tray")]
    pub tray: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { tray: true }
    }
}

/// `[server] tray`: a boolean, or an error naming the key.
fn server_tray<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    value
        .as_bool()
        .ok_or_else(|| serde::de::Error::custom(format!("server.tray is `true` or `false`, not {value}")))
}

/// `[agent] attachments_keep_days`' default.
pub const ATTACHMENTS_KEEP_DAYS: i64 = 14;
/// `[agent] attachments_keep_days`' largest value.
pub const MAX_ATTACHMENTS_KEEP_DAYS: i64 = 3650;

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            removed_tool_details: false,
            removed_tool_details_when_done: false,
            plan_details: Shown::Closed,
            transcript: Transcript::Normal,
            prompt_suggestions: None,
            attachments_dir: None,
            attachments_keep_days: ATTACHMENTS_KEEP_DAYS,
            git_command: default_git_command(),
            rules: RuleList::default(),
        }
    }
}

impl AgentConfig {
    /// Whether agents predict the next prompt and zones show it: on unless
    /// `prompt_suggestions = false` is written.
    pub fn suggestions(&self) -> Suggestions {
        self.prompt_suggestions.unwrap_or_default()
    }

    /// The keep time, as normalized (0–3650).
    pub fn keep_days(&self) -> u32 {
        u32::try_from(self.attachments_keep_days.clamp(0, MAX_ATTACHMENTS_KEEP_DAYS)).unwrap_or_default()
    }
}

/// How to reach a remote Linux host or container: the kind's keys. It sits
/// in a [`Remote`], beside the keys that aren't about reaching it
/// (`connect_at_launch`, `attachments_dir`); the remote's name, not these
/// keys, is the endpoint's identity ([`crate::server::Host`]).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Hash)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum RemoteTarget {
    Ssh {
        host: String,
        #[serde(default)]
        user: Option<String>,
        #[serde(default)]
        port: Option<u16>,
        #[serde(default)]
        identity_file: Option<String>,
        #[serde(default)]
        ssh_args: Vec<String>,
    },
    Container {
        #[serde(default = "default_container_engine")]
        engine: String,
        container: String,
        #[serde(default)]
        user: Option<String>,
    },
}

impl RemoteTarget {
    /// The target as the Remotes section and the profile list show it:
    /// `ssh:A8`, `container:devbox`.
    pub fn text(&self) -> String {
        match self {
            Self::Ssh { host, .. } => format!("ssh:{host}"),
            Self::Container { container, .. } => format!("container:{container}"),
        }
    }
}

fn default_container_engine() -> String {
    "docker".into()
}

/// A `[remotes.<name>]` table: how to reach a remote, and what belongs to the
/// remote rather than to a profile.
///
/// `connect_at_launch` (default false) makes Brindle connect to the remote at
/// launch and keep that connection for as long as it runs, whether or not a
/// profile names it. `attachments_dir` is where an agent on the remote keeps
/// attached text. `cwd` is the directory its zones start in when nothing
/// else names one (`~` when absent). None of these is part of how it is
/// reached.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Remote {
    #[serde(flatten)]
    pub target: RemoteTarget,
    #[serde(default)]
    pub connect_at_launch: bool,
    #[serde(default)]
    pub attachments_dir: Option<String>,
    /// As written; read through [`Remote::default_dir`], which leaves out a
    /// value that isn't [`is_remote_dir`].
    #[serde(default)]
    pub cwd: Option<String>,
    /// Variables every program on the remote gets from secrets in the
    /// store on Brindle's machine (OpenSpec change `env-secrets`), over the
    /// `global_secrets` and under a profile's. Not part of how the remote
    /// is reached.
    #[serde(default)]
    pub secrets: SecretsTable,
}

/// Whether `dir` names a directory on a remote host: absolute (`/…`), `~` or
/// `~/…`, the forms that host's server reads. A relative path, a Windows
/// path and `~user` mean nothing there.
pub fn is_remote_dir(dir: &str) -> bool {
    dir.starts_with('/') || dir == "~" || dir.starts_with("~/")
}

impl Remote {
    /// A remote that reaches `target` and has no other key set.
    pub fn new(target: RemoteTarget) -> Self {
        Self { target, connect_at_launch: false, attachments_dir: None, cwd: None, secrets: SecretsTable::default() }
    }

    /// The directory this remote's zones start in when nothing else names
    /// one: its `cwd`, when that is set, non-empty and [`is_remote_dir`];
    /// else none, which is the home directory.
    pub fn default_dir(&self) -> Option<&str> {
        self.cwd.as_deref().filter(|dir| !dir.is_empty() && is_remote_dir(dir))
    }

    /// Whether Brindle connects to the remote at launch and keeps the
    /// connection (`remote-connections`' "Connecting at launch").
    pub fn connects_at_launch(&self) -> bool {
        self.connect_at_launch
    }

    /// Where an agent on this remote keeps attached text (OpenSpec change
    /// `agents-prompt-context`): the remote's `attachments_dir`, else the
    /// remote user's cache directory (`None`).
    pub fn attachments_dir(&self) -> Option<&str> {
        self.attachments_dir.as_deref()
    }
}

/// A `[remotes.<name>]` key: non-empty. It is the identity of a remote
/// endpoint ([`crate::server::Host`]), recorded in the state files.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RemoteName(String);

impl RemoteName {
    /// The name `text` is, or `None` when it is empty.
    pub fn new(text: impl Into<String>) -> Option<Self> {
        let text = text.into();
        (!text.is_empty()).then_some(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RemoteName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for RemoteName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for RemoteName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::new(text).ok_or_else(|| serde::de::Error::custom("a remote's name is not empty"))
    }
}

impl serde::Serialize for RemoteName {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

/// A profile's `remote` key: the name of a `[remotes.<name>]` table. The
/// old inline `remote = { … }` table isn't read; it only records that the
/// profile has one, so the profile can say why it can't run
/// ([`RemoteProblem::InlineTable`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteRef {
    Named(String),
    /// `remote = { … }`: its keys are not parsed.
    Table,
}

impl<'de> Deserialize<'de> for RemoteRef {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Reference;
        impl<'de> serde::de::Visitor<'de> for Reference {
            type Value = RemoteRef;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the name of a remote")
            }
            fn visit_str<E: serde::de::Error>(self, name: &str) -> std::result::Result<RemoteRef, E> {
                Ok(RemoteRef::Named(name.to_owned()))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> std::result::Result<RemoteRef, A::Error> {
                while map.next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?.is_some() {}
                Ok(RemoteRef::Table)
            }
        }
        deserializer.deserialize_any(Reference)
    }
}

/// Why a profile, or a recorded remote name, has no remote to run on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteProblem {
    /// `remote = "gone"`, or a recorded name no remote has.
    Unknown(String),
    /// `remote = { … }` (no longer read).
    InlineTable,
}

impl fmt::Display for RemoteProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(name) => write!(f, "remote `{name}` isn't defined in the config"),
            Self::InlineTable => f.write_str(
                "this profile's inline remote table is no longer read: move it under `[remotes.<name>]` and set `remote = \"<name>\"`",
            ),
        }
    }
}

/// Where a profile runs, resolved against the config's remotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileRemote<'a> {
    Local,
    Remote(&'a RemoteName, &'a Remote),
    /// The profile can't be launched.
    Unusable(RemoteProblem),
}

/// A profile's identity across a reload, where its index may name another
/// profile: profiles have no ids and their names may repeat, so it is the
/// `nth` (from 0) of the profiles named `name`, names matching ignoring case
/// as profile lookups do ([`Config::profile_key`], [`Config::find_profile`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileKey {
    pub name: String,
    pub nth: usize,
}

impl ProfileKey {
    /// The key as [`fmt::Display`] writes it (`1:Shell`), which a menu
    /// item's key carries; `None` for any other text.
    pub fn parse(text: &str) -> Option<Self> {
        let (nth, name) = text.split_once(':')?;
        Some(Self { name: name.to_string(), nth: nth.parse().ok()? })
    }

    /// The key of the `ix`th of `names`, a profile list in order: its name,
    /// and how many names before it match it. `None` past the last.
    pub fn of<'a>(names: impl IntoIterator<Item = &'a str> + Clone, ix: usize) -> Option<Self> {
        let name = names.clone().into_iter().nth(ix)?;
        let nth = names.into_iter().take(ix).filter(|n| n.eq_ignore_ascii_case(name)).count();
        Some(Self { name: name.to_string(), nth })
    }

    /// Where the profile this key names is among `names`: the key's `nth`
    /// of the names matching its own. `None` when there is none.
    pub fn find<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Option<usize> {
        names
            .into_iter()
            .enumerate()
            .filter(|(_, n)| n.eq_ignore_ascii_case(&self.name))
            .nth(self.nth)
            .map(|(ix, _)| ix)
    }
}

impl fmt::Display for ProfileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.nth, self.name)
    }
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    /// What the profile opens (`type`, lowercase; `terminal` when absent).
    /// Read through [`Profile::kind`]; an agent profile always has a
    /// command ([`Config::parse`] refuses one without).
    /// `pub(crate)` only so other modules can still build a profile with
    /// `..Default::default()`; nothing outside this module sets it.
    #[serde(rename = "type")]
    pub(crate) kind: ProfileKind,
    /// The remote the profile runs on: the name of a `[remotes.<name>]`
    /// table, resolved by [`Config::profile_remote`].
    #[serde(default)]
    pub remote: Option<RemoteRef>,
    pub name: String,
    /// Program to run. Defaults to `$SHELL`, then `/bin/sh`; on Windows to
    /// `pwsh.exe` on `PATH`, then `powershell.exe`, then `%COMSPEC%`, then
    /// `cmd.exe`.
    pub command: Option<String>,
    pub args: Vec<String>,
    /// Working directory. `~` is expanded. Defaults to the home directory.
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    /// Variables its programs get from secrets in the store (OpenSpec
    /// change `env-secrets`), over the global and remote scopes; a variable
    /// can't be in both this and `env`.
    pub secrets: SecretsTable,
    /// Theme override for tabs opened with this profile.
    pub theme: Option<String>,
    /// Font size override.
    pub font_size: Option<f32>,
    /// An agent profile's starting option values (OpenSpec change
    /// `agents-option-defaults`): each key names one of the agent's
    /// session options by category, id or name, and each new conversation
    /// starts with its value. Sent in the table's (sorted) order; a
    /// terminal profile's are ignored ([`ConfigFinding::AgentOnly`]).
    pub options: BTreeMap<String, OptionSetting>,
    /// Whether an agent profile's new conversations start with the option
    /// values last chosen in its conversations, over its `options`
    /// (OpenSpec change `agents-option-memory`, decision 4): `false` when
    /// absent; a terminal profile's is ignored
    /// ([`ConfigFinding::AgentOnly`]).
    pub remember_options: bool,
    /// Whether an agent profile's agent is offered the terminal server's
    /// terminal methods (OpenSpec change `agents-client-terminals`): read
    /// through [`Profile::terminals`], `true` when absent; a config error
    /// on a terminal profile.
    #[serde(rename = "terminals")]
    pub(crate) terminals_key: Option<bool>,
    /// Whether an agent profile's zones on one host share one agent process
    /// (OpenSpec change `agents-shared-process`, decision 15): read through
    /// [`Profile::share_process`], `true` when absent; a config error on a
    /// terminal profile.
    #[serde(rename = "share_process")]
    pub(crate) share_process_key: Option<bool>,
    /// Whether an agent profile's agents are given Brindle's MCP server,
    /// which lets them show files in the conversation (OpenSpec change
    /// `agents-mcp-server`, decision 15): read through
    /// [`Profile::brindle_tools`], `true` when absent; a config error on a
    /// terminal profile.
    #[serde(rename = "brindle_tools")]
    pub(crate) brindle_tools_key: Option<bool>,
    /// How an agent profile's agent is paid for (OpenSpec change
    /// `agents-billing-plan`, decision 2): read through
    /// [`Profile::billing`], `auto` when absent. A value that is none of
    /// the three is kept as written for the finding and reads as `auto`
    /// ([`ConfigFinding::InvalidBilling`]); on a terminal profile it is
    /// ignored ([`ConfigFinding::AgentOnly`]).
    #[serde(rename = "billing")]
    pub(crate) billing_key: Option<BillingKey>,
    /// Whether a new zone of the profile asks for its directory first
    /// (`ask_cwd`, OpenSpec change `profiles-ask-directory`, decision 1):
    /// `true` always, `false` never, absent as the profile's kind does.
    pub ask_cwd: AskCwd,
    /// An agent profile's own permission rules, beside `[[agent.rules]]`
    /// (OpenSpec change `agents-permission-rules`). Only in the config file: the
    /// settings dialog leaves them as they are. A terminal profile's are
    /// ignored ([`ConfigFinding::AgentOnly`]).
    pub rules: RuleList,
    /// The removed `tmux`, `tmux_session` and `tmux_args` keys, still
    /// accepted (whatever their values) so old configs load. Parsing reports
    /// that each is ignored.
    #[serde(rename = "tmux")]
    pub(crate) removed_tmux: Option<toml::Value>,
    #[serde(rename = "tmux_session")]
    pub(crate) removed_tmux_session: Option<toml::Value>,
    #[serde(rename = "tmux_args")]
    pub(crate) removed_tmux_args: Option<toml::Value>,
}

/// A value of an agent profile's `options` table: text (a choice's value
/// or name) or `true`/`false` (an on/off option).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionSetting {
    Text(String),
    Flag(bool),
}

impl<'de> Deserialize<'de> for OptionSetting {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Setting;
        impl serde::de::Visitor<'_> for Setting {
            type Value = OptionSetting;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string or true/false")
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> std::result::Result<OptionSetting, E> {
                Ok(OptionSetting::Text(text.to_owned()))
            }
            fn visit_bool<E: serde::de::Error>(self, on: bool) -> std::result::Result<OptionSetting, E> {
                Ok(OptionSetting::Flag(on))
            }
        }
        deserializer.deserialize_any(Setting)
    }
}

impl OptionSetting {
    /// What a settings dialog's text field holds as a setting: exactly
    /// `true` or `false` is a flag, any other text (empty included) text.
    pub(crate) fn from_field(field: &str) -> Self {
        match field {
            "true" => Self::Flag(true),
            "false" => Self::Flag(false),
            text => Self::Text(text.to_owned()),
        }
    }

    /// The text a settings dialog's field shows for the setting.
    pub(crate) fn field_text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Flag(true) => "true".to_owned(),
            Self::Flag(false) => "false".to_owned(),
        }
    }

    /// The wire's form of the value.
    pub fn starting_value(&self) -> brindle_remote_protocol::client::StartingValue {
        use brindle_remote_protocol::client::StartingValue;
        match self {
            Self::Text(text) => StartingValue::Text { text: text.clone() },
            Self::Flag(on) => StartingValue::Flag { on: *on },
        }
    }
}

/// Why an options key or text value can't be sent (the protocol's bounds,
/// which the server enforces too).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionTextProblem {
    /// Over `MAX_STARTING_TEXT` bytes.
    TooLong,
    /// Holds a control character.
    ControlCharacter,
}

/// What is wrong with an options key or text value `text`: its length is
/// checked first. The config's check and the settings dialog's both use it,
/// so they can't disagree.
pub fn option_text_problem(text: &str) -> Option<OptionTextProblem> {
    use brindle_remote_protocol::client::MAX_STARTING_TEXT;
    if text.len() > MAX_STARTING_TEXT {
        Some(OptionTextProblem::TooLong)
    } else if text.chars().any(char::is_control) {
        Some(OptionTextProblem::ControlCharacter)
    } else {
        None
    }
}

/// Why one starting value, key `key` and value `value`, can't be sent: a
/// profile's `options` entry or a `brindle agent -o` value (OpenSpec change
/// `agents-option-flags` decision 3), so both say it the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionEntryProblem {
    /// The key is empty.
    EmptyKey,
    /// The key or a text value is over `MAX_STARTING_TEXT` bytes.
    TooLong,
    /// The key or a text value holds a control character.
    ControlCharacter,
}

impl OptionEntryProblem {
    /// The problem's words, after "has" ("options has an empty key").
    pub fn words(self) -> &'static str {
        match self {
            Self::EmptyKey => "an empty key",
            Self::TooLong => "a key or value over 1 KiB",
            Self::ControlCharacter => "a key or value holding a control character",
        }
    }
}

/// What is wrong with the starting value `key` = `value`: an empty key
/// first, then a key or text value too long, then one holding a control
/// character. `None` when it can be sent.
pub fn check_option_entry(key: &str, value: &OptionSetting) -> Option<OptionEntryProblem> {
    if key.is_empty() {
        return Some(OptionEntryProblem::EmptyKey);
    }
    let text = match value {
        OptionSetting::Text(text) => Some(text.as_str()),
        OptionSetting::Flag(_) => None,
    };
    let problems: Vec<OptionTextProblem> =
        std::iter::once(key).chain(text).filter_map(option_text_problem).collect();
    if problems.contains(&OptionTextProblem::TooLong) {
        Some(OptionEntryProblem::TooLong)
    } else if problems.contains(&OptionTextProblem::ControlCharacter) {
        Some(OptionEntryProblem::ControlCharacter)
    } else {
        None
    }
}

/// A scope's `secrets` table (OpenSpec change `env-secrets`): a remote's or
/// a profile's, mapping variables to secret names. Reading it never fails; a table that isn't mappings keeps the
/// first problem, which [`Config::parse`] turns into a config error naming
/// the scope, so a parsed config's tables are all mappings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretsTable {
    map: SecretMap,
    problem: Option<MapProblem>,
}

impl SecretsTable {
    /// The table's mappings (none while it has a problem, which a parsed
    /// config's never has).
    pub fn map(&self) -> &SecretMap {
        &self.map
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// What isn't mappings in the table as written.
    pub(crate) fn problem(&self) -> Option<&MapProblem> {
        self.problem.as_ref()
    }
}

impl From<SecretMap> for SecretsTable {
    fn from(map: SecretMap) -> Self {
        Self { map, problem: None }
    }
}

impl<'de> Deserialize<'de> for SecretsTable {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        /// One value as written: a string, or what TOML calls its type.
        struct Value(Written);
        impl<'de> Deserialize<'de> for Value {
            #[allow(
                clippy::wildcard_enum_match_arm,
                reason = "foreign enum: toml::Value, of which only a string is a secret's name"
            )]
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
                let written = match toml::Value::deserialize(deserializer)? {
                    toml::Value::String(text) => Written::Text(text),
                    other => Written::Other(other.type_str()),
                };
                Ok(Value(written))
            }
        }
        let written: BTreeMap<String, Value> = BTreeMap::deserialize(deserializer)?;
        let written: BTreeMap<String, Written> = written.into_iter().map(|(var, Value(value))| (var, value)).collect();
        Ok(match SecretMap::parse(&written) {
            Ok(map) => Self { map, problem: None },
            Err(problem) => Self { map: SecretMap::default(), problem: Some(problem) },
        })
    }
}

/// `global_secrets` (OpenSpec change `secrets-editors-and-global-switch`):
/// the secrets every program gets under their own names, in the file's
/// order, a name listed twice once. Reading it never fails; an entry that
/// isn't a global secret keeps the first problem, which [`Config::parse`]
/// turns into a config error naming it, so a parsed config's list holds
/// global secrets only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlobalSecrets {
    list: Vec<GlobalSecret>,
    problem: Option<(String, GlobalProblem)>,
}

impl GlobalSecrets {
    /// The global secrets, in the file's order.
    pub fn list(&self) -> &[GlobalSecret] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether `name` is listed.
    pub fn lists(&self, name: &str) -> bool {
        self.list.iter().any(|global| global.name().as_str() == name)
    }

    /// The list as the start plan's global scope: each secret to the
    /// variable of its own name.
    pub fn map(&self) -> SecretMap {
        SecretMap::of(self.list.iter().map(|global| (global.var().clone(), global.name().clone())))
    }

    /// The first entry as written that isn't a global secret.
    pub(crate) fn problem(&self) -> Option<&(String, GlobalProblem)> {
        self.problem.as_ref()
    }

    /// The names of `list`, which are valid already, as a list.
    #[cfg(test)]
    pub fn of(names: &[&str]) -> Self {
        Self { list: names.iter().map(|name| GlobalSecret::parse(name).unwrap()).collect(), problem: None }
    }
}

impl<'de> Deserialize<'de> for GlobalSecrets {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let written: Vec<toml::Value> = Vec::deserialize(deserializer)?;
        let mut this = Self::default();
        for entry in written {
            let (text, parsed) = match &entry {
                toml::Value::String(text) => (text.clone(), GlobalSecret::parse(text)),
                other @ (toml::Value::Integer(_)
                | toml::Value::Float(_)
                | toml::Value::Boolean(_)
                | toml::Value::Datetime(_)
                | toml::Value::Array(_)
                | toml::Value::Table(_)) => (other.to_string(), Err(GlobalProblem::NotAString { kind: other.type_str() })),
            };
            match parsed {
                Ok(global) if !this.list.contains(&global) => this.list.push(global),
                Ok(_) => {}
                Err(problem) => {
                    this.problem.get_or_insert((text, problem));
                }
            }
        }
        Ok(this)
    }
}

impl Config {
    /// Whether any scope maps a variable to a secret or lists a global one:
    /// the global list, a remote's or a profile's. What says a locked store
    /// holds a Brindle secret when it can't be listed and no flag was saved
    /// (OpenSpec change `secrets-unlock-on-request`, review S5).
    pub fn maps_secrets(&self) -> bool {
        !self.global_secrets.is_empty()
            || self.remotes.values().any(|remote| !remote.secrets.is_empty())
            || self.profiles.iter().any(|profile| !profile.secrets.is_empty())
    }
}

/// The first `secrets` table in `config` that isn't mappings, or a profile
/// variable in both its `env` and its `secrets`, as a config error naming
/// the scope and the variable.
fn secrets_error(config: &Config) -> Option<String> {
    if let Some((entry, problem)) = config.global_secrets.problem() {
        return Some(format!("global_secrets: `{entry}`: {problem}"));
    }
    for (name, remote) in &config.remotes {
        if let Some(problem) = remote.secrets.problem() {
            return Some(format!("remote {:?}: secrets: {problem}", name.as_str()));
        }
    }
    for profile in &config.profiles {
        if let Some(problem) = profile.secrets.problem() {
            return Some(format!("profile {:?}: secrets: {problem}", profile.name));
        }
        if let Some((var, _)) = profile.secrets.map().iter().find(|(var, _)| profile.env.contains_key(var.as_str())) {
            return Some(format!("profile {:?}: `{var}` is in both `env` and `secrets`", profile.name));
        }
    }
    None
}

/// Why profile `profile`'s `options` can't be sent (decision 10): the
/// protocol's bounds, which the server enforces too. `None` when they
/// can. Each entry is checked by [`check_option_entry`]; across entries an
/// empty key is named first, then a length, then a control character.
fn options_error(profile: &Profile) -> Option<String> {
    use brindle_remote_protocol::client::MAX_STARTING_OPTIONS;
    let options = &profile.options;
    let problem = |wanted: OptionEntryProblem| {
        options.iter().any(|(key, value)| check_option_entry(key, value) == Some(wanted))
    };
    let why = if options.len() > MAX_STARTING_OPTIONS {
        format!("options has {} entries; at most {MAX_STARTING_OPTIONS} are allowed", options.len())
    } else {
        let found = [OptionEntryProblem::EmptyKey, OptionEntryProblem::TooLong, OptionEntryProblem::ControlCharacter]
            .into_iter()
            .find(|wanted| problem(*wanted))?;
        format!("options has {}", found.words())
    };
    Some(format!("profile {:?}: {why}", profile.name))
}

/// Whether a profile's new zones ask for their directory in the directory
/// palette (`ask_cwd`, OpenSpec change `profiles-ask-directory`, decision
/// 1): read from `true` or `false`, absent being [`AskCwd::KindDefault`],
/// so a flag and an absence can't disagree (`types R1`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AskCwd {
    /// The key is absent: an agent profile asks when it sets no `cwd`; a
    /// terminal profile never asks.
    #[default]
    KindDefault,
    /// `ask_cwd = true`: every new zone opened from a window with a tab
    /// asks, even when the profile sets a `cwd`.
    Always,
    /// `ask_cwd = false`: no zone asks; it starts in its default directory.
    Never,
}

impl AskCwd {
    /// The `ask_cwd` key that says this: none for [`AskCwd::KindDefault`].
    pub fn key(self) -> Option<bool> {
        match self {
            Self::KindDefault => None,
            Self::Always => Some(true),
            Self::Never => Some(false),
        }
    }

    /// What the `ask_cwd` key `key` says (none: absent).
    pub fn from_key(key: Option<bool>) -> Self {
        match key {
            None => Self::KindDefault,
            Some(true) => Self::Always,
            Some(false) => Self::Never,
        }
    }
}

impl<'de> Deserialize<'de> for AskCwd {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        bool::deserialize(deserializer).map(|ask| Self::from_key(Some(ask)))
    }
}

/// What kind of tab a profile opens: its `type` key.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProfileKind {
    /// A terminal tab, running the profile's program.
    #[default]
    Terminal,
    /// An agent zone, running the profile's command as an ACP agent in the
    /// terminal server.
    Agent,
}

impl Profile {
    pub fn default_shell() -> Self {
        Self { name: "Shell".into(), ..Default::default() }
    }

    /// The kind of tab the profile opens, from its `type` key.
    pub fn kind(&self) -> ProfileKind {
        self.kind
    }

    /// A profile of `kind` with `name`, nothing else set: how the settings
    /// dialog starts a new one. A profile set up so is as `Config::parse`
    /// reads one, once an agent's has a command.
    pub(crate) fn with_kind(kind: ProfileKind, name: impl Into<String>) -> Self {
        Self { kind, name: name.into(), ..Default::default() }
    }

    /// Sets the `terminals` key as the settings dialog writes it (`None`:
    /// absent, which reads as `true`).
    pub(crate) fn set_terminals(&mut self, key: Option<bool>) {
        self.terminals_key = key;
    }

    /// Whether the profile's agent is offered the terminal methods, so it
    /// can have commands run on its host as its user (`terminals`, `true`
    /// when absent). Only an agent profile's is read.
    pub fn terminals(&self) -> bool {
        self.terminals_key.unwrap_or(true)
    }

    /// Sets the `share_process` key as the settings dialog writes it
    /// (`None`: absent, which reads as `true`).
    pub(crate) fn set_share_process(&mut self, key: Option<bool>) {
        self.share_process_key = key;
    }

    /// Whether the profile's zones share an agent process with others of
    /// the profile that would start it the same way (`share_process`,
    /// `true` when absent); with `false` each zone, a fork's included, runs
    /// its own. Only an agent profile's is read.
    pub fn share_process(&self) -> bool {
        self.share_process_key.unwrap_or(true)
    }

    /// Sets the `brindle_tools` key as the settings dialog writes it
    /// (`None`: absent, which reads as `true`).
    pub(crate) fn set_brindle_tools(&mut self, key: Option<bool>) {
        self.brindle_tools_key = key;
    }

    /// Whether the profile's agents are given Brindle's MCP server
    /// (`brindle_tools`, `true` when absent, so a profile written before
    /// the key existed reads as on). It applies when an agent starts or a
    /// conversation is continued. Only an agent profile's is read.
    pub fn brindle_tools(&self) -> bool {
        self.brindle_tools_key.unwrap_or(true)
    }

    /// Sets the `billing` key as the settings dialog writes it
    /// ([`ProfileBilling::Auto`] is written as no key).
    pub(crate) fn set_billing(&mut self, billing: ProfileBilling) {
        self.billing_key = match billing {
            ProfileBilling::Auto => None,
            ProfileBilling::Subscription | ProfileBilling::Api => Some(BillingKey::Valid(billing)),
        };
    }

    /// How the profile's agent is paid for (`billing`, `auto` when absent
    /// or not one of the three). Only an agent profile's is read.
    pub fn billing(&self) -> ProfileBilling {
        match &self.billing_key {
            Some(BillingKey::Valid(billing)) => *billing,
            Some(BillingKey::Invalid(_)) | None => ProfileBilling::Auto,
        }
    }

    /// Whether the profile names what its kind needs to run: a terminal
    /// profile always does (no command runs the default shell); an agent
    /// profile only with a command that isn't blank.
    fn runnable(&self) -> bool {
        match self.kind {
            ProfileKind::Terminal => true,
            ProfileKind::Agent => self.command.as_deref().is_some_and(|command| !command.trim().is_empty()),
        }
    }

    /// A short description of what the profile runs:
    /// `[<remote> · ]<command>` for a terminal profile (`default shell`
    /// without one), `[<remote> · ]agent · <command>` for an agent profile.
    pub fn description(&self) -> String {
        self.description_with(&|name| name.to_string())
    }

    /// [`Profile::description`], with `shown` giving how a named remote is
    /// worded (the settings dialog marks one the config doesn't define).
    pub fn description_with(&self, shown: &dyn Fn(&str) -> String) -> String {
        let target_prefix = match &self.remote {
            Some(RemoteRef::Named(name)) => format!("{} · ", shown(name)),
            Some(RemoteRef::Table) => format!("{INLINE_REMOTE_TEXT} · "),
            None => String::new(),
        };
        let base = match self.kind {
            ProfileKind::Terminal => self.command.clone().unwrap_or_else(|| "default shell".into()),
            ProfileKind::Agent => format!("agent · {}", self.command.as_deref().unwrap_or_default()),
        };
        format!("{target_prefix}{base}")
    }

    /// Whether the profile pins a directory: it sets a non-empty `cwd` (a
    /// blank one is none). A pin stops a new tab following the active
    /// zone, and starts an agent without asking for a directory.
    pub fn pins_directory(&self) -> bool {
        self.cwd.as_deref().is_some_and(|dir| !dir.is_empty())
    }

    /// The profile's `cwd`, with a leading `~` expanded to `home` for a local
    /// profile. A remote profile's is the endpoint's to expand.
    pub fn working_directory(&self, home: Option<&Path>) -> Option<PathBuf> {
        self.cwd.as_deref().map(|path| {
            if self.remote.is_some() { PathBuf::from(path) } else { expand_tilde(path, home) }
        })
    }
}

/// `path` with a leading `~` or `~/` replaced by `home`; as written when
/// there is no home directory.
pub fn expand_tilde(path: &str, home: Option<&Path>) -> PathBuf {
    if path == "~" {
        return home.map_or_else(|| PathBuf::from(path), Path::to_path_buf);
    }
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = home
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

impl Config {
    /// Where the config file is: `BRINDLE_CONFIG` (which `--config` sets),
    /// else `brindle/config.toml` in the platform's config directory. Read
    /// once, by `main`, which keeps it in [`crate::settings::Settings`] for
    /// everything that reads or writes the file (OpenSpec change
    /// `e2e-move-down`, design D6).
    pub fn path() -> PathBuf {
        if let Ok(path) = std::env::var("BRINDLE_CONFIG") {
            return PathBuf::from(path);
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("brindle")
            .join("config.toml")
    }

    /// Loads the config at `path` ([`Config::path`]), writing the default
    /// file if none exists. Errors in the file are reported and the defaults
    /// are used instead, so a typo never prevents the terminal from
    /// starting. The report is what the window's config line says
    /// (`configuration`).
    pub fn load_or_default(path: &Path) -> (Self, ConfigReport) {
        let mut findings = Vec::new();
        if !path.exists()
            && let Err(err) = write_default(path)
        {
            findings.push(ConfigFinding::DefaultNotWritten { path: path.to_path_buf(), error: format!("{err:#}") });
        }
        match Self::load(path) {
            Ok(Loaded { config, findings: found, rule_warnings }) => {
                findings.extend(found);
                findings.extend(config.findings());
                for warned in &rule_warnings {
                    log::warn!("{warned}");
                }
                (config, ConfigReport { error: None, findings, rule_warnings })
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("{message}");
                let (config, clamped) = Self::default().normalized();
                findings.extend(clamped);
                (config, ConfigReport { error: Some(message), findings, rule_warnings: Vec::new() })
            }
        }
    }

    pub fn load(path: &Path) -> Result<Loaded> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err).context(format!("reading {}", path.display())),
        };
        Self::parse(&text).with_context(|| format!("invalid config {}", path.display()))
    }

    /// Parses `text`: the config, with what was clamped and the removed keys
    /// it still sets as findings. Unknown themes are [`Config::findings`].
    /// An agent profile without a command (absent, or only blanks) is an
    /// error naming the profile, as an invalid value is.
    pub fn parse(text: &str) -> Result<Loaded> {
        let config: Self = toml::from_str(text)?;
        let mut findings = config.removed_findings();
        let (config, clamped) = config.normalized();
        if let Some(profile) = config.profiles.iter().find(|profile| !profile.runnable()) {
            bail!("profile {:?}: an agent profile needs a command", profile.name);
        }
        if let Some(error) = config.profiles.iter().find_map(options_error) {
            bail!(error);
        }
        if let Some(error) = secrets_error(&config) {
            bail!(error);
        }
        let terminal_with_key = config.profiles.iter().find(|profile| {
            profile.terminals_key.is_some() && profile.kind == ProfileKind::Terminal
        });
        if let Some(profile) = terminal_with_key {
            bail!("profile {:?}: `terminals` applies only to agent profiles", profile.name);
        }
        let terminal_sharing = config.profiles.iter().find(|profile| {
            profile.share_process_key.is_some() && profile.kind == ProfileKind::Terminal
        });
        if let Some(profile) = terminal_sharing {
            bail!("profile {:?}: `share_process` applies only to agent profiles", profile.name);
        }
        let terminal_with_tools = config.profiles.iter().find(|profile| {
            profile.brindle_tools_key.is_some() && profile.kind == ProfileKind::Terminal
        });
        if let Some(profile) = terminal_with_tools {
            bail!("profile {:?}: `brindle_tools` applies only to agent profiles", profile.name);
        }
        findings.extend(clamped);
        // A terminal profile's starting values are ignored (decision 10),
        // and so is its `remember_options` (`agents-option-memory`,
        // decision 4).
        findings.extend(config.profiles.iter().flat_map(|profile| {
            let terminal = profile.kind == ProfileKind::Terminal;
            let options = (terminal && !profile.options.is_empty()).then_some("options");
            let remember = (terminal && profile.remember_options).then_some("remember_options");
            let billing = (terminal && profile.billing_key.is_some()).then_some("billing");
            let rules = (terminal && !profile.rules.is_empty()).then_some("rules");
            [options, remember, billing, rules]
                .into_iter()
                .flatten()
                .map(|key| ConfigFinding::AgentOnly { key, profile: profile.name.clone() })
        }));
        // An agent profile's `billing` that is none of the three reads as
        // `auto` (a terminal profile's is already reported above).
        findings.extend(config.profiles.iter().filter(|profile| profile.kind != ProfileKind::Terminal).filter_map(|profile| {
            match &profile.billing_key {
                Some(BillingKey::Invalid(value)) => {
                    Some(ConfigFinding::InvalidBilling { profile: profile.name.clone(), value: value.clone() })
                }
                Some(BillingKey::Valid(_)) | None => None,
            }
        }));
        // Permission rules that can't be used break their list and stop
        // nothing else (`agents-permission-rules`, decision 2).
        let of = |profile: Option<&str>, list: &RuleList| -> Vec<ConfigFinding> {
            let finding = |fault: &permission_rules::Fault| ConfigFinding::PermissionRule {
                profile: profile.map(str::to_owned),
                rule: fault.rule.clone(),
                line: line_of(text, fault.at),
                why: fault.why.clone(),
            };
            list.faults().iter().map(finding).collect()
        };
        findings.extend(config.rule_lists().into_iter().flat_map(|(profile, list)| of(profile, list)));
        let rule_warnings: Vec<Warned> = config.rule_lists().into_iter().flat_map(|(profile, list)| list.warnings(profile, text)).collect();
        Ok(Loaded { config, findings, rule_warnings })
    }

    /// Every list of permission rules that counts: `[[agent.rules]]` (`None`),
    /// then each agent profile's, with its name.
    pub fn rule_lists(&self) -> Vec<(Option<&str>, &RuleList)> {
        let agents = self.profiles.iter().filter(|profile| profile.kind == ProfileKind::Agent);
        std::iter::once((None, &self.agent.rules)).chain(agents.map(|profile| (Some(profile.name.as_str()), &profile.rules))).collect()
    }

    /// The permission rules of a session that was started with the profile
    /// called `profile`, on this machine or on the remote called `remote`, where
    /// Brindle's own directories are `own`. `is_readable` is whether this is
    /// what the file says, and not the defaults in its place. The name is all
    /// that a session keeps of its profile, and two may have one.
    pub fn rules_form(&self, is_readable: bool, profile: &str, remote: Option<&str>, own: Vec<String>) -> RulesForm {
        let named = match self.has_server(remote) {
            true => Named::among(self.agents_named(profile).map(|agent| &agent.rules)),
            false => Named::Elsewhere,
        };
        permission_rules::form(&self.agent.rules, named, is_readable, remote.unwrap_or("local"), own)
    }

    /// Whether the config has the remote called `remote`, by its name alone,
    /// which is what a remote is known by. `None` is this machine.
    pub fn has_server(&self, remote: Option<&str>) -> bool {
        remote.is_none_or(|name| self.remotes.contains_key(name))
    }

    fn agents_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Profile> {
        self.profiles.iter().filter(move |profile| profile.kind == ProfileKind::Agent && profile.name.eq_ignore_ascii_case(name))
    }

    /// A finding for each name of several agent profiles that a session's
    /// permission rules can't be told by.
    fn shared_rule_names(&self) -> impl Iterator<Item = ConfigFinding> {
        let is_first = |profile: &&Profile| self.agents_named(&profile.name).next().is_some_and(|first| std::ptr::eq(first, *profile));
        let shared = |profile: &Profile| {
            let named: Vec<&RuleList> = self.agents_named(&profile.name).map(|agent| &agent.rules).collect();
            let count = named.len();
            match Named::among(named) {
                Named::Several => Some(ConfigFinding::SharedRules { name: profile.name.clone(), count }),
                Named::One(_) | Named::None | Named::Elsewhere => None,
            }
        };
        self.profiles.iter().filter(is_first).filter_map(shared)
    }

    /// One finding for each removed key the file still sets: `restore_session`
    /// and `tmux_session_end` at the top, `[agent]`'s `tool_details` and
    /// `tool_details_when_done`, and each profile's `tmux`, `tmux_session`
    /// and `tmux_args` (naming the profile).
    fn removed_findings(&self) -> Vec<ConfigFinding> {
        const SHEET: &str = "a tool call's detail opens in a sheet";
        const GONE: &str = "Brindle no longer has tmux support";
        const TMUX: &str = "Brindle no longer has tmux support; to run tmux in its tabs, set command = \"tmux\" and args = [\"new-session\", \"-A\", \"-s\", \"main\"]";
        let mut found = Vec::new();
        if self.removed_restore_session.is_some() {
            found.push(ConfigFinding::Removed {
                key: "restore_session".into(),
                profile: None,
                hint: Some("it is no longer a setting: Brindle always restores (--no-restore skips it once)"),
            });
        }
        if self.removed_tmux_session_end.is_some() {
            found.push(ConfigFinding::Removed { key: "tmux_session_end".into(), profile: None, hint: Some(GONE) });
        }
        if self.removed_secrets.is_some() {
            found.push(ConfigFinding::Removed {
                key: "[secrets]".into(),
                profile: None,
                hint: Some(
                    "global secrets are now listed in `global_secrets` under their own names (name the secret after its variable), or mapped in a profile's or a remote's `secrets`",
                ),
            });
        }
        let agent = [
            ("agent.tool_details", self.agent.removed_tool_details),
            ("agent.tool_details_when_done", self.agent.removed_tool_details_when_done),
        ];
        for (key, set) in agent {
            if set {
                found.push(ConfigFinding::Removed { key: key.into(), profile: None, hint: Some(SHEET) });
            }
        }
        for profile in &self.profiles {
            let keys = [
                ("tmux", &profile.removed_tmux, TMUX),
                ("tmux_session", &profile.removed_tmux_session, GONE),
                ("tmux_args", &profile.removed_tmux_args, GONE),
            ];
            for (key, value, hint) in keys {
                if value.is_some() {
                    found.push(ConfigFinding::Removed {
                        key: key.into(),
                        profile: Some(profile.name.clone()),
                        hint: Some(hint),
                    });
                }
            }
        }
        found
    }

    /// The unknown themes the config names (the global one, and each
    /// profile's; their tabs use the default theme, [`Config::theme`]), and
    /// each profile whose remote can't be used: an inline table, or a name no
    /// `[remotes.<name>]` defines. Those profiles' launches are refused
    /// ([`Config::profile_remote`]).
    pub fn findings(&self) -> Vec<ConfigFinding> {
        let known = |name: &str| self.themes.contains_key(name) || builtin_theme(name).is_some();
        let mut found = Vec::new();
        if !known(&self.theme) {
            found.push(ConfigFinding::UnknownTheme { name: self.theme.clone(), profile: None });
        }
        for profile in &self.profiles {
            if let Some(name) = profile.theme.as_deref().filter(|name| !known(name)) {
                found.push(ConfigFinding::UnknownTheme { name: name.into(), profile: Some(profile.name.clone()) });
            }
        }
        for profile in &self.profiles {
            match self.profile_remote(profile) {
                ProfileRemote::Local | ProfileRemote::Remote(..) => {}
                ProfileRemote::Unusable(RemoteProblem::InlineTable) => {
                    found.push(ConfigFinding::InlineRemote { profile: profile.name.clone() });
                }
                ProfileRemote::Unusable(RemoteProblem::Unknown(name)) => {
                    found.push(ConfigFinding::UnknownRemote { name, profile: profile.name.clone() });
                }
            }
        }
        for (name, remote) in &self.remotes {
            if let Some(value) = remote.cwd.as_deref().filter(|dir| !dir.is_empty() && !is_remote_dir(dir)) {
                found.push(ConfigFinding::RemoteCwd { remote: name.to_string(), value: value.to_string() });
            }
        }
        found.extend(self.shared_rule_names());
        found
    }

    /// Where `profile` runs: this machine, a remote of the config, or
    /// nowhere because its `remote` names no remote or is an inline table.
    /// The one place a profile's `remote` becomes a remote.
    pub fn profile_remote(&self, profile: &Profile) -> ProfileRemote<'_> {
        match &profile.remote {
            None => ProfileRemote::Local,
            Some(RemoteRef::Table) => ProfileRemote::Unusable(RemoteProblem::InlineTable),
            Some(RemoteRef::Named(name)) => match self.remotes.get_key_value(name.as_str()) {
                Some((name, remote)) => ProfileRemote::Remote(name, remote),
                None => ProfileRemote::Unusable(RemoteProblem::Unknown(name.clone())),
            },
        }
    }

    /// The remote called `name`, as recorded by a state file.
    pub fn remote(&self, name: &RemoteName) -> Option<&Remote> {
        self.remotes.get(name)
    }

    /// Ensures there is at least one profile and that names are usable, and
    /// clamps the font's size and line height, returning each clamp.
    fn normalized(mut self) -> (Self, Vec<ConfigFinding>) {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::default_shell());
        }
        for (ix, profile) in self.profiles.iter_mut().enumerate() {
            if profile.name.trim().is_empty() {
                profile.name = format!("Profile {}", ix + 1);
            }
        }
        let mut clamped = Vec::new();
        let size = self.font.size.clamp(4.0, 96.0);
        if size != self.font.size {
            clamped.push(ConfigFinding::Clamped { key: "font.size", given: self.font.size, used: size });
        }
        let line_height = self.font.line_height.clamp(0.8, 3.0);
        if line_height != self.font.line_height {
            clamped.push(ConfigFinding::Clamped { key: "font.line_height", given: self.font.line_height, used: line_height });
        }
        self.font.size = size;
        self.font.line_height = line_height;
        let days = self.agent.attachments_keep_days;
        let kept = days.clamp(0, MAX_ATTACHMENTS_KEEP_DAYS);
        if kept != days {
            clamped.push(ConfigFinding::Clamped { key: "agent.attachments_keep_days", given: days as f32, used: kept as f32 });
            self.agent.attachments_keep_days = kept;
        }
        (self, clamped)
    }

    pub fn default_profile_index(&self) -> usize {
        self.default_profile
            .as_ref()
            .and_then(|name| self.profile_index(name))
            .unwrap_or(0)
    }

    pub fn profile_index(&self, name: &str) -> Option<usize> {
        self.profiles.iter().position(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profile_index(name).map(|ix| &self.profiles[ix])
    }

    /// The key of profile `ix`: its name, and how many profiles before it
    /// have that name. `None` past the last profile.
    pub fn profile_key(&self, ix: usize) -> Option<ProfileKey> {
        ProfileKey::of(self.profiles.iter().map(|p| p.name.as_str()), ix)
    }

    /// Every profile's key, in configuration order.
    pub fn profile_keys(&self) -> Vec<ProfileKey> {
        (0..self.profiles.len()).filter_map(|ix| self.profile_key(ix)).collect()
    }

    /// The index of the profile `key` names in this config: the key's
    /// `nth` profile of its name. `None` when the config has none (it was
    /// renamed or removed).
    pub fn find_profile(&self, key: &ProfileKey) -> Option<usize> {
        key.find(self.profiles.iter().map(|p| p.name.as_str()))
    }

    pub fn profile_theme(&self, profile: &Profile) -> Theme {
        self.theme(profile.theme.as_deref())
    }

    /// The theme `name` (or the global one) names. Every name it is given
    /// comes from the config, whose unknown names are
    /// [`Config::findings`], so the default theme it falls back to is one
    /// the window reports.
    pub fn theme(&self, name: Option<&str>) -> Theme {
        let name = name.unwrap_or(&self.theme);
        if let Some(theme) = self.themes.get(name) {
            return theme.clone();
        }
        builtin_theme(name).unwrap_or_default()
    }
}

fn write_default(path: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    write_replacing(path, DEFAULT_CONFIG)?;
    Ok(())
}

/// Writes `text` to `path` in one step, so a reader (another Brindle, a
/// reload) finds the old file or the new one, never part of it: into
/// `<name>.<pid>.tmp` beside it (the pid keeps two processes' writes apart),
/// synced to disk, then renamed over it. The temp file is removed when a
/// step fails. `path` is replaced, not written through: a caller that keeps
/// a symlink resolves it first.
pub fn write_replacing(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;

    let Some(name) = path.file_name() else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{} names no file", path.display())));
    };
    let mut temp_name = name.to_os_string();
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(temp_name);
    let written = std::fs::File::create(&temp).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let replaced = written.and_then(|()| std::fs::rename(&temp, path));
    if replaced.is_err() {
        std::fs::remove_file(&temp).ok();
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory of this test's own.
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("brindle-config-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The config `text` parses to, without its findings.
    fn parsed(text: &str) -> Result<Config> {
        Config::parse(text).map(|loaded| loaded.config)
    }

    /// The findings of parsing `text`, then of its config's themes.
    fn findings_of(text: &str) -> Vec<ConfigFinding> {
        let loaded = Config::parse(text).unwrap();
        let mut findings = loaded.findings;
        findings.extend(loaded.config.findings());
        findings
    }

    /// The names of the files in `dir`, sorted.
    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_replaced_file_has_the_new_text_and_no_temp_file_is_left() {
        let dir = temp_dir("replace");
        let path = dir.join("config.toml");
        write_replacing(&path, "theme = \"one\"\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theme = \"one\"\n");
        write_replacing(&path, "theme = \"two\"\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theme = \"two\"\n");
        assert_eq!(files_in(&dir), ["config.toml"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A rename that fails (the target is a directory) leaves the target as
    /// it was and no temp file.
    #[test]
    fn a_failed_replace_leaves_no_temp_file() {
        let dir = temp_dir("replace-fails");
        let path = dir.join("config.toml");
        std::fs::create_dir(&path).unwrap();
        assert!(write_replacing(&path, "theme = \"one\"\n").is_err());
        assert!(path.is_dir());
        assert_eq!(files_in(&dir), ["config.toml"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_default_creates_the_directory_and_the_default_config() {
        let dir = temp_dir("default");
        let path = dir.join("brindle").join("config.toml");
        write_default(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);
        assert_eq!(files_in(&dir.join("brindle")), ["config.toml"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn default_config_file_parses() {
        let config = parsed(DEFAULT_CONFIG).unwrap();
        assert!(!config.profiles.is_empty());
        assert_eq!(config.profiles[config.default_profile_index()].name, "Shell");
    }

    #[test]
    fn ui_font_takes_a_family_list_and_nothing_else() {
        let config = parsed("[ui_font]\nfamily = [\"Inter\", \"Segoe UI\"]").unwrap();
        assert_eq!(config.ui_font.family, ["Inter", "Segoe UI"]);
        let err = parsed("[ui_font]\nsize = 12").unwrap_err();
        assert!(format!("{err:#}").contains("size"), "{err:#}");
        // Without the table the list is empty, so the built-in list applies.
        assert!(parsed("").unwrap().ui_font.family.is_empty());
        assert!(parsed(DEFAULT_CONFIG).unwrap().ui_font.family.is_empty());
    }

    #[test]
    fn empty_config_gets_a_shell_profile() {
        let config = parsed("").unwrap();
        assert_eq!(config.profiles.len(), 1);
        assert_eq!(config.profiles[0].name, "Shell");
        assert_eq!(config.theme, "brindle-dark");
    }

    /// Profiles named alike are told apart by how many came before, names
    /// matching ignoring case; a key finds its profile again after another
    /// is added before it under another name, and nothing once it is gone.
    #[test]
    fn profile_keys_tell_duplicate_names_apart() {
        let names = |names: &[&str]| {
            let profiles = names.iter().map(|name| Profile { name: (*name).into(), ..Default::default() }).collect();
            Config { profiles, ..Config::default() }
        };
        let key = |name: &str, nth| ProfileKey { name: name.into(), nth };
        let config = names(&["Shell", "Work", "shell", "Shell"]);
        assert_eq!(config.profile_keys(), [key("Shell", 0), key("Work", 0), key("shell", 1), key("Shell", 2)]);
        assert_eq!(config.profile_key(4), None);
        for (ix, key) in config.profile_keys().iter().enumerate() {
            assert_eq!(config.find_profile(key), Some(ix), "{key}");
        }
        assert_eq!(config.find_profile(&key("SHELL", 1)), Some(2), "ignoring case");
        assert_eq!(config.find_profile(&key("Shell", 3)), None);
        assert_eq!(config.find_profile(&key("Logs", 0)), None);

        // A reload: a profile is added first, and the second Shell is removed.
        let reloaded = names(&["Logs", "Shell", "Work", "Shell"]);
        assert_eq!(reloaded.find_profile(&key("Work", 0)), Some(2), "found by name, not place");
        assert_eq!(reloaded.find_profile(&key("Shell", 0)), Some(1));
        assert_eq!(reloaded.find_profile(&key("shell", 1)), Some(3));
        assert_eq!(reloaded.find_profile(&key("Shell", 2)), None, "gone");
    }

    /// A key as a menu item carries it, and back.
    #[test]
    fn a_profile_key_reads_back_its_text() {
        for key in [
            ProfileKey { name: "Shell".into(), nth: 0 },
            ProfileKey { name: "logs: prod".into(), nth: 2 },
            ProfileKey { name: String::new(), nth: 1 },
        ] {
            assert_eq!(ProfileKey::parse(&key.to_string()), Some(key.clone()), "{key}");
        }
        assert_eq!(ProfileKey { name: "Work".into(), nth: 1 }.to_string(), "1:Work");
        for text in ["Shell", "x:Shell", "-1:Shell", ""] {
            assert_eq!(ProfileKey::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn profiles_and_overrides() {
        let config = parsed(
            r##"
            default_profile = "work"
            theme = "mine"

            [font]
            family = ["Iosevka"]
            size = 200

            [[profiles]]
            name = "Shell"

            [[profiles]]
            name = "Work"
            command = "/bin/zsh"
            args = ["-l"]
            cwd = "~/src"
            env = { FOO = "bar" }

            [themes.mine]
            foreground = "#ffffff"
            background = "#000000"
            "##,
        )
        .unwrap();
        assert_eq!(config.default_profile_index(), 1);
        let work = &config.profiles[1];
        assert_eq!(work.env.get("FOO").map(String::as_str), Some("bar"));
        assert_eq!(work.working_directory(Some(Path::new("/home/u"))), Some(PathBuf::from("/home/u/src")));
        assert_eq!(config.font.size, 96.0);
        let theme = config.theme(None);
        assert_eq!(theme.background.to_string(), "#000000");
    }

    /// A blank `cwd` is none: it pins nothing, whichever code asks.
    #[test]
    fn a_profile_pins_a_directory_only_with_a_non_empty_cwd() {
        let pins = |cwd: Option<&str>| Profile { cwd: cwd.map(Into::into), ..Default::default() }.pins_directory();
        assert!(!pins(None));
        assert!(!pins(Some("")), "a blank cwd doesn't pin");
        assert!(pins(Some("/srv")));
        assert!(pins(Some("~")));
    }

    #[test]
    fn a_tilde_without_a_home_stays_as_written() {
        let home = Some(Path::new("/home/u"));
        assert_eq!(expand_tilde("~", home), PathBuf::from("/home/u"));
        assert_eq!(expand_tilde("~/src", home), PathBuf::from("/home/u/src"));
        assert_eq!(expand_tilde("~", None), PathBuf::from("~"));
        assert_eq!(expand_tilde("~/src", None), PathBuf::from("~/src"));
        // Only a leading `~` or `~/` is the home directory.
        for as_written in ["~other/src", "/srv/~/x", "src"] {
            assert_eq!(expand_tilde(as_written, home), PathBuf::from(as_written));
        }
    }

    #[test]
    fn named_remotes_parse_and_profiles_name_them() {
        let config = parsed(
            r##"
            [remotes.A8]
            type = "ssh"
            host = "A8"
            user = "ubuntu"
            port = 2222
            ssh_args = ["-v"]
            connect_at_launch = true
            attachments_dir = "/data/brindle"

            [remotes.rust-box]
            type = "container"
            container = "rust-box"

            [[profiles]]
            name = "A8"
            remote = "A8"
            cwd = "~/src"

            [[profiles]]
            name = "DevContainer"
            remote = "rust-box"
            "##,
        )
        .unwrap();
        let names: Vec<&str> = config.remotes.keys().map(RemoteName::as_str).collect();
        assert_eq!(names, ["A8", "rust-box"]);
        let a8 = &config.remotes["A8"];
        assert_eq!(
            a8.target,
            RemoteTarget::Ssh {
                host: "A8".into(),
                user: Some("ubuntu".into()),
                port: Some(2222),
                identity_file: None,
                ssh_args: vec!["-v".into()],
            }
        );
        assert!(a8.connects_at_launch());
        assert_eq!(a8.attachments_dir(), Some("/data/brindle"));
        let rust_box = &config.remotes["rust-box"];
        assert_eq!(
            rust_box.target,
            RemoteTarget::Container { engine: "docker".into(), container: "rust-box".into(), user: None }
        );
        assert!(!rust_box.connects_at_launch());
        assert_eq!(rust_box.attachments_dir(), None);
        assert_eq!(config.profiles[0].remote, Some(RemoteRef::Named("A8".into())));
        assert_eq!(config.profiles[0].description(), "A8 · default shell");
        assert_eq!(config.profiles[1].description(), "rust-box · default shell");
        assert_eq!(config.profiles[0].working_directory(Some(Path::new("/home/u"))), Some(PathBuf::from("~/src")));
        assert!(config.findings().is_empty());
    }

    #[test]
    fn a_remotes_keys_are_checked() {
        for bad in [
            "[remotes.A8]\ntype = \"ssh\"\nhost = \"A8\"\npassword = \"secret\"",
            "[remotes.A8]\ntype = \"ssh\"",
            "[remotes.A8]\nhost = \"A8\"",
            "[remotes.A8]\ntype = \"container\"\ncontainer = \"c\"\nconnect_at_launch = 1",
            "[remotes.\"\"]\ntype = \"ssh\"\nhost = \"A8\"",
        ] {
            assert!(parsed(bad).is_err(), "{bad}");
        }
    }

    /// A profile's `remote` is a name; an inline table reads as `Table`,
    /// whatever it holds, and the rest of the file loads; anything else is
    /// a type error.
    #[test]
    fn a_profiles_remote_is_a_name_or_an_unread_table() {
        let config = parsed(
            r##"
            [remotes.A8]
            type = "ssh"
            host = "A8"

            [[profiles]]
            name = "Named"
            remote = "A8"

            [[profiles]]
            name = "Inline"
            remote = { type = "ssh", host = "A8", user = "ubuntu", connect_at_launch = true }

            [[profiles]]
            name = "Odd"
            remote = { type = "telnet", password = "x", ssh_args = [1, 2] }

            [[profiles]]
            name = "Local"
            "##,
        )
        .unwrap();
        let reads: Vec<Option<RemoteRef>> = config.profiles.iter().map(|p| p.remote.clone()).collect();
        assert_eq!(reads, [Some(RemoteRef::Named("A8".into())), Some(RemoteRef::Table), Some(RemoteRef::Table), None]);
        assert!(parsed("[[profiles]]\nname = \"x\"\nremote = 3").is_err());
        assert!(parsed("[[profiles]]\nname = \"x\"\nremote = true").is_err());
    }

    #[test]
    fn a_profile_resolves_to_local_a_remote_or_a_problem() {
        let config = parsed(
            r##"
            [remotes.A8]
            type = "ssh"
            host = "A8"

            [[profiles]]
            name = "Named"
            remote = "A8"
            [[profiles]]
            name = "Local"
            [[profiles]]
            name = "Gone"
            remote = "gone"
            [[profiles]]
            name = "Inline"
            remote = { type = "ssh", host = "A8" }
            "##,
        )
        .unwrap();
        let a8 = RemoteName::new("A8").unwrap();
        assert_eq!(config.profile_remote(&config.profiles[0]), ProfileRemote::Remote(&a8, &config.remotes["A8"]));
        assert_eq!(config.profile_remote(&config.profiles[1]), ProfileRemote::Local);
        assert_eq!(
            config.profile_remote(&config.profiles[2]),
            ProfileRemote::Unusable(RemoteProblem::Unknown("gone".into()))
        );
        assert_eq!(config.profile_remote(&config.profiles[3]), ProfileRemote::Unusable(RemoteProblem::InlineTable));
        assert_eq!(config.remote(&a8), Some(&config.remotes["A8"]));
        assert_eq!(config.remote(&RemoteName::new("gone").unwrap()), None);
    }

    /// One finding for each profile that can't run, not a parse error: the
    /// rest of the file loads.
    #[test]
    fn an_unusable_remote_is_a_finding() {
        let text = r##"
            [[profiles]]
            name = "Gone"
            remote = "gone"
            [[profiles]]
            name = "Inline"
            remote = { type = "ssh", host = "A8", frobnicate = true }
            [[profiles]]
            name = "Fine"
            "##;
        let findings = findings_of(text);
        assert_eq!(
            findings,
            [
                ConfigFinding::UnknownRemote { name: "gone".into(), profile: "Gone".into() },
                ConfigFinding::InlineRemote { profile: "Inline".into() },
            ]
        );
        assert_eq!(
            config_line(None, &findings, &[]).unwrap(),
            "Config: profile \"Gone\": remote \"gone\" isn't defined under `[remotes]`; its tabs won't open; \
             profile \"Inline\": an inline remote table is no longer read; move its keys under `[remotes.<name>]` \
             and set `remote = \"<name>\"`; its tabs won't open until then"
        );
        assert_eq!(parsed(text).unwrap().profiles.len(), 3);
    }

    #[test]
    fn remote_problems_are_worded_for_a_tab() {
        assert_eq!(RemoteProblem::Unknown("gone".into()).to_string(), "remote `gone` isn't defined in the config");
        assert!(RemoteProblem::InlineTable.to_string().contains("no longer read"));
    }

    /// agents-profiles 6.10: the README's agent profile examples load as
    /// the agent profiles they describe, Claude's through its current
    /// adapter (`agents-zone-review-fixes` decision 7).
    #[test]
    fn the_readme_agent_example_parses() {
        let readme = include_str!("../README.md");
        let start = readme.find("\n### Agent tabs\n").expect("the agent section");
        let section = &readme[start..];
        let block = &section[section.find("```toml\n").expect("its example") + 8..];
        let toml = &block[..block.find("```").expect("the example's end")];
        let config = parsed(toml).unwrap();
        let [profile, claude] = &config.profiles[..] else { panic!("two profiles: {:?}", config.profiles) };
        assert_eq!(profile.kind(), ProfileKind::Agent);
        assert_eq!((profile.name.as_str(), profile.command.as_deref()), ("Agent", Some("my-acp-agent")));
        assert_eq!(profile.args, ["--acp"]);
        assert_eq!(profile.description(), "agent · my-acp-agent");
        assert_eq!(claude.kind(), ProfileKind::Agent);
        assert_eq!((claude.name.as_str(), claude.command.as_deref()), ("Claude", Some("npx")));
        assert_eq!(claude.args, ["-y", "@agentclientprotocol/claude-agent-acp"]);
    }

    /// agents-profiles 7.2: the README's `[notifications]` example names
    /// every source's key, each at its default, and parses as the defaults.
    /// The destructuring fails to compile when a key is added, so the
    /// README is updated with it.
    #[test]
    fn the_readme_notifications_example_names_every_key() {
        let readme = include_str!("../README.md");
        let start = readme.find("```toml\n[notifications]\n").expect("the notifications example") + 8;
        let toml = &readme[start..start + readme[start..].find("```").expect("the example's end")];
        let config = parsed(toml).unwrap();
        assert_eq!(config.notifications, NotificationConfig::default());
        let NotificationConfig { bell: _, osc9: _, osc777: _, osc99: _, osc7501: _, agent: _, when: _ } = config.notifications;
        let keys: Vec<&str> = toml.lines().skip(1).filter_map(|line| line.split_once(" =").map(|(key, _)| key)).collect();
        assert_eq!(keys, ["bell", "osc9", "osc777", "osc99", "osc7501", "agent", "when"]);
    }

    /// The toml blocks of `section`, in order.
    fn toml_blocks(section: &str) -> Vec<String> {
        let mut blocks = Vec::new();
        let mut in_block = false;
        for line in section.lines() {
            match (in_block, line) {
                (false, "```toml") => {
                    in_block = true;
                    blocks.push(String::new());
                }
                (true, "```") => in_block = false,
                (true, line) => {
                    let block = blocks.last_mut().expect("a block");
                    block.push_str(line);
                    block.push('\n');
                }
                _ => {}
            }
        }
        blocks
    }

    /// `remotes-named` 6.2: the README's before and after of the inline
    /// remote table. The before is reported and refused, the after loads
    /// with no finding as the remote it names.
    #[test]
    fn the_readme_moves_an_inline_remote_table_to_a_named_one() {
        let readme = include_str!("../README.md");
        let start = readme.find("\n#### Moving an inline remote table\n").expect("the move section");
        let section = &readme[start + 1..];
        let section = &section[..section.find("\n### Remote tabs persist\n").expect("the section's end")];
        let [before, after] = toml_blocks(section).try_into().expect("a before and an after");
        let config = parsed(&before).unwrap();
        assert_eq!(config.findings(), [ConfigFinding::InlineRemote { profile: "A8 shell".into() }]);
        let config = parsed(&after).unwrap();
        assert!(config.findings().is_empty(), "{:?}", config.findings());
        let ProfileRemote::Remote(name, remote) = config.profile_remote(&config.profiles[0]) else {
            panic!("the profile has no remote")
        };
        assert_eq!(name.as_str(), "A8");
        assert!(remote.connects_at_launch());
        assert_eq!(remote.attachments_dir(), Some("/data/brindle"));
    }

    /// 8.5: the config examples in the README's remote section, together,
    /// load as the profiles they describe.
    #[test]
    fn the_readme_remote_examples_parse() {
        let readme = include_str!("../README.md");
        let start = readme.find("\n## Remote hosts and containers\n").expect("the remote section");
        let section = &readme[start + 1..];
        let section = &section[..section.find("\n### Terminal server\n").expect("the section's end")];
        // The inline table's before and after have a test of their own.
        let moved = section.find("\n#### Moving an inline remote table\n").expect("the move section");
        let after = moved + section[moved..].find("\n### Remote tabs persist\n").expect("the move section's end");
        let section = format!("{}{}", &section[..moved], &section[after..]);
        let toml: String = toml_blocks(&section).concat();
        let config = parsed(&toml).unwrap();
        assert!(config.findings().is_empty(), "{:?}", config.findings());
        let remotes: Vec<(&str, &str, bool)> = config
            .profiles
            .iter()
            .map(|p| {
                let ProfileRemote::Remote(_, remote) = config.profile_remote(p) else {
                    panic!("{} has no remote", p.name)
                };
                let kind = match remote.target {
                    RemoteTarget::Ssh { .. } => "ssh",
                    RemoteTarget::Container { .. } => "container",
                };
                (p.name.as_str(), kind, remote.connects_at_launch())
            })
            .collect();
        assert_eq!(
            remotes,
            [
                ("A8", "ssh", false),
                ("A8 dev", "ssh", false),
                ("dev container", "container", false),
                ("dev container (podman)", "container", false),
                ("build host", "ssh", true),
                ("dev container (eager)", "container", true),
            ]
        );
        // `remotes-default-directory`: the start-directory example's key is read.
        let build = RemoteName::new("build").unwrap();
        assert_eq!(config.remotes[&build].default_dir(), Some("/srv/app"));
    }

    #[test]
    fn the_removed_restore_session_key_still_loads() {
        assert!(findings_of("").is_empty());
        assert!(findings_of(DEFAULT_CONFIG).is_empty());
        assert!(!DEFAULT_CONFIG.contains("restore_session"));
        // Any old value loads, with no error for the banner, and a finding.
        for old in ["restore_session = true", "restore_session = false"] {
            let findings = findings_of(old);
            assert!(
                matches!(findings.as_slice(), [ConfigFinding::Removed { key, profile: None, .. }] if key == "restore_session"),
                "{old}: {findings:?}"
            );
        }
    }

    /// 1.1: `type` picks the profile's kind, `terminal` when absent.
    #[test]
    fn a_profile_type_picks_its_kind() {
        let config = parsed(
            r#"
            [[profiles]]
            name = "Shell"

            [[profiles]]
            name = "Fake"
            type = "agent"
            command = "agent-acp"
            args = ["--stdio"]

            [[profiles]]
            name = "Plain"
            type = "terminal"
            "#,
        )
        .unwrap();
        let kinds: Vec<ProfileKind> = config.profiles.iter().map(Profile::kind).collect();
        assert_eq!(kinds, [ProfileKind::Terminal, ProfileKind::Agent, ProfileKind::Terminal]);
        assert_eq!(config.profiles[1].command.as_deref(), Some("agent-acp"));
        assert_eq!(config.profiles[1].args, ["--stdio"]);
        assert_eq!(Profile::default().kind(), ProfileKind::Terminal);
        assert_eq!(Profile::default_shell().kind(), ProfileKind::Terminal);
    }

    /// 1.1: a `type` outside the two is an error naming both values.
    #[test]
    fn an_unknown_profile_type_names_both_kinds() {
        let error = parsed("[[profiles]]\nname = \"Chat\"\ntype = \"chat\"\ncommand = \"x\"").unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains("chat"), "{text}");
        assert!(text.contains("terminal") && text.contains("agent"), "{text}");
        // Case matters: the key is lowercase.
        assert!(parsed("[[profiles]]\nname = \"A\"\ntype = \"Agent\"\ncommand = \"x\"").is_err());
    }

    /// 1.1: an agent profile without a command (or with a blank one) is an
    /// error naming the profile; a terminal profile needs none.
    #[test]
    fn an_agent_profile_needs_a_command() {
        for text in [
            "[[profiles]]\nname = \"Agent\"\ntype = \"agent\"",
            "[[profiles]]\nname = \"Agent\"\ntype = \"agent\"\ncommand = \"  \"",
            "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Agent\"\ntype = \"agent\"\nargs = [\"--stdio\"]",
        ] {
            let error = parsed(text).unwrap_err();
            assert_eq!(format!("{error:#}"), "profile \"Agent\": an agent profile needs a command", "{text}");
        }
        assert!(parsed("[[profiles]]\nname = \"Shell\"\ntype = \"terminal\"").is_ok());
    }

    const AGENT: &str = "[[profiles]]\nname = \"Agent\"\ntype = \"agent\"\ncommand = \"agent\"\n";

    /// `agents-permission-rules` 5.1: both lists are read, and a rule that
    /// can't be used is a finding that names its list, itself, its line, and
    /// why, while the rest of the config loads.
    #[test]
    fn permission_rules_are_read_and_a_bad_one_is_a_finding() {
        use brindle_remote_protocol::client::RuleListForm;
        let rule = "decision = \"deny\"\nwhen = 'mentions(\"rm\")'\n";
        let good = format!("[[agent.rules]]\n{rule}\n{AGENT}\n[[profiles.rules]]\n{rule}");
        let loaded = Config::parse(&good).expect("it loads");
        assert!(loaded.findings.is_empty() && loaded.rule_warnings.is_empty(), "{loaded:?}");
        let form = loaded.config.rules_form(true, "agent", None, Vec::new());
        assert_eq!((form.global.rules().len(), form.profile.rules().len()), (1, 1));
        assert!(matches!((&form.global, &form.profile), (RuleListForm::Ready { .. }, RuleListForm::Ready { .. })));

        let bad = format!(
            "theme = \"tokyo-night\"\n[[agent.rules]]\ndecision = \"allow\"\nwhen = \"\"\n\n{AGENT}\n[[profiles.rules]]\n{rule}\n[[profiles.rules]]\nname = \"later\"\ndecision = \"maybe\"\nwhen = \"true\"\n"
        );
        let loaded = Config::parse(&bad).expect("it loads");
        assert_eq!(loaded.config.theme, "tokyo-night");
        let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
        let [global, profile] = &lines[..] else { panic!("{lines:?}") };
        assert!(global.starts_with("agent.rules: permission rule 1 (line 2) can't be used: "), "{global}");
        assert_eq!(
            profile,
            "profile \"Agent\": permission rule 2 \"later\" (line 15) can't be used: `decision` is `allow`, `ask`, or `deny`; no rule allows anything until it is fixed"
        );
        let form = loaded.config.rules_form(true, "Agent", None, Vec::new());
        assert!(matches!((&form.global, &form.profile), (RuleListForm::Broken { .. }, RuleListForm::Broken { .. })));
        assert_eq!(form.profile.rules().len(), 1, "its denial goes on");

        // Not a list at all.
        let loaded = Config::parse(&format!("[agent]\nrules = 5\n{AGENT}")).expect("it loads");
        assert_eq!(
            loaded.findings[0].to_string(),
            "agent.rules: the permission rules (line 2) can't be used: `rules` is a list of tables, each `[[agent.rules]]` or `[[profiles.rules]]`; no rule allows anything until it is fixed"
        );
    }

    /// Two profiles may have one name, which is all that a session keeps of
    /// its profile: with rules in either, nobody can say whose a session's
    /// are, so nothing is allowed, and the config line says so. The case
    /// doesn't count.
    #[test]
    fn a_name_that_two_agent_profiles_have_allows_nothing() {
        use brindle_remote_protocol::client::RuleListForm;
        let agent = |name: &str| format!("[[profiles]]\nname = \"{name}\"\ntype = \"agent\"\ncommand = \"agent\"\n");
        let rule = "[[profiles.rules]]\ndecision = \"allow\"\nwhen = 'runs(\"ls\")'\n";
        for text in [
            format!("{}{rule}{}", agent("Agent"), agent("agent")),
            format!("{}{}{rule}", agent("Agent"), agent("agent")),
        ] {
            let loaded = Config::parse(&text).expect("it loads");
            for name in ["Agent", "agent"] {
                let form = loaded.config.rules_form(true, name, None, Vec::new());
                assert!(matches!(&form.profile, RuleListForm::Broken { rules, .. } if rules.is_empty()), "{form:?} of\n{text}");
            }
            let found: Vec<String> = loaded.config.findings().iter().map(ToString::to_string).collect();
            assert_eq!(found, [
                "2 agent profiles are named \"Agent\", so nobody can say whose permission rules a session has; none allows anything until each has its own name"
            ]);
        }
        // None of them has any, and a terminal's name isn't in the way.
        let loaded = Config::parse(&format!("{}{}", agent("Agent"), agent("Agent"))).expect("it loads");
        assert!(loaded.config.findings().is_empty());
        assert!(loaded.config.rules_form(true, "Agent", None, Vec::new()).is_none());
        let loaded = Config::parse(&format!("[[profiles]]\nname = \"Agent\"\n{}{rule}", agent("Agent"))).expect("it loads");
        assert!(loaded.config.findings().is_empty());
        assert_eq!(loaded.config.rules_form(true, "Agent", None, Vec::new()).profile.rules().len(), 1);
    }

    /// A terminal profile's are ignored, as its `options` are; a session of
    /// one, or of a profile that isn't there, gets a broken list.
    #[test]
    fn permission_rules_are_an_agent_profiles_alone() {
        use brindle_remote_protocol::client::RuleListForm;
        let loaded = Config::parse("[[profiles]]\nname = \"work\"\n[[profiles.rules]]\ndecision = \"later\"\n").expect("it loads");
        let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
        assert_eq!(lines, ["profile \"work\": rules is ignored: only an agent profile takes it"]);
        for name in ["work", "gone"] {
            let form = loaded.config.rules_form(true, name, None, Vec::new());
            assert!(matches!(form.profile, RuleListForm::Broken { .. }), "{name}");
        }
    }

    /// agents-option-defaults 4.1: an agent profile's starting values, in
    /// the table's sorted order.
    #[test]
    fn an_agent_profile_takes_starting_option_values() {
        let loaded = Config::parse(&format!("{AGENT}options = {{ mode = \"plan\", model = \"Sonnet\", fast = true }}"))
            .expect("it loads");
        assert!(loaded.findings.is_empty(), "{:?}", loaded.findings);
        let options: Vec<(&str, &OptionSetting)> =
            loaded.config.profiles[0].options.iter().map(|(key, value)| (key.as_str(), value)).collect();
        assert_eq!(
            options,
            [
                ("fast", &OptionSetting::Flag(true)),
                ("mode", &OptionSetting::Text("plan".into())),
                ("model", &OptionSetting::Text("Sonnet".into())),
            ]
        );
        // A profile without the key has none.
        assert!(parsed(AGENT).expect("it loads").profiles[0].options.is_empty());
    }

    #[test]
    fn a_starting_value_of_another_type_or_past_the_bounds_is_an_error_naming_the_profile() {
        for value in ["3", "1.5", "[\"plan\"]", "{ a = 1 }"] {
            let error = parsed(&format!("{AGENT}options = {{ model = {value} }}")).unwrap_err();
            let text = format!("{error:#}");
            assert!(text.contains("a string or true/false"), "{value}: {text}");
            assert!(text.contains("options"), "{value}: {text}");
        }
        let many: Vec<String> = (0..=32).map(|n| format!("o{n} = true")).collect();
        let cases = [
            (format!("options = {{ {} }}", many.join(", ")), "options has 33 entries; at most 32 are allowed"),
            ("options = { \"\" = \"plan\" }".to_owned(), "options has an empty key"),
            (format!("options = {{ mode = \"{}\" }}", "p".repeat(1025)), "options has a key or value over 1 KiB"),
            (format!("options = {{ {} = true }}", "m".repeat(1025)), "options has a key or value over 1 KiB"),
            ("options = { mode = \"pl\\u001ban\" }".to_owned(), "options has a key or value holding a control character"),
            ("options = { \"mo\\nde\" = true }".to_owned(), "options has a key or value holding a control character"),
        ];
        for (line, why) in cases {
            let error = parsed(&format!("{AGENT}{line}")).unwrap_err();
            assert_eq!(format!("{error:#}"), format!("profile \"Agent\": {why}"), "{line}");
        }
        // At the bounds it loads.
        let line = format!("options = {{ {} = \"{}\" }}", "m".repeat(1024), "é".repeat(512));
        assert!(parsed(&format!("{AGENT}{line}")).is_ok());
    }

    #[test]
    fn a_terminal_profiles_starting_values_are_ignored_and_said() {
        let loaded = Config::parse("[[profiles]]\nname = \"work\"\noptions = { mode = \"plan\" }").expect("it loads");
        let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
        assert_eq!(lines, ["profile \"work\": options is ignored: only an agent profile takes it"]);
    }

    /// `agents-option-memory` 2.5: `remember_options` is an agent
    /// profile's boolean, off when absent; another type is an error at its
    /// line, and a terminal profile's is ignored and said.
    #[test]
    fn an_agent_profile_can_remember_its_options() {
        let agent = |extra: &str| parsed(&format!("{AGENT}{extra}")).map(|mut config| config.profiles.remove(0));
        assert!(!agent("").unwrap().remember_options);
        assert!(agent("remember_options = true").unwrap().remember_options);
        assert!(!agent("remember_options = false").unwrap().remember_options);
        let error = format!("{:#}", agent("remember_options = \"yes\"").unwrap_err());
        assert!(error.contains("remember_options") && error.contains("line 5"), "{error}");
        let loaded = Config::parse("[[profiles]]\nname = \"work\"\nremember_options = true").expect("it loads");
        let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
        assert_eq!(lines, ["profile \"work\": remember_options is ignored: only an agent profile takes it"]);
        let loaded = Config::parse("[[profiles]]\nname = \"work\"\nremember_options = false").expect("it loads");
        assert!(loaded.findings.is_empty(), "off is the default: nothing ignored");
    }

    /// `agents-billing-plan` 4.1: an agent profile's `billing` is `auto`
    /// unless it says `subscription` or `api`; another value is a finding
    /// that names the profile, read as `auto`, and never stops the file
    /// loading; a terminal profile's is ignored and said.
    #[test]
    fn an_agent_profile_says_how_its_agent_is_paid_for() {
        let agent = |extra: &str| {
            let text = format!("[[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"x\"\n{extra}");
            let loaded = Config::parse(&text).expect("it loads");
            let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
            (loaded.config.profiles[0].billing(), lines)
        };
        assert_eq!(agent(""), (ProfileBilling::Auto, vec![]));
        assert_eq!(agent("billing = \"auto\""), (ProfileBilling::Auto, vec![]));
        assert_eq!(agent("billing = \"subscription\""), (ProfileBilling::Subscription, vec![]));
        assert_eq!(agent("billing = \"api\""), (ProfileBilling::Api, vec![]));
        let said = "profile \"Claude\": billing \"free\" must be `auto`, `subscription` or `api`, using `auto`";
        assert_eq!(agent("billing = \"free\""), (ProfileBilling::Auto, vec![said.to_string()]));
        let (billing, lines) = agent("billing = true");
        assert_eq!(billing, ProfileBilling::Auto);
        assert_eq!(lines, ["profile \"Claude\": billing true must be `auto`, `subscription` or `api`, using `auto`"]);
        let (_, lines) = agent(&format!("billing = \"{}\"", "x".repeat(200)));
        assert!(lines[0].len() < 140, "a long value is cut: {}", lines[0]);
        let loaded = Config::parse("[[profiles]]\nname = \"Shell\"\nbilling = \"api\"").expect("it loads");
        let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
        assert_eq!(lines, ["profile \"Shell\": billing is ignored: only an agent profile takes it"]);
        let mut profile = Profile::with_kind(ProfileKind::Agent, "Mine");
        profile.set_billing(ProfileBilling::Api);
        assert_eq!(profile.billing(), ProfileBilling::Api);
        profile.set_billing(ProfileBilling::Auto);
        assert_eq!((profile.billing(), profile.billing_key), (ProfileBilling::Auto, None));
    }

    /// `agents-client-terminals` decision 1: an agent profile offers its
    /// agent terminals unless it says not to; a terminal profile can't say.
    #[test]
    fn an_agent_profile_says_whether_its_agent_runs_commands() {
        let agent = |extra: &str| {
            let text = format!("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"x\"\n{extra}");
            parsed(&text).unwrap().profiles.remove(0)
        };
        assert!(agent("").terminals());
        assert!(agent("terminals = true").terminals());
        assert!(!agent("terminals = false").terminals());
        assert!(parsed("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"x\"\nterminals = \"no\"").is_err());
        let error = parsed("[[profiles]]\nname = \"Shell\"\nterminals = false").unwrap_err();
        assert_eq!(format!("{error:#}"), "profile \"Shell\": `terminals` applies only to agent profiles");
    }

    /// `profiles-ask-directory` decision 1: `ask_cwd` absent, `true` and
    /// `false` are the three choices, on either kind of profile; anything
    /// but a boolean is an error naming the key.
    #[test]
    fn a_profile_says_whether_it_asks_for_its_directory() {
        let profile = |kind: &str, extra: &str| {
            let text = format!("[[profiles]]\nname = \"P\"\ntype = \"{kind}\"\ncommand = \"x\"\n{extra}");
            parsed(&text).unwrap().profiles.remove(0)
        };
        for kind in ["terminal", "agent"] {
            assert_eq!(profile(kind, "").ask_cwd, AskCwd::KindDefault);
            assert_eq!(profile(kind, "ask_cwd = true").ask_cwd, AskCwd::Always);
            assert_eq!(profile(kind, "ask_cwd = false").ask_cwd, AskCwd::Never);
        }
        let error = parsed("[[profiles]]\nname = \"P\"\nask_cwd = \"yes\"").unwrap_err();
        assert!(format!("{error:#}").contains("ask_cwd"), "{error:#}");
        for ask in [AskCwd::KindDefault, AskCwd::Always, AskCwd::Never] {
            assert_eq!(AskCwd::from_key(ask.key()), ask);
        }
    }

    /// `agents-shared-process` decision 15: an agent profile's zones share
    /// an agent process unless it says not to; a terminal profile can't say.
    #[test]
    fn an_agent_profile_says_whether_its_zones_share_an_agent_process() {
        let agent = |extra: &str| {
            let text = format!("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"x\"\n{extra}");
            parsed(&text).unwrap().profiles.remove(0)
        };
        assert!(agent("").share_process());
        assert!(agent("share_process = true").share_process());
        assert!(!agent("share_process = false").share_process());
        assert!(parsed("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"x\"\nshare_process = 1").is_err());
        let error = parsed("[[profiles]]\nname = \"Shell\"\nshare_process = false").unwrap_err();
        assert_eq!(format!("{error:#}"), "profile \"Shell\": `share_process` applies only to agent profiles");
        let mut profile = Profile::with_kind(ProfileKind::Agent, "Mine");
        profile.set_share_process(Some(false));
        assert!(!profile.share_process());
        profile.set_share_process(None);
        assert!(profile.share_process());
    }

    /// `agents-mcp-server` decision 15: an agent profile's agents get
    /// Brindle's tools unless it says not to, and a profile written before the
    /// key existed reads as on; a terminal profile can't say.
    #[test]
    fn an_agent_profile_says_whether_its_agents_get_brindles_tools() {
        let agent = |extra: &str| {
            let text = format!("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"x\"\n{extra}");
            parsed(&text).unwrap().profiles.remove(0)
        };
        assert!(agent("").brindle_tools(), "an old profile without the key is on");
        assert!(agent("brindle_tools = true").brindle_tools());
        assert!(!agent("brindle_tools = false").brindle_tools());
        assert!(parsed("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"x\"\nbrindle_tools = 1").is_err());
        let error = parsed("[[profiles]]\nname = \"Shell\"\nbrindle_tools = false").unwrap_err();
        assert_eq!(format!("{error:#}"), "profile \"Shell\": `brindle_tools` applies only to agent profiles");
        let mut profile = Profile::with_kind(ProfileKind::Agent, "Mine");
        profile.set_brindle_tools(Some(false));
        assert!(!profile.brindle_tools());
        profile.set_brindle_tools(None);
        assert!(profile.brindle_tools());
    }

    /// The mappings a scope's table holds, as text.
    fn mappings(table: &SecretsTable) -> Vec<(String, String)> {
        table.map().to_strings().into_iter().collect()
    }

    /// `secrets-editors-and-global-switch` 1.3: `global_secrets` is a list
    /// of names, a remote's and a profile's `secrets` are read as mappings,
    /// absent being none.
    #[test]
    fn secrets_are_read_at_each_scope() {
        let config = parsed(
            "global_secrets = [\"GITHUB_TOKEN\", \"GITHUB_TOKEN\", \"_X\"]\n\n\
             [remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\nsecrets = { OPENAI_API_KEY = \"openai-work\" }\n\n\
             [[profiles]]\nname = \"home\"\nremote = \"a8\"\nsecrets = { OPENAI_API_KEY = \"openai-personal\" }\n\n\
             [[profiles]]\nname = \"plain\"\n",
        )
        .unwrap();
        let global: Vec<&str> = config.global_secrets.list().iter().map(|g| g.name().as_str()).collect();
        assert_eq!(global, ["GITHUB_TOKEN", "_X"], "a name listed twice counts once");
        assert_eq!(config.global_secrets.map().to_strings().get("GITHUB_TOKEN").map(String::as_str), Some("GITHUB_TOKEN"));
        let a8 = config.remote(&RemoteName::new("a8").unwrap()).unwrap();
        assert_eq!(mappings(&a8.secrets), [("OPENAI_API_KEY".into(), "openai-work".into())]);
        assert_eq!(mappings(&config.profiles[0].secrets), [("OPENAI_API_KEY".into(), "openai-personal".into())]);
        assert!(config.profiles[1].secrets.is_empty());
        assert!(parsed("").unwrap().global_secrets.is_empty());
        // Review S5 of `secrets-unlock-on-request`: any scope's mapping
        // counts.
        assert!(config.maps_secrets());
        assert!(!parsed("").unwrap().maps_secrets());
        for scope in [
            "[remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\nsecrets = { K = \"k\" }\n",
            "[[profiles]]\nname = \"p\"\nsecrets = { K = \"k\" }\n",
            "global_secrets = [\"K\"]\n",
        ] {
            assert!(parsed(scope).unwrap().maps_secrets(), "{scope}");
        }
    }

    /// `configuration`'s "Value instead of a name" for a remote's and a
    /// profile's table: a value that isn't a name is an error naming the
    /// variable and the scope, and holds no value; so is an invalid name or
    /// variable.
    #[test]
    fn a_secrets_entry_that_isnt_a_mapping_is_an_error_naming_scope_and_variable() {
        let remote = "[remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\nsecrets = { KEY = \"no/slash\" }";
        let error = format!("{:#}", parsed(remote).unwrap_err());
        assert!(error.starts_with("remote \"a8\": secrets: `KEY`"), "{error}");
        let profile = "[[profiles]]\nname = \"codex\"\nsecrets = { KEY = [\"a\"] }";
        let error = format!("{:#}", parsed(profile).unwrap_err());
        assert!(error.starts_with("profile \"codex\": secrets: `KEY`"), "{error}");
        let value = "[[profiles]]\nname = \"codex\"\nsecrets = { KEY = { value = \"ghp_1\" } }";
        let error = format!("{:#}", parsed(value).unwrap_err());
        assert!(error.starts_with("profile \"codex\": secrets: `KEY`") && !error.contains("ghp_1"), "{error}");
    }

    /// `configuration`'s "Name that isn't a variable": an entry that isn't a
    /// global secret is an error naming it in `global_secrets`.
    #[test]
    fn a_global_secret_that_isnt_a_variable_name_is_an_error_naming_it() {
        let error = format!("{:#}", parsed("global_secrets = [\"openai-work\"]").unwrap_err());
        assert!(error.starts_with("global_secrets: `openai-work`: a global secret's name must be a variable name"), "{error}");
        let error = format!("{:#}", parsed("global_secrets = [3]").unwrap_err());
        assert!(error.starts_with("global_secrets: `3`: must be a secret's name, not a integer"), "{error}");
        let error = format!("{:#}", parsed("global_secrets = [\"a b\"]").unwrap_err());
        assert!(error.contains("`a b`"), "{error}");
    }

    /// The README's secrets example parses as it is written, and maps a
    /// global secret, a remote's and a profile's.
    #[test]
    fn the_readmes_secrets_example_parses() {
        let readme = include_str!("../README.md");
        let from = readme.find("```toml\nglobal_secrets").expect("the example");
        let block = &readme[from + "```toml\n".len()..];
        let example = &block[..block.find("```").expect("its end")];
        let loaded = Config::parse(example).unwrap_or_else(|e| panic!("{e:#}\n{example}"));
        assert!(loaded.config.global_secrets.lists("GITHUB_TOKEN"));
        assert!(loaded.config.maps_secrets());
        assert!(loaded.findings.is_empty(), "{:?}", loaded.findings);
        assert_eq!(loaded.config.profiles.iter().find(|p| p.name == "home").map(|p| p.secrets.map().iter().count()), Some(1));
    }

    /// `agents-permission-rules` 6.4: every rule that the README shows can be
    /// used, and isn't one that Brindle warns of, but for an MCP server's name,
    /// which can't be proved; and what isn't protected says that links aren't
    /// followed.
    #[test]
    fn the_readmes_permission_rules_can_be_used() {
        use brindle_remote_protocol::client::RuleDecision;
        let readme = include_str!("../README.md");
        let section = &readme[readme.find("#### Permission rules\n").expect("the section")..];
        let section = &section[..section.find("\n### ").expect("its end")];
        let block = |language: &str| {
            let from = section.find(&format!("```{language}\n")).expect("the example") + "```\n".len() + language.len();
            &section[from..from + section[from..].find("```").expect("its end")]
        };
        let loaded = Config::parse(block("toml")).expect("it loads");
        assert!(loaded.findings.is_empty() && loaded.rule_warnings.is_empty(), "{:?} {:?}", loaded.findings, loaded.rule_warnings);
        let form = loaded.config.rules_form(true, "Claude", None, Vec::new());
        let decisions = |list: &brindle_remote_protocol::client::RuleListForm| list.rules().iter().map(|rule| rule.decision).collect::<Vec<_>>();
        assert_eq!(decisions(&form.global), [RuleDecision::Deny, RuleDecision::Ask]);
        assert_eq!(decisions(&form.profile), [RuleDecision::Allow; 2]);

        // The reference has rules that hold back, and more filters.
        let reference = include_str!("../docs/permission-rules.md");
        let example = |language: &str| {
            let from = reference.find(&format!("```{language}\n")).expect("the example") + "```\n".len() + language.len();
            &reference[from..from + reference[from..].find("```").expect("its end")]
        };
        let held = Config::parse(example("toml")).expect("it loads");
        assert!(held.findings.is_empty() && held.rule_warnings.is_empty(), "{:?} {:?}", held.findings, held.rule_warnings);
        assert_eq!(decisions(&held.config.rules_form(true, "Claude", None, Vec::new()).global), [RuleDecision::Deny, RuleDecision::Ask]);

        let filters: Vec<&str> = example("jq").lines().collect();
        assert!(filters.len() >= 5, "{filters:?}");
        for filter in filters {
            let filter_read = brindle_rules::Filter::read(filter).unwrap_or_else(|why| panic!("{filter}: {why}"));
            let warnings = brindle_rules::lint(brindle_rules::Decision::Allow, &filter_read);
            let is_server = |warning: &brindle_rules::Warning| warning.to_string().contains("can give a server this name");
            assert!(warnings.iter().all(is_server), "{filter}: {warnings:?}");
            assert_eq!(warnings.len(), usize::from(filter.contains(".mcp.server")), "{filter}");
        }
        assert!(section.contains("`inside` doesn't follow links"));
    }

    /// The third review's S4: each of them does what it is called, for every
    /// way of writing what its name promises.
    #[test]
    fn the_readmes_permission_rules_do_what_they_are_called() {
        use brindle_rules::{Asked, Decision, Facts, ListForm, Location, McpTool, Offered, OptionKind, PatternSaid, Reading, Request, RuleForm, RuleSet, Shell, ShellSaid, ToolKind, Verdict, decide};
        let readme = include_str!("../README.md");
        let section = &readme[readme.find("#### Permission rules\n").expect("the section")..];
        let block = |language: &str| {
            let from = section.find(&format!("```{language}\n")).expect("the example") + "```\n".len() + language.len();
            &section[from..from + section[from..].find("```").expect("its end")]
        };
        let once = |id: &str, kind| Offered { kind, id: Some(id.into()) };
        let facts = |kind| Facts {
            reading: Reading::Whole,
            asked: Asked::ForTheFirstTime,
            title: "t".into(),
            kind,
            earlier_kind: None,
            raw_input: None,
            earlier_input: None,
            terminal: None,
            shell: ShellSaid::ByTheTool(Shell::Unknown),
            pattern: PatternSaid::MayBePaths,
            locations: Vec::new(),
            changes: Vec::new(),
            mcp: None,
            earlier_mcp: None,
            options: vec![once("yes", OptionKind::AllowOnce), once("no", OptionKind::RejectOnce)],
            profile: "Claude".into(),
            cwd: "/w".into(),
            worktrees: Vec::new(),
            host: "local".into(),
            own: vec!["/home/u/.config/brindle".into()],
        };
        let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).expect("an input");
        let input = |key: &str, value: &str| Some(json(&format!("{{{key:?}: {value:?}}}")));
        let runs = |command: &str| Facts { raw_input: input("command", command), ..facts(ToolKind::Execute) };
        let of = |kind, path: &str| Facts { raw_input: input("file_path", path), locations: vec![Location { path: path.into(), line: None }], ..facts(kind) };
        let word = |set: &RuleSet, facts: Facts| match decide(set, &Request::new(facts)).verdict {
            Verdict::Allow { rule, .. } => format!("allow {}", rule.name.as_deref().unwrap_or("-")),
            Verdict::Deny { rule, .. } => format!("deny {}", rule.name.as_deref().unwrap_or("-")),
            Verdict::Person(_) => "ask".to_owned(),
        };

        let form = Config::parse(block("toml")).expect("it loads").config.rules_form(true, "Claude", None, Vec::new());
        let list = |list: &brindle_remote_protocol::client::RuleListForm| {
            use brindle_remote_protocol::client::RuleDecision;
            let rule = |rule: &brindle_remote_protocol::client::RuleForm| RuleForm {
                number: rule.number,
                name: rule.name.clone(),
                decision: match rule.decision {
                    RuleDecision::Allow => Decision::Allow,
                    RuleDecision::Ask => Decision::Ask,
                    RuleDecision::Deny => Decision::Deny,
                },
                when: rule.when.clone(),
            };
            ListForm::Ready(list.rules().iter().map(rule).collect())
        };
        let (set, faults) = RuleSet::compile(list(&form.global), list(&form.profile));
        assert!(faults.is_empty(), "{faults:?}");
        for command in [
            "rm x", "rm -r x", "rm -rf x", "rm -fr x", "rm -Rf x", "rm -r -f x", "rm -f -R x", "rm --recursive x", "RM x", "/bin/rm x", "sudo rm -rf x",
            "cargo test && rm -rf ~", "cd x; rm -r y", "find . -exec rm {} +", "git rm x",
        ] {
            assert_eq!(word(&set, runs(command)), "deny no rm", "{command}");
        }
        for command in ["git push", "git push --force", "git -C x push origin main", "cd x && git push"] {
            assert_eq!(word(&set, runs(command)), "ask", "{command}");
        }
        for command in ["cargo test", "cargo test -q", "cargo test --workspace -- name"] {
            assert_eq!(word(&set, runs(command)), "allow tests", "{command}");
        }
        for command in ["cargo testify", "cargo build", "cargo test; ls", "cargo test && ls", "cargo test > x", "cargo test $(ls)", "cargo test push"] {
            assert_eq!(word(&set, runs(command)), "ask", "{command}");
        }
        assert_eq!(word(&set, of(ToolKind::Edit, "/w/src/a.rs")), "allow -");
        for path in ["/etc/x", "/w/../etc/x", "/w/.git/config", "/w/.envrc", "/w2/a", "~/x"] {
            assert_eq!(word(&set, of(ToolKind::Edit, path)), "ask", "{path}");
        }
        assert_eq!(word(&set, of(ToolKind::Read, "/w/src/a.rs")), "ask");

        let elsewhere = |command: &str, cwd: &str| Facts { raw_input: Some(json(&format!("{{\"command\": {command:?}, \"cwd\": {cwd:?}}}"))), ..facts(ToolKind::Execute) };
        let mcp = |tool: &str| Facts {
            raw_input: Some(json("{\"q\": 1}")),
            mcp: Some(McpTool { server: "github".into(), tool: tool.into() }),
            ..facts(ToolKind::Other)
        };
        let fetch = |url: &str| Facts { raw_input: input("url", url), ..facts(ToolKind::Fetch) };
        const TAIL: &str = "cargo test 2>&1 | tail -20";
        let web = Facts { raw_input: input("query", "serde derive"), ..facts(ToolKind::Fetch) };
        let search = |path: &str| Facts { raw_input: Some(json(&format!("{{\"pattern\": \"needle\", \"path\": {path:?}}}"))), ..facts(ToolKind::Search) };
        let cases: [(Vec<Facts>, Vec<Facts>); 7] = [
            (vec![runs(TAIL), elsewhere(TAIL, "/w")], vec![elsewhere(TAIL, "/etc"), runs("cargo test 2>&1 | tail -21")]),
            (vec![of(ToolKind::Read, "/w/a")], vec![of(ToolKind::Read, "/etc/x"), of(ToolKind::Edit, "/w/a")]),
            (vec![mcp("list_issues")], vec![mcp("create_issue")]),
            (vec![fetch("https://docs.rs/serde")], vec![fetch("https://docs.rs.example.com/"), fetch("http://docs.rs/")]),
            (vec![web], vec![fetch("https://docs.rs/serde")]),
            (vec![search("/usr/include")], vec![search("/usr"), search("/usr/include/../lib"), of(ToolKind::Read, "/usr/include")]),
            (vec![runs("make"), runs("make all")], vec![Facts { host: "box".into(), ..runs("make") }, runs("make; ls")]),
        ];
        let reference = include_str!("../docs/permission-rules.md");
        let from = reference.find("```jq\n").expect("the filters") + "```jq\n".len();
        let filters: Vec<&str> = reference[from..from + reference[from..].find("```").expect("its end")].lines().collect();
        assert_eq!(filters.len(), cases.len());
        for (filter, (allowed, asked)) in filters.into_iter().zip(cases) {
            let rule = RuleForm { number: 1, name: None, decision: Decision::Allow, when: filter.into() };
            let (set, _) = RuleSet::compile(ListForm::Ready(vec![rule]), ListForm::Ready(Vec::new()));
            for (facts, expected) in allowed.into_iter().map(|facts| (facts, "allow -")).chain(asked.into_iter().map(|facts| (facts, "ask"))) {
                assert_eq!(word(&set, facts.clone()), expected, "{filter}: {facts:?}");
            }
        }
    }

    /// `configuration`'s "Old table": the config loads, the table maps
    /// nothing, and a finding names `[secrets]` and `global_secrets`.
    #[test]
    fn the_old_global_secrets_table_is_a_finding_and_maps_nothing() {
        let loaded = Config::parse("theme = \"gruvbox-dark\"\n\n[secrets]\nGITHUB_TOKEN = \"github\"\n\n[[profiles]]\nname = \"p\"\n").unwrap();
        assert!(loaded.config.global_secrets.is_empty() && !loaded.config.maps_secrets());
        assert_eq!(loaded.config.theme, "gruvbox-dark");
        let line = loaded.findings.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
        assert!(line.contains("[secrets] is ignored") && line.contains("global_secrets"), "{line}");
        // Whatever it holds, so the rest of the config still loads.
        assert!(Config::parse("[secrets]\nA = 1\n").is_ok());
        let none = Config::parse("global_secrets = [\"A\"]\n").unwrap();
        assert!(none.findings.is_empty());
    }

    /// `configuration`'s "Both in one scope": a profile variable in both
    /// `env` and `secrets` is an error naming the profile and the variable.
    #[test]
    fn a_variable_in_both_env_and_secrets_of_a_profile_is_an_error() {
        let text = "[[profiles]]\nname = \"codex\"\nenv = { OPENAI_API_KEY = \"x\" }\nsecrets = { OPENAI_API_KEY = \"openai\" }";
        let error = format!("{:#}", parsed(text).unwrap_err());
        assert_eq!(error, "profile \"codex\": `OPENAI_API_KEY` is in both `env` and `secrets`");
        // A plain value over a global mapping is no clash: scopes layer.
        assert!(parsed("global_secrets = [\"MODEL_KEY\"]\n\n[[profiles]]\nname = \"test\"\nenv = { MODEL_KEY = \"fake\" }").is_ok());
    }

    /// 1.1: the profile's `type` and its remote target's live apart: the
    /// target's `type` is inside the remote's table.
    #[test]
    fn an_agent_profile_takes_a_remote_target() {
        let config = parsed(
            r#"
            [remotes.A8]
            type = "ssh"
            host = "A8"

            [[profiles]]
            name = "A8 agent"
            type = "agent"
            command = "agent-acp"
            remote = "A8"
            "#,
        )
        .unwrap();
        let profile = &config.profiles[0];
        assert_eq!(profile.kind(), ProfileKind::Agent);
        assert!(matches!(config.profile_remote(profile), ProfileRemote::Remote(_, remote)
            if matches!(&remote.target, RemoteTarget::Ssh { host, .. } if host == "A8")));
    }

    /// 1.2: an agent profile reads `[<remote> · ]agent · <command>`; a
    /// terminal profile's description is unchanged.
    #[test]
    fn an_agent_profile_describes_its_command() {
        let config = parsed(
            r#"
            [[profiles]]
            name = "Local"
            type = "agent"
            command = "agent-acp"
            args = ["--stdio"]

            [[profiles]]
            name = "Remote"
            type = "agent"
            command = "agent-acp"
            remote = "A8"

            [[profiles]]
            name = "Box"
            type = "agent"
            command = "agent-acp"
            remote = "rust-box"

            [[profiles]]
            name = "Shell"

            [[profiles]]
            name = "Top"
            command = "htop"
            remote = "A8"
            "#,
        )
        .unwrap();
        let descriptions: Vec<String> = config.profiles.iter().map(Profile::description).collect();
        assert_eq!(
            descriptions,
            [
                "agent · agent-acp",
                "A8 · agent · agent-acp",
                "rust-box · agent · agent-acp",
                "default shell",
                "A8 · htop",
            ]
        );
    }

    #[test]
    fn the_removed_tmux_keys_still_load() {
        // Any old value loads, with no error for the banner, and one finding
        // per key; profile keys name their profile.
        let text = r#"
            tmux_session_end = 7

            [[profiles]]
            name = "work"
            tmux = "plain"
            tmux_session = ["not", "a", "name"]
            tmux_args = { odd = true }
            "#;
        let findings = findings_of(text);
        let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[0].starts_with("tmux_session_end is ignored"), "{lines:?}");
        for (line, key) in lines[1..].iter().zip(["tmux", "tmux_session", "tmux_args"]) {
            assert!(line.starts_with(&format!("profile \"work\": {key} is ignored")), "{line}");
        }
        assert!(lines[1].contains("command = \"tmux\""), "{}", lines[1]);
        // The profile runs the default shell, not tmux.
        let work = &parsed(text).unwrap().profiles[0];
        assert_eq!(work.command, None);
        assert_eq!(work.description(), "default shell");
        for old in ["tmux_session_end = \"ask\"", "tmux_session_end = \"shell\""] {
            assert_eq!(findings_of(old).len(), 1, "{old}");
        }
    }

    #[test]
    fn a_removed_key_is_a_finding() {
        let findings = findings_of("restore_session = true\n[[profiles]]\nname = \"w\"\ntmux = 1");
        let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("restore_session is ignored: "), "{lines:?}");
        assert!(lines[1].starts_with("profile \"w\": tmux is ignored: "), "{lines:?}");
    }

    /// `remotes-named` 6.2: the default config's commented remote examples,
    /// uncommented, load with no finding as the remotes and profiles they
    /// describe.
    #[test]
    fn the_default_configs_remote_examples_load_when_uncommented() {
        let start = DEFAULT_CONFIG.find("# Remotes are named tables").expect("the remote examples");
        let end = start + DEFAULT_CONFIG[start..].find("# ----").expect("the examples' end");
        let toml: String = DEFAULT_CONFIG[start..end]
            .lines()
            .map(|line| line.strip_prefix("# ").or_else(|| line.strip_prefix('#')).unwrap_or(line))
            .filter(|line| {
                line.starts_with('[')
                    || line.split_once(" = ").is_some_and(|(key, _)| key.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
            })
            .map(|line| format!("{line}\n"))
            .collect();
        let config = parsed(&toml).unwrap();
        assert!(config.findings().is_empty(), "{:?}", config.findings());
        let names: Vec<&str> = config.remotes.keys().map(RemoteName::as_str).collect();
        assert_eq!(names, ["devbox", "server"]);
        let remote_of = |profile: &Profile| match config.profile_remote(profile) {
            ProfileRemote::Remote(name, _) => Some(name.as_str().to_string()),
            ProfileRemote::Local | ProfileRemote::Unusable(_) => None,
        };
        let on: Vec<(&str, Option<String>)> = config.profiles.iter().map(|p| (p.name.as_str(), remote_of(p))).collect();
        assert_eq!(on, [("remote shell", Some("server".into())), ("dev container", Some("devbox".into()))]);
    }

    #[test]
    fn a_valid_config_has_no_findings() {
        assert!(findings_of("").is_empty());
        assert!(findings_of(DEFAULT_CONFIG).is_empty());
        assert!(findings_of("theme = \"mine\"\n[themes.mine]\nbackground = \"#000000\"").is_empty());
        assert!(findings_of("[font]\nsize = 4\nline_height = 3.0").is_empty());
        assert!(findings_of("[[profiles]]\nname = \"w\"\ntheme = \"tokyo-night\"").is_empty());
    }

    #[test]
    fn a_clamped_font_size_is_a_finding() {
        let loaded = Config::parse("[font]\nsize = 200").unwrap();
        assert_eq!(loaded.config.font.size, 96.0);
        assert_eq!(loaded.findings, [ConfigFinding::Clamped { key: "font.size", given: 200.0, used: 96.0 }]);
        assert_eq!(loaded.findings[0].to_string(), "font.size 200 is out of range, using 96");
        let loaded = Config::parse("[font]\nsize = 1").unwrap();
        assert_eq!(loaded.findings, [ConfigFinding::Clamped { key: "font.size", given: 1.0, used: 4.0 }]);
    }

    #[test]
    fn a_clamped_line_height_is_a_finding() {
        let loaded = Config::parse("[font]\nline_height = 9.5").unwrap();
        assert_eq!(loaded.config.font.line_height, 3.0);
        assert_eq!(loaded.findings, [ConfigFinding::Clamped { key: "font.line_height", given: 9.5, used: 3.0 }]);
        assert_eq!(loaded.findings[0].to_string(), "font.line_height 9.5 is out of range, using 3");
    }

    #[test]
    fn an_unknown_theme_is_a_finding() {
        let loaded = Config::parse("theme = \"tokyonight\"").unwrap();
        assert_eq!(loaded.config.findings(), [ConfigFinding::UnknownTheme { name: "tokyonight".into(), profile: None }]);
        assert_eq!(loaded.config.findings()[0].to_string(), "unknown theme \"tokyonight\", using brindle-dark");
    }

    #[test]
    fn an_unknown_profile_theme_names_the_profile() {
        let config = parsed("[[profiles]]\nname = \"Work\"\ntheme = \"gruvbox\"\n[[profiles]]\nname = \"Ok\"\ntheme = \"gruvbox-dark\"")
            .unwrap();
        let findings = config.findings();
        assert_eq!(findings, [ConfigFinding::UnknownTheme { name: "gruvbox".into(), profile: Some("Work".into()) }]);
        assert_eq!(findings[0].to_string(), "unknown theme \"gruvbox\" (profile Work), using brindle-dark");
    }

    #[test]
    fn each_finding_says_what_was_used() {
        let findings = [
            ConfigFinding::UnknownTheme { name: "x".into(), profile: None },
            ConfigFinding::Clamped { key: "font.size", given: 200.0, used: 96.0 },
            ConfigFinding::DefaultNotWritten { path: PathBuf::from("/c/config.toml"), error: "denied".into() },
        ];
        let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
        assert!(lines[0].ends_with("using brindle-dark"), "{}", lines[0]);
        assert!(lines[1].ends_with("using 96"), "{}", lines[1]);
        assert!(lines[2].contains("/c/config.toml") && lines[2].ends_with("denied"), "{}", lines[2]);
    }

    #[test]
    fn no_error_and_no_findings_is_no_line() {
        assert_eq!(config_line(None, &[], &[]), None);
    }

    #[test]
    fn findings_are_joined_after_an_error() {
        let findings = [
            ConfigFinding::Clamped { key: "font.size", given: 200.0, used: 96.0 },
            ConfigFinding::UnknownTheme { name: "x".into(), profile: None },
        ];
        assert_eq!(
            config_line(Some("bad key"), &findings, &[]).as_deref(),
            Some("Config error (using defaults): bad key; font.size 200 is out of range, using 96; unknown theme \"x\", using brindle-dark")
        );
        assert_eq!(
            config_line(None, &findings, &[]).as_deref(),
            Some("Config: font.size 200 is out of range, using 96; unknown theme \"x\", using brindle-dark")
        );
        assert_eq!(config_line(Some("bad key"), &[], &[]).as_deref(), Some("Config error (using defaults): bad key"));
    }

    #[test]
    fn notices_come_last() {
        let findings = [ConfigFinding::UnknownTheme { name: "x".into(), profile: None }];
        let notices = ["can't save".to_string()];
        assert_eq!(
            config_line(None, &findings, &notices).as_deref(),
            Some("Config: unknown theme \"x\", using brindle-dark; can't save")
        );
        assert_eq!(
            config_line(Some("e"), &findings, &notices).as_deref(),
            Some("Config error (using defaults): e; unknown theme \"x\", using brindle-dark; can't save")
        );
        // A notice alone isn't a config problem: no `Config:` prefix.
        assert_eq!(config_line(None, &[], &notices).as_deref(), Some("can't save"));
    }

    #[test]
    fn a_default_that_cant_be_written_is_a_finding() {
        let dir = temp_dir("default-unwritable");
        // The temp file `write_replacing` makes beside the config is a
        // directory, so the write fails while the file reads as missing
        // (a read-only directory would do, but not for root).
        let path = dir.join("config.toml");
        std::fs::create_dir(dir.join(format!("config.toml.{}.tmp", std::process::id()))).unwrap();
        let (config, report) = Config::load_or_default(&path);
        assert_eq!(report.error, None);
        assert_eq!(config.theme, "brindle-dark");
        assert!(
            matches!(report.findings.as_slice(), [ConfigFinding::DefaultNotWritten { path: p, .. }] if *p == path),
            "{:?}",
            report.findings
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn notification_settings() {
        let config = parsed("").unwrap();
        assert_eq!(config.notifications, NotificationConfig::default());
        assert!(config.notifications.bell && config.notifications.osc9 && config.notifications.osc777);
        assert!(config.notifications.osc7501 && config.notifications.osc99 && config.notifications.agent);
        let config = parsed("[notifications]\nagent = false").unwrap();
        assert!(!config.notifications.agent);
        assert!(config.notifications.osc7501 && config.notifications.bell);
        let config = parsed("[notifications]\nbell = false\nosc7501 = false\nwhen = \"always\"").unwrap();
        assert!(config.notifications.agent);
        assert!(!config.notifications.bell);
        assert!(config.notifications.osc9 && config.notifications.osc99);
        assert!(!config.notifications.osc7501);
        assert_eq!(config.notifications.when, NotifyWhen::Always);
        let config = parsed("[notifications]\nosc99 = false").unwrap();
        assert!(!config.notifications.osc99);
        assert!(config.notifications.osc9 && config.notifications.osc777 && config.notifications.osc7501);
        assert!(parsed("[notifications]\nwhen = \"sometimes\"").is_err());
        assert!(parsed("[notifications]\nsound = true").is_err());
    }

    /// `settings-agent-profiles` 1.1: the dialog's check and the config's
    /// agree on every bound: 1 KiB exactly passes, one byte over and a
    /// control character fail, in a key and in a text value.
    #[test]
    fn option_text_problem_agrees_with_the_configs_checks() {
        use brindle_remote_protocol::client::MAX_STARTING_TEXT;
        let cases: [(String, Option<OptionTextProblem>); 5] = [
            ("p".repeat(MAX_STARTING_TEXT), None),
            ("p".repeat(MAX_STARTING_TEXT + 1), Some(OptionTextProblem::TooLong)),
            ("pl\u{1b}an".into(), Some(OptionTextProblem::ControlCharacter)),
            ("plan mode".into(), None),
            (format!("{}\u{1b}", "p".repeat(MAX_STARTING_TEXT)), Some(OptionTextProblem::TooLong)),
        ];
        for (text, problem) in cases {
            assert_eq!(option_text_problem(&text), problem, "{:?}", text.len());
            let value = format!("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"a\"\noptions = {{ mode = {text:?} }}");
            let key = format!("[[profiles]]\nname = \"A\"\ntype = \"agent\"\ncommand = \"a\"\noptions = {{ {text:?} = true }}");
            for toml in [value, key] {
                assert_eq!(parsed(&toml).is_err(), problem.is_some(), "{:?}", text.len());
            }
        }
        assert_eq!(option_text_problem(""), None, "an empty key is the config's own check");
    }

    /// `agents-option-flags` 2.1: one entry's check, which the profile's
    /// `options` and `brindle agent -o` share.
    #[test]
    fn one_entry_is_checked_key_first_then_length_then_control_characters() {
        let text = |text: &str| OptionSetting::Text(text.into());
        let long = "p".repeat(1025);
        let cases = [
            ("mode", text("plan"), None),
            ("fast", OptionSetting::Flag(true), None),
            ("mode", text(""), None),
            ("", text("plan"), Some(OptionEntryProblem::EmptyKey)),
            ("", text(&long), Some(OptionEntryProblem::EmptyKey)),
            ("mode", text(&long), Some(OptionEntryProblem::TooLong)),
            (long.as_str(), OptionSetting::Flag(false), Some(OptionEntryProblem::TooLong)),
            ("mo\u{1b}de", text(&long), Some(OptionEntryProblem::TooLong)),
            ("mode", text("pl\nan"), Some(OptionEntryProblem::ControlCharacter)),
            ("mo\u{7f}de", text("plan"), Some(OptionEntryProblem::ControlCharacter)),
        ];
        for (key, value, problem) in cases {
            assert_eq!(check_option_entry(key, &value), problem, "{key:?} {value:?}");
        }
        assert_eq!(OptionEntryProblem::TooLong.words(), "a key or value over 1 KiB");
    }

    /// `settings-agent-profiles` 1.2.
    #[test]
    fn a_field_reads_as_a_flag_only_when_it_is_exactly_true_or_false() {
        for (field, setting) in [
            ("true", OptionSetting::Flag(true)),
            ("false", OptionSetting::Flag(false)),
            ("True", OptionSetting::Text("True".into())),
            (" true", OptionSetting::Text(" true".into())),
            ("on", OptionSetting::Text("on".into())),
            ("", OptionSetting::Text(String::new())),
        ] {
            assert_eq!(OptionSetting::from_field(field), setting, "{field:?}");
            assert_eq!(OptionSetting::from_field(field).field_text(), field);
        }
        assert_eq!(OptionSetting::Text("true".into()).field_text(), "true", "an untouched text keeps its form");
    }

    /// `settings-agent-profiles` 1.2: a built agent profile passes the
    /// config's checks once it has a command.
    #[test]
    fn a_built_agent_profile_is_one_the_config_accepts_once_it_has_a_command() {
        let mut profile = Profile::with_kind(ProfileKind::Agent, "Mine");
        assert_eq!((profile.kind(), profile.terminals()), (ProfileKind::Agent, true));
        profile.set_terminals(Some(false));
        assert!(!profile.terminals());
        profile.set_terminals(None);
        assert!(profile.terminals());
        let config = Config { profiles: vec![profile.clone()], ..Config::default() };
        assert!(!profile.runnable(), "no command yet");
        profile.command = Some("agent".into());
        assert!(profile.runnable());
        drop(config);
        assert!(parsed("[[profiles]]\nname = \"Mine\"\ntype = \"agent\"\ncommand = \"agent\"").is_ok());
        assert!(parsed("[[profiles]]\nname = \"Mine\"\ntype = \"agent\"").is_err(), "the config refuses no command");
    }

    // agents-tool-content 5.1: the `[agent]` table.

    #[test]
    fn agent_defaults() {
        let defaults = AgentConfig {
            removed_tool_details: false,
            removed_tool_details_when_done: false,
            plan_details: Shown::Closed,
            transcript: Transcript::Normal,
            prompt_suggestions: None,
            attachments_dir: None,
            attachments_keep_days: 14,
            git_command: vec!["git".into()],
            rules: RuleList::default(),
        };
        assert_eq!(AgentConfig::default(), defaults);
        assert_eq!(parsed("").unwrap().agent, defaults);
        assert_eq!(parsed("[agent]").unwrap().agent, defaults);
        assert_eq!(parsed(DEFAULT_CONFIG).unwrap().agent, defaults, "the shipped config says the defaults");
    }

    /// The spec's "Removed tool detail keys" (OpenSpec change
    /// `agents-ui-reference-gaps`, task 5.7): whatever they hold, the rest
    /// of the config loads with no error, and the config line names each
    /// key as removed and ignored, saying a tool call's detail opens in a
    /// sheet.
    #[test]
    fn the_tool_detail_keys_are_removed_and_named() {
        let text = "[agent]\ntool_details = \"open\"\ntool_details_when_done = \"open\"\nplan_details = \"open\"";
        let loaded = Config::parse(text).expect("no error");
        assert_eq!(loaded.config.agent.plan_details, Shown::Open, "the rest loads");
        let lines: Vec<String> = loaded.findings.iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                "agent.tool_details is ignored: a tool call's detail opens in a sheet",
                "agent.tool_details_when_done is ignored: a tool call's detail opens in a sheet",
            ]
        );
        // Any value, even one the keys never took.
        for value in ["true", "\"maybe\"", "3"] {
            let findings = findings_of(&format!("[agent]\ntool_details = {value}"));
            assert_eq!(findings.len(), 1, "{value}");
        }
    }

    /// `agents-transcript-verbosity` 3.1: `[agent] transcript` defaults to
    /// `normal`, takes each of its three values, and names the key and the
    /// values when given another.
    #[test]
    fn agent_transcript_defaults_to_normal_and_takes_its_three_values() {
        assert_eq!(parsed("[agent]").unwrap().agent.transcript, Transcript::Normal);
        for (word, level) in [("quiet", Transcript::Quiet), ("normal", Transcript::Normal), ("verbose", Transcript::Verbose)] {
            let config = parsed(&format!("[agent]\ntranscript = {word:?}")).unwrap();
            assert_eq!(config.agent.transcript, level);
        }
        for bad in ["\"loud\"", "true"] {
            let err = format!("{:#}", parsed(&format!("[agent]\ntranscript = {bad}")).unwrap_err());
            assert!(err.contains("agent.transcript") && err.contains("`quiet`, `normal` or `verbose`"), "{err}");
        }
    }

    /// `server-tray-indicator` 2.6: `[server] tray` is on by default, takes
    /// `false`, names the key for another type, and the table refuses an
    /// unknown key.
    #[test]
    fn server_tray_defaults_on_and_takes_a_bool() {
        assert!(parsed("").unwrap().server.tray);
        assert!(parsed("[server]").unwrap().server.tray);
        assert!(parsed(DEFAULT_CONFIG).unwrap().server.tray);
        assert!(parsed("[server]\ntray = true").unwrap().server.tray);
        assert!(!parsed("[server]\ntray = false").unwrap().server.tray);
        for bad in ["\"auto\"", "1"] {
            let err = format!("{:#}", parsed(&format!("[server]\ntray = {bad}")).unwrap_err());
            assert!(err.contains("server.tray") && err.contains("`true` or `false`"), "{err}");
        }
        let err = format!("{:#}", parsed("[server]\ntrays = false").unwrap_err());
        assert!(err.contains("trays"), "{err}");
    }

    /// `agents-air-extensions` 4.7: `[agent] prompt_suggestions` defaults
    /// to on, takes `false`, and names the key and its values when given
    /// another type.
    #[test]
    fn agent_prompt_suggestions_default_on_and_take_a_bool() {
        let agent = |text: &str| parsed(text).unwrap().agent;
        assert_eq!(agent("[agent]").suggestions(), Suggestions::On);
        assert_eq!(agent(DEFAULT_CONFIG).suggestions(), Suggestions::On);
        assert_eq!(agent("[agent]\nprompt_suggestions = false").suggestions(), Suggestions::Off);
        assert_eq!(agent("[agent]\nprompt_suggestions = true").suggestions(), Suggestions::On);
        // Whether it was written, which only Codex's switch reads: the
        // default config leaves the key commented out.
        assert_eq!(agent("[agent]").prompt_suggestions, None);
        assert_eq!(agent(DEFAULT_CONFIG).prompt_suggestions, None);
        assert_eq!(agent("[agent]\nprompt_suggestions = true").prompt_suggestions, Some(Suggestions::On));
        for bad in ["\"off\"", "0"] {
            let err = format!("{:#}", parsed(&format!("[agent]\nprompt_suggestions = {bad}")).unwrap_err());
            assert!(err.contains("agent.prompt_suggestions") && err.contains("`true` or `false`"), "{err}");
        }
    }

    // agents-plans 4.1: whether a plan starts open.

    #[test]
    fn agent_plan_details_default_closed_and_take_open_and_closed() {
        assert_eq!(AgentConfig::default().plan_details, Shown::Closed);
        assert_eq!(parsed(DEFAULT_CONFIG).unwrap().agent.plan_details, Shown::Closed);
        for (word, shown) in [("open", Shown::Open), ("closed", Shown::Closed)] {
            let config = parsed(&format!("[agent]\nplan_details = {word:?}")).unwrap();
            assert_eq!(config.agent.plan_details, shown);
        }
        let err = format!("{:#}", parsed("[agent]\nplan_details = \"auto\"").unwrap_err());
        assert!(err.contains("agent.plan_details"), "{err}");
        assert!(err.contains("auto") && err.contains("`open`") && err.contains("`closed`"), "{err}");
    }

    // agents-prompt-context 1.6b: where attached text is kept, and for how
    // long.

    #[test]
    fn attachments_settings_take_each_value_and_clamp_the_keep_time() {
        let config = parsed("[agent]\nattachments_dir = \"~/att\"\nattachments_keep_days = 0").unwrap();
        assert_eq!(config.agent.attachments_dir.as_deref(), Some("~/att"));
        assert_eq!(config.agent.keep_days(), 0);
        assert_eq!(parsed("[agent]\nattachments_keep_days = 3650").unwrap().agent.keep_days(), 3650);
        for (given, used) in [(9999, 3650.0), (-5, 0.0)] {
            let loaded = Config::parse(&format!("[agent]\nattachments_keep_days = {given}")).unwrap();
            assert_eq!(loaded.config.agent.keep_days(), used as u32);
            assert_eq!(
                loaded.findings,
                [ConfigFinding::Clamped { key: "agent.attachments_keep_days", given: given as f32, used }]
            );
            assert_eq!(
                loaded.findings[0].to_string(),
                format!("agent.attachments_keep_days {given} is out of range, using {used}")
            );
        }
        assert!(parsed("[agent]\nattachments_keep_days = \"soon\"").is_err());
    }

    /// `agents-git-status`, the spec's "The command a git read runs": the
    /// default, a wrapper with leading arguments, and a value refused at
    /// parse, which the config line says.
    #[test]
    fn git_command_is_an_argv_list_checked_at_parse() {
        assert_eq!(parsed("").unwrap().agent.git_command, ["git"]);
        let config = parsed("[agent]\ngit_command = [\"git\", \"-c\", \"core.fsmonitor=false\"]").unwrap();
        assert_eq!(config.agent.git_command, ["git", "-c", "core.fsmonitor=false"]);
        assert_eq!(parsed("[agent]\ngit_command = [\"/home/u/bin/git-quiet\"]").unwrap().agent.git_command, ["/home/u/bin/git-quiet"]);
        assert_eq!(parsed("[agent]\ngit_command = ['C:\\Git\\cmd\\git.exe']").unwrap().agent.git_command, ["C:\\Git\\cmd\\git.exe"]);
        assert_eq!(parsed("[agent]\ngit_command = [\"git-quiet\"]").unwrap().agent.git_command, ["git-quiet"]);
        for (text, says) in [
            ("[agent]\ngit_command = [\"bin/git-safe\"]", "agent.git_command: a git command's program \"bin/git-safe\" is a relative path"),
            ("[agent]\ngit_command = [\"./git\", \"-c\", \"x=y\"]", "agent.git_command: a git command's program \"./git\" is a relative path"),
            ("[agent]\ngit_command = \"git -c core.fsmonitor=false\"", "agent.git_command is an array of strings"),
            ("[agent]\ngit_command = [\"git\", 1]", "agent.git_command is an array of strings"),
            ("[agent]\ngit_command = []", "agent.git_command: a git command names its program first"),
            ("[agent]\ngit_command = [\"\"]", "agent.git_command: a git command's program is an empty string"),
        ] {
            let err = format!("{:#}", parsed(text).unwrap_err());
            assert!(err.contains(says), "{text}: {err}");
            let line = config_line(Some(&err), &[], &[]).unwrap();
            assert!(line.starts_with("Config error (using defaults): ") && line.contains(says), "{line}");
        }
        let many = vec!["\"-v\""; 17].join(", ");
        let err = format!("{:#}", parsed(&format!("[agent]\ngit_command = [\"git\", {many}]")).unwrap_err());
        assert!(err.contains("at most 16 words, not 18"), "{err}");
    }

    #[test]
    fn a_remotes_attachments_dir_belongs_to_the_remote() {
        let config = parsed(
            "[remotes.a]\ntype = \"ssh\"\nhost = \"A8\"\nattachments_dir = \"/srv/att\"\n\
             [remotes.b]\ntype = \"ssh\"\nhost = \"A8\"\n\
             [remotes.c]\ntype = \"container\"\ncontainer = \"d\"\nattachments_dir = \"~/a\"",
        )
        .unwrap();
        let dirs: Vec<Option<&str>> = config.remotes.values().map(Remote::attachments_dir).collect();
        assert_eq!(dirs, [Some("/srv/att"), None, Some("~/a")]);
        // The same target under two names is two remotes.
        assert_ne!(config.remotes["a"], config.remotes["b"]);
        assert_eq!(config.remotes["a"].target, config.remotes["b"].target);
    }

    #[test]
    fn an_unknown_key_under_agent_is_an_error() {
        let err = format!("{:#}", parsed("[agent]\ntool_detail = \"open\"").unwrap_err());
        assert!(err.contains("tool_detail"), "{err}");
    }

    #[test]
    fn right_click_parses_none_and_paste() {
        assert_eq!(parsed("").unwrap().right_click, RightClick::Nothing);
        assert_eq!(parsed("right_click = \"none\"").unwrap().right_click, RightClick::Nothing);
        assert_eq!(parsed("right_click = \"paste\"").unwrap().right_click, RightClick::Paste);
    }

    /// Each value's word is the one a load reads back as it, and the words
    /// a load refuses are none.
    #[test]
    fn right_click_words_read_back_as_their_values() {
        for value in [RightClick::Nothing, RightClick::Paste] {
            assert_eq!(RightClick::from_word(value.word()), Some(value));
            let config = parsed(&format!("right_click = {:?}", value.word())).unwrap();
            assert_eq!(config.right_click, value);
        }
        assert_eq!(RightClick::from_word("menu"), None);
        assert_eq!(RightClick::from_word("Paste"), None);
    }

    #[test]
    fn an_unknown_right_click_value_is_a_config_error() {
        let err = format!("{:#}", parsed("right_click = \"menu\"").unwrap_err());
        assert!(err.contains("menu") && err.contains("none") && err.contains("paste"), "{err}");
    }

    #[test]
    fn unknown_keys_are_errors() {
        assert!(parsed("fontsize = 3").is_err());
        // Only the removed keys' exact names are tolerated.
        let err = parsed("tmux_sesion_end = \"ask\"").unwrap_err();
        assert!(format!("{err:#}").contains("tmux_sesion_end"), "{err:#}");
        assert!(parsed("[[profiles]]\nname = \"x\"\ntmux_sesion = \"x\"").is_err());
    }

    /// `remotes-default-directory` 1.2: `cwd` on a remote is read when it is
    /// absolute or `~`-led, and a value that isn't is a finding that reads
    /// as absent.
    #[test]
    fn a_remotes_cwd_is_read_when_absolute_or_home_led() {
        let remote_with = |cwd: &str| format!("[remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\n{cwd}\n");
        for good in ["/srv/app", "~", "~/work"] {
            let config = parsed(&remote_with(&format!("cwd = {good:?}"))).unwrap();
            let remote = config.remote(&RemoteName::new("A8").unwrap()).unwrap();
            assert_eq!(remote.default_dir(), Some(good));
            assert!(config.findings().is_empty(), "{good}: {:?}", config.findings());
        }
        let config = parsed(&remote_with("")).unwrap();
        assert_eq!(config.remote(&RemoteName::new("A8").unwrap()).unwrap().default_dir(), None);
        assert!(config.findings().is_empty());
        for bad in ["src", "C:\\x", "~other", "./x"] {
            let config = parsed(&remote_with(&format!("cwd = {bad:?}"))).unwrap();
            let remote = config.remote(&RemoteName::new("A8").unwrap()).unwrap();
            assert_eq!(remote.default_dir(), None, "{bad} reads as absent");
            assert_eq!(config.findings(), [ConfigFinding::RemoteCwd { remote: "A8".into(), value: bad.into() }]);
        }
        let relative = parsed(&remote_with("cwd = \"src\"")).unwrap();
        assert_eq!(relative.findings()[0].to_string(), "remote `A8`: cwd `src` must start with `/` or `~`; using `~`");
        // An empty value is none, not a finding.
        let empty = parsed(&remote_with("cwd = \"\"")).unwrap();
        assert_eq!(empty.remote(&RemoteName::new("A8").unwrap()).unwrap().default_dir(), None);
        assert!(empty.findings().is_empty());
    }

    #[test]
    fn unknown_theme_falls_back() {
        let config = parsed("theme = \"nope\"").unwrap();
        let theme = config.theme(None);
        assert_eq!(theme.background, builtin_theme("brindle-dark").unwrap().background);
    }
}
