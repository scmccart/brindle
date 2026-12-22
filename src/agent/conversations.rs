//! An agent's earlier conversations (OpenSpec change `agents-session-list`):
//! what a list answered ([`Page`]), the pure plans the window decides by
//! (which agent lists, which directory, where a choice opens, which is the
//! latest), the times a row shows, and the conversations palette's model.
//!
//! Pure: every function takes the facts and `now` as arguments; the
//! workspace gathers them, calls these and applies what they say
//! (`fcis R1`, `R2`).

use std::path::{Path, PathBuf};

use crate::agent::spawn::{self, OpenedBy};
use crate::config::{Config, Profile, ProfileKey, RemoteProblem};
use crate::directory_palette::expand;
use crate::ids::TabId;
use crate::palette_rows::PaletteRow;
use brindle_remote_protocol::client::{ListedConversation, RowState};
use brindle_term_core::directory;
use brindle_term_core::shell_integration::PathStyle;
use crate::server::Host;
use crate::server::agent::ConversationPage;
use crate::start_dir::remote_default;
use crate::zone_tree::{ZoneId, split_target};

/// One conversation an agent listed: its id, and its title and last
/// activity when the agent gave them (`updated` as the agent's text); from
/// an agent's index (OpenSpec change `agents-air-session-management`,
/// decision 8), whether it is archived, what it is doing, and when it was
/// last prompted (`prompted`, the agent's text).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub title: Option<String>,
    pub updated: Option<String>,
    pub archived: bool,
    pub state: Option<RowState>,
    pub prompted: Option<String>,
}

/// A page of conversations, in the agent's order, the cursor for the next
/// page when the agent has more, and whether the agent serves its index
/// (it lists archived conversations, and archives and renames them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub conversations: Vec<Listed>,
    pub next: Option<String>,
    pub index: bool,
}

impl Page {
    /// The page `AGENT_CONVERSATIONS` carries.
    pub fn of(listed: ConversationPage) -> Self {
        let conversations = listed
            .conversations
            .into_iter()
            .map(|ListedConversation { id, title, updated, archived, state, prompted }| Listed {
                id,
                title,
                updated,
                archived,
                state,
                prompted,
            })
            .collect();
        Self { conversations, next: listed.next, index: listed.index }
    }
}

/// A row's state word (decision 11): `running`, `needs input`,
/// `reviewing` or `failed`; none for an idle conversation.
pub fn state_word(state: RowState) -> Option<&'static str> {
    match state {
        RowState::Running => Some("running"),
        RowState::NeedsInput => Some("needs input"),
        RowState::Reviewing => Some("reviewing"),
        RowState::Failed => Some("failed"),
        RowState::Idle => None,
    }
}

/// When `listed` was last active, as its row shows it at Unix time `now`
/// (decision 11): its last prompt, which the agent orders by, else its
/// `updated`.
pub fn row_time(now: i64, listed: &Listed) -> Option<String> {
    listed.prompted.as_deref().and_then(|prompted| ago(now, prompted)).or_else(|| listed.updated.as_deref().and_then(|updated| ago(now, updated)))
}

/// A zone of the window: its tab and its id in that tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ZoneAt {
    pub tab: TabId,
    pub zone: ZoneId,
}

/// What a zone runs, as the plans see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneRun {
    Terminal,
    /// An agent that is ready: it can list, and it runs.
    Ready,
    /// An agent waiting for a conversation to be chosen.
    Choosing,
    /// An agent that exited, was lost or never started: nothing runs.
    Stopped,
    /// An agent that connects, starts, logs in, failed in its turn's way
    /// or can't be followed: it may run, and can't list.
    Busy,
}

impl ZoneRun {
    /// Whether no agent runs in the zone, so a choice can open in it.
    fn idle_agent(self) -> bool {
        match self {
            Self::Choosing | Self::Stopped => true,
            Self::Terminal | Self::Ready | Self::Busy => false,
        }
    }
}

/// What the plans know of a zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneFacts {
    pub at: ZoneAt,
    /// Its profile's name; an agent zone's, or a terminal's.
    pub profile: String,
    pub host: Host,
    /// Its directory: an agent session's, or a terminal's working
    /// directory.
    pub dir: Option<PathBuf>,
    /// The full directory its agent really runs in, when that is known: its
    /// own `dir` when that is a full path, else where its conversation says
    /// it is (a `~` in `dir` is the agent's own `HOME`'s, which a profile's
    /// `env.HOME` or the login shell can make another than the host's
    /// home). `None` while it isn't known, or for a terminal.
    pub real: Option<PathBuf>,
    pub run: ZoneRun,
    /// The conversation the zone's agent has, by id.
    pub conversation: Option<String>,
    /// How recently it had focus: larger is more recent.
    pub recency: u64,
}

impl ZoneFacts {
    fn of_profile(&self, profile: &str, host: &Host) -> bool {
        self.run != ZoneRun::Terminal && self.profile.eq_ignore_ascii_case(profile) && self.host == *host
    }
}

/// Whether two directories are one on a host that writes them in `style`,
/// as the server's filter compares them (flag 9): through
/// `brindle_term_core`'s [`directory::same_dir`] (OpenSpec change
/// `directory-normalization`), never `Path`, which can't read a Windows
/// path on Linux.
pub fn same_dir(a: Option<&Path>, b: Option<&Path>, style: PathStyle) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => directory::same_dir(&a.to_string_lossy(), &b.to_string_lossy(), style),
        (None, None) => true,
        (Some(_), None) | (None, Some(_)) => false,
    }
}

/// Whether `zone` is in the directory `listed` (OpenSpec change
/// `agents-resume-asks-directory`, decision 5), the one comparison of
/// [`lister_plan`] and [`open_plan`]: the same when the two are written
/// alike, else when the directory the zone's agent really runs in is the
/// listed one in full. That is [`ZoneFacts::real`] when it is known, since a
/// `~` in the zone is the agent's own `HOME`'s, which may not be the host's;
/// the zone's own directory expanded by `home` only while it isn't. A
/// `~` with no home to say stays as it is, and is different from a full
/// path: when the two can't be told apart, they are different, since a
/// zone replaced by mistake is worse than one more question.
fn zone_is_in(zone: &ZoneFacts, listed: Option<&Path>, home: Option<&str>, style: PathStyle) -> bool {
    let full = |dir: &Path| PathBuf::from(expand(&dir.to_string_lossy(), home, style));
    if same_dir(zone.dir.as_deref(), listed, style) {
        return true;
    }
    let theirs = zone.real.clone().or_else(|| zone.dir.as_deref().map(full));
    same_dir(theirs.as_deref(), listed.map(full).as_deref(), style)
}

/// Who answers a list (design decision 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lister {
    /// That zone's agent, through its own session.
    Zone(ZoneAt),
    /// An agent started to list, choosing (`SPAWN_AGENT` with `start`).
    Chooser,
}

/// Who lists `profile`'s conversations on `host` in `dir` for the pane
/// `from`: a zone of that profile on that host in that directory whose
/// agent is ready, `from` itself when it is one (or when it is choosing: its
/// agent is that profile's, waiting in that directory), else the one that
/// had focus last; otherwise an agent started for it. Directories compare
/// in the host's style, `host.path_style(local)`, and in full: one written
/// with `~` is under `home`, the host's home directory, once that is known
/// (OpenSpec change `agents-remote-home-paths`).
pub fn lister_plan(
    profile: &str,
    host: &Host,
    dir: Option<&Path>,
    from: ZoneAt,
    zones: &[ZoneFacts],
    home: Option<&str>,
    local: PathStyle,
) -> Lister {
    let style = host.path_style(local);
    let lists = |zone: &ZoneFacts| zone.of_profile(profile, host) && zone_is_in(zone, dir, home, style);
    if let Some(zone) = zones.iter().find(|zone| zone.at == from)
        && lists(zone)
        && matches!(zone.run, ZoneRun::Ready | ZoneRun::Choosing)
    {
        return Lister::Zone(from);
    }
    zones
        .iter()
        .filter(|zone| lists(zone) && zone.run == ZoneRun::Ready)
        .max_by_key(|zone| zone.recency)
        .map_or(Lister::Chooser, |zone| Lister::Zone(zone.at))
}

/// The pane a list is asked from: its profile, host and directory.
#[derive(Debug, Clone, Copy)]
pub struct Pane<'a> {
    pub profile: &'a Profile,
    /// Where the pane's session runs; `None` for a pane that only shows a
    /// message, which has no endpoint to inherit ([`split_target`]).
    pub host: Option<&'a Host>,
    pub dir: Option<&'a Path>,
}

/// The host and directory a list of `profile`'s conversations is for, from
/// `pane` (design decision 4): where a new agent zone of `profile` split
/// from the pane would run and start ([`split_target`], then
/// [`spawn::directory`]), so the list and the split can't drift. `home` is
/// this machine's home directory and `local` its path style.
pub fn list_dir(
    config: &Config,
    pane: Pane<'_>,
    profile: &Profile,
    home: Option<&Path>,
    local: PathStyle,
) -> Result<(Host, Option<PathBuf>), RemoteProblem> {
    let (host, cwd) = split_target(config, pane.profile, pane.host, pane.dir.map(Path::to_path_buf), profile)?;
    let dir = spawn::directory(profile, &host, cwd, &OpenedBy::Window, home, remote_default(config, &host), local);
    Ok((host, dir))
}

/// `dir` as a palette title or a reason shows it, as the directory palette's
/// rows do ([`crate::directory_palette::shown`]): under `home`, the host's
/// home directory as far as it is known, with `~`; `~` when there is none
/// (the home directory on the endpoint).
pub fn shown_dir(dir: Option<&Path>, home: Option<&Path>, style: PathStyle) -> String {
    let Some(dir) = dir else { return "~".into() };
    let home = home.map(|home| home.to_string_lossy());
    crate::directory_palette::shown(&dir.to_string_lossy(), home.as_deref(), style)
}

/// Whether a zone shows the conversation `id` of `profile` on `host` with
/// an agent that may run: the row is marked "open" and choosing it shows
/// the zone.
fn showing<'a>(id: &str, profile: &str, host: &Host, zones: &'a [ZoneFacts]) -> Option<&'a ZoneFacts> {
    zones.iter().find(|zone| {
        zone.of_profile(profile, host)
            && zone.conversation.as_deref() == Some(id)
            && matches!(zone.run, ZoneRun::Ready | ZoneRun::Busy)
    })
}

/// Whether the row of conversation `id` is marked "open".
pub fn open_mark(id: &str, profile: &str, host: &Host, zones: &[ZoneFacts]) -> bool {
    showing(id, profile, host, zones).is_some()
}

/// Where a listed conversation's rename goes (OpenSpec change
/// `agents-air-session-management`, decision 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameTarget {
    /// A zone shows it: through that zone's own rename route, so the tab's
    /// title and the agent's stay in step.
    Zone(ZoneAt),
    /// No zone shows it: `AGENT_RENAME` through the lister's session.
    Listed,
}

/// Where `profile`'s conversation `id` on `host` is renamed: through the
/// zone that shows it (the "open" mark's rule), else as a listed one.
pub fn rename_target(id: &str, profile: &str, host: &Host, zones: &[ZoneFacts]) -> RenameTarget {
    showing(id, profile, host, zones).map_or(RenameTarget::Listed, |zone| RenameTarget::Zone(zone.at))
}

/// Why archiving a conversation a zone shows is refused (the user's answer
/// to question 7): archiving through the zone's own agent would close the
/// zone's session under it.
pub const CLOSE_ITS_ZONE: &str = "close its zone first";

/// What archiving a listed conversation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchivePlan {
    /// `AGENT_ARCHIVE` through the lister's session.
    Archive,
    /// Nothing is sent: the notice line says why ([`CLOSE_ITS_ZONE`]).
    Refused(&'static str),
}

/// Whether `profile`'s conversation `id` on `host` can be archived: refused
/// while a zone shows it.
pub fn archive_plan(id: &str, profile: &str, host: &Host, zones: &[ZoneFacts]) -> ArchivePlan {
    match showing(id, profile, host, zones) {
        Some(_) => ArchivePlan::Refused(CLOSE_ITS_ZONE),
        None => ArchivePlan::Archive,
    }
}

/// The notice line's words once `listed` is archived.
pub fn archived_notice(listed: &Listed) -> String {
    format!("Archived {}. It's under {ARCHIVED_ROW}", conversation_label(listed))
}

/// The notice line's words once `listed` is unarchived.
pub fn unarchived_notice(listed: &Listed) -> String {
    format!("Unarchived {}", conversation_label(listed))
}

/// Where a chosen conversation opens (design decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    /// A zone already shows it: that zone's tab becomes active and it takes
    /// focus.
    Show(ZoneAt),
    /// The pane, an agent zone of that profile with no agent running,
    /// takes it.
    Here(ZoneAt),
    /// Ask whether to split the pane or open a new tab.
    Ask,
}

/// The directory a list is of, as [`open_plan`] compares it with a zone's:
/// as it was picked or typed (`None`: the home directory on its host), the
/// host's home directory when it has said it, and the host's path style.
#[derive(Debug, Clone, Copy)]
pub struct ListedIn<'a> {
    pub dir: Option<&'a Path>,
    pub home: Option<&'a str>,
    pub style: PathStyle,
}

/// Where `profile`'s conversation `id` on `host` opens, chosen from the
/// pane `from` (the user's rule): shown where a zone has it; in the pane
/// when it is an agent zone of the profile with no agent running (stopped,
/// or choosing) in the directory `listed` is of, the two compared in full
/// as [`lister_plan`] compares them (OpenSpec change
/// `agents-resume-asks-directory`, decision 5); else asked.
pub fn open_plan(id: &str, profile: &str, host: &Host, from: ZoneAt, zones: &[ZoneFacts], listed: ListedIn<'_>) -> Open {
    if let Some(zone) = showing(id, profile, host, zones) {
        return Open::Show(zone.at);
    }
    match zones.iter().find(|zone| zone.at == from) {
        Some(zone)
            if zone.of_profile(profile, host)
                && zone.run.idle_agent()
                && zone_is_in(zone, listed.dir, listed.home, listed.style) =>
        {
            Open::Here(from)
        }
        Some(_) | None => Open::Ask,
    }
}

/// The order `agent_continue_conversation` asks which of the config's
/// `agents` in (design decision 7): the config's, the `active` zone's
/// profile first when it is one of them.
pub fn ask_order(mut agents: Vec<ProfileKey>, active: Option<&ProfileKey>) -> Vec<ProfileKey> {
    if let Some(at) = active.and_then(|active| agents.iter().position(|key| key == active)) {
        let key = agents.remove(at);
        agents.insert(0, key);
    }
    agents
}

/// What `-c` continues (design decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Latest {
    Continue(String),
    None,
}

/// The latest of `conversations`: the one with the newest last prompt
/// that parses, else `updated` (OpenSpec change
/// `agents-air-session-management`, decision 11), else the first listed
/// (Antigravity doesn't list newest first, decision 15); none when the list
/// is empty.
pub fn latest_plan(conversations: &[Listed]) -> Latest {
    let time = |listed: &Listed| {
        listed.prompted.as_deref().and_then(rfc3339).or_else(|| listed.updated.as_deref().and_then(rfc3339))
    };
    let newest = conversations
        .iter()
        .enumerate()
        .filter_map(|(ix, listed)| Some((time(listed)?, ix, listed)))
        // The newest; of equal times, the one listed first.
        .max_by(|(a, ai, _), (b, bi, _)| a.cmp(b).then(bi.cmp(ai)))
        .map(|(_, _, listed)| listed);
    match newest.or(conversations.first()) {
        Some(listed) => Latest::Continue(listed.id.clone()),
        None => Latest::None,
    }
}

/// Days since 1970-01-01 of the civil date `y-m-d` (Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of `days` since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The Unix time of an RFC 3339 timestamp (`2026-11-26T20:35:14Z`, with or
/// without fractional seconds, `Z` or an offset), to the second; `None`
/// for anything else (flag 6).
pub fn rfc3339(text: &str) -> Option<i64> {
    let digits = |s: &str| -> Option<i64> { s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse().ok())? };
    let (date, rest) = text.split_once(['T', 't'])?;
    let mut date_parts = date.splitn(3, '-');
    let (y, m, d) = (date_parts.next()?, date_parts.next()?, date_parts.next()?);
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (y, m, d) = (digits(y)?, digits(m)?, digits(d)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let zone_at = rest.find(['Z', 'z', '+', '-'])?;
    let (time, zone) = rest.split_at(zone_at);
    let time = time.split_once('.').map_or(time, |(whole, fraction)| {
        if !fraction.is_empty() && fraction.bytes().all(|b| b.is_ascii_digit()) { whole } else { "" }
    });
    let mut time_parts = time.splitn(3, ':');
    let (hh, mm, ss) = (time_parts.next()?, time_parts.next()?, time_parts.next()?);
    if hh.len() != 2 || mm.len() != 2 || ss.len() != 2 {
        return None;
    }
    let (hh, mm, ss) = (digits(hh)?, digits(mm)?, digits(ss)?);
    if hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let offset = match zone {
        "Z" | "z" => 0,
        _ => {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let (oh, om) = zone.get(1..)?.split_once(':')?;
            if oh.len() != 2 || om.len() != 2 {
                return None;
            }
            sign * (digits(oh)? * 3600 + digits(om)? * 60)
        }
    };
    Some(days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 + ss - offset)
}

/// When a conversation was last active, as its row shows it, at Unix time
/// `now`: "just now", "5 minutes ago", "2 hours ago", "yesterday" (the
/// calendar day before, in UTC), else its date; `None` when `updated`
/// doesn't parse.
pub fn ago(now: i64, updated: &str) -> Option<String> {
    let then = rfc3339(updated)?;
    let secs = now - then;
    let plural = |n: i64, unit: &str| if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") };
    Some(if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        plural(secs / 60, "minute")
    } else if secs < 86_400 {
        plural(secs / 3600, "hour")
    } else if then.div_euclid(86_400) == now.div_euclid(86_400) - 1 {
        "yesterday".into()
    } else {
        let (y, m, d) = civil_from_days(then.div_euclid(86_400));
        format!("{y}-{m:02}-{d:02}")
    })
}

/// How many conversations the palette holds at most.
pub const HELD_LIMIT: usize = 1024;

/// The palette's list, as far as it got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListState {
    /// The agent started to list isn't choosing yet.
    Starting,
    Listing,
    Listed,
    /// Nothing was listed, saying why (the agent can't list, needs a login,
    /// didn't start, or answered with an error).
    Failed(String),
}

/// The last row, after the conversations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum More {
    None,
    /// The agent has more, after this cursor.
    Available(String),
    Loading(String),
    /// Asking for more failed; the row asks again.
    Failed { cursor: String, why: String },
    /// The palette holds [`HELD_LIMIT`]: the row says so.
    Capped,
}

/// Where the question opens a chosen conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    SplitRight,
    SplitDown,
    NewTab,
}

impl Place {
    pub const ALL: [Place; 3] = [Place::SplitRight, Place::SplitDown, Place::NewTab];

    pub fn label(self) -> &'static str {
        match self {
            Self::SplitRight => "Split Right",
            Self::SplitDown => "Split Down",
            Self::NewTab => "New Tab",
        }
    }

    /// Whether it splits the pane (disabled when the pane is too small).
    pub fn splits(self) -> bool {
        match self {
            Self::SplitRight | Self::SplitDown => true,
            Self::NewTab => false,
        }
    }
}

/// What the palette shows: the list, or the question of where to open
/// `chosen`, its splits disabled when the pane is too small (`splits`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    List,
    Ask { chosen: Listed, splits: bool },
}

/// Which conversations the list shows (OpenSpec change
/// `agents-air-session-management`, decision 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Active,
    /// The archived stage, reached from the [`ARCHIVED_ROW`].
    Archived,
}

/// The active list's last row while the agent serves its index.
pub const ARCHIVED_ROW: &str = "Archived conversations…";

/// What a confirmed row asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Conversation(Listed),
    /// An archived conversation: unarchive it, then open it as a chosen
    /// conversation (decision 11).
    Unarchive(Listed),
    /// The next page, after this cursor.
    More(String),
    /// The archived stage: list again with `archived` (the model shows it
    /// listing).
    Archived,
    /// Open the chosen conversation there.
    Place(Listed, Place),
    Nothing,
}

/// What Escape at the palette does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// The question closed: the list shows again.
    List,
    /// The archived stage closed: the active list is asked for again (the
    /// model shows it listing).
    Relist,
    /// The active list: the palette closes.
    Close,
}

/// What a row's menu does (G24, approved by the user 2026-12-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Ask for a title in the "Rename conversation" prompt.
    Rename,
    Archive,
    Unarchive,
}

impl RowAction {
    /// The item's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Rename => "Rename…",
            Self::Archive => "Archive",
            Self::Unarchive => "Unarchive",
        }
    }
}

/// An item of a row's menu, disabled with why (`refused`) when it can't
/// act: Archive on a conversation a zone shows ([`CLOSE_ITS_ZONE`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowItem {
    pub action: RowAction,
    pub refused: Option<&'static str>,
}

/// A row's menu: the row, its conversation and its items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowMenu {
    pub row: usize,
    pub listed: Listed,
    pub items: Vec<RowItem>,
}

/// The conversations palette's model: `profile`'s conversations in `dir`
/// (as shown), its list's state, the conversations held, its last row, the
/// ids a zone shows, its stage, which conversations it lists, and whether
/// the agent serves its index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationsModel {
    profile: String,
    dir: String,
    state: ListState,
    conversations: Vec<Listed>,
    more: More,
    open: Vec<String>,
    stage: Stage,
    scope: Scope,
    index: bool,
}

impl ConversationsModel {
    /// A palette for `profile`'s conversations in `dir`, listing at once
    /// (`starting: false`) or once an agent started for it is choosing.
    pub fn new(profile: impl Into<String>, dir: impl Into<String>, starting: bool) -> Self {
        Self {
            profile: profile.into(),
            dir: dir.into(),
            state: if starting { ListState::Starting } else { ListState::Listing },
            conversations: Vec::new(),
            more: More::None,
            open: Vec::new(),
            stage: Stage::List,
            scope: Scope::Active,
            index: false,
        }
    }

    /// The directory's shown form changed to `dir`: its host said its home
    /// directory (OpenSpec change `agents-remote-home-paths`).
    pub fn set_dir(&mut self, dir: String) {
        self.dir = dir;
    }

    /// The palette's title (its filter's placeholder).
    pub fn title(&self) -> String {
        match self.scope {
            Scope::Active => format!("{} conversations in {}", self.profile, self.dir),
            Scope::Archived => format!("Archived {} conversations in {}", self.profile, self.dir),
        }
    }

    /// Which conversations the list shows.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// The list again from its first page, in the scope it shows, after a
    /// row's rename, archive or unarchive (decision 11).
    pub fn list_again(&mut self) {
        self.relist(self.scope);
    }

    /// The list again from its first page, in `scope`, listing.
    fn relist(&mut self, scope: Scope) {
        self.scope = scope;
        self.stage = Stage::List;
        self.state = ListState::Listing;
        self.conversations.clear();
        self.more = More::None;
    }

    #[cfg(test)]
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn state(&self) -> &ListState {
        &self.state
    }

    /// The agent started for the list is choosing: the first page is asked
    /// for.
    pub fn listing(&mut self) {
        if self.state == ListState::Starting {
            self.state = ListState::Listing;
        }
    }

    /// A page came: its conversations go below those held, up to
    /// [`HELD_LIMIT`]. A row whose id is already held is skipped: a long
    /// page read on after the agent's list changed can repeat one
    /// (OpenSpec change `agents-bounds-no-silent-loss`, decision 10).
    pub fn page(&mut self, page: Page) {
        let mut held: std::collections::HashSet<String> =
            self.conversations.iter().map(|listed| listed.id.clone()).collect();
        let fresh: Vec<_> = page.conversations.into_iter().filter(|listed| held.insert(listed.id.clone())).collect();
        let room = HELD_LIMIT.saturating_sub(self.conversations.len());
        let over = fresh.len() > room;
        self.conversations.extend(fresh.into_iter().take(room));
        let full = self.conversations.len() >= HELD_LIMIT;
        self.more = match page.next {
            Some(_) if full => More::Capped,
            None if over => More::Capped,
            Some(cursor) => More::Available(cursor),
            None => More::None,
        };
        self.index = page.index;
        self.state = ListState::Listed;
    }

    /// The list, or asking for more, failed with `why`: more keeps the
    /// rows shown.
    pub fn failed(&mut self, why: impl Into<String>) {
        let why = why.into();
        match (&self.state, &self.more) {
            // A listed page's next one failed: the page stays.
            (ListState::Listed, More::Loading(cursor)) => self.more = More::Failed { cursor: cursor.clone(), why },
            // Anything else fails the list (the pair above reaches its arm
            // first).
            (
                ListState::Starting | ListState::Listing | ListState::Listed | ListState::Failed(_),
                More::None | More::Available(_) | More::Loading(_) | More::Failed { .. } | More::Capped,
            ) => self.state = ListState::Failed(why),
        }
    }

    /// The ids of the conversations a zone shows now.
    pub fn set_open(&mut self, open: Vec<String>) {
        self.open = open;
    }

    /// The question of where to open `chosen`.
    pub fn ask(&mut self, chosen: Listed, splits: bool) {
        self.stage = Stage::Ask { chosen, splits };
    }

    /// Escape: the list again from the question, the active list again
    /// from the archived stage, else the palette closes.
    pub fn back(&mut self) -> Back {
        match (&self.stage, self.scope) {
            (Stage::Ask { .. }, Scope::Active | Scope::Archived) => {
                self.stage = Stage::List;
                Back::List
            }
            (Stage::List, Scope::Archived) => {
                self.relist(Scope::Active);
                Back::Relist
            }
            (Stage::List, Scope::Active) => Back::Close,
        }
    }

    /// The row after the conversations: "More…" and its kin, when there is
    /// one.
    fn more_row(&self) -> Option<PaletteRow> {
        match &self.more {
            More::None => None,
            More::Available(_) => Some(palette_row("More…".into(), None, false)),
            More::Loading(_) => Some(palette_row("Listing more…".into(), None, true)),
            More::Failed { why, .. } => Some(palette_row("More…".into(), Some(why.clone()), false)),
            More::Capped => Some(palette_row(format!("Only the first {} conversations are shown", grouped(HELD_LIMIT)), None, true)),
        }
    }

    /// The index of the [`ARCHIVED_ROW`], when the list shows it: last, on
    /// the active list of an agent that serves its index.
    fn archived_row(&self) -> Option<usize> {
        let shown = self.state == ListState::Listed && self.index && self.scope == Scope::Active;
        shown.then(|| self.conversations.len() + usize::from(self.more_row().is_some()))
    }

    /// Row `ix`'s menu (G24): on a conversation's row of a listed index,
    /// `Rename…` and `Archive` on the active stage, `Rename…` and
    /// `Unarchive` on the archived stage, Archive refused on a row marked
    /// "open"; none on the question, on "More…" and the
    /// [`ARCHIVED_ROW`], or when the agent doesn't serve its index (archive
    /// and rename need it).
    pub fn row_menu(&self, ix: usize) -> Option<RowMenu> {
        if !self.index || self.stage != Stage::List || self.state != ListState::Listed {
            return None;
        }
        let listed = self.conversations.get(ix)?;
        let open = self.open.contains(&listed.id);
        let second = match self.scope {
            Scope::Active => RowItem { action: RowAction::Archive, refused: open.then_some(CLOSE_ITS_ZONE) },
            Scope::Archived => RowItem { action: RowAction::Unarchive, refused: None },
        };
        let items = vec![RowItem { action: RowAction::Rename, refused: None }, second];
        Some(RowMenu { row: ix, listed: listed.clone(), items })
    }

    /// The rows, at Unix time `now`.
    ///
    /// A conversation's detail is its time (its last prompt, else
    /// `updated`), its state word, then "open" (decision 11).
    pub fn rows(&self, now: i64) -> Vec<PaletteRow> {
        match &self.stage {
            Stage::Ask { splits, .. } => {
                Place::ALL.iter().map(|place| palette_row(place.label().into(), None, place.splits() && !splits)).collect()
            }
            Stage::List => {
                if self.state != ListState::Listed {
                    return Vec::new();
                }
                let mut rows: Vec<PaletteRow> = self
                    .conversations
                    .iter()
                    .map(|listed| {
                        let time = row_time(now, listed);
                        let state = listed.state.and_then(state_word).map(str::to_string);
                        let open = self.open.contains(&listed.id).then(|| "open".to_string());
                        let detail: Vec<String> = time.into_iter().chain(state).chain(open).collect();
                        palette_row(conversation_label(listed), (!detail.is_empty()).then(|| detail.join(" · ")), false)
                    })
                    .collect();
                rows.extend(self.more_row());
                if self.archived_row().is_some() {
                    rows.push(palette_row(ARCHIVED_ROW.into(), None, false));
                }
                rows
            }
        }
    }

    /// What the palette says when it lists no rows: the agent starting,
    /// listing, no conversation in the directory, or the failure.
    pub fn empty_text(&self) -> Option<String> {
        match (&self.stage, &self.state) {
            (Stage::Ask { .. }, _) => None,
            (Stage::List, ListState::Starting) => Some(format!("starting {}…", self.profile)),
            (Stage::List, ListState::Listing) => Some("listing…".into()),
            (Stage::List, ListState::Listed) => Some(match self.scope {
                Scope::Active => format!("no earlier conversation in {}", self.dir),
                Scope::Archived => format!("no archived conversation in {}", self.dir),
            }),
            (Stage::List, ListState::Failed(why)) => Some(why.clone()),
        }
    }

    /// What confirming row `ix` asks for. "More…" marks the page loading.
    pub fn confirm(&mut self, ix: usize) -> Pick {
        match &self.stage {
            Stage::Ask { chosen, splits } => match Place::ALL.get(ix) {
                Some(place) if !place.splits() || *splits => Pick::Place(chosen.clone(), *place),
                Some(_) | None => Pick::Nothing,
            },
            Stage::List => {
                if let Some(listed) = self.conversations.get(ix) {
                    return match self.scope {
                        Scope::Active => Pick::Conversation(listed.clone()),
                        Scope::Archived => Pick::Unarchive(listed.clone()),
                    };
                }
                if self.archived_row() == Some(ix) {
                    self.relist(Scope::Archived);
                    return Pick::Archived;
                }
                if ix != self.conversations.len() {
                    return Pick::Nothing;
                }
                match std::mem::replace(&mut self.more, More::None) {
                    More::Available(cursor) | More::Failed { cursor, .. } => {
                        self.more = More::Loading(cursor.clone());
                        Pick::More(cursor)
                    }
                    more @ (More::None | More::Loading(_) | More::Capped) => {
                        self.more = more;
                        Pick::Nothing
                    }
                }
            }
        }
    }

    /// The dump's line for the list (design decision 10); none at the
    /// question, which prints as a palette list.
    pub fn describe(&self) -> String {
        if matches!(self.stage, Stage::Ask { .. }) {
            return String::new();
        }
        let state = match &self.state {
            ListState::Starting => "starting",
            ListState::Listing => "listing",
            ListState::Listed if self.conversations.is_empty() => "empty",
            ListState::Listed => "listed",
            ListState::Failed(_) => "failed",
        };
        let more = if page_has_more(&self.more) { "yes" } else { "no" };
        // The archived stage and the index, each only when so
        // (`agents-air-session-management`, decision 11).
        let archived = match self.scope {
            Scope::Active => "",
            Scope::Archived => " archived=yes",
        };
        let index = if self.index { " index=yes" } else { "" };
        // A failure's words, which the palette shows in place of rows.
        let why = match &self.state {
            ListState::Failed(why) => format!(" why={why:?}"),
            ListState::Starting | ListState::Listing | ListState::Listed => String::new(),
        };
        format!(
            "--- palette conversations profile={:?} dir={:?} state={state} more={more}{archived}{index}{why}\n",
            self.profile, self.dir
        )
    }
}

/// A palette row with no shortcut.
fn palette_row(label: String, detail: Option<String>, disabled: bool) -> PaletteRow {
    PaletteRow { label: label.into(), detail: detail.map(Into::into), shortcut: None, disabled }
}

/// Whether the agent has a page the palette hasn't shown.
fn page_has_more(more: &More) -> bool {
    match more {
        More::Available(_) | More::Loading(_) | More::Failed { .. } => true,
        More::None | More::Capped => false,
    }
}

/// `n` with a comma between thousands (`1,024`).
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (ix, ch) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A row's label: the title, else "Untitled" and the start of the id.
pub fn conversation_label(listed: &Listed) -> String {
    match listed.title.as_deref().filter(|title| !title.trim().is_empty()) {
        Some(title) => title.to_string(),
        None => format!("Untitled {}", listed.id.chars().take(6).collect::<String>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn listed(id: &str, title: Option<&str>, updated: Option<&str>) -> Listed {
        Listed { id: id.into(), title: title.map(Into::into), updated: updated.map(Into::into), ..Listed::default() }
    }

    fn at(tab: u64, zone: u64) -> ZoneAt {
        ZoneAt { tab: TabId(tab), zone: ZoneId(zone) }
    }

    fn facts(at: ZoneAt, profile: &str, dir: &str, run: ZoneRun) -> ZoneFacts {
        ZoneFacts {
            at,
            profile: profile.into(),
            host: Host::Local,
            dir: Some(PathBuf::from(dir)),
            real: None,
            run,
            conversation: None,
            recency: 0,
        }
    }

    fn parsed(text: &str) -> Config {
        Config::parse(text).unwrap().config
    }

    fn profiles(text: &str) -> Vec<Profile> {
        parsed(text).profiles
    }

    const TWO: &str = "[remotes.A8]\ntype = \"ssh\"\nhost = \"A8\"\n[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"claude-acp\"\n\n[[profiles]]\nname = \"Far\"\ntype = \"agent\"\ncommand = \"agy\"\nremote = \"A8\"\n";

    /// The zone the list was asked from lists when it is ready (or
    /// choosing) in the directory wanted; else the ready zone of the
    /// profile there that had focus last; a zone in another directory, of
    /// another profile or busy never does; with none, an agent is started.
    #[test]
    fn a_ready_zone_of_the_profile_in_the_directory_lists() {
        let from = at(1, 1);
        let here = facts(from, "Claude", "/src/app", ZoneRun::Ready);
        let host = Host::Local;
        let dir = Some(Path::new("/src/app/"));
        let lister_plan = |profile, host, dir, from, zones: &[ZoneFacts]| lister_plan(profile, host, dir, from, zones, None, P);
        assert_eq!(lister_plan("claude", &host, dir, from, std::slice::from_ref(&here)), Lister::Zone(from));
        let choosing = ZoneFacts { run: ZoneRun::Choosing, ..here.clone() };
        assert_eq!(lister_plan("Claude", &host, dir, from, std::slice::from_ref(&choosing)), Lister::Zone(from));
        let elsewhere = facts(at(2, 3), "Claude", "/src/other", ZoneRun::Ready);
        assert_eq!(lister_plan("Claude", &host, dir, at(1, 9), &[elsewhere]), Lister::Chooser, "another directory");
        let older = ZoneFacts { recency: 1, ..facts(at(2, 1), "Claude", "/src/app", ZoneRun::Ready) };
        let newer = ZoneFacts { recency: 5, ..facts(at(3, 1), "Claude", "/src/app", ZoneRun::Ready) };
        let busy = ZoneFacts { recency: 9, ..facts(at(4, 1), "Claude", "/src/app", ZoneRun::Busy) };
        let shell = facts(at(5, 1), "Shell", "/src/app", ZoneRun::Terminal);
        let other = ZoneFacts { recency: 9, ..facts(at(6, 1), "Codex", "/src/app", ZoneRun::Ready) };
        let zones = [older, newer, busy, shell, other, ZoneFacts { at: at(7, 1), ..choosing }];
        assert_eq!(lister_plan("Claude", &host, dir, at(5, 1), &zones), Lister::Zone(at(3, 1)));
        let two = parsed(TWO);
        let remote = Host::of(&two, &two.profiles[2]).unwrap();
        assert_eq!(lister_plan("Claude", &remote, dir, at(5, 1), &zones), Lister::Chooser, "another host");
    }

    const P: PathStyle = PathStyle::Posix;
    const W: PathStyle = PathStyle::Windows;

    /// OpenSpec change `directory-normalization`: two spellings of one
    /// directory are one, in this machine's style (passed, so Windows'
    /// runs here); a remote endpoint is POSIX.
    #[test]
    fn a_zone_in_another_spelling_of_the_directory_lists() {
        let from = at(1, 1);
        let api = facts(at(2, 1), "Claude", r"C:\src\api", ZoneRun::Ready);
        let pane = Some(Path::new(r"c:\src\api\"));
        let zones = std::slice::from_ref(&api);
        assert_eq!(lister_plan("Claude", &Host::Local, pane, from, zones, None, W), Lister::Zone(at(2, 1)));
        assert_eq!(lister_plan("Claude", &Host::Local, pane, from, zones, None, P), Lister::Chooser, "POSIX keeps case");
        let lower = facts(at(2, 1), "Claude", "/a/b", ZoneRun::Ready);
        assert_eq!(
            lister_plan("Claude", &Host::Local, Some(Path::new("/a/B")), from, std::slice::from_ref(&lower), None, P),
            Lister::Chooser
        );
        let dotted = facts(at(2, 1), "Claude", "/a/./b/", ZoneRun::Ready);
        assert_eq!(
            lister_plan("Claude", &Host::Local, Some(Path::new("/a/b")), from, std::slice::from_ref(&dotted), None, P),
            Lister::Zone(at(2, 1))
        );
    }

    /// `agents-remote-home-paths` 2.5: on a remote whose home directory is
    /// known, a zone in `~/src` and a list for `/home/u/src` are in one
    /// directory, whichever is written with `~`, and it shows as `~/src`;
    /// while it isn't known they aren't, and each shows as it is written.
    #[test]
    fn a_remotes_directory_is_one_however_its_home_is_written() {
        let two = parsed(TWO);
        let remote = Host::of(&two, &two.profiles[2]).unwrap();
        let (short, full) = ("~/src", "/home/u/src");
        for (zone, list) in [(short, full), (full, short), (short, short)] {
            let there = [ZoneFacts { host: remote.clone(), ..facts(at(2, 1), "Far", zone, ZoneRun::Ready) }];
            let plan = |home| lister_plan("Far", &remote, Some(Path::new(list)), at(1, 1), &there, home, W);
            assert_eq!(plan(Some("/home/u")), Lister::Zone(at(2, 1)), "a zone in {zone}, a list for {list}");
            assert_eq!(plan(Some("/home/v")), if zone == list { Lister::Zone(at(2, 1)) } else { Lister::Chooser });
            assert_eq!(plan(None), if zone == list { Lister::Zone(at(2, 1)) } else { Lister::Chooser });
        }
        let home = Some(Path::new("/home/u"));
        assert_eq!((shown_dir(Some(Path::new(full)), home, P), shown_dir(Some(Path::new(short)), home, P)), (short.into(), short.into()));
        assert_eq!((shown_dir(Some(Path::new(full)), None, P), shown_dir(Some(Path::new(short)), None, P)), (full.into(), short.into()));
        let title = |home| ConversationsModel::new("Far", shown_dir(Some(Path::new(full)), home, P), false).title();
        assert_eq!(title(home), "Far conversations in ~/src");
        assert_eq!(title(None), "Far conversations in /home/u/src");
    }

    #[test]
    fn a_windows_directory_shows_in_its_normal_form_under_home_with_a_tilde() {
        let home = Some(Path::new(r"C:\Users\u"));
        assert_eq!(shown_dir(Some(Path::new(r"c:\users\u\src")), home, W), "~/src");
        assert_eq!(shown_dir(Some(Path::new("c:/users/U/src/api/")), home, W), "~/src/api");
        assert_eq!(shown_dir(Some(Path::new("C:/Users/u")), home, W), "~");
        assert_eq!(shown_dir(Some(Path::new("C:/tmp/new")), home, W), r"C:\tmp\new");
        assert_eq!(shown_dir(Some(Path::new("/home/u/srcs")), Some(Path::new("/home/u/src")), P), "/home/u/srcs");
    }

    /// The directory listed is the split rule's: an agent zone's own; a
    /// terminal's working directory on the profile's host; else the
    /// profile's directory, else a remote's own `cwd`, else home there (`~` on
/// a remote endpoint).
    #[test]
    fn the_directory_listed_is_the_one_a_split_would_start_in() {
        let config = parsed(TWO);
        let profiles = &config.profiles;
        let (shell, claude, far) = (&profiles[0], &profiles[1], &profiles[2]);
        let home = Path::new("/home/u");
        let local = Host::Local;
        let api = Path::new("/home/u/src/api");
        let from_shell = Pane { profile: shell, host: Some(&local), dir: Some(api) };
        let list = |pane, profile| list_dir(&config, pane, profile, Some(home), P);
        assert_eq!(list(from_shell, claude), Ok((Host::Local, Some(api.to_path_buf()))));
        let from_agent = Pane { profile: claude, host: Some(&local), dir: Some(Path::new("/srv/x")) };
        assert_eq!(list(from_agent, claude).unwrap().1, Some(PathBuf::from("/srv/x")));
        let (host, dir) = list(from_shell, far).unwrap();
        assert_eq!((host.is_local(), dir), (false, Some(PathBuf::from("~"))), "a remote profile's home there");
        // The remote's own `cwd` is where it would start (`remotes-default-directory`).
        let with_default = parsed(&TWO.replace("host = \"A8\"\n", "host = \"A8\"\ncwd = \"/srv/app\"\n"));
        let far_default = &with_default.profiles[2];
        let pane = Pane { profile: &with_default.profiles[0], host: Some(&local), dir: Some(api) };
        assert_eq!(list_dir(&with_default, pane, far_default, Some(home), P).unwrap().1, Some(PathBuf::from("/srv/app")));
        let unknown = Pane { profile: shell, host: Some(&local), dir: None };
        assert_eq!(list(unknown, claude).unwrap().1, Some(home.to_path_buf()), "home here");
        let with_cwd = &profiles_with_cwd();
        assert_eq!(list(Pane { dir: None, ..from_shell }, with_cwd).unwrap().1, Some(PathBuf::from("/srv/proj")));
        let far_host = Host::of(&config, far).unwrap();
        let far_pane = Pane { profile: far, host: Some(&far_host), dir: Some(Path::new("/remote/dir")) };
        assert_eq!(list(far_pane, far).unwrap().1, Some(PathBuf::from("/remote/dir")), "the zone's own");
        // A pane that only shows a message has no endpoint to inherit: the
        // profile's own is resolved afresh, never this machine.
        let message_pane = Pane { profile: far, host: None, dir: None };
        assert_eq!(list(message_pane, far).unwrap().0, far_host);
        // A profile whose remote the config doesn't define lists nothing.
        let gone = parsed("[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Lost\"\ntype = \"agent\"\ncommand = \"x\"\nremote = \"lab\"\n");
        let lost = &gone.profiles[1];
        let pane = Pane { profile: &gone.profiles[0], host: Some(&local), dir: None };
        assert_eq!(
            list_dir(&gone, pane, lost, Some(home), P),
            Err(crate::config::RemoteProblem::Unknown("lab".into()))
        );
    }

    fn profiles_with_cwd() -> Profile {
        profiles("[[profiles]]\nname = \"Proj\"\ntype = \"agent\"\ncommand = \"x\"\ncwd = \"/srv/proj\"\n").remove(0)
    }

    /// Decision 7: the question lists the config's agent profiles in order,
    /// the active zone's first when it is one of them.
    #[test]
    fn the_profile_question_puts_the_active_zones_first() {
        let key = |name: &str, nth| ProfileKey { name: name.into(), nth };
        let agents = vec![key("Claude", 0), key("Codex", 0), key("Claude", 1)];
        assert_eq!(ask_order(agents.clone(), None), agents);
        assert_eq!(ask_order(agents.clone(), Some(&key("Claude", 1))), [key("Claude", 1), key("Claude", 0), key("Codex", 0)]);
        assert_eq!(ask_order(agents.clone(), Some(&key("Shell", 0))), agents, "a terminal's profile isn't asked");
    }

    /// A directory under home shows with `~`; others as they are; none is
    /// the endpoint's home.
    #[test]
    fn a_directory_shows_under_home_with_a_tilde() {
        let home = Some(Path::new("/home/u"));
        assert_eq!(shown_dir(Some(Path::new("/home/u/src/brindle")), home, P), "~/src/brindle");
        assert_eq!(shown_dir(Some(Path::new("/home/u")), home, P), "~");
        assert_eq!(shown_dir(Some(Path::new("/srv")), home, P), "/srv");
        assert_eq!(shown_dir(None, home, P), "~");
        assert!(same_dir(Some(Path::new("/a/b/")), Some(Path::new("/a/b")), P));
        assert!(!same_dir(Some(Path::new("/a/b")), Some(Path::new("/a/B")), P));
    }

    /// A conversation a zone shows opens there; a stopped or choosing zone
    /// of the profile takes it; a running agent or a shell asks.
    #[test]
    fn a_choice_opens_where_the_users_rule_says() {
        let host = Host::Local;
        let shown = ZoneFacts { conversation: Some("s7".into()), ..facts(at(2, 4), "Claude", "/a", ZoneRun::Ready) };
        let stopped = ZoneFacts { conversation: Some("s1".into()), ..facts(at(1, 1), "Claude", "/a", ZoneRun::Stopped) };
        let choosing = facts(at(1, 2), "Claude", "/a", ZoneRun::Choosing);
        let running = ZoneFacts { conversation: Some("s2".into()), ..facts(at(1, 3), "Claude", "/a", ZoneRun::Ready) };
        let shell = facts(at(1, 5), "Shell", "/a", ZoneRun::Terminal);
        let codex = facts(at(1, 6), "Codex", "/a", ZoneRun::Stopped);
        let zones = [shown, stopped, choosing, running, shell, codex];
        let plan = |id: &str, from: ZoneAt| {
            let listed = ListedIn { dir: Some(Path::new("/a")), home: None, style: P };
            open_plan(id, "Claude", &host, from, &zones, listed)
        };
        assert_eq!(plan("s7", at(1, 5)), Open::Show(at(2, 4)), "already open");
        assert!(open_mark("s7", "claude", &host, &zones));
        assert_eq!(plan("s9", at(1, 1)), Open::Here(at(1, 1)), "a stopped zone");
        assert_eq!(plan("s1", at(1, 1)), Open::Here(at(1, 1)), "its own, stopped");
        assert!(!open_mark("s1", "Claude", &host, &zones), "a stopped zone's isn't open");
        assert_eq!(plan("s9", at(1, 2)), Open::Here(at(1, 2)), "a choosing zone");
        assert_eq!(plan("s9", at(1, 3)), Open::Ask, "a running agent");
        assert_eq!(plan("s9", at(1, 5)), Open::Ask, "a shell");
        assert_eq!(plan("s9", at(1, 6)), Open::Ask, "another profile's zone");
    }

    /// OpenSpec change `agents-resume-asks-directory`, decision 5: a zone
    /// with no agent running takes a conversation only from a list of its own
    /// directory; one listed for another asks where, a conversation already
    /// open is shown either way, and a zone's `~` and a list's full path are
    /// one directory on a host that has said its home.
    #[test]
    fn a_choice_opens_in_place_only_in_the_zones_directory() {
        let host = Host::Local;
        let shown = ZoneFacts { conversation: Some("s7".into()), ..facts(at(2, 4), "Claude", "/web", ZoneRun::Ready) };
        let stopped = facts(at(1, 1), "Claude", "/api", ZoneRun::Stopped);
        let choosing = facts(at(1, 2), "Claude", "/api", ZoneRun::Choosing);
        let tilde = facts(at(1, 3), "Claude", "~/src/api", ZoneRun::Stopped);
        let zones = [shown, stopped, choosing, tilde];
        let plan = |id: &str, from: ZoneAt, dir: &str, home: Option<&str>| {
            let listed = ListedIn { dir: Some(Path::new(dir)), home, style: P };
            open_plan(id, "Claude", &host, from, &zones, listed)
        };
        assert_eq!(plan("s9", at(1, 1), "/api", None), Open::Here(at(1, 1)), "a stopped zone, its directory");
        assert_eq!(plan("s9", at(1, 1), "/api/", None), Open::Here(at(1, 1)), "spelled another way");
        assert_eq!(plan("s9", at(1, 1), "/web", None), Open::Ask, "a stopped zone, another directory");
        assert_eq!(plan("s9", at(1, 2), "/api", None), Open::Here(at(1, 2)), "a choosing zone, its directory");
        assert_eq!(plan("s9", at(1, 2), "/web", None), Open::Ask, "a choosing zone, another directory");
        assert_eq!(plan("s7", at(1, 1), "/web", None), Open::Show(at(2, 4)), "open elsewhere, shown");
        assert_eq!(plan("s7", at(1, 1), "/api", None), Open::Show(at(2, 4)), "open elsewhere, shown in either");

        let home = Some("/home/u");
        assert_eq!(plan("s9", at(1, 3), "/home/u/src/api", home), Open::Here(at(1, 3)), "~ in the zone, full in the list");
        assert_eq!(plan("s9", at(1, 3), "~/src/api", home), Open::Here(at(1, 3)), "~ in both");
        assert_eq!(plan("s9", at(1, 3), "~/src/web", home), Open::Ask, "another directory under home");
        assert_eq!(plan("s9", at(1, 1), "/home/u/src/api", home), Open::Ask, "a directory under home isn't the zone's");
        let full = facts(at(1, 4), "Claude", "/home/u/src/api", ZoneRun::Stopped);
        let zones = [full];
        let listed = ListedIn { dir: Some(Path::new("~/src/api")), home, style: P };
        assert_eq!(open_plan("s9", "Claude", &host, at(1, 4), &zones, listed), Open::Here(at(1, 4)), "full in the zone, ~ in the list");
        let unknown = ListedIn { dir: Some(Path::new("~/src/api")), home: None, style: P };
        assert_eq!(open_plan("s9", "Claude", &host, at(1, 4), &zones, unknown), Open::Ask, "~ against a home not yet said");
    }

    /// OpenSpec change `agents-resume-asks-directory`, decision 5: a zone
    /// written with `~` is compared by the directory its agent really runs
    /// in when that is known (its `HOME` may not be the host's), and by the
    /// host's home only while it isn't; two directories written alike are
    /// one; when the two can't be told apart they are different.
    #[test]
    fn a_zones_tilde_is_compared_by_where_its_agent_really_runs() {
        let two = parsed(TWO);
        let remote = Host::of(&two, &two.profiles[2]).unwrap();
        let home = Some("/home/u");
        // The probe: the host says `/home/u`, the agent's own `HOME` put the zone in `/data/u`.
        let elsewhere = |run| ZoneFacts {
            host: remote.clone(),
            real: Some(PathBuf::from("/data/u/src/web")),
            ..facts(at(2, 1), "Far", "~/src/web", run)
        };
        let lister = |zones: &[ZoneFacts], dir: &str, home| lister_plan("Far", &remote, Some(Path::new(dir)), at(1, 1), zones, home, W);
        let open = |zones: &[ZoneFacts], dir: &str, home| {
            let listed = ListedIn { dir: Some(Path::new(dir)), home, style: P };
            open_plan("s9", "Far", &remote, at(2, 1), zones, listed)
        };
        let ready = [elsewhere(ZoneRun::Ready)];
        let stopped = [elsewhere(ZoneRun::Stopped)];
        assert_eq!(lister(&ready, "/home/u/src/web", home), Lister::Chooser, "the host's home isn't where it runs");
        assert_eq!(open(&stopped, "/home/u/src/web", home), Open::Ask, "not the stopped zone's directory");
        assert_eq!(lister(&ready, "/data/u/src/web", home), Lister::Zone(at(2, 1)), "where it really runs");
        assert_eq!(open(&stopped, "/data/u/src/web", home), Open::Here(at(2, 1)), "where it really runs, in place");
        assert_eq!(lister(&ready, "~/src/web", home), Lister::Zone(at(2, 1)), "written alike, one");
        assert_eq!(open(&stopped, "~/src/web", home), Open::Here(at(2, 1)), "written alike, in place");

        // Not yet known: the host's home stands in, and with none, they differ.
        let unknown = |run| ZoneFacts { real: None, ..elsewhere(run) };
        assert_eq!(lister(&[unknown(ZoneRun::Ready)], "/home/u/src/web", home), Lister::Zone(at(2, 1)));
        assert_eq!(open(&[unknown(ZoneRun::Stopped)], "/home/u/src/web", home), Open::Here(at(2, 1)));
        assert_eq!(lister(&[unknown(ZoneRun::Ready)], "/home/u/src/web", None), Lister::Chooser, "no home to say");
        assert_eq!(open(&[unknown(ZoneRun::Stopped)], "/home/u/src/web", None), Open::Ask, "no home to say");

        // A zone written in full, a list written with `~`: the host's home expands the list.
        let full = ZoneFacts { real: Some(PathBuf::from("/home/u/src/web")), ..unknown(ZoneRun::Stopped) };
        let full = ZoneFacts { dir: Some(PathBuf::from("/home/u/src/web")), ..full };
        assert_eq!(open(&[full], "~/src/web", home), Open::Here(at(2, 1)));
    }

    /// The latest is the newest `updated`, whatever the order; the first
    /// listed when none parses; none for an empty list.
    #[test]
    fn the_latest_is_the_newest_time_else_the_first() {
        assert_eq!(latest_plan(&[]), Latest::None);
        let antigravity = [
            listed("old", None, Some("2026-11-20T10:00:00Z")),
            listed("new", None, Some("2026-11-26T20:35:37Z")),
            listed("mid", None, Some("2026-11-25T00:00:00.500+01:00")),
        ];
        assert_eq!(latest_plan(&antigravity), Latest::Continue("new".into()));
        let unparsed = [listed("a", None, Some("yesterday")), listed("b", None, None)];
        assert_eq!(latest_plan(&unparsed), Latest::Continue("a".into()));
        let tie = [listed("x", None, Some("2026-11-26T00:00:00Z")), listed("y", None, Some("2026-11-26T00:00:00Z"))];
        assert_eq!(latest_plan(&tie), Latest::Continue("x".into()));
    }

    /// RFC 3339 with fractions and offsets reads; anything else doesn't.
    #[test]
    fn rfc3339_times_read_to_the_second() {
        assert_eq!(rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339("2026-11-26T20:35:14.000Z"), rfc3339("2026-11-26T20:35:14Z"));
        assert_eq!(rfc3339("2026-11-26T21:35:14+01:00"), rfc3339("2026-11-26T20:35:14Z"));
        assert_eq!(rfc3339("2000-03-01T00:00:00Z"), Some(951_868_800));
        for bad in ["", "2026-11-26", "2026-11-26T20:35Z", "2026-13-01T00:00:00Z", "26-11-26T00:00:00Z", "2026-11-26T20:35:14", "2026-11-26T20:35:14.Z"] {
            assert_eq!(rfc3339(bad), None, "{bad:?}");
        }
    }

    /// Minutes, hours, yesterday, a date, and nothing for text that doesn't
    /// parse.
    #[test]
    fn ago_reads_as_a_row_shows_it() {
        let now = rfc3339("2026-11-26T12:00:00Z").unwrap();
        assert_eq!(ago(now, "2026-11-26T11:59:30Z").as_deref(), Some("just now"));
        assert_eq!(ago(now, "2026-11-26T11:55:00Z").as_deref(), Some("5 minutes ago"));
        assert_eq!(ago(now, "2026-11-26T11:59:00Z").as_deref(), Some("1 minute ago"));
        assert_eq!(ago(now, "2026-11-26T10:00:00Z").as_deref(), Some("2 hours ago"));
        assert_eq!(ago(now, "2026-11-25T08:00:00Z").as_deref(), Some("yesterday"));
        assert_eq!(ago(now, "2026-11-03T08:00:00Z").as_deref(), Some("2026-11-03"));
        assert_eq!(ago(now, "2026-11-27T08:00:00Z").as_deref(), Some("just now"), "a clock ahead");
        assert_eq!(ago(now, "soon"), None);
    }

    fn page(ids: &[&str], next: Option<&str>) -> Page {
        Page {
            conversations: ids.iter().map(|id| listed(id, Some(id), None)).collect(),
            next: next.map(Into::into),
            index: false,
        }
    }

    fn labels(rows: &[PaletteRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match &row.detail {
                Some(detail) => format!("{}  {detail}{}", row.label, if row.disabled { " [off]" } else { "" }),
                None => format!("{}{}", row.label, if row.disabled { " [off]" } else { "" }),
            })
            .collect()
    }

    /// Each state says itself, in the palette and the dump's line.
    #[test]
    fn the_palettes_states_and_its_dump_line() {
        let mut model = ConversationsModel::new("Claude", "~/src/brindle", true);
        assert_eq!(model.title(), "Claude conversations in ~/src/brindle");
        assert_eq!(model.empty_text().as_deref(), Some("starting Claude…"));
        assert!(model.describe().contains("profile=\"Claude\" dir=\"~/src/brindle\" state=starting more=no"));
        model.listing();
        assert_eq!(model.empty_text().as_deref(), Some("listing…"));
        assert!(model.describe().contains("state=listing"));
        model.page(page(&[], None));
        assert_eq!(model.empty_text().as_deref(), Some("no earlier conversation in ~/src/brindle"));
        assert!(model.describe().contains("state=empty more=no"));
        assert!(model.rows(0).is_empty());
        let mut failed = ConversationsModel::new("Claude", "~", false);
        failed.failed("the agent can't list conversations");
        assert_eq!(failed.empty_text().as_deref(), Some("the agent can't list conversations"));
        assert!(failed.describe().ends_with("state=failed more=no why=\"the agent can't list conversations\"\n"));
        let quoted = ConversationsModel::new("A \"b\"", "~/x", false);
        assert!(quoted.describe().contains(r#"profile="A \"b\"""#), "escaped: {}", quoted.describe());
    }

    /// Rows show the title (else Untitled and the id's start), the time and
    /// "open"; "More…" asks for the next page, which goes below; a failed
    /// more keeps the rows.
    #[test]
    fn rows_more_and_a_failed_more() {
        let now = rfc3339("2026-11-26T12:00:00Z").unwrap();
        let mut model = ConversationsModel::new("Claude", "~", false);
        model.page(Page {
            conversations: vec![
                listed("a1", Some("Fix the upload test"), Some("2026-11-26T10:00:00Z")),
                listed("7f3a9c0d", None, Some("2026-11-25T09:00:00Z")),
                listed("c3", Some(" "), Some("never")),
            ],
            next: Some("p2".into()),
            index: false,
        });
        model.set_open(vec!["7f3a9c0d".into()]);
        assert_eq!(
            labels(&model.rows(now)),
            ["Fix the upload test  2 hours ago", "Untitled 7f3a9c  yesterday · open", "Untitled c3", "More…"]
        );
        assert!(model.describe().contains("state=listed more=yes"));
        assert_eq!(model.confirm(1), Pick::Conversation(listed("7f3a9c0d", None, Some("2026-11-25T09:00:00Z"))));
        assert_eq!(model.confirm(3), Pick::More("p2".into()));
        assert_eq!(labels(&model.rows(now))[3], "Listing more… [off]");
        assert_eq!(model.confirm(3), Pick::Nothing, "already loading");
        model.failed("the agent's error");
        assert_eq!(labels(&model.rows(now))[3], "More…  the agent's error");
        assert_eq!(model.confirm(3), Pick::More("p2".into()), "asks again");
        model.page(page(&["d4"], None));
        assert_eq!(labels(&model.rows(now))[3..], ["d4".to_string()]);
        assert!(model.describe().contains("more=no"));
        assert_eq!(model.confirm(9), Pick::Nothing);
    }

    /// `agents-bounds-no-silent-loss` 5.4: a page repeating a held id adds
    /// the others only, and More… still follows its `next`.
    #[test]
    fn a_page_repeating_a_held_id_adds_the_others_only() {
        let mut model = ConversationsModel::new("Claude", "~", false);
        model.page(page(&["a", "b"], Some("b1:2:")));
        assert_eq!(model.confirm(2), Pick::More("b1:2:".into()));
        model.page(page(&["b", "c", "c"], Some("b1:0:p2")));
        assert_eq!(labels(&model.rows(0)), ["a", "b", "c", "More…"]);
        assert_eq!(model.confirm(3), Pick::More("b1:0:p2".into()));
    }

    /// At most 1,024 are held; past that the last row says so.
    #[test]
    fn the_palette_holds_at_most_1024() {
        let mut model = ConversationsModel::new("Claude", "~", false);
        let ids: Vec<String> = (0..1100).map(|n| format!("c{n}")).collect();
        let all: Vec<&str> = ids.iter().map(String::as_str).collect();
        model.page(page(&all[..1000], Some("next")));
        assert_eq!(model.rows(0).len(), 1001);
        assert_eq!(model.confirm(1000), Pick::More("next".into()));
        model.page(page(&all[1000..], Some("again")));
        let rows = model.rows(0);
        assert_eq!(rows.len(), HELD_LIMIT + 1);
        assert_eq!(labels(&rows[HELD_LIMIT..]), ["Only the first 1,024 conversations are shown [off]"]);
        assert!(model.describe().contains("more=no"));
        assert_eq!(model.confirm(HELD_LIMIT), Pick::Nothing);
    }

    /// The question's rows, a split disabled when the pane is too small,
    /// escape going back to the list.
    #[test]
    fn the_question_and_its_disabled_splits() {
        let mut model = ConversationsModel::new("Claude", "~", false);
        model.page(page(&["a"], None));
        let chosen = listed("a", Some("a"), None);
        model.ask(chosen.clone(), true);
        assert_eq!(labels(&model.rows(0)), ["Split Right", "Split Down", "New Tab"]);
        assert_eq!(model.describe(), "", "the question prints as a palette list");
        assert_eq!(model.empty_text(), None);
        assert_eq!(model.confirm(0), Pick::Place(chosen.clone(), Place::SplitRight));
        model.ask(chosen.clone(), false);
        assert_eq!(labels(&model.rows(0)), ["Split Right [off]", "Split Down [off]", "New Tab"]);
        assert_eq!(model.confirm(1), Pick::Nothing);
        assert_eq!(model.confirm(2), Pick::Place(chosen, Place::NewTab));
        assert_eq!(model.back(), Back::List);
        assert_eq!(model.stage(), &Stage::List);
        assert_eq!(model.back(), Back::Close, "escape at the list closes it");
    }

    fn indexed(conversations: Vec<Listed>, next: Option<&str>) -> Page {
        Page { conversations, next: next.map(Into::into), index: true }
    }

    fn row_state(listed: Listed, state: Option<RowState>, prompted: Option<&str>) -> Listed {
        Listed { state, prompted: prompted.map(Into::into), ..listed }
    }

    /// `agents-air-session-management` decision 11: the time is the last
    /// prompt's, else `updated`; the state word follows it, before "open";
    /// idle, or no state (Codex's rows), shows none.
    #[test]
    fn rows_show_the_last_prompt_and_the_state_word() {
        let now = rfc3339("2026-12-11T12:00:00Z").unwrap();
        let mut model = ConversationsModel::new("Claude", "~", false);
        let old = Some("2026-12-01T00:00:00Z");
        model.page(indexed(
            vec![
                row_state(listed("a", Some("Running one"), old), Some(RowState::Running), Some("2026-12-11T11:58:32.697Z")),
                row_state(listed("b", Some("Asks"), old), Some(RowState::NeedsInput), None),
                row_state(listed("c", Some("Reviews"), None), Some(RowState::Reviewing), Some("2026-12-11T10:00:00.000Z")),
                row_state(listed("d", Some("Broke"), None), Some(RowState::Failed), None),
                row_state(listed("e", Some("Idle"), old), Some(RowState::Idle), Some("soon")),
                listed("f", Some("Codex"), None),
            ],
            None,
        ));
        model.set_open(vec!["a".into(), "f".into()]);
        assert_eq!(
            labels(&model.rows(now))[..6],
            [
                "Running one  1 minute ago · running · open",
                "Asks  2026-12-01 · needs input",
                "Reviews  2 hours ago · reviewing",
                "Broke  failed",
                "Idle  2026-12-01",
                "Codex  open",
            ]
        );
    }

    /// `-c` takes the newest last prompt, else `updated`.
    #[test]
    fn the_latest_is_the_newest_prompt_else_the_newest_update() {
        let conversations = [
            listed("updated-later", None, Some("2026-12-11T00:00:00Z")),
            row_state(listed("prompted", None, Some("2026-12-01T00:00:00Z")), None, Some("2026-12-12T00:00:00Z")),
        ];
        assert_eq!(latest_plan(&conversations), Latest::Continue("prompted".into()));
        let unparsed = [row_state(listed("x", None, Some("2026-12-11T00:00:00Z")), None, Some("never")), listed("y", None, Some("2026-12-10T00:00:00Z"))];
        assert_eq!(latest_plan(&unparsed), Latest::Continue("x".into()), "an unparsed prompt falls back to updated");
    }

    /// The archived stage: its row last (after More…) only with the index,
    /// its own title, rows, More… and dump, an archived row unarchived then
    /// opened, and Escape back to the active list.
    #[test]
    fn the_archived_stage() {
        let mut model = ConversationsModel::new("Claude", "~/src", false);
        model.page(page(&["a"], None));
        assert_eq!(labels(&model.rows(0)), ["a"], "no index, no archived row");
        assert!(!model.describe().contains("index=yes"));
        let mut model = ConversationsModel::new("Claude", "~/src", false);
        model.page(indexed(vec![listed("a", Some("a"), None)], Some("p2")));
        assert_eq!(labels(&model.rows(0)), ["a", "More…", ARCHIVED_ROW]);
        assert!(model.describe().ends_with("state=listed more=yes index=yes\n"), "{}", model.describe());
        assert_eq!(model.confirm(2), Pick::Archived);
        assert_eq!(model.scope(), Scope::Archived);
        assert_eq!(model.title(), "Archived Claude conversations in ~/src");
        assert_eq!(model.empty_text().as_deref(), Some("listing…"));
        assert!(model.describe().contains("state=listing more=no archived=yes index=yes"), "{}", model.describe());
        model.page(indexed(vec![], None));
        assert_eq!(model.empty_text().as_deref(), Some("no archived conversation in ~/src"));
        let gone = Listed { archived: true, ..listed("z", Some("Old work"), None) };
        model.relist(Scope::Archived);
        model.page(indexed(vec![gone.clone()], Some("q2")));
        assert_eq!(labels(&model.rows(0)), ["Old work", "More…"], "its own More…, no archived row");
        assert_eq!(model.confirm(0), Pick::Unarchive(gone.clone()));
        assert_eq!(model.confirm(1), Pick::More("q2".into()));
        assert_eq!(model.back(), Back::Relist);
        assert_eq!((model.scope(), model.state()), (Scope::Active, &ListState::Listing));
        assert_eq!(model.title(), "Claude conversations in ~/src");
        assert!(model.rows(0).is_empty());
        model.page(indexed(vec![listed("a", Some("a"), None)], None));
        assert_eq!(labels(&model.rows(0)), ["a", ARCHIVED_ROW], "no More…: the archived row follows the rows");
        assert_eq!(model.confirm(1), Pick::Archived);
    }

    /// G24: a row's menu offers Rename… and Archive on the active stage,
    /// Rename… and Unarchive on the archived stage; Archive is refused on
    /// a row marked "open"; there is none on More… and the archived row,
    /// at the question, or without the index.
    #[test]
    fn a_rows_menu() {
        let items = |menu: Option<RowMenu>| -> Vec<(&'static str, Option<&'static str>)> {
            menu.map(|menu| menu.items.iter().map(|item| (item.action.label(), item.refused)).collect()).unwrap_or_default()
        };
        let mut plain = ConversationsModel::new("Claude", "~", false);
        plain.page(page(&["a"], None));
        assert_eq!(plain.row_menu(0), None, "an agent without the index");
        let mut model = ConversationsModel::new("Claude", "~", false);
        model.page(indexed(vec![listed("a", Some("a"), None), listed("b", Some("b"), None)], Some("p2")));
        model.set_open(vec!["b".into()]);
        assert_eq!(items(model.row_menu(0)), [("Rename…", None), ("Archive", None)]);
        assert_eq!(items(model.row_menu(1)), [("Rename…", None), ("Archive", Some(CLOSE_ITS_ZONE))]);
        assert_eq!(model.row_menu(1).map(|menu| (menu.row, menu.listed.id)), Some((1, "b".to_string())));
        assert_eq!(model.row_menu(2), None, "More…");
        assert_eq!(model.row_menu(3), None, "the archived row");
        model.ask(listed("a", Some("a"), None), true);
        assert_eq!(model.row_menu(0), None, "the question");
        model.back();
        assert_eq!(model.confirm(3), Pick::Archived);
        assert_eq!(model.row_menu(0), None, "still listing");
        model.page(indexed(vec![Listed { archived: true, ..listed("z", Some("z"), None) }], None));
        assert_eq!(items(model.row_menu(0)), [("Rename…", None), ("Unarchive", None)]);
    }

    /// Decision 7: a conversation a zone shows is renamed through that
    /// zone and isn't archived ("close its zone first"); another is renamed
    /// and archived as a listed one.
    #[test]
    fn rename_and_archive_follow_the_zone_that_shows_a_conversation() {
        let host = Host::Local;
        let shown = ZoneFacts { conversation: Some("s7".into()), ..facts(at(2, 4), "Claude", "/a", ZoneRun::Ready) };
        let stopped = ZoneFacts { conversation: Some("s1".into()), ..facts(at(1, 1), "Claude", "/a", ZoneRun::Stopped) };
        let other = ZoneFacts { conversation: Some("s8".into()), ..facts(at(1, 2), "Codex", "/a", ZoneRun::Ready) };
        let zones = [shown, stopped, other];
        assert_eq!(rename_target("s7", "claude", &host, &zones), RenameTarget::Zone(at(2, 4)));
        assert_eq!(archive_plan("s7", "Claude", &host, &zones), ArchivePlan::Refused("close its zone first"));
        assert_eq!(rename_target("s1", "Claude", &host, &zones), RenameTarget::Listed, "a stopped zone's");
        assert_eq!(archive_plan("s1", "Claude", &host, &zones), ArchivePlan::Archive);
        assert_eq!(rename_target("s8", "Claude", &host, &zones), RenameTarget::Listed, "another profile's");
        assert_eq!(archive_plan("s9", "Claude", &host, &zones), ArchivePlan::Archive);
    }

    #[test]
    fn the_archive_notices() {
        let listed = listed("7f3a9c0d", Some("Fix the upload test"), None);
        assert_eq!(archived_notice(&listed), "Archived Fix the upload test. It's under Archived conversations…");
        assert_eq!(unarchived_notice(&listed), "Unarchived Fix the upload test");
        assert_eq!(unarchived_notice(&Listed { title: None, ..listed }), "Unarchived Untitled 7f3a9c");
    }

    /// The index's facts reach the rows from `AGENT_CONVERSATIONS`.
    #[test]
    fn a_page_keeps_the_index_facts() {
        let wire = ListedConversation {
            id: "a".into(),
            archived: true,
            state: Some(RowState::Running),
            prompted: Some("2026-12-11T23:58:32.697Z".into()),
            ..Default::default()
        };
        let page = Page::of(ConversationPage { conversations: vec![wire], next: None, index: true });
        assert!(page.index, "the reply's index");
        let expected = Listed {
            id: "a".into(),
            archived: true,
            state: Some(RowState::Running),
            prompted: Some("2026-12-11T23:58:32.697Z".into()),
            ..Listed::default()
        };
        assert_eq!(page.conversations, [expected]);
    }
}
