//! A local tab's zones (the tree itself is `zone_tree.rs`'s) and their
//! native GPUI chrome.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use brindle_ui::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardColors, CardHeader, ContextMenuTarget as _, EdgeBar,
    HitTargetExt as _, Icon, Modality, Spinner, ThemeScope, Tokens, Tooltip, TooltipFor as _, hit_scope, modality,
    record_hit_target, shows_ring,
};
use crate::pointer_hook::HitName;
use brindle_ui::a11y::{Role, Semantic as _, Semantics};
use gpui::Orientation;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render,
    SharedString, Size, Styled, Subscription, Window, div, px, size,
};
use crate::actions::*;
use crate::agent::close::{BusyAgent, ClosePlan, Closing, close_plan};
use crate::agent::model::LoginZoneEnd;
use crate::agent::conversations::{ZoneAt, ZoneFacts, ZoneRun};
use crate::agent::{Agent, AgentAsk, AttachNotice, Fork, LoginZone, OptionRefused};
use crate::agent::spawn::OpenedBy;
use crate::agent::transcript::EntryId;
use crate::agent::view::{AgentView, ConfirmLink, RuleEditorAsk};
use brindle_ui::FocusStops as _;
use gpui::Focusable as _;
use crate::config::{Config, Profile, ProfileKey, ProfileKind, RemoteProblem};
use crate::ids::TabId;
use crate::server::Host;
use crate::settings::Settings;
use crate::start_dir::Requested;
use crate::links;
use crate::terminal::MIN_COLS;
use crate::terminal::context::{Badge, BadgeKind};
use crate::terminal::process::LOCAL_PATH_STYLE;
use crate::terminal::progress::{self, Progress};
use crate::terminal::status::State;
use crate::terminal::{Terminal, TerminalEvent};
use crate::zone_feed::ZoneEvent;
use crate::terminal_element::cell_metrics;
use crate::terminal_view::{GridLayout, LinkFailed, SendOutput, TerminalView};
use crate::theme::Theme;
use crate::mark::{Mark, mark};
use crate::terminal::cmdline::{program_title, terminal_automatic_title};
use crate::motion::{self, Motion};
pub use crate::zone_tree::{Direction, SplitAxis, SplitDir, ZoneId, ZoneTree, split_cwd, split_dir, split_host};

mod login;
mod starts;

pub use starts::{NewAgent, NewTerminal, Starts};
#[cfg(test)]
pub use starts::{Asked, TestStarts};

/// Height of a zone card's header bar, shown when a tab has 2+ zones, its
/// bottom line included (`brindle_ui::CARD_HEADER_HEIGHT`).
pub const ZONE_HEADER_HEIGHT: f32 = 28.0;
/// The gap between a tab's zone cards, and the margin round them; it
/// replaces the dividers, and the focus ring is drawn in it.
pub const ZONE_GAP: f32 = 6.0;

/// Whether a zone card of outer pixel size `zone_size` (its border, and its
/// header bar when `has_header` is true, included) can be split in half
/// along `axis` while fitting, in each resulting card, a minimum
/// [`MIN_COLS`] x 2 terminal grid with its padding, the card's border and a header bar, with
/// the [`ZONE_GAP`] between the two cards.
pub fn can_split_zone(
    zone_size: Size<Pixels>,
    has_header: bool,
    axis: SplitAxis,
    padding: Pixels,
    cell_width: Pixels,
    line_height: Pixels,
) -> bool {
    let border = f32::from(brindle_ui::CARD_BORDER) * 2.0;
    let min_term_w = f32::from(cell_width) * f32::from(MIN_COLS) + f32::from(padding) * 2.0;
    let min_term_h = f32::from(line_height) * 2.0 + f32::from(padding) * 2.0;
    let min_zone_w = min_term_w + border;
    // Every card of a split tab has a header, whether or not this one has
    // yet: its height is the card's either way.
    let min_zone_h = min_term_h + border + ZONE_HEADER_HEIGHT;

    let w = f32::from(zone_size.width);
    let h = f32::from(zone_size.height);
    let _ = has_header;

    match axis {
        SplitAxis::Horizontal => {
            let child_w = (w - ZONE_GAP) * 0.5;
            child_w >= min_zone_w && h >= min_zone_h
        }
        SplitAxis::Vertical => {
            let child_h = (h - ZONE_GAP) * 0.5;
            w >= min_zone_w && child_h >= min_zone_h
        }
    }
}

/// Which profile a split that asks for a kind runs (OpenSpec change
/// `zones-mixed-tabs`, decision 2), as the config has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitChoice {
    /// This profile.
    Run(ProfileKey),
    /// One of these, which a palette asks for, in the config's order.
    Ask(Vec<ProfileKey>),
    /// None: nothing is split.
    Refused(SplitRefusal),
}

/// Why a split runs no profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitRefusal {
    /// The config has no profile of the kind asked for.
    NoProfileOfKind(ProfileKind),
    /// The profile's remote can't be used: not defined, or an inline table.
    Remote(RemoteProblem),
}

impl SplitRefusal {
    /// What the window's notice line says.
    pub fn text(&self) -> String {
        match self {
            Self::NoProfileOfKind(ProfileKind::Terminal) => "no terminal profile to split with".to_string(),
            Self::NoProfileOfKind(ProfileKind::Agent) => "no agent profile to split with".to_string(),
            Self::Remote(problem) => format!("not split: {problem}"),
        }
    }
}

/// What a split starts beside the zone it splits: a zone of a kind, its
/// profile chosen by [`split_choice`], or a zone of the profile a palette
/// chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitWith {
    Kind(ProfileKind),
    Profile(ProfileKey),
}

/// Which profile a split asking for `want` runs, `zone` being the index in
/// `config` of the split zone's own profile (`None`: gone from the config):
/// the zone's own profile when it is of the kind; else the default profile
/// when it is; else the only profile of the kind; several: ask which, in
/// the config's order; none: refused.
pub fn split_choice(want: ProfileKind, zone: Option<usize>, config: &Config) -> SplitChoice {
    let of_kind = |ix: &usize| config.profiles.get(*ix).is_some_and(|p| p.kind() == want);
    let key = |ix: usize| config.profile_key(ix);
    if let Some(key) = zone.filter(of_kind).and_then(key) {
        return SplitChoice::Run(key);
    }
    if let Some(key) = Some(config.default_profile_index()).filter(of_kind).and_then(key) {
        return SplitChoice::Run(key);
    }
    let mut kind: Vec<ProfileKey> = (0..config.profiles.len()).filter(of_kind).filter_map(key).collect();
    match kind.len() {
        0 => SplitChoice::Refused(SplitRefusal::NoProfileOfKind(want)),
        1 => SplitChoice::Run(kind.remove(0)),
        _ => SplitChoice::Ask(kind),
    }
}

/// The profiles `Split … With Profile…` lists: every one, of either kind
/// and any host, the default first, then the others in the config's order.
pub fn split_profile_choices(config: &Config) -> Vec<ProfileKey> {
    let default = config.default_profile_index();
    std::iter::once(default)
        .chain((0..config.profiles.len()).filter(|&ix| ix != default))
        .filter_map(|ix| config.profile_key(ix))
        .collect()
}

/// What a zone header's menu enables its split items by: whether the zone
/// can be split along each axis (it isn't a terminal login's zone, and
/// [`can_split_zone`] for its current size), and whether the config has a
/// profile of each kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuSplits {
    pub right: bool,
    pub down: bool,
    pub terminal: bool,
    pub agent: bool,
}

/// A zone header's menu: the terminal, agent and choose-a-profile splits,
/// each right then down, a separator and Close Zone. A split item is
/// enabled only when the zone can be split along its axis and, for a
/// kind's items, when the config has a profile of that kind (the two that
/// ask take any); Close Zone always is.
pub fn zone_menu_rows(splits: MenuSplits) -> Vec<ActionRow> {
    let MenuSplits { right, down, terminal, agent } = splits;
    let any = terminal || agent;
    vec![
        ActionRow::item(SplitTerminalRight, right && terminal),
        ActionRow::item(SplitTerminalDown, down && terminal),
        ActionRow::item(SplitAgentRight, right && agent),
        ActionRow::item(SplitAgentDown, down && agent),
        ActionRow::item(SplitRightWithProfile, right && any),
        ActionRow::item(SplitDownWithProfile, down && any),
        ActionRow::Separator,
        ActionRow::item(CloseZone, true),
    ]
}

/// The split-right and split-down actions of a zone of `kind`, which its
/// header's buttons run and name in their tooltips: a zone splits as its
/// own kind.
pub fn split_actions(kind: ProfileKind) -> (Box<dyn Action>, Box<dyn Action>) {
    match kind {
        ProfileKind::Terminal => (Box::new(SplitTerminalRight), Box::new(SplitTerminalDown)),
        ProfileKind::Agent => (Box::new(SplitAgentRight), Box::new(SplitAgentDown)),
    }
}

/// A zone asks its tab's window for its menu: on a secondary press on its
/// header, or `OpenZoneMenu`. The zone has focus by then, so the items,
/// which run the zone actions, act on it.
#[derive(Clone)]
pub struct ZoneMenuRequest {
    pub rows: Vec<ActionRow>,
    /// Where the menu's corner goes, in window coordinates: the pointer, or
    /// below the header's start.
    pub at: Point<Pixels>,
    /// The secondary press that asked, whose release ends the gesture.
    pub press: Option<MouseDownEvent>,
    /// The token set the menu is drawn in: the zone's for an agent zone,
    /// which is drawn in a theme scope, `None` (the window's) for a
    /// terminal zone ([`ZoneTreeView::scope_of`]).
    pub tokens: Option<Tokens>,
}

/// A zone's close asks first (design.md decision 12): its agent is busy.
/// The tab's window opens the confirmation, and closes the zone
/// ([`ZoneTreeView::close_zone_by_id`]) once the user confirms.
#[derive(Clone, Debug)]
pub struct CloseZoneAsk {
    pub zone: ZoneId,
    pub busy: Vec<BusyAgent>,
}

/// What an agent zone's `/clear` and `/rename` ask of the window (OpenSpec
/// change `agents-clear-rename`), passed on from its [`AgentAsk`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConversationAsk {
    /// `/clear` while the agent is busy: the window asks first, and clears
    /// ([`ZoneTreeView::clear_zone`]) once the user confirms.
    ConfirmClear { zone: ZoneId, busy: Vec<BusyAgent> },
    /// `/rename TITLE`: the tab takes `title` as its manual title.
    Rename { zone: ZoneId, title: String },
    /// `/rename` alone: the window asks for the title, `initial` in the
    /// prompt.
    RenamePrompt { zone: ZoneId, initial: String },
    /// The conversation was cleared: the tab drops its manual title when
    /// `zone` is its active zone, and the notice line says where the
    /// earlier conversation is when the agent lists them (`listed`).
    Cleared { zone: ZoneId, listed: bool },
    /// Rewind on user entry `entry` (OpenSpec change
    /// `agents-air-session-management`, decision 10): the window asks
    /// first, and rewinds ([`ZoneTreeView::rewind_zone`]) once the user
    /// confirms.
    ConfirmRewind { zone: ZoneId, entry: EntryId },
    /// `agent_rewind` in `zone`: the window's rewind palette.
    RewindPalette { zone: ZoneId },
    /// `agent_fork` in `zone`: the window's fork palette.
    ForkPalette { zone: ZoneId },
    /// `agent_stop_task` in `zone` (OpenSpec change
    /// `agents-air-background-work`): the window's palette of the tasks to
    /// stop.
    StopTaskPalette { zone: ZoneId },
    /// `agent_show_sent_file` in `zone` (OpenSpec change
    /// `agents-mcp-server`): the window's palette of the sent files that can
    /// be shown in their folder.
    SentPalette { zone: ZoneId },
    /// A fork from `zone` made a conversation (decision 5): the window asks
    /// where it opens.
    Forked { zone: ZoneId, fork: Fork },
    /// The config opened in an editor, from the `Rules` button's menu (OpenSpec
    /// change `agents-permission-rules`).
    OpenConfig,
}

/// What a `--- zone` line says of the zone besides its place: its kind,
/// its profile's name and the endpoint it runs on.
pub struct ZoneLine<'a> {
    pub kind: ProfileKind,
    pub profile: &'a str,
    pub host: &'a Host,
}

impl ZoneLine<'_> {
    /// ` kind=… profile="…"[ host="…"]` (OpenSpec change `zones-mixed-tabs`,
    /// decision 10), strings escaped onto the line.
    fn fields(&self) -> String {
        let kind = match self.kind {
            ProfileKind::Terminal => "terminal",
            ProfileKind::Agent => "agent",
        };
        let host = match self.host {
            Host::Local => String::new(),
            Host::Remote { target, .. } => {
                let scheme = match target {
                    crate::config::RemoteTarget::Ssh { .. } => "ssh",
                    crate::config::RemoteTarget::Container { engine, .. } => engine.as_str(),
                };
                format!(" host={:?}", format!("{scheme}:{}", self.host.name()))
            }
        };
        format!(" kind={kind} profile={:?}{host}", self.profile)
    }
}

/// Formats `--dump-screen-after` zone lines when a tab has 2 or more zones,
/// each with what `line` says of it, or returns an empty string for a
/// single-zone tab.
pub fn describe_zone_tree<'a>(tree: &ZoneTree, active: ZoneId, line: impl Fn(ZoneId) -> Option<ZoneLine<'a>>) -> String {
    let rects = tree.rects();
    if rects.len() < 2 {
        return String::new();
    }
    let mut out = format!("--- zones count={} active={}\n", rects.len(), active.0);
    for (id, r) in rects {
        let active_suffix = if id == active { " active" } else { "" };
        let fields = line(id).map(|line| line.fields()).unwrap_or_default();
        out.push_str(&format!(
            "--- zone id={} rect={},{},{},{}{}{}\n",
            id.0,
            fmt_unit(r.x),
            fmt_unit(r.y),
            fmt_unit(r.w),
            fmt_unit(r.h),
            fields,
            active_suffix,
        ));
    }
    out
}

/// How a context badge is drawn on a tab face or a zone header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeDraw {
    /// A warning icon, its label in the tooltip.
    Icon,
    /// The label as text.
    Text,
}

impl BadgeDraw {
    /// The user's call: "a warning icon, follow the theme's color, no name
    /// needed" for an elevation or privilege change; the other contexts
    /// (a host, a container, a VM) keep their name.
    pub fn of(kind: BadgeKind) -> Self {
        match kind {
            BadgeKind::Privileged => BadgeDraw::Icon,
            BadgeKind::Elsewhere => BadgeDraw::Text,
        }
    }

    fn name(self) -> &'static str {
        match self {
            BadgeDraw::Icon => "icon",
            BadgeDraw::Text => "text",
        }
    }
}

/// The `brindle-ui` badge a tab face or zone header shows for `badge`, in
/// `theme` (the face's or header's own, `Theme::badge_color`): a warning
/// icon whose tooltip names the target user ("Running as root"), or the
/// label ([`BadgeDraw::of`]).
pub fn ui_badge(badge: &Badge, theme: &Theme) -> brindle_ui::Badge {
    let color = theme.badge_color(badge.kind());
    match BadgeDraw::of(badge.kind()) {
        BadgeDraw::Icon => {
            brindle_ui::Badge::icon(Icon::TriangleAlert, color).tooltip(format!("Running as {}", badge.label()))
        }
        BadgeDraw::Text => brindle_ui::Badge::new(badge.label().to_owned(), color),
    }
}

/// A badge for the dump: `kind=… label="…" draw=icon|text`, the label kept
/// as data even when only an icon is drawn.
pub fn describe_badge(badge: &Badge) -> String {
    format!("{} draw={}", badge.describe(), BadgeDraw::of(badge.kind()).name())
}

/// Formats `--dump-screen-after` zone badge lines when a tab has 2 or more
/// zones (`--- badge zone=ID kind=… label="…" draw=…`, the active zone
/// first, then by id), one per zone whose header shows a badge, or returns
/// an empty string for a single-zone tab, which has no headers.
pub fn describe_zone_badges<'a>(zones: impl IntoIterator<Item = (ZoneId, Option<&'a Badge>)>, active: ZoneId) -> String {
    let mut zones: Vec<(ZoneId, Option<&Badge>)> = zones.into_iter().collect();
    if zones.len() < 2 {
        return String::new();
    }
    zones.sort_by_key(|(id, _)| (*id != active, id.0));
    zones
        .into_iter()
        .filter_map(|(id, badge)| Some(format!("--- badge zone={} {}\n", id.0, describe_badge(badge?))))
        .collect()
}

/// Formats `--dump-screen-after` zone progress lines when a tab has 2 or
/// more zones (`--- progress zone=ID state=…[ percent=N]`, the active zone
/// first, then by id), one per zone with progress, or returns an empty
/// string for a single-zone tab, whose tab line says the same.
pub fn describe_zone_progress(zones: impl IntoIterator<Item = (ZoneId, Option<Progress>)>, active: ZoneId) -> String {
    let mut zones: Vec<(ZoneId, Option<Progress>)> = zones.into_iter().collect();
    if zones.len() < 2 {
        return String::new();
    }
    zones.sort_by_key(|(id, _)| (*id != active, id.0));
    zones
        .into_iter()
        .filter_map(|(id, progress)| Some(format!("--- progress zone={} {}\n", id.0, progress?.describe())))
        .collect()
}

fn fmt_unit(v: f64) -> String {
    if v == 0.0 { "0".into() } else { format!("{v}") }
}

/// What a new zone shows, as its tab or a split starts it: a terminal, or
/// an agent session's entity, for which the tree makes the view.
pub enum ZoneStart {
    Terminal(Entity<Terminal>),
    Agent(Entity<Agent>),
}

/// The profile a zone runs, where, and how it is drawn: what a zone keeps
/// of its own (OpenSpec change `zones-mixed-tabs`, decision 1).
#[derive(Clone)]
pub struct ZoneSpec {
    /// As the config has it now; kept as last seen once it is deleted.
    pub profile: Profile,
    /// Where the zone's session runs. It never changes.
    pub host: Host,
    /// The profile's theme, or the preview of it.
    pub theme: Theme,
    pub font_size: Option<f32>,
}

impl ZoneSpec {
    /// `profile` on `host`, in the profile's theme and font size as
    /// `config` gives them.
    pub fn of(profile: Profile, host: Host, config: &Config) -> Self {
        let theme = config.profile_theme(&profile);
        let font_size = profile.font_size;
        Self { profile, host, theme, font_size }
    }
}

/// What a zone holds: a terminal, or an agent session's conversation
/// (`agent-zones`). Every question the tree and the window ask of a zone is
/// a method here, each an exhaustive `match` (`types R2`, design.md
/// decision 5).
pub enum ZoneContent {
    Terminal(Entity<TerminalView>),
    Agent(Entity<AgentView>),
}

impl ZoneContent {
    /// The zone's kind, which is what it shows: no other field says it.
    pub fn kind(&self) -> ProfileKind {
        match self {
            Self::Terminal(_) => ProfileKind::Terminal,
            Self::Agent(_) => ProfileKind::Agent,
        }
    }

    /// The terminal's view; `None` for an agent zone.
    pub fn terminal_view(&self) -> Option<&Entity<TerminalView>> {
        match self {
            Self::Terminal(view) => Some(view),
            Self::Agent(_) => None,
        }
    }

    /// The agent zone's view; `None` for a terminal zone.
    pub fn agent_view(&self) -> Option<&Entity<AgentView>> {
        match self {
            Self::Terminal(_) => None,
            Self::Agent(view) => Some(view),
        }
    }

    /// The terminal; `None` for an agent zone.
    pub fn terminal(&self, cx: &App) -> Option<Entity<Terminal>> {
        Some(self.terminal_view()?.read(cx).terminal.clone())
    }

    /// The handle focusing the zone focuses: the terminal's, or the agent
    /// zone's prompt input.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Terminal(view) => view.read(cx).focus_handle.clone(),
            Self::Agent(view) => view.read(cx).focus_handle(cx),
        }
    }

    /// Whether keyboard focus is in the zone: in the terminal, or on one of
    /// the agent zone's stops (its prompt, its buttons).
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        match self {
            Self::Terminal(view) => view.read(cx).focus_handle.contains_focused(window, cx),
            Self::Agent(view) => view.read(cx).stops(cx).iter().any(|stop| stop.contains_focused(window, cx)),
        }
    }

    /// Where a split of the zone, or a new tab following it, starts: the
    /// terminal's directory, or the one the agent session was started in.
    pub fn working_directory(&self, cx: &App) -> Option<PathBuf> {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.read(cx).working_directory(),
            Self::Agent(view) => view.read(cx).agent().read(cx).directory().cloned(),
        }
    }

    /// Whether session restore leaves the zone out: a terminal that only
    /// shows a message (a failed attach), or an agent zone whose session
    /// isn't open any more (ended, never started, lost or broken) or whose
    /// agent exited or was lost with its holder, though the server keeps
    /// that session for a continue ([`crate::agent::model::ChatModel::keeps_session`]).
    pub fn unrecorded(&self, cx: &App) -> bool {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.read(cx).shows_only_message(),
            Self::Agent(view) => !view.read(cx).agent().read(cx).model().keeps_session(),
        }
    }

    /// Whether the zone only shows a message and runs nothing, on any host:
    /// a refused launch or restore ([`Terminal::message`]). Such a zone's
    /// [`Zone::host`] is a stand-in, not where anything runs.
    pub fn is_message(&self, cx: &App) -> bool {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.read(cx).is_message(),
            Self::Agent(_) => false,
        }
    }

    /// The terminal server session (id and key) the zone shows.
    #[cfg(any(target_os = "linux", windows))]
    pub fn server_session(
        &self,
        cx: &App,
    ) -> Option<(brindle_remote_protocol::SessionId, Option<crate::server::SessionKey>)> {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.read(cx).server_session(),
            Self::Agent(view) => view.read(cx).agent().read(cx).server_session(),
        }
    }

    /// The zone's title: the terminal's automatic title in a tab of
    /// `profile_name`, or the agent's name, else the profile's.
    pub fn title(&self, profile_name: &str, cx: &App) -> SharedString {
        match self {
            Self::Terminal(view) => {
                let terminal = view.read(cx).terminal.read(cx);
                // The process name can cost a read of `/proc`: only when the
                // program set no title of its own. On Windows it is what the
                // title tick found off the UI thread.
                let process_name = match program_title(terminal.title(), LOCAL_PATH_STYLE) {
                    Some(_) => None,
                    None => terminal.foreground_process_name(),
                };
                terminal_automatic_title(terminal.title(), profile_name, LOCAL_PATH_STYLE, process_name).into()
            }
            Self::Agent(view) => view.read(cx).agent().read(cx).title().into(),
        }
    }

    /// The status the zone's dot shows, its progress and its context badge:
    /// a terminal's program status, or the agent zone's shown status with
    /// no progress or badge. `idle` shows no dot, as a program's `idle`
    /// record shows none.
    pub fn status(&self, cx: &App) -> (Option<State>, Option<Progress>, Option<Badge>) {
        match self {
            Self::Terminal(view) => {
                let terminal = view.read(cx).terminal.read(cx);
                (terminal.status().summary(), terminal.progress(), terminal.badge().cloned())
            }
            Self::Agent(view) => {
                let status = view.read(cx).agent().read(cx).status().filter(|&state| state != State::Idle);
                (status, None, None)
            }
        }
    }

    /// Takes the tab's profile's theme and font size, and an agent zone its
    /// name (a title that is the profile's follows a rename).
    pub fn set_profile(&self, name: &str, theme: Theme, font_size: Option<f32>, cx: &mut App) {
        match self {
            Self::Terminal(view) => view.update(cx, |view, cx| {
                view.font_size_override = font_size;
                view.terminal.update(cx, |t, _| t.theme = theme);
            }),
            Self::Agent(view) => {
                view.update(cx, |view, cx| view.set_profile(theme, font_size, cx));
                let agent = view.read(cx).agent().clone();
                agent.update(cx, |agent, cx| agent.set_profile_name(name, cx));
            }
        }
    }

    /// The user closed the zone: its program or agent session ends.
    pub fn close(&self, cx: &mut App) {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.clone().update(cx, |t, _| t.close()),
            Self::Agent(view) => view.read(cx).agent().clone().update(cx, |agent, _| agent.close()),
        }
    }

    /// Brindle is quitting: the session is left as the zone's kind says,
    /// a kept one detached with its tab's `layout`.
    pub fn quit_with(&self, layout: Option<serde_json::Value>, cx: &mut App) {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.clone().update(cx, |t, _| t.quit_with(layout)),
            Self::Agent(view) => view.read(cx).agent().clone().update(cx, |agent, _| agent.quit_with(layout)),
        }
    }

    /// Keeps the session's copy of its tab's layout current.
    pub fn set_layout(&self, layout: Option<serde_json::Value>, cx: &App) {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.read(cx).set_layout(layout),
            Self::Agent(view) => view.read(cx).agent().read(cx).set_layout(layout),
        }
    }

    /// A restore's note: a dim line in the terminal, or a notice row above
    /// the agent zone's conversation.
    pub fn note(&self, text: &str, cx: &mut App) {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.clone().update(cx, |t, cx| t.note(text, cx)),
            Self::Agent(view) => view.read(cx).agent().clone().update(cx, |agent, cx| agent.note(text, cx)),
        }
    }

    /// The agent zone's dump block as zone `zone` (design.md decision 15),
    /// with where its conversation is scrolled; `None` for a terminal.
    pub fn describe_agent(&self, zone: ZoneId, cx: &App) -> Option<String> {
        match self {
            Self::Terminal(_) => None,
            Self::Agent(view) => {
                let view = view.read(cx);
                let at_end = view.scroller().read(cx).follow() == brindle_ui::Follow::AtEnd;
                let agent = view.agent().read(cx);
                let now = crate::agent::view::wall_now();
                let dump = agent.model().describe(zone.0, at_end, &agent.offer(cx), &links::plan_here, now);
                Some(view.annotate_dump(&dump, cx))
            }
        }
    }

    /// What `--wait-for` matches: the terminal's screen, or the agent
    /// zone's dump lines without its id and scroll position.
    pub fn wait_text(&self, cx: &App) -> String {
        match self {
            Self::Terminal(view) => view.read(cx).terminal.read(cx).screen_text(),
            Self::Agent(view) => {
                let view = view.read(cx);
                let agent = view.agent().read(cx);
                let text = agent.model().wait_text(&agent.offer(cx), &links::plan_here, crate::agent::view::wall_now());
                view.annotate_dump(&text, cx)
            }
        }
    }

    /// Where the terminal's grid was last painted; `None` for an agent
    /// zone, whose size the tree estimates from its rectangle.
    fn grid(&self, cx: &App) -> Option<GridLayout> {
        match self {
            Self::Terminal(view) => view.read(cx).layout.get(),
            Self::Agent(_) => None,
        }
    }

    /// The element the zone's card holds.
    fn element(&self) -> AnyElement {
        match self {
            Self::Terminal(view) => view.clone().into_any_element(),
            Self::Agent(view) => view.clone().into_any_element(),
        }
    }
}

pub struct Zone {
    pub content: ZoneContent,
    /// The zone's profile, as the config has it now (by name; a rename in
    /// the settings dialog follows), else as last seen. Its kind is the
    /// content's whatever the profile's is now.
    pub profile: Profile,
    /// Where its session runs, whatever the profile targets now. It never
    /// changes.
    pub host: Host,
    /// Its profile's theme (or the preview of it), for its terminal or
    /// agent view and the card round it.
    pub theme: Theme,
    /// `theme`'s zone token set (`Theme::zone_tokens`), which an agent zone
    /// is drawn in, kept beside it so `render` derives nothing.
    zone_tokens: Tokens,
    pub font_size: Option<f32>,
    pub title: SharedString,
    pub status: Option<State>,
    /// Its terminal's progress, cached for its header's bar.
    pub progress: Option<Progress>,
    /// Its terminal's context badge, cached for its header and the tab's
    /// face; both refreshed on its terminal's `Status`.
    pub badge: Option<Badge>,
    pub last_focused: u64,
    /// The agent zone whose terminal login this zone runs (OpenSpec change
    /// `agents-login`, decision 9); `None` for every other zone. Such a
    /// zone is never recorded or left detached.
    pub login_for: Option<ZoneId>,
    _subscriptions: Vec<Subscription>,
}

impl Zone {
    /// The endpoint a split of this zone, or a conversation opened from it,
    /// keeps for the zone's own profile: where its session runs. `None`
    /// for a zone that only shows a message (a refused launch or restore),
    /// whose [`Zone::host`] is only a stand-in, so a profile fixed since is
    /// resolved afresh and never run here by default.
    pub fn inherited_host(&self, cx: &App) -> Option<&Host> {
        (!self.content.is_message(cx)).then_some(&self.host)
    }
}

/// The leaves session restore and a detached layout record: every one but
/// a terminal login's zone (`logins`), which a quit ends.
pub fn recorded_leaves(leaves: Vec<ZoneId>, logins: &[ZoneId]) -> Vec<ZoneId> {
    leaves.into_iter().filter(|id| !logins.contains(id)).collect()
}

/// A split of the active zone wants a profile chosen (OpenSpec change
/// `zones-mixed-tabs`, decision 2): the window asks which of `profiles` in
/// a palette, and splits `zone` along `axis` with the one chosen
/// ([`ZoneTreeView::split_zone`] with [`SplitWith::Profile`]).
#[derive(Clone, Debug)]
pub struct SplitAsk {
    pub zone: ZoneId,
    pub axis: SplitAxis,
    pub profiles: Vec<ProfileKey>,
}

/// A split of `zone` along `axis` into a new zone of `profile` on `host`
/// has no directory to start in, or its profile always asks (OpenSpec
/// changes `agents-directory-picker` decision 2, `profiles-ask-directory`
/// decision 3): the window asks in the directory palette, and splits with
/// the choice ([`ZoneTreeView::split_zone_with`]).
#[derive(Clone, Debug)]
pub struct DirectoryAsk {
    pub zone: ZoneId,
    pub axis: SplitAxis,
    pub profile: Profile,
    pub host: Host,
    /// The split zone's directory, when the new zone runs on its host: the
    /// palette's `active zone` row.
    pub active: Option<PathBuf>,
}

/// A split ran no profile, which the window's notice line says.
#[derive(Clone, Debug)]
pub struct SplitRefused(pub SplitRefusal);

/// Agent zone `zone` asks for the conversations palette on it (OpenSpec
/// change `agents-session-list`: its Conversations… button,
/// `agent_conversations`, or a `-r` launch now choosing).
#[derive(Clone, Copy, Debug)]
pub struct ConversationsAsk {
    pub zone: ZoneId,
}

/// Agent zone `zone` asks for the options palette on it (OpenSpec change
/// `agents-commands`, flag 7): every option, or option `option`'s choices.
#[derive(Clone, Debug)]
pub struct OptionsAsk {
    pub zone: ZoneId,
    pub option: Option<String>,
}

/// Agent zone `zone` asks for a path to attach (OpenSpec change
/// `agents-prompt-context`, Attach File…).
#[derive(Clone, Debug)]
pub struct AttachFileAsk {
    pub zone: ZoneId,
}

pub struct ZoneTreeView {
    tree: ZoneTree,
    zones: HashMap<ZoneId, Zone>,
    active: ZoneId,
    next_id: u64,
    focus_serial: u64,
    shutting_down: bool,
    focus_handle: FocusHandle,
    /// The zone whose bell or notification the tree passed on last, which
    /// the window's notification names ([`ZoneTreeView::notifying_profile`]).
    notifying: Option<ZoneId>,
    /// The tab strip's height in logical pixels, supplied by `Workspace`
    /// for estimating content bounds before a terminal's first paint.
    strip_height: f32,
    /// Where the tree and each zone's header were laid out in the last
    /// frame, in window coordinates, for placing a menu opened from a key.
    /// Recorded while the frame is drawn, so without a notify.
    laid_out: Rc<RefCell<LaidOut>>,
    /// How a split starts its new zone's session: the window's.
    starts: Starts,
}

/// See [`ZoneTreeView::laid_out`].
#[derive(Default)]
struct LaidOut {
    tree: Option<Bounds<Pixels>>,
    headers: HashMap<ZoneId, Bounds<Pixels>>,
}

impl EventEmitter<TerminalEvent> for ZoneTreeView {}
impl EventEmitter<ZoneMenuRequest> for ZoneTreeView {}
impl EventEmitter<CloseZoneAsk> for ZoneTreeView {}
impl EventEmitter<SplitAsk> for ZoneTreeView {}
impl EventEmitter<DirectoryAsk> for ZoneTreeView {}
impl EventEmitter<SplitRefused> for ZoneTreeView {}
impl EventEmitter<ConversationsAsk> for ZoneTreeView {}
impl EventEmitter<OptionsAsk> for ZoneTreeView {}
impl EventEmitter<AttachFileAsk> for ZoneTreeView {}
impl EventEmitter<SendOutput> for ZoneTreeView {}
/// An attachment an agent zone refused, passed on to the notice line.
impl EventEmitter<AttachNotice> for ZoneTreeView {}
/// A set an agent zone's server refused, passed on to the window's notice
/// line.
impl EventEmitter<OptionRefused> for ZoneTreeView {}
/// A zone's link wasn't opened, passed on to the window (whichever tab the
/// zone is in: an opener can fail after its tab went to the background).
impl EventEmitter<LinkFailed> for ZoneTreeView {}
/// An agent zone's link asks before it opens, passed on to the window.
impl EventEmitter<ConfirmLink> for ZoneTreeView {}
/// An agent zone's ask for the rule editor, passed on to the window.
impl EventEmitter<RuleEditorAsk> for ZoneTreeView {}
/// An agent zone's `/clear` and `/rename`, passed on to the window.
impl EventEmitter<ConversationAsk> for ZoneTreeView {}

impl ZoneTreeView {
    /// Creates a `ZoneTreeView` with a single initial zone, of `spec`, whose
    /// splits start their sessions through `starts`.
    pub fn new(spec: ZoneSpec, start: ZoneStart, starts: Starts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = ZoneId(1);
        let mut this = Self::empty(ZoneTree::new(id), id, 2, starts, cx);
        Self::unwant_on_release(cx);
        this.insert_zone(id, spec, start, window, cx);
        this
    }

    /// A tree of no zones yet, `tree` its shape.
    fn empty(tree: ZoneTree, active: ZoneId, next_id: u64, starts: Starts, cx: &mut Context<Self>) -> Self {
        Self {
            tree,
            zones: HashMap::new(),
            active,
            next_id,
            focus_serial: 0,
            shutting_down: false,
            focus_handle: cx.focus_handle(),
            notifying: None,
            strip_height: 0.0,
            laid_out: Rc::default(),
            starts,
        }
    }

    /// Records the tab strip's height for pre-paint split-size estimates.
    pub fn with_strip_height(mut self, height: f32) -> Self {
        self.strip_height = height;
        self
    }

    /// A closed tab can't keep the motion clock running.
    fn unwant_on_release(cx: &mut Context<Self>) {
        let id = cx.entity_id();
        cx.on_release(move |_, cx| Motion::want(id, false, cx)).detach();
    }

    /// Creates a `ZoneTreeView` from a restored split tree and the zones
    /// started for each leaf, each of its own profile on its own host; its
    /// splits start their sessions through `starts`.
    pub fn from_restored(
        tree: ZoneTree,
        zones: Vec<(ZoneId, ZoneSpec, ZoneStart)>,
        active: ZoneId,
        starts: Starts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let max_id = zones.iter().map(|(id, ..)| id.0).max().unwrap_or(1);
        let mut this = Self::empty(tree, active, max_id + 1, starts, cx);
        Self::unwant_on_release(cx);
        for (id, spec, start) in zones {
            this.insert_zone(id, spec, start, window, cx);
        }
        // Give the recorded active zone the highest focus serial.
        this.focus_serial += 1;
        if let Some(zone) = this.zones.get_mut(&active) {
            zone.last_focused = this.focus_serial;
        }
        this
    }

    /// Puts zone `id` in the tree's map, showing what `start` started, of
    /// `spec`'s profile, host, theme and font size, with the subscriptions
    /// its kind has.
    fn insert_zone(&mut self, id: ZoneId, spec: ZoneSpec, start: ZoneStart, window: &mut Window, cx: &mut Context<Self>) {
        let ZoneSpec { profile, host, theme, font_size } = spec;
        // A zone on this machine's server, opened, attached or restored:
        // the background indicator's process runs from now on.
        match &host {
            Host::Local => crate::tray::ensure_soon(Settings::get(cx).config.server.tray, cx),
            Host::Remote { .. } => {}
        }
        let zone_tokens = theme.zone_tokens();
        let zone_theme = theme.clone();
        let (content, initial_title, mut subscriptions) = match start {
            ZoneStart::Terminal(terminal) => {
                terminal.update(cx, |t, _| t.theme = theme);
                let view = cx.new(|cx| TerminalView::new(terminal.clone(), font_size, window, cx));
                let events = cx.subscribe_in(&terminal, window, move |this, _, event, window, cx| {
                    this.on_zone_terminal_event(id, event, window, cx);
                });
                let link_failed = cx.subscribe(&view, |_, _, failed: &LinkFailed, cx| cx.emit(failed.clone()));
                // Its last command's output, for an agent zone's prompt.
                let send = cx.subscribe(&view, |_, _, send: &SendOutput, cx| cx.emit(send.clone()));
                // Without the process name, which the next refresh reads.
                let title: SharedString = {
                    let t = terminal.read(cx);
                    terminal_automatic_title(t.title(), &profile.name, LOCAL_PATH_STYLE, None).into()
                };
                (ZoneContent::Terminal(view), title, vec![events, link_failed, send])
            }
            ZoneStart::Agent(agent) => {
                let view = cx.new(|cx| AgentView::new(agent.clone(), theme, font_size, window, cx));
                // The agent emits the terminals' status and title events,
                // never `Exited`: its zone stays until the user closes it.
                let events = cx.subscribe_in(&agent, window, move |this, _, event: &ZoneEvent, window, cx| {
                    let event = match event {
                        ZoneEvent::TitleChanged => TerminalEvent::TitleChanged,
                        ZoneEvent::Status(notice) => TerminalEvent::Status(notice.clone()),
                    };
                    this.on_zone_terminal_event(id, &event, window, cx);
                });
                // Its links, as a terminal's: a failure for the config line,
                // and a link that asks first for the window's confirmation.
                let link_failed = cx.subscribe(&view, |_, _, failed: &LinkFailed, cx| cx.emit(failed.clone()));
                let confirm_link = cx.subscribe(&view, |_, _, confirm: &ConfirmLink, cx| cx.emit(confirm.clone()));
                let rule_editor = cx.subscribe(&view, |_, _, ask: &RuleEditorAsk, cx| cx.emit(ask.clone()));
                // A terminal login's zone, beside this one.
                let login = cx.subscribe_in(&agent, window, move |this, _, event: &LoginZone, window, cx| {
                    this.on_login_zone(id, event, window, cx);
                });
                // Its conversations palette, which the window opens.
                // And its options palette (OpenSpec change `agents-commands`).
                // And `/exit`, which closes the zone as Close Zone does
                // (OpenSpec change `agents-exit-command`).
                let ask = cx.subscribe_in(&agent, window, move |this, _, ask: &AgentAsk, window, cx| match ask {
                    AgentAsk::Conversations => cx.emit(ConversationsAsk { zone: id }),
                    AgentAsk::Options { option } => cx.emit(OptionsAsk { zone: id, option: option.clone() }),
                    AgentAsk::AttachFile => cx.emit(AttachFileAsk { zone: id }),
                    AgentAsk::Close => this.request_close_zone(id, window, cx),
                    // `/clear` and `/rename` (OpenSpec change
                    // `agents-clear-rename`).
                    AgentAsk::ConfirmClear => this.request_clear_zone(id, cx),
                    AgentAsk::Rename(title) => cx.emit(ConversationAsk::Rename { zone: id, title: title.clone() }),
                    AgentAsk::RenamePrompt { initial } => {
                        cx.emit(ConversationAsk::RenamePrompt { zone: id, initial: initial.clone() })
                    }
                    AgentAsk::Cleared { listed } => cx.emit(ConversationAsk::Cleared { zone: id, listed: *listed }),
                    // Rewind and Fork (OpenSpec change
                    // `agents-air-session-management`).
                    AgentAsk::ConfirmRewind { entry } => cx.emit(ConversationAsk::ConfirmRewind { zone: id, entry: *entry }),
                    AgentAsk::RewindPalette => cx.emit(ConversationAsk::RewindPalette { zone: id }),
                    AgentAsk::ForkPalette => cx.emit(ConversationAsk::ForkPalette { zone: id }),
                    AgentAsk::StopTaskPalette => cx.emit(ConversationAsk::StopTaskPalette { zone: id }),
                    AgentAsk::SentPalette => cx.emit(ConversationAsk::SentPalette { zone: id }),
                    AgentAsk::Forked(fork) => cx.emit(ConversationAsk::Forked { zone: id, fork: fork.clone() }),
                    AgentAsk::OpenConfig => cx.emit(ConversationAsk::OpenConfig),
                });
                // A set the server refused, for the notice line.
                let refused = cx.subscribe(&agent, |_, _, refused: &OptionRefused, cx| cx.emit(refused.clone()));
                // An attachment the zone refused, for the notice line too.
                let attach = cx.subscribe(&agent, |_, _, refused: &AttachNotice, cx| cx.emit(refused.clone()));
                let title: SharedString = agent.read(cx).title().into();
                (ZoneContent::Agent(view), title, vec![events, link_failed, confirm_link, rule_editor, login, ask, refused, attach])
            }
        };
        let mut focused = vec![content.focus_handle(cx)];
        // An open sheet covers the agent zone from the press that makes it
        // the active one (`render_leaf`'s): its own focus does.
        focused.extend(content.agent_view().map(|view| view.read(cx).sheet_focus().clone()));
        for focus in &focused {
            subscriptions.push(cx.on_focus_in(focus, window, move |this, _, cx| this.on_zone_focused(id, cx)));
        }
        self.focus_serial += 1;
        let (status, progress, badge) = content.status(cx);
        let zone = Zone {
            content,
            profile,
            host,
            theme: zone_theme,
            zone_tokens,
            font_size,
            title: initial_title,
            status,
            progress,
            badge,
            last_focused: self.focus_serial,
            login_for: None,
            _subscriptions: subscriptions,
        };
        self.zones.insert(id, zone);
        self.refresh_zone_title(id, cx);
        self.refresh_motion(cx);
    }

    /// Zone `id`'s status mark (OpenSpec change `agents-zone-attention`,
    /// decision 3): an agent zone's `working` is a spinner.
    fn zone_mark(zone: &Zone) -> Mark {
        let agent = match zone.content {
            ZoneContent::Agent(_) => true,
            ZoneContent::Terminal(_) => false,
        };
        mark(zone.status, agent)
    }

    /// Whether one of the tab's working zones is an agent zone: what the
    /// tab's face needs to draw its `working` as a spinner.
    pub fn agent_working(&self) -> bool {
        self.zones.values().any(|zone| Self::zone_mark(zone).is_spinner())
    }

    /// Whether a zone header shows a spinner: the tab has 2+ zones and one
    /// is an agent working.
    fn header_spins(&self) -> bool {
        self.zones.len() >= 2 && self.agent_working()
    }

    /// Wants the motion clock while a header shows a spinner (decision 1).
    fn refresh_motion(&self, cx: &mut Context<Self>) {
        Motion::want(cx.entity_id(), self.header_spins(), cx);
    }

    /// The headers' spinner lines for `--dump-screen-after` (`--- spinner
    /// zone=ID`, the active zone first, then by id), none for a tab of one
    /// zone, which has no headers.
    pub fn describe_spinners(&self) -> String {
        if self.zones.len() < 2 {
            return String::new();
        }
        let mut ids: Vec<ZoneId> =
            self.zones.iter().filter(|(_, zone)| Self::zone_mark(zone).is_spinner()).map(|(id, _)| *id).collect();
        ids.sort_by_key(|id| (*id != self.active, id.0));
        ids.into_iter().map(|id| format!("--- spinner zone={}\n", id.0)).collect()
    }

    fn on_zone_focused(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        let Some(zone) = self.zones.get_mut(&id) else { return };
        self.focus_serial += 1;
        zone.last_focused = self.focus_serial;
        if self.active != id {
            self.active = id;
            cx.emit(TerminalEvent::TitleChanged);
            cx.notify();
        }
    }

    fn on_zone_terminal_event(
        &mut self,
        id: ZoneId,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shutting_down {
            return;
        }
        match event {
            TerminalEvent::Exited => {
                // A terminal login's program: its status first reaches
                // its agent zone.
                let code = self.zones.get(&id).and_then(|zone| zone.content.terminal(cx)).and_then(|t| t.read(cx).exit_code());
                self.end_login(id, LoginZoneEnd::Exited { code }, cx);
                self.close_zone_by_id(id, window, cx);
            }
            TerminalEvent::Bell | TerminalEvent::Notify(_) | TerminalEvent::Notify99(_) => {
                self.notifying = Some(id);
                cx.emit(event.clone());
            }
            TerminalEvent::Status(notice) => {
                if notice.is_some() {
                    self.notifying = Some(id);
                }
                if let Some(zone) = self.zones.get_mut(&id) {
                    (zone.status, zone.progress, zone.badge) = zone.content.status(cx);
                }
                self.refresh_motion(cx);
                cx.emit(event.clone());
                cx.notify();
            }
            TerminalEvent::TitleChanged => {
                let changed = self.refresh_zone_title(id, cx);
                if id == self.active {
                    cx.emit(TerminalEvent::TitleChanged);
                } else if changed {
                    cx.notify();
                }
            }
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.zones
            .get(&self.active)
            .map(|z| z.content.focus_handle(cx))
            .unwrap_or_else(|| self.focus_handle.clone())
    }

    /// The active zone's terminal view; `None` for an agent zone.
    pub fn active_terminal_view(&self) -> Option<Entity<TerminalView>> {
        self.zones.get(&self.active)?.content.terminal_view().cloned()
    }

    /// The active zone's terminal; `None` for an agent zone.
    pub fn active_terminal(&self, cx: &App) -> Option<Entity<Terminal>> {
        self.zones.get(&self.active)?.content.terminal(cx)
    }

    /// The active zone's content.
    pub fn active_content(&self) -> Option<&ZoneContent> {
        Some(&self.zones.get(&self.active)?.content)
    }

    /// The token set the active zone is drawn in: an agent zone's own
    /// theme's, the one its code blocks take their colours from.
    #[cfg(test)]
    pub(crate) fn active_scope(&self) -> Option<Tokens> {
        self.scope_of(self.active)
    }

    /// The active zone's agent dump block; `None` for a terminal zone.
    pub fn describe_active_agent(&self, cx: &App) -> Option<String> {
        self.active_content()?.describe_agent(self.active, cx)
    }

    pub fn active_id(&self) -> ZoneId {
        self.active
    }

    pub fn tree(&self) -> &ZoneTree {
        &self.tree
    }


    pub fn zone_working_directory(&self, id: ZoneId, cx: &App) -> Option<PathBuf> {
        self.zones.get(&id)?.content.working_directory(cx)
    }

    /// What session restore records for each zone (its directory and its
    /// session), for `session::record_zones`. A zone that only shows a
    /// message (an attach that failed), and an agent zone whose session
    /// isn't open, has no entry ([`ZoneContent::unrecorded`]).
    pub fn zone_records(&self, cx: &App) -> HashMap<ZoneId, crate::session::ZoneRecord> {
        let unrecorded = |id: &ZoneId| self.zones.get(id).is_some_and(|zone| zone.content.unrecorded(cx));
        recorded_leaves(self.tree.leaves(), &self.login_zones())
            .into_iter()
            .filter(|id| !unrecorded(id))
            .filter_map(|id| {
                let zone = self.zones.get(&id)?;
                let record = crate::session::ZoneRecord {
                    cwd: self.zone_working_directory(id, cx),
                    session: self.zone_server_session(id, cx),
                    profile: zone.profile.name.clone(),
                    // Where it runs, which its profile may no longer name.
                    remote: zone.host.remote_name().cloned(),
                };
                Some((id, record))
            })
            .collect()
    }

    /// The terminal server session zone `id` shows, for session restore.
    pub fn zone_server_session(&self, id: ZoneId, cx: &App) -> Option<crate::session::ServerSession> {
        #[cfg(any(target_os = "linux", windows))]
        {
            let zone = self.zones.get(&id)?;
            let (id, key) = zone.content.server_session(cx)?;
            // The state file's form: an empty key for none.
            let key = key.map(crate::server::SessionKey::into_string).unwrap_or_default();
            Some(crate::session::ServerSession { id, key })
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (id, cx);
            None
        }
    }

    /// The active zone's title as [`ZoneTreeView::refresh_titles`] last
    /// cached it (its program's, else its profile's name): the tab's
    /// automatic title. Empty with no zone, which only a closing tab has.
    pub fn active_title(&self) -> SharedString {
        self.zones.get(&self.active).map(|zone| zone.title.clone()).unwrap_or_default()
    }

    /// The active zone, which the tab takes its profile's look from.
    pub fn active_zone(&self) -> Option<&Zone> {
        self.zones.get(&self.active)
    }

    /// The active zone's theme: the tab face's (`tabs`' "A tab follows its
    /// active zone"). The default theme with no zone.
    pub fn active_theme(&self) -> Theme {
        self.active_zone().map(|zone| zone.theme.clone()).unwrap_or_default()
    }

    /// The name of the profile of the zone whose bell or notification was
    /// passed on last, else the active zone's: what the window's
    /// notification names.
    pub fn notifying_profile(&self) -> String {
        self.notifying
            .and_then(|id| self.zones.get(&id))
            .or_else(|| self.active_zone())
            .map(|zone| zone.profile.name.clone())
            .unwrap_or_default()
    }

    /// The tree's zones in its order.
    pub fn zones_in_order(&self) -> Vec<&Zone> {
        self.tree.leaves().iter().filter_map(|id| self.zones.get(id)).collect()
    }

    /// The endpoints the tab's zones run on, in the tree's order, each
    /// once.
    pub fn hosts(&self) -> Vec<Host> {
        let mut hosts: Vec<Host> = Vec::new();
        for zone in self.zones_in_order() {
            if !hosts.contains(&zone.host) {
                hosts.push(zone.host.clone());
            }
        }
        hosts
    }

    /// The name of the profile of the first zone on `host`, in the tree's
    /// order.
    pub fn profile_on(&self, host: &Host) -> Option<String> {
        self.zones_in_order().into_iter().find(|zone| zone.host == *host).map(|zone| zone.profile.name.clone())
    }

    /// The terminal server sessions the zones on `host` show.
    pub fn sessions_on(&self, host: &Host, cx: &App) -> Vec<crate::session::ServerSession> {
        self.tree
            .leaves()
            .into_iter()
            .filter(|id| self.zones.get(id).is_some_and(|zone| zone.host == *host))
            .filter_map(|id| self.zone_server_session(id, cx))
            .collect()
    }

    /// Refreshes cached zone header titles for all zones in this tab.
    pub fn refresh_titles(&mut self, cx: &mut App) -> bool {
        let ids: Vec<ZoneId> = self.zones.keys().copied().collect();
        let mut any = false;
        for id in ids {
            any |= self.refresh_zone_title(id, cx);
        }
        any
    }

    fn refresh_zone_title(&mut self, id: ZoneId, cx: &mut App) -> bool {
        let Some(zone) = self.zones.get_mut(&id) else { return false };
        let title = zone.content.title(&zone.profile.name, cx);
        let changed = zone.title != title;
        zone.title = title;
        // A terminal's node is named by its zone's title.
        if let Some(view) = zone.content.terminal_view()
            && view.read(cx).zone_title != zone.title
        {
            let title = zone.title.clone();
            view.update(cx, |view, _| view.zone_title = title);
        }
        changed
    }

    /// The most pressing status across all zones in this tab: the
    /// terminals' program status and the agent zones' shown status.
    pub fn status_summary(&self, cx: &App) -> Option<State> {
        self.zones.values().filter_map(|z| z.content.status(cx).0).max()
    }

    /// The most pressing progress across all zones in this tab
    /// ([`progress::most_pressing`]), from the zones' cached values.
    pub fn progress_summary(&self) -> Option<Progress> {
        progress::most_pressing(self.zones.values().filter_map(|z| z.progress))
    }

    /// The zones' progress lines for `--dump-screen-after`
    /// ([`describe_zone_progress`]).
    pub fn describe_progress(&self) -> String {
        describe_zone_progress(self.zones.iter().map(|(id, z)| (*id, z.progress)), self.active)
    }

    /// The active zone's context badge, from its cached value: what the
    /// tab's face shows.
    pub fn active_badge(&self) -> Option<&Badge> {
        self.zones.get(&self.active).and_then(|z| z.badge.as_ref())
    }

    /// The zones' badge lines for `--dump-screen-after`
    /// ([`describe_zone_badges`]).
    pub fn describe_badges(&self) -> String {
        describe_zone_badges(self.zones.iter().map(|(id, z)| (*id, z.badge.as_ref())), self.active)
    }

    /// Gives each zone the profile `follow` gives its own (the config's
    /// after a reload or a rename), keeping it where `follow` gives none.
    /// Hosts stay; the look is [`ZoneTreeView::restyle`]'s.
    pub fn follow_profiles(&mut self, follow: &dyn Fn(&Profile) -> Option<Profile>) {
        for zone in self.zones.values_mut() {
            if let Some(profile) = follow(&zone.profile) {
                zone.profile = profile;
            }
        }
    }

    /// Draws each zone in the theme and font size `look` gives its own
    /// profile (the config's, or the settings dialog's preview), an agent
    /// zone taking its profile's name too (a title that is the profile's
    /// follows a rename).
    pub fn restyle(&mut self, look: &dyn Fn(&Profile) -> (Theme, Option<f32>), cx: &mut Context<Self>) {
        for zone in self.zones.values_mut() {
            let (theme, font_size) = look(&zone.profile);
            zone.zone_tokens = theme.zone_tokens();
            zone.theme = theme.clone();
            zone.font_size = font_size;
            zone.content.set_profile(&zone.profile.name, theme, font_size, cx);
        }
        cx.notify();
    }

    /// Closes every zone's terminal or agent session, ending it, when the
    /// user closes the tab.
    pub fn shutdown_all(&mut self, cx: &mut Context<Self>) {
        self.shutting_down = true;
        for zone in self.zones.values() {
            zone.content.close(cx);
        }
    }

    /// Brindle is quitting: every terminal leaves its program as its
    /// `Closing` says ([`Terminal::quit_with`]), a kept session detached
    /// with this tab's layout (its split tree with the zones' session keys,
    /// the `index`th tab of the Brindle `origin`, titled `title`), so a
    /// launch that sweeps it rebuilds the tab.
    pub fn quit_all(&mut self, origin: &str, index: usize, title: Option<&str>, cx: &mut Context<Self>) {
        self.shutting_down = true;
        let layout = self.layout(origin, index, title, cx);
        for zone in self.zones.values() {
            zone.content.quit_with(layout.clone(), cx);
        }
    }

    /// This tab's layout as the `index`th tab of the Brindle `origin`
    /// (`layout::origin_id`), titled `title` ([`crate::layout::record`]);
    /// `None` when no zone has a session.
    pub fn layout(&self, origin: &str, index: usize, title: Option<&str>, cx: &App) -> Option<serde_json::Value> {
        crate::layout::record(&self.tree, self.active, &self.session_keys(cx), origin, index, title)
    }

    /// The session key of each zone that shows a session with one, for
    /// [`crate::layout::record`]. A zone without one (a message, a session
    /// not started yet, a core that predates keys) has no entry.
    pub fn session_keys(&self, cx: &App) -> HashMap<ZoneId, String> {
        recorded_leaves(self.zones.keys().copied().collect(), &self.login_zones())
            .into_iter()
            .filter_map(|id| {
                let key = self.zone_server_session(id, cx)?.key;
                (!key.is_empty()).then_some((id, key))
            })
            .collect()
    }

    /// Keeps every zone's session's copy of this tab's layout current
    /// (`Terminal::set_layout`), the session recorder's once-a-second tick.
    pub fn send_layout(&self, origin: &str, index: usize, title: Option<&str>, cx: &App) {
        if self.shutting_down {
            return;
        }
        let layout = self.layout(origin, index, title, cx);
        for zone in self.zones.values() {
            zone.content.set_layout(layout.clone(), cx);
        }
    }

    /// Every terminal zone's terminal (agent zones have none).
    pub fn terminals(&self, cx: &App) -> Vec<Entity<Terminal>> {
        self.zones.values().filter_map(|z| z.content.terminal(cx)).collect()
    }

    /// A restore's note for the active zone ([`ZoneContent::note`]).
    pub fn note_active(&self, text: &str, cx: &mut App) {
        self.note_zone(self.active, text, cx);
    }

    /// A restore's note for zone `id` ([`ZoneContent::note`]).
    pub fn note_zone(&self, id: ZoneId, text: &str, cx: &mut App) {
        if let Some(zone) = self.zones.get(&id) {
            zone.content.note(text, cx);
        }
    }

    pub fn describe_zones(&self) -> String {
        describe_zone_tree(&self.tree, self.active, |id| {
            let zone = self.zones.get(&id)?;
            Some(ZoneLine { kind: zone.content.kind(), profile: &zone.profile.name, host: &zone.host })
        })
    }

    /// Outer pixel size of `id`'s card (its border and header included) for
    /// the minimum-split-size check.
    fn zone_outer_size(&self, id: ZoneId, window: &Window, cx: &App) -> Option<Size<Pixels>> {
        let padding = px(Settings::get(cx).config.padding);
        let border = brindle_ui::CARD_BORDER * 2.0;
        let has_header = self.zones.len() >= 2;
        if let Some(grid) = self.zones.get(&id).and_then(|z| z.content.grid(cx)) {
            let w = grid.cell_width * grid.cols as f32 + padding * 2.0 + border;
            let h = grid.line_height * grid.rows as f32
                + padding * 2.0
                + border
                + if has_header { px(ZONE_HEADER_HEIGHT) } else { px(0.0) };
            return Some(size(w, h));
        }
        // Before a terminal's first paint, and for an agent zone (which has
        // no grid): estimate from the window's inner bounds, less the
        // cards' margin, and the zone's normalized rectangle.
        let (_, rect) = self.tree.rects().into_iter().find(|(zid, _)| *zid == id)?;
        let win_size = window.inner_window_bounds().get_bounds().size;
        let content_w = (f32::from(win_size.width) - ZONE_GAP * 2.0).max(0.0);
        let content_h = (f32::from(win_size.height) - self.strip_height - ZONE_GAP * 2.0).max(0.0);
        Some(size(px(content_w * rect.w as f32), px(content_h * rect.h as f32)))
    }

    /// Which profile a split of zone `id` asking for `want` runs, from the
    /// config as it is now ([`split_choice`]).
    fn split_choice(&self, id: ZoneId, want: ProfileKind, cx: &App) -> SplitChoice {
        let config = &Settings::get(cx).config;
        let own = self.zones.get(&id).and_then(|zone| config.profile_index(&zone.profile.name));
        split_choice(want, own, config)
    }

    /// Whether zone `id` can be split at all: it is there and isn't a
    /// terminal login's zone, which no split starts from.
    fn splittable(&self, id: ZoneId) -> bool {
        self.zones.get(&id).is_some_and(|zone| zone.login_for.is_none())
    }

    /// Whether a split of zone `id` asking for `want` runs a profile, so its
    /// item and button aren't disabled: the zone can be split and the config
    /// has a profile of the kind.
    fn can_split_with(&self, id: ZoneId, want: ProfileKind, cx: &App) -> bool {
        match self.split_choice(id, want, cx) {
            SplitChoice::Run(_) | SplitChoice::Ask(_) => self.splittable(id),
            SplitChoice::Refused(_) => false,
        }
    }

    /// Whether zone `id` is big enough to split along `axis`, at its
    /// current size ([`can_split_zone`]); one whose size isn't known yet is.
    fn fits(&self, id: ZoneId, axis: SplitAxis, window: &Window, cx: &App) -> bool {
        let font_size = self.zones.get(&id).and_then(|zone| zone.font_size);
        let metrics = cell_metrics(font_size, window, cx);
        let padding = px(Settings::get(cx).config.padding);
        let has_header = self.zones.len() >= 2;
        self.zone_outer_size(id, window, cx).is_none_or(|zone_size| {
            can_split_zone(zone_size, has_header, axis, padding, metrics.cell_width, metrics.line_height)
        })
    }

    /// Focuses zone `id`, then asks the window for its header menu at `at`
    /// (from the secondary `press`, if one asked), its split items enabled
    /// by [`MenuSplits`]. Focus comes first, so the items act on this zone.
    pub fn open_menu(
        &mut self,
        id: ZoneId,
        at: Point<Pixels>,
        press: Option<MouseDownEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.zones.contains_key(&id) {
            return;
        }
        self.focus_zone(id, window, cx);
        let splittable = self.splittable(id);
        let rows = zone_menu_rows(MenuSplits {
            right: splittable && self.fits(id, SplitAxis::Horizontal, window, cx),
            down: splittable && self.fits(id, SplitAxis::Vertical, window, cx),
            terminal: self.can_split_with(id, ProfileKind::Terminal, cx),
            agent: self.can_split_with(id, ProfileKind::Agent, cx),
        });
        cx.emit(ZoneMenuRequest { rows, at, press, tokens: self.scope_of(id) });
    }

    /// The theme scope zone `id` is drawn in, which its tooltips and header
    /// menu take too: an agent zone's is its own theme's zone token set
    /// (`agents-zone-theme-scope` decision 3), a terminal zone has none
    /// and keeps the window's set, as does a zone that isn't there.
    fn scope_of(&self, id: ZoneId) -> Option<Tokens> {
        let zone = self.zones.get(&id)?;
        match &zone.content {
            ZoneContent::Agent(_) => Some(zone.zone_tokens),
            ZoneContent::Terminal(_) => None,
        }
    }

    /// Zone `id`'s card colours, and the scope it is drawn in: its own
    /// theme's card colours on the window's background (`window`, the set
    /// round the cards), and for a zone drawn in a scope, the window's
    /// focus ring, which would otherwise take the scope's.
    fn leaf_look(&self, id: ZoneId, window: &Tokens) -> (CardColors, Option<Tokens>) {
        let scope = self.scope_of(id);
        let mut colors = self.zones.get(&id).map_or_else(|| Theme::default().card_colors(), |z| z.theme.card_colors());
        colors.surround = Some(window.background);
        if scope.is_some() {
            colors.ring = Some(brindle_ui::focus_ring(window));
        }
        (colors, scope)
    }

    /// Where `OpenZoneMenu` puts the active zone's menu: below the start of
    /// its header, or, in a tab of one zone (which has no header), at the
    /// top-left corner of the tab's content. `None` before the first frame.
    fn menu_anchor(&self) -> Option<Point<Pixels>> {
        let laid_out = self.laid_out.borrow();
        match laid_out.headers.get(&self.active) {
            Some(header) if self.zones.len() >= 2 => Some(header.bottom_left()),
            _ => laid_out.tree.map(|tree| tree.origin),
        }
    }

    /// Splits zone `target` along `axis` with a new zone of what `with`
    /// asks for (OpenSpec change `zones-mixed-tabs`, decisions 2–4). The
    /// size rule comes first, and a terminal login's zone splits with
    /// nothing. A kind whose profile needs choosing asks the window
    /// ([`SplitAsk`]), and one with no profile says so ([`SplitRefused`]).
    /// The new zone runs where [`split_host`] says, in the directory
    /// [`split_cwd`] gives, and takes focus.
    pub fn split_zone(&mut self, target: ZoneId, axis: SplitAxis, with: SplitWith, window: &mut Window, cx: &mut Context<Self>) {
        if !self.splittable(target) || !self.fits(target, axis, window, cx) {
            return;
        }
        let config: Config = Settings::get(cx).config.clone();
        let key = match with {
            SplitWith::Kind(want) => match self.split_choice(target, want, cx) {
                SplitChoice::Run(key) => key,
                SplitChoice::Ask(profiles) => {
                    cx.emit(SplitAsk { zone: target, axis, profiles });
                    return;
                }
                SplitChoice::Refused(refusal) => {
                    cx.emit(SplitRefused(refusal));
                    return;
                }
            },
            SplitWith::Profile(key) => key,
        };
        // A profile chosen in a palette may have gone since it opened.
        let Some(profile) = config.find_profile(&key).map(|ix| config.profiles[ix].clone()) else { return };
        let Some(split) = self.zones.get(&target) else { return };
        // The target zone's working directory (an agent zone's: the one its
        // session started in) when the new zone runs on its endpoint; else
        // the spawn takes the profile's directory, or home there.
        let dir = self.zone_working_directory(target, cx);
        let inherited = split.inherited_host(cx);
        let host = match split_host(&config, &split.profile, inherited, &profile) {
            Ok(host) => host,
            // The new zone's profile has no usable remote: nothing is split,
            // and the notice says why.
            Err(problem) => {
                cx.emit(SplitRefused(SplitRefusal::Remote(problem)));
                return;
            }
        };
        let same_host = inherited == Some(&host);
        let cwd = match split_dir(dir.clone(), same_host, profile.pins_directory(), profile.kind(), profile.ask_cwd) {
            SplitDir::In(dir) => Some(dir),
            SplitDir::Default => None,
            // An agent with no directory to inherit and none pinned, or a
            // profile that always asks: the window asks which (OpenSpec
            // changes `agents-directory-picker`, `profiles-ask-directory`),
            // offering the split zone's directory on the same host.
            SplitDir::Ask => {
                let active = split_cwd(dir, same_host);
                cx.emit(DirectoryAsk { zone: target, axis, profile, host, active });
                return;
            }
        };
        let start = match profile.kind() {
            ProfileKind::Terminal => {
                let request =
                    NewTerminal { profile: profile.clone(), host: host.clone(), command: None, cwd: cwd.map(Requested::path) };
                ZoneStart::Terminal(self.starts.terminal(request, &config, cx))
            }
            ProfileKind::Agent => {
                let request = NewAgent::Spawn {
                    profile: profile.clone(),
                    host: host.clone(),
                    cwd,
                    opened: OpenedBy::Window,
                    first: None,
                    // A split starts with the profile's values and the
                    // ones it remembers, never a launch's
                    // (`agents-option-flags` decision 7).
                    remembered: crate::session::AgentOptionsStore::starting(&profile, cx),
                    options: Vec::new(),
                };
                ZoneStart::Agent(self.starts.agent(request, cx))
            }
        };
        self.insert_split(target, axis, ZoneSpec::of(profile, host, &config), start, window, cx);
    }

    /// Whether zone `id` can be split along `axis` now: it is there, isn't a
    /// terminal login's zone, and is big enough.
    pub fn can_split(&self, id: ZoneId, axis: SplitAxis, window: &Window, cx: &App) -> bool {
        self.splittable(id) && self.fits(id, axis, window, cx)
    }

    /// Splits zone `target` along `axis` with a zone of `profile` on `host`
    /// showing `start`, which the window started (a conversation chosen
    /// from the conversations palette, OpenSpec change
    /// `agents-session-list` decision 5). False, `start` unused, when the
    /// zone can't be split.
    pub fn split_zone_with(
        &mut self,
        target: ZoneId,
        axis: SplitAxis,
        spec: ZoneSpec,
        start: ZoneStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_split(target, axis, window, cx) {
            return false;
        }
        self.insert_split(target, axis, spec, start, window, cx)
    }

    /// Splits zone `target` along `axis` with a new zone of `spec` showing
    /// `start`, which takes focus.
    fn insert_split(
        &mut self,
        target: ZoneId,
        axis: SplitAxis,
        spec: ZoneSpec,
        start: ZoneStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let new_id = ZoneId(self.next_id);
        self.next_id += 1;
        if !self.tree.split(target, axis, new_id) {
            return false;
        }

        // Refresh the existing zone's title so its header bar has an up-to-date label.
        self.refresh_zone_title(target, cx);
        self.insert_zone(new_id, spec, start, window, cx);
        self.refresh_zone_title(new_id, cx);
        self.active = new_id;
        let focus = self.focus_handle(cx);
        window.focus(&focus, cx);
        cx.emit(TerminalEvent::TitleChanged);
        cx.notify();
        true
    }

    /// Agent zone `id` shows `agent` in place of its own, whose session is
    /// closed (a stopped zone taking a conversation listed through an agent
    /// started for the list, OpenSpec change `agents-session-list` decision
    /// 5). The zone keeps its place, profile, host and look, and focus when
    /// it had it. False, `agent` unused, when it isn't an agent zone.
    pub fn replace_agent(&mut self, id: ZoneId, agent: Entity<Agent>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(zone) = self.zones.get(&id) else { return false };
        match zone.content {
            ZoneContent::Agent(_) => {}
            ZoneContent::Terminal(_) => return false,
        }
        let had_focus = zone.content.contains_focused(window, cx);
        let Some(old) = self.zones.remove(&id) else { return false };
        old.content.close(cx);
        let spec = ZoneSpec { profile: old.profile, host: old.host, theme: old.theme, font_size: old.font_size };
        self.insert_zone(id, spec, ZoneStart::Agent(agent), window, cx);
        self.refresh_zone_title(id, cx);
        if had_focus || self.active == id {
            self.focus_zone(id, window, cx);
        }
        cx.emit(TerminalEvent::TitleChanged);
        cx.notify();
        true
    }

    /// Zone `id`, while it is there.
    pub fn zone(&self, id: ZoneId) -> Option<&Zone> {
        self.zones.get(&id)
    }

    /// The agent zone `id`'s agent; `None` for a terminal zone.
    pub fn agent_of(&self, id: ZoneId, cx: &App) -> Option<Entity<Agent>> {
        Some(self.zones.get(&id)?.content.agent_view()?.read(cx).agent().clone())
    }

    /// The tab was renamed to `title` by hand (OpenSpec change
    /// `agents-session-info`, decision 8): the active zone, the one whose
    /// title the tab showed, renames its agent's conversation when it is
    /// an agent zone; a terminal zone ignores it.
    pub fn retitle_active(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some(agent) = self.agent_of(self.active, cx) {
            agent.update(cx, |agent, cx| agent.retitle(title, cx));
        }
    }

    /// What the conversations plans know of each zone of the tab `tab`
    /// (OpenSpec change `agents-session-list`): its profile, host,
    /// directory, what runs in it and its agent's conversation, and how
    /// recently it had focus, `base` added (larger for the active tab).
    pub fn zone_facts(&self, tab: TabId, base: u64, cx: &App) -> Vec<ZoneFacts> {
        self.zones
            .iter()
            .filter(|(_, zone)| zone.login_for.is_none())
            .map(|(id, zone)| {
                let (run, conversation, real) = match &zone.content {
                    ZoneContent::Terminal(_) => (ZoneRun::Terminal, None, None),
                    ZoneContent::Agent(view) => {
                        let agent = view.read(cx).agent().read(cx);
                        let (run, conversation) = agent.run_facts();
                        (run, conversation, agent.own_dir().map(PathBuf::from))
                    }
                };
                ZoneFacts {
                    at: ZoneAt { tab, zone: *id },
                    profile: zone.profile.name.clone(),
                    host: zone.host.clone(),
                    dir: self.zone_working_directory(*id, cx),
                    real,
                    run,
                    conversation,
                    recency: base + zone.last_focused,
                }
            })
            .collect()
    }

    /// Closes zone `target`, ending its terminal's program or its agent
    /// session.
    pub fn close_zone_by_id(&mut self, target: ZoneId, window: &mut Window, cx: &mut Context<Self>) {
        // A terminal login's zone closed before its program exited is a
        // cancel; an agent zone's login zone closes with it.
        self.end_login(target, LoginZoneEnd::Closed, cx);
        if let Some(login) = self.login_zone_of(target) {
            if let Some(zone) = self.zones.get_mut(&login) {
                zone.login_for = None;
            }
            self.close_zone_by_id(login, window, cx);
        }
        let Some(removed) = self.zones.remove(&target) else { return };
        removed.content.close(cx);
        self.refresh_motion(cx);

        if self.zones.is_empty() {
            cx.emit(TerminalEvent::Exited);
            return;
        }

        let Some(promoted) = self.tree.remove(target) else {
            cx.emit(TerminalEvent::Exited);
            return;
        };

        if self.active == target {
            // Focus the most recently focused leaf in the promoted sibling subtree.
            let next = promoted
                .into_iter()
                .filter_map(|id| self.zones.get(&id).map(|z| (id, z.last_focused)))
                .max_by_key(|&(_, serial)| serial)
                .map(|(id, _)| id)
                .or_else(|| self.tree.leaves().into_iter().next());
            if let Some(next_id) = next {
                self.active = next_id;
                self.focus_serial += 1;
                if let Some(zone) = self.zones.get_mut(&next_id) {
                    zone.last_focused = self.focus_serial;
                }
            }
        }
        let focus = self.focus_handle(cx);
        window.focus(&focus, cx);
        cx.emit(TerminalEvent::TitleChanged);
        cx.emit(TerminalEvent::Status(None));
        cx.notify();
    }

    pub fn focus_direction(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.tree.focus_target(self.active, direction) else { return };
        self.focus_zone(target, window, cx);
    }

    pub fn focus_zone(&mut self, id: ZoneId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.zones.contains_key(&id) {
            return;
        }
        self.focus_serial += 1;
        if let Some(zone) = self.zones.get_mut(&id) {
            zone.last_focused = self.focus_serial;
        }
        let changed = self.active != id;
        self.active = id;
        let focus = self.focus_handle(cx);
        window.focus(&focus, cx);
        if changed {
            cx.emit(TerminalEvent::TitleChanged);
        }
        cx.notify();
    }

    // ---- action listeners -------------------------------------------------------

    fn split_terminal_right(&mut self, _: &SplitTerminalRight, window: &mut Window, cx: &mut Context<Self>) {
        self.split_zone(self.active, SplitAxis::Horizontal, SplitWith::Kind(ProfileKind::Terminal), window, cx);
    }

    fn split_terminal_down(&mut self, _: &SplitTerminalDown, window: &mut Window, cx: &mut Context<Self>) {
        self.split_zone(self.active, SplitAxis::Vertical, SplitWith::Kind(ProfileKind::Terminal), window, cx);
    }

    fn split_agent_right(&mut self, _: &SplitAgentRight, window: &mut Window, cx: &mut Context<Self>) {
        self.split_zone(self.active, SplitAxis::Horizontal, SplitWith::Kind(ProfileKind::Agent), window, cx);
    }

    fn split_agent_down(&mut self, _: &SplitAgentDown, window: &mut Window, cx: &mut Context<Self>) {
        self.split_zone(self.active, SplitAxis::Vertical, SplitWith::Kind(ProfileKind::Agent), window, cx);
    }

    fn split_right_with_profile(&mut self, _: &SplitRightWithProfile, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_split_profile(self.active, SplitAxis::Horizontal, window, cx);
    }

    fn split_down_with_profile(&mut self, _: &SplitDownWithProfile, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_split_profile(self.active, SplitAxis::Vertical, window, cx);
    }

    /// Asks the window which profile to split zone `target` with, offering
    /// every profile ([`split_profile_choices`]), when the zone can be split
    /// along `axis`.
    fn ask_split_profile(&mut self, target: ZoneId, axis: SplitAxis, window: &mut Window, cx: &mut Context<Self>) {
        if !self.splittable(target) || !self.fits(target, axis, window, cx) {
            return;
        }
        let profiles = split_profile_choices(&Settings::get(cx).config);
        cx.emit(SplitAsk { zone: target, axis, profiles });
    }

    /// Close Zone (its key, the header's ×, the header menu's item): at
    /// once, or after the window's confirmation when its agent is busy
    /// ([`close_plan`]).
    fn close_active_zone(&mut self, _: &CloseZone, window: &mut Window, cx: &mut Context<Self>) {
        self.request_close_zone(self.active, window, cx);
    }

    /// The user asked to close zone `target`: [`close_plan`] decides
    /// whether it closes now or the window asks first ([`CloseZoneAsk`]).
    pub fn request_close_zone(&mut self, target: ZoneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closing) = self.closing_zone(target, cx) else { return };
        match close_plan(&[closing]) {
            ClosePlan::Now => self.close_zone_by_id(target, window, cx),
            ClosePlan::Ask(busy) => cx.emit(CloseZoneAsk { zone: target, busy }),
        }
    }

    /// `/clear` in a busy agent zone `target`: the window asks first
    /// ([`ConversationAsk::ConfirmClear`]), naming the agent as a close
    /// would; one that went idle meanwhile clears at once.
    fn request_clear_zone(&mut self, target: ZoneId, cx: &mut Context<Self>) {
        let Some(closing) = self.closing_zone(target, cx) else { return };
        match close_plan(&[closing]) {
            ClosePlan::Now => self.clear_zone(target, cx),
            ClosePlan::Ask(busy) => cx.emit(ConversationAsk::ConfirmClear { zone: target, busy }),
        }
    }

    /// Clears the conversation of agent zone `id` (`/clear`, confirmed);
    /// nothing for a zone gone or a terminal.
    pub fn clear_zone(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        if let Some(agent) = self.agent_of(id, cx) {
            agent.update(cx, |agent, cx| agent.clear(cx));
        }
    }

    /// The confirmed rewind of agent zone `id` to user entry `entry`
    /// (OpenSpec change `agents-air-session-management`).
    pub fn rewind_zone(&mut self, id: ZoneId, entry: EntryId, cx: &mut Context<Self>) {
        if let Some(agent) = self.agent_of(id, cx) {
            agent.update(cx, |agent, cx| agent.rewind(entry, cx));
        }
    }

    /// Whether `id` is the tab's active zone.
    pub fn is_active(&self, id: ZoneId) -> bool {
        self.active == id
    }

    /// What closing zone `id` would end, for [`close_plan`]: a terminal, or
    /// an agent with its title and whether the status it shows is busy.
    fn closing_zone(&self, id: ZoneId, cx: &App) -> Option<Closing> {
        let zone = self.zones.get(&id)?;
        Some(match &zone.content {
            ZoneContent::Terminal(_) => Closing::Terminal(id),
            ZoneContent::Agent(view) => Closing::Agent {
                zone: id,
                name: zone.title.to_string(),
                busy: view.read(cx).agent().read(cx).model().close_busy(),
            },
        })
    }

    /// What closing the whole tab would end: every zone, in the tree's
    /// order.
    pub fn closing(&self, cx: &App) -> Vec<Closing> {
        self.tree.leaves().into_iter().filter_map(|id| self.closing_zone(id, cx)).collect()
    }

    /// Whether the tab still has zone `id` (a confirmation open on it
    /// closes itself once it is gone).
    pub fn has_zone(&self, id: ZoneId) -> bool {
        self.zones.contains_key(&id)
    }

    /// `OpenZoneMenu`: the active zone's header menu, below its header (see
    /// [`ZoneTreeView::menu_anchor`]; before the first frame, at the
    /// window's top-left).
    fn open_zone_menu(&mut self, _: &OpenZoneMenu, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.menu_anchor().unwrap_or_default();
        self.open_menu(self.active, at, None, window, cx);
    }

    fn focus_left(&mut self, _: &FocusZoneLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_direction(Direction::Left, window, cx);
    }

    fn focus_right(&mut self, _: &FocusZoneRight, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_direction(Direction::Right, window, cx);
    }

    fn focus_up(&mut self, _: &FocusZoneUp, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_direction(Direction::Up, window, cx);
    }

    fn focus_down(&mut self, _: &FocusZoneDown, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_direction(Direction::Down, window, cx);
    }

    // ---- rendering --------------------------------------------------------------

    /// The split tree under `node`: a card per zone, the [`ZONE_GAP`]
    /// between them (no dividers), on the chrome's background token, which the
    /// root paints.
    fn render_tree(&self, node: &ZoneTree, tokens: &Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match node {
            ZoneTree::Leaf(id) => self.render_leaf(*id, tokens, window, cx),
            ZoneTree::Split { axis, first, second } => {
                let first_el = self.render_tree(first, tokens, window, cx);
                let second_el = self.render_tree(second, tokens, window, cx);
                // The gap between the halves is the split's splitter node,
                // keyed by the zone that starts its second half (the one
                // split whose second half that zone leads).
                let after = second.leaves().first().map_or(0, |zone| zone.0 as usize);
                let splitter = div()
                    .id(("zone-splitter", after))
                    .semantics(&splitter_semantics(*axis))
                    .flex_none()
                    .when(*axis == SplitAxis::Horizontal, |d| d.w(px(ZONE_GAP)).h_full())
                    .when(*axis == SplitAxis::Vertical, |d| d.h(px(ZONE_GAP)).w_full());
                // Nothing here clips: the focus ring is drawn in the gap.
                div()
                    .flex()
                    .when(*axis == SplitAxis::Horizontal, |d| d.flex_row())
                    .when(*axis == SplitAxis::Vertical, |d| d.flex_col())
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .child(div().flex_1().min_w_0().min_h_0().size_full().child(first_el))
                    .child(splitter)
                    .child(div().flex_1().min_w_0().min_h_0().size_full().child(second_el))
                    .into_any_element()
            }
        }
    }

    /// Zone `id`: a card in its terminal's colours round the terminal, with
    /// a header when the tab has 2+ zones (recorded for `menu_anchor`), and
    /// the focus ring when it is the active zone of such a tab and focus
    /// came there from the keyboard.
    fn render_leaf(&self, id: ZoneId, tokens: &Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(zone) = self.zones.get(&id) else {
            return div().size_full().into_any_element();
        };
        let view = match &zone.content {
            // The overlay of a terminal that waits for its secrets records
            // its button in the zone's scope (`2/unlock-waiting`).
            ZoneContent::Terminal(_) => hit_scope(id.0.to_string(), zone.content.element()).into_any_element(),
            // A terminal focuses itself on a press. A press anywhere in an
            // inactive agent zone makes it the active one first (`active`,
            // `last_focused`, its title), before a button it reached takes
            // focus for itself; the zone's own press rule (`AgentView`'s
            // root) then keeps focus in its prompt when nothing under the
            // press took it, so this tree's tracked focus never takes it.
            // A press the zone holds back (on a request that just came under
            // the pointer, `agents-moved-request-guard`) does nothing, here
            // as in the zone.
            ZoneContent::Agent(agent) => div()
                .id(("agent-zone", id.0 as usize))
                .size_full()
                .min_w_0()
                .min_h_0()
                .capture_any_mouse_down({
                    let agent = agent.clone();
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        let left = event.button == gpui::MouseButton::Left;
                        let held_back = left && agent.read(cx).holds_back_press(event.position, cx);
                        if this.active != id && !held_back {
                            this.focus_zone(id, window, cx);
                        }
                    })
                })
                // An agent zone's names are recorded in its zone's scope,
                // so a step can qualify them (`2/stop`).
                .child(hit_scope(id.0.to_string(), zone.content.element()))
                .into_any_element(),
        };
        // Outside the agent zone's scope: a zone's own names take no zone.
        let view = view.hit_target(HitName::Zone(id).to_string());
        // The gap round the cards is the strip's colour (the chrome
        // background), so the corner cutouts match it. An agent zone is
        // drawn, header and all, in its theme's zone tokens, keeping the
        // window's ring; what else keeps the window's colours (the status
        // dot, the progress bar) is computed from `tokens` below.
        let (colors, scope) = self.leaf_look(id, tokens);
        let scoped = move |card: AnyElement| match scope {
            Some(set) => ThemeScope::new(set, card).into_any_element(),
            None => card,
        };
        // The zone's group node, named by its title, round its card.
        let group_semantics = zone_semantics(&zone.title);
        let scoped = move |card: AnyElement| {
            div()
                .id(("zone-group", id.0 as usize))
                .semantics(&group_semantics)
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(scoped(card))
                .into_any_element()
        };
        let card = Card::new(("zone", id.0 as usize)).colors(colors).size_full().min_w_0().min_h_0();
        if self.zones.len() <= 1 {
            return scoped(card.child(view).into_any_element());
        }

        let active = id == self.active;
        let focus = zone.content.focus_handle(cx);
        let ring = active && shows_ring(zone.content.contains_focused(window, cx), modality(window, cx), false);
        // Status dots in the chrome theme's colours, like the strip's; an
        // agent's `working` is a spinner in the working dot's colour, at
        // the motion clock's step.
        let status_mark = match Self::zone_mark(zone) {
            Mark::None => None,
            Mark::Dot(state) => {
                let color = Settings::chrome_theme(cx).status_color(state, tokens.muted_foreground);
                Some(div().flex_none().size(px(6.0)).rounded_full().bg(color).into_any_element())
            }
            Mark::Spinner => {
                let color = Settings::chrome_theme(cx).status_color(State::Working, tokens.muted_foreground);
                Some(Spinner::new().step(motion::spinner_step(Motion::step(cx))).color(color).into_any_element())
            }
        };
        // Its progress bar, drawn as the tab's is, from the same colours.
        let progress_bar = zone.progress.map(|progress| {
            let (length, color) = Settings::chrome_theme(cx).progress_bar(progress, tokens.muted_foreground);
            EdgeBar::new(length, color)
        });
        let title = zone.title.clone();
        let muted = colors.muted.unwrap_or(tokens.muted_foreground);

        // A tooltip naming a button and the key bound to its action, looked
        // up when it is shown. The zone actions are bound in `ZoneTree`, so
        // the lookup starts at this zone's terminal, which is inside it.
        let tip = |label: &'static str, action: Box<dyn Action>| {
            let (focus, action): (FocusHandle, Rc<dyn Action>) = (focus.clone(), Rc::from(action));
            move |window: &mut Window, _: &mut App| Tooltip::new(label).shortcut_opt(shortcut(&*action, &focus, window))
        };
        // In the terminal's muted colour: a `Button` sets its own text
        // colour, so the header's action slot can't give it one.
        // Each is named by its tooltip's text.
        let button = |name: &'static str, icon: Icon, label: &'static str| {
            Button::icon_only((name, id.0 as usize), icon, label)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .text_color(muted)
        };
        // A press on a header button stops at its wrapper: the header's own
        // press focuses the zone, and a `Button` without a focus handle
        // would let the press bubble to the zone tree, which tracks focus
        // and would take it from the terminal.
        let inert = |name: &'static str, control: Button| {
            div()
                .id((name, id.0 as usize))
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(control)
        };
        // The split buttons start another zone of this zone's own kind,
        // disabled where that can't run a profile or the zone is a terminal
        // login's (a zone too small to split finds out on a press, as
        // before: that needs the font's metrics).
        let kind = zone.content.kind();
        let refused = !self.can_split_with(id, kind, cx);
        let (right_action, down_action) = split_actions(kind);
        let with = SplitWith::Kind(kind);
        let with_down = with.clone();
        let split_right = button("zone-split-right", Icon::Columns2, "Split right")
            .disabled(refused)
            .tooltip_with(tip("Split right", right_action))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.split_zone(id, SplitAxis::Horizontal, with.clone(), window, cx)
            }));
        let split_down = button("zone-split-down", Icon::Rows2, "Split down")
            .disabled(refused)
            .tooltip_with(tip("Split down", down_action))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.split_zone(id, SplitAxis::Vertical, with_down.clone(), window, cx)
            }));
        let close = button("zone-close", Icon::X, "Close zone")
            .tooltip_with(tip("Close zone", Box::new(CloseZone)))
            .on_click(cx.listener(move |this, _, window, cx| this.request_close_zone(id, window, cx)));

        // The title in the terminal's foreground on the active zone, muted
        // on the others; the card header cuts it with an ellipsis.
        let mut header = CardHeader::new(("zone-header", id.0 as usize));
        if let Some(status_mark) = status_mark {
            header = header.leading(status_mark);
        }
        if let Some(bar) = progress_bar {
            header = header.edge_bar(bar);
        }
        // Its context badge, drawn as the tab face's is.
        if let Some(badge) = &zone.badge {
            header = header.badge(ui_badge(badge, &zone.theme));
        }
        let header = header
            .title(title)
            .title_muted(!active)
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                this.focus_zone(id, window, cx);
                cx.stop_propagation();
            }))
            // A secondary press focuses the zone and opens its menu at the
            // pointer; it goes no further and moves focus nowhere else.
            .on_context_menu(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.open_menu(id, event.position, Some(event.clone()), window, cx);
            }))
            .action(inert("zone-split-right-press", split_right).hit_target(HitName::ZoneSplitRight(id).to_string()))
            .action(inert("zone-split-down-press", split_down).hit_target(HitName::ZoneSplitDown(id).to_string()))
            .action(inert("zone-close-press", close).hit_target(HitName::ZoneClose(id).to_string()));

        let laid_out = self.laid_out.clone();
        scoped(
            card.header(header)
                .ring(ring)
                // The header can't be wrapped (the card lays it out), so its
                // painted bounds are recorded as they are laid out.
                .on_header_bounds(move |bounds, window, cx| {
                    laid_out.borrow_mut().headers.insert(id, bounds);
                    record_hit_target(&HitName::ZoneHeader(id).to_string(), bounds, window, cx);
                })
                .child(view)
                .into_any_element(),
        )
    }
}

impl Render for ZoneTreeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tree = self.tree.clone();
        // Headers are recorded again as this frame lays them out.
        self.laid_out.borrow_mut().headers.clear();
        // The window's set, for what round and on the cards keeps the
        // window's colours whatever scope a zone is drawn in.
        let tokens = cx.window_theme();
        let content = self.render_tree(&tree, &tokens, window, cx);
        let laid_out = self.laid_out.clone();
        div()
            .on_children_prepainted(move |bounds, _, _| laid_out.borrow_mut().tree = bounds.first().copied())
            .id("zone-tree")
            .key_context("ZoneTree")
            .track_focus(&self.focus_handle)
            .on_modifiers_changed(cx.listener(|this, e: &gpui::ModifiersChangedEvent, window, cx| {
                let position = window.mouse_position();
                for view in this.zones.values().filter_map(|zone| zone.content.terminal_view()) {
                    view.update(cx, |view, cx| view.modifiers_changed(position, e.modifiers, cx));
                }
            }))
            .on_action(cx.listener(Self::split_terminal_right))
            .on_action(cx.listener(Self::split_terminal_down))
            .on_action(cx.listener(Self::split_agent_right))
            .on_action(cx.listener(Self::split_agent_down))
            .on_action(cx.listener(Self::split_right_with_profile))
            .on_action(cx.listener(Self::split_down_with_profile))
            .on_action(cx.listener(Self::close_active_zone))
            .on_action(cx.listener(Self::open_zone_menu))
            .on_action(cx.listener(Self::focus_left))
            .on_action(cx.listener(Self::focus_right))
            .on_action(cx.listener(Self::focus_up))
            .on_action(cx.listener(Self::focus_down))
            // A press anywhere in the tab is pointer input: the zone it
            // focuses shows no ring. It goes on to whatever was pressed.
            .capture_any_mouse_down(|_, window, cx| brindle_ui::set_modality(window, Modality::Pointer, cx))
            .relative()
            .size_full()
            .p(px(ZONE_GAP))
            .bg(tokens.background)
            .child(content)
    }
}

/// A zone's name: its title, or `Zone` while it has none.
pub fn zone_name(title: &str) -> SharedString {
    match title.trim() {
        "" => "Zone".into(),
        title => SharedString::from(title.to_string()),
    }
}

/// A zone's node: a group named by [`zone_name`].
pub fn zone_semantics(title: &str) -> Semantics {
    Semantics::new(Role::Group).name(zone_name(title))
}

/// The gap between a split's halves: a splitter across the split's axis
/// (a side-by-side split's line runs top to bottom, so it is vertical).
pub fn splitter_semantics(axis: SplitAxis) -> Semantics {
    let orientation = match axis {
        SplitAxis::Horizontal => Orientation::Vertical,
        SplitAxis::Vertical => Orientation::Horizontal,
    };
    Semantics::new(Role::Splitter).orientation(orientation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    /// A zone is a group named by its title, `Zone` while it has none; a
    /// split's gap is a splitter across its axis.
    #[test]
    fn zones_and_splitters_read_their_title_and_axis() {
        let s = zone_semantics("vim");
        assert_eq!((s.role, s.name.as_deref()), (Role::Group, Some("vim")));
        assert_eq!(zone_name("  "), "Zone");
        assert_eq!(splitter_semantics(SplitAxis::Horizontal).orientation, Some(Orientation::Vertical));
        assert_eq!(splitter_semantics(SplitAxis::Vertical).orientation, Some(Orientation::Horizontal));
        assert_eq!(splitter_semantics(SplitAxis::Vertical).role, Role::Splitter);
    }

    /// A config of `profiles` (name, agent?), `default` the default's name.
    fn kinds_config(profiles: &[(&str, bool)], default: Option<&str>) -> Config {
        let profiles = profiles
            .iter()
            .map(|(name, agent)| {
                let kind = if *agent { "type = \"agent\"\ncommand = \"agent\"\n" } else { "" };
                format!("[[profiles]]\nname = \"{name}\"\n{kind}\n")
            })
            .collect::<String>();
        let default = default.map(|name| format!("default_profile = \"{name}\"\n")).unwrap_or_default();
        Config::parse(&format!("{default}{profiles}")).expect("the test config").config
    }

    fn run(name: &str, nth: usize) -> SplitChoice {
        SplitChoice::Run(ProfileKey { name: name.into(), nth })
    }

    /// Each rule of `split_choice`, for each kind: the zone's own profile,
    /// its profile gone or of the other kind, the default of the kind, the
    /// only one of the kind, several, none.
    #[test]
    fn a_split_runs_the_first_profile_its_rules_give() {
        use ProfileKind::{Agent, Terminal};
        let config = kinds_config(&[("Shell", false), ("Work", false), ("Claude", true)], Some("Shell"));
        assert_eq!(split_choice(Terminal, Some(1), &config), run("Work", 0), "the zone's own profile");
        assert_eq!(split_choice(Agent, Some(2), &config), run("Claude", 0), "an agent zone's own profile");
        assert_eq!(split_choice(Terminal, None, &config), run("Shell", 0), "its profile gone: the default");
        assert_eq!(split_choice(Terminal, Some(2), &config), run("Shell", 0), "of the other kind: the default");
        assert_eq!(split_choice(Agent, Some(0), &config), run("Claude", 0), "the only agent profile");
        let config = kinds_config(&[("Shell", false), ("Claude", true), ("Codex", true)], Some("Shell"));
        let keys = |names: &[&str]| names.iter().map(|n| ProfileKey { name: (*n).into(), nth: 0 }).collect();
        assert_eq!(split_choice(Agent, Some(0), &config), SplitChoice::Ask(keys(&["Claude", "Codex"])), "several");
        assert_eq!(split_choice(Agent, Some(2), &config), run("Codex", 0), "several, the zone's own first");
        let config = kinds_config(&[("Claude", true), ("Shell", false), ("Work", false)], Some("Claude"));
        assert_eq!(split_choice(Terminal, Some(0), &config), SplitChoice::Ask(keys(&["Shell", "Work"])));
        let config = kinds_config(&[("Shell", false), ("Work", false), ("Claude", true)], Some("Work"));
        assert_eq!(split_choice(Terminal, Some(2), &config), run("Work", 0), "the default of the kind");
        let config = kinds_config(&[("Shell", false)], None);
        assert_eq!(split_choice(Agent, Some(0), &config), SplitChoice::Refused(SplitRefusal::NoProfileOfKind(Agent)));
        assert_eq!(SplitRefusal::NoProfileOfKind(Agent).text(), "no agent profile to split with");
        let config = kinds_config(&[("Claude", true)], None);
        assert_eq!(split_choice(Terminal, Some(0), &config), SplitChoice::Refused(SplitRefusal::NoProfileOfKind(Terminal)));
    }

    #[test]
    fn split_with_profile_lists_every_profile_the_default_first() {
        let config = kinds_config(&[("Shell", false), ("Claude", true), ("Work", false)], Some("Work"));
        let names: Vec<String> = split_profile_choices(&config).into_iter().map(|key| key.name).collect();
        assert_eq!(names, ["Work", "Shell", "Claude"]);
    }

    /// The header menu's items, labelled from the actions table, with the
    /// split items disabled where the zone is too small for them (the
    /// spec's "Too small to split": all disabled, Close Zone enabled) and
    /// a kind's where the config has no profile of it ("No agent profile").
    #[test]
    fn zone_menu_items() {
        let all = MenuSplits { right: true, down: true, terminal: true, agent: true };
        let menu_of = |rows: Vec<ActionRow>| {
            let shortcuts: Vec<Option<gpui::SharedString>> = rows
                .iter()
                .map(|row| row.action().filter(|a| a.partial_eq(&CloseZone)).map(|_| "ctrl-shift-x".into()))
                .collect();
            ActionMenu::new(rows, &shortcuts)
        };
        let describe = |splits| {
            let menu = menu_of(zone_menu_rows(splits));
            menu.entries
                .iter()
                .map(|e| match e.item() {
                    None => "-".to_string(),
                    Some(item) if item.disabled => format!("[{}]", item.label),
                    Some(item) => item.label.to_string(),
                })
                .collect::<Vec<_>>()
                .join("|")
        };
        assert_eq!(
            describe(all),
            "Split Terminal Right|Split Terminal Down|Split Agent Right|Split Agent Down\
             |Split Right With Profile…|Split Down With Profile…|-|Close Zone"
        );
        assert_eq!(
            describe(MenuSplits { right: false, ..all }),
            "[Split Terminal Right]|Split Terminal Down|[Split Agent Right]|Split Agent Down\
             |[Split Right With Profile…]|Split Down With Profile…|-|Close Zone"
        );
        assert_eq!(
            describe(MenuSplits { down: false, ..all }),
            "Split Terminal Right|[Split Terminal Down]|Split Agent Right|[Split Agent Down]\
             |Split Right With Profile…|[Split Down With Profile…]|-|Close Zone"
        );
        assert_eq!(
            describe(MenuSplits { right: false, down: false, ..all }),
            "[Split Terminal Right]|[Split Terminal Down]|[Split Agent Right]|[Split Agent Down]\
             |[Split Right With Profile…]|[Split Down With Profile…]|-|Close Zone"
        );
        assert_eq!(
            describe(MenuSplits { agent: false, ..all }),
            "Split Terminal Right|Split Terminal Down|[Split Agent Right]|[Split Agent Down]\
             |Split Right With Profile…|Split Down With Profile…|-|Close Zone"
        );
        assert_eq!(
            describe(MenuSplits { terminal: false, ..all }),
            "[Split Terminal Right]|[Split Terminal Down]|Split Agent Right|Split Agent Down\
             |Split Right With Profile…|Split Down With Profile…|-|Close Zone"
        );
        let menu = menu_of(zone_menu_rows(MenuSplits { down: false, ..all }));
        assert!(menu.action(0).is_some_and(|a| a.partial_eq(&SplitTerminalRight)));
        assert!(menu.action(1).is_none(), "a disabled split runs nothing");
        assert!(menu.action(2).is_some_and(|a| a.partial_eq(&SplitAgentRight)));
        assert!(menu.action(4).is_some_and(|a| a.partial_eq(&SplitRightWithProfile)));
        assert!(menu.action(7).is_some_and(|a| a.partial_eq(&CloseZone)));
        assert_eq!(menu.entries[7].item().and_then(|i| i.shortcut.clone()), Some("ctrl-shift-x".into()));
    }

    /// A zone's header buttons split it as its own kind.
    #[test]
    fn a_zones_buttons_split_as_its_kind() {
        let (right, down) = split_actions(ProfileKind::Terminal);
        assert!(right.partial_eq(&SplitTerminalRight) && down.partial_eq(&SplitTerminalDown));
        let (right, down) = split_actions(ProfileKind::Agent);
        assert!(right.partial_eq(&SplitAgentRight) && down.partial_eq(&SplitAgentDown));
    }

    #[test]
    fn minimum_split_size_and_describe_zones() {
        let cw = px(8.0);
        let lh = px(16.0);
        let pad = px(4.0);
        // The split math counts the card's real border and header.
        assert_eq!(px(ZONE_HEADER_HEIGHT), brindle_ui::CARD_HEADER_HEIGHT);
        assert_eq!(brindle_ui::CARD_BORDER, px(1.0));
        // Min terminal is 10*8 + 2*4 = 88px wide (MIN_COLS columns), 2*16 + 2*4 = 40px high.
        // With the card's 1px border and its header (28px), each zone card
        // needs >= 90px wide and >= 70px high.
        // Horizontal split needs width >= 2 * 90 + 6 (gap) = 186px, height >= 70px.
        // Vertical split needs width >= 90px, height >= 2 * 70 + 6 = 146px.
        assert_eq!(MIN_COLS, 10);
        assert!(can_split_zone(size(px(186.0), px(70.0)), false, SplitAxis::Horizontal, pad, cw, lh));
        assert!(!can_split_zone(size(px(185.0), px(70.0)), false, SplitAxis::Horizontal, pad, cw, lh));
        assert!(!can_split_zone(size(px(300.0), px(69.0)), false, SplitAxis::Horizontal, pad, cw, lh));

        assert!(can_split_zone(size(px(90.0), px(146.0)), true, SplitAxis::Vertical, pad, cw, lh));
        assert!(!can_split_zone(size(px(90.0), px(145.0)), true, SplitAxis::Vertical, pad, cw, lh));
        assert!(!can_split_zone(size(px(89.0), px(146.0)), true, SplitAxis::Vertical, pad, cw, lh));

        // The spec's "Card chrome counts": a zone exactly as wide as two
        // minimum grids plus their padding (2 * 88), but not the gap and the
        // borders, can't split right; the same tall enough can't split down.
        assert!(!can_split_zone(size(px(176.0), px(500.0)), true, SplitAxis::Horizontal, pad, cw, lh));
        assert!(!can_split_zone(size(px(500.0), px(2.0 * (40.0 + 28.0))), true, SplitAxis::Vertical, pad, cw, lh));

        // describe_zone_tree is empty for 1 zone and prints normalized rects for 2+ zones.
        let z1 = ZoneId(1);
        let z2 = ZoneId(2);
        let mut tree = ZoneTree::new(z1);
        assert_eq!(describe_zone_tree(&tree, z1, |_| None), "");

        tree.split(z1, SplitAxis::Horizontal, z2);
        let shell = |_| Some(ZoneLine { kind: ProfileKind::Terminal, profile: "Shell", host: &Host::Local });
        assert_eq!(
            describe_zone_tree(&tree, z2, shell),
            "--- zones count=2 active=2\n--- zone id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"\n\
             --- zone id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Shell\" active\n"
        );
    }

    /// The zone lines' kinds, profiles (escaped onto the line) and remote
    /// hosts: an SSH host as `ssh:NAME`, a container as `ENGINE:NAME`, and
    /// no `host=` on this machine.
    #[test]
    fn zone_lines_name_each_zones_kind_profile_and_host() {
        use crate::config::RemoteTarget;
        let (z1, z2, z3) = (ZoneId(1), ZoneId(2), ZoneId(3));
        let mut tree = ZoneTree::new(z1);
        tree.split(z1, SplitAxis::Horizontal, z2);
        tree.split(z2, SplitAxis::Vertical, z3);
        let a8 = Host::named(
            "A8",
            RemoteTarget::Ssh { host: "A8".into(), user: Some("me".into()), port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let devbox = Host::named(
            "devbox",
            RemoteTarget::Container { engine: "docker".into(), container: "devbox".into(), user: None },
        );
        let lines = |id: ZoneId| {
            Some(match id.0 {
                1 => ZoneLine { kind: ProfileKind::Terminal, profile: "Shell \"main\"", host: &Host::Local },
                2 => ZoneLine { kind: ProfileKind::Agent, profile: "Claude", host: &a8 },
                _ => ZoneLine { kind: ProfileKind::Terminal, profile: "Box", host: &devbox },
            })
        };
        assert_eq!(
            describe_zone_tree(&tree, z2, lines),
            "--- zones count=3 active=2\n\
             --- zone id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell \\\"main\\\"\"\n\
             --- zone id=2 rect=0.5,0,0.5,0.5 kind=agent profile=\"Claude\" host=\"ssh:me@A8\" active\n\
             --- zone id=3 rect=0.5,0.5,0.5,0.5 kind=terminal profile=\"Box\" host=\"docker:devbox\"\n"
        );
    }

    /// Zone badge lines: none for one zone (it has no header), else one per
    /// zone with a badge, the active one first.
    #[test]
    fn zone_badge_lines_put_the_active_zone_first() {
        use crate::terminal::context::{Contexts, parse};
        let badge = |payload: &[u8]| {
            let mut contexts = Contexts::default();
            contexts.apply(parse(payload).unwrap());
            contexts.notable()
        };
        let root = badge(b"start=a;type=elevate;targetuser=root");
        let web = badge(b"start=c;type=container;container=web");
        assert_eq!(describe_zone_badges([(ZoneId(1), root.as_ref())], ZoneId(1)), "");
        let zones = [(ZoneId(3), web.as_ref()), (ZoneId(1), root.as_ref()), (ZoneId(2), None)];
        assert_eq!(
            describe_zone_badges(zones, ZoneId(3)),
            "--- badge zone=3 kind=elsewhere label=\"web\" draw=text\n\
             --- badge zone=1 kind=privileged label=\"root\" draw=icon\n"
        );
        assert_eq!(describe_zone_badges(zones, ZoneId(2)).lines().count(), 2);
    }

    /// The user's decision: a privileged context is a warning icon in the
    /// theme's yellow, its target user only in the tooltip; the others keep
    /// their muted label and have no tooltip. The dump says which.
    #[test]
    fn a_privileged_badge_draws_as_a_warning_icon() {
        use crate::terminal::context::{Contexts, parse};
        use brindle_ui::BadgeContent;
        let badge = |payload: &[u8]| {
            let mut contexts = Contexts::default();
            contexts.apply(parse(payload).unwrap());
            contexts.notable().unwrap()
        };
        let theme = crate::theme::builtin_theme("tokyo-night").unwrap();
        let root = badge(b"start=a;type=elevate;targetuser=root");
        let drawn = ui_badge(&root, &theme);
        assert_eq!(drawn.content(), &BadgeContent::Icon(Icon::TriangleAlert));
        assert_eq!(drawn.color(), Some(theme.badge_color(BadgeKind::Privileged)));
        assert_eq!(drawn.tooltip_text().map(|text| text.as_ref()), Some("Running as root"));
        assert_eq!(describe_badge(&root), "kind=privileged label=\"root\" draw=icon");
        let chpriv = badge(b"start=b;type=chpriv;targetuser=postgres");
        assert_eq!(BadgeDraw::of(chpriv.kind()), BadgeDraw::Icon);
        assert_eq!(ui_badge(&chpriv, &theme).tooltip_text().map(|text| text.as_ref()), Some("Running as postgres"));

        let web = badge(b"start=c;type=container;container=web");
        let drawn = ui_badge(&web, &theme);
        assert_eq!(drawn.content(), &BadgeContent::Label("web".into()));
        assert_eq!(drawn.color(), Some(theme.badge_color(BadgeKind::Elsewhere)));
        assert_eq!(drawn.tooltip_text(), None);
        assert_eq!(describe_badge(&web), "kind=elsewhere label=\"web\" draw=text");
    }

    /// A tab of one agent zone (task 6.1): no terminal paths, the agent's
    /// title and status, its directory, a record while its session is
    /// open, and a close ending the session.
    #[test]
    fn an_agent_zone_answers_every_question_without_a_terminal() {
        use crate::agent::test_support::{Call, Zone, app, ready, settle};
        let mut app = app();
        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let profile = Profile::default_shell();
        let spec = ZoneSpec { profile, host: Host::Local, theme: Theme::default(), font_size: None };
        let (view, cx) = app.add_window_view(|window, cx| ZoneTreeView::new(spec, ZoneStart::Agent(agent), Starts::Server, window, cx));
        let mut zone = zone;
        zone.feed(&[ready()]);
        settle(cx);
        view.update(cx, |view, cx| {
            assert!(view.active_terminal_view().is_none());
            assert!(view.active_terminal(cx).is_none());
            assert!(view.terminals(cx).is_empty());
            let content = view.active_content().expect("the agent zone");
            assert!(content.terminal_view().is_none());
            // The agent's profile's name, not the agent's own.
            assert_eq!(content.title("Shell", cx).as_ref(), "Fake");
            assert_eq!(content.working_directory(cx), None);
            assert!(!content.unrecorded(cx), "an open session is recorded");
            assert_eq!(view.zone_records(cx).len(), 1);
            let (_, progress, badge) = content.status(cx);
            assert!(progress.is_none() && badge.is_none());
        });
        view.update(cx, |view, cx| view.shutdown_all(cx));
        assert_eq!(zone.take_calls(), vec![Call::Close]);
    }

    use std::cell::Cell;

    use crate::agent::close::describe_busy;

    /// Puts `toml`'s config in the test app's settings.
    fn use_config(cx: &mut gpui::TestAppContext, toml: &str) {
        let config = Config::parse(toml).expect("the test config").config;
        cx.update(|cx| {
            cx.set_global(Settings::new(config, crate::config::ConfigReport::default(), Vec::new(), Settings::unused_config_path()))
        });
    }

    /// Whether each split item of a zone menu is enabled.
    fn split_items(rows: &[ActionRow]) -> Vec<bool> {
        rows.iter()
            .filter_map(|row| match row {
                ActionRow::Item { action, enabled } if action.name() != CloseZone.name() => Some(*enabled),
                ActionRow::Item { .. } | ActionRow::Separator => None,
            })
            .collect()
    }

    /// A tab of one zone in a test window, and the split items of every
    /// menu it asks for.
    struct Tab {
        view: Entity<ZoneTreeView>,
        cx: &'static mut gpui::VisualTestContext,
        menus: Rc<RefCell<Vec<Vec<bool>>>>,
        /// The token set each menu request carried.
        menu_sets: Rc<RefCell<Vec<Option<Tokens>>>>,
        exited: Rc<Cell<bool>>,
        _subscriptions: Vec<Subscription>,
    }

    impl Tab {
        fn new(app: &mut gpui::TestAppContext, profile: Profile, start: impl FnOnce(&mut App) -> ZoneStart) -> Self {
            Self::themed(app, profile, Theme::default(), start)
        }

        /// A tab whose theme (its profile's) is `theme`.
        fn themed(
            app: &mut gpui::TestAppContext,
            profile: Profile,
            theme: Theme,
            start: impl FnOnce(&mut App) -> ZoneStart,
        ) -> Self {
            let start = app.update(start);
            let spec = ZoneSpec { profile, host: Host::Local, theme, font_size: None };
            let (view, cx) = app.add_window_view(|window, cx| ZoneTreeView::new(spec, start, Starts::Server, window, cx));
            let cx: &'static mut gpui::VisualTestContext = Box::leak(Box::new(cx.clone()));
            let (menus, exited) = (Rc::<RefCell<Vec<Vec<bool>>>>::default(), Rc::new(Cell::new(false)));
            let menu_sets = Rc::<RefCell<Vec<Option<Tokens>>>>::default();
            let subscriptions = cx.update(|_, cx| {
                let menus = menus.clone();
                let menu_sets = menu_sets.clone();
                let exited = exited.clone();
                vec![
                    cx.subscribe(&view, move |_, request: &ZoneMenuRequest, _| {
                        menus.borrow_mut().push(split_items(&request.rows));
                        menu_sets.borrow_mut().push(request.tokens);
                    }),
                    cx.subscribe(&view, move |_, event: &TerminalEvent, _| {
                        if matches!(event, TerminalEvent::Exited) {
                            exited.set(true);
                        }
                    }),
                ]
            });
            Self { view, cx, menus, menu_sets, exited, _subscriptions: subscriptions }
        }

        /// The only zone's scope and card look, and the set the menu it
        /// asks for carries, with `window` as the window's set.
        fn look(&mut self, window: &Tokens) -> (Option<Tokens>, CardColors, Option<Tokens>) {
            let window = *window;
            let (scope, colors) = self.view.read_with(self.cx, |view, _| {
                let (colors, scope) = view.leaf_look(view.active, &window);
                (scope, colors)
            });
            self.view.update_in(self.cx, |view, window, cx| view.open_menu(view.active, Point::default(), None, window, cx));
            let menu = self.menu_sets.borrow_mut().pop().expect("the zone asked for its menu");
            (scope, colors, menu)
        }

        /// Which of the active zone's menu's six split items are enabled.
        fn splits(&mut self) -> Vec<bool> {
            let view = self.view.clone();
            view.update_in(self.cx, |view, window, cx| view.open_menu(view.active, Point::default(), None, window, cx));
            self.menus.borrow_mut().pop().expect("the zone asked for its menu")
        }

        /// Whether the active zone's header button splitting it as `kind`
        /// is enabled.
        fn button(&mut self, kind: ProfileKind) -> bool {
            self.view.read_with(self.cx, |view, cx| view.can_split_with(view.active, kind, cx))
        }

        fn zones(&mut self) -> usize {
            self.view.read_with(self.cx, |view, _| view.zones.len())
        }
    }

    /// A zone splits by the config's profiles, not by its own: an agent
    /// zone whose profile is gone, in a config with the agent profile
    /// `Other`, has every split enabled (the spec's "Agent tab without its
    /// agent profile"); with no agent profile in the config its agent
    /// items and its own button are disabled, and Split Agent Right says
    /// why on the window's notice line and starts nothing ("No agent
    /// profile"). Its size isn't known yet, so it fits either way.
    #[test]
    fn a_zone_splits_by_the_configs_profiles_not_its_own() {
        use crate::agent::test_support::{Zone, app};
        let mut app = app();
        use_config(
            &mut app,
            "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Other\"\ntype = \"agent\"\ncommand = \"fake\"\n",
        );
        let gone = Profile { name: "Gone".into(), ..Profile::default_shell() };
        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let mut tab = Tab::new(&mut app, gone.clone(), |_| ZoneStart::Agent(agent));
        assert_eq!(tab.splits(), vec![true; 6]);
        assert!(tab.button(ProfileKind::Agent) && tab.button(ProfileKind::Terminal));

        use_config(&mut app, "[[profiles]]\nname = \"Shell\"\n");
        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let mut tab = Tab::new(&mut app, gone, |_| ZoneStart::Agent(agent));
        assert_eq!(tab.splits(), vec![true, true, false, false, true, true]);
        assert!(!tab.button(ProfileKind::Agent), "an agent zone's own button");
        let refused = Rc::<RefCell<Vec<SplitRefusal>>>::default();
        let _refused = tab.cx.update(|_, cx| {
            let refused = refused.clone();
            cx.subscribe(&tab.view, move |_, SplitRefused(why): &SplitRefused, _| refused.borrow_mut().push(why.clone()))
        });
        tab.view.update_in(tab.cx, |view, window, cx| view.split_agent_right(&SplitAgentRight, window, cx));
        assert_eq!(*refused.borrow(), [SplitRefusal::NoProfileOfKind(ProfileKind::Agent)]);
        assert_eq!(refused.borrow()[0].text(), "no agent profile to split with");
        assert_eq!(tab.zones(), 1, "no zone was started");
    }

    /// The audit's `zones-login-no-split` (OpenSpec change `e2e-move-down`,
    /// task 2.6): in a terminal login's zone beside its agent zone, the
    /// four split keys and both Split … With Profile… split nothing, ask
    /// nothing and refuse nothing on the notice line, and its menu and
    /// buttons offer no split; two zones remain, focus on the login zone.
    /// The same key in the agent zone asks, so the keys reach the splits.
    /// The login zone is a message terminal put beside the agent zone as
    /// `open_login_zone` puts its own, `login_for` naming the agent zone;
    /// the zone the agent's terminal login opens, its start the window's
    /// `Starts`, is `workspace`'s `a_terminal_logins_zone_splits_with_nothing`.
    #[test]
    fn a_terminal_logins_zone_splits_with_nothing() {
        use crate::agent::test_support::{Zone, app, settle};
        let mut app = app();
        // Terminal splits ask (two terminal profiles, the default an agent
        // profile), so nothing here would start a program if a split ran.
        use_config(
            &mut app,
            "default_profile = \"Fake\"\n\n[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Work\"\n\n\
             [[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n",
        );
        let fake = app.update(|cx| {
            let config = &Settings::get(cx).config;
            config.profiles[config.profile_index("Fake").expect("the agent profile")].clone()
        });
        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let mut tab = Tab::new(&mut app, fake.clone(), |_| ZoneStart::Agent(agent));
        settle(tab.cx);
        let agent_zone = tab.view.read_with(tab.cx, |view, _| view.active_id());
        let terminal = tab.cx.update(|_, cx| {
            let config = Settings::get(cx).config.clone();
            cx.new(|cx| Terminal::message("login", Theme::default(), &config, cx))
        });
        let spec = ZoneSpec { profile: fake, host: Host::Local, theme: Theme::default(), font_size: None };
        let login = tab.view.update_in(tab.cx, |view, window, cx| {
            let axis = super::login::login_axis(true);
            assert!(view.split_zone_with(agent_zone, axis, spec, ZoneStart::Terminal(terminal), window, cx));
            let login = view.active_id();
            view.zones.get_mut(&login).expect("the login zone").login_for = Some(agent_zone);
            login
        });
        settle(tab.cx);
        let tree = tab.view.read_with(tab.cx, |view, _| view.tree.clone());
        assert_eq!(tree.leaves(), [agent_zone, login]);

        let asked = Rc::<RefCell<Vec<ZoneId>>>::default();
        let refused = Rc::<RefCell<Vec<SplitRefusal>>>::default();
        let _events = tab.cx.update(|_, cx| {
            let (asked, refused) = (asked.clone(), refused.clone());
            vec![
                cx.subscribe(&tab.view, move |_, ask: &SplitAsk, _| asked.borrow_mut().push(ask.zone)),
                cx.subscribe(&tab.view, move |_, SplitRefused(why): &SplitRefused, _| refused.borrow_mut().push(why.clone())),
            ]
        });
        let focused = |tab: &mut Tab, id: ZoneId| {
            let view = tab.view.clone();
            tab.cx.update(|window, cx| view.read(cx).zones[&id].content.contains_focused(window, cx))
        };
        assert!(focused(&mut tab, login), "the login zone took focus");

        // The two that only ask first, then the terminal keys (which ask
        // here), then the agent keys (which would start the agent's own).
        type Step = (&'static str, fn(&mut Tab));
        let steps: [Step; 6] = [
            ("Split Right With Profile…", |tab| tab.cx.dispatch_action(SplitRightWithProfile)),
            ("Split Down With Profile…", |tab| tab.cx.dispatch_action(SplitDownWithProfile)),
            ("ctrl-shift-e", |tab| tab.cx.simulate_keystrokes("ctrl-shift-e")),
            ("ctrl-shift-o", |tab| tab.cx.simulate_keystrokes("ctrl-shift-o")),
            ("ctrl-shift-alt-e", |tab| tab.cx.simulate_keystrokes("ctrl-shift-alt-e")),
            ("ctrl-shift-alt-o", |tab| tab.cx.simulate_keystrokes("ctrl-shift-alt-o")),
        ];
        for (what, step) in steps {
            step(&mut tab);
            settle(tab.cx);
            assert!(asked.borrow().is_empty(), "{what} asked which profile for {:?}", asked.borrow());
            assert!(refused.borrow().is_empty(), "{what} said why on the notice line: {:?}", refused.borrow());
            let (now, active) = tab.view.read_with(tab.cx, |view, _| (view.tree.clone(), view.active_id()));
            assert_eq!((now, active), (tree.clone(), login), "{what} split the login zone");
            assert!(focused(&mut tab, login), "{what} took focus from the login zone");
        }
        assert_eq!(tab.zones(), 2);
        assert_eq!(tab.splits(), vec![false; 6], "its menu offers no split");
        assert!(!tab.button(ProfileKind::Terminal) && !tab.button(ProfileKind::Agent), "nor its buttons");
        let can_split = |tab: &mut Tab, id: ZoneId| {
            tab.view.update_in(tab.cx, |view, window, cx| {
                [SplitAxis::Horizontal, SplitAxis::Vertical].map(|axis| view.can_split(id, axis, window, cx))
            })
        };
        assert_eq!(can_split(&mut tab, login), [false, false]);
        assert_eq!(can_split(&mut tab, agent_zone), [true, true], "the agent zone can still be split");

        tab.view.update_in(tab.cx, |view, window, cx| view.focus_zone(agent_zone, window, cx));
        settle(tab.cx);
        tab.cx.simulate_keystrokes("ctrl-shift-e");
        settle(tab.cx);
        assert_eq!(*asked.borrow(), [agent_zone], "the agent zone's split asks");
    }

    /// The spec's "A profile theme unlike the window's" and "The ring and
    /// the status dot", at the view: an agent zone in a tab whose profile
    /// sets brindle-light is drawn in that theme's zone tokens, keeps the
    /// window's ring and asks for its menu in its set; a terminal zone gets
    /// no scope, no ring of its own and a menu in the window's set. A
    /// profile change brings the new theme's set.
    #[test]
    fn an_agent_zone_is_drawn_in_its_themes_zone_tokens_and_a_terminal_zone_in_none() {
        use crate::agent::test_support::{Zone, app};
        let mut app = app();
        let light = crate::theme::builtin_theme("brindle-light").unwrap();
        let window = app.update(|cx| cx.window_theme());
        assert_ne!(window, light.zone_tokens(), "the case needs a profile theme unlike the window's");

        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let mut tab = Tab::themed(&mut app, Profile::default_shell(), light.clone(), |_| ZoneStart::Agent(agent));
        let (scope, colors, menu) = tab.look(&window);
        assert_eq!(scope, Some(light.zone_tokens()));
        assert_eq!(colors.ring, Some(brindle_ui::focus_ring(&window)), "the ring is the window's");
        assert_eq!(colors.surround, Some(window.background));
        assert_eq!(colors.surface, light.card_colors().surface);
        assert_eq!(menu, Some(light.zone_tokens()));

        let dark = crate::theme::builtin_theme("tokyo-night").unwrap();
        tab.view.update(tab.cx, |view, cx| view.restyle(&|_| (dark.clone(), None), cx));
        assert_eq!(tab.look(&window).0, Some(dark.zone_tokens()), "a restyle refreshes the set");

        let mut terminal = Tab::themed(&mut app, Profile::default_shell(), light.clone(), |cx| {
            let config = Settings::get(cx).config.clone();
            ZoneStart::Terminal(cx.new(|cx| Terminal::message("shell", Theme::default(), &config, cx)))
        });
        let (scope, colors, menu) = terminal.look(&window);
        assert_eq!((scope, colors.ring, menu), (None, None, None));
    }

    /// An agent tab a launch opened (`brindle agent -p hi`, task 6.3) sends
    /// its first prompt once the agent is ready, and only then, once.
    #[test]
    fn a_launched_agent_tab_sends_its_first_prompt_once_ready() {
        use crate::agent::test_support::{Call, Zone, app, ready, settle};
        let mut app = app();
        let mut zone = Zone::new(Some("hi"), &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        settle(tab.cx);
        assert_eq!(zone.take_calls(), Vec::new(), "nothing before the agent is ready");
        zone.feed(&[ready()]);
        settle(tab.cx);
        assert_eq!(zone.take_calls(), vec![Call::Prompt("hi".into())]);
        zone.feed(&[ready()]);
        settle(tab.cx);
        assert_eq!(zone.take_calls(), Vec::new(), "sent once");
    }

    /// `agents-session-info` decision 8: a tab renamed by hand renames its
    /// active agent zone's conversation when the agent takes a title, and
    /// nothing is sent to one that doesn't, nor before it is ready.
    #[test]
    fn a_renamed_tab_renames_its_active_agents_conversation() {
        use crate::agent::test_support::{Call, Zone, app, ready, settle};
        use crate::agent::transcript::{Continuation, Conversation, Event};
        let conversation = |retitle| Event::Conversation {
            conversation: Conversation {
                id: "sess-1".into(),
                cwd: "/home/u/src".into(),
                continuation: Continuation::Resume,
                title: Some("Old".into()),
                usage: None,
                retitle,
                fork: false,
                details: Default::default(),
            },
        };
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        zone.feed(&[conversation(true)]);
        settle(tab.cx);
        tab.view.update(tab.cx, |view, cx| view.retitle_active("Build", cx));
        assert_eq!(zone.take_calls(), Vec::new(), "not before the agent is ready");
        zone.feed(&[ready()]);
        settle(tab.cx);
        tab.view.update(tab.cx, |view, cx| view.retitle_active("Build", cx));
        assert_eq!(zone.take_calls(), vec![Call::SetTitle("Build".into())]);
        tab.view.update(tab.cx, |view, cx| view.retitle_active("Old", cx));
        assert_eq!(zone.take_calls(), Vec::new(), "the conversation's title already");
        zone.feed(&[conversation(false)]);
        settle(tab.cx);
        tab.view.update(tab.cx, |view, cx| view.retitle_active("Build", cx));
        assert_eq!(zone.take_calls(), Vec::new(), "an agent that doesn't take a title");
    }

    /// Close Zone (its key and the header menu's item, both the
    /// `CloseZone` action) and the header's × (`request_close_zone`) on a
    /// working agent zone ask the window first and close nothing; on an
    /// idle one they close it at once, ending its session.
    #[test]
    fn closing_a_busy_agent_zone_asks_and_an_idle_one_closes_at_once() {
        use crate::agent::test_support::{Call, Zone, app, ready, settle};
        use crate::agent::transcript::{Event, TurnState};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        let asks = Rc::<RefCell<Vec<CloseZoneAsk>>>::default();
        let _asked = tab.cx.update(|_, cx| {
            let asks = asks.clone();
            cx.subscribe(&tab.view, move |_, ask: &CloseZoneAsk, _| asks.borrow_mut().push(ask.clone()))
        });
        zone.feed(&[ready(), Event::Turn { state: TurnState::Working }]);
        settle(tab.cx);

        // The action, as ctrl-shift-x and the header menu's item run it.
        tab.view.update_in(tab.cx, |view, window, cx| view.close_active_zone(&CloseZone, window, cx));
        // The header's ×.
        tab.view.update_in(tab.cx, |view, window, cx| view.request_close_zone(view.active, window, cx));
        let asked: Vec<_> = asks.borrow().iter().map(|ask| (ask.zone, describe_busy(&ask.busy))).collect();
        assert_eq!(asked, [(ZoneId(1), "1:working".to_string()), (ZoneId(1), "1:working".to_string())]);
        assert!(!tab.exited.get(), "nothing closed");
        assert!(!zone.take_calls().contains(&Call::Close), "the session wasn't ended");

        // Closing the whole tab would name it too.
        let closing = tab.view.read_with(tab.cx, |view, cx| view.closing(cx));
        assert!(matches!(close_plan(&closing), ClosePlan::Ask(busy) if describe_busy(&busy) == "1:working"));

        // Once the turn has ended, the same close is at once.
        zone.feed(&[Event::Turn { state: TurnState::Ended { stop: crate::agent::transcript::StopReason::EndTurn } }]);
        settle(tab.cx);
        tab.view.update_in(tab.cx, |view, window, cx| view.close_active_zone(&CloseZone, window, cx));
        assert_eq!(asks.borrow().len(), 2, "nothing more asked");
        assert!(tab.exited.get(), "the only zone closed, and the tab with it");
        assert_eq!(zone.take_calls(), vec![Call::Close]);
    }

    /// `agents-exit-command` 4.3: `/exit` (`AgentAsk::Close`) closes an idle
    /// agent zone as Close Zone does, ending its session and, as the tab's
    /// only zone, the tab; on a working one it asks first and closes nothing.
    #[test]
    fn exit_closes_an_idle_zone_and_asks_for_a_working_one() {
        use crate::agent::test_support::{Call, Zone, app, ready, settle};
        use crate::agent::transcript::{Event, StopReason, TurnState};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        let asks = Rc::<RefCell<Vec<CloseZoneAsk>>>::default();
        let _asked = tab.cx.update(|_, cx| {
            let asks = asks.clone();
            cx.subscribe(&tab.view, move |_, ask: &CloseZoneAsk, _| asks.borrow_mut().push(ask.clone()))
        });
        zone.feed(&[ready(), Event::Turn { state: TurnState::Working }]);
        settle(tab.cx);
        zone.agent.update(tab.cx, |agent, cx| agent.prompt("/exit", false, cx));
        settle(tab.cx);
        let asked: Vec<_> = asks.borrow().iter().map(|ask| (ask.zone, describe_busy(&ask.busy))).collect();
        assert_eq!(asked, [(ZoneId(1), "1:working".to_string())]);
        assert!(!tab.exited.get(), "nothing closed");
        assert!(zone.take_calls().is_empty(), "no prompt, no close");

        zone.feed(&[Event::Turn { state: TurnState::Ended { stop: StopReason::EndTurn } }]);
        settle(tab.cx);
        zone.agent.update(tab.cx, |agent, cx| agent.prompt("/exit", false, cx));
        settle(tab.cx);
        assert_eq!(asks.borrow().len(), 1, "nothing more asked");
        assert!(tab.exited.get(), "the only zone closed, and the tab with it");
        assert_eq!(zone.take_calls(), vec![Call::Close]);
    }

    /// A prompt on its way asks as a running turn does (OpenSpec change
    /// `agents-enter-while-sending`): `/exit`, Close Zone, closing the tab,
    /// and `/clear`, whose confirmation is the window's too.
    #[test]
    fn closing_or_clearing_asks_while_a_prompt_waits_for_its_answer() {
        use crate::agent::test_support::{Call, Zone, app, ready, settle};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        zone.clears.set(true);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        let asks = Rc::<RefCell<Vec<String>>>::default();
        let _asked = tab.cx.update(|_, cx| {
            let (closes, clears) = (asks.clone(), asks.clone());
            [
                cx.subscribe(&tab.view, move |_, ask: &CloseZoneAsk, _| closes.borrow_mut().push(format!("close {}", describe_busy(&ask.busy)))),
                cx.subscribe(&tab.view, move |_, ask: &ConversationAsk, _| {
                    if let ConversationAsk::ConfirmClear { busy, .. } = ask {
                        clears.borrow_mut().push(format!("clear {}", describe_busy(busy)));
                    }
                }),
            ]
        });
        zone.feed(&[ready()]);
        settle(tab.cx);
        for text in ["one", "/exit", "/clear"] {
            zone.agent.update(tab.cx, |agent, cx| agent.prompt(text, false, cx));
            settle(tab.cx);
        }
        tab.view.update_in(tab.cx, |view, window, cx| view.close_active_zone(&CloseZone, window, cx));
        assert_eq!(*asks.borrow(), ["close 1:working", "clear 1:working", "close 1:working"]);
        let closing = tab.view.read_with(tab.cx, |view, cx| view.closing(cx));
        assert!(matches!(close_plan(&closing), ClosePlan::Ask(busy) if describe_busy(&busy) == "1:working"));
        assert_eq!(zone.take_calls(), [Call::Prompt("one".into())], "nothing cleared or closed");

        zone.sink.reply(1, Ok(()));
        settle(tab.cx);
        zone.agent.update(tab.cx, |agent, cx| agent.prompt("/exit", false, cx));
        settle(tab.cx);
        assert!(tab.exited.get(), "answered, with no turn: closed at once");
    }

    /// A zone waiting on a permission request is busy too, and a terminal
    /// zone never is: what a tab's close names.
    #[test]
    fn a_tab_names_only_its_busy_agents() {
        use crate::agent::test_support::{Zone, app, ready, settle};
        use crate::agent::transcript::{Event, TurnState};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        zone.feed(&[ready(), Event::Turn { state: TurnState::Blocked }]);
        settle(tab.cx);
        let closing = tab.view.read_with(tab.cx, |view, cx| view.closing(cx));
        assert!(matches!(&closing[..], [Closing::Agent { name, .. }] if name == "Fake"));
        assert!(matches!(close_plan(&closing), ClosePlan::Ask(busy) if describe_busy(&busy) == "1:blocked"));

        let shell = Tab::new(&mut app, Profile::default_shell(), |cx| {
            let config = Settings::get(cx).config.clone();
            ZoneStart::Terminal(cx.new(|cx| Terminal::message("shell", Theme::default(), &config, cx)))
        });
        let closing = shell.view.read_with(shell.cx, |view, cx| view.closing(cx));
        assert_eq!(close_plan(&closing), ClosePlan::Now);
    }

    /// An agent zone's dot follows its activity, drops `done` once the
    /// user types into the prompt input, and shows nothing while idle: what
    /// the zone header draws and the tab's dot summarises.
    #[test]
    fn an_agent_zones_dot_follows_its_status_and_the_seen_rule() {
        use crate::agent::test_support::{Zone, app, ready, settle};
        use crate::agent::transcript::{Event, StopReason, TurnState};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent.clone()));
        let dot = |tab: &Tab| {
            tab.view.read_with(tab.cx, |view, cx| (view.zones[&view.active].status, view.status_summary(cx)))
        };
        zone.feed(&[ready()]);
        settle(tab.cx);
        assert_eq!(dot(&tab), (None, None), "idle shows no dot");
        zone.feed(&[Event::Turn { state: TurnState::Blocked }]);
        settle(tab.cx);
        assert_eq!(dot(&tab), (Some(State::Blocked), Some(State::Blocked)));
        zone.feed(&[Event::Turn { state: TurnState::Ended { stop: StopReason::EndTurn } }]);
        settle(tab.cx);
        assert_eq!(dot(&tab), (Some(State::Done), Some(State::Done)));
        tab.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.seen(cx)));
        settle(tab.cx);
        assert_eq!(dot(&tab), (None, None), "seen");
    }

    /// `agents-zone-attention` decision 3: a working agent zone makes its
    /// tab's face a spinner (`agent_working`), a terminal's zones never do;
    /// a tab of one zone has no header, so it lists no header spinner and
    /// doesn't want the motion clock for one.
    #[test]
    fn a_working_agent_spins_on_its_tabs_face() {
        use crate::agent::test_support::{Zone, app, ready, settle};
        use crate::agent::transcript::{Event, StopReason, TurnState};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent.clone()));
        let face = |tab: &Tab| {
            tab.view.read_with(tab.cx, |view, cx| {
                (mark(view.status_summary(cx), view.agent_working()), view.describe_spinners())
            })
        };
        zone.feed(&[ready(), Event::Turn { state: TurnState::Working }]);
        settle(tab.cx);
        assert_eq!(face(&tab), (Mark::Spinner, String::new()));
        let id = tab.view.entity_id();
        assert!(!tab.cx.update(|_, cx| Motion::wants(id, cx)), "no header to spin");
        zone.feed(&[Event::Turn { state: TurnState::Ended { stop: StopReason::EndTurn } }]);
        settle(tab.cx);
        assert_eq!(face(&tab), (Mark::Dot(State::Done), String::new()), "the green dot once the turn ends");

        let shell = Tab::new(&mut app, Profile::default_shell(), |cx| {
            let config = Settings::get(cx).config.clone();
            ZoneStart::Terminal(cx.new(|cx| Terminal::message("shell", Theme::default(), &config, cx)))
        });
        assert!(!shell.view.read_with(shell.cx, |view, _| view.agent_working()), "a terminal never spins");
    }

    /// A renamed profile reaches an agent zone whose agent hasn't named
    /// itself: its title follows the new name.
    #[test]
    fn an_agent_zones_title_follows_its_profiles_rename() {
        use crate::agent::test_support::{Zone, app, settle};
        let mut app = app();
        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        let renamed = Profile { name: "Renamed".into(), ..Profile::default_shell() };
        tab.view.update(tab.cx, |view, cx| {
            view.follow_profiles(&|_| Some(renamed.clone()));
            view.restyle(&|_| (Theme::default(), None), cx);
        });
        settle(tab.cx);
        let title = tab.view.read_with(tab.cx, |view, _| view.zones[&view.active].title.clone());
        assert_eq!(title.as_ref(), "Renamed");
        assert_eq!(tab.view.read_with(tab.cx, |view, _| view.profile_on(&Host::Local)), Some("Renamed".into()));
    }

    /// A mixed tab (`zones-mixed-tabs` decisions 1, 5, 6): a terminal zone
    /// of `Shell` on this machine beside an agent zone of `Fake` on a
    /// remote. Each zone is drawn in its own profile's theme (only the
    /// agent zone in a scope), titled by its own profile while its program
    /// names nothing, and counted on its own endpoint; the tab's theme (its
    /// face's) is the active zone's, and a reload restyles each zone from
    /// its own profile.
    #[test]
    fn a_mixed_tabs_zones_each_keep_their_own_profile() {
        use crate::agent::test_support::{Zone, app, settle};
        use crate::config::RemoteTarget;
        let mut app = app();
        let light = crate::theme::builtin_theme("brindle-light").unwrap();
        let dark = crate::theme::builtin_theme("tokyo-night").unwrap();
        let window_tokens = app.update(|cx| cx.window_theme());
        let remote = Host::named(
            "box",
            RemoteTarget::Ssh { host: "box".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let shell = Profile { name: "Shell".into(), ..Profile::default_shell() };
        let fake = Profile { name: "Fake".into(), ..Profile::default_shell() };
        let zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let terminal = app.update(|cx| {
            let config = Settings::get(cx).config.clone();
            cx.new(|cx| Terminal::message("", Theme::default(), &config, cx))
        });
        let (z1, z2) = (ZoneId(1), ZoneId(2));
        let mut tree = ZoneTree::new(z1);
        tree.split(z1, SplitAxis::Horizontal, z2);
        let zones = vec![
            (z1, ZoneSpec { profile: shell, host: Host::Local, theme: dark.clone(), font_size: None }, ZoneStart::Terminal(terminal)),
            (z2, ZoneSpec { profile: fake, host: remote.clone(), theme: light.clone(), font_size: None }, ZoneStart::Agent(agent)),
        ];
        let (view, cx) = app.add_window_view(|window, cx| ZoneTreeView::from_restored(tree, zones, z2, Starts::Server, window, cx));
        settle(cx);
        view.read_with(cx, |view, _| {
            let (first, first_scope) = view.leaf_look(z1, &window_tokens);
            let (second, second_scope) = view.leaf_look(z2, &window_tokens);
            assert_eq!(first.surface, dark.card_colors().surface, "the terminal zone in its profile's theme");
            assert_eq!(second.surface, light.card_colors().surface, "the agent zone in its profile's theme");
            assert_eq!((first_scope, second_scope), (None, Some(light.zone_tokens())));
            assert_eq!(view.active_theme(), light, "the tab's face is the active zone's");
            let titles: Vec<&str> = view.zones_in_order().iter().map(|zone| zone.title.as_ref()).collect();
            assert_eq!(titles, ["Shell", "Fake"]);
            assert_eq!(view.hosts(), [Host::Local, remote.clone()]);
            assert_eq!(view.profile_on(&Host::Local).as_deref(), Some("Shell"));
            assert_eq!(view.profile_on(&remote).as_deref(), Some("Fake"));
            assert_eq!(view.notifying_profile(), "Fake", "nothing notified: the active zone's");
        });
        view.update_in(cx, |view, window, cx| view.focus_zone(z1, window, cx));
        assert_eq!(view.read_with(cx, |view, _| view.active_theme()), dark, "the face follows the active zone");

        // A reload: each zone's profile gives its own look.
        view.update(cx, |view, cx| {
            view.restyle(&|profile| (if profile.name == "Shell" { light.clone() } else { dark.clone() }, None), cx);
        });
        view.read_with(cx, |view, _| {
            assert_eq!(view.leaf_look(z1, &window_tokens).0.surface, light.card_colors().surface);
            assert_eq!(view.leaf_look(z2, &window_tokens).1, Some(dark.zone_tokens()));
            assert_eq!(view.active_theme(), light);
        });
    }

    /// An agent zone whose agent exits stays open, its tab with it: the
    /// agent emits no `Exited`.
    #[test]
    fn an_agent_zone_stays_open_when_its_agent_exits() {
        use crate::agent::test_support::{Zone, app, ready, settle};
        let mut app = app();
        let mut zone = Zone::new(None, &mut app);
        let agent = zone.agent.clone();
        let mut tab = Tab::new(&mut app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        zone.feed(&[ready()]);
        zone.sink.exited(Some(0));
        settle(tab.cx);
        assert_eq!(tab.zones(), 1);
        assert!(!tab.exited.get(), "the tab didn't close");
        let unrecorded = tab.view.read_with(tab.cx, |view, cx| view.zones[&view.active].content.unrecorded(cx));
        assert!(unrecorded, "an ended session isn't recorded");
    }

    /// Zone progress lines: none for one zone (the tab's line says it),
    /// else one per zone with progress, the active one first.
    #[test]
    fn zone_progress_lines_put_the_active_zone_first() {
        use crate::terminal::progress::Percent;
        let normal = Some(Progress::Normal(Percent::clamped(30)));
        let paused = Some(Progress::Paused(Some(Percent::clamped(70))));
        assert_eq!(describe_zone_progress([(ZoneId(1), normal)], ZoneId(1)), "");
        let zones = [(ZoneId(3), paused), (ZoneId(1), normal), (ZoneId(2), None)];
        assert_eq!(
            describe_zone_progress(zones, ZoneId(3)),
            "--- progress zone=3 state=paused percent=70\n--- progress zone=1 state=normal percent=30\n"
        );
        assert_eq!(
            describe_zone_progress(zones, ZoneId(1)),
            "--- progress zone=1 state=normal percent=30\n--- progress zone=3 state=paused percent=70\n"
        );
    }

    // OpenSpec change `agents-zone-focus-and-scroll`, task 8.1: one press
    // rule for an agent zone.

    use crate::agent::test_support::{Call, Zone as AgentZone, added, agent as agent_entry, ready, settle, user};
    use crate::agent::transcript::{Entry, Event, PermissionKind, PermissionOption, TurnState};
    use gpui::{ClipboardItem, Modifiers, MouseButton};

    /// A tab of one agent zone fed `events`, its prompt focused.
    fn agent_tab(app: &mut gpui::TestAppContext, events: &[Event]) -> (AgentZone, Tab, Entity<AgentView>) {
        let mut zone = AgentZone::new(None, app);
        let agent = zone.agent.clone();
        let tab = Tab::new(app, Profile::default_shell(), |_| ZoneStart::Agent(agent));
        zone.feed(events);
        settle(tab.cx);
        let view = tab.view.read_with(tab.cx, |view, _| view.active_content().and_then(ZoneContent::agent_view).cloned());
        let view = view.expect("an agent zone");
        let prompt = view.read_with(tab.cx, |view, cx| view.focus_handle(cx));
        tab.cx.update(|window, cx| window.focus(&prompt, cx));
        settle(tab.cx);
        (zone, tab, view)
    }

    /// The agent zone's stop with focus, as the dump's focus line names it
    /// (`--- focus agent stop=…`); `None` reads `--- focus other` there.
    fn stop(tab: &mut Tab, view: &Entity<AgentView>) -> Option<String> {
        let view = view.clone();
        tab.cx.update(|window, cx| view.read(cx).focused_stop(window, cx))
    }

    fn click(tab: &mut Tab, selector: &'static str) {
        let at = tab.cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
        tab.cx.simulate_click(at, Modifiers::none());
        settle(tab.cx);
    }

    /// Where a pointer step naming `name` (without the `@`) presses in a
    /// frame drawn now, resolved as the runner resolves it
    /// (`pointer_hook::resolve`) in the tab's active zone. The tree is the
    /// window's root here, with no `Workspace` to clear the records as it
    /// renders, so this clears them before the one frame it draws.
    fn named(tab: &mut Tab, name: &str) -> gpui::Point<Pixels> {
        use crate::pointer_hook::{PointerAction, PointerStep, Recorded, resolve};
        let step = PointerStep::parse(&format!("@{name}"), PointerAction::Hover).unwrap_or_else(|why| panic!("@{name}: {why}"));
        let tree = tab.view.clone();
        tab.cx.update(|window, cx| {
            brindle_ui::enable_hit_targets(cx);
            brindle_ui::clear_hit_targets(window, cx);
            window.draw(cx).clear(cx);
            let recorded = brindle_ui::hit_targets(window, cx);
            let records: Vec<Recorded> =
                recorded.iter().filter_map(|record| Recorded::new(&record.name, record.bounds, record.hidden)).collect();
            let active = tree.read(cx).active;
            resolve(&records, &step.target, Some(active), None).unwrap_or_else(|miss| {
                let names: Vec<&str> = recorded.iter().map(|record| record.name.as_ref()).collect();
                panic!("@{name} missed ({}); recorded: {names:?}", miss.word())
            })
        })
    }

    /// A `--click @NAME` step: a move to the element, then a press and
    /// release of the left button there.
    fn press(tab: &mut Tab, name: &str) {
        let at = named(tab, name);
        tab.cx.simulate_mouse_move(at, None, Modifiers::none());
        tab.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        tab.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        settle(tab.cx);
    }

    fn type_text(tab: &mut Tab, text: &str) {
        tab.cx.simulate_input(text);
        settle(tab.cx);
    }

    fn draft(tab: &mut Tab, view: &Entity<AgentView>) -> String {
        let view = view.clone();
        tab.cx.update(|_, cx| view.read(cx).prompt().read(cx).text(cx).to_string())
    }

    fn conversation() -> Vec<Event> {
        vec![ready(), added(1, user("hi")), added(2, agent_entry("Hello there."))]
    }

    fn request() -> Entry {
        let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
        Entry::Permission {
            call: None,
            title: "Run cargo test?".into(),
            description: None,
            asks: None,
            options: vec![
                option("reject-once", "Reject", PermissionKind::RejectOnce),
                option("allow-once", "Allow once", PermissionKind::AllowOnce),
            ],
            outcome: None,
        }
    }

    #[test]
    fn a_press_on_a_messages_text_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let (_zone, mut tab, view) = agent_tab(&mut app, &conversation());
        click(&mut tab, "agent-message-content");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
        type_text(&mut tab, "more");
        assert_eq!(draft(&mut tab, &view), "more", "typing reaches the draft");
    }

    #[test]
    fn a_press_on_a_thoughts_label_opens_it_and_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let mut events = conversation();
        events.push(added(3, Entry::Thought { text: "hmm".into() }));
        let (zone, mut tab, view) = agent_tab(&mut app, &events);
        click(&mut tab, "trace-title");
        let open = zone.agent.read_with(tab.cx, |agent, _| {
            agent.model().blocks().iter().any(|b| matches!(b.body, crate::agent::model::BlockBody::Thought { open: true, .. }))
        });
        assert!(open, "the press opened it");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    #[test]
    fn a_press_on_a_tool_rows_line_opens_its_sheet_and_focuses_it() {
        use crate::agent::transcript::{ToolKind, ToolStatus};
        let mut app = crate::agent::test_support::app();
        let mut tool = Entry::tool("c1".into(), "Run".into(), ToolKind::Execute, ToolStatus::Completed);
        if let Entry::Tool { input, .. } = &mut tool {
            *input = Some("ls".into());
        }
        let mut events = conversation();
        events.push(added(3, tool));
        let (zone, mut tab, view) = agent_tab(&mut app, &events);
        click(&mut tab, "trace-title");
        let sheet = zone.agent.read_with(tab.cx, |agent, _| agent.model().sheet());
        assert_eq!(sheet, crate::agent::model::ZoneSheet::Tool { entry: crate::agent::transcript::EntryId(3) }, "the press opened its sheet");
        // Focus goes into the sheet (OpenSpec change
        // `agents-ui-reference-gaps`, decision 5).
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("sheet"));
    }

    #[test]
    fn a_press_on_a_messages_copy_button_copies_and_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let (_zone, mut tab, view) = agent_tab(&mut app, &conversation());
        tab.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
        // Over the agent's message (the last one drawn), its copy button shows.
        let message = tab.cx.debug_bounds("agent-message-content").expect("drawn");
        tab.cx.simulate_mouse_move(message.center(), None, Modifiers::none());
        tab.cx.update(|window, _| window.refresh());
        settle(tab.cx);
        click(&mut tab, "agent-message-copy");
        let copied = tab.cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("Hello there."));
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    #[test]
    fn a_press_on_the_earlier_row_keeps_the_prompt_focused() {
        use crate::agent::transcript::{PAGE_BYTES, StopReason, Transcript};
        let mut app = crate::agent::test_support::app();
        let (mut zone, mut tab, view) = agent_tab(&mut app, &[]);
        let mut server = Transcript::new();
        let mut events = vec![ready(), added(1, user("go"))];
        for n in 0..40u64 {
            events.push(added(n + 2, Entry::Thought { text: format!("{n} {}", "x".repeat(100 * 1024)) }));
        }
        events.push(Event::Turn { state: TurnState::Ended { stop: StopReason::EndTurn } });
        for event in &events {
            server.apply(event).unwrap();
        }
        zone.sink.replay(true);
        zone.sink.transcript(server.page(PAGE_BYTES).iter().map(Event::to_value).collect()).unwrap();
        zone.sink.replay(false);
        settle(tab.cx);
        click(&mut tab, "agent-earlier");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    #[test]
    fn a_right_press_on_a_message_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let (_zone, mut tab, view) = agent_tab(&mut app, &conversation());
        let at = tab.cx.debug_bounds("agent-message-content").expect("drawn").center();
        tab.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        tab.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        settle(tab.cx);
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    // `debug-pointer-hook`, task 5.2: the same presses by the names a
    // pointer step gives them (`--click @NAME`), each leaving focus where
    // the press rule puts it.

    /// `@entry:2+0.5,0.3`, on its text (the entry's centre is below the
    /// text's one line, by its footer): the prompt keeps focus and takes
    /// the typing.
    #[test]
    fn a_named_press_on_a_messages_text_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let (_zone, mut tab, view) = agent_tab(&mut app, &conversation());
        let text = tab.cx.debug_bounds("agent-message-content").expect("drawn");
        let entry = named(&mut tab, "entry:2");
        let at = named(&mut tab, "entry:2+0.5,0.3");
        assert!(text.contains(&at), "@entry:2+0.5,0.3 at {at:?} is past the text {text:?} (entry at {entry:?})");
        press(&mut tab, "entry:2+0.5,0.3");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
        type_text(&mut tab, "more");
        assert_eq!(draft(&mut tab, &view), "more", "typing reaches the draft");
    }

    /// `@thought:3` opens the thought, and the prompt keeps focus.
    #[test]
    fn a_named_press_on_a_thoughts_trigger_opens_it_and_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let mut events = conversation();
        events.push(added(3, Entry::Thought { text: "hmm".into() }));
        let (zone, mut tab, view) = agent_tab(&mut app, &events);
        press(&mut tab, "thought:3");
        let open = zone.agent.read_with(tab.cx, |agent, _| {
            agent.model().blocks().iter().any(|b| matches!(b.body, crate::agent::model::BlockBody::Thought { open: true, .. }))
        });
        assert!(open, "the press opened it");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    /// `@tool:3` opens the call's sheet, which takes focus (as the line's
    /// press does, `agents-ui-reference-gaps` decision 5), and escape gives
    /// it back to the prompt.
    #[test]
    fn a_named_press_on_a_tool_line_opens_its_sheet_and_escape_returns_to_the_prompt() {
        use crate::agent::transcript::{ToolKind, ToolStatus};
        let mut app = crate::agent::test_support::app();
        let mut tool = Entry::tool("c1".into(), "Run".into(), ToolKind::Execute, ToolStatus::Completed);
        if let Entry::Tool { input, .. } = &mut tool {
            *input = Some("ls".into());
        }
        let mut events = conversation();
        events.push(added(3, tool));
        let (zone, mut tab, view) = agent_tab(&mut app, &events);
        press(&mut tab, "tool:3");
        let sheet = zone.agent.read_with(tab.cx, |agent, _| agent.model().sheet());
        assert_eq!(sheet, crate::agent::model::ZoneSheet::Tool { entry: crate::agent::transcript::EntryId(3) });
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("sheet"));
        tab.cx.simulate_keystrokes("escape");
        settle(tab.cx);
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    /// `@earlier`, the Earlier row of a conversation whose first page left
    /// entries out: the prompt keeps focus.
    #[test]
    fn a_named_press_on_the_earlier_row_keeps_the_prompt_focused() {
        use crate::agent::transcript::{PAGE_BYTES, StopReason, Transcript};
        let mut app = crate::agent::test_support::app();
        let (mut zone, mut tab, view) = agent_tab(&mut app, &[]);
        let mut server = Transcript::new();
        let mut events = vec![ready(), added(1, user("go"))];
        for n in 0..40u64 {
            events.push(added(n + 2, Entry::Thought { text: format!("{n} {}", "x".repeat(100 * 1024)) }));
        }
        events.push(Event::Turn { state: TurnState::Ended { stop: StopReason::EndTurn } });
        for event in &events {
            server.apply(event).unwrap();
        }
        zone.sink.replay(true);
        zone.sink.transcript(server.page(PAGE_BYTES).iter().map(Event::to_value).collect()).unwrap();
        zone.sink.replay(false);
        settle(tab.cx);
        press(&mut tab, "earlier");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    /// `@scroll-to-bottom`, shown once shift-pageup left the end of a long
    /// conversation: back at the end, and the prompt keeps focus.
    #[test]
    fn a_named_press_on_scroll_to_bottom_returns_to_the_end_and_keeps_the_prompt_focused() {
        let mut app = crate::agent::test_support::app();
        let mut events = vec![ready(), added(1, user("go"))];
        for n in 0..20u64 {
            events.push(added(n + 2, agent_entry(&format!("{n} {}", "word ".repeat(600)))));
        }
        let (_zone, mut tab, view) = agent_tab(&mut app, &events);
        let follow = |tab: &mut Tab| view.read_with(tab.cx, |view, cx| view.scroller().read(cx).follow());
        assert_eq!(follow(&mut tab), brindle_ui::Follow::AtEnd);
        tab.cx.simulate_keystrokes("shift-pageup");
        settle(tab.cx);
        assert_eq!(follow(&mut tab), brindle_ui::Follow::Away, "shift-pageup left the end");
        press(&mut tab, "scroll-to-bottom");
        assert_eq!(follow(&mut tab), brindle_ui::Follow::AtEnd, "back at the end");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    #[test]
    fn a_press_from_a_permission_button_to_a_message_focuses_the_prompt() {
        let mut app = crate::agent::test_support::app();
        let mut events = conversation();
        events.extend([Event::Turn { state: TurnState::Working }, added(3, request())]);
        let (_zone, mut tab, view) = agent_tab(&mut app, &events);
        let reject = view.read_with(tab.cx, |view, _| view.permission_handle(crate::agent::transcript::EntryId(3), "reject-once").cloned());
        tab.cx.update(|window, cx| window.focus(&reject.expect("pending"), cx));
        settle(tab.cx);
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("permission:3:reject-once"));
        click(&mut tab, "agent-message-content");
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("prompt"));
    }

    #[test]
    fn escape_after_a_press_cancels_the_turn() {
        let mut app = crate::agent::test_support::app();
        let mut events = conversation();
        events.push(Event::Turn { state: TurnState::Working });
        let (zone, mut tab, _view) = agent_tab(&mut app, &events);
        zone.take_calls();
        click(&mut tab, "agent-message-content");
        tab.cx.simulate_keystrokes("escape");
        settle(tab.cx);
        assert_eq!(zone.take_calls(), [Call::Cancel]);
    }

    #[test]
    fn a_press_on_a_permission_button_answers_it() {
        let mut app = crate::agent::test_support::app();
        let mut events = conversation();
        events.extend([Event::Turn { state: TurnState::Working }, added(3, request())]);
        let (zone, mut tab, view) = agent_tab(&mut app, &events);
        zone.take_calls();
        // Half a second after it came (`agents-moved-request-guard`).
        tab.cx.executor().advance_clock(std::time::Duration::from_millis(500));
        click(&mut tab, "confirmation-button-0");
        assert_eq!(zone.take_calls(), [Call::Answer(3, Some("reject-once".into()))]);
        assert_eq!(stop(&mut tab, &view).as_deref(), Some("permission:3:reject-once"), "the button took focus");
    }

    #[test]
    fn a_press_into_an_inactive_agent_zone_focuses_its_prompt() {
        let mut app = crate::agent::test_support::app();
        let mut zone = AgentZone::new(None, &mut app);
        let agent = zone.agent.clone();
        let terminal = app.update(|cx| {
            let config = Settings::get(cx).config.clone();
            cx.new(|cx| Terminal::message("", Theme::default(), &config, cx))
        });
        let (z1, z2) = (ZoneId(1), ZoneId(2));
        let mut tree = ZoneTree::new(z1);
        tree.split(z1, SplitAxis::Horizontal, z2);
        let spec = || ZoneSpec { profile: Profile::default_shell(), host: Host::Local, theme: Theme::default(), font_size: None };
        let zones = vec![(z1, spec(), ZoneStart::Terminal(terminal)), (z2, spec(), ZoneStart::Agent(agent))];
        let (tree_view, cx) = app.add_window_view(|window, cx| ZoneTreeView::from_restored(tree, zones, z1, Starts::Server, window, cx));
        zone.feed(&conversation());
        settle(cx);
        let at = cx.debug_bounds("agent-message-content").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        settle(cx);
        let view = tree_view.read_with(cx, |view, _| view.zones[&z2].content.agent_view().cloned()).expect("an agent zone");
        assert_eq!(tree_view.read_with(cx, |view, _| view.active), z2, "the press made it the active zone");
        assert_eq!(cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).as_deref(), Some("prompt"));
    }

    /// OpenSpec change `agents-moved-request-guard`: a press held back in an
    /// inactive zone does nothing there either. Its zone stays inactive and
    /// focus stays where it is, until the request has been there half a
    /// second.
    #[test]
    fn a_press_held_back_leaves_an_inactive_agent_zone_inactive() {
        let mut app = crate::agent::test_support::app();
        // A working agent's mark in the zone's header is in its colours.
        app.update(|cx| Settings::set_ui_theme(&Theme::default(), cx));
        let mut zone = AgentZone::new(None, &mut app);
        let agent = zone.agent.clone();
        let terminal = app.update(|cx| {
            let config = Settings::get(cx).config.clone();
            cx.new(|cx| Terminal::message("", Theme::default(), &config, cx))
        });
        let (z1, z2) = (ZoneId(1), ZoneId(2));
        let mut tree = ZoneTree::new(z1);
        tree.split(z1, SplitAxis::Horizontal, z2);
        let spec = || ZoneSpec { profile: Profile::default_shell(), host: Host::Local, theme: Theme::default(), font_size: None };
        let zones = vec![(z1, spec(), ZoneStart::Terminal(terminal)), (z2, spec(), ZoneStart::Agent(agent))];
        let (tree_view, cx) = app.add_window_view(|window, cx| ZoneTreeView::from_restored(tree, zones, z1, Starts::Server, window, cx));
        settle(cx);
        let focused = cx.update(|window, cx| window.focused(cx));
        let mut events = conversation();
        events.extend([Event::Turn { state: TurnState::Working }, added(3, request())]);
        zone.feed(&events);
        settle(cx);
        zone.take_calls();
        let at = cx.debug_bounds("confirmation-button-0").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        settle(cx);
        assert_eq!(zone.take_calls(), []);
        assert_eq!(tree_view.read_with(cx, |view, _| view.active), z1, "the zone stays inactive");
        assert_eq!(cx.update(|window, cx| window.focused(cx)), focused);
        cx.executor().advance_clock(std::time::Duration::from_millis(500));
        cx.simulate_click(at, Modifiers::none());
        settle(cx);
        assert_eq!(zone.take_calls(), [Call::Answer(3, Some("reject-once".into()))]);
        assert_eq!(tree_view.read_with(cx, |view, _| view.active), z2);
    }

    /// The spec's "Too small to split" (e2e `zone-menu-too-small`, task 2.2
    /// of `e2e-move-down`): a tab of terminal zones split down five times and
    /// then right seven times, as the case split it, laid out in a test
    /// window. The smallest zone's menu has all six splits disabled and
    /// Close Zone enabled, while the top zone, half the window, can split
    /// either way. The config has an agent profile, so the agent splits are
    /// disabled by the size alone.
    #[test]
    fn the_smallest_zone_of_a_deep_split_can_only_be_closed() {
        let mut app = crate::agent::test_support::app();
        use_config(&mut app, "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake\"\n");
        let ids: Vec<ZoneId> = (1..=13).map(ZoneId).collect();
        let mut tree = ZoneTree::new(ids[0]);
        for (ix, id) in ids.iter().enumerate().skip(1) {
            let axis = if ix <= 5 { SplitAxis::Vertical } else { SplitAxis::Horizontal };
            assert!(tree.split(ids[ix - 1], axis, *id), "split zone {}", ix);
        }
        let zones = ids
            .iter()
            .map(|id| {
                let terminal = app.update(|cx| {
                    let config = Settings::get(cx).config.clone();
                    cx.new(|cx| Terminal::message("", Theme::default(), &config, cx))
                });
                let spec = ZoneSpec { profile: Profile::default_shell(), host: Host::Local, theme: Theme::default(), font_size: None };
                (*id, spec, ZoneStart::Terminal(terminal))
            })
            .collect();
        let (smallest, top) = (ids[12], ids[0]);
        let (view, cx) = app.add_window_view(|window, cx| ZoneTreeView::from_restored(tree, zones, smallest, Starts::Server, window, cx));
        let requests = Rc::<RefCell<Vec<Vec<ActionRow>>>>::default();
        let _menus = cx.update(|_, cx| {
            let requests = requests.clone();
            cx.subscribe(&view, move |_, request: &ZoneMenuRequest, _| requests.borrow_mut().push(request.rows.clone()))
        });
        crate::agent::test_support::settle(cx);
        assert!(view.read_with(cx, |view, cx| view.zones[&smallest].content.grid(cx)).is_some(), "the zone was laid out");

        let mut menu = |id: ZoneId| {
            view.update_in(cx, |view, window, cx| view.open_menu(id, Point::default(), None, window, cx));
            requests.borrow_mut().pop().expect("the zone asked for its menu")
        };
        let close_zone = |rows: &[ActionRow]| {
            rows.iter().find_map(|row| match row {
                ActionRow::Item { action, enabled } if action.name() == CloseZone.name() => Some(*enabled),
                ActionRow::Item { .. } | ActionRow::Separator => None,
            })
        };
        let rows = menu(smallest);
        assert_eq!(split_items(&rows), vec![false; 6], "the smallest zone's splits");
        assert_eq!(close_zone(&rows), Some(true), "the smallest zone's Close Zone");
        let rows = menu(top);
        assert_eq!(split_items(&rows), vec![true; 6], "the top zone's splits");
        assert_eq!(close_zone(&rows), Some(true), "the top zone's Close Zone");
    }

    /// A tab of two terminal zones side by side, each fed as a session's
    /// terminal is ([`Terminal::fed`]), the right one active, in a test
    /// window; and the two zones' sinks, left then right. The chrome's
    /// theme is set, as the app sets it: a zone header draws a status bar
    /// in it.
    fn two_fed_zones(
        app: &mut gpui::TestAppContext,
    ) -> (Entity<ZoneTreeView>, &mut gpui::VisualTestContext, [crate::terminal::Sink; 2]) {
        app.update(|cx| Settings::set_ui_theme(&Theme::default(), cx));
        let (left, right) = (ZoneId(1), ZoneId(2));
        let mut tree = ZoneTree::new(left);
        tree.split(left, SplitAxis::Horizontal, right);
        let spec = || ZoneSpec { profile: Profile::default_shell(), host: Host::Local, theme: Theme::default(), font_size: None };
        let [(l, l_sink), (r, r_sink)] = [(); 2].map(|_| {
            app.update(|cx| {
                let config = Settings::get(cx).config.clone();
                Terminal::fed(Theme::default(), &config, cx)
            })
        });
        let zones = vec![(left, spec(), ZoneStart::Terminal(l)), (right, spec(), ZoneStart::Terminal(r))];
        let (view, cx) = app.add_window_view(|window, cx| ZoneTreeView::from_restored(tree, zones, right, Starts::Server, window, cx));
        crate::agent::test_support::settle(cx);
        (view, cx, [l_sink, r_sink])
    }

    /// Program output into a fed zone, through its sink as a session's
    /// connection writes it, then the window until it has taken it.
    fn output(cx: &mut gpui::VisualTestContext, sink: &mut crate::terminal::Sink, bytes: &[u8]) {
        use crate::server::SessionSink as _;
        sink.output(bytes);
        crate::agent::test_support::settle(cx);
    }

    /// `progress-zones`' moved share: the left zone reports normal at 30%
    /// and the right, active one paused at 70%: the tab takes the paused
    /// one, the more pressing, and each zone keeps its own, the active
    /// zone's line first.
    #[test]
    fn a_tabs_progress_is_its_most_pressing_zones_and_each_zone_keeps_its_own() {
        let mut app = crate::agent::test_support::app();
        let (view, cx, [mut left, mut right]) = two_fed_zones(&mut app);
        output(cx, &mut left, b"\x1b]9;4;1;30\x1b\\");
        output(cx, &mut right, b"\x1b]9;4;4;70\x1b\\");
        view.read_with(cx, |view, _| {
            assert_eq!(view.progress_summary().map(|p| p.describe()).as_deref(), Some("state=paused percent=70"), "the tab's");
            assert_eq!(
                view.describe_progress(),
                "--- progress zone=2 state=paused percent=70\n--- progress zone=1 state=normal percent=30\n"
            );
        });
    }

    /// `context-zones`' moved share: with the left zone inside `run0`'s
    /// context and the right, active one in none, the tab shows no badge,
    /// since its active zone has none, and only the left zone has a badge
    /// line; once the left zone is active, the tab shows its badge.
    #[test]
    fn a_tabs_badge_is_its_active_zones_and_each_zone_keeps_its_own() {
        let mut app = crate::agent::test_support::app();
        let (view, cx, [mut left, mut right]) = two_fed_zones(&mut app);
        output(cx, &mut left, b"\x1b]3008;start=a1;type=elevate;user=me;targetuser=root\x1b\\");
        output(cx, &mut right, b"$ ");
        let badge = |view: &ZoneTreeView| view.active_badge().map(describe_badge);
        view.read_with(cx, |view, _| {
            assert_eq!(badge(view), None, "the tab's badge, its active zone in no context");
            assert_eq!(view.describe_badges(), "--- badge zone=1 kind=privileged label=\"root\" draw=icon\n");
        });
        let terminal = |id| view.read_with(cx, |view, cx| view.zones[&id].content.terminal(cx)).expect("a terminal zone");
        let (l, r) = (terminal(ZoneId(1)), terminal(ZoneId(2)));
        assert_eq!(r.read_with(cx, |t, _| t.contexts().describe()), "", "the active zone's contexts");
        assert_eq!(l.read_with(cx, |t, _| t.contexts().describe()), "--- context id=\"a1\" type=elevate label=\"root\"\n");
        view.update_in(cx, |view, window, cx| view.focus_zone(ZoneId(1), window, cx));
        let tab = view.read_with(cx, |view, _| badge(view));
        assert_eq!(tab.as_deref(), Some("kind=privileged label=\"root\" draw=icon"), "the tab's badge, the left zone active");
    }
}
