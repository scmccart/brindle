//! A Brindle window: the tab strip (which doubles as the title bar), the
//! active tab's content, and the palettes.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, BorrowAppContext as _, Bounds, Context, CursorStyle, Decorations, ElementId, Entity,
    FocusHandle, Focusable, Hsla, InteractiveElement, IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point,
    Render, ResizeEdge, SharedString, Size, StatefulInteractiveElement, Styled, Subscription,
    Task, WeakEntity, Window, WindowBounds, WindowControlArea, canvas, div, point, px, rems,
};

mod conversations;
mod directory;
mod launch;
mod notices;
mod overlays;
mod points;
mod previews;
mod send_output;
pub mod tabs;
mod targets;
#[cfg(test)]
mod window_tests;

use self::conversations::ConversationsPalette;
pub use self::launch::LaunchWith;
use self::launch::{DirStart, LaunchPlan, NewTabCwd, agent_cwd, launch_plan, recorded_dir, refused_text, zone_start};
use self::notices::Notices;
use self::overlays::{Opens, OverlayKind, PaletteRole, Toggle, toggle};
use self::previews::Previews;
use self::tabs::{Pick, Removed, SettingsTarget, Shift, Tabs};
use crate::actions::*;
use crate::agent::conversations::ZoneAt;
use crate::agent::commands::OptionPick;
use crate::agent::model::Offer;
use crate::agent::model::sent::SentAt;
use crate::agent::{Agent, AttachNotice, OptionRefused};
use crate::agent::spawn::OpenedBy;
use crate::config::{Config, Profile, ProfileKey, ProfileKind};
use crate::icon::model::{AppIcon, LauncherIcons, WindowIconState};
use crate::ids::TabId;
use crate::pointer_hook;
use crate::mark;
use crate::TabKind;
use crate::config_edit;
use crate::notify::osc::Source;
use crate::notify::{self, Notifier};
use crate::palette_rows::PaletteRow;
use crate::picker::{
    KillOutcome, Listing, Palette, PaletteEvent, PromptRequest, SessionRef, SessionRow, SessionsModel, SubmitFn,
};
use crate::settings::Zoom;
use crate::motion::Motion;
use brindle_ui::{
    ActiveFont as _, ActiveTheme as _, Alert, AlertAction, AlertVariant, Button, ButtonSize, ButtonVariant, ContextMenu, DropdownMenu, DropdownTrigger, EdgeBar, HitTargetExt as _, Icon, ItemKey,
    MenuEntry, MenuEvent, MenuItem, LEGIBLE_ICON_STROKE, Modality, Overlay as UiOverlay, Spinner, TabActivate, TabContextMenu, TabList, TabMenuVia,
    TabMove, TabPart, TabTrigger,
    TabWidth, TextInput, Tokens, Tooltip, TooltipFor as _, button_style, entry_keyed,
};
use crate::server::{Host, LocalServer};
use crate::server::hosts::{HostState, Hosts};
use brindle_remote_protocol::client::SessionInfo;
use crate::session::{self, AgentOptionsStore, RestoredTab, RestoredZoneNode, SessionStore, SnapshotTab, WindowState};
use crate::secrets::Secrets;
use crate::settings::{FontPreview, Settings};
use crate::start_dir::Requested;
use crate::settings_dialog::{self, SettingsDialog, SettingsEvent};
use crate::terminal::process::{self, ElevationCache};
use crate::terminal::context::{Badge, BadgeKind};
use crate::terminal::progress::Progress;
use brindle_ui::a11y::{Role, Semantic as _, Semantics};
use crate::terminal::status::State;
use crate::terminal::{Request99, Terminal, TerminalEvent};
use crate::terminal_view::{GridLayout, LinkFailed, SendOutput, TerminalView};
use crate::theme::Theme;
use crate::zone_view::{
    AttachFileAsk, CloseZoneAsk, ConversationAsk, ConversationsAsk, DirectoryAsk, NewAgent, NewTerminal, OptionsAsk, SplitAsk, SplitAxis, SplitRefused, SplitWith, Starts, ZONE_GAP, ZoneId, ZoneMenuRequest, ZoneSpec, ZoneStart,
    ZoneTreeView, describe_badge, ui_badge,
};
use crate::agent::close::{BusyAgent, ClosePlan, clear_text, close_plan, close_text, describe_busy};
use crate::agent::model::{confirm_line, rewind_text};
use crate::agent::transcript::EntryId;
use crate::agent::view::{ConfirmLink, RuleEditorAsk};
use crate::link_confirm::{self, LinkConfirm, OpenLink};
use crate::rule_editor::{RuleEditor, RuleSaved};
use crate::links;
use crate::close_confirm::{CloseConfirm, Confirmed};

/// The tab strip's height in logical pixels: the pill tab list's
/// (`TAB_LIST_HEIGHT`, shadcn's `h-9`, at the default rem,
/// `rems_at_default`) plus the `ZONE_GAP` margin above it, which matches
/// the one between it and the cards (and the one at its left). The strip's
/// `IconSm` (2rem) buttons fit inside the list's height. It has no border
/// under it: the strip's background runs on into the margin round the cards
/// below. (A function, not a constant: gpui reads a `Pixels` value only
/// outside a constant.)
fn tab_bar_height() -> f32 {
    f32::from(brindle_ui::style::rems_at_default(brindle_ui::style::TAB_LIST_HEIGHT)) + ZONE_GAP
}
/// The room between two tab faces, in logical pixels.
const TAB_FACE_GAP: f32 = 4.0;
const RESIZE_BORDER: f32 = 6.0;

/// What a tab was opened as, for session restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabOrigin {
    /// A program in a PTY (a profile or a command override).
    Local,
    /// A message, such as an attach failure; never recorded.
    Message,
}

/// What a tab holds: zones, or the window's settings (OpenSpec change
/// `settings-in-a-tab`). A tab of either kind switches, moves and closes
/// alike; what only zones have (a terminal, a status, a directory) is asked
/// of [`Tab::zones`], which has nothing for the settings tab.
pub enum TabContent {
    /// One zone, or a split tree of them, each of its own profile on its
    /// own host.
    Zones(Entity<ZoneTreeView>),
    /// The settings, at most one per window.
    Settings(Entity<SettingsDialog>),
}

impl TabContent {
    /// Whether the tab shows a sidebar the Toggle Sidebar command can open
    /// and close (OpenSpec change `ui-sidebar`): the settings tab's list of
    /// sections, not a terminal's zones.
    pub fn has_sidebar(&self) -> bool {
        match self {
            TabContent::Zones(_) => false,
            TabContent::Settings(_) => true,
        }
    }

    /// Whether the content keeps [`ZONE_GAP`] round itself: zone cards do,
    /// and the settings fill the tab.
    fn has_margin(&self) -> bool {
        match self {
            TabContent::Zones(_) => true,
            TabContent::Settings(_) => false,
        }
    }
}

pub struct Tab {
    pub id: TabId,
    /// What the tab shows. The tab has no profile, kind or host of its own:
    /// what it shows of one is its active zone's.
    pub content: TabContent,
    pub origin: TabOrigin,
    pub bell: bool,
    /// The most pressing program status (OSC 7501) across the tab's
    /// terminals; see [`Workspace::refresh_status`]. Never set on the
    /// settings tab.
    pub status: Option<State>,
    /// One of the tab's working zones is an agent zone, so a `working`
    /// status is drawn as a spinner ([`mark::mark`]); refreshed with
    /// `status`.
    pub agent_working: bool,
    /// The most pressing progress (OSC 9;4) across the tab's terminals,
    /// drawn as the bar on its face; refreshed with `status`.
    pub progress: Option<Progress>,
    /// The active zone's context badge (OSC 3008), drawn after the title on
    /// its face; refreshed with `status`, and when another zone becomes
    /// active (the tree's `TitleChanged`).
    pub badge: Option<Badge>,
    /// A user-chosen label (`Rename Tab`), shown instead of the automatic
    /// title until changed or cleared.
    manual_title: Option<String>,
    /// Cached displayed title so rendering never probes /proc; see [`Tab::refresh_title`].
    title: SharedString,
    _subscriptions: Vec<Subscription>,
}

/// The settings tab's title.
const SETTINGS_TITLE: &str = "Settings";

impl Tab {
    fn new(zones: Entity<ZoneTreeView>, origin: TabOrigin, subscriptions: Vec<Subscription>, cx: &mut App) -> Self {
        Self::of(TabContent::Zones(zones), origin, subscriptions, cx)
    }

    /// The settings tab, which `subscriptions` keep in step with the window.
    /// Its `origin` is not meaningful: `Message` only keeps it out of any
    /// `Local` match, and the snapshot looks at the content first.
    fn settings(dialog: Entity<SettingsDialog>, subscriptions: Vec<Subscription>, cx: &mut App) -> Self {
        Self::of(TabContent::Settings(dialog), TabOrigin::Message, subscriptions, cx)
    }

    fn of(content: TabContent, origin: TabOrigin, subscriptions: Vec<Subscription>, cx: &mut App) -> Self {
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut tab = Self {
            id: TabId(NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
            content,
            origin,
            bell: false,
            status: None,
            agent_working: false,
            progress: None,
            badge: None,
            manual_title: None,
            title: SharedString::default(),
            _subscriptions: subscriptions,
        };
        tab.refresh_title(cx);
        tab
    }

    /// The tab's zones; `None` for the settings tab, which has none.
    pub fn zones(&self) -> Option<&Entity<ZoneTreeView>> {
        match &self.content {
            TabContent::Zones(zones) => Some(zones),
            TabContent::Settings(_) => None,
        }
    }

    /// Whether `view` is this tab's zone tree.
    fn holds(&self, view: &Entity<ZoneTreeView>) -> bool {
        self.zones() == Some(view)
    }

    /// The settings dialog, for the settings tab.
    pub fn settings_dialog(&self) -> Option<&Entity<SettingsDialog>> {
        match &self.content {
            TabContent::Settings(dialog) => Some(dialog),
            TabContent::Zones(_) => None,
        }
    }

    /// Recomputes the zones' titles, then the tab's: its manual title, else
    /// its active zone's title (the program's own title, else the
    /// foreground process name, else the profile name; see
    /// [`crate::terminal::cmdline::terminal_automatic_title`]). Returns whether either changed. The
    /// foreground name is read only when a title needs it (a program's own
    /// title, which can change thousands of times a second, never does),
    /// and on Windows is what the title tick last found off the UI thread
    /// ([`Terminal::set_detected`]). The settings tab's is always "Settings".
    fn refresh_title(&mut self, cx: &mut App) -> bool {
        let (zone_changed, automatic) = match &self.content {
            TabContent::Zones(zones) => {
                let zone_changed = zones.update(cx, |v, cx| v.refresh_titles(cx));
                (zone_changed, zones.read(cx).active_title())
            }
            TabContent::Settings(_) => (false, SharedString::new_static(SETTINGS_TITLE)),
        };
        let changed = refresh_displayed_title(&mut self.title, self.manual_title.as_deref(), &automatic);
        changed || zone_changed
    }

    /// Renames the tab; the settings tab can't be (its menu disables Rename Tab).
    fn set_manual_title(&mut self, text: &str, cx: &mut App) -> bool {
        match &self.content {
            TabContent::Zones(_) => {
                self.manual_title = parse_manual_title(text);
                self.refresh_title(cx)
            }
            TabContent::Settings(_) => false,
        }
    }

    /// Where focus rests while the tab is active: the active zone's, or
    /// where the settings tab's dialog starts.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.content {
            TabContent::Zones(zones) => zones.read(cx).focus_handle(cx),
            TabContent::Settings(dialog) => dialog.read(cx).resting_focus(cx),
        }
    }

    /// The active zone's theme, which the tab's face is drawn in; the global
    /// theme, as the preview shows it, for the settings tab.
    fn theme(&self, previews: &Previews, cx: &App) -> Theme {
        match &self.content {
            TabContent::Zones(zones) => zones.read(cx).active_theme(),
            TabContent::Settings(_) => previews.global_theme(&Settings::get(cx).config),
        }
    }

    /// The colours of the tab's face in the strip, active or not: its
    /// active zone's background (the face's surface) and foreground (its
    /// text, icons and close button), following focus between zones; the
    /// global theme's, as previewed, for the settings tab.
    fn face_colors(&self, previews: &Previews, cx: &App) -> (Hsla, Hsla) {
        match &self.content {
            TabContent::Zones(zones) => face_colors(zones.read(cx).active_zone().map(|zone| &zone.theme)),
            TabContent::Settings(_) => face_colors(Some(&self.theme(previews, cx))),
        }
    }

    /// The endpoints its zones run on; none for the settings tab.
    fn hosts(&self, cx: &App) -> Vec<Host> {
        self.zones().map_or_else(Vec::new, |zones| zones.read(cx).hosts())
    }

    fn active_terminal(&self, cx: &App) -> Option<Entity<Terminal>> {
        self.zones()?.read(cx).active_terminal(cx)
    }

    /// The view of the terminal that has (or last had) focus in this tab;
    /// `None` when that zone is an agent's, and for the settings tab.
    fn active_view(&self, cx: &App) -> Option<Entity<TerminalView>> {
        self.zones()?.read(cx).active_terminal_view()
    }

    /// Where the active terminal was last painted.
    fn active_grid(&self, cx: &App) -> Option<GridLayout> {
        self.active_view(cx)?.read(cx).layout.get()
    }

    /// The most pressing program status across the tab's terminals.
    fn status_summary(&self, cx: &App) -> Option<State> {
        self.zones()?.read(cx).status_summary(cx)
    }
}

/// What to run in a new tab: profile `profile`, in `cwd` when given, with
/// what the launch asks beyond it.
pub struct LaunchRequest {
    pub profile: usize,
    pub with: LaunchWith,
    pub cwd: Option<PathBuf>,
}

impl LaunchRequest {
    pub fn profile(profile: usize) -> Self {
        Self { profile, with: LaunchWith::Profile, cwd: None }
    }
}

/// Why a launch's profile can't open its tab: a usage error, refused before
/// anything opens (`brindle terminal NAME`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRefusal {
    /// No profile has the name. `known` is every profile's name, in config
    /// order; `config_error` says the config failed to load, so they are
    /// the default config's.
    UnknownProfile { name: String, known: Vec<String>, config_error: bool },
    /// The profile is of another kind than the subcommand's: `kind` is the
    /// profile's.
    KindMismatch { profile: String, kind: ProfileKind },
    /// The launch names no profile and the config has none of the
    /// subcommand's `kind`. `known` and `config_error` as for
    /// [`Self::UnknownProfile`].
    NoProfileOfKind { kind: ProfileKind, known: Vec<String>, config_error: bool },
    /// The agent profile's `options` and the launch's `-o` values together
    /// name `named` keys, over the protocol's bound (OpenSpec change
    /// `agents-option-flags` decision 5).
    TooManyOptions { profile: String, named: usize },
}

impl std::fmt::Display for LaunchRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownProfile { name, known, config_error: false } => {
                write!(f, "no profile is named {name:?} (the profiles are: {})", known.join(", "))
            }
            Self::UnknownProfile { name, known, config_error: true } => write!(
                f,
                "no profile is named {name:?} (the config has an error, so Brindle is using the default config, \
                 whose profiles are: {})",
                known.join(", ")
            ),
            Self::KindMismatch { profile, kind } => {
                let (kind, subcommand) = match kind {
                    ProfileKind::Terminal => ("a terminal", "terminal"),
                    ProfileKind::Agent => ("an agent", "agent"),
                };
                write!(f, "{profile:?} is {kind} profile: open it with brindle {subcommand} {profile}")
            }
            Self::NoProfileOfKind { kind, known, config_error } => {
                let (kind, add) = match kind {
                    ProfileKind::Terminal => ("terminal", "no type, or type = \"terminal\""),
                    ProfileKind::Agent => ("agent", "type = \"agent\""),
                };
                let whose = if *config_error {
                    "the config has an error, so Brindle is using the default config, whose profiles are"
                } else {
                    "the profiles are"
                };
                write!(f, "the config has no {kind} profile (add one with {add}; {whose}: {})", known.join(", "))
            }
            Self::TooManyOptions { profile, named } => {
                let most = brindle_remote_protocol::client::MAX_STARTING_OPTIONS;
                write!(f, "a conversation takes at most {most} starting values; {profile}'s options and the -o values name {named}")
            }
        }
    }
}

/// The profile kind a `kind` launch opens.
fn profile_kind(kind: TabKind) -> ProfileKind {
    match kind {
        TabKind::Terminal => ProfileKind::Terminal,
        TabKind::Agent => ProfileKind::Agent,
    }
}

/// The profile a `kind` launch opens: the one `name` names (matched without
/// regard to case); with no name, the default one when it is of the kind,
/// else the first of the kind in config order. A name no profile has, a
/// profile of another kind, and no profile of the kind are refused, with no
/// fallback: the one rule for a launch's first window and a later launch
/// forwarded to it. `config_error` says the config failed to load, for the
/// refusal's words.
pub fn profile_for(
    config: &Config,
    kind: TabKind,
    name: Option<&str>,
    config_error: bool,
) -> Result<usize, LaunchRefusal> {
    let wanted = profile_kind(kind);
    let known = || config.profiles.iter().map(|profile| profile.name.clone()).collect();
    let Some(name) = name else {
        let default = config.default_profile_index();
        if config.profiles.get(default).is_some_and(|profile| profile.kind() == wanted) {
            return Ok(default);
        }
        return config
            .profiles
            .iter()
            .position(|profile| profile.kind() == wanted)
            .ok_or_else(|| LaunchRefusal::NoProfileOfKind { kind: wanted, known: known(), config_error });
    };
    let Some(index) = config.profile_index(name) else {
        return Err(LaunchRefusal::UnknownProfile { name: name.to_string(), known: known(), config_error });
    };
    let profile = &config.profiles[index];
    match (kind, profile.kind()) {
        (TabKind::Terminal, ProfileKind::Terminal) | (TabKind::Agent, ProfileKind::Agent) => Ok(index),
        (TabKind::Terminal, ProfileKind::Agent) | (TabKind::Agent, ProfileKind::Terminal) => {
            Err(LaunchRefusal::KindMismatch { profile: profile.name.clone(), kind: profile.kind() })
        }
    }
}

/// What a message tab says when a shortcut or a stale menu named profile
/// `index` (from 0) and the config has `count`.
fn no_such_profile_text(index: usize, count: usize) -> String {
    let profiles = if count == 1 { "1 profile".to_string() } else { format!("{count} profiles") };
    format!("There is no profile {}: the config has {profiles}.\r\n", index + 1)
}

/// What a restored tab says when the profile it was recorded with is gone
/// from the config, and `used` took its place.
fn missing_profile_text(name: &str, used: &str) -> String {
    format!("this tab's profile \"{name}\" is gone from the config; using {used}")
}

/// What a launch opens: the window's first content, or a tab a later
/// request adds.
pub enum Launch {
    Request(LaunchRequest),
    /// A window recorded by session restore.
    Restore(WindowState),
    /// `brindle --attach ID`: that detached session, or why it can't be
    /// (boxed, as a session's listing is far larger than the others).
    Attach { session: u32, target: Box<Result<SessionInfo, String>> },
}

enum PaletteKind {
    /// The profiles, by row: each one's key when the palette opened, which
    /// finds it in the config as it is when the row is chosen.
    NewTab { keys: Vec<ProfileKey> },
    /// The command palette: its actions by row, and the tab that had focus
    /// when it opened, which they run in.
    Commands { actions: Vec<Box<dyn Action>>, tab_focus: FocusHandle },
    Prompt,
    /// The detached sessions of this machine's terminal server and of each
    /// remote endpoint's: the model that holds what each endpoint listed,
    /// the sessions killed from it and the highlighted row, and knows what
    /// each row stands for (enter attaches a session into a new tab,
    /// `picker_kill` ends it, both on its endpoint's connection).
    Sessions { model: SessionsModel },
    /// The profiles a split asks which of, by row (each one's key when the
    /// palette opened), and the zone of tab `tab` it splits along `axis`:
    /// the zone that was active when it opened, split only if it is still
    /// there and fits.
    SplitProfile { keys: Vec<ProfileKey>, tab: TabId, zone: ZoneId, axis: SplitAxis },
    /// An agent profile's earlier conversations (OpenSpec change
    /// `agents-session-list`).
    Conversations(Box<ConversationsPalette>),
    /// Which agent profile's conversations to list, by row (each one's key
    /// when the palette opened), for the pane `from`.
    ConversationsProfile { keys: Vec<ProfileKey>, from: ZoneAt },
    /// An agent zone's session options, or one option's choices (OpenSpec
    /// change `agents-commands`): what each row does, by row, for the zone
    /// `from`.
    AgentOptions { from: ZoneAt, picks: Vec<OptionPick> },
    /// Which agent zone takes a terminal's output (OpenSpec change
    /// `agents-prompt-context`): the zones by row, and the output.
    AgentTarget { targets: Vec<ZoneAt>, output: send_output::Output },
    /// Which directory a new agent zone starts in (OpenSpec change
    /// `agents-directory-picker`).
    Directory(Box<directory::DirectoryPalette>),
    /// Agent zone `from`'s user messages to rewind to (`agent_rewind`,
    /// OpenSpec change `agents-air-session-management`), by row.
    AgentRewind { from: ZoneAt, entries: Vec<EntryId> },
    /// What to fork of agent zone `from` (`agent_fork`), by row: the whole
    /// conversation (`None`), or before a user message.
    AgentFork { from: ZoneAt, entries: Vec<Option<EntryId>> },
    /// Agent zone `from`'s background tasks the agent can stop
    /// (`agent_stop_task`, OpenSpec change `agents-air-background-work`),
    /// their ids by row.
    AgentStopTask { from: ZoneAt, ids: Vec<String> },
    /// The files agent zone `from` was sent that can be shown in their
    /// folder (`agent_show_sent_file`, OpenSpec change
    /// `agents-mcp-server`), by row.
    AgentSent { from: ZoneAt, files: Vec<SentAt> },
    /// Where a fork from `from` opens (decision 5): its conversation, in
    /// `cwd`, of `profile` on `host`; the rows are [`Place::ALL`].
    ForkPlace(Box<points::ForkPlace>),
    /// The "Rename conversation" prompt a conversations palette row's menu
    /// asked for (G24), over that palette, which comes back when it
    /// closes.
    RenameConversation(Box<points::RenameConversation>),
}

impl PaletteKind {
    fn role(&self) -> PaletteRole {
        match self {
            Self::NewTab { .. } => PaletteRole::NewTab,
            Self::Commands { .. } => PaletteRole::Commands,
            Self::Prompt | Self::RenameConversation(_) => PaletteRole::Prompt,
            Self::AgentRewind { .. }
            | Self::AgentFork { .. }
            | Self::ForkPlace(_)
            | Self::AgentStopTask { .. }
            | Self::AgentSent { .. } => PaletteRole::AgentPoints,
            Self::Sessions { .. } => PaletteRole::Sessions,
            Self::SplitProfile { .. } => PaletteRole::SplitProfile,
            Self::Conversations(_) | Self::ConversationsProfile { .. } => PaletteRole::Conversations,
            Self::AgentOptions { .. } => PaletteRole::AgentOptions,
            Self::AgentTarget { .. } => PaletteRole::AgentTarget,
            // The question a list of conversations asks first is the
            // conversations command's own: its key closes it
            // (`agents-resume-asks-directory`).
            Self::Directory(palette) if palette.lists() => PaletteRole::Conversations,
            Self::Directory(_) => PaletteRole::Directory,
        }
    }
}

/// The window's overlay, and what its slot needs while it is open. At most
/// one of the palette, the profile menu and the tab or zone menu shows (the
/// settings are a tab, no overlay). A menu can close itself
/// (escape, a press outside, a choice), leaving this behind until the next
/// change, so what shows is this checked against its slot
/// ([`Workspace::open_overlay`]).
enum Overlay {
    Closed,
    /// The sessions palette that isn't open yet: it collects the endpoints'
    /// answers until all are in or `OPEN_GRACE` has passed. Any overlay that
    /// opens meanwhile takes its place, so it never opens over another.
    SessionsOpening(SessionsModel),
    /// What the open palette is for, and the subscription to its events.
    Palette { kind: PaletteKind, _subscription: Subscription },
    ProfileMenu,
    /// A tab's or a zone header's menu: its entries and what its items
    /// run, and what it was opened on.
    ContextMenu { menu: ActionMenu, on: MenuFor },
    /// The close confirmation: what a Close closes, and the busy agents it
    /// names.
    CloseConfirm { target: CloseTarget, busy: Vec<BusyAgent> },
    /// The link confirmation: the link it asks about, and the agent zone's
    /// prompt input, which has focus again when it closes.
    LinkConfirm { uri: String, back: FocusHandle },
    /// The rule editor.
    RuleEditor,
}

/// What the close confirmation closes once the user confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseTarget {
    /// One zone of tab `tab` (Close Zone, the header's ×, its menu).
    Zone { tab: TabId, zone: ZoneId },
    /// A whole tab (Close Tab, the tab's ×, a middle click, its menu).
    Tab(TabId),
    /// Not a close: `/clear` in agent zone `zone` of tab `tab` while its
    /// agent is busy (OpenSpec change `agents-clear-rename`), which clears
    /// the conversation once the user confirms.
    Clear { tab: TabId, zone: ZoneId },
    /// Not a close either: Rewind on user entry `entry` of agent zone
    /// `zone` (OpenSpec change `agents-air-session-management`, decision
    /// 10), which rewinds the conversation once the user confirms.
    Rewind { tab: TabId, zone: ZoneId, entry: EntryId },
}

impl Overlay {
    /// The overlay this is, for [`toggle`]; `None` when none is open (a
    /// sessions palette still opening is no overlay yet).
    fn kind(&self) -> Option<OverlayKind> {
        match self {
            Self::Closed | Self::SessionsOpening(_) => None,
            Self::Palette { kind, .. } => Some(OverlayKind::Palette(kind.role())),
            Self::ProfileMenu => Some(OverlayKind::ProfileMenu),
            Self::ContextMenu { .. } => Some(OverlayKind::ContextMenu),
            Self::CloseConfirm { .. } => Some(OverlayKind::CloseConfirm),
            Self::LinkConfirm { .. } => Some(OverlayKind::LinkConfirm),
            Self::RuleEditor => Some(OverlayKind::RuleEditor),
        }
    }
}

/// The text input `--send` types into and the dump's `--- input` line
/// describes: a one-line input (a palette's, the settings dialog's, the
/// find bar's) or an agent zone's prompt, a text area.
enum FocusedInput {
    Line(Entity<TextInput>),
    Area(Entity<brindle_ui::TextArea>),
}

impl FocusedInput {
    fn describe(&self, cx: &App) -> String {
        match self {
            Self::Line(input) => input.read(cx).describe(),
            Self::Area(area) => area.read(cx).describe(),
        }
    }
}

/// What a context menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuFor {
    /// A tab's face (or the active tab's, from `OpenTabMenu`): its items act
    /// on that tab, by id, not on the active one.
    Tab(TabId),
    /// A zone header (or the active zone, from `OpenZoneMenu`), focused by
    /// then: its items run their actions from there.
    Zone,
}

/// The token set a context menu on `on` is drawn in (`None`: the
/// window's): a zone's menu takes what its request carries, its zone's
/// theme scope (`ZoneMenuRequest::tokens`), and a tab's menu, opened from
/// the strip, the window's whatever it was given.
fn menu_tokens(on: MenuFor, requested: Option<Tokens>) -> Option<Tokens> {
    match on {
        MenuFor::Tab(_) => None,
        MenuFor::Zone => requested,
    }
}

/// What `--attach-file` says in a zone that takes no attachments.
pub const ATTACH_FILE_NO_AGENT: &str = "--attach-file: the active zone isn't an agent's, so it attaches nothing";

/// What the notice line says when `/clear` started a new conversation with
/// an agent that lists its conversations (OpenSpec change
/// `agents-clear-rename`, decision 8).
pub const CLEARED_LISTED: &str = "Started a new conversation. The earlier one is under Agent Conversations…";

/// How long the sessions palette waits for a remote endpoint's listing
/// before it counts the endpoint as offline.
#[cfg(any(target_os = "linux", windows))]
const LIST_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Unix seconds now.
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The endpoints the sessions palette lists, with how each stands: this
/// machine first, then the [`Hosts`] endpoints (`states`) in their order.
fn palette_endpoints(states: Vec<(Host, HostState)>) -> Vec<(Host, HostState)> {
    let mut endpoints = vec![(Host::Local, HostState::Connected)];
    endpoints.extend(states.into_iter().filter(|(host, _)| !host.is_local()));
    endpoints
}

/// Whether the sessions palette asks `host`, standing as `state`, for its
/// sessions: this machine always, a remote endpoint only once connected
/// (a connecting or offline one says so instead).
fn asks(host: &Host, state: &HostState) -> bool {
    match (host, state) {
        (Host::Local, _) | (Host::Remote { .. }, HostState::Connected) => true,
        (Host::Remote { .. }, HostState::Connecting | HostState::Offline(_)) => false,
    }
}

/// What the sessions palette lists for `host`, `state` being how the
/// endpoint stands and `listed` what asking it gave (`Err`: why that
/// failed). A connecting or offline endpoint says so, whatever was asked;
/// this machine's failure is unlisted (its server isn't offline when it
/// can't be listed), and any other endpoint that can't answer is offline,
/// the text naming what failed. Sessions attached to a client are left out.
fn listing_from(host: &Host, state: &HostState, listed: Result<Vec<SessionInfo>, String>) -> Listing {
    match (host, state, listed) {
        (Host::Remote { .. }, HostState::Connecting, _) => Listing::Connecting,
        (Host::Remote { .. }, HostState::Offline(why), _) => Listing::Offline(why.clone()),
        (Host::Local | Host::Remote { .. }, HostState::Connected, Ok(sessions))
        | (Host::Local, HostState::Connecting | HostState::Offline(_), Ok(sessions)) => {
            Listing::Sessions(sessions.into_iter().filter(|s| !s.attached).collect())
        }
        (Host::Local, HostState::Connecting | HostState::Connected | HostState::Offline(_), Err(why)) => Listing::Unlisted(why),
        (Host::Remote { .. }, HostState::Connected, Err(why)) => {
            Listing::Offline(format!("listing sessions on {}: {why}", host.name()))
        }
    }
}

/// What [`list_sessions`] gave: the sessions or why they couldn't be
/// listed, and the outcome of the kill made first, if one was asked.
struct Listed {
    sessions: Result<Vec<SessionInfo>, String>,
    kill: Option<KillOutcome>,
}

/// Kills session `kill` (if given), then lists `host`'s detached sessions
/// for the sessions palette, `state` being how the endpoint stands. Blocks:
/// off the UI thread. This machine's server (`local`) is listed through the
/// shared connection, as ever. A remote endpoint is listed only when
/// connected, on the connection the process has (none is made), within
/// [`LIST_LIMIT`]; [`listing_from`] decides what that gives. A kill on an
/// endpoint that isn't asked fails, so its session's row comes back.
fn listing_of(
    host: &Host,
    state: &HostState,
    local: &LocalServer,
    kill: Option<&SessionRef>,
) -> (Listing, Option<KillOutcome>) {
    if !asks(host, state) {
        let kill = kill.map(|target| (target.session, Err(format!("{} is not connected", host.name()))));
        return (listing_from(host, state, Ok(Vec::new())), kill);
    }
    let listed = list_sessions(host, local, kill);
    (listing_from(host, state, listed.sessions), listed.kill)
}

/// Kills session `kill` (if given) on `host`'s connection (this machine's
/// being `local`'s), then lists its sessions. A connection that can't be
/// had fails both. The kill names the session by id alone: `KILL` carries
/// no key yet.
fn list_sessions(host: &Host, local: &LocalServer, kill: Option<&SessionRef>) -> Listed {
    let kill = kill.map(|target| target.session);
    #[cfg(any(target_os = "linux", windows))]
    {
        use crate::server::client;

        let connection = match host {
            Host::Local => client::shared(host, local).map_err(|why| format!("{why:#}")),
            Host::Remote { .. } => client::existing(host).ok_or_else(|| format!("the connection to {} ended", host.name())),
        };
        let connection = match connection {
            Ok(connection) => connection,
            Err(why) => return Listed { kill: kill.map(|id| (id, Err(why.clone()))), sessions: Err(why) },
        };
        let limit = (!host.is_local()).then_some(LIST_LIMIT);
        let kill = kill.map(|id| (id, connection.kill_within(id, limit).map_err(|why| format!("{why:#}"))));
        Listed { sessions: connection.list_within(limit).map_err(|why| format!("{why:#}")), kill }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (host, local);
        Listed { sessions: Ok(Vec::new()), kill: kill.map(|id| (id, Ok(()))) }
    }
}


pub struct Workspace {
    /// The tabs, in the strip's order.
    tabs: Vec<Tab>,
    /// The active tab, by id.
    strip: Tabs,
    /// The open overlay, and what its slot needs ([`Overlay`]).
    overlay: Overlay,
    /// The palettes' modal slot. At most one overlay, a palette or the
    /// profile menu, is open at a time.
    palette: UiOverlay<Palette>,
    /// The sessions palette's latest round of listings: an older round's
    /// answers are dropped.
    sessions_listing: u64,
    /// The tab that was active when the settings tab opened, which takes
    /// over once it closes while it is still open ([`Tabs::remove_preferring`]).
    settings_from: Option<TabId>,
    /// The close confirmation's modal slot (design.md decision 12), open
    /// while `overlay` is [`Overlay::CloseConfirm`].
    confirm: UiOverlay<CloseConfirm>,
    /// The link confirmation's modal slot (`agents-markdown` design.md
    /// decision 7), open while `overlay` is [`Overlay::LinkConfirm`].
    link_confirm: UiOverlay<LinkConfirm>,
    /// The rule editor's modal slot (`agents-permission-rules`), open while
    /// `overlay` is [`Overlay::RuleEditor`].
    rule_editor: UiOverlay<RuleEditor>,
    /// The open dialog's subscriptions, the close or the link confirmation's
    /// or the rule editor's
    /// (one overlay is open at most).
    _confirm_subscriptions: Vec<Subscription>,
    /// The strip's `⌄` button and its profile menu, the third overlay: at
    /// most one of the palette and this menu is open.
    /// Its items are rebuilt each time it opens (`refresh_profile_menu`),
    /// so they follow config reloads and keymap changes.
    profile_menu: Entity<DropdownMenu>,
    _profile_menu_subscription: Subscription,
    /// The tab and zone header menus' slot, the fourth overlay (one of the
    /// four is open at most). It opens on the tab or zone it is for, which
    /// is active and focused by then, so its items run their actions there.
    context_menu: Entity<ContextMenu>,
    _context_menu_subscription: Subscription,
    /// Where the strip's tabs were laid out in the last frame, in window
    /// coordinates, for placing a tab menu opened from a key.
    tab_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// What the settings dialog previews on the tabs: a theme for those
    /// that follow the global one, and the profile it is editing.
    previews: Previews,
    focus_handle: FocusHandle,
    /// The tab strip's focus, as a tab list: one keyboard stop, reached
    /// only through `FocusTabStrip` (a press on a tab leaves focus in its
    /// terminal). Focus rests on the active tab; arrows, home and end
    /// switch tabs, and enter or escape give focus back to the terminal.
    strip_focus: FocusHandle,
    last_title: SharedString,
    _title_refresh: Task<()>,
    /// This window's id and creation order, for session restore.
    window_id: u64,
    order: u64,
    /// The window's size as recorded for restore: the size it opened
    /// with, until the user resizes it (see [`recorded_size`]).
    windowed_size: std::cell::Cell<Size<Pixels>>,
    /// The remote endpoints of the restored tabs, each once, and the
    /// sessions restored zones recorded there: a launch's sweep of an
    /// endpoint leaves those to their zones ([`Workspace::attach_swept`]).
    restored_hosts: Vec<Host>,
    restored_sessions: Vec<(Host, session::ServerSession)>,
    /// Brindle is quitting, and the terminals have left their sessions
    /// ([`Workspace::quit`]): nothing is recorded any more, since the zones
    /// no longer know their sessions.
    quitting: bool,
    /// This Brindle's id in its tabs' layouts (`layout::origin_id`), made
    /// once in `main.rs`.
    origin: SharedString,
    /// The transient notices on the config line (a link that wasn't
    /// opened), which `Settings` words into the line.
    notices: Notices,
    /// Waits for the next notice's deadline, then drops what is due and
    /// waits for the one after. One at a time: a new one replaces it.
    notice_expiry: Task<()>,
    /// Receives notification click and OSC 99 close-report outcomes.
    _notify_subscription: Option<Subscription>,
    /// Redraws the window when the secrets' lock or warning changes
    /// (OpenSpec change `env-secrets`).
    _secrets_subscription: Option<Subscription>,
    /// Names an open palette's directories from its host's home once the
    /// host says it (OpenSpec change `agents-remote-home-paths`).
    _homes_subscription: Subscription,
    /// Gives the window the app icon again when its scale changes (a move
    /// to another monitor), whose sizes follow it (`themed-app-icon`).
    _icon_scale_subscription: Subscription,
    /// The window activated or left: its active tab's agent zones show or
    /// hide (`agents-usage-antigravity`, decision 4).
    _activation_subscription: Subscription,
    /// How the window's zones start their agents' sessions, handed to each
    /// tab's zones for their splits ([`Starts`]).
    starts: Starts,
}

impl Workspace {
    /// The window's workspace, opening what `launch` asks for. `origin` is
    /// this Brindle's id in its tabs' layouts ([`crate::layout::origin_id`]).
    /// Its zones start their agents through `starts`.
    pub fn new(launch: Launch, origin: SharedString, starts: Starts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        static NEXT_ORDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let focus_handle = cx.focus_handle();
        let profile_menu = cx.new(|_| {
            let mut menu = DropdownMenu::new(profile_menu_trigger(focus_handle.clone()), Vec::<MenuEntry>::new());
            menu.set_hit_targets(menu_item_name);
            menu
        });
        // The menu has closed and given focus back to the tab by now, which
        // is the focus the settings dialog records. A profile item's key is
        // its profile's key (`profile_menu_entries`), found in the config as
        // it is now, else by its place in the menu.
        let profile_menu_subscription =
            cx.subscribe_in(&profile_menu, window, |this, menu, event: &MenuEvent, window, cx| {
                let MenuEvent::Selected(key) = event;
                match profile_menu_choice(menu.read(cx).entries(), key) {
                    Some(ProfileMenuChoice::Profile { key, listed }) => {
                        this.open_profile_keyed(key.as_ref(), listed, window, cx);
                    }
                    Some(ProfileMenuChoice::Settings) => this.open_settings(&OpenSettings, window, cx),
                    None => {}
                }
            });
        let context_menu = cx.new(|_| ContextMenu::new());
        let context_menu_subscription =
            cx.subscribe_in(&context_menu, window, |this, _, event: &MenuEvent, window, cx| {
                let MenuEvent::Selected(key) = event;
                this.context_menu_selected(key, window, cx);
            });
        let notify_subscription =
            Notifier::events(cx).map(|events| cx.subscribe_in(&events, window, Self::on_notify_outcome));
        let secrets_subscription = Secrets::global(cx).map(|secrets| cx.observe(&secrets, |_, _, cx| cx.notify()));
        // A closed window can't keep the motion clock running.
        let motion_id = cx.entity_id();
        cx.on_release(move |_, cx| Motion::want(motion_id, false, cx)).detach();
        let mut icon_scale = window.scale_factor();
        let icon_scale_subscription = cx.observe_window_bounds(window, move |_, window, cx| {
            let scale = window.scale_factor();
            if scale != icon_scale {
                icon_scale = scale;
                crate::icon::AppIconState::apply_to(window, cx);
            }
        });
        let mut this = Self {
            tabs: Vec::new(),
            strip: Tabs::default(),
            overlay: Overlay::Closed,
            palette: UiOverlay::modal(),
            sessions_listing: 0,
            settings_from: None,
            confirm: UiOverlay::modal(),
            link_confirm: UiOverlay::modal(),
            rule_editor: UiOverlay::modal(),
            _confirm_subscriptions: Vec::new(),
            profile_menu,
            _profile_menu_subscription: profile_menu_subscription,
            context_menu,
            _context_menu_subscription: context_menu_subscription,
            tab_bounds: Rc::default(),
            previews: Previews::default(),
            focus_handle,
            strip_focus: cx.focus_handle(),
            last_title: SharedString::default(),
            _title_refresh: Task::ready(()),
            window_id: window.window_handle().window_id().as_u64(),
            order: NEXT_ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            windowed_size: std::cell::Cell::new(window.bounds().size),
            restored_hosts: Vec::new(),
            restored_sessions: Vec::new(),
            quitting: false,
            origin,
            notices: Notices::default(),
            notice_expiry: Task::ready(()),
            _notify_subscription: notify_subscription,
            _secrets_subscription: secrets_subscription,
            _homes_subscription: cx.observe_global::<crate::server::homes::HostHomes>(|this, cx| {
                this.directory_home_learned(cx);
                this.conversations_home_learned(cx);
            }),
            _icon_scale_subscription: icon_scale_subscription,
            _activation_subscription: cx.observe_window_activation(window, |this, window, cx| this.follow_shown_zones(window, cx)),
            starts,
        };
        // A close the window manager or Windows asks for (its close button,
        // alt-F4, the taskbar) quits too.
        let workspace = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            workspace.update(cx, |ws, cx| ws.quit(window, cx)).ok();
            true
        });
        this._title_refresh = cx.spawn_in(window, async move |this, cx| {
            // Foreground processes change without any event (e.g. `vim`
            // starting), so poll their names gently. The same poll records
            // the window for session restore (directories have no events).
            // Where a foreground process is found in a look at all
            // processes (Windows' local sessions), the look and the token
            // reads for the badge happen off the UI thread, and the
            // elevations read stay known between looks.
            let mut elevations = ElevationCache::default();
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                let Ok(roots) = this.update(cx, |this, cx| this.detection_roots(cx)) else { break };
                let found = if roots.is_empty() {
                    Vec::new()
                } else {
                    let pids: Vec<u32> = roots.iter().map(|&(_, pid)| pid).collect();
                    let (found, kept) = cx
                        .background_executor()
                        .spawn(async move {
                            let found = process::detect(&pids, &mut elevations);
                            (found, elevations)
                        })
                        .await;
                    elevations = kept;
                    found
                };
                let alive = this.update_in(cx, |this, window, cx| {
                    // One finding per root, in the order gathered.
                    for ((terminal, root), detected) in roots.into_iter().zip(found) {
                        terminal.update(cx, |terminal, cx| terminal.set_detected(root, detected, cx)).ok();
                    }
                    let mut changed = false;
                    for tab in &mut this.tabs {
                        changed |= tab.refresh_title(cx);
                    }
                    if changed {
                        cx.notify();
                    }
                    this.record_session(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        this.open(launch, window, cx);
        this
    }

    /// The terminals whose foreground process the title tick finds in its
    /// look at all processes, each with its program's pid
    /// ([`Terminal::detection_root`]). Gathered on the UI thread, which only
    /// reads them; none on Linux, and none for a remote session.
    fn detection_roots(&self, cx: &App) -> Vec<(WeakEntity<Terminal>, u32)> {
        self.tabs
            .iter()
            .filter_map(|tab| tab.zones())
            .flat_map(|zones| zones.read(cx).terminals(cx))
            .filter_map(|terminal| Some((terminal.downgrade(), terminal.read(cx).detection_root()?)))
            .collect()
    }

    /// Opens what a launch asks for in this window.
    pub fn open(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        match launch {
            Launch::Request(request) => self.launch(request, window, cx),
            Launch::Restore(state) => self.restore(state, window, cx),
            Launch::Attach { session, target } => self.launch_attach(session, *target, window, cx),
        }
    }

    /// The tab `brindle --attach` opens: the session attached, or a message
    /// naming it and why not.
    fn launch_attach(&mut self, session: u32, target: Result<SessionInfo, String>, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Ok(info) => self.attach_detached_here(Host::Local, info, window, cx),
            Err(why) => {
                // A message tab: never recorded for session restore.
                let config = Self::settings(cx);
                let profile = config.profiles[config.default_profile_index()].clone();
                let text = format!("\x1b[31mBrindle could not attach session {session}:\x1b[0m\r\n{why}\r\n");
                self.open_message_tab(profile, &text, window, cx);
            }
        }
    }

    /// Opens a recorded window's tabs in order, and activates the recorded
    /// active tab. Zones that recorded a session get it back: this
    /// machine's from the launch's listing, a remote endpoint's once that
    /// endpoint answers (the window never waits for it).
    fn restore(&mut self, state: WindowState, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let mut active_tab = None;
        for (ix, entry) in state.tabs.iter().enumerate() {
            // The probe sees only directories that are absolute in this
            // machine's path style (on Windows, on a drive letter).
            let style = crate::terminal::process::LOCAL_PATH_STYLE;
            match session::resolve_tab(entry, &config, &home, style, &|dir: &Path| dir.is_dir()) {
                None => {}
                Some(RestoredTab::Local { profile, host, cwd, title, zones, session, missing_profile }) => {
                    // The profile the tab's sessions were started with, when
                    // the tab now uses another.
                    let gone = missing_profile.clone();
                    let mut missing_note = missing_profile.map(|name| {
                        log::warn!("session restore: no profile named {name:?}, using the default profile");
                        missing_profile_text(&name, &config.profiles[profile].name)
                    });
                    match (zones, session) {
                        // Each zone of a split says its own missing profile.
                        (Some(zones), _) => {
                            missing_note = None;
                            self.restore_zones(zones, window, cx);
                        }
                        (None, Some(recorded)) => {
                            let profile = config.profiles[profile].clone();
                            match host {
                                Ok(host) => {
                                    self.note_restored_host(&host);
                                    let (profile, start) =
                                        self.restored_zone(&profile, &host, cwd, Some(&recorded), gone.as_deref(), &config, cx);
                                    self.insert_zone_tab(profile, host, start, true, window, cx);
                                }
                                // Its remote is gone: the tab says so, starts
                                // nothing and isn't recorded again.
                                Err(problem) => {
                                    let text = refused_text(&problem);
                                    self.open_message_tab(profile, &text, window, cx);
                                }
                            }
                        }
                        // No record: the tab follows its profile (and is
                        // refused with the reason when that can't run).
                        (None, None) => {
                            if let Ok(host) = &host {
                                self.note_restored_host(host);
                            }
                            // A restore never asks for a directory (`Scripted`).
                            self.launch(LaunchRequest { profile, with: LaunchWith::Scripted, cwd: Some(cwd) }, window, cx)
                        }
                    }
                    let Some(tab) = self.active_ix().and_then(|ix| self.tabs.get_mut(ix)) else { continue };
                    if let (Some(note), Some(zones)) = (&missing_note, tab.zones()) {
                        zones.update(cx, |zones, cx| zones.note_active(note, cx));
                    }
                    if let Some(title) = title {
                        tab.set_manual_title(&title, cx);
                    }
                    if ix == state.active {
                        active_tab = Some(tab.id);
                    }
                }
            }
        }
        if let Some(id) = active_tab {
            self.activate(Pick::Tab(id), window, cx);
        }
    }

    /// Remembers `host` as a restored remote endpoint, whose first listing
    /// the launch sweeps.
    fn note_restored_host(&mut self, host: &Host) {
        if !host.is_local() && !self.restored_hosts.contains(host) {
            self.restored_hosts.push(host.clone());
        }
    }

    /// A restored split tab: each zone of its own resolved profile, on its
    /// own host, attaching or starting there independently
    /// (`session::resolve_zone`, [`Workspace::restored_zone`]), and saying
    /// in its own dim line when its recorded profile is gone.
    fn restore_zones(&mut self, zones: RestoredZoneNode, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        let (tree, leaves, active_id) = zones.into_tree();
        let mut started = Vec::new();
        let mut notes = Vec::new();
        for (id, zone) in leaves {
            let profile = config.profiles[zone.profile].clone();
            if let Some(name) = &zone.missing {
                log::warn!("session restore: no profile named {name:?}, using the default profile");
                notes.push((id, missing_profile_text(name, &profile.name)));
            }
            let gone = zone.missing.as_deref();
            match zone.host {
                Ok(host) => {
                    self.note_restored_host(&host);
                    let (profile, start) = self.restored_zone(&profile, &host, zone.cwd, zone.session.as_ref(), gone, &config, cx);
                    started.push((id, ZoneSpec::of(profile, host, &config), start));
                }
                // The zone's remote is gone, or its profile's can't be
                // used: it says why and starts nothing, and isn't recorded
                // again (a message zone has no record). This machine is only
                // its stand-in host (`Zone::inherited_host` gives none).
                Err(problem) => {
                    let theme = config.profile_theme(&profile);
                    let message = cx.new(|cx| Terminal::message(&refused_text(&problem), theme, &config, cx));
                    started.push((id, ZoneSpec::of(profile, Host::Local, &config), ZoneStart::Terminal(message)));
                }
            }
        }
        let starts = self.starts.clone();
        let view = cx.new(|cx| {
            ZoneTreeView::from_restored(tree, started, active_id, starts, window, cx).with_strip_height(tab_bar_height())
        });
        for (id, note) in notes {
            view.update(cx, |zones, cx| zones.note_zone(id, &note, cx));
        }
        let subscriptions = Self::zone_tab_subscriptions(&view, window, cx);
        let tab = Tab::new(view, TabOrigin::Local, subscriptions, cx);
        self.insert_tab(tab, None, window, cx);
    }

    /// The tab the next launch should show: the active one, or, while the
    /// settings tab is active (it is not recorded), the tab it opened from
    /// when that is still open.
    fn restored_active(&self) -> Option<TabId> {
        let active = self.active_tab()?;
        match &active.content {
            TabContent::Zones(_) => Some(active.id),
            TabContent::Settings(_) => {
                self.settings_from.filter(|from| self.tabs.iter().any(|tab| tab.id == *from)).or(Some(active.id))
            }
        }
    }

    /// This window as session restore records it.
    pub fn snapshot(&self, window: &Window, cx: &App) -> WindowState {
        let mut tabs: Vec<SnapshotTab> = Vec::new();
        let mut active = None;
        let shown = self.restored_active();
        for tab in &self.tabs {
            if Some(tab.id) == shown {
                active = Some(tabs.len());
            }
            // The settings tab is never recorded (OpenSpec change
            // `settings-in-a-tab`, decision 6), whatever its origin.
            let zones = match &tab.content {
                TabContent::Zones(zones) => zones,
                TabContent::Settings(_) => {
                    tabs.push(SnapshotTab::Skip);
                    continue;
                }
            };
            tabs.push(match tab.origin {
                TabOrigin::Message => SnapshotTab::Skip,
                TabOrigin::Local => {
                    let z = zones.read(cx);
                    // Zones that only show a message (a failed attach) aren't
                    // recorded, and neither is a tab of nothing else.
                    match session::record_zones(z.tree(), z.active_id(), &z.zone_records(cx)) {
                        None => SnapshotTab::Skip,
                        Some(recorded) => SnapshotTab::Local {
                            // The active zone's, which an earlier Brindle
                            // restores every zone with.
                            profile: recorded.profile,
                            // Where it runs, which its profile may no longer name.
                            remote: recorded.remote,
                            cwd: recorded.cwd,
                            title: tab.manual_title.clone(),
                            zones: recorded.zones,
                            // A single zone's session is the tab's.
                            session: recorded.session,
                        },
                    }
                }
            });
        }
        let (tabs, active) = session::collapse(&tabs, active.unwrap_or(0));
        let maximized = matches!(window.window_bounds(), WindowBounds::Maximized(_));
        if !maximized {
            let outer = window.window_bounds().get_bounds().size;
            let inner = window.inner_window_bounds().get_bounds().size;
            self.windowed_size.set(recorded_size(self.windowed_size.get(), outer, inner));
        }
        let size = self.windowed_size.get();
        WindowState {
            width: Some(f32::from(size.width).round()),
            height: Some(f32::from(size.height).round()),
            maximized,
            active,
            tabs,
        }
    }

    /// Stores this window's snapshot, when session restore is on and this
    /// process owns the session.
    pub fn record_session(&self, window: &Window, cx: &mut Context<Self>) {
        if self.quitting || !cx.update_global(|store: &mut SessionStore, _| store.is_owner()) {
            return;
        }
        let state = self.snapshot(window, cx);
        let (id, order) = (self.window_id, self.order);
        cx.update_global(|store: &mut SessionStore, _| store.record(id, order, state));
    }

    /// Brindle is quitting, or this window is closing, which quits it:
    /// records the window while its zones still know their sessions, then
    /// has every tab's terminals leave their programs as their `Closing`
    /// says ([`Terminal::quit_with`]: profile tabs' sessions are detached, `-e`
    /// ones end). Their drops would do the same, but GPUI doesn't always
    /// run them before the process exits: on Windows the focused
    /// terminal's view outlives the exit, held by the input handler of a
    /// window whose destruction never runs. Once is enough.
    pub fn quit(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.quitting {
            return;
        }
        self.record_session(window, cx);
        self.quitting = true;
        // An agent the conversations palette started ends (decision 12).
        self.close_palette_chooser(cx);
        // Each tab's kept sessions are detached with its layout.
        for (index, (tab, zones)) in self.tabs.iter().filter_map(|tab| Some((tab, tab.zones()?))).enumerate() {
            let title = tab.manual_title.clone();
            zones.update(cx, |zones, cx| zones.quit_all(&self.origin, index, title.as_deref(), cx));
        }
    }

    /// Keeps each local tab's layout current on its sessions' servers
    /// (`ZoneTreeView::send_layout`, which sends only changes): called once a
    /// second with the session recorder, so a change reaches the server
    /// within about a second, and a Brindle that crashes leaves its splits.
    pub fn send_layouts(&self, cx: &App) {
        if self.quitting {
            return;
        }
        // The settings tab holds no zones: the layout's tab index counts the others.
        for (index, (tab, zones)) in self.tabs.iter().filter_map(|tab| Some((tab, tab.zones()?))).enumerate() {
            if tab.origin == TabOrigin::Local {
                zones.read(cx).send_layout(&self.origin, index, tab.manual_title.as_deref(), cx);
            }
        }
    }

    fn settings(cx: &App) -> &Config {
        &Settings::get(cx).config
    }

    pub fn active_theme(&self, cx: &App) -> Theme {
        self.active_tab()
            .map(|t| t.theme(&self.previews, cx))
            .unwrap_or_else(|| Self::settings(cx).theme(None))
    }

    /// The strip's order, by id, as the [`Tabs`] model takes it.
    fn order(&self) -> Vec<TabId> {
        self.tabs.iter().map(|tab| tab.id).collect()
    }

    /// The active tab's index in `tabs`; `None` with no tabs.
    fn active_ix(&self) -> Option<usize> {
        self.strip.active_in(&self.order())
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active_ix()?)
    }

    /// The index of the tab `id`, while it is open.
    fn tab_ix(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// The active directory only has meaning to a new tab on the same host
    /// or container as the active zone ([`same_endpoint`]).
    fn active_cwd_for(&self, host: &Host, cx: &App) -> Option<PathBuf> {
        // The settings tab has no zone, so a new tab opened from it follows nothing.
        let zones = self.active_tab()?.zones()?.read(cx);
        let zone = zones.active_zone()?;
        if !same_endpoint(&zone.host, host) {
            return None;
        }
        zone.content.working_directory(cx)
    }

    /// Opens a tab for the request on its profile's endpoint.
    pub fn launch(&mut self, request: LaunchRequest, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx);
        let Some(profile) = config.profiles.get(request.profile).cloned() else {
            // A shortcut past the last profile, or a menu choice a reload
            // made stale: a message tab says so.
            let text = no_such_profile_text(request.profile, config.profiles.len());
            log::warn!("{}", text.trim_end());
            let profile = config.profiles[config.default_profile_index()].clone();
            self.open_message_tab(profile, &text, window, cx);
            return;
        };
        match Host::of(config, &profile) {
            Ok(host) => self.launch_on(request, host, window, cx),
            // The profile's remote isn't defined, or is an unread inline
            // table: the tab says so and starts nothing, here or there.
            Err(problem) => {
                let text = refused_text(&problem);
                log::warn!("{}", text.trim_end());
                self.open_message_tab(profile, &text, window, cx);
            }
        }
    }

    /// Opens a tab for the request on `host`, which runs its session and,
    /// from now on, its splits: the profile's endpoint for an ordinary
    /// launch ([`Workspace::launch`]), this machine for the config editor
    /// ([`config_editor_launch`]).
    fn launch_on(&mut self, request: LaunchRequest, host: Host, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        let Some(profile) = config.profiles.get(request.profile).cloned() else {
            log::warn!("no profile #{}", request.profile + 1);
            return;
        };
        let has_tabs = !self.tabs.is_empty();
        let (kind, ask, pins) = (profile.kind(), profile.ask_cwd, profile.pins_directory());
        let start = match launch_plan(kind, request.with) {
            LaunchPlan::Terminal { command, opener } => {
                // New tabs follow the current directory only on the same
                // endpoint, unless the destination profile pins one.
                let cwd = match zone_start(request.cwd, &host, kind, ask, pins, opener, has_tabs) {
                    DirStart::Start(NewTabCwd::Given(cwd)) => Some(Requested::path(cwd)),
                    DirStart::Start(NewTabCwd::FollowActive) => directory::followed(self.active_cwd_for(&host, cx)),
                    DirStart::Start(NewTabCwd::ProfileDefault) => None,
                    // The profile asks: the directory palette first.
                    DirStart::Ask => {
                        let active = self.active_cwd_for(&host, cx);
                        self.ask_directory(profile, host, directory::DirThen::Tab, active, window, cx);
                        return;
                    }
                };
                let request = NewTerminal { profile: profile.clone(), host: host.clone(), command, cwd };
                ZoneStart::Terminal(self.starts.terminal(request, &config, cx))
            }
            LaunchPlan::Agent { by, first, choose: None, options } => {
                let start = match zone_start(request.cwd, &host, kind, ask, pins, by.opener(), has_tabs) {
                    DirStart::Start(start) => start,
                    // Nothing says where, or the profile asks: the directory palette first.
                    DirStart::Ask => {
                        let active = self.active_cwd_for(&host, cx);
                        self.ask_directory(profile, host, directory::DirThen::Tab, active, window, cx);
                        return;
                    }
                };
                let opened = by.opened();
                if let Some(dir) = recorded_dir(&start, directory::pinned(&profile), &opened) {
                    directory::record_dir(&host, &dir, cx);
                }
                let cwd = self.agent_start_cwd(start, &host, cx);
                let remembered = AgentOptionsStore::starting(&profile, cx);
                let request = NewAgent::Spawn { profile: profile.clone(), host: host.clone(), cwd, opened, first, remembered, options };
                ZoneStart::Agent(self.starts.agent(request, cx))
            }
            // `-c`, `-r`: the zone's agent starts choosing (OpenSpec change
            // `agents-session-list` decision 8).
            // Never with `-o` (`agents-option-flags` decision 4).
            LaunchPlan::Agent { by, first, choose: Some(choose), options: _ } => {
                let (start, opened) = (agent_cwd(request.cwd, &host), by.opened());
                if let Some(dir) = recorded_dir(&start, directory::pinned(&profile), &opened) {
                    directory::record_dir(&host, &dir, cx);
                }
                let cwd = self.agent_start_cwd(start, &host, cx);
                let (remembered, profile, host) = (AgentOptionsStore::starting(&profile, cx), profile.clone(), host.clone());
                let cwd = crate::agent::spawn::ChoosingDir::Asked(cwd);
                let request = NewAgent::Choosing { profile, host, cwd, opened, first, launch: Some(choose), remembered };
                ZoneStart::Agent(self.starts.agent(request, cx))
            }
        };
        self.insert_zone_tab(profile, host, start, true, window, cx);
    }

    /// The directory an agent zone on `host` is asked to start in, for
    /// `start`: the one given, the active zone's (looked up only then, on
    /// `host`), or none, for the profile's default (`agent::spawn::directory`).
    fn agent_start_cwd(&self, start: NewTabCwd, host: &Host, cx: &App) -> Option<PathBuf> {
        match start {
            NewTabCwd::Given(cwd) => Some(cwd),
            NewTabCwd::FollowActive => self.active_cwd_for(host, cx),
            NewTabCwd::ProfileDefault => None,
        }
    }

    /// A tab on `host` showing `start`'s zone alone: inserted after the
    /// active tab and activated when `activate`, else at the end. Launched,
    /// attached and restored sessions open this way: `host` is the one
    /// they run on.
    fn insert_zone_tab(
        &mut self,
        profile: Profile,
        host: Host,
        start: ZoneStart,
        activate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let spec = ZoneSpec::of(profile, host, Self::settings(cx));
        let starts = self.starts.clone();
        let view = cx.new(|cx| ZoneTreeView::new(spec, start, starts, window, cx).with_strip_height(tab_bar_height()));
        let subscriptions = Self::zone_tab_subscriptions(&view, window, cx);
        let tab = Tab::new(view, TabOrigin::Local, subscriptions, cx);
        let id = tab.id;
        if activate {
            self.insert_tab(tab, None, window, cx);
        } else {
            let at = self.tabs.len();
            self.insert_tab_inactive(tab, Some(at), cx);
        }
        id
    }

    /// Opens a tab a sweep grouped from `host`'s detached sessions
    /// ([`crate::layout::group`]) at the end, with `profile`: one session as
    /// [`Workspace::insert_zone_tab`] does, several in their recorded
    /// split with its active zone focused, either way with the recorded
    /// title. It is activated only when it is the window's first tab.
    #[cfg(any(target_os = "linux", windows))]
    fn insert_layout_tab(
        &mut self,
        host: Host,
        tab: crate::layout::LayoutTab<(SessionInfo, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config = Self::settings(cx).clone();
        let activate = self.tabs.is_empty();
        let title = tab.title.clone();
        let id = match tab.into_single() {
            Ok((info, index)) => {
                let profile = config.profiles[index].clone();
                let start = Self::attached_zone(&host, &info, &profile, &config, cx);
                self.insert_zone_tab(profile, host, start, activate, window, cx)
            }
            Err(tab) => {
                let (tree, leaves, active) = tab.into_tree();
                // Each zone as what its session is, of the profile its own
                // session gives it (`zones-mixed-tabs` decision 9).
                let zones: Vec<_> = leaves
                    .into_iter()
                    .map(|(id, (info, index))| {
                        let profile = config.profiles[index].clone();
                        let start = Self::attached_zone(&host, &info, &profile, &config, cx);
                        (id, ZoneSpec::of(profile, host.clone(), &config), start)
                    })
                    .collect();
                let starts = self.starts.clone();
                let view = cx.new(|cx| {
                    ZoneTreeView::from_restored(tree, zones, active, starts, window, cx).with_strip_height(tab_bar_height())
                });
                let subscriptions = Self::zone_tab_subscriptions(&view, window, cx);
                let tab = Tab::new(view, TabOrigin::Local, subscriptions, cx);
                let id = tab.id;
                if activate {
                    self.insert_tab(tab, None, window, cx);
                } else {
                    let at = self.tabs.len();
                    self.insert_tab_inactive(tab, Some(at), cx);
                }
                id
            }
        };
        if let Some(title) = title
            && let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id)
        {
            tab.set_manual_title(&title, cx);
        }
    }

    /// The detached session a restored zone recorded, of either kind, when
    /// the launch's listing still has it ([`crate::reattach::Detached::take`]).
    #[cfg(any(target_os = "linux", windows))]
    fn take_detached(recorded: &session::ServerSession, cx: &mut App) -> Option<SessionInfo> {
        cx.try_global::<crate::reattach::Detached>()?;
        cx.update_global(|detached: &mut crate::reattach::Detached, _| detached.take(recorded))
    }

    /// A zone attached to the detached session `info` of `host`'s server,
    /// of the session's kind: a terminal closing as `profile` says, or an
    /// agent zone showing its conversation.
    #[cfg(any(target_os = "linux", windows))]
    fn attached_zone(
        host: &Host,
        info: &SessionInfo,
        profile: &Profile,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> ZoneStart {
        match crate::reattach::session_kind(info) {
            TabKind::Terminal => ZoneStart::Terminal(Self::attached_terminal(host, info, profile, config, cx)),
            TabKind::Agent => {
                let listed = crate::server::ListedSession::of(info);
                let directory = info.cwd.as_ref().map(PathBuf::from);
                let started_with = info.profile.clone();
                ZoneStart::Agent(cx.new(|cx| {
                    Agent::attach(profile, host, listed.session, listed.key, false, directory, started_with, cx)
                }))
            }
        }
    }

    /// A terminal attached to the detached session `info` of `host`'s
    /// server, closing as `profile` says.
    #[cfg(any(target_os = "linux", windows))]
    fn attached_terminal(
        host: &Host,
        info: &SessionInfo,
        profile: &Profile,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> Entity<Terminal> {
        // At the session's own size, so attaching resizes nothing; one
        // listed with no usable size starts at the default grid.
        let listed = crate::server::ListedSession::of(info);
        let size = crate::terminal::GridSize::listed(listed.size);
        let request = crate::server::client::AttachRequest {
            session: listed.session,
            key: listed.key,
            when: crate::server::client::Attaching::Now { cols: size.cols, rows: size.rows },
        };
        let what = crate::reattach::label(info);
        cx.new(|cx| Terminal::attach(host, request, what, profile, config, cx))
    }

    /// A restored zone of `profile` on `host`, and the profile it runs.
    /// Its recorded session is attached: on this machine when the launch's
    /// listing found it still detached, as what the session is, under
    /// `profile` when that is of the session's kind and else the profile
    /// the sweep's rule gives the session (`zones-mixed-tabs` decision 8);
    /// on a remote endpoint once its listing there confirms it, which the
    /// zone waits for, saying it is connecting. Otherwise `profile` is
    /// started anew in `cwd`. `gone` names the profile the zone recorded
    /// when `profile` stands in for it: an agent zone attached under it
    /// continues only with that one.
    #[allow(clippy::too_many_arguments, reason = "the recorded zone's parts, each a value the caller holds")]
    fn restored_zone(
        &mut self,
        profile: &Profile,
        host: &Host,
        cwd: PathBuf,
        recorded: Option<&session::ServerSession>,
        gone: Option<&str>,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> (Profile, ZoneStart) {
        let kind = TabKind::of(profile.kind());
        #[cfg(any(target_os = "linux", windows))]
        match recorded {
            Some(recorded) if !host.is_local() => {
                self.restored_sessions.push((host.clone(), recorded.clone()));
                let key = crate::server::SessionKey::from_wire(&recorded.key);
                let start = match kind {
                    TabKind::Terminal => {
                        let request = crate::server::client::AttachRequest {
                            session: recorded.id,
                            key,
                            when: crate::server::client::Attaching::Recorded,
                        };
                        let what = host.name();
                        ZoneStart::Terminal(cx.new(|cx| Terminal::attach(host, request, what, profile, config, cx)))
                    }
                    TabKind::Agent => ZoneStart::Agent(cx.new(|cx| {
                        let started_with = gone.map(str::to_string);
                        Agent::attach(profile, host, recorded.id, key, true, Some(cwd), started_with, cx)
                    })),
                };
                return (profile.clone(), start);
            }
            Some(recorded) => {
                if let Some(info) = Self::take_detached(recorded, cx) {
                    // `profile` is the config's own (`session::resolve_zone`).
                    let profile = match config.profile_index(&profile.name) {
                        Some(ix) => config.profiles[crate::reattach::restored_profile(&info, ix, host, config)].clone(),
                        None => profile.clone(),
                    };
                    let start = Self::attached_zone(host, &info, &profile, config, cx);
                    return (profile, start);
                }
            }
            None => {}
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = (recorded, gone);
        let start = match kind {
            TabKind::Terminal => {
                let request = NewTerminal { profile: profile.clone(), host: host.clone(), command: None, cwd: Some(Requested::path(cwd)) };
                ZoneStart::Terminal(self.starts.terminal(request, config, cx))
            }
            TabKind::Agent => {
                let (remembered, profile, host) = (AgentOptionsStore::starting(profile, cx), profile.clone(), host.clone());
                let opened = OpenedBy::Window;
                let request =
                    NewAgent::Spawn { profile, host, cwd: Some(cwd), opened, first: None, remembered, options: Vec::new() };
                ZoneStart::Agent(self.starts.agent(request, cx))
            }
        };
        (profile.clone(), start)
    }

    /// Opens `sessions` (detached sessions of this machine nothing restored
    /// took) as tabs after the others: those detached with one tab's layout
    /// together in its split, the rest one per tab, in the order
    /// [`crate::layout::group`] gives, of both kinds. Each zone takes the
    /// profile its own session was started with, or the default one when
    /// that is gone or remote ([`crate::reattach::local_profile`]). The
    /// active tab stays the same.
    pub fn attach_detached(&mut self, sessions: Vec<SessionInfo>, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "linux", windows))]
        {
            let config = Self::settings(cx).clone();
            for tab in crate::layout::group(sessions) {
                // The launch listed this machine's sessions.
                let tab = crate::reattach::zone_profiles(tab, &Host::Local, &config, None);
                self.insert_layout_tab(Host::Local, tab, window, cx);
            }
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = (sessions, window, cx);
    }

    /// The remote endpoints of the restored tabs, each once.
    pub fn restored_hosts(&self) -> &[Host] {
        &self.restored_hosts
    }

    /// Opens a tab at the end for each session `host`'s first listing of the
    /// launch has that the launch attaches ([`crate::reattach::swept_tabs`]):
    /// not restored into a zone, not shown here already, and with no owner
    /// that may come back. Each zone takes the profile
    /// [`crate::reattach::session_profile`] gives its own session, on `host`
    /// whatever that profile targets. The active tab stays the same, and
    /// the replays raise no bells or notifications.
    #[cfg(any(target_os = "linux", windows))]
    pub fn attach_swept(&mut self, host: Host, listed: Vec<SessionInfo>, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        let mut skip: Vec<session::ServerSession> =
            self.restored_sessions.iter().filter(|(on, _)| *on == host).map(|(_, s)| s.clone()).collect();
        skip.extend(self.sessions_on(&host, cx));
        let first = self.profile_on(&host, cx);
        let tabs = crate::reattach::swept_tabs(listed, &skip, &host, &config, first.as_deref());
        if tabs.is_empty() {
            return;
        }
        log::info!("attaching {} detached session tab(s) on {}", tabs.len(), host.name());
        for tab in tabs {
            self.insert_layout_tab(host.clone(), tab, window, cx);
        }
    }

    /// The name of the profile of the first zone on `host`, in tab order
    /// then tree order: the one lookup [`crate::reattach::session_profile`]
    /// needs from the window.
    #[cfg(any(target_os = "linux", windows))]
    fn profile_on(&self, host: &Host, cx: &App) -> Option<String> {
        self.tabs.iter().filter_map(|tab| tab.zones()).find_map(|zones| zones.read(cx).profile_on(host))
    }

    /// The sessions this window's zones on `host` show (or are attaching).
    #[cfg(any(target_os = "linux", windows))]
    fn sessions_on(&self, host: &Host, cx: &App) -> Vec<session::ServerSession> {
        self.tabs.iter().filter_map(|tab| tab.zones()).flat_map(|zones| zones.read(cx).sessions_on(host, cx)).collect()
    }

    /// Inserts `tab` at `index` (default: after the active tab) and activates it.
    fn insert_tab(&mut self, tab: Tab, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let id = tab.id;
        self.insert_tab_inactive(tab, index, cx);
        self.activate(Pick::Tab(id), window, cx);
    }

    /// Inserts `tab` at `index` (default: after the active tab) without
    /// activating it; the active tab stays the same, unless this is the
    /// window's first tab ([`Tabs::insert_at`]).
    fn insert_tab_inactive(&mut self, tab: Tab, index: Option<usize>, cx: &mut Context<Self>) {
        let index = self.strip.insert_at(&self.order(), tab.id, index);
        if self.previews.any() {
            self.restyle_tab(&tab, cx);
        }
        self.tabs.insert(index, tab);
        cx.notify();
    }

    /// Opens profile `ix` in a new tab.
    fn open_profile(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.launch(LaunchRequest::profile(ix), window, cx);
    }

    /// Opens the profile a palette row or a menu item chose, `key` being its
    /// key and `listed` its place when it was listed: the profile the config
    /// has under that key now, else (renamed or removed since) the one at
    /// `listed`, as before keys.
    fn open_profile_keyed(&mut self, key: Option<&ProfileKey>, listed: usize, window: &mut Window, cx: &mut Context<Self>) {
        let ix = key.and_then(|key| Self::settings(cx).find_profile(key)).unwrap_or(listed);
        self.open_profile(ix, window, cx);
    }

    fn zone_tab_subscriptions(
        view: &Entity<ZoneTreeView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(view, window, |this, view, event, window, cx| this.on_zone_tree_event(view, event, window, cx)),
            cx.subscribe_in(view, window, |this, view, request: &ZoneMenuRequest, window, cx| {
                this.open_zone_menu(view, request, window, cx)
            }),
            cx.subscribe_in(view, window, |this, view, ask: &CloseZoneAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.open_close_confirm(CloseTarget::Zone { tab, zone: ask.zone }, ask.busy.clone(), window, cx);
            }),
            // From any tab: an opener can fail after its tab went to the
            // background.
            cx.subscribe(view, |this, _, LinkFailed(text): &LinkFailed, cx| this.show_notice(text.clone(), cx)),
            cx.subscribe_in(view, window, |this, _, confirm: &ConfirmLink, window, cx| {
                this.open_link_confirm(confirm.uri.clone(), confirm.back.clone(), window, cx);
            }),
            cx.subscribe_in(view, window, |this, _, ask: &RuleEditorAsk, window, cx| {
                this.open_rule_editor(ask.clone(), window, cx);
            }),
            cx.subscribe_in(view, window, |this, view, ask: &SplitAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.open_split_palette(tab, ask, window, cx);
            }),
            cx.subscribe_in(view, window, |this, view, ask: &DirectoryAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                let then = directory::DirThen::Split { tab, zone: ask.zone, axis: ask.axis };
                this.ask_directory(ask.profile.clone(), ask.host.clone(), then, ask.active.clone(), window, cx);
            }),
            cx.subscribe(view, |this, _, SplitRefused(refusal): &SplitRefused, cx| {
                this.show_notice(refusal.text(), cx);
            }),
            cx.subscribe_in(view, window, |this, view, ask: &ConversationsAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.open_zone_conversations(ZoneAt { tab, zone: ask.zone }, window, cx);
            }),
            // An agent zone's options palette and a set its server refused
            // (OpenSpec change `agents-commands`).
            cx.subscribe_in(view, window, |this, view, ask: &OptionsAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.open_agent_options(ZoneAt { tab, zone: ask.zone }, ask.option.as_deref(), window, cx);
            }),
            cx.subscribe(view, |this, _, OptionRefused(text): &OptionRefused, cx| this.show_notice(text.clone(), cx)),
            // A prompt's attachments (OpenSpec change
            // `agents-prompt-context`): Attach File…'s path, a terminal's
            // output for an agent zone, and a refused attachment.
            cx.subscribe_in(view, window, |this, view, ask: &AttachFileAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.ask_attach_file(ZoneAt { tab, zone: ask.zone }, window, cx);
            }),
            cx.subscribe_in(view, window, |this, view, send: &SendOutput, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.send_output(tab, send, window, cx);
            }),
            cx.subscribe(view, |this, _, AttachNotice(text): &AttachNotice, cx| this.show_notice(text.clone(), cx)),
            cx.subscribe_in(view, window, |this, view, ask: &ConversationAsk, window, cx| {
                let Some(tab) = this.tabs.iter().find(|t| t.holds(view)).map(|t| t.id) else { return };
                this.on_conversation_ask(tab, ask, window, cx);
            }),
        ]
    }

    /// The palette a split asks with: `ask`'s profiles, each row as the
    /// profile picker shows it, choosing one splitting `ask`'s zone of tab
    /// `tab` with it.
    fn open_split_palette(&mut self, tab: TabId, ask: &SplitAsk, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx);
        let (keys, profiles): (Vec<ProfileKey>, Vec<Profile>) = ask
            .profiles
            .iter()
            .filter_map(|key| config.find_profile(key).map(|ix| (key.clone(), config.profiles[ix].clone())))
            .unzip();
        let rows = profile_rows(&profiles, &[]);
        let palette = cx.new(|cx| Palette::list(rows, "Split with profile…", cx));
        let kind = PaletteKind::SplitProfile { keys, tab, zone: ask.zone, axis: ask.axis };
        self.show_palette(palette, kind, window, cx);
    }

    /// Shows `text` on the config line as a transient notice, until it is
    /// dismissed or its lifetime has passed (`notices::NOTICE_LIFETIME`).
    /// The time is the executor's clock (the system's in the app, the test
    /// executor's in a test window), read here and passed in (`fcis R3`).
    /// The active zone's agent, when it is an agent zone.
    fn active_agent(&self, cx: &App) -> Option<Entity<Agent>> {
        let view = self.active_tab()?.zones()?.read(cx).active_content()?.agent_view()?.clone();
        Some(view.read(cx).agent().clone())
    }

    /// `agent_forget_options` (OpenSpec change `agents-option-memory`,
    /// decision 6): the active agent zone's profile forgets the option
    /// values it remembers, and the notice line says so. No open zone's
    /// options change: they are the agents'. Nothing outside an agent zone
    /// of a remembering profile.
    fn forget_agent_options(&mut self, _: &AgentForgetOptions, _: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.active_agent(cx).and_then(|agent| agent.read(cx).remembering_profile(cx)) else { return };
        let forgot = cx.has_global::<AgentOptionsStore>()
            && cx.update_global(|store: &mut AgentOptionsStore, _| store.forget(&profile.name));
        self.show_notice(forgot_options_notice(&profile.name, forgot), cx);
    }

    fn show_notice(&mut self, text: String, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.notices.push(text, now);
        self.expire_notices(now, cx);
    }

    /// Shows each of `texts` as [`Self::show_notice`] does, the last as the
    /// newest.
    pub fn show_notices(&mut self, texts: &[String], cx: &mut Context<Self>) {
        for text in texts {
            self.show_notice(text.clone(), cx);
        }
    }

    /// Drops the notices whose time is up at `now`.
    fn expire_notices(&mut self, now: std::time::Instant, cx: &mut Context<Self>) {
        let next = self.notices.expire(now).map(|deadline| deadline.saturating_duration_since(now));
        self.apply_notices(next, cx);
    }

    /// The config line's dismiss button and `dismiss_notices`: drops the
    /// transient notices, and only those.
    fn dismiss_notices(&mut self, _: &DismissNotices, _: &mut Window, cx: &mut Context<Self>) {
        self.notices.dismiss_all();
        self.apply_notices(None, cx);
    }

    /// Puts the notices' texts on the config line, and waits `next`, until
    /// the next deadline, in place of the deadline waited for before.
    fn apply_notices(&mut self, next: Option<std::time::Duration>, cx: &mut Context<Self>) {
        self.put_notices_on_the_config_line(cx);
        self.notice_expiry = match next {
            Some(wait) => cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.expire_notices(cx.background_executor().now(), cx)).ok();
            }),
            None => Task::ready(()),
        };
        cx.notify();
    }

    /// Gives `Settings` the notices' texts, which it words into the config
    /// line after its own.
    fn put_notices_on_the_config_line(&self, cx: &mut Context<Self>) {
        let texts = self.notices.texts().map(str::to_string).collect();
        cx.update_global(|settings: &mut Settings, _| settings.set_transient_notices(texts));
    }

    /// A zone asked for its header menu (it has focus by now). The menu
    /// opens only in the active tab, whose zones are the ones shown.
    fn open_zone_menu(
        &mut self,
        view: &Entity<ZoneTreeView>,
        request: &ZoneMenuRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.active_tab().is_some_and(|t| t.holds(view));
        if !shown {
            return;
        }
        let menu = ActionMenu::new(request.rows.clone(), &menu_shortcuts(&request.rows, cx));
        let at = request.at;
        self.open_context_menu(menu, MenuFor::Zone, request.tokens, at, request.press.as_ref(), window, cx);
    }

    fn on_zone_tree_event(
        &mut self,
        view: &Entity<ZoneTreeView>,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tabs.iter().position(|t| t.holds(view)) else {
            return;
        };
        match event {
            TerminalEvent::Exited => self.remove_tab(self.tabs[ix].id, window, cx),
            TerminalEvent::Bell | TerminalEvent::Notify(_) | TerminalEvent::Status(_) => {
                self.on_attention(ix, event, window, cx)
            }
            TerminalEvent::Notify99(notify) => match &notify.request {
                Request99::Show(_) => self.on_attention(ix, event, window, cx),
                Request99::Close(id) => {
                    if let Some(report) = Notifier::close_program(notify.terminal.entity_id(), id, cx) {
                        Self::write_osc99_report(&notify.terminal, report, cx);
                    }
                }
                Request99::Alive(id) => {
                    let reply = Notifier::answer_alive(notify.terminal.entity_id(), id, cx);
                    Self::write_osc99_report(&notify.terminal, reply, cx);
                }
            },
            TerminalEvent::TitleChanged => {
                // The tree says so when another zone becomes active, whose
                // badge the face then shows.
                if self.tabs[ix].refresh_title(cx) | self.refresh_badge(ix, cx) {
                    cx.notify();
                }
                // And when a zone closed, which may be the one the close
                // confirmation asks about.
                self.drop_stale_confirm(window, cx);
                // And when a split or a replaced agent brought a zone in,
                // which is shown if its tab is.
                self.follow_shown_zones(window, cx);
            }
        }
    }

    /// Takes tab `ix`'s badge from its active zone's cached one; true when
    /// it changed.
    fn refresh_badge(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        let badge = self.tabs[ix].zones().and_then(|zones| zones.read(cx).active_badge().cloned());
        let tab = &mut self.tabs[ix];
        let changed = tab.badge != badge;
        tab.badge = badge;
        changed
    }

    /// A bell, a notification request or a program status change from tab
    /// `ix`: marks the tab (the bell dot, the status dot),
    /// and raises a desktop notification if the tab isn't in front of the
    /// user (or the settings say always).
    fn on_attention(&mut self, ix: usize, event: &TerminalEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        let active = Some(self.tabs[ix].id) == self.strip.active();
        let visible = active && window.is_window_active();
        let always = notify::kitty::Occasion::Always;
        let (source, title, body, occasion, program) = match event {
            TerminalEvent::Bell => {
                if !visible {
                    self.tabs[ix].bell = true;
                    cx.notify();
                }
                (Source::Bell, "", "", always, None)
            }
            TerminalEvent::Notify(notice) => (notice.source, notice.title.as_str(), notice.body.as_str(), always, None),
            TerminalEvent::Notify99(notify) => {
                let Request99::Show(notice) = &notify.request else { return };
                let program = notify::ProgramNotice { source: notify.terminal.entity_id(), program: notice.program.clone() };
                (Source::Osc99, notice.title.as_str(), notice.body.as_str(), notice.occasion, Some(program))
            }
            TerminalEvent::Status(notice) => {
                self.refresh_status(ix, cx);
                let Some(notice) = notice else { return };
                (notice.source, notice.title.as_str(), notice.body.as_str(), always, None)
            }
            TerminalEvent::TitleChanged | TerminalEvent::Exited => return,
        };
        if !notify::policy::wanted(&Self::settings(cx).notifications, source, occasion, visible, active) {
            return;
        }
        let tab = &self.tabs[ix];
        let Some(zones) = tab.zones() else { return };
        let tab_title = notify::policy::TabTitle::of(tab.manual_title.as_deref(), &tab.title);
        // The zone it is about names its own profile.
        let profile = zones.read(cx).notifying_profile();
        let (summary, body) = notify::policy::layout(source, title, body, tab_title, &profile);
        let request = notify::Request {
            source,
            summary,
            body,
            window: window.window_handle().window_id(),
            tab: tab.id,
            program,
        };
        Notifier::send(request, cx);
    }

    fn write_osc99_report(terminal: &WeakEntity<Terminal>, text: String, cx: &mut App) {
        if terminal.update(cx, |terminal, _| terminal.write(text.into_bytes())).is_err() {
            log::debug!("an OSC 99 reply found its terminal closed");
        }
    }

    fn terminal_by_id(&self, source: gpui::EntityId, cx: &App) -> Option<Entity<Terminal>> {
        self.tabs
            .iter()
            .filter_map(|tab| tab.zones())
            .flat_map(|zones| zones.read(cx).terminals(cx))
            .find(|terminal| terminal.entity_id() == source)
    }

    fn on_notify_outcome(
        &mut self,
        _: &Entity<notify::NotifyEvents>,
        outcome: &notify::Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this_window = window.window_handle().window_id();
        match outcome {
            notify::Outcome::Show { window: target, tab, token } => {
                if *target == this_window {
                    self.show_tab(*tab, window, cx);
                    notify::activation::raise(window, token.as_deref(), cx);
                }
            }
            notify::Outcome::Report { window: target, source, text } => {
                if *target != this_window {
                    return;
                }
                match self.terminal_by_id(*source, cx) {
                    Some(terminal) => {
                        terminal.update(cx, |terminal, _| terminal.write(text.as_bytes().to_vec()));
                    }
                    None => log::debug!("an OSC 99 reply found its terminal closed"),
                }
            }
        }
    }

    /// Recomputes tab `ix`'s status dot from its terminals' records. Unlike
    /// the bell dot it isn't cleared by activating the tab: it goes when the
    /// records do (a new report, a new prompt, the user typing).
    fn refresh_status(&mut self, ix: usize, cx: &mut Context<Self>) {
        let status = self.tabs[ix].status_summary(cx);
        let (agent_working, progress) = match self.tabs[ix].zones() {
            Some(zones) => (zones.read(cx).agent_working(), zones.read(cx).progress_summary()),
            None => (false, None),
        };
        let badge = self.refresh_badge(ix, cx);
        let tab = &mut self.tabs[ix];
        if (tab.status, tab.agent_working, tab.progress) != (status, agent_working, progress) || badge {
            (tab.status, tab.agent_working, tab.progress) = (status, agent_working, progress);
            cx.notify();
        }
        self.refresh_motion(cx);
    }

    /// Each tab's face mark ([`mark::mark`]), in the strip's order.
    fn face_marks(&self) -> impl Iterator<Item = mark::Mark> + '_ {
        self.tabs.iter().map(|tab| mark::mark(tab.status, tab.agent_working))
    }

    /// Wants the motion clock while a tab's face shows a spinner (OpenSpec
    /// change `agents-zone-attention`, decision 1).
    fn refresh_motion(&self, cx: &mut Context<Self>) {
        let spins = self.face_marks().any(mark::Mark::is_spinner);
        Motion::want(cx.entity_id(), spins, cx);
    }

    /// Activates the tab with this id, if it is still open (a notification
    /// for it was clicked).
    fn show_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(Pick::Tab(tab_id), window, cx);
    }

    /// Makes the tab `pick` names the active one and, unless an overlay is
    /// open, gives its terminal focus. Nothing happens when there is no such
    /// tab.
    fn activate(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if !self.select(pick, window, cx) {
            return;
        }
        if !self.has_overlay(cx) {
            self.focus_active_tab(window, cx);
        }
    }

    /// Shows the tab `pick` names without moving focus: its bell clears,
    /// and its agent zones are told they show. False, changing nothing,
    /// when there is no such tab.
    fn select(&mut self, pick: Pick, window: &Window, cx: &mut Context<Self>) -> bool {
        let order = self.order();
        let Some(id) = self.strip.pick(&order, pick) else { return false };
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
            tab.bell = false;
        }
        self.follow_shown_zones(window, cx);
        cx.notify();
        true
    }

    /// Tells every agent zone whether it is shown: in the active tab while
    /// the window is active, focused or not (OpenSpec change
    /// `agents-usage-antigravity`, decision 4). A zone coming into view
    /// asks its host for Antigravity's limits when due, and one shown asks
    /// again at a turn's end. Called when the active tab changes, when the
    /// window is activated or left, and when a tab's zones change.
    fn follow_shown_zones(&self, window: &Window, cx: &mut App) {
        let active = self.strip.active().filter(|_| window.is_window_active());
        let mut agents = Vec::new();
        for (tab, zones) in self.tabs.iter().filter_map(|tab| Some((tab, tab.zones()?))) {
            let shown = Some(tab.id) == active;
            for zone in zones.read(cx).zones_in_order() {
                if let Some(view) = zone.content.agent_view() {
                    agents.push((view.read(cx).agent().clone(), shown));
                }
            }
        }
        let now = crate::agent::view::wall_now();
        for (agent, shown) in agents {
            agent.update(cx, |agent, cx| agent.set_shown(shown, now, cx));
        }
    }

    /// Focuses the active tab's terminal (the tab's own focus handle).
    fn focus_active_tab(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            window.focus(&tab.focus_handle(cx), cx);
        }
    }

    /// The strip asked to activate a tab. A pointer press activates it and
    /// puts focus in its terminal, as a key or a click elsewhere would; an
    /// arrow, home or end while the strip has focus only shows the tab, so
    /// focus stays on the strip, resting on the new active tab. The strip
    /// names the tab by its place as it last drew it, so the tab is found
    /// there at once.
    fn activate_from_strip(&mut self, request: &TabActivate, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.tabs.get(request.index).map(|tab| Pick::Tab(tab.id)) else { return };
        match request.by {
            Modality::Pointer => self.activate(pick, window, cx),
            Modality::Keyboard => {
                self.select(pick, window, cx);
            }
        }
    }

    /// `FocusTabStrip`: focus moves to the strip, on the active tab. Nothing
    /// happens while an overlay holds focus, or with no tabs.
    fn focus_tab_strip(&mut self, _: &FocusTabStrip, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_overlay(cx) || self.tabs.is_empty() {
            return;
        }
        window.focus(&self.strip_focus, cx);
        cx.notify();
    }

    /// A key while the strip has focus, after the tab list took its own
    /// (arrows, home, end): enter and escape return focus to the active
    /// tab's terminal. Anything else goes on to the window's bindings.
    fn strip_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.strip_focus.is_focused(window) || !returns_from_strip(&event.keystroke.key, event.keystroke.modifiers) {
            return;
        }
        cx.stop_propagation();
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    /// Removes the tab `id`, ending its terminals' programs. When it was the
    /// last tab on a remote endpoint that no profile connects to at launch,
    /// the launch stops waiting for that endpoint's first listing
    /// ([`crate::server::client::stop_listing`]), so it doesn't sweep it.
    fn remove_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tab_ix(id) else { return };
        #[cfg(any(target_os = "linux", windows))]
        let before: Vec<Host> = self.tabs.iter().flat_map(|tab| tab.hosts(cx)).collect();
        let order = self.order();
        let tab = self.tabs.remove(ix);
        let removed = match &tab.content {
            TabContent::Zones(zones) => {
                let removed = self.strip.removed(&order, id);
                zones.update(cx, |v, cx| v.shutdown_all(cx));
                removed
            }
            // Closing the settings tab discards them (OpenSpec change
            // `settings-in-a-tab`, decision 3): the previews end, the
            // dialog's edits go with it, and nothing is written. The tab
            // it opened from takes over, while that is still open.
            TabContent::Settings(_) => {
                let from = self.settings_from.take();
                let removed = self.strip.remove_preferring(&order, id, from);
                self.end_previews(cx);
                removed
            }
        };
        self.refresh_motion(cx);
        #[cfg(any(target_os = "linux", windows))]
        {
            let after: Vec<Host> = self.tabs.iter().flat_map(|tab| tab.hosts(cx)).collect();
            let eager = crate::reattach::eager_hosts(Self::settings(cx));
            for host in crate::reattach::endpoints_without_tabs(&before, &after, &eager) {
                crate::server::client::stop_listing(&host);
            }
        }
        match removed {
            Removed::Last => {
                // Nothing to restore for a window whose tabs all closed.
                let id = self.window_id;
                cx.update_global(|store: &mut SessionStore, _| store.forget(id));
                window.remove_window();
            }
            Removed::Active(active) => self.activate(Pick::Tab(active), window, cx),
        }
        self.drop_stale_confirm(window, cx);
    }

    // ---- actions ----------------------------------------------------------------

    fn open_message_tab(&mut self, profile: Profile, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        let theme = config.profile_theme(&profile);
        let terminal = cx.new(|cx| Terminal::message(text, theme, &config, cx));
        // A profile with no usable remote shows its message with this
        // machine as a stand-in host: nothing runs there, and the zone has no
        // endpoint to inherit (`Zone::inherited_host`), so a split or a
        // conversation from it resolves its profile afresh.
        let host = Host::of(&config, &profile).unwrap_or(Host::Local);
        let start = ZoneStart::Terminal(terminal);
        let spec = ZoneSpec::of(profile, host, &config);
        let starts = self.starts.clone();
        let view = cx.new(|cx| ZoneTreeView::new(spec, start, starts, window, cx).with_strip_height(tab_bar_height()));
        let tab = Tab::new(view, TabOrigin::Message, Vec::new(), cx);
        self.insert_tab(tab, None, window, cx);
    }

    fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let profile = Self::settings(cx).default_profile_index();
        self.open_profile(profile, window, cx);
    }

    fn new_tab_with_profile(&mut self, action: &NewTabWithProfile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_profile(action.0, window, cx);
    }

    fn close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.strip.active() {
            self.request_close_tab(active, window, cx);
        }
    }

    /// The user asked to close tab `id` (Close Tab, its ×, a middle click,
    /// its menu): at once, or after the confirmation when one of its agent
    /// zones is busy ([`close_plan`]). A background tab isn't activated.
    fn request_close_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tab_ix(id) else { return };
        // The settings tab has no agent to be busy: it closes at once.
        let closing = self.tabs[ix].zones().map(|zones| zones.read(cx).closing(cx)).unwrap_or_default();
        match close_plan(&closing) {
            ClosePlan::Now => self.remove_tab(id, window, cx),
            ClosePlan::Ask(busy) => self.open_close_confirm(CloseTarget::Tab(id), busy, window, cx),
        }
    }

    /// Opens the close confirmation for `target`, naming `busy`, in place
    /// of any overlay. Cancel, escape and the backdrop leave everything as
    /// it was, focus going back to where it was; Close closes `target`.
    fn open_close_confirm(&mut self, target: CloseTarget, busy: Vec<BusyAgent>, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_overlay(OverlayKind::CloseConfirm, window, cx);
        let text = match (target, busy.as_slice()) {
            (CloseTarget::Rewind { tab, zone, .. }, _) => rewind_text(&self.agent_label(tab, zone, cx)),
            (CloseTarget::Clear { .. }, [agent, ..]) => clear_text(agent),
            (CloseTarget::Clear { .. } | CloseTarget::Zone { .. } | CloseTarget::Tab(_), _) => close_text(&busy),
        };
        let dialog = cx.new(|cx| CloseConfirm::new(text, cx));
        let confirmed = cx.subscribe_in(&dialog, window, |this, _, _: &Confirmed, window, cx| this.confirm_close(window, cx));
        // The slot closes itself on the dialog's `DismissEvent` (Cancel,
        // escape, the backdrop).
        let dismissed = cx.subscribe_in(&dialog, window, |this, _, _: &gpui::DismissEvent, _, cx| {
            if matches!(this.overlay, Overlay::CloseConfirm { .. }) {
                this.overlay = Overlay::Closed;
            }
            cx.notify();
        });
        self._confirm_subscriptions = vec![confirmed, dismissed];
        self.overlay = Overlay::CloseConfirm { target, busy };
        self.confirm.open(dialog, |this| &mut this.confirm, window, cx);
        cx.notify();
    }

    /// Close in the confirmation: it closes, giving focus back, then what
    /// it asked about closes, if it is still there. Nothing is asked
    /// again, even if the agent went idle meanwhile.
    fn confirm_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Overlay::CloseConfirm { target, .. } = std::mem::replace(&mut self.overlay, Overlay::Closed) else {
            return;
        };
        self.confirm.close(window, cx);
        self._confirm_subscriptions.clear();
        match target {
            CloseTarget::Tab(id) => self.remove_tab(id, window, cx),
            CloseTarget::Zone { tab, zone } => {
                if let Some(zones) = self.tab_zones(tab) {
                    zones.update(cx, |zones, cx| zones.close_zone_by_id(zone, window, cx));
                }
            }
            CloseTarget::Clear { tab, zone } => {
                if let Some(zones) = self.tab_zones(tab) {
                    zones.update(cx, |zones, cx| zones.clear_zone(zone, cx));
                }
            }
            CloseTarget::Rewind { tab, zone, entry } => {
                if let Some(zones) = self.tab_zones(tab) {
                    zones.update(cx, |zones, cx| zones.rewind_zone(zone, entry, cx));
                }
            }
        }
        cx.notify();
    }

    /// Agent zone `zone`'s agent's name, as its messages name it (the
    /// rewind confirmation's body).
    fn agent_label(&self, tab: TabId, zone: ZoneId, cx: &App) -> String {
        self.tab_zones(tab)
            .and_then(|zones| zones.read(cx).agent_of(zone, cx))
            .map_or_else(|| "The agent".to_string(), |agent| agent.read(cx).model().agent_label().to_string())
    }

    /// The close confirmation's target, while it is open and still there.
    /// One whose tab or zone went by another path (closed, exited) closes
    /// itself.
    fn drop_stale_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Overlay::CloseConfirm { target, .. } = &self.overlay else { return };
        let there = match *target {
            CloseTarget::Tab(id) => self.tab_ix(id).is_some(),
            CloseTarget::Zone { tab, zone } | CloseTarget::Clear { tab, zone } | CloseTarget::Rewind { tab, zone, .. } => {
                self.tab_zones(tab).is_some_and(|zones| zones.read(cx).has_zone(zone))
            }
        };
        if !there {
            self.overlay = Overlay::Closed;
            self.confirm.close(window, cx);
            self._confirm_subscriptions.clear();
            cx.notify();
        }
    }

    /// Opens the link confirmation for `uri`, a link an agent wrote, in
    /// place of any overlay. Cancel, escape and the backdrop open nothing;
    /// Open opens it. Either way focus goes back to `back`, the zone's
    /// prompt input.
    fn open_link_confirm(&mut self, uri: String, back: FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_overlay(OverlayKind::LinkConfirm, window, cx);
        let dialog = cx.new(|cx| LinkConfirm::new(uri.clone(), cx));
        let opened = cx.subscribe_in(&dialog, window, |this, _, _: &OpenLink, window, cx| this.open_confirmed_link(window, cx));
        // The slot closes itself on the dialog's `DismissEvent` (Cancel,
        // escape, the backdrop).
        let dismissed = cx.subscribe_in(&dialog, window, |this, _, _: &gpui::DismissEvent, window, cx| {
            if let Overlay::LinkConfirm { back, .. } = std::mem::replace(&mut this.overlay, Overlay::Closed) {
                window.focus(&back, cx);
            }
            cx.notify();
        });
        self._confirm_subscriptions = vec![opened, dismissed];
        self.overlay = Overlay::LinkConfirm { uri, back };
        self.link_confirm.open(dialog, |this| &mut this.link_confirm, window, cx);
        cx.notify();
    }

    /// Opens the rule editor on a pending permission request, in place of any
    /// overlay. Cancel, escape and the backdrop write and answer nothing;
    /// Save writes the rule, and the request is allowed once the config has
    /// been read again, so that the server has the rule before the answer.
    /// Focus goes back to the option that opened it.
    fn open_rule_editor(&mut self, ask: RuleEditorAsk, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_overlay(OverlayKind::RuleEditor, window, cx);
        let dialog = cx.new(|cx| RuleEditor::new(&ask, cx));
        let saved = cx.subscribe(&dialog, move |_, _, saved: &RuleSaved, cx| {
            let applied = crate::request_config_reload_then(cx);
            if !saved.answer {
                return;
            }
            let (agent, session, thread, entry) = (ask.agent.clone(), ask.session, ask.thread, ask.entry);
            cx.spawn(async move |_, cx| {
                // With no reload worker there is nothing to wait for.
                applied.await.ok();
                agent.update(cx, |agent, cx| agent.allow_once(session, thread, entry, cx));
            })
            .detach();
        });
        // The slot closes itself on the dialog's `DismissEvent`.
        let dismissed = cx.subscribe(&dialog, |this, _, _: &gpui::DismissEvent, cx| {
            if matches!(this.overlay, Overlay::RuleEditor) {
                this.overlay = Overlay::Closed;
            }
            cx.notify();
        });
        self._confirm_subscriptions = vec![saved, dismissed];
        self.overlay = Overlay::RuleEditor;
        self.rule_editor.open(dialog, |this| &mut this.rule_editor, window, cx);
        cx.notify();
    }

    /// Open in the link confirmation: it closes, giving focus back to the
    /// zone's prompt input, and the link goes to the opener, which plans it
    /// again; a failure shows on the config line as a terminal's does.
    fn open_confirmed_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Overlay::LinkConfirm { uri, back } = std::mem::replace(&mut self.overlay, Overlay::Closed) else {
            return;
        };
        self.link_confirm.close(window, cx);
        self._confirm_subscriptions.clear();
        window.focus(&back, cx);
        let failed = links::open_reporting(&uri, Settings::get(cx).link_opener());
        cx.spawn(async move |this, cx| {
            if let Some(text) = failed.await {
                this.update(cx, |this, cx| this.show_notice(text, cx)).ok();
            }
        })
        .detach();
        cx.notify();
    }

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(Pick::Next, window, cx);
    }

    fn prev_tab(&mut self, _: &PrevTab, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(Pick::Prev, window, cx);
    }

    fn activate_tab(&mut self, action: &ActivateTab, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(Pick::Target(action.0), window, cx);
    }

    /// Moves the active tab one place (`delta` -1 or 1), past an end to the
    /// other.
    fn move_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(active) = self.strip.active() {
            self.shift_tab(active, Shift::Wrapping(delta), cx);
        }
    }

    fn move_tab_left(&mut self, _: &MoveTabLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_tab(-1, cx);
    }

    fn move_tab_right(&mut self, _: &MoveTabRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_tab(1, cx);
    }

    /// Moves the tab `id` as `by` says ([`Tabs::shift`]); the active tab
    /// stays active wherever it ends up.
    fn shift_tab(&mut self, id: TabId, by: Shift, cx: &mut Context<Self>) {
        if let Some((from, to)) = self.strip.shift(&self.order(), id, by)
            && reorder(&mut self.tabs, from, to)
        {
            cx.notify();
        }
    }

    fn rename_tab(&mut self, _: &RenameTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.strip.active() {
            self.rename_tab_at(active, window, cx);
        }
    }

    /// Asks for a new title for the tab `tab_id`, which it gets whatever
    /// moves meanwhile.
    fn rename_tab_at(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == tab_id) else { return };
        // The settings tab has a name of its own; its menu disables this.
        if tab.settings_dialog().is_some() {
            return;
        }
        let initial = tab.title.to_string();
        self.open_title_prompt(tab_id, "Rename tab", initial, window, cx);
    }

    /// Asks for a title for tab `tab_id` in the rename prompt labelled
    /// `label`, holding `initial`; its submit applies it ([`Self::apply_tab_title`]).
    fn open_title_prompt(
        &mut self,
        tab_id: TabId,
        label: &'static str,
        initial: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let submit: SubmitFn = Rc::new(move |text, cx| {
            this.update(cx, |this, cx| this.apply_tab_title(tab_id, &text, cx)).ok();
        });
        self.open_prompt(PromptRequest { label: label.into(), initial, submit }, window, cx);
    }

    /// Tab `tab_id` takes `text` as its manual title (blank clears it), as
    /// Rename Tab and `/rename` give it.
    fn apply_tab_title(&mut self, tab_id: TabId, text: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else { return };
        if tab.set_manual_title(text, cx) {
            cx.notify();
        }
        // A manual title renames the active agent's conversation too
        // (`agents-session-info` decision 8); a cleared one sends
        // nothing, since ACP can't unset a title.
        if let (Some(title), Some(zones)) = (tab.manual_title.clone(), tab.zones().cloned()) {
            zones.update(cx, |zones, cx| zones.retitle_active(&title, cx));
        }
    }

    /// An agent zone's `/clear` and `/rename` (OpenSpec change
    /// `agents-clear-rename`) in tab `tab`.
    fn on_conversation_ask(&mut self, tab: TabId, ask: &ConversationAsk, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            ConversationAsk::ConfirmClear { zone, busy } => {
                self.open_close_confirm(CloseTarget::Clear { tab, zone: *zone }, busy.clone(), window, cx);
            }
            ConversationAsk::Rename { zone: _, title } => self.apply_tab_title(tab, title, cx),
            ConversationAsk::RenamePrompt { zone: _, initial } => {
                self.open_title_prompt(tab, "Rename conversation", initial.clone(), window, cx);
            }
            ConversationAsk::Cleared { zone, listed } => {
                let Some(ix) = self.tab_ix(tab) else { return };
                let active_zone = self.tabs[ix].zones().is_some_and(|zones| zones.read(cx).is_active(*zone));
                if active_zone && self.tabs[ix].set_manual_title("", cx) {
                    cx.notify();
                }
                if *listed {
                    self.show_notice(CLEARED_LISTED.to_string(), cx);
                }
            }
            // Rewind and Fork (OpenSpec change
            // `agents-air-session-management`, decisions 5 and 10).
            ConversationAsk::ConfirmRewind { zone, entry } => {
                let target = CloseTarget::Rewind { tab, zone: *zone, entry: *entry };
                self.open_close_confirm(target, Vec::new(), window, cx);
            }
            ConversationAsk::RewindPalette { zone } => self.open_rewind_palette(ZoneAt { tab, zone: *zone }, window, cx),
            ConversationAsk::StopTaskPalette { zone } => {
                self.open_stop_task_palette(ZoneAt { tab, zone: *zone }, window, cx)
            }
            ConversationAsk::SentPalette { zone } => self.open_sent_palette(ZoneAt { tab, zone: *zone }, window, cx),
            ConversationAsk::ForkPalette { zone } => self.open_fork_palette(ZoneAt { tab, zone: *zone }, window, cx),
            ConversationAsk::Forked { zone, fork } => {
                self.ask_fork_place(ZoneAt { tab, zone: *zone }, fork.clone(), window, cx);
            }
            ConversationAsk::OpenConfig => self.open_config(&OpenConfig, window, cx),
        }
    }

    /// A tab dragged onto another: the tab whose trigger the move names
    /// takes the place of the tab at `to` (after it when it came from the
    /// left, before it from the right; [`reorder`]), and the active tab
    /// stays active wherever it ends up. A tab gone since the drag began
    /// moves nothing.
    fn move_dragged_tab(&mut self, request: &TabMove, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|t| tab_trigger_id(t.id) == request.from) else { return };
        if reorder(&mut self.tabs, from, request.to) {
            cx.notify();
        }
    }

    /// Closing the window quits Brindle: its terminals' programs keep running.
    fn close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.quit(window, cx);
        window.remove_window();
    }

    fn open_profile_picker(&mut self, _: &OpenProfilePicker, window: &mut Window, cx: &mut Context<Self>) {
        if !self.toggles_open(OverlayKind::Palette(PaletteRole::NewTab), window, cx) {
            return;
        }
        let rows = self.profile_rows(window, cx);
        let keys = Self::settings(cx).profile_keys();
        let palette = cx.new(|cx| Palette::list(rows, "Open profile…", cx));
        self.show_palette(palette, PaletteKind::NewTab { keys }, window, cx);
    }

    /// The profiles as the picker and the profile menu list them
    /// ([`profile_rows`]), with the keys that open each in the active tab.
    fn profile_rows(&self, window: &Window, cx: &App) -> Vec<PaletteRow> {
        let focus = self.active_tab().map_or_else(|| self.focus_handle.clone(), |t| t.focus_handle(cx));
        let profiles = &Self::settings(cx).profiles;
        let shortcuts: Vec<Option<SharedString>> =
            (0..profiles.len()).map(|ix| shortcut(&NewTabWithProfile(ix), &focus, window)).collect();
        profile_rows(profiles, &shortcuts)
    }

    /// Gives the profile menu the picker's rows as they are now, for its
    /// next opening, each keyed by its profile's key.
    fn refresh_profile_menu(&mut self, window: &Window, cx: &mut Context<Self>) {
        let keys = Self::settings(cx).profile_keys();
        let focus = self.active_tab().map_or_else(|| self.focus_handle.clone(), |t| t.focus_handle(cx));
        let settings_shortcut = shortcut(&OpenSettings, &focus, window);
        let entries = profile_menu_entries(self.profile_rows(window, cx), &keys, settings_shortcut);
        self.profile_menu.update(cx, |menu, _| menu.set_entries(entries));
    }

    /// `OpenProfileMenu`: opens the `⌄` button's menu below it, as a press
    /// on the button does, or closes it when it is open. Another overlay
    /// closes first, so the menu gives focus back to the tab.
    fn open_profile_menu(&mut self, _: &OpenProfileMenu, window: &mut Window, cx: &mut Context<Self>) {
        if !self.toggles_open(OverlayKind::ProfileMenu, window, cx) {
            return;
        }
        self.refresh_profile_menu(window, cx);
        self.profile_menu.update(cx, |menu, cx| menu.open(window, cx));
        self.overlay = Overlay::ProfileMenu;
        cx.notify();
    }

    /// `OpenTabMenu`: the active tab's menu, below its face in the strip
    /// (below the strip's start before the strip was first drawn).
    fn open_tab_menu(&mut self, _: &OpenTabMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.active_ix() else { return };
        let face = self.tab_bounds.borrow().get(ix).copied();
        let at = face.map_or_else(|| point(px(0.), px(tab_bar_height())), |face| face.bottom_left());
        self.open_tab_menu_at(self.tabs[ix].id, at, None, window, cx);
    }

    /// The menu of the tab `id`, at `at` (window coordinates), from the
    /// secondary `press` on its face when one asked. The tab isn't
    /// activated: focus stays with the active tab, and the items act on the
    /// tab `id` (`context_menu_selected`).
    /// The strip's request for the menu of the tab at `request.index`: at
    /// the pointer for a right-click, below the tab for assistive
    /// technology's request (as `OpenTabMenu` opens the active tab's).
    fn tab_context_menu(&mut self, request: &TabContextMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.get(request.index).map(|tab| tab.id) else { return };
        match &request.via {
            TabMenuVia::Press(event) => self.open_tab_menu_at(id, event.position, Some(event), window, cx),
            TabMenuVia::Assistive(face) => self.open_tab_menu_at(id, face.bottom_left(), None, window, cx),
        }
    }

    fn open_tab_menu_at(
        &mut self,
        id: TabId,
        at: Point<Pixels>,
        press: Option<&MouseDownEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_ix(id) else { return };
        let rows = tab_menu_rows(ix, self.tabs.len(), self.tabs[ix].settings_dialog().is_none());
        let menu = ActionMenu::new(rows.clone(), &menu_shortcuts(&rows, cx));
        self.open_context_menu(menu, MenuFor::Tab(id), None, at, press, window, cx);
    }

    /// Opens `menu`, for what it is `on`, in the context menu slot at `at`,
    /// or at the pointer of `press`, replacing any overlay, drawn in the
    /// set [`menu_tokens`] picks from `tokens`. Focus goes to the active tab
    /// first: the menu gives it back there on closing, and a chosen item's
    /// action runs from there.
    #[allow(
        clippy::too_many_arguments,
        reason = "the two callers hold each of these apart (a zone's request, a tab's id and press); a struct would be built only to be taken apart here"
    )]
    fn open_context_menu(
        &mut self,
        menu: ActionMenu,
        on: MenuFor,
        tokens: Option<Tokens>,
        at: Point<Pixels>,
        press: Option<&MouseDownEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_overlay(OverlayKind::ContextMenu, window, cx);
        self.focus_active_tab(window, cx);
        let entries = menu.entries.clone();
        self.overlay = Overlay::ContextMenu { menu, on };
        self.context_menu.update(cx, |context_menu, cx| {
            context_menu.set_tokens(menu_tokens(on, tokens));
            match press {
                Some(event) => context_menu.open_on_press(event, entries, window, cx),
                None => context_menu.open(at, entries, window, cx),
            }
            if let Some(menu) = context_menu.menu() {
                menu.update(cx, |menu, _| menu.set_hit_targets(menu_item_name));
            }
        });
        cx.notify();
    }

    /// An item of the tab or zone menu was chosen. The menu has closed and
    /// given focus back to the active tab. A tab menu's item acts on the
    /// menu's tab (gone by now: nothing); a zone menu's action runs from the
    /// focused zone, exactly as its keybinding would (as the command palette
    /// runs one).
    fn context_menu_selected(&mut self, key: &ItemKey, window: &mut Window, cx: &mut Context<Self>) {
        // A conversations palette row's menu (G24), the palette still
        // open under it.
        if self.row_menu_selected(key, window, cx) {
            return;
        }
        let Overlay::ContextMenu { menu, on } = std::mem::replace(&mut self.overlay, Overlay::Closed) else {
            return;
        };
        let Some(action) = menu.chosen(key).map(|a| a.boxed_clone()) else {
            return;
        };
        self.focus_active_tab(window, cx);
        cx.notify();
        let item = match on {
            MenuFor::Tab(id) => TabMenuItem::of(&*action).map(|item| (id, item)),
            MenuFor::Zone => None,
        };
        if let Some((id, item)) = item {
            if self.tab_ix(id).is_none() {
                return;
            }
            match item {
                TabMenuItem::Rename => self.rename_tab_at(id, window, cx),
                TabMenuItem::MoveLeft => self.shift_tab(id, Shift::Within(-1), cx),
                TabMenuItem::MoveRight => self.shift_tab(id, Shift::Within(1), cx),
                TabMenuItem::Close => self.request_close_tab(id, window, cx),
            }
            return;
        }
        window.dispatch_action(action, cx);
    }

    fn open_command_palette(&mut self, _: &OpenCommandPalette, window: &mut Window, cx: &mut Context<Self>) {
        if !self.toggles_open(OverlayKind::Palette(PaletteRole::Commands), window, cx) {
            return;
        }
        let Some(tab_focus) = self.active_tab().map(|t| t.focus_handle(cx)) else { return };
        // Snapshot what the tab can do while it still has focus.
        window.focus(&tab_focus, cx);
        let types: std::collections::HashSet<std::any::TypeId> =
            window.available_actions(cx).iter().map(|a| a.as_any().type_id()).collect();
        // The palette lists what the tab can run: GPUI's answer, applied.
        let agent = self.active_tab().and_then(|t| t.zones()).is_some_and(|zones| zones.read(cx).active_content().is_some_and(|c| c.agent_view().is_some()));
        // What the active agent zone's session offers (OpenSpec change
        // `agents-commands`, flag 8).
        let (agent_options, agent_modes) = self
            .active_tab()
            .and_then(|t| t.zones()?.read(cx).active_content().and_then(|c| c.agent_view().cloned()))
            .map_or((false, false), |view| view.read(cx).agent().read(cx).model().has_options());
        // Forget Remembered Options, while the zone's profile remembers
        // (OpenSpec change `agents-option-memory`, decision 6).
        let agent_forget_options = self.active_agent(cx).is_some_and(|agent| agent.read(cx).remembering_profile(cx).is_some());
        let profiles = &Self::settings(cx).profiles;
        let agent_attachments = self
            .active_tab()
            .and_then(|t| t.zones()?.read(cx).active_content().and_then(|c| c.agent_view().cloned()))
            .is_some_and(|view| !view.read(cx).agent().read(cx).model().attachments().is_empty());
        let agent_plans = self
            .active_tab()
            .and_then(|t| t.zones()?.read(cx).active_content().and_then(|c| c.agent_view().cloned()))
            .is_some_and(|view| !view.read(cx).agent().read(cx).model().plans().is_empty());
        // Rewind and Fork, each while its palette has a row (OpenSpec
        // change `agents-air-session-management`, decision 10).
        let agent_points = self
            .active_tab()
            .and_then(|t| t.zones()?.read(cx).active_content().and_then(|c| c.agent_view().cloned()))
            .map(|view| view.read(cx).agent().read(cx).model().palette_actions())
            .unwrap_or_default();
        // Background work, each while it applies (OpenSpec change
        // `agents-air-background-work`, decisions 10, 12 and 13).
        let background = self
            .active_tab()
            .and_then(|t| t.zones()?.read(cx).active_content().and_then(|c| c.agent_view().cloned()))
            .map(|view| view.read(cx).agent().read(cx).model().background_actions())
            .unwrap_or_default();
        // Remote Control's commands, each while the zone's menu has its row
        // (OpenSpec change `agents-remote-control`, decision 7).
        let remote = self.active_agent(cx).map(|agent| agent.read(cx).model().remote_actions()).unwrap_or_default();
        // And the permission rules' (`agents-permission-rules`, decision 10).
        let rules = self.active_agent(cx).map(|agent| agent.read(cx).model().rules_actions()).unwrap_or_default();
        // Show Sent File in Folder…, while there is one that leads there
        // (OpenSpec change `agents-mcp-server`, decision 14).
        let agent_sent_file = self.active_agent(cx).is_some_and(|agent| !agent.read(cx).sent_choices().is_empty());
        // Open Sent Image, while there is one (`agents-sent-files`).
        let agent_sent_image = self.active_agent(cx).is_some_and(|agent| agent.read(cx).model().newest_image().is_some());
        // Restart Agent and Continue, while the zone's stopped agent can
        // continue its conversation (OpenSpec change
        // `agents-resume-asks-directory`, decision 6).
        let agent_continue =
            self.active_agent(cx).is_some_and(|agent| matches!(agent.read(cx).offer(cx), Offer::Restart | Offer::Respawn { .. }));
        let facts = PaletteFacts {
            agent_continue,
            agent_back: background.back,
            agent_subagents: background.subagents,
            agent_stop_task: background.stop_task,
            agent_pause_goal: background.pause_goal,
            agent_resume_goal: background.resume_goal,
            agent_clear_goal: background.clear_goal,
            agent_remote_on: remote.on,
            agent_remote_off: remote.off,
            agent_remote_link: remote.copy,
            agent_pause_rules: rules.pause,
            agent_resume_rules: rules.resume,
            agent_sent_file,
            agent_sent_image,
            agent_options,
            agent_modes,
            agent_forget_options,
            agent_attachments,
            agent_plans,
            agent_rewind: agent_points.rewind,
            agent_fork: agent_points.fork,
            terminal_profiles: profiles.iter().any(|p| p.kind() == ProfileKind::Terminal),
            agent_profiles: profiles.iter().any(|p| p.kind() == ProfileKind::Agent),
            zone: if agent { PaletteZone::Agent } else { PaletteZone::Terminal },
            prompt_marks: self
                .active_tab()
                .and_then(|t| t.active_terminal(cx))
                .is_some_and(|t| t.read(cx).has_prompt_marks()),
        };
        let commands: Vec<_> = palette_commands()
            .into_iter()
            .filter(|(_, a)| palette_lists(&**a, facts))
            .filter(|(_, a)| types.contains(&a.as_any().type_id()) || window.is_action_available(&**a, cx))
            .collect();
        let rows = commands
            .iter()
            .map(|(label, action)| PaletteRow {
                label: (*label).into(),
                detail: None,
                shortcut: shortcut(&**action, &tab_focus, window),
                disabled: false,
            })
            .collect();
        let actions = commands.into_iter().map(|(_, a)| a).collect();
        let palette = cx.new(|cx| Palette::list(rows, "Run a command…", cx));
        self.show_palette(palette, PaletteKind::Commands { actions, tab_focus }, window, cx);
    }

    /// Asks for a line of text, replacing any overlay.
    fn open_prompt(&mut self, request: PromptRequest, window: &mut Window, cx: &mut Context<Self>) {
        let palette = cx.new(|cx| Palette::prompt(request, cx));
        self.show_palette(palette, PaletteKind::Prompt, window, cx);
    }

    /// Asks for overlay `wanted` from its key, which toggles it ([`toggle`]
    /// on the overlay open now): closes whatever is open, giving focus back
    /// to the tab, and returns whether `wanted` opens now, which it doesn't
    /// when it was the one open.
    fn toggles_open(&mut self, wanted: OverlayKind, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match toggle(self.open_overlay(cx), wanted, Opens::Toggles) {
            Toggle::Open => true,
            Toggle::CloseThenOpen => {
                self.dismiss_overlay(window, cx);
                true
            }
            Toggle::CloseOnly => {
                self.dismiss_overlay(window, cx);
                false
            }
        }
    }

    /// Makes room for overlay `wanted`, which takes the place of whatever is
    /// open ([`toggle`] with [`Opens::Replaces`]): a prompt a command asks
    /// for, a tab or zone menu, the sessions palette once its listings are
    /// in. Focus stays where it is.
    fn replace_overlay(&mut self, wanted: OverlayKind, window: &mut Window, cx: &mut Context<Self>) {
        match toggle(self.open_overlay(cx), wanted, Opens::Replaces) {
            Toggle::Open => {}
            Toggle::CloseThenOpen | Toggle::CloseOnly => self.close_overlay(window, cx),
        }
    }

    /// Opens `palette` in the palette slot, replacing any overlay. The one
    /// open goes first and gives focus back (to the tab), so that is the
    /// focus the palette records and gives back when it closes.
    fn show_palette(
        &mut self,
        palette: Entity<Palette>,
        kind: PaletteKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_overlay(OverlayKind::Palette(kind.role()), window, cx);
        let subscription = cx.subscribe_in(&palette, window, |this, _, event, window, cx| match event {
            PaletteEvent::Confirmed(ix) => this.palette_confirmed(*ix, window, cx),
            PaletteEvent::Kill(ix) => this.palette_kill(*ix, window, cx),
            PaletteEvent::Complete(ix) => this.directory_complete(*ix, cx),
            PaletteEvent::RowMenu { row, via } => this.open_row_menu(*row, via, window, cx),
            PaletteEvent::Dismissed => this.palette_dismissed(window, cx),
        });
        self.overlay = Overlay::Palette { kind, _subscription: subscription };
        self.palette.open(palette, |this| &mut this.palette, window, cx);
        cx.notify();
    }

    /// Escape (or a click outside) on a palette.
    fn palette_dismissed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Escape at the conversations palette's question goes back to the
        // list, and at its archived stage to the active list, asked for
        // again (`agents-air-session-management`, decision 11).
        let back = self.conversations_palette().map(|palette| palette.model.back());
        match back {
            Some(crate::agent::conversations::Back::List) => {
                self.show_conversations(false, cx);
                return;
            }
            Some(crate::agent::conversations::Back::Relist) => {
                self.conversations_relisted(window, cx);
                return;
            }
            Some(crate::agent::conversations::Back::Close) | None => {}
        }
        // The rename prompt over a conversations palette gives it back
        // (G24); a fork's question left says where the fork is (decision
        // 5).
        if self.rename_prompt_closed(window, cx) {
            return;
        }
        let fork_left = matches!(&self.overlay, Overlay::Palette { kind: PaletteKind::ForkPlace(_), .. });
        self.dismiss_overlay(window, cx);
        if fork_left {
            self.show_notice(crate::agent::model::FORK_UNOPENED.to_string(), cx);
        }
    }

    fn palette_confirmed(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Overlay::Palette { kind, .. } = &self.overlay else { return };
        match kind {
            PaletteKind::Conversations(_) => self.conversations_confirmed(ix, window, cx),
            PaletteKind::Directory(_) => self.directory_confirmed(ix, window, cx),
            PaletteKind::AgentRewind { .. }
            | PaletteKind::AgentFork { .. }
            | PaletteKind::ForkPlace(_)
            | PaletteKind::AgentStopTask { .. }
            | PaletteKind::AgentSent { .. } => {
                self.points_confirmed(ix, window, cx);
            }
            // A prompt has no rows to confirm.
            PaletteKind::RenameConversation(_) => {}
            PaletteKind::AgentOptions { from, picks } => {
                let (from, pick) = (*from, picks.get(ix).cloned());
                self.agent_options_confirmed(from, pick, window, cx);
            }
            PaletteKind::AgentTarget { targets, output } => {
                let (at, output) = (targets.get(ix).copied(), output.clone());
                self.dismiss_overlay(window, cx);
                if let Some(at) = at {
                    self.attach_output(at, output, window, cx);
                }
            }
            PaletteKind::ConversationsProfile { keys, from } => {
                let (key, from) = (keys.get(ix).cloned(), *from);
                let config = Self::settings(cx);
                let Some(profile) = key.and_then(|key| config.find_profile(&key)).map(|ix| config.profiles[ix].clone())
                else {
                    return;
                };
                self.open_conversations(profile, from, window, cx);
            }
            PaletteKind::NewTab { keys } => {
                let key = keys.get(ix).cloned();
                self.dismiss_overlay(window, cx);
                self.open_profile_keyed(key.as_ref(), ix, window, cx);
            }
            PaletteKind::Commands { actions, tab_focus } => {
                // Run it from the tab, exactly as its keybinding would: the
                // palette closes first (giving focus back to the tab), since
                // the dispatch is deferred and follows focus. A prompt the
                // command asks for opens a palette of its own.
                let action = actions.get(ix).map(|action| action.boxed_clone());
                let tab_focus = tab_focus.clone();
                self.close_overlay(window, cx);
                window.focus(&tab_focus, cx);
                cx.notify();
                if let Some(action) = action {
                    window.dispatch_action(action, cx);
                }
            }
            // A prompt has no rows to confirm.
            PaletteKind::Prompt => {}
            PaletteKind::Sessions { model } => {
                // A row that does nothing (the command list confirms none
                // of them anyway) leaves the palette open.
                let Some((host, info)) =
                    model.rows().get(ix).and_then(SessionRow::session).map(|(host, info)| (host.clone(), info.clone()))
                else {
                    return;
                };
                self.dismiss_overlay(window, cx);
                self.attach_detached_here(host, info, window, cx);
            }
            PaletteKind::SplitProfile { keys, tab, zone, axis } => {
                let Some(key) = keys.get(ix).cloned() else { return };
                let (tab, zone, axis) = (*tab, *zone, *axis);
                // Focus goes back to the tab first, then to the new zone.
                self.dismiss_overlay(window, cx);
                let Some(zones) = self.tab_zones(tab) else { return };
                zones.update(cx, |zones, cx| zones.split_zone(zone, axis, SplitWith::Profile(key), window, cx));
            }
        }
    }

    /// "Attach Session…": lists the detached sessions off the UI thread,
    /// then shows them.
    fn attach_session(&mut self, _: &AttachSession, window: &mut Window, cx: &mut Context<Self>) {
        if !self.toggles_open(OverlayKind::Palette(PaletteRole::Sessions), window, cx) {
            return;
        }
        self.refresh_sessions_palette(None, true, window, cx);
    }

    /// The remote endpoints' states changed (the [`Hosts`] global): an open
    /// sessions palette lists them again.
    pub fn hosts_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.overlay, Overlay::Palette { kind: PaletteKind::Sessions { .. }, .. }) {
            self.refresh_sessions_palette(None, false, window, cx);
        }
    }

    /// Starts a round of listings: kills `kill` first, if given (an endpoint
    /// and a session id), then lists the detached sessions of this machine
    /// and of each remote endpoint the [`Hosts`] global holds
    /// ([`palette_endpoints`]), each on a background thread. Each endpoint's
    /// answer is applied as it arrives ([`Workspace::sessions_answered`]),
    /// and only if it is of the latest round.
    ///
    /// With `opening`, the sessions palette doesn't exist yet. It opens
    /// when every endpoint has answered, or after `OPEN_GRACE`
    /// ([`crate::picker::OPEN_GRACE`], about 250 ms), whichever comes first:
    /// the usual palette opens complete, and a slow endpoint doesn't keep it
    /// closed, but is listed as `listing sessions…` until it answers. Without
    /// `opening`, the answers go to the open sessions palette's model, which
    /// keeps the highlighted row where it was; a palette closed meanwhile
    /// stays closed.
    fn refresh_sessions_palette(&mut self, kill: Option<SessionRef>, opening: bool, window: &mut Window, cx: &mut Context<Self>) {
        let endpoints = palette_endpoints(cx.try_global::<Hosts>().map(Hosts::states).unwrap_or_default());
        self.sessions_listing += 1;
        let round = self.sessions_listing;
        let hosts = endpoints.iter().map(|(host, _)| host.clone());
        if opening {
            self.overlay = Overlay::SessionsOpening(SessionsModel::new(round, hosts));
        } else if let Overlay::Palette { kind: PaletteKind::Sessions { model }, .. } = &mut self.overlay {
            model.start_round(round, hosts);
        } else {
            return;
        }
        for (host, state) in endpoints {
            let kill = kill.as_ref().filter(|target| target.host == host).cloned();
            let listing = {
                let (host, local) = (host.clone(), LocalServer::get(cx).clone());
                cx.background_executor().spawn(async move { listing_of(&host, &state, &local, kill.as_ref()) })
            };
            cx.spawn_in(window, async move |this, cx| {
                let (listed, killed) = listing.await;
                this.update_in(cx, |this, window, cx| this.sessions_answered(round, host, listed, killed, window, cx)).ok();
            })
            .detach();
        }
        if opening {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(crate::picker::OPEN_GRACE).await;
                this.update_in(cx, |this, window, cx| {
                    if matches!(&this.overlay, Overlay::SessionsOpening(model) if model.round() == round) {
                        this.open_sessions_palette(window, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// `host`'s listing in `round` has arrived, with the outcome of the kill
    /// made before it: into the open sessions palette, which shows it at
    /// once, or into the one still opening, which opens if that was the last
    /// answer it waited for.
    fn sessions_answered(
        &mut self,
        round: u64,
        host: Host,
        listed: Listing,
        killed: Option<KillOutcome>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &mut self.overlay {
            Overlay::Palette { kind: PaletteKind::Sessions { model }, .. } => {
                if model.answer(round, &host, listed, killed) {
                    self.show_sessions_palette(cx);
                }
            }
            Overlay::SessionsOpening(model) => {
                if model.answer(round, &host, listed, killed) && model.complete() {
                    self.open_sessions_palette(window, cx);
                }
            }
            // A palette closed or replaced meanwhile stays so.
            Overlay::Closed
            | Overlay::Palette {
                kind:
                    PaletteKind::NewTab { .. }
                    | PaletteKind::Commands { .. }
                    | PaletteKind::Prompt
                    | PaletteKind::SplitProfile { .. }
                    | PaletteKind::Conversations(_)
                    | PaletteKind::ConversationsProfile { .. }
                    | PaletteKind::AgentOptions { .. }
                    | PaletteKind::AgentTarget { .. }
                    | PaletteKind::Directory(_)
                    | PaletteKind::AgentRewind { .. }
                    | PaletteKind::AgentFork { .. }
                    | PaletteKind::AgentStopTask { .. }
                    | PaletteKind::AgentSent { .. }
                    | PaletteKind::ForkPlace(_)
                    | PaletteKind::RenameConversation(_),
                ..
            }
            | Overlay::ProfileMenu
            | Overlay::ContextMenu { .. }
            | Overlay::CloseConfirm { .. }
            | Overlay::LinkConfirm { .. }
            | Overlay::RuleEditor => {}
        }
    }

    /// Opens the sessions palette with what the endpoints have listed so far.
    fn open_sessions_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Overlay::SessionsOpening(mut model) = std::mem::replace(&mut self.overlay, Overlay::Closed) else { return };
        let view = model.view(Self::settings(cx), unix_now());
        let palette = cx.new(|cx| Palette::list_grouped(view.groups, "Attach a detached session", view.empty, cx));
        self.show_palette(palette, PaletteKind::Sessions { model }, window, cx);
    }

    /// Shows the open sessions palette's model in place: its filter text
    /// stays, and so does the highlighted row (by identity, as the user left
    /// it in the list).
    fn show_sessions_palette(&mut self, cx: &mut Context<Self>) {
        let Overlay::Palette { kind: PaletteKind::Sessions { model }, .. } = &mut self.overlay else { return };
        let Some(palette) = self.palette.view().cloned() else { return };
        model.highlight(palette.read(cx).highlighted(cx));
        let view = model.view(Self::settings(cx), unix_now());
        palette.update(cx, |palette, cx| palette.set_groups(view.groups, view.empty, view.keep, cx));
        cx.notify();
    }

    /// `picker_kill` in the sessions palette: ends that session on its
    /// endpoint (by its row's endpoint, id and key), and shows the list
    /// again.
    fn palette_kill(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.directory_palette().is_some() {
            self.directory_forget(ix, cx);
            return;
        }
        let Overlay::Palette { kind: PaletteKind::Sessions { model }, .. } = &mut self.overlay else {
            return;
        };
        let Some(target) = model.rows().get(ix).and_then(SessionRow::target) else { return };
        // The model keeps the key as the wire writes it (empty for none).
        let key = target.key.clone().map_or_else(String::new, |key| key.into_string());
        model.kill(target.host.clone(), target.session, key);
        // Its row goes at once, so enter can't attach it meanwhile, and the
        // highlight passes to the row that takes its place.
        self.show_sessions_palette(cx);
        self.refresh_sessions_palette(Some(target), false, window, cx);
    }

    /// Attaches a detached session of `host` into a new tab after the
    /// active one, on `host`, with the profile
    /// [`crate::reattach::session_profile`] gives it.
    fn attach_detached_here(&mut self, host: Host, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "linux", windows))]
        {
            let config = Self::settings(cx).clone();
            let first = self.profile_on(&host, cx);
            let index = crate::reattach::session_profile(&info, &host, &config, first.as_deref());
            let profile = config.profiles[index].clone();
            let start = Self::attached_zone(&host, &info, &profile, &config, cx);
            self.insert_zone_tab(profile, host, start, true, window, cx);
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = (host, info, window, cx);
    }

    /// Opens the settings tab, or makes the window's one active and gives it
    /// focus, keeping its section, editor, edits and previews (OpenSpec
    /// change `settings-in-a-tab`, decision 2). A palette or menu that is
    /// open closes first, with focus back on the tab.
    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_overlay(cx).is_some() {
            self.dismiss_overlay(window, cx);
        }
        let open = self.tabs.iter().find(|tab| tab.settings_dialog().is_some()).map(|tab| tab.id);
        match self.strip.settings_target(&self.order(), open) {
            Some(SettingsTarget::Focus(id)) => self.activate(Pick::Tab(id), window, cx),
            Some(SettingsTarget::InsertAfter(after)) => {
                self.settings_from = Some(after);
                let at = self.tab_ix(after).map(|ix| ix + 1);
                let tab = self.settings_tab(window, cx);
                self.insert_tab(tab, at, window, cx);
            }
            None => {
                self.settings_from = None;
                let tab = self.settings_tab(window, cx);
                self.insert_tab(tab, None, window, cx);
            }
        }
    }

    /// Toggle Sidebar (OpenSpec change `ui-sidebar`, decision 4): opens or
    /// closes the active tab's sidebar, wherever focus is in the window.
    /// Registered only while the active tab has one ([`TabContent::has_sidebar`]),
    /// so it is also listed in the palette only then.
    fn toggle_sidebar(&mut self, _: &ToggleSidebar, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.active_tab().and_then(|tab| tab.settings_dialog()).cloned() else { return };
        dialog.update(cx, |dialog, cx| dialog.toggle_sidebar(window, cx));
    }

    /// The window's settings dialog, while it has a settings tab.
    #[cfg(test)]
    fn settings_view(&self) -> Option<&Entity<SettingsDialog>> {
        self.tabs.iter().find_map(|tab| tab.settings_dialog())
    }

    /// A settings tab on the config file as it reads now, whose dialog's
    /// previews and writes the window follows.
    fn settings_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Tab {
        let settings = Settings::get(cx);
        let config = &settings.config;
        let path = settings.config_path().to_path_buf();
        let text = config_edit::read_text(&path);
        let model = settings_dialog::Model::new(
            path,
            &text,
            config.theme.clone(),
            config.themes.clone(),
            config.profiles.clone(),
            config.default_profile.clone(),
        )
        .with_fonts(&text, (config.font.clone(), config.ui_font.clone()), settings.installed_fonts().to_vec())
        .with_clipboard(&text, config_edit::ClipboardValues::of(config));
        let theme = config.theme(None);
        let dialog = cx.new(|cx| SettingsDialog::new(model, theme, window, cx));
        let subscription = cx.subscribe_in(&dialog, window, |this, _, event, _, cx| match event {
            SettingsEvent::Preview(theme) => {
                let preview = Previews::theme_preview(theme, Self::settings(cx));
                this.set_theme_preview(preview, cx)
            }
            // Deferred by GPUI, so the reload sees this window idle.
            SettingsEvent::ProfilePreview(preview) => this.set_profile_preview(preview.clone(), cx),
            SettingsEvent::FontPreview(preview) => this.set_font_preview(preview.clone(), cx),
            // Queued: the reload worker applies it outside this window's
            // update, after the reloads asked for before.
            SettingsEvent::ConfigWritten(renames) => crate::request_config_reload(renames.clone(), cx),
        });
        Tab::settings(dialog, vec![subscription], cx)
    }

    /// Whether a palette, the profile menu or a tab or zone menu is open,
    /// or a confirmation.
    fn has_overlay(&self, cx: &App) -> bool {
        self.palette.is_open()
            || self.confirm.is_open()
            || self.link_confirm.is_open()
            || self.rule_editor.is_open()
            || self.profile_menu.read(cx).is_open()
            || self.context_menu.read(cx).is_open()
    }

    /// The overlay open now: the one `overlay` records, while its slot is
    /// still open (a menu that closed itself leaves the record behind).
    fn open_overlay(&self, cx: &App) -> Option<OverlayKind> {
        let kind = self.overlay.kind()?;
        let open = match kind {
            OverlayKind::Palette(_) => self.palette.is_open(),
            OverlayKind::ProfileMenu => self.profile_menu.read(cx).is_open(),
            OverlayKind::ContextMenu => self.context_menu.read(cx).is_open(),
            OverlayKind::CloseConfirm => self.confirm.is_open(),
            OverlayKind::LinkConfirm => self.link_confirm.is_open(),
            OverlayKind::RuleEditor => self.rule_editor.is_open(),
        };
        open.then_some(kind)
    }

    /// The open menu: the profile menu, or a tab or zone menu.
    fn open_menu(&self, cx: &App) -> Option<Entity<brindle_ui::Menu>> {
        self.profile_menu.read(cx).menu().or_else(|| self.context_menu.read(cx).menu()).cloned()
    }

    /// Closes whatever overlay is open and gives focus back to the tab.
    fn dismiss_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(window, cx);
        if let Some(tab) = self.active_tab() {
            window.focus(&tab.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Drops the open overlay. The settings tab's previews stay: it is no
    /// overlay. A sessions palette still collecting answers goes too, so it
    /// never opens over whatever replaces this overlay.
    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.close(window, cx);
        self.close_palette_chooser(cx);
        self.overlay = Overlay::Closed;
        self.confirm.close(window, cx);
        self.link_confirm.close(window, cx);
        self.rule_editor.close(window, cx);
        self._confirm_subscriptions.clear();
        self.profile_menu.update(cx, |menu, cx| menu.close(window, cx));
        self.context_menu.update(cx, |menu, cx| menu.close(window, cx));
    }

    /// Stops the settings dialog's theme, profile and font previews.
    fn end_previews(&mut self, cx: &mut Context<Self>) {
        if self.previews.theme.is_some() {
            self.set_theme_preview(None, cx);
        }
        if self.previews.profile.is_some() {
            self.set_profile_preview(None, cx);
        }
        if Settings::get(cx).font_preview().is_some() {
            self.set_font_preview(None, cx);
        }
    }

    /// Shows the settings dialog's fonts in place of the config's (or, with
    /// `None`, the config's again): the terminal font's family, size and
    /// line height on every tab, whose grids re-fit, and the UI font on the
    /// chrome. A config reload replaces `Settings`, which ends it too.
    pub fn set_font_preview(&mut self, preview: Option<FontPreview>, cx: &mut Context<Self>) {
        cx.update_global::<Settings, _>(|settings, cx| settings.set_font_preview_on_platform(preview, cx));
        Settings::apply_ui_font(cx);
        cx.refresh_windows();
        cx.notify();
    }

    fn change_font_size(&mut self, change: Zoom, cx: &mut Context<Self>) {
        cx.update_global::<Settings, _>(|settings, _| settings.zoom = Settings::zoomed(settings.zoom, change));
        cx.refresh_windows();
    }

    fn increase_font_size(&mut self, _: &IncreaseFontSize, _: &mut Window, cx: &mut Context<Self>) {
        self.change_font_size(Zoom::By(1.0), cx);
    }

    fn decrease_font_size(&mut self, _: &DecreaseFontSize, _: &mut Window, cx: &mut Context<Self>) {
        self.change_font_size(Zoom::By(-1.0), cx);
    }

    fn reset_font_size(&mut self, _: &ResetFontSize, _: &mut Window, cx: &mut Context<Self>) {
        self.change_font_size(Zoom::Reset, cx);
    }

    fn open_config(&mut self, _: &OpenConfig, window: &mut Window, cx: &mut Context<Self>) {
        let editor = editor_command(&Settings::get(cx).config_path().to_string_lossy());
        let (request, host) = config_editor_launch(Self::settings(cx), editor);
        self.launch_on(request, host, window, cx);
    }

    /// Re-themes every zone of every tab (and sets its font size) from its
    /// own profile in the config and the previews.
    fn apply_tab_themes(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            self.restyle_tab(tab, cx);
        }
    }

    /// Re-themes `tab`'s zones, each from its own profile ([`zone_look`]).
    fn restyle_tab(&self, tab: &Tab, cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        let previews = &self.previews;
        if let Some(zones) = tab.zones() {
            zones.update(cx, |zones, cx| zones.restyle(&|profile| zone_look(previews, &config, profile), cx));
        }
    }

    /// Shows the edited profile's theme and font size on its tabs, or, with
    /// `None`, puts their configured ones back.
    pub fn set_profile_preview(&mut self, preview: Option<(String, Profile)>, cx: &mut Context<Self>) {
        self.previews.profile = preview;
        self.apply_tab_themes(cx);
        cx.notify();
    }

    /// Shows `preview` on the tabs that follow the global theme, or, with
    /// `None`, puts their configured theme back.
    pub fn set_theme_preview(&mut self, preview: Option<Theme>, cx: &mut Context<Self>) {
        match &preview {
            Some(theme) => Settings::set_ui_theme(theme, cx),
            None => Settings::apply_ui_theme(cx),
        }
        self.previews.theme = preview;
        self.apply_tab_themes(cx);
        cx.notify();
    }

    /// Applies a reloaded config to running terminals. `renames` (old, new)
    /// are profiles renamed in the settings dialog: their zones follow the
    /// new name.
    pub fn apply_config(&mut self, renames: &[(String, String)], cx: &mut Context<Self>) {
        let config = Self::settings(cx).clone();
        // A reload that turns the background indicator on starts one while
        // local zones run (one that is running finds its lock held).
        let has_local = self.tabs.iter().any(|tab| tab.hosts(cx).contains(&Host::Local));
        if config.server.tray && has_local {
            crate::tray::ensure_soon(true, cx);
        }
        // A zone whose profile now targets another endpoint stays on its
        // own host (`Zone::host`): its splits of that profile start there.
        for zones in self.tabs.iter().filter_map(|tab| tab.zones()) {
            zones.update(cx, |zones, _| {
                zones.follow_profiles(&|profile| followed_profile(profile, renames, &config));
            });
        }
        for tab in &mut self.tabs {
            tab.refresh_title(cx);
        }
        // An applied theme is no preview now the config holds it.
        self.previews.settle(&config);
        self.apply_tab_themes(cx);
        // The reload made new settings, without the notices.
        self.put_notices_on_the_config_line(cx);
        cx.notify();
    }

    /// The text input that has keyboard focus, if any: the overlay's, the
    /// find bar's in the active terminal, or the active agent zone's
    /// prompt.
    fn focused_input(&self, window: &Window, cx: &App) -> Option<FocusedInput> {
        if let Some(editor) = self.rule_editor.view() {
            let editor = editor.read(cx);
            if editor.filter_area().read(cx).focus_handle(cx).is_focused(window) {
                return Some(FocusedInput::Area(editor.filter_area().clone()));
            }
            let name = editor.name_input().clone();
            return name.read(cx).is_focused(window).then_some(FocusedInput::Line(name));
        }
        if let Some(palette) = self.palette.view() {
            let input = palette.read(cx).input(cx);
            return input.read(cx).is_focused(window).then_some(FocusedInput::Line(input));
        }
        if let Some(dialog) = self.active_tab().and_then(|tab| tab.settings_dialog()) {
            return dialog.read(cx).focused_input(window, cx).map(FocusedInput::Line);
        }
        if let Some(area) = self.active_prompt_area(cx) {
            return area.read(cx).is_focused(window).then_some(FocusedInput::Area(area));
        }
        let input = self.active_tab()?.active_view(cx)?.read(cx).find_input()?;
        input.read(cx).is_focused(window).then_some(FocusedInput::Line(input))
    }

    /// The active agent zone's prompt input's text area.
    fn active_prompt_area(&self, cx: &App) -> Option<Entity<brindle_ui::TextArea>> {
        let zones = self.active_tab()?.zones()?.read(cx);
        let view = zones.active_content()?.agent_view()?;
        Some(view.read(cx).prompt().read(cx).area().clone())
    }

    /// Debug hook for `--send`: types into the focused text input, or else
    /// the active tab: its terminal, or its agent zone's prompt input.
    pub fn send_to_active(&mut self, bytes: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let text = String::from_utf8_lossy(bytes);
        let input = self.focused_input(window, cx).or_else(|| self.active_prompt_area(cx).map(FocusedInput::Area));
        match input {
            Some(FocusedInput::Line(input)) => {
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                input.update(cx, |input, cx| input.insert(&text, cx));
                return;
            }
            // A text area keeps line breaks and tabs, as a paste does.
            Some(FocusedInput::Area(area)) => {
                area.update(cx, |area, cx| area.insert(&text, cx));
                return;
            }
            None => {}
        }
        if let Some(terminal) = self.active_tab().and_then(|t| t.active_terminal(cx)) {
            let bytes = bytes.to_vec();
            terminal.update(cx, |t, cx| t.input(bytes, cx));
        }
    }

    /// What a pointer step resolves against beside the frame's named
    /// elements (`pointer_hook::resolve`): the active tab's active zone,
    /// and the centre of `cell` in its terminal as last painted (`None`
    /// when no terminal is painted there).
    pub fn pointer_context(&self, cell: Option<(usize, usize)>, cx: &App) -> (Option<ZoneId>, Option<Point<Pixels>>) {
        let tab = self.active_tab();
        let zone = tab.and_then(|tab| tab.zones()).map(|zones| zones.read(cx).active_id());
        let point = cell
            .zip(tab.and_then(|tab| tab.active_grid(cx)))
            .map(|((col, row), grid)| grid.cell_center(col, row));
        (zone, point)
    }

    /// Debug hook for `--find`: searches the active terminal for `query`.
    /// Debug hook for `--attach-file` (OpenSpec change `agents-prompt-images`,
    /// task 6.5): the active agent zone takes `path` as if it were dropped
    /// on it; a terminal zone says on the notice line that it takes none.
    pub fn attach_file_to_active(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let agent = self.active_tab().and_then(|tab| {
            let zones = tab.zones()?.read(cx);
            zones.active_content()?.agent_view().map(|view| view.read(cx).agent().clone())
        });
        match agent {
            Some(agent) => agent.update(cx, |agent, cx| agent.drop_paths(vec![path.to_path_buf()], cx)),
            None => self.show_notice(ATTACH_FILE_NO_AGENT.into(), cx),
        }
    }

    pub fn find_in_active(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.active_tab().and_then(|t| t.active_view(cx)) {
            view.update(cx, |view, cx| view.find_text(query, window, cx));
        }
    }

    /// What `--wait-for` matches in the active zone: the terminal's visible
    /// screen text, or the agent zone's dump lines.
    pub fn active_screen_text(&self, cx: &App) -> Option<String> {
        let mut text = self.active_tab()?.zones()?.read(cx).active_content()?.wait_text(cx);
        // The conversations palette's line too (`agents-session-list`), so a
        // step can wait for its list.
        if let Overlay::Palette { kind: PaletteKind::Conversations(palette), .. } = &self.overlay {
            text.push('\n');
            text.push_str(&palette.model.describe());
        }
        Some(text)
    }

    /// Debug hook for `--dump-screen-after`.
    pub fn dump_active_screen(&self, window: &Window, cx: &App) -> String {
        let scale = window.scale_factor();
        let mut out = String::new();
        for (ix, tab) in self.tabs.iter().enumerate() {
            out.push_str(&format!(
                "--- tab {} {:?}{}\n",
                ix + 1,
                tab.title,
                if Some(tab.id) == self.strip.active() { " (active)" } else { "" }
            ));
        }
        if let Some(terminal) = self.active_tab().and_then(|t| t.active_terminal(cx)) {
            let terminal = terminal.read(cx);
            let size = terminal.size();
            out.push_str(&format!("--- screen {}x{} mode {:?}\n", size.cols, size.rows, terminal.mode()));
            if let Some(grid) = self.active_tab().and_then(|t| t.active_grid(cx)) {
                out.push_str(&grid.describe(scale));
            }
            out.push_str(&describe_fonts(cx));
            let view = self.active_tab().and_then(|t| t.active_view(cx));
            if let Some(link) = view.as_ref().and_then(|v| v.read(cx).hovered_link.clone()) {
                out.push_str(&format!("--- link {}\n", link.uri));
            }
            if let Some(text) = terminal.selection_text() {
                out.push_str(&format!("--- selection {text:?}\n"));
            }
            if let Some(waiting) = terminal.waiting(cx) {
                out.push_str(&waiting.describe());
            }
            out.push_str(&terminal.status().describe());
            out.push_str(&terminal.contexts().describe());
            out.push_str(&terminal.pointer().describe(terminal.pointer_screen()));
            // The pointer the grid's last painted frame chose, so a check
            // sees what the frame set, not what the state would choose now.
            if let Some(style) = view.as_ref().and_then(|v| v.read(cx).shown_pointer()) {
                out.push_str(&format!("--- grid-pointer {}\n", crate::terminal::pointer::css_name(style)));
            }
            out.push_str(&describe_tab_progress(self.tabs.iter().map(|tab| tab.progress)));
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_progress());
            }
            out.push_str(&describe_tab_badges(self.tabs.iter().map(|tab| tab.badge.as_ref())));
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_badges());
            }
            out.push_str(&describe_tab_spinners(self.face_marks()));
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_spinners());
            }
            if let Some(view) = view.as_ref() {
                out.push_str(&view.read(cx).describe_feedback(std::time::Instant::now()));
            }
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_zones());
            }
            out.push_str(&terminal.screen_text());
        } else if let Some(agent) = self.active_tab().and_then(|t| t.zones()?.read(cx).describe_active_agent(cx)) {
            // An agent zone (design.md decision 15): the fonts, progress,
            // badges and zone lines, then its block in place of a screen.
            out.push_str(&describe_fonts(cx));
            out.push_str(&describe_tab_progress(self.tabs.iter().map(|tab| tab.progress)));
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_progress());
            }
            out.push_str(&describe_tab_badges(self.tabs.iter().map(|tab| tab.badge.as_ref())));
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_badges());
            }
            out.push_str(&describe_tab_spinners(self.face_marks()));
            if let Some(zones) = self.active_tab().and_then(|tab| tab.zones()) {
                out.push_str(&zones.read(cx).describe_spinners());
                out.push_str(&zones.read(cx).describe_zones());
            }
            out.push_str(&agent);
        } else {
            // No terminal and no agent block (the settings tab, or a tab
            // that only shows a message), so the window's scale, which a
            // check measuring pixels needs, stands in for the grid line's.
            out.push_str(&describe_fonts(cx));
            out.push_str(&format!("--- scale {scale}\n"));
        }
        if let Some(find) = self.active_tab().and_then(|t| t.active_view(cx)).and_then(|v| v.read(cx).describe_find(cx)) {
            out.push_str(&find);
        }
        if let Some(palette) = self.palette.view() {
            if let Overlay::Palette { kind: PaletteKind::Conversations(conversations), .. } = &self.overlay {
                out.push_str(&conversations.model.describe());
            }
            if let Overlay::Palette { kind: PaletteKind::Directory(directory), .. } = &self.overlay {
                out.push_str(&directory.model.describe());
            }
            out.push_str(&palette.read(cx).describe(cx));
        }
        // Only while the settings tab is the active one (OpenSpec change
        // `settings-in-a-tab`, decision 6).
        if let Some(dialog) = self.active_tab().and_then(|tab| tab.settings_dialog()) {
            out.push_str(&dialog.read(cx).describe(window, cx));
        }
        if let Some(menu) = self.open_menu(cx) {
            let row = self.row_menu_row();
            let menu = menu.read(cx);
            out.push_str(&describe_menu(menu.entries(), menu.highlighted(), row));
        }
        if let (Overlay::CloseConfirm { target, busy }, true) = (&self.overlay, self.confirm.is_open()) {
            let close = |what: &str, target: String| format!("--- confirm {what} target={target} busy={}\n", describe_busy(busy));
            out.push_str(&match *target {
                CloseTarget::Zone { zone, .. } => close("close", format!("zone:{}", zone.0)),
                CloseTarget::Tab(id) => close("close", format!("tab:{}", self.tab_ix(id).map_or(0, |ix| ix + 1))),
                CloseTarget::Clear { zone, .. } => close("clear", format!("zone:{}", zone.0)),
                // Its own line (`agents-air-session-management`, decision 10).
                CloseTarget::Rewind { zone, entry, .. } => confirm_line(zone.0, entry),
            });
        }
        if let (Overlay::LinkConfirm { uri, .. }, true) = (&self.overlay, self.link_confirm.is_open()) {
            out.push_str(&link_confirm::describe(uri));
        }
        if let Some(editor) = self.rule_editor.view() {
            out.push_str(&editor.read(cx).describe());
        }
        if let Some(input) = self.focused_input(window, cx) {
            out.push_str(&format!("--- input {}\n", input.describe(cx)));
        }
        // The last frame's named elements, only in a run that presses one
        // (`debug-pointer-hook`).
        if brindle_ui::hit_targets_enabled(cx) {
            let records = brindle_ui::hit_targets(window, cx);
            out.push_str(&pointer_hook::hit_lines(records.iter().map(|r| (r.name.as_ref(), r.bounds, r.hidden))));
        }
        if let Some((icon, shown, launcher)) = crate::icon::AppIconState::describe(cx) {
            out.push_str(&describe_icon(&icon, shown, &launcher));
        }
        out.push_str(&describe_motion(Motion::running(cx)));
        out.push_str(&format!("--- focus {}\n", self.describe_focus(window, cx)));
        out
    }

    /// Where keyboard focus is, for `--dump-screen-after`: `terminal` (the
    /// active tab's active terminal), `agent stop=STOP` (on one of the
    /// active agent zone's stops: `prompt`, `queued:send-now`, `queued:remove`,
    /// `queued:send-again`, `queued:discard`, `permission:ENTRY:OPTION`,
    /// `stop`), `palette` (inside an open palette), `confirm stop=cancel|close`
    /// (the close confirmation), `confirm stop=cancel|open` (the link
    /// confirmation), `rule-editor stop=NAME` (inside the rule editor, on
    /// `fields` while they scroll, `suggestions`, `link`, `rule`, `name`,
    /// `save-in`, `cancel` or `save`),
    /// `settings stop=NAME` (inside the settings dialog, on the control
    /// `NAME`), `tabs` (the tab strip, on the active tab), `menu` (an open
    /// menu: the profile menu, or a tab or zone menu), `none`, or
    /// `other`; then the window's `modality=keyboard|pointer`, which
    /// decides whether the focused control shows its ring.
    fn describe_focus(&self, window: &Window, cx: &App) -> String {
        let terminal = self.active_tab().and_then(|t| t.active_view(cx));
        let agent_stop = self.active_tab().and_then(|t| {
            let zones = t.zones()?.read(cx);
            zones.active_content()?.agent_view()?.read(cx).focused_stop(window, cx)
        });
        let place = if terminal.is_some_and(|v| v.read(cx).focus_handle.is_focused(window)) {
            "terminal".to_string()
        } else if let Some(stop) = agent_stop {
            format!("agent stop={stop}")
        } else if self.palette.view().is_some_and(|p| p.read(cx).focus_handle(cx).contains_focused(window, cx)) {
            "palette".to_string()
        } else if let Some(dialog) = self
            .active_tab()
            .and_then(|tab| tab.settings_dialog())
            .filter(|d| d.read(cx).focus_handle(cx).contains_focused(window, cx))
        {
            format!("settings stop={:?}", dialog.read(cx).focused_label(window, cx).unwrap_or_default())
        } else if let Some(dialog) = self.confirm.view().filter(|d| d.read(cx).contains_focused(window, cx)) {
            match dialog.read(cx).focused_stop(window) {
                Some(stop) => format!("confirm stop={}", stop.word()),
                None => "confirm".to_string(),
            }
        } else if let Some(dialog) = self.link_confirm.view().filter(|d| d.read(cx).contains_focused(window, cx)) {
            match dialog.read(cx).focused_stop(window) {
                Some(stop) => format!("confirm stop={}", stop.word()),
                None => "confirm".to_string(),
            }
        } else if let Some(dialog) = self.rule_editor.view().filter(|d| d.read(cx).contains_focused(window, cx)) {
            match dialog.read(cx).focused_stop(window, cx) {
                Some(stop) => format!("rule-editor stop={stop}"),
                None => "rule-editor".to_string(),
            }
        } else if self.strip_focus.is_focused(window) {
            "tabs".to_string()
        } else if self.open_menu(cx).is_some_and(|m| m.read(cx).focus_handle(cx).contains_focused(window, cx)) {
            "menu".to_string()
        } else if window.focused(cx).is_none() {
            "none".to_string()
        } else {
            "other".to_string()
        };
        let modality = match brindle_ui::modality(window, cx) {
            brindle_ui::Modality::Keyboard => "keyboard",
            brindle_ui::Modality::Pointer => "pointer",
        };
        format!("{place} modality={modality}")
    }

    // ---- rendering --------------------------------------------------------------

    /// The tab strip, which is also the window's title bar: a `TabList`
    /// (shadcn's pill), the new-tab and profile buttons, the caption (empty
    /// space) and, with client decorations, the window controls. Nothing in
    /// it acts on the active tab: split and find are on their keys, the tab
    /// menu and the palette.
    ///
    /// It is drawn in the window's chrome tokens (`cx.ui_theme()`, from the
    /// global theme), whatever the tabs' profile themes; only each tab's
    /// face, active or not, takes its terminal's background and foreground
    /// (its icons and close button too), the active one raised. Its buttons
    /// are `IconSm` with 16px icons at a legible stroke. The strip is one
    /// keyboard stop (`strip_focus`), reached through `FocusTabStrip`: the
    /// list takes the arrows, home and end, and the wrapper around it enter
    /// and escape. A press on a tab activates it and leaves focus in its
    /// terminal.
    fn render_tab_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.ui_theme();
        let decorations = window.window_decorations();
        // Windows always shows Brindle's own caption (see `window_control_area`
        // below); GPUI reports server decorations there.
        let csd = matches!(decorations, Decorations::Client { .. }) || cfg!(windows);

        // Status dots take the global theme's ANSI colours (the previewed
        // theme's while the settings dialog shows one), not the tab's;
        // working is the muted foreground.
        let global = Settings::chrome_theme(cx).clone();
        let status_color = |state: State| global.status_color(state, tokens.muted_foreground);
        let dot = |color: Hsla| div().flex_none().size(px(6.0)).rounded_full().bg(color);
        // Progress bars take the same theme's colours as the dots.
        let progress_bar = |progress: Progress| {
            let (length, color) = global.progress_bar(progress, tokens.muted_foreground);
            EdgeBar::new(length, color)
        };

        // A tooltip naming a control and the key bound to its action in this
        // window, looked up when the tooltip is shown (a rebound key shows
        // correctly, and a render pays only for the closure).
        let focus = self.focus_handle.clone();
        let tip = move |label: &'static str, action: Box<dyn Action>| {
            let (focus, action): (FocusHandle, Rc<dyn Action>) = (focus.clone(), Rc::from(action));
            move |window: &mut Window, _: &mut App| Tooltip::new(label).shortcut_opt(shortcut(&*action, &focus, window))
        };
        let close_tip = tip("Close tab", Box::new(CloseTab));

        let triggers: Vec<TabTrigger> = self
            .tabs
            .iter()
            .map(|tab| {
                let (surface, text) = tab.face_colors(&self.previews, cx);
                let mut trigger = TabTrigger::new(tab_trigger_id(tab.id), tab.title.clone())
                    .maybe_description(tab_description(tab.status, tab.bell, tab.progress, tab.badge.as_ref()))
                    .closable(true)
                    .close_tooltip(close_tip.clone())
                    .surface(surface)
                    .text_color(text);
                // The status and bell dots lead the face, before its title;
                // an agent's `working` is a spinner at the motion clock's
                // step, in the working dot's colour.
                match mark::mark(tab.status, tab.agent_working) {
                    mark::Mark::None => {}
                    mark::Mark::Dot(state) => trigger = trigger.leading(dot(status_color(state))),
                    mark::Mark::Spinner => {
                        let step = crate::motion::spinner_step(Motion::step(cx));
                        trigger = trigger.leading(Spinner::new().step(step).color(status_color(State::Working)));
                    }
                }
                if tab.bell {
                    trigger = trigger.leading(dot(tokens.primary));
                }
                if let Some(progress) = tab.progress {
                    trigger = trigger.edge_bar(progress_bar(progress));
                }
                // The face's own theme colours its badge, as it does the
                // face: a yellow warning icon for an elevation, its muted
                // text otherwise.
                if let Some(badge) = &tab.badge {
                    trigger = trigger.badge(ui_badge(badge, &tab.theme(&self.previews, cx)));
                }
                trigger
            })
            .collect();
        // The list names tabs by their place as it drew them: each handler
        // finds the tab there at once and goes on by its id.
        let list = TabList::new("tabs")
            .name(TABS)
            .active(self.active_ix().unwrap_or(0))
            .children(triggers)
            .focus(&self.strip_focus)
            .trigger_width(TabWidth::new(rems(5.), rems(15.)))
            .on_activate(cx.listener(|this, request: &TabActivate, window, cx| this.activate_from_strip(request, window, cx)))
            .on_close(cx.listener(|this, ix: &usize, window, cx| {
                if let Some(id) = this.tabs.get(*ix).map(|tab| tab.id) {
                    this.request_close_tab(id, window, cx);
                }
            }))
            .on_move(cx.listener(|this, request: &TabMove, _, cx| this.move_dragged_tab(request, cx)))
            // A pointer step's `@tab:N` and `@tab-close:N`, by the place the
            // dump's tab lines number.
            .hit_targets(|part| {
                let name = match part {
                    TabPart::Face(ix) => pointer_hook::HitName::Tab(ix),
                    TabPart::Close(ix) => pointer_hook::HitName::TabClose(ix),
                };
                name.to_string().into()
            })
            // A right-click on a tab opens its menu at the pointer; the press
            // goes no further, so the strip's window menu doesn't open too.
            // (On Windows a tab isn't a caption area: only the empty
            // `caption` element is, so the system menu doesn't open either.)
            .on_context_menu(cx.listener(|this, request: &TabContextMenu, window, cx| this.tab_context_menu(request, window, cx)))
            .on_trigger_bounds({
                let tab_bounds = self.tab_bounds.clone();
                move |bounds, _, _| {
                    let mut recorded = tab_bounds.borrow_mut();
                    recorded.clear();
                    recorded.extend_from_slice(bounds);
                }
            })
            .flex_shrink_1()
            .min_w_0()
            .overflow_hidden()
            // No pill behind the faces, and a little room between them; the
            // list's left padding goes too, so the first face lines up with
            // the card below. (Documented in `ui/README.md`.)
            .bg(gpui::transparent_black())
            .gap(px(TAB_FACE_GAP))
            .pl_0();

        // A press on a strip button stops here: it doesn't start a window
        // move (the strip's own press handler, below) and moves focus
        // nowhere (a `Button` without a handle lets a press bubble to the
        // workspace, which tracks focus).
        let inert = |id: &'static str, control: AnyElement| {
            div()
                .id(id)
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(control)
        };
        let new_tab = strip_button("new-tab", Icon::Plus, "New tab", tokens.muted_foreground)
            .tooltip_with(tip("New tab", Box::new(NewTab)))
            .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx)));
        // `⌄` is the profile menu's trigger: the dropdown opens on the
        // press. The capture phase runs before the dropdown's own handler,
        // so the items it opens with are the picker's rows as they are now.
        // While the menu is open its cover takes the press, which closes it.
        let profiles = inert("profiles-press", self.profile_menu.clone().into_any_element()).capture_any_mouse_down(
            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    this.refresh_profile_menu(window, cx);
                    this.overlay = Overlay::ProfileMenu;
                }
            }),
        );

        // The caption buttons stay hand-built faces, in the strip buttons'
        // ghost `IconSm` size and hover colours, drawing icons at the same
        // legible stroke rather than text glyphs (which fall back to
        // whatever font the platform picks). On Windows the marked areas are
        // native caption buttons: Windows acts on them (and shows Snap
        // Layouts on maximize), but only on a press Brindle leaves
        // unhandled, so they get no handlers there.
        let caption = button_style(ButtonVariant::Ghost, ButtonSize::IconSm, &tokens);
        let face = move |id: &'static str, icon: Icon| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(caption.height)
                .w(caption.width.unwrap_or(caption.height))
                .rounded(caption.radius)
                .text_color(tokens.muted_foreground)
                .cursor(CursorStyle::Arrow)
                .hover(move |mut s| {
                    s = s.text_color(caption.hover_foreground);
                    if let Some(background) = caption.hover_background {
                        s = s.bg(background);
                    }
                    s
                })
                .child(icon.size(caption.icon_size).min_stroke(LEGIBLE_ICON_STROKE))
        };
        let control = |id, icon, area, action: fn(&mut Window, &mut App)| {
            if cfg!(windows) {
                face(id, icon).window_control_area(area)
            } else {
                face(id, icon)
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(move |_, window, cx| action(window, cx))
            }
        };
        let window_controls = csd.then(|| {
            let controls = window.window_controls();
            let maximize = if window.is_maximized() { Icon::Copy } else { Icon::Square };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .pr_2()
                .when(controls.minimize, |d| {
                    d.child(control("minimize", Icon::Minus, WindowControlArea::Min, |window, _| window.minimize_window()))
                })
                .when(controls.maximize, |d| {
                    d.child(control("maximize", maximize, WindowControlArea::Max, |window, _| window.zoom_window()))
                })
                .child(control("close-window", Icon::X, WindowControlArea::Close, |window, cx| {
                    window.dispatch_action(Box::new(CloseWindow), cx)
                }))
        });

        div()
            .id("tab-bar")
            .flex()
            .flex_none()
            .items_end()
            .h(px(tab_bar_height()))
            .pt(px(ZONE_GAP))
            .pl(px(ZONE_GAP))
            .gap_0p5()
            .bg(tokens.background)
            // On Windows, Windows acts on caption presses only when Brindle
            // leaves them unhandled, and GPUI counts a press as handled when
            // it moves focus, which it does for any focusable element under
            // the mouse. The strip occludes the workspace, so a press here
            // focuses nothing and Windows drags, double-clicks, shows the
            // system menu and resizes from the top edge.
            .when(cfg!(windows), |d| d.occlude())
            // Elsewhere, empty space in the strip acts as the title bar.
            .when(csd && !cfg!(windows), |d| {
                d.on_mouse_down(MouseButton::Left, |e, window, _| {
                    if e.click_count >= 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .on_mouse_down(MouseButton::Right, |e, window, _| window.show_window_menu(e.position))
            })
            .child(
                div()
                    .flex()
                    .flex_shrink_1()
                    .min_w_0()
                    .items_end()
                    // Enter and escape while the strip has focus go back to
                    // the terminal; the list has already taken its own keys.
                    .on_key_down(cx.listener(Self::strip_key_down))
                    .child(list),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h_full()
                    .gap_0p5()
                    .pl_1()
                    .child(inert("new-tab-press", new_tab.into_any_element()).hit_target(pointer_hook::HitName::NewTab.to_string()))
                    .child(profiles.hit_target(pointer_hook::HitName::ProfileMenu.to_string())),
            )
            // Windows hit-tests this as the caption: drag, double-click,
            // the system menu and Snap. Only empty space is marked, since a
            // marked area wins over everything inside it.
            .child(div().id("caption").flex_1().h_full().when(cfg!(windows), |d| d.window_control_area(WindowControlArea::Drag)))
            .children(window_controls.map(|c| div().flex().h_full().items_center().child(c)))
    }

    /// The config line's dismiss button, shown while transient notices
    /// are: it drops them, and leaves the config's errors and findings. In
    /// the line's own colour, since the line is drawn in the tab's theme.
    fn render_dismiss_notices(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.focus_handle.clone();
        let button = Button::icon_only("dismiss-notices", Icon::X, "Dismiss")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconXs)
            .text_color(theme.foreground.hsla())
            .tooltip_with(move |window, _| Tooltip::new("Dismiss").shortcut_opt(shortcut(&DismissNotices, &focus, window)))
            .on_click(cx.listener(|this, _, window, cx| this.dismiss_notices(&DismissNotices, window, cx)));
        // A press stops here, so it moves focus nowhere (a `Button` without
        // a handle lets a press bubble to the workspace, which tracks focus).
        // The button (1.5rem) is taller than a line of text, so it reaches
        // into the line's padding (`my_neg_1` against its `py_1`): the line
        // keeps its height whether or not the button shows, and the
        // terminal below doesn't move.
        div()
            .id("dismiss-notices-press")
            .flex_none()
            .my_neg_1()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(button)
            .into_any_element()
    }

    /// The active tab's zones, in the strip's tab panel, named by the
    /// tab's title.
    fn render_content(&self, cx: &App) -> AnyElement {
        let Some(tab) = self.active_tab() else { return div().into_any_element() };
        let panel = div().id("tab-panel").semantics(&tab_panel_semantics(&tab.title)).size_full();
        match &tab.content {
            TabContent::Zones(zones) => panel.child(zones.clone()).into_any_element(),
            // The settings tab's body composes components and sets no text
            // of its own: its text is the window's foreground, small.
            TabContent::Settings(dialog) => {
                panel.text_color(cx.ui_theme().foreground).text_sm().child(dialog.clone()).into_any_element()
            }
        }
    }
}

/// The notice line (the config line and transient notices): a status
/// holding the notice's text.
pub fn notice_semantics(line: &SharedString) -> Semantics {
    Semantics::new(Role::Status).name(line.clone())
}

/// What the window shows of the secrets (OpenSpec change `env-secrets`):
/// the warning's text while one shows, and whether Unlock Secrets is
/// offered (locked, with no prompt showing). Reads the entity, no store.
fn secrets_shown(cx: &App) -> (Option<SharedString>, bool) {
    let Some(secrets) = Secrets::global(cx) else { return (None, false) };
    let secrets = secrets.read(cx);
    let warning = secrets.warning().map(|warning| SharedString::from(crate::secrets::notices::warning_text(warning)));
    (warning, secrets.offers_unlock())
}

/// The secrets' warning: an `Alert` with Unlock in its action slot while
/// `unlock` (decision 7). Its button is the hit target `unlock-secrets`.
/// It stands [`ZONE_GAP`] off the strip, the window's edges and the content,
/// in line with the zone cards under it and on their margin's background;
/// `margin_below` says the content brings that margin above itself
/// ([`TabContent::has_margin`]), which isn't added to.
fn render_secrets_warning(text: SharedString, unlock: bool, margin_below: bool, cx: &App) -> AnyElement {
    let alert = Alert::untitled("secrets-warning")
        .variant(AlertVariant::Destructive)
        .description(text)
        .when(unlock, |alert| {
            alert
                .action(AlertAction::new(UNLOCK).key(UNLOCK))
                .hit_targets(|_| pointer_hook::HitName::UnlockSecrets.to_string().into())
                .on_action(|_, _, cx| Secrets::ask_unlock(cx))
        });
    div()
        .flex_none()
        .px(px(ZONE_GAP))
        .pt(px(ZONE_GAP))
        .when(!margin_below, |d| d.pb(px(ZONE_GAP)))
        .bg(cx.ui_theme().background)
        .child(alert)
        .into_any_element()
}

/// The secrets' warning's action.
const UNLOCK: &str = "Unlock";

/// The strip's tab list's name.
pub const TABS: &str = "Tabs";

/// The content under the strip: a tab panel named by the active tab's
/// title.
pub fn tab_panel_semantics(title: &SharedString) -> Semantics {
    Semantics::new(Role::TabPanel).name(title.clone())
}

/// What a tab's face shows beside its title, as its tab node's
/// description: its status, a bell, its progress and its badge, in that
/// order, or `None` when it shows none. An idle status shows nothing.
pub fn tab_description(status: Option<State>, bell: bool, progress: Option<Progress>, badge: Option<&Badge>) -> Option<String> {
    let status = status.and_then(mark::spoken).map(str::to_string);
    let bell = bell.then(|| "bell".to_string());
    let percent = |percent: Option<crate::terminal::progress::Percent>| percent.map(|p| format!(" at {}%", p.get())).unwrap_or_default();
    let progress = progress.map(|progress| match progress {
        Progress::Normal(p) => format!("progress {}%", p.get()),
        Progress::Error(p) => format!("progress failed{}", percent(p)),
        Progress::Indeterminate => "in progress".to_string(),
        Progress::Paused(p) => format!("progress paused{}", percent(p)),
    });
    let badge = badge.map(|badge| match badge.kind() {
        BadgeKind::Privileged => format!("elevated: {}", badge.label()),
        BadgeKind::Elsewhere => badge.label().to_string(),
    });
    let parts: Vec<String> = [status, bell, progress, badge].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}


/// Moves `items[from]` to `to`'s place: after it when it came from the
/// left (the items between move left), before it when it came from the
/// right, which is where a tab dropped on another lands. False, moving
/// nothing, for a drop on itself or an index out of range.
fn reorder<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from == to || from >= items.len() || to >= items.len() {
        return false;
    }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

/// The strip trigger's element id for the tab `id`, which a dragged
/// trigger's `TabMove` names it by.
fn tab_trigger_id(id: TabId) -> ElementId {
    ("tab", id.0 as usize).into()
}

/// Whether a key pressed while the tab strip has focus sends focus back to
/// the active tab's terminal: enter or escape with no modifier held. The
/// tab list itself takes the arrows, home and end.
fn returns_from_strip(key: &str, modifiers: Modifiers) -> bool {
    !modifiers.modified() && matches!(key, "enter" | "escape")
}

/// Trims a submitted `Rename Tab` value: a non-empty string sets a manual
/// title, and an empty one clears it.
fn parse_manual_title(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Updates `displayed` to `manual_title` when set, else to `automatic_title`.
/// Returns whether `displayed` changed.
fn refresh_displayed_title(displayed: &mut SharedString, manual_title: Option<&str>, automatic_title: &str) -> bool {
    let title = manual_title.unwrap_or(automatic_title);
    let changed = displayed.as_ref() != title;
    if changed {
        *displayed = title.to_string().into();
    }
    changed
}

/// The new name for a profile called `name`, if it was renamed (names
/// match ignoring case, as profile lookups do).
fn renamed<'a>(name: &str, renames: &'a [(String, String)]) -> Option<&'a str> {
    renames.iter().find(|(old, _)| old.eq_ignore_ascii_case(name)).map(|(_, new)| new.as_str())
}

/// What the notice line says once profile `profile`'s remembered option
/// values were forgotten (`forgot`), or that it had none (OpenSpec change
/// `agents-option-memory`, decision 6).
fn forgot_options_notice(profile: &str, forgot: bool) -> String {
    if forgot {
        format!("{profile}'s remembered options were forgotten; new conversations start with its options")
    } else {
        format!("{profile} has no remembered options")
    }
}

/// A tab face's background and foreground: its active zone's theme's
/// (`theme`), the default theme's while it has none.
fn face_colors(theme: Option<&Theme>) -> (Hsla, Hsla) {
    match theme {
        Some(theme) => (theme.background.hsla(), theme.foreground.hsla()),
        None => {
            let theme = Theme::default();
            (theme.background.hsla(), theme.foreground.hsla())
        }
    }
}

/// A zone's look: the theme and font size `previews` and `config` give a
/// zone of `profile` (the edited profile's preview, the previewed theme for
/// one that follows the global theme).
fn zone_look(previews: &Previews, config: &Config, profile: &Profile) -> (Theme, Option<f32>) {
    let shown = previews.profile_for(profile);
    (previews.theme_for(shown, config), shown.font_size)
}

/// What a zone of `profile` follows after a reload: the new name of a
/// profile renamed in the settings dialog (`renames`, old to new), then the
/// config's profile of that name, whatever it targets now; `None` when the
/// config has none, and the zone keeps its own.
fn followed_profile(profile: &Profile, renames: &[(String, String)], config: &Config) -> Option<Profile> {
    let name = renamed(&profile.name, renames).unwrap_or(&profile.name);
    config.profile(name).cloned().or_else(|| {
        (name != profile.name).then(|| Profile { name: name.to_string(), ..profile.clone() })
    })
}

/// Whether a directory from a terminal on `tab` means anything to a new tab
/// on `host`: only on the same endpoint.
fn same_endpoint(tab: &Host, host: &Host) -> bool {
    tab == host
}

/// The config editor's tab: `editor` runs on this machine, where the config
/// file is, whatever endpoint the default profile targets. The tab takes
/// the default profile when it is a local one, else the first local one,
/// else the default one, whose theme and font then apply to a tab that
/// still runs here.
fn config_editor_launch(config: &Config, editor: (String, Vec<String>)) -> (LaunchRequest, Host) {
    let default = config.default_profile_index();
    // A terminal profile: an agent tab runs no editor.
    let local = |index: &usize| {
        config.profiles.get(*index).is_some_and(|profile| {
            Host::of(config, profile).is_ok_and(|host| host.is_local()) && profile.kind() == ProfileKind::Terminal
        })
    };
    let profile = Some(default).filter(local).or_else(|| (0..config.profiles.len()).find(local)).unwrap_or(default);
    (LaunchRequest { profile, with: LaunchWith::Command(editor.0, editor.1), cwd: None }, Host::Local)
}


/// The size to record for a window last recorded (or opened) at `known`,
/// whose platform bounds are now `outer`, or `inner` without the client
/// inset. Whether the window manager has grown the window by the inset yet
/// varies (X11 only gets `_GTK_FRAME_EXTENTS`), so either can be off by
/// the inset on each side: within that, `known` stands. A bigger change is
/// the user resizing, and then the inner size is what they see.
fn recorded_size(known: Size<Pixels>, outer: Size<Pixels>, inner: Size<Pixels>) -> Size<Pixels> {
    let slack = 2.0 * RESIZE_BORDER + 1.0;
    let near = |a: Size<Pixels>| {
        (f32::from(a.width) - f32::from(known.width)).abs() <= slack
            && (f32::from(a.height) - f32::from(known.height)).abs() <= slack
    };
    if near(outer) && near(inner) { known } else { inner }
}

/// The profiles as the profile picker and the profile menu list them, in
/// configuration order: each one's name, what it runs and the keys bound to
/// opening it (`shortcuts[ix]`, the keymap's ctrl-alt-N for the first nine;
/// none for a profile past the end of `shortcuts`).
fn profile_rows(profiles: &[Profile], shortcuts: &[Option<SharedString>]) -> Vec<PaletteRow> {
    profiles
        .iter()
        .enumerate()
        .map(|(ix, profile)| PaletteRow {
            label: profile.name.clone().into(),
            detail: Some(profile.description().into()),
            shortcut: shortcuts.get(ix).cloned().flatten(),
            disabled: false,
        })
        .collect()
}

/// The key of the profile menu's Settings item. It is neither a
/// [`ProfileKey`]'s text (those hold a `:`) nor an index (digits), so no
/// profile item can carry it.
const SETTINGS_ITEM_KEY: &str = "settings";

/// The profile menu's items: the picker's rows, the description under the
/// name and the keys at the right, then a separator and Settings (with
/// `settings_shortcut`, the keys that open the dialog). The profiles come
/// first, so a profile item's index is its profile's when the menu opens.
/// Each profile item is keyed by its profile's key (`keys[ix]`,
/// [`ProfileKey`]'s text; names can repeat), so the chosen one is found in
/// the config as it is when it is chosen; a row past the end of `keys` is
/// keyed by its index. Settings is keyed [`SETTINGS_ITEM_KEY`].
fn profile_menu_entries(
    rows: Vec<PaletteRow>,
    keys: &[ProfileKey],
    settings_shortcut: Option<SharedString>,
) -> Vec<MenuEntry> {
    let settings = MenuItem {
        key: ItemKey::new(SETTINGS_ITEM_KEY),
        label: "Settings".into(),
        description: None,
        shortcut: settings_shortcut,
        disabled: false,
        checked: None,
        mark: None,
        indent: 0,
        keeps_open: false,
    };
    rows.into_iter()
        .enumerate()
        .map(|(ix, row)| {
            let key = ItemKey::new(keys.get(ix).map_or_else(|| ix.to_string(), ProfileKey::to_string));
            MenuItem {
                key,
                label: row.label,
                description: row.detail,
                shortcut: row.shortcut,
                disabled: false,
                checked: None,
                mark: None,
                indent: 0,
                keeps_open: false,
            }
            .into()
        })
        .chain([MenuEntry::Separator, settings.into()])
        .collect()
}

/// What choosing an item of the profile menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ProfileMenuChoice {
    /// Open a profile: the one the config has under `key` now, else the one
    /// at `listed`, its place in the menu when it was listed.
    Profile { key: Option<ProfileKey>, listed: usize },
    /// Open the settings tab, or go to it.
    Settings,
}

/// The choice `key` makes among the profile menu's `entries` (as
/// [`profile_menu_entries`] built them), or `None` when no item has it.
fn profile_menu_choice(entries: &[MenuEntry], key: &ItemKey) -> Option<ProfileMenuChoice> {
    let at = entry_keyed(entries, key)?;
    if key.as_str() == SETTINGS_ITEM_KEY {
        return Some(ProfileMenuChoice::Settings);
    }
    Some(ProfileMenuChoice::Profile { key: ProfileKey::parse(key.as_str()), listed: at })
}

/// The menu of tab `ix` of `count`: Rename Tab, Move Tab Left (disabled on
/// the first tab), Move Tab Right (disabled on the last), a separator and
/// Close Tab.
/// What a tab menu item does to the menu's tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabMenuItem {
    Rename,
    MoveLeft,
    MoveRight,
    Close,
}

impl TabMenuItem {
    /// The item for one of [`tab_menu_rows`]' actions; `None` for any other.
    fn of(action: &dyn Action) -> Option<Self> {
        let any = action.as_any();
        if any.is::<RenameTab>() {
            Some(Self::Rename)
        } else if any.is::<MoveTabLeft>() {
            Some(Self::MoveLeft)
        } else if any.is::<MoveTabRight>() {
            Some(Self::MoveRight)
        } else if any.is::<CloseTab>() {
            Some(Self::Close)
        } else {
            None
        }
    }
}

fn tab_menu_rows(ix: usize, count: usize, renamable: bool) -> Vec<ActionRow> {
    vec![
        ActionRow::item(RenameTab, renamable),
        ActionRow::item(MoveTabLeft, ix > 0),
        ActionRow::item(MoveTabRight, ix + 1 < count),
        ActionRow::Separator,
        ActionRow::item(CloseTab, true),
    ]
}

/// One of the strip's buttons (new tab, the profile chevron): a ghost
/// `IconSm` button in `color` whose 16px icon is stroked at least
/// [`LEGIBLE_ICON_STROKE`] wide (the spec's "Strip icons are legible").
fn strip_button(id: &'static str, icon: Icon, name: &'static str, color: Hsla) -> Button {
    Button::icon_only(id, icon, name)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .icon_min_stroke(LEGIBLE_ICON_STROKE)
        .text_color(color)
}

/// The keys that run `action` in a terminal of a tab, as the keymap
/// resolves them in that terminal's contexts (`Workspace`, then `ZoneTree`,
/// then `Terminal`, where user bindings go). Unlike [`shortcut`] it needs
/// no drawn frame, so a background tab that a right-click just activated
/// shows its keys.
fn tab_shortcut(action: &dyn Action, cx: &App) -> Option<SharedString> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    tab_keys(&keymap, action)
}

/// The keys each of a menu's `rows` shows, as [`ActionMenu::new`] takes
/// them: its action's [`tab_shortcut`], none for a separator.
fn menu_shortcuts(rows: &[ActionRow], cx: &App) -> Vec<Option<SharedString>> {
    rows.iter().map(|row| row.action().and_then(|action| tab_shortcut(action, cx))).collect()
}

/// [`tab_shortcut`] in `keymap`.
fn tab_keys(keymap: &gpui::Keymap, action: &dyn Action) -> Option<SharedString> {
    let contexts: Vec<gpui::KeyContext> = ["Workspace", "ZoneTree", "Terminal"]
        .into_iter()
        .filter_map(|name| gpui::KeyContext::parse(name).ok())
        .collect();
    keymap
        .bindings_for_action(action)
        .rev()
        .find(|binding| {
            // The binding counts only when its keys reach it there, rather
            // than another binding of the same keys.
            let (found, _) = keymap.bindings_for_input(binding.keystrokes(), &contexts);
            found.first().is_some_and(|first| first.action().partial_eq(binding.action()))
        })
        .map(keys_text)
}

/// An open menu's entry `ix`'s pointer-step name, `menu-item:N`, numbered
/// as the dump's `--- menu … highlighted=N` counts (separators counted).
fn menu_item_name(ix: usize) -> SharedString {
    pointer_hook::HitName::MenuItem(ix).to_string().into()
}

/// The strip's `⌄` button, as the profile menu's trigger builds it each
/// frame: a strip button with no `on_click` (the dropdown takes the press)
/// and no focus handle (a press moves focus nowhere), whose tooltip names
/// the picker's key, looked up in `focus` when it is shown.
fn profile_menu_trigger(focus: FocusHandle) -> impl Fn(&DropdownTrigger, &mut Window, &mut App) -> Button + 'static {
    move |trigger, _, cx| {
        let focus = focus.clone();
        strip_button("profiles", Icon::ChevronDown, "New tab from profile…", cx.ui_theme().muted_foreground)
            .dropdown(trigger)
            .tooltip_with(move |window, _| {
                Tooltip::new("New tab from profile…").shortcut_opt(shortcut(&OpenProfilePicker, &focus, window))
            })
    }
}

/// The fonts in effect, preview included, for `--dump-screen-after`:
/// `--- fonts terminal="…" ui="…"`, the families GPUI is asked for. The
/// window's config line follows it when there is one.
fn describe_fonts(cx: &App) -> String {
    let settings = Settings::get(cx);
    let (warning, unlock) = secrets_shown(cx);
    format!(
        "--- fonts terminal={:?} ui={:?}\n{}{}{}",
        settings.font().family.to_string(),
        settings.ui_font_family().to_string(),
        describe_config(settings.config_line.as_ref().map(|line| line.as_ref())),
        describe_secrets(warning.as_deref(), unlock),
        describe_secret_store(stand_in_prompts(cx))
    )
}

/// How many unlock prompts the test stand-in store showed, while the store
/// is the stand-in (`BRINDLE_TEST_SECRET_STORE`).
fn stand_in_prompts(cx: &App) -> Option<usize> {
    let secrets = Secrets::global(cx)?;
    secrets.read(cx).store().as_stand_in().map(|stand_in| stand_in.prompts_shown())
}

/// The test stand-in's prompt count for `--dump-screen-after` (OpenSpec
/// change `secrets-unlock-on-request`): `--- secret-store prompts=N`, or
/// nothing when the store isn't the stand-in.
fn describe_secret_store(prompts: Option<usize>) -> String {
    prompts.map_or_else(String::new, |prompts| format!("--- secret-store prompts={prompts}\n"))
}

/// The secrets' window warning for `--dump-screen-after` (OpenSpec change
/// `env-secrets`): `--- secrets warning="TEXT" unlock=BOOL`, whether it
/// offers Unlock, or nothing while no warning shows.
fn describe_secrets(warning: Option<&str>, unlock: bool) -> String {
    warning.map_or_else(String::new, |text| format!("--- secrets warning={text:?} unlock={unlock}\n"))
}

/// The window's config line for `--dump-screen-after`: `--- config "TEXT"`,
/// the text escaped onto one line, or nothing when the window shows none.
fn describe_config(line: Option<&str>) -> String {
    line.map_or_else(String::new, |line| format!("--- config {line:?}\n"))
}

/// The tabs' bars, for `--dump-screen-after`: `--- progress tab=N
/// state=…[ percent=N]` for each tab whose face shows one, numbered from 1
/// as the `--- tab` lines are.
fn describe_tab_progress(tabs: impl IntoIterator<Item = Option<Progress>>) -> String {
    tabs.into_iter()
        .enumerate()
        .filter_map(|(ix, progress)| Some(format!("--- progress tab={} {}\n", ix + 1, progress?.describe())))
        .collect()
}

/// The tabs' context badges, for `--dump-screen-after`: `--- badge tab=N
/// kind=… label="…" draw=icon|text` for each tab whose face shows one,
/// numbered from 1 as the `--- tab` lines are.
fn describe_tab_badges<'a>(tabs: impl IntoIterator<Item = Option<&'a Badge>>) -> String {
    tabs.into_iter()
        .enumerate()
        .filter_map(|(ix, badge)| Some(format!("--- badge tab={} {}\n", ix + 1, describe_badge(badge?))))
        .collect()
}

/// The tabs' spinners, for `--dump-screen-after`: `--- spinner tab=N` for
/// each tab whose face shows one, numbered from 1 as the `--- tab` lines
/// are (OpenSpec change `agents-zone-attention`, decision 7).
fn describe_tab_spinners(marks: impl IntoIterator<Item = mark::Mark>) -> String {
    marks
        .into_iter()
        .enumerate()
        .filter(|(_, mark)| mark.is_spinner())
        .map(|(ix, _)| format!("--- spinner tab={}\n", ix + 1))
        .collect()
}

/// Whether the window's motion clock runs, for `--dump-screen-after`.
/// The dump's `--- icon` line (`themed-app-icon`): the windows' icon, its
/// colours when themed, what the windows got, and the config theme's
/// launcher refresh.
fn describe_icon(icon: &AppIcon, shown: WindowIconState, launcher: &LauncherIcons) -> String {
    let kind = match icon {
        AppIcon::Shipped => "kind=shipped".to_string(),
        AppIcon::Themed(colors) => format!(
            "kind=themed tile={},{} coat={},{},{}",
            colors.tile[0], colors.tile[1], colors.coat[0], colors.coat[1], colors.coat[2]
        ),
    };
    format!("--- icon {kind} window={} launcher={}\n", shown.name(), launcher.describe())
}

fn describe_motion(running: bool) -> String {
    format!("--- motion {}\n", if running { "running" } else { "stopped" })
}

/// An open menu, for `--dump-screen-after`: `--- menu items=A|[B]|-|C
/// highlighted=N`, with disabled items in brackets and separators as `-`;
/// `N` is the highlighted entry's index from 0, separators counted (as
/// `MenuEvent::Selected` counts), or `none`. Then each item on a line of
/// its own as the palette prints its rows: `label  description  [keys]`.
///
/// A menu on a palette row, the conversations palette's row menu (G24,
/// OpenSpec change `agents-air-session-management`), names it: ` row=N`
/// after the highlight.
fn describe_menu(entries: &[MenuEntry], highlighted: Option<usize>, row: Option<usize>) -> String {
    let items: Vec<String> = entries
        .iter()
        .map(|entry| match entry.item() {
            None => "-".to_string(),
            Some(item) if item.disabled => format!("[{}]", item.label),
            Some(item) => item.label.to_string(),
        })
        .collect();
    let highlighted = highlighted.map_or_else(|| "none".to_string(), |ix| ix.to_string());
    let row = row.map(|row| format!(" row={row}")).unwrap_or_default();
    let mut out = format!("--- menu items={} highlighted={highlighted}{row}\n", items.join("|"));
    for item in entries.iter().filter_map(MenuEntry::item) {
        out.push_str(&item.label);
        if let Some(description) = &item.description {
            out.push_str(&format!("  {description}"));
        }
        if let Some(keys) = &item.shortcut {
            out.push_str(&format!("  [{keys}]"));
        }
        out.push('\n');
    }
    out
}

/// The command that opens `path` in `$VISUAL`, else `$EDITOR`, else nano,
/// through the shell so values like `code -w` work.
#[cfg(unix)]
fn editor_command(path: &str) -> (String, Vec<String>) {
    let (visual, editor) = (std::env::var("VISUAL").ok(), std::env::var("EDITOR").ok());
    crate::terminal::cmdline::unix_editor_command(visual.as_deref(), editor.as_deref(), path)
}

/// The command that opens `path` in `%VISUAL%`, else `%EDITOR%`, else
/// Notepad, through cmd so values like `code -w` work.
#[cfg(windows)]
fn editor_command(path: &str) -> (String, Vec<String>) {
    let (visual, editor) = (std::env::var("VISUAL").ok(), std::env::var("EDITOR").ok());
    crate::terminal::cmdline::windows_editor_command(visual.as_deref(), editor.as_deref(), path)
}

fn resize_edge(pos: Point<Pixels>, inset: Pixels, size: Size<Pixels>) -> Option<ResizeEdge> {
    let near_left = pos.x < inset;
    let near_right = pos.x > size.width - inset;
    let near_top = pos.y < inset;
    let near_bottom = pos.y > size.height - inset;
    Some(match (near_top, near_bottom, near_left, near_right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, _, _, _) => ResizeEdge::Top,
        (_, true, _, _) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (_, _, _, true) => ResizeEdge::Right,
        _ => return None,
    })
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The frame's named elements record themselves as they paint
        // (`brindle_ui::hit_targets`, on only for a run that presses one).
        brindle_ui::clear_hit_targets(window, cx);
        let title = self.active_tab().map(|t| t.title.clone()).unwrap_or_default();
        if title != self.last_title {
            window.set_window_title(&title);
            self.last_title = title;
        }

        let theme = self.active_theme(cx);
        let decorations = window.window_decorations();
        let inset = px(RESIZE_BORDER);
        let rounding = px(8.0);
        let config_line = Settings::get(cx).config_line.clone();
        let dismissable = !self.notices.is_empty();
        let (secrets_warning, offers_unlock) = secrets_shown(cx);
        let has_sidebar = self.active_tab().is_some_and(|tab| tab.content.has_sidebar());
        let has_margin = self.active_tab().is_some_and(|tab| tab.content.has_margin());

        // The close and link confirmations hold the window shortcuts back:
        // their own buttons, escape and backdrop are what act. The settings
        // tab holds nothing back (OpenSpec change `settings-in-a-tab`).
        let confirming = self.confirm.is_open() || self.link_confirm.is_open() || self.rule_editor.is_open();
        let body = div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::open_profile_picker))
            .on_action(cx.listener(Self::open_profile_menu))
            .on_action(cx.listener(Self::open_command_palette))
            .on_action(cx.listener(Self::open_settings))
            // Only while a transient notice shows, so the palette lists it
            // only then.
            .when(dismissable, |d| d.on_action(cx.listener(Self::dismiss_notices)))
            // Only while secrets are locked and no prompt shows (OpenSpec
            // change `env-secrets`), so the palette lists it only then.
            .when(offers_unlock, |d| d.on_action(|_: &UnlockSecrets, _, cx| Secrets::ask_unlock(cx)))
            // Only while the active tab has a sidebar, so the palette lists
            // it only then (OpenSpec change `ui-sidebar`).
            .when(has_sidebar && !confirming, |d| d.on_action(cx.listener(Self::toggle_sidebar)))
            .when(!confirming, |d| {
                d.on_action(cx.listener(Self::new_tab))
                    .on_action(cx.listener(Self::new_tab_with_profile))
                    .on_action(cx.listener(Self::close_tab))
                    .on_action(cx.listener(Self::next_tab))
                    .on_action(cx.listener(Self::prev_tab))
                    .on_action(cx.listener(Self::activate_tab))
                    .on_action(cx.listener(Self::move_tab_left))
                    .on_action(cx.listener(Self::move_tab_right))
                    .on_action(cx.listener(Self::rename_tab))
                    .on_action(cx.listener(Self::open_tab_menu))
                    .on_action(cx.listener(Self::focus_tab_strip))
                    .on_action(cx.listener(Self::close_window))
                    .on_action(cx.listener(Self::attach_session))
                    .on_action(cx.listener(Self::continue_agent_conversation))
                    .on_action(cx.listener(Self::forget_agent_options))
                    .on_action(cx.listener(Self::increase_font_size))
                    .on_action(cx.listener(Self::decrease_font_size))
                    .on_action(cx.listener(Self::reset_font_size))
                    .on_action(cx.listener(Self::open_config))
            })
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(theme.background.hsla())
            .font_family(cx.ui_font())
            .cursor(CursorStyle::Arrow)
            .when_some(match decorations {
                Decorations::Client { tiling } => Some(tiling),
                Decorations::Server => None,
            }, |d, tiling| {
                d.border_color(cx.ui_theme().border)
                    .when(!(tiling.top || tiling.left), |d| d.rounded_tl(rounding))
                    .when(!(tiling.top || tiling.right), |d| d.rounded_tr(rounding))
                    .when(!(tiling.bottom || tiling.left), |d| d.rounded_bl(rounding))
                    .when(!(tiling.bottom || tiling.right), |d| d.rounded_br(rounding))
                    .when(!tiling.top, |d| d.border_t_1())
                    .when(!tiling.bottom, |d| d.border_b_1())
                    .when(!tiling.left, |d| d.border_l_1())
                    .when(!tiling.right, |d| d.border_r_1())
                    .when(!tiling.is_tiled(), |d| {
                        d.shadow(vec![gpui::BoxShadow {
                            color: gpui::black().opacity(0.35),
                            blur_radius: inset / 2.,
                            spread_radius: px(0.),
                            offset: point(px(0.0), px(0.0)),
                            inset: false,
                        }])
                    })
            })
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .child(self.render_tab_bar(window, cx))
            .when_some(config_line, |d, line| {
                d.child(
                    div()
                        .id("notice-line")
                        .semantics(&notice_semantics(&line))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .text_xs()
                        .bg(theme.ansi[1].mix(theme.background, 0.6).hsla())
                        .text_color(theme.foreground.hsla())
                        .child(div().flex_1().min_w_0().child(line))
                        .when(dismissable, |d| d.child(self.render_dismiss_notices(&theme, cx))),
                )
            })
            // The secrets' warning (OpenSpec change `env-secrets`), where
            // the window notices are, with Unlock while it offers one.
            .when_some(secrets_warning, |d, text| d.child(render_secrets_warning(text, offers_unlock, has_margin, cx)))
            .child(div().debug_selector(|| "tab-content".into()).flex_1().min_h_0().child(self.render_content(cx)))
            // Last in the tree, so a modal backdrop paints above the rest
            // (one of the two is open at most; the profile menu is drawn
            // deferred from the strip, and only while neither is open).
            .children(self.palette.render(window, cx))
            .children(self.confirm.render(window, cx))
            .children(self.link_confirm.render(window, cx))
            .children(self.rule_editor.render(window, cx))
            // The tab and zone menus: drawn deferred, taking no room here.
            .child(self.context_menu.clone());

        // With client-side decorations we draw a transparent margin around the
        // window for the shadow and the resize handles.
        match decorations {
            Decorations::Server => body.into_any_element(),
            Decorations::Client { tiling } => {
                window.set_client_inset(inset);
                div()
                    .id("window-backdrop")
                    .size_full()
                    .when(!tiling.top, |d| d.pt(inset))
                    .when(!tiling.bottom, |d| d.pb(inset))
                    .when(!tiling.left, |d| d.pl(inset))
                    .when(!tiling.right, |d| d.pr(inset))
                    .child(
                        canvas(
                            |_, window, _| {
                                window.insert_hitbox(
                                    gpui::Bounds::new(point(px(0.0), px(0.0)), window.window_bounds().get_bounds().size),
                                    gpui::HitboxBehavior::Normal,
                                )
                            },
                            move |_, hitbox, window, _| {
                                let mouse = window.mouse_position();
                                let size = window.window_bounds().get_bounds().size;
                                let Some(edge) = resize_edge(mouse, inset, size) else { return };
                                window.set_cursor_style(
                                    match edge {
                                        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                                        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                                        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                                        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
                                    },
                                    &hitbox,
                                );
                            },
                        )
                        .size_full()
                        .absolute(),
                    )
                    .on_mouse_move(|_, window, _| window.refresh())
                    .on_mouse_down(MouseButton::Left, move |e, window, _| {
                        let size = window.window_bounds().get_bounds().size;
                        if let Some(edge) = resize_edge(e.position, inset, size) {
                            window.start_window_resize(edge);
                        }
                    })
                    .child(body)
                    .into_any_element()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    /// A tab's description says what its face shows beside the title, in
    /// the face's order; an idle tab with nothing else has none.
    #[test]
    fn a_tabs_description_reads_its_face() {
        use crate::terminal::progress::Percent;
        assert_eq!(tab_description(None, false, None, None), None);
        assert_eq!(tab_description(Some(State::Idle), false, None, None), None);
        assert_eq!(tab_description(None, true, None, None).as_deref(), Some("bell"));
        assert_eq!(
            tab_description(Some(State::Working), true, Some(Progress::Normal(Percent::clamped(40))), None).as_deref(),
            Some("running, bell, progress 40%")
        );
        assert_eq!(tab_description(Some(State::Error), false, Some(Progress::Error(None)), None).as_deref(), Some("failed, progress failed"));
        assert_eq!(tab_description(Some(State::Blocked), false, None, None).as_deref(), Some("needs attention"));
        assert_eq!(tab_description(Some(State::Done), false, Some(Progress::Paused(Some(Percent::clamped(7)))), None).as_deref(), Some("done, progress paused at 7%"));
        assert_eq!(tab_description(None, false, Some(Progress::Indeterminate), None).as_deref(), Some("in progress"));
    }

    fn ssh_target(host: &str) -> crate::config::RemoteTarget {
        crate::config::RemoteTarget::Ssh {
            host: host.into(),
            user: None,
            port: None,
            identity_file: None,
            ssh_args: Vec::new()
        }
    }

    /// The endpoint of the remote called `host`, an SSH host of that name.
    fn ssh_host(host: &str) -> Host {
        Host::named(host, ssh_target(host))
    }

    /// A profile on SSH host `remote`, or on this machine without one,
    /// whose directory exists on no machine.
    #[cfg(any(target_os = "linux", windows))]
    fn profile_on(name: &str, remote: Option<&str>) -> Profile {
        Profile { name: name.into(), remote: remote.map(|name| crate::config::RemoteRef::Named(name.into())), cwd: Some("/brindle-nowhere".into()), ..Default::default() }
    }

    #[cfg(any(target_os = "linux", windows))]
    fn config_with(profiles: Vec<Profile>, default: &str) -> Config {
        let mut config = Config::default();
        for profile in &profiles {
            if let Some(crate::config::RemoteRef::Named(name)) = &profile.remote {
                let key = crate::config::RemoteName::new(name.as_str()).expect("a name");
                config.remotes.insert(key, crate::config::Remote::new(ssh_target(name)));
            }
        }
        config.profiles = profiles;
        config.default_profile = Some(default.into());
        config
    }

    /// A config with profiles `Shell` (the default) and `Work`.
    fn shell_and_work() -> Config {
        let mut config = Config::default();
        config.profiles = vec![
            Profile { name: "Shell".into(), ..Default::default() },
            Profile { name: "Work".into(), ..Default::default() },
        ];
        config.default_profile = Some("Shell".into());
        config
    }

    #[test]
    fn a_name_matches_case_insensitively() {
        assert_eq!(profile_for(&shell_and_work(), TabKind::Terminal, Some("Work"), false), Ok(1));
        assert_eq!(profile_for(&shell_and_work(), TabKind::Terminal, Some("wORK"), false), Ok(1));
    }

    #[test]
    fn an_unknown_name_is_refused_listing_the_profiles() {
        let refusal = profile_for(&shell_and_work(), TabKind::Terminal, Some("wrk"), false).unwrap_err();
        assert_eq!(
            refusal,
            LaunchRefusal::UnknownProfile {
                name: "wrk".into(),
                known: vec!["Shell".into(), "Work".into()],
                config_error: false
            }
        );
        assert_eq!(refusal.to_string(), "no profile is named \"wrk\" (the profiles are: Shell, Work)");
    }

    #[test]
    fn an_unknown_name_with_a_config_error_says_the_defaults_are_in_use() {
        // The defaults a failed load falls back to: one `Shell` profile.
        let defaults = Config::parse("").unwrap().config;
        let refusal = profile_for(&defaults, TabKind::Terminal, Some("Work"), true).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            "no profile is named \"Work\" (the config has an error, so Brindle is using the default config, \
             whose profiles are: Shell)"
        );
    }

    #[test]
    fn no_name_is_the_default_profile() {
        let mut config = shell_and_work();
        assert_eq!(profile_for(&config, TabKind::Terminal, None, false), Ok(0));
        config.default_profile = Some("work".into());
        assert_eq!(profile_for(&config, TabKind::Terminal, None, false), Ok(1));
    }

    #[test]
    fn a_kind_mismatch_names_the_profile_its_kind_and_its_subcommand() {
        let refusal = LaunchRefusal::KindMismatch { profile: "Work".into(), kind: ProfileKind::Terminal };
        assert_eq!(refusal.to_string(), "\"Work\" is a terminal profile: open it with brindle terminal Work");
        let refusal = LaunchRefusal::KindMismatch { profile: "Fake".into(), kind: ProfileKind::Agent };
        assert_eq!(refusal.to_string(), "\"Fake\" is an agent profile: open it with brindle agent Fake");
    }

    /// `brindle terminal NAME` naming an agent profile is refused.
    #[test]
    fn a_terminal_launch_naming_an_agent_profile_is_refused() {
        let config = Config::parse(
            "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"",
        )
        .unwrap()
        .config;
        assert_eq!(
            profile_for(&config, TabKind::Terminal, Some("fake"), false),
            Err(LaunchRefusal::KindMismatch { profile: "Fake".into(), kind: ProfileKind::Agent })
        );
    }

    /// Profiles `Shell` (terminal), `Fake` (agent), `Work` (terminal) and
    /// `Other` (agent), `default` the default one.
    fn both_kinds(default: &str) -> Config {
        let text = format!(
            "default_profile = \"{default}\"\n\
             [[profiles]]\nname = \"Shell\"\n\n\
             [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n\n\
             [[profiles]]\nname = \"Work\"\n\n\
             [[profiles]]\nname = \"Other\"\ntype = \"agent\"\ncommand = \"other\"\n"
        );
        Config::parse(&text).unwrap().config
    }

    #[test]
    fn a_profile_of_the_other_kind_is_refused_under_either_subcommand() {
        let config = both_kinds("Shell");
        assert_eq!(profile_for(&config, TabKind::Agent, Some("fake"), false), Ok(1));
        assert_eq!(profile_for(&config, TabKind::Terminal, Some("work"), false), Ok(2));
        let refusal = profile_for(&config, TabKind::Agent, Some("shell"), false).unwrap_err();
        assert_eq!(refusal, LaunchRefusal::KindMismatch { profile: "Shell".into(), kind: ProfileKind::Terminal });
        assert_eq!(refusal.to_string(), "\"Shell\" is a terminal profile: open it with brindle terminal Shell");
        let refusal = profile_for(&config, TabKind::Terminal, Some("Other"), false).unwrap_err();
        assert_eq!(refusal.to_string(), "\"Other\" is an agent profile: open it with brindle agent Other");
    }

    /// With no name: the default profile when it is of the kind, else the
    /// first profile of the kind in config order.
    #[test]
    fn no_name_is_the_default_profile_of_the_kind() {
        let config = both_kinds("Shell");
        assert_eq!(profile_for(&config, TabKind::Terminal, None, false), Ok(0), "the default is a terminal");
        assert_eq!(profile_for(&config, TabKind::Agent, None, false), Ok(1), "the first agent profile");
        let config = both_kinds("Other");
        assert_eq!(profile_for(&config, TabKind::Agent, None, false), Ok(3), "the default is an agent");
        assert_eq!(profile_for(&config, TabKind::Terminal, None, false), Ok(0), "the first terminal profile");
        let config = both_kinds("Work");
        assert_eq!(profile_for(&config, TabKind::Terminal, None, false), Ok(2));
        assert_eq!(profile_for(&config, TabKind::Agent, None, false), Ok(1));
    }

    /// An unknown name is refused under both subcommands, listing every
    /// profile, with no fallback to a default of the kind.
    #[test]
    fn an_unknown_name_is_refused_under_either_subcommand() {
        let config = both_kinds("Shell");
        for kind in [TabKind::Terminal, TabKind::Agent] {
            let refusal = profile_for(&config, kind, Some("agnt"), false).unwrap_err();
            assert_eq!(refusal.to_string(), "no profile is named \"agnt\" (the profiles are: Shell, Fake, Work, Other)");
            let defaults = Config::parse("").unwrap().config;
            let refusal = profile_for(&defaults, kind, Some("agnt"), true).unwrap_err();
            assert_eq!(
                refusal.to_string(),
                "no profile is named \"agnt\" (the config has an error, so Brindle is using the default config, \
                 whose profiles are: Shell)",
                "{kind:?}"
            );
        }
    }

    #[test]
    fn no_profile_of_the_kind_is_refused() {
        let refusal = profile_for(&shell_and_work(), TabKind::Agent, None, false).unwrap_err();
        assert_eq!(
            refusal,
            LaunchRefusal::NoProfileOfKind {
                kind: ProfileKind::Agent,
                known: vec!["Shell".into(), "Work".into()],
                config_error: false
            }
        );
        assert_eq!(
            refusal.to_string(),
            "the config has no agent profile (add one with type = \"agent\"; the profiles are: Shell, Work)"
        );
        let defaults = Config::parse("").unwrap().config;
        assert_eq!(
            profile_for(&defaults, TabKind::Agent, None, true).unwrap_err().to_string(),
            "the config has no agent profile (add one with type = \"agent\"; the config has an error, so Brindle \
             is using the default config, whose profiles are: Shell)"
        );
        let agents_only =
            Config::parse("[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n").unwrap().config;
        assert_eq!(
            profile_for(&agents_only, TabKind::Terminal, None, false).unwrap_err().to_string(),
            "the config has no terminal profile (add one with no type, or type = \"terminal\"; \
             the profiles are: Fake)"
        );
    }

    #[test]
    fn a_missing_index_and_a_missing_restored_profile_are_worded() {
        assert_eq!(no_such_profile_text(4, 1), "There is no profile 5: the config has 1 profile.\r\n");
        assert_eq!(no_such_profile_text(4, 3), "There is no profile 5: the config has 3 profiles.\r\n");
        assert_eq!(missing_profile_text("Work", "Shell"), "this tab's profile \"Work\" is gone from the config; using Shell");
    }

    /// An editor command as `editor_command` makes one, without reading the
    /// environment.
    #[cfg(any(target_os = "linux", windows))]
    fn editor() -> (String, Vec<String>) {
        ("/bin/sh".into(), vec!["-c".into(), "vi '/home/me/.config/brindle/config.toml'".into()])
    }

    /// The profile of the config editor's tab under `config`, once checked
    /// that the tab runs here and asks this machine's server for the editor
    /// itself. A remote endpoint's request (`SpawnRequest::remote`) would
    /// name the endpoint in its `doing` and keep the profile's directory
    /// unchecked.
    #[cfg(any(target_os = "linux", windows))]
    fn editor_tab(config: &Config) -> usize {
        let (request, host) = config_editor_launch(config, editor());
        assert_eq!(host, Host::Local);
        assert_eq!(request.with, LaunchWith::Command(editor().0, editor().1));
        assert_eq!(request.cwd, None);
        let profile = &config.profiles[request.profile];
        let (spawn, doing) = crate::terminal::spawn_request(profile, &host, Some(editor()), None, config, None);
        // Nothing is here: what the thread that starts the session finds.
        let spawn = crate::terminal::with_checked_dir(spawn, false, None);
        let (program, args) = editor();
        assert_eq!((spawn.command, spawn.args), (Some(program), args));
        assert_eq!(doing, "start \"/bin/sh\"");
        assert_eq!(spawn.cwd, None, "no such directory on this machine");
        request.profile
    }

    /// 4.2: a local default profile is the editor tab's.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn the_config_editor_takes_a_local_default_profile() {
        let config = config_with(
            vec![profile_on("Away", Some("A8")), profile_on("Shell", None), profile_on("Work", None)],
            "Work",
        );
        assert_eq!(editor_tab(&config), 2);
    }

    /// 4.2: the spec's scenario. The default profile targets `A8`, so the
    /// tab takes the first local profile, and nothing starts on `A8`.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn the_config_editor_runs_here_under_the_first_local_profile_when_the_default_is_remote() {
        let config = config_with(
            vec![
                profile_on("Away", Some("A8")),
                profile_on("Box", Some("B9")),
                profile_on("Shell", None),
                profile_on("Work", None),
            ],
            "Away",
        );
        assert_eq!(editor_tab(&config), 2);
    }

    /// 4.2: with no local profile, the tab keeps the default profile's
    /// settings but still runs here.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn the_config_editor_runs_here_under_the_default_when_no_profile_is_local() {
        let config = config_with(vec![profile_on("A8", Some("A8")), profile_on("Away", Some("B9"))], "Away");
        assert_eq!(editor_tab(&config), 1);
    }

    /// 5.3: the sessions palette lists this machine first, then the
    /// `Hosts` endpoints in their order, each with its state.
    #[test]
    fn palette_endpoints_list_this_machine_first_then_the_hosts_in_order() {
        assert_eq!(palette_endpoints(Vec::new()), [(Host::Local, HostState::Connected)]);
        let states = vec![
            (ssh_host("B9"), HostState::Connecting),
            (ssh_host("A8"), HostState::Offline("refused".into())),
            (ssh_host("C7"), HostState::Connected),
        ];
        assert_eq!(
            palette_endpoints(states.clone()),
            [
                (Host::Local, HostState::Connected),
                (ssh_host("B9"), HostState::Connecting),
                (ssh_host("A8"), HostState::Offline("refused".into())),
                (ssh_host("C7"), HostState::Connected),
            ]
        );
        // This machine is never listed twice.
        let mut again = states;
        again.insert(0, (Host::Local, HostState::Connected));
        assert_eq!(palette_endpoints(again).iter().filter(|(host, _)| host.is_local()).count(), 1);
    }

    /// 5.3: what the palette lists for an endpoint, from its state and what
    /// asking it gave, without the I/O.
    #[test]
    fn listing_from_decides_what_the_palette_lists() {
        let (a8, session) = (ssh_host("A8"), |id, attached| SessionInfo { session: id, attached, ..Default::default() });
        let sessions = || Ok(vec![session(1, false), session(2, true), session(3, false)]);
        let kept = |listing: Listing| match listing {
            Listing::Sessions(sessions) => sessions.iter().map(|s| s.session).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };

        // Attached sessions are left out, on this machine and elsewhere.
        assert_eq!(kept(listing_from(&Host::Local, &HostState::Connected, sessions())), [1, 3]);
        assert_eq!(kept(listing_from(&a8, &HostState::Connected, sessions())), [1, 3]);

        // A connecting or offline endpoint says so, whatever was asked.
        assert!(!asks(&a8, &HostState::Connecting) && !asks(&a8, &HostState::Offline("refused".into())));
        assert!(asks(&a8, &HostState::Connected) && asks(&Host::Local, &HostState::Connected));
        assert_eq!(listing_from(&a8, &HostState::Connecting, sessions()), Listing::Connecting);
        assert_eq!(
            listing_from(&a8, &HostState::Offline("refused".into()), Ok(Vec::new())),
            Listing::Offline("refused".into())
        );
    }

    /// This machine's server isn't offline when it can't be listed: its
    /// row says it couldn't be listed, and why.
    #[test]
    fn this_machines_failure_is_unlisted() {
        let why = "connecting to the terminal server: brindle-remote is missing";
        assert_eq!(listing_from(&Host::Local, &HostState::Connected, Err(why.into())), Listing::Unlisted(why.into()));
    }

    /// A remote endpoint that can't be listed is offline, the text naming
    /// what failed on which endpoint.
    #[test]
    fn a_remote_failure_is_offline() {
        assert_eq!(
            listing_from(&ssh_host("A8"), &HostState::Connected, Err("the connection to A8 ended".into())),
            Listing::Offline("listing sessions on A8: the connection to A8 ended".into())
        );
    }

    /// 6.2: a tab stays on the host it was made on. Once its profile names
    /// another remote, a reload gives the tab the moved profile, but a
    /// split (the profile on the tab's host) still starts on the old host,
    /// and the tab's directories mean nothing to a new tab of the profile.
    /// A remote edited under its name is the same endpoint: the keys it is
    /// reached with are not part of it.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_tab_keeps_its_host_when_its_profile_moves() {
        let before = Profile {
            name: "logs".into(),
            command: Some("htop".into()),
            remote: Some(crate::config::RemoteRef::Named("old-host".into())),
            ..Default::default()
        };
        let config_before = config_with(vec![before.clone()], "logs");
        let tab_host = Host::of(&config_before, &before).unwrap();
        assert_eq!(tab_host, ssh_host("old-host"));
        let moved = Profile { remote: Some(crate::config::RemoteRef::Named("new-host".into())), ..before.clone() };
        let config = config_with(vec![moved.clone()], "logs");

        let reloaded = followed_profile(&before, &[], &config).expect("the profile is still there");
        assert_eq!(reloaded.remote, moved.remote);
        let split = |profile: &Profile, host: &Host| {
            let cwd = Some(crate::start_dir::Requested::path("/var/log/brindle-nowhere"));
            let (request, doing) = crate::terminal::spawn_request(profile, host, None, cwd, &config, None);
            // Nothing is here: what the thread that starts a session on
            // this machine finds. A remote host's directory isn't checked.
            let request = match host {
                Host::Local => crate::terminal::with_checked_dir(request, false, None),
                Host::Remote { .. } => request,
            };
            (request, doing)
        };
        let (request, doing) = split(&reloaded, &tab_host);
        assert_eq!(doing, "start \"htop\" on old-host");
        assert_eq!(request.cwd.as_deref(), Some("/var/log/brindle-nowhere"), "the old host's directory, unchecked");
        let new_host = Host::of(&config, &reloaded).unwrap();
        assert!(same_endpoint(&tab_host, &Host::of(&config_before, &before).unwrap()));
        assert!(!same_endpoint(&tab_host, &new_host));

        // A local tab whose profile now names a remote still splits here.
        let (request, doing) = split(&reloaded, &Host::Local);
        assert_eq!(doing, "start \"htop\"");
        assert_eq!(request.cwd, None, "no such directory on this machine");
        assert!(!same_endpoint(&Host::Local, &new_host));

        // The remote `old-host` edited to reach another machine stays the
        // tab's endpoint: its directories carry over.
        let mut edited = config_before.clone();
        edited.remotes.values_mut().for_each(|remote| *remote = crate::config::Remote::new(ssh_target("elsewhere")));
        let now = Host::of(&edited, &before).unwrap();
        assert!(same_endpoint(&tab_host, &now));
        assert_eq!(now.target(), Some(&ssh_target("elsewhere")), "the keys are the current ones");

        // A profile the config dropped leaves the zone its own.
        assert!(followed_profile(&before, &[], &Config::default()).is_none());
        // A rename in the dialog: the zone follows the new name.
        let renames = [("logs".to_string(), "Logs on A8".to_string())];
        let mut renamed_config = config.clone();
        renamed_config.profiles[0].name = "Logs on A8".into();
        let followed = followed_profile(&before, &renames, &renamed_config).expect("the renamed profile");
        assert_eq!(followed.name, "Logs on A8");
        let kept = followed_profile(&before, &renames, &Config::default()).expect("the new name, kept");
        assert_eq!((kept.name.as_str(), kept.command.as_deref()), ("Logs on A8", Some("htop")));
    }

    /// `zones-mixed-tabs` decision 5: each zone of a tab looks as its own
    /// profile says, through the settings dialog's previews too; a tab's
    /// face takes the theme it is given (the active zone's).
    #[test]
    fn each_zone_looks_as_its_own_profile_says() {
        let config = Config::parse(
            "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n\
             theme = \"brindle-light\"\nfont_size = 18.0\n",
        )
        .unwrap()
        .config;
        let (shell, fake) = (config.profile("Shell").unwrap().clone(), config.profile("Fake").unwrap().clone());
        let light = crate::theme::builtin_theme("brindle-light").unwrap();
        let none = Previews::default();
        assert_eq!(zone_look(&none, &config, &shell), (config.theme(None), None));
        assert_eq!(zone_look(&none, &config, &fake), (light.clone(), Some(18.0)));

        // A previewed global theme reaches only the zone that follows it,
        // and an edited profile's preview only that profile's zones.
        let solarized = crate::theme::builtin_theme("solarized-dark").unwrap();
        let edited = Profile { font_size: Some(20.0), ..fake.clone() };
        let previews = Previews { theme: Some(solarized.clone()), profile: Some(("Fake".into(), edited)) };
        assert_eq!(zone_look(&previews, &config, &shell), (solarized, None));
        assert_eq!(zone_look(&previews, &config, &fake), (light.clone(), Some(20.0)));

        assert_eq!(face_colors(Some(&light)), (light.background.hsla(), light.foreground.hsla()));
        let default = Theme::default();
        assert_eq!(face_colors(None), (default.background.hsla(), default.foreground.hsla()));
    }

    /// The spec's drag scenario: the first tab dropped on the third lands in
    /// the third place; one dropped from the right lands before its target;
    /// a drop on itself or out of range moves nothing.
    #[test]
    fn reorder_puts_the_moved_item_in_the_targets_place() {
        let mut items = vec!['a', 'b', 'c', 'd'];
        assert!(reorder(&mut items, 0, 2));
        assert_eq!(items, ['b', 'c', 'a', 'd']);
        assert!(reorder(&mut items, 3, 1));
        assert_eq!(items, ['b', 'd', 'c', 'a']);
        assert!(!reorder(&mut items, 2, 2));
        assert!(!reorder(&mut items, 4, 0));
        assert!(!reorder(&mut items, 0, 4));
        assert_eq!(items, ['b', 'd', 'c', 'a']);
    }

    /// Enter and escape alone leave the strip; the list's own keys, tab
    /// (the focus scope's) and modified keys don't.
    #[test]
    fn enter_and_escape_leave_the_strip() {
        let none = Modifiers::default();
        assert!(returns_from_strip("enter", none));
        assert!(returns_from_strip("escape", none));
        for key in ["left", "right", "home", "end", "pageup", "pagedown", "tab", "space", "a"] {
            assert!(!returns_from_strip(key, none), "{key}");
        }
        assert!(!returns_from_strip("enter", Modifiers::shift()));
        assert!(!returns_from_strip("escape", Modifiers::control()));
    }

    /// The keys `shortcut` shows for `action` in a local tab's terminal with
    /// the default keymap: the last binding that matches there and isn't
    /// shadowed, as gpui's `highest_precedence_binding_for_action_in` finds it.
    fn default_keys(keymap: &gpui::Keymap, action: &dyn Action) -> Option<SharedString> {
        let contexts: Vec<gpui::KeyContext> =
            ["Workspace", "ZoneTree", "Terminal"].iter().map(|c| gpui::KeyContext::parse(c).unwrap()).collect();
        keymap
            .bindings_for_action(action)
            .rev()
            .find(|binding| {
                let (found, _) = keymap.bindings_for_input(binding.keystrokes(), &contexts);
                found.first().is_some_and(|f| f.action().partial_eq(binding.action()))
            })
            .map(keys_text)
    }

    fn text(s: &Option<SharedString>) -> Option<&str> {
        s.as_ref().map(|s| s.as_ref())
    }

    /// The keys that open each of `count` profiles in the default bindings,
    /// as `Workspace::profile_rows` gathers them from the window's keymap.
    fn profile_shortcuts(count: usize) -> Vec<Option<SharedString>> {
        let keymap = gpui::Keymap::new(crate::actions::default_bindings());
        (0..count).map(|ix| default_keys(&keymap, &NewTabWithProfile(ix))).collect()
    }

    /// The picker's rows and the menu's items: names in configuration
    /// order, what each runs and ctrl-alt-N from the keymap.
    #[test]
    fn profile_rows_and_menu_items_match_the_picker() {
        let config = Config::parse(
            "[[profiles]]\nname = \"Shell\"\ncommand = \"bash\"\n\
             [[profiles]]\nname = \"htop\"\ncommand = \"htop\"\n[[profiles]]\nname = \"work\"\n",
        )
        .unwrap().config;
        let shortcuts = profile_shortcuts(config.profiles.len());
        let build = || profile_rows(&config.profiles, &shortcuts);
        let rows = build();
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_ref()).collect();
        assert_eq!(labels, ["Shell", "htop", "work"]);
        assert_eq!(text(&rows[0].detail), Some(config.profiles[0].description().as_str()));
        assert_eq!(text(&rows[1].detail), Some("htop"));
        assert_eq!(text(&rows[2].detail), Some("default shell"));
        let keys: Vec<Option<&str>> = rows.iter().map(|r| text(&r.shortcut)).collect();
        assert_eq!(keys, [Some("ctrl-alt-1"), Some("ctrl-alt-2"), Some("ctrl-alt-3")]);
        // A profile without a gathered shortcut is listed with no keys.
        let unbound = profile_rows(&config.profiles, &shortcuts[..1]);
        let keys: Vec<Option<&str>> = unbound.iter().map(|r| text(&r.shortcut)).collect();
        assert_eq!(keys, [Some("ctrl-alt-1"), None, None]);

        // One item per row, in the same order, with nothing between them,
        // each keyed so that the key of `MenuEvent::Selected` is found at
        // profile `ix`, and names profile `ix` in the config. A separator
        // and Settings follow the profiles.
        let entries = profile_menu_entries(build(), &config.profile_keys(), None);
        assert_eq!(entries.len(), rows.len() + 2);
        for (ix, (entry, row)) in entries.iter().zip(&rows).enumerate() {
            let item = entry.item().expect("a separator in the profile menu");
            assert_eq!(item.label, row.label);
            assert_eq!(item.description, row.detail);
            assert_eq!(item.shortcut, row.shortcut);
            assert!(!item.disabled);
            assert_eq!(entry_keyed(&entries, &item.key), Some(ix));
            let key = ProfileKey::parse(item.key.as_str()).expect("a profile key");
            assert_eq!(config.find_profile(&key), Some(ix));
        }
        // Two profiles of one name are still told apart.
        let twins = Config::parse("[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Shell\"\n").unwrap().config;
        let twins = profile_menu_entries(vec![rows[0].clone(), rows[0].clone()], &twins.profile_keys(), None);
        let keys: Vec<&ItemKey> = twins.iter().filter_map(MenuEntry::key).collect();
        assert_eq!(entry_keyed(&twins, keys[1]), Some(1));
        // A key the config no longer has is found by its place in the menu.
        let rows = vec![rows[0].clone(), rows[1].clone()];
        let unkeyed = profile_menu_entries(rows, &config.profile_keys()[..1], None);
        let keys: Vec<&str> = unkeyed.iter().filter_map(MenuEntry::key).map(ItemKey::as_str).collect();
        assert_eq!(keys, ["0:Shell", "1", "settings"]);
    }

    /// The menu ends with a separator and Settings, carrying the keys that
    /// open the dialog.
    #[test]
    fn the_profile_menu_ends_with_settings() {
        let config = Config::parse("[[profiles]]\nname = \"Shell\"\n").unwrap().config;
        let rows = profile_rows(&config.profiles, &profile_shortcuts(1));
        let entries = profile_menu_entries(rows, &config.profile_keys(), Some("ctrl-shift-,".into()));
        assert_eq!(entries.len(), 3);
        assert!(matches!(entries[1], MenuEntry::Separator));
        let item = entries[2].item().expect("Settings is an item");
        assert_eq!(item.label.as_ref(), "Settings");
        assert_eq!(text(&item.shortcut), Some("ctrl-shift-,"));
        assert!(!item.disabled);
        // With no profiles the menu is still the separator and Settings.
        let none = profile_menu_entries(Vec::new(), &[], None);
        assert_eq!(none.len(), 2);
        assert_eq!(text(&none[1].item().unwrap().shortcut), None);
    }

    /// No profile item can be keyed `settings`: a profile key holds a `:`
    /// and an index is digits.
    #[test]
    fn the_settings_key_is_never_a_profile_or_an_index() {
        assert_eq!(ProfileKey::parse(SETTINGS_ITEM_KEY), None);
        assert!(SETTINGS_ITEM_KEY.parse::<usize>().is_err());
        // Even a profile named "settings" is keyed `0:settings`.
        let config = Config::parse("[[profiles]]\nname = \"settings\"\n").unwrap().config;
        let rows = profile_rows(&config.profiles, &[]);
        let entries = profile_menu_entries(rows, &config.profile_keys(), None);
        let keys: Vec<&str> = entries.iter().filter_map(MenuEntry::key).map(ItemKey::as_str).collect();
        assert_eq!(keys, ["0:settings", "settings"]);
    }

    #[test]
    fn profile_menu_choice_decodes_profiles_and_settings() {
        let config = Config::parse("[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Shell\"\n").unwrap().config;
        let rows = profile_rows(&config.profiles, &[]);
        let entries = profile_menu_entries(rows.clone(), &config.profile_keys(), None);
        let choice = |key: &str| profile_menu_choice(&entries, &ItemKey::new(key.to_string()));
        let twin = |nth| Some(ProfileKey { name: "Shell".into(), nth });
        assert_eq!(choice("0:Shell"), Some(ProfileMenuChoice::Profile { key: twin(0), listed: 0 }));
        assert_eq!(choice("1:Shell"), Some(ProfileMenuChoice::Profile { key: twin(1), listed: 1 }));
        assert_eq!(choice("settings"), Some(ProfileMenuChoice::Settings));
        assert_eq!(choice("nothing"), None);
        // A row without a key is chosen by its index, and has no profile key.
        let unkeyed = profile_menu_entries(rows, &config.profile_keys()[..1], None);
        assert_eq!(
            profile_menu_choice(&unkeyed, &ItemKey::new("1")),
            Some(ProfileMenuChoice::Profile { key: None, listed: 1 })
        );
        assert_eq!(profile_menu_choice(&unkeyed, &ItemKey::new("settings")), Some(ProfileMenuChoice::Settings));
    }

    /// ctrl-alt-1 … ctrl-alt-9 are bound to the first nine profiles; a tenth
    /// and eleventh are listed with no keys.
    #[test]
    fn only_the_first_nine_profiles_have_keys() {
        let toml: String = (1..=11).map(|n| format!("[[profiles]]\nname = \"p{n}\"\ncommand = \"bash\"\n")).collect();
        let config = Config::parse(&toml).unwrap().config;
        let rows = profile_rows(&config.profiles, &profile_shortcuts(config.profiles.len()));
        let entries = profile_menu_entries(rows, &config.profile_keys(), None);
        assert_eq!(entries.len(), 13);
        for (ix, entry) in entries.iter().take(11).enumerate() {
            let item = entry.item().unwrap();
            assert_eq!(item.label.as_ref(), format!("p{}", ix + 1));
            let want = (ix < 9).then(|| format!("ctrl-alt-{}", ix + 1));
            assert_eq!(text(&item.shortcut), want.as_deref(), "profile {}", ix + 1);
        }
    }

    #[test]
    fn menus_dump_their_items_and_highlight() {
        let entries = vec![
            MenuItem::new("Shell").description("bash").shortcut("ctrl-alt-1").into(),
            MenuItem::new("Off").disabled(true).into(),
            MenuEntry::Separator,
            MenuItem::new("htop").into(),
        ];
        assert_eq!(
            describe_menu(&entries, None, None),
            "--- menu items=Shell|[Off]|-|htop highlighted=none\nShell  bash  [ctrl-alt-1]\nOff\nhtop\n"
        );
        assert!(describe_menu(&entries, Some(3), None).starts_with("--- menu items=Shell|[Off]|-|htop highlighted=3\n"));
        // A palette row's menu names its row.
        assert!(describe_menu(&entries, Some(0), Some(2)).starts_with("--- menu items=Shell|[Off]|-|htop highlighted=0 row=2\n"));
    }

    #[test]
    fn tab_spinner_and_motion_lines() {
        use mark::Mark;
        let marks = [Mark::Dot(State::Working), Mark::Spinner, Mark::None, Mark::Spinner];
        assert_eq!(describe_tab_spinners(marks), "--- spinner tab=2\n--- spinner tab=4\n");
        assert_eq!(describe_tab_spinners([Mark::Dot(State::Done)]), "");
        assert_eq!(describe_motion(true), "--- motion running\n");
        assert_eq!(describe_motion(false), "--- motion stopped\n");
    }

    /// The dump's `--- icon` line in each form (`themed-app-icon`).
    #[test]
    fn the_icon_line_names_the_kind_window_and_launchers() {
        use crate::icon::model::Skip;
        use crate::theme::{Color, IconColors};
        assert_eq!(
            describe_icon(&AppIcon::Shipped, WindowIconState::NotSet, &LauncherIcons::Skipped(Skip::NotInstalled)),
            "--- icon kind=shipped window=none launcher=skipped:not-installed\n"
        );
        let colors = IconColors {
            tile: [Color::hex(0x1a1b26), Color::hex(0x111219)],
            coat: [Color::hex(0xb5cbfa), Color::hex(0x7aa2f7), Color::hex(0x5069a0)],
        };
        assert_eq!(
            describe_icon(&AppIcon::Themed(colors), WindowIconState::Themed, &LauncherIcons::Updated),
            "--- icon kind=themed tile=#1a1b26,#111219 coat=#b5cbfa,#7aa2f7,#5069a0 window=themed launcher=updated\n"
        );
        for (shown, name) in [
            (WindowIconState::Exe, "exe"),
            (WindowIconState::Pending, "pending"),
            (WindowIconState::Failed, "failed"),
        ] {
            let line = describe_icon(&AppIcon::Shipped, shown, &LauncherIcons::Pending);
            assert_eq!(line, format!("--- icon kind=shipped window={name} launcher=pending\n"));
        }
        for (launcher, name) in [
            (LauncherIcons::Unchanged, "unchanged"),
            (LauncherIcons::Skipped(Skip::Elevated), "skipped:elevated"),
            (LauncherIcons::Skipped(Skip::NotInstance), "skipped:not-instance"),
            (LauncherIcons::Failed("x".into()), "failed"),
        ] {
            assert!(describe_icon(&AppIcon::Shipped, WindowIconState::Exe, &launcher).ends_with(&format!(" launcher={name}\n")));
        }
    }

    #[test]
    fn tab_badge_lines_name_the_tabs_with_a_badge() {
        use crate::terminal::context::{Contexts, parse};
        let mut contexts = Contexts::default();
        contexts.apply(parse(b"start=a;type=remote;targetuser=me;targethost=box").unwrap());
        let badge = contexts.notable();
        assert_eq!(describe_tab_badges([None, None]), "");
        assert_eq!(describe_tab_badges([None, badge.as_ref()]), "--- badge tab=2 kind=elsewhere label=\"me@box\" draw=text\n");
    }

    #[test]
    fn tab_progress_lines_name_the_tabs_with_a_bar() {
        use crate::terminal::progress::Percent;
        assert_eq!(describe_tab_progress([None, None]), "");
        assert_eq!(
            describe_tab_progress([None, Some(Progress::Normal(Percent::clamped(25))), Some(Progress::Indeterminate)]),
            "--- progress tab=2 state=normal percent=25\n--- progress tab=3 state=indeterminate\n"
        );
    }

    #[test]
    fn the_dump_prints_the_config_line_escaped_onto_one_line() {
        assert_eq!(describe_config(None), "");
        assert_eq!(
            describe_config(Some("Config: unknown theme \"x\"\nfont.size 200")),
            "--- config \"Config: unknown theme \\\"x\\\"\\nfont.size 200\"\n"
        );
    }

    #[test]
    fn the_dump_counts_the_stand_ins_prompts_only_for_the_stand_in() {
        assert_eq!(describe_secret_store(None), "");
        assert_eq!(describe_secret_store(Some(0)), "--- secret-store prompts=0\n");
    }

    /// The first line `--- menu` prints for the menu of tab `ix` of `count`,
    /// with the default keys.
    fn tab_menu_line(ix: usize, count: usize) -> String {
        let keymap = gpui::Keymap::new(default_bindings());
        let rows = tab_menu_rows(ix, count, true);
        let shortcuts: Vec<Option<SharedString>> =
            rows.iter().map(|row| row.action().and_then(|action| tab_keys(&keymap, action))).collect();
        let menu = ActionMenu::new(rows, &shortcuts);
        describe_menu(&menu.entries, None, None)
    }

    /// A zone's menu is drawn in the set its request carries (an agent
    /// zone's scope, or none for a terminal zone), a tab's menu always in
    /// the window's.
    #[test]
    fn a_zone_menu_takes_its_requests_set_and_a_tab_menu_the_windows() {
        let set = brindle_ui::Tokens::neutral_dark();
        assert_eq!(menu_tokens(MenuFor::Zone, Some(set)), Some(set));
        assert_eq!(menu_tokens(MenuFor::Zone, None), None);
        assert_eq!(menu_tokens(MenuFor::Tab(TabId(1)), Some(set)), None);
        assert_eq!(menu_tokens(MenuFor::Tab(TabId(1)), None), None);
    }

    /// Each tab menu row's action maps to the item that acts on the menu's
    /// tab; a zone menu's action to none, so it is dispatched.
    #[test]
    fn tab_menu_items_act_on_the_menus_tab() {
        let items: Vec<_> = tab_menu_rows(1, 3, true)
            .iter()
            .filter_map(|row| match row {
                ActionRow::Item { action, .. } => Some(TabMenuItem::of(&**action)),
                ActionRow::Separator => None,
            })
            .collect();
        use TabMenuItem::*;
        assert_eq!(items, [Some(Rename), Some(MoveLeft), Some(MoveRight), Some(Close)]);
        assert_eq!(TabMenuItem::of(&crate::actions::SplitTerminalRight), None);
    }

    /// Moving a background tab from its menu keeps the active tab active,
    /// and moving the active one moves it with it; nothing moves past an end.
    /// (Once `reorder_keeping`'s test: the same cases, through the `Tabs`
    /// model's `shift` and `reorder`.)
    #[test]
    fn a_menu_move_keeps_the_active_tab() {
        let moved = |active: usize, from: usize, delta: isize| {
            let mut ids = vec![TabId(10), TabId(11), TabId(12)];
            let mut tabs = Tabs::default();
            tabs.pick(&ids, Pick::Tab(ids[active]));
            let shifted = tabs.shift(&ids, ids[from], Shift::Within(delta));
            let moved = shifted.is_some_and(|(from, to)| reorder(&mut ids, from, to));
            (ids.iter().map(|id| id.0).collect::<Vec<_>>(), moved.then(|| tabs.active_in(&ids)).flatten())
        };
        // The third tab moves left while the first is active.
        assert_eq!(moved(0, 2, -1), (vec![10, 12, 11], Some(0)));
        // The second moves left past the active first one.
        assert_eq!(moved(0, 1, -1), (vec![11, 10, 12], Some(1)));
        // The active tab itself moves right.
        assert_eq!(moved(1, 1, 1), (vec![10, 12, 11], Some(2)));
        // Past the end: nothing.
        assert_eq!(moved(0, 2, 1), (vec![10, 11, 12], None));
    }

    /// The strip's height: the 36px tab list under the 6px gap above it,
    /// which the e2e cases' `STRIP_HEIGHT` measures.
    #[test]
    fn the_strip_is_42_pixels_high() {
        assert_eq!(tab_bar_height(), 42.0);
    }

    /// The spec's tab menu: Move Tab Left disabled on the first tab, Move
    /// Tab Right on the last (both on a lone tab), and each item's default
    /// key. The menu of the third of four tabs has both moves enabled.
    #[test]
    fn tab_menu_items() {
        assert_eq!(
            tab_menu_line(0, 3),
            "--- menu items=Rename Tab|[Move Tab Left]|Move Tab Right|-|Close Tab highlighted=none\n\
             Rename Tab\nMove Tab Left  [ctrl-shift-pageup]\nMove Tab Right  [ctrl-shift-pagedown]\n\
             Close Tab  [ctrl-shift-w]\n"
        );
        assert!(tab_menu_line(2, 4).starts_with("--- menu items=Rename Tab|Move Tab Left|Move Tab Right|-|Close Tab "));
        assert!(tab_menu_line(2, 3).starts_with("--- menu items=Rename Tab|Move Tab Left|[Move Tab Right]|-|Close Tab "));
        assert!(tab_menu_line(0, 1).starts_with("--- menu items=Rename Tab|[Move Tab Left]|[Move Tab Right]|-|Close Tab "));
        let menu = ActionMenu::new(tab_menu_rows(0, 2, true), &[]);
        assert!(menu.action(0).is_some_and(|a| a.partial_eq(&RenameTab)));
        assert!(menu.action(1).is_none(), "Move Tab Left on the first tab runs nothing");
        assert!(menu.action(4).is_some_and(|a| a.partial_eq(&CloseTab)));
        // The settings tab's menu: Rename Tab disabled, the rest as any tab's.
        let settings = ActionMenu::new(tab_menu_rows(1, 3, false), &[]);
        assert!(settings.action(0).is_none(), "Rename Tab on the settings tab runs nothing");
        assert!(settings.action(1).is_some_and(|a| a.partial_eq(&MoveTabLeft)));
        assert!(settings.action(2).is_some_and(|a| a.partial_eq(&MoveTabRight)));
        assert!(settings.action(4).is_some_and(|a| a.partial_eq(&CloseTab)));
    }

    /// A tab menu's keys come from the keymap for the tab's own contexts,
    /// so a binding in the `Terminal` context (where user bindings go) shows,
    /// a binding only another context has doesn't, and a key that a later
    /// binding takes for something else isn't shown for the earlier one.
    #[test]
    fn tab_menu_keys_follow_the_tab_contexts() {
        let mut bindings = default_bindings();
        bindings.push(gpui::KeyBinding::new("f2", RenameTab, Some("Terminal")));
        bindings.push(gpui::KeyBinding::new("f3", MoveTabRight, Some("SettingsDialog")));
        bindings.push(gpui::KeyBinding::new("ctrl-shift-w", NewTab, Some("Terminal")));
        let keymap = gpui::Keymap::new(bindings);
        assert_eq!(tab_keys(&keymap, &RenameTab), Some("f2".into()));
        assert_eq!(tab_keys(&keymap, &MoveTabRight), Some("ctrl-shift-pagedown".into()));
        assert_eq!(tab_keys(&keymap, &CloseTab), None);
        assert_eq!(tab_keys(&keymap, &MoveTabLeft), Some("ctrl-shift-pageup".into()));
    }

    #[test]
    fn resize_edges() {
        let s = size(px(800.0), px(600.0));
        let i = px(6.0);
        assert_eq!(resize_edge(point(px(2.0), px(2.0)), i, s), Some(ResizeEdge::TopLeft));
        assert_eq!(resize_edge(point(px(400.0), px(598.0)), i, s), Some(ResizeEdge::Bottom));
        assert_eq!(resize_edge(point(px(799.0), px(300.0)), i, s), Some(ResizeEdge::Right));
        assert_eq!(resize_edge(point(px(400.0), px(300.0)), i, s), None);
    }

    #[test]
    fn recorded_sizes() {
        let known = size(px(1000.0), px(660.0));
        // Before and after the window manager adds the inset.
        assert_eq!(recorded_size(known, known, size(px(988.0), px(648.0))), known);
        assert_eq!(recorded_size(known, size(px(1012.0), px(672.0)), known), known);
        // Resized by the user.
        let inner = size(px(1188.0), px(748.0));
        assert_eq!(recorded_size(known, size(px(1200.0), px(760.0)), inner), inner);
    }

    #[test]
    fn the_forget_notice_says_whether_there_was_anything_to_forget() {
        assert_eq!(
            forgot_options_notice("Claude", true),
            "Claude's remembered options were forgotten; new conversations start with its options"
        );
        assert_eq!(forgot_options_notice("Claude", false), "Claude has no remembered options");
    }

    #[test]
    fn renamed_profiles_match_ignoring_case() {
        let renames = vec![("Work".to_string(), "Job".to_string())];
        assert_eq!(renamed("Work", &renames), Some("Job"));
        assert_eq!(renamed("work", &renames), Some("Job"));
        assert_eq!(renamed("Shell", &renames), None);
        assert_eq!(renamed("Work", &[]), None);
    }

    #[test]
    fn title_refresh_automatic_manual_and_clear() {
        let mut displayed = SharedString::default();
        let mut manual = None;

        // No manual title: the automatic one.
        assert!(refresh_displayed_title(&mut displayed, manual.as_deref(), "Shell"));
        assert_eq!(displayed.as_ref(), "Shell");
        assert!(!refresh_displayed_title(&mut displayed, manual.as_deref(), "Shell"));
        assert!(refresh_displayed_title(&mut displayed, manual.as_deref(), "htop"));
        assert_eq!(displayed.as_ref(), "htop");

        // A manual title is trimmed and wins over every automatic change.
        manual = parse_manual_title("  prod logs  ");
        assert_eq!(manual.as_deref(), Some("prod logs"));
        assert!(refresh_displayed_title(&mut displayed, manual.as_deref(), "htop"));
        assert_eq!(displayed.as_ref(), "prod logs");
        assert!(!refresh_displayed_title(&mut displayed, manual.as_deref(), "python"));
        assert_eq!(displayed.as_ref(), "prod logs");

        // Clearing it with blank input brings back the automatic title.
        manual = parse_manual_title("   \t ");
        assert_eq!(manual, None);
        assert!(refresh_displayed_title(&mut displayed, manual.as_deref(), "bash"));
        assert_eq!(displayed.as_ref(), "bash");
    }

    #[gpui::test]
    fn notify_outcomes_activate_matching_tabs_and_route_reports(cx: &mut gpui::TestAppContext) {
        let events = cx.update(|cx| {
            brindle_ui::init(cx);
            cx.bind_keys(crate::actions::default_bindings());
            Settings::set_ui_theme(&Theme::default(), cx);
            cx.set_global(Settings::new(
                shell_and_work(),
                crate::config::ConfigReport::default(),
                Vec::new(),
                Settings::unused_config_path(),
            ));
            notify::Notifier::init_for_test(cx)
        });

        let (workspace, cx) = cx.add_window_view(|window, cx| {
            Workspace::new(
                Launch::Attach { session: 1, target: Box::new(Err("first".into())) },
                "test".into(),
                Starts::Server,
                window,
                cx,
            )
        });
        cx.run_until_parked();

        let (this_window, tab1_id, tab2_id, t1_id, t2_id) = workspace.update_in(cx, |ws, window, cx| {
            ws.launch_attach(2, Err("second".into()), window, cx);
            assert_eq!(ws.tabs.len(), 2);
            ws.tabs[0].bell = true;
            let tab1_id = ws.tabs[0].id;
            let tab2_id = ws.tabs[1].id;
            assert_eq!(ws.strip.active(), Some(tab2_id));
            let t1_id = ws.tabs[0].zones().unwrap().read(cx).terminals(cx)[0].entity_id();
            let t2_id = ws.tabs[1].zones().unwrap().read(cx).terminals(cx)[0].entity_id();
            assert!(ws.terminal_by_id(t1_id, cx).is_some());
            assert!(ws.terminal_by_id(t2_id, cx).is_some());
            assert!(ws.terminal_by_id(gpui::EntityId::from(999_999u64), cx).is_none());
            (window.window_handle().window_id(), tab1_id, tab2_id, t1_id, t2_id)
        });
        cx.run_until_parked();

        let other_window = gpui::WindowId::from(this_window.as_u64() + 100);
        // Outcome for another window does not switch tabs or clear bell.
        cx.update(|_, cx| {
            events.update(cx, |_, cx| {
                cx.emit(notify::Outcome::Show { window: other_window, tab: tab1_id, token: None });
            });
        });
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.strip.active(), Some(tab2_id));
            assert!(ws.tabs[0].bell);
        });

        // Unknown tab id in this window is a no-op.
        cx.update(|_, cx| {
            events.update(cx, |_, cx| {
                cx.emit(notify::Outcome::Show { window: this_window, tab: TabId(999_999), token: None });
            });
        });
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.strip.active(), Some(tab2_id));
            assert!(ws.tabs[0].bell);
        });

        // Matching window + tab activates the tab and clears its bell.
        cx.update(|_, cx| {
            events.update(cx, |_, cx| {
                cx.emit(notify::Outcome::Show { window: this_window, tab: tab1_id, token: None });
            });
        });
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.strip.active(), Some(tab1_id));
            assert!(!ws.tabs[0].bell);
        });

        // A report reaches its terminal only in its own window; one for a
        // closed terminal or another window writes nothing anywhere.
        cx.update(|_, cx| {
            events.update(cx, |_, cx| {
                cx.emit(notify::Outcome::Report { window: this_window, source: t1_id, text: "\x1b]99;i=1;\x1b\\".into() });
                cx.emit(notify::Outcome::Report {
                    window: this_window,
                    source: gpui::EntityId::from(999_999u64),
                    text: "\x1b]99;i=2;\x1b\\".into(),
                });
                cx.emit(notify::Outcome::Report {
                    window: other_window,
                    source: t2_id,
                    text: "\x1b]99;i=3;\x1b\\".into(),
                });
            });
        });
        cx.run_until_parked();
        workspace.read_with(cx, |ws, cx| {
            let t1 = ws.terminal_by_id(t1_id, cx).expect("tab 1's terminal");
            let t2 = ws.terminal_by_id(t2_id, cx).expect("tab 2's terminal");
            assert_eq!(t1.read(cx).written(), b"\x1b]99;i=1;\x1b\\".to_vec());
            assert_eq!(t2.read(cx).written(), Vec::<u8>::new());
        });
    }
}
