//! What the background indicator shows and does, decided from the terminal
//! server's session list (OpenSpec change `server-tray-indicator`): which
//! sessions are in the background, the counts, tooltip and menu rows the
//! icon shows, what a pick from its menu does, the tray process's life
//! (`step`), the Linux fallback's notifications and the test stand-in's
//! lines. Pure: time comes in as `now`, and the listing as a value.

use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{AgentActivity, SessionInfo};

/// How long an owned session's owner may take to come back (a core restart,
/// a dropped link) before the session counts as in the background: the
/// client's reconnect grace.
pub const SETTLE_SECS: u64 = 10;

/// How many sessions the menu names; the rest are one "More" row.
pub const MAX_ITEMS: usize = 20;

/// The longest a menu row's label is, in characters, its cut included.
pub const LABEL_MAX: usize = 60;

/// How often the tray lists the server's sessions.
pub const POLL: Duration = Duration::from_secs(2);

/// How long a tray that has never seen a session waits before an empty
/// listing counts, so a start racing its session's `SPAWNED` doesn't end it.
pub const START_GRACE: Duration = Duration::from_secs(10);

/// How long the tray keeps going without reaching a core before it exits.
pub const GONE_LIMIT: Duration = Duration::from_secs(15);

/// How often the tray tries to reach a core it lost.
pub const RECONNECT: Duration = Duration::from_secs(1);

/// Whether `session` is in the background: no client is attached, and it
/// was detached explicitly (no owner) or its owner left at least
/// [`SETTLE_SECS`] ago.
pub fn is_background(session: &SessionInfo) -> bool {
    !session.attached && (!session.owned || session.detached_secs >= SETTLE_SECS)
}

/// What the indicator shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// Nothing is in the background.
    Hidden,
    /// Something is.
    Shown(Shown),
}

/// What a shown indicator says. Built only by [`View::of`], so it always
/// counts at least one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    terminals: usize,
    agents: usize,
    waiting: usize,
    items: Vec<Item>,
    more: usize,
    end: End,
}

/// One background session's menu row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: SessionId,
    pub key: String,
    /// At most [`LABEL_MAX`] characters, with no control characters.
    pub label: String,
}

/// What the destructive item ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Every session is in the background: stop the server, ending them all.
    StopServer { sessions: usize },
    /// Some sessions are not: end only the background ones, by id and key.
    EndBackground { sessions: Vec<(SessionId, String)> },
}

impl View {
    /// What the indicator shows for the server's session list.
    pub fn of(listing: &[SessionInfo]) -> View {
        let mut background: Vec<&SessionInfo> = listing.iter().filter(|session| is_background(session)).collect();
        if background.is_empty() {
            return View::Hidden;
        }
        background.sort_by_key(|session| (session.started, session.session));
        let agents = background.iter().filter(|session| session.agent.is_some()).count();
        let waiting = background
            .iter()
            .filter(|session| session.agent.as_ref().is_some_and(|agent| agent.activity == AgentActivity::Blocked))
            .count();
        let items: Vec<Item> = background
            .iter()
            .take(MAX_ITEMS)
            .map(|session| Item { id: session.session, key: session.key.clone(), label: label(session) })
            .collect();
        let end = if background.len() == listing.len() {
            End::StopServer { sessions: listing.len() }
        } else {
            End::EndBackground {
                sessions: background.iter().map(|session| (session.session, session.key.clone())).collect(),
            }
        };
        View::Shown(Shown {
            terminals: background.len() - agents,
            agents,
            waiting,
            more: background.len() - items.len(),
            items,
            end,
        })
    }

    /// The counts' tooltip, or `None` while hidden.
    pub fn tooltip(&self) -> Option<String> {
        match self {
            View::Hidden => None,
            View::Shown(shown) => Some(shown.tooltip()),
        }
    }

    /// Whether an agent in the background waits for the user.
    pub fn attention(&self) -> bool {
        match self {
            View::Hidden => false,
            View::Shown(shown) => shown.waiting > 0,
        }
    }
}

impl Shown {
    pub fn terminals(&self) -> usize {
        self.terminals
    }

    pub fn agents(&self) -> usize {
        self.agents
    }

    /// How many background agents wait for a permission.
    pub fn waiting(&self) -> usize {
        self.waiting
    }

    #[cfg(test)]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// How many background sessions have no row of their own.
    #[cfg(test)]
    pub fn more(&self) -> usize {
        self.more
    }

    #[cfg(test)]
    pub fn end(&self) -> &End {
        &self.end
    }

    /// `Brindle: 2 terminals and 1 agent in the background`, with
    /// ` · 1 agent needs you` while one waits.
    pub fn tooltip(&self) -> String {
        format!("Brindle: {}", self.summary())
    }

    /// The tooltip without its `Brindle: `.
    pub fn summary(&self) -> String {
        let kinds: Vec<String> = [(self.terminals, "terminal"), (self.agents, "agent")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, kind)| counted(count, kind))
            .collect();
        let mut text = format!("{} in the background", kinds.join(" and "));
        if self.waiting > 0 {
            let verb = if self.waiting == 1 { "needs" } else { "need" };
            text.push_str(&format!(" · {} {verb} you", counted(self.waiting, "agent")));
        }
        text
    }

    /// The menu's rows, in order.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Header(self.tooltip()), Row::Open, Row::Separator];
        rows.extend(self.items.iter().cloned().map(Row::Session));
        if self.more > 0 {
            rows.push(Row::More(self.more));
        }
        rows.push(Row::Separator);
        rows.push(Row::End(self.end.clone()));
        rows
    }
}

impl End {
    /// How many sessions it ends.
    #[cfg(test)]
    pub fn sessions(&self) -> usize {
        match self {
            End::StopServer { sessions } => *sessions,
            End::EndBackground { sessions } => sessions.len(),
        }
    }

    /// The destructive item's label, which opens its submenu.
    pub fn label(&self) -> String {
        match self {
            End::StopServer { .. } => "Stop Terminal Server".to_string(),
            End::EndBackground { sessions } => format!("End {}", counted(sessions.len(), "Background Session")),
        }
    }

    /// The submenu's one item, which confirms.
    pub fn confirm_label(&self) -> String {
        match self {
            End::StopServer { sessions } => format!("End {} and Stop", counted(*sessions, "Session")),
            End::EndBackground { sessions } => format!("End {}", counted(sessions.len(), "Session")),
        }
    }
}

/// `1 terminal`, `2 terminals`.
fn counted(count: usize, kind: &str) -> String {
    if count == 1 { format!("1 {kind}") } else { format!("{count} {kind}s") }
}

/// A session's row label: a terminal's title, else its command; an agent's
/// conversation title, else its name, else `Agent`, then its activity. Cut
/// to [`LABEL_MAX`] characters, the activity kept.
fn label(session: &SessionInfo) -> String {
    let plain = |text: &str| -> String {
        text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
    };
    let (base, suffix) = match &session.agent {
        None => {
            let base = [session.title.as_str(), session.command.as_str()]
                .into_iter()
                .map(plain)
                .find(|text| !text.is_empty())
                .unwrap_or_else(|| "Terminal".to_string());
            (base, String::new())
        }
        Some(agent) => {
            let base = [agent.title.as_deref(), agent.name.as_deref()]
                .into_iter()
                .flatten()
                .map(plain)
                .find(|text| !text.is_empty())
                .unwrap_or_else(|| "Agent".to_string());
            (base, format!(" · {}", activity_text(agent.activity)))
        }
    };
    let room = LABEL_MAX - suffix.chars().count();
    let base = if base.chars().count() > room {
        let mut cut: String = base.chars().take(room - 1).collect();
        cut.push('…');
        cut
    } else {
        base
    };
    format!("{base}{suffix}")
}

fn activity_text(activity: AgentActivity) -> &'static str {
    match activity {
        AgentActivity::Blocked => "waiting for you",
        AgentActivity::Working => "working",
        AgentActivity::Done => "done",
        AgentActivity::Idle => "idle",
        AgentActivity::Error => "stopped",
    }
}

/// A row of the indicator's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A disabled first row: the tooltip's text.
    Header(String),
    Open,
    Separator,
    Session(Item),
    /// `N More…`, which opens Brindle.
    More(usize),
    /// The destructive submenu and its one confirming item.
    End(End),
}

impl Row {
    /// The row's label, as the menu shows it (before a platform's mnemonic
    /// escaping, [`menu_text`]).
    pub fn label(&self) -> String {
        match self {
            Row::Header(text) => text.clone(),
            Row::Open => "Open Brindle".to_string(),
            Row::Separator => String::new(),
            Row::Session(item) => item.label.clone(),
            Row::More(count) => format!("{count} More…"),
            Row::End(end) => end.label(),
        }
    }
}

/// The character a platform's menus read as a mnemonic's mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mnemonic {
    /// Windows menus: `&`.
    #[cfg_attr(not(windows), allow(dead_code))]
    Ampersand,
    /// dbusmenu: `_`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Underscore,
}

/// `label` with the platform's mnemonic mark doubled, so it shows as itself.
pub fn menu_text(label: &str, mnemonic: Mnemonic) -> String {
    let mark = match mnemonic {
        Mnemonic::Ampersand => "&",
        Mnemonic::Underscore => "_",
    };
    label.replace(mark, &format!("{mark}{mark}"))
}

/// What the user picked from the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Open Brindle, or a left click on the icon.
    Open,
    /// A session's row.
    Session { id: SessionId, key: String },
    /// `N More…`.
    More,
    /// The destructive submenu's confirming item.
    ConfirmEnd,
}

/// What the tray does for a pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Launch(Launch),
    /// `KILL` each session.
    Kill(Vec<SessionId>),
    /// `STOP` the server.
    Stop,
    /// List again and rebuild the menu: what the row named is gone.
    Refresh,
}

/// How Brindle is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// `brindle`: a plain launch, which attaches the detached sessions or
    /// raises a running Brindle.
    Plain,
    /// `brindle --attach ID`.
    Attach(SessionId),
}

/// What `pick` does, decided against the newest listing: a session whose
/// row is stale (ended, its id another session's, or attached since) is a
/// refresh; the destructive item is re-derived, so it never ends a session
/// that became attached, and stops the server only while every session is
/// still in the background.
pub fn on_pick(pick: &Pick, latest: &[SessionInfo]) -> Effect {
    match pick {
        Pick::Open | Pick::More => Effect::Launch(Launch::Plain),
        Pick::Session { id, key } => match latest.iter().find(|session| session.session == *id) {
            Some(session) if session.key == *key && is_background(session) => Effect::Launch(Launch::Attach(*id)),
            Some(_) | None => Effect::Refresh,
        },
        Pick::ConfirmEnd => match View::of(latest) {
            View::Hidden => Effect::Refresh,
            View::Shown(shown) => match shown.end {
                End::StopServer { .. } => Effect::Stop,
                End::EndBackground { sessions } => Effect::Kill(sessions.into_iter().map(|(id, _)| id).collect()),
            },
        },
    }
}

/// What the tray's poll learned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    /// The core's session list.
    Listed(Vec<SessionInfo>),
    /// No core could be reached.
    Unreachable,
    /// The config file's `[server] tray`, read again after it changed.
    Config { tray: bool },
    /// The tray couldn't take its lock back after leaving: another tray has it.
    LockLost,
}

/// Where the tray is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// It has never seen a session, since `since`.
    Starting { since: Instant },
    /// It has seen a session.
    Running,
    /// The listing was empty: it released its lock and lists once more.
    Leaving,
}

/// The tray's state between observations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Life {
    pub phase: Phase,
    /// When the core was first unreachable, in a run of failures.
    pub unreachable_since: Option<Instant>,
}

impl Life {
    /// A tray started at `now`.
    pub fn new(now: Instant) -> Life {
        Life { phase: Phase::Starting { since: now }, unreachable_since: None }
    }
}

/// What the tray does after an observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Show this (which may be `Hidden`).
    Show(View),
    /// Keep showing what it shows.
    Keep,
    /// Hide, release the lock and list once more.
    Leave,
    /// A session came back while leaving: take the lock again (feeding
    /// [`Observation::LockLost`] when another tray took it) and show this.
    Retake(View),
    Exit(ExitReason),
}

/// Why the tray exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitReason {
    /// The server has no sessions.
    NoSessions,
    /// No core was reached for [`GONE_LIMIT`].
    ServerGone,
    /// The config turned the tray off.
    TurnedOff,
    /// The user stopped the server from its menu.
    Stopped,
    /// Another tray took the lock while this one was leaving.
    Replaced,
}

impl ExitReason {
    /// Its word in the stand-in's `exit` line.
    pub fn word(self) -> &'static str {
        match self {
            ExitReason::NoSessions => "no-sessions",
            ExitReason::ServerGone => "server-gone",
            ExitReason::TurnedOff => "turned-off",
            ExitReason::Stopped => "stopped",
            ExitReason::Replaced => "replaced",
        }
    }
}

/// The tray's life after `observation` at `now`.
pub fn step(life: Life, observation: &Observation, now: Instant) -> (Life, Step) {
    match observation {
        Observation::Config { tray: false } => (life, Step::Exit(ExitReason::TurnedOff)),
        Observation::Config { tray: true } => (life, Step::Keep),
        Observation::LockLost => (life, Step::Exit(ExitReason::Replaced)),
        Observation::Unreachable => match life.phase {
            // It released its lock on an empty listing: nothing to keep.
            Phase::Leaving => (life, Step::Exit(ExitReason::NoSessions)),
            Phase::Starting { .. } | Phase::Running => {
                let since = life.unreachable_since.unwrap_or(now);
                let life = Life { unreachable_since: Some(since), ..life };
                if now.saturating_duration_since(since) >= GONE_LIMIT {
                    (life, Step::Exit(ExitReason::ServerGone))
                } else {
                    (life, Step::Keep)
                }
            }
        },
        Observation::Listed(listing) => {
            let reached = Life { unreachable_since: None, ..life };
            match (life.phase, listing.is_empty()) {
                (Phase::Starting { since }, true) if now.saturating_duration_since(since) < START_GRACE => {
                    (reached, Step::Show(View::Hidden))
                }
                (Phase::Starting { .. } | Phase::Running, true) => (Life { phase: Phase::Leaving, ..reached }, Step::Leave),
                (Phase::Starting { .. } | Phase::Running, false) => {
                    (Life { phase: Phase::Running, ..reached }, Step::Show(View::of(listing)))
                }
                (Phase::Leaving, true) => (reached, Step::Exit(ExitReason::NoSessions)),
                (Phase::Leaving, false) => (Life { phase: Phase::Running, ..reached }, Step::Retake(View::of(listing))),
            }
        }
    }
}

/// What the Linux fallback does with its notification when the view
/// changes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Notice {
    /// Send (or replace) the notification.
    Send { summary: String, body: String },
    /// Withdraw it.
    Close,
    Nothing,
}

/// The fallback's notification for a change from `previous` to `next`: one
/// when sessions go to the background, again when more agents wait, and
/// withdrawn once nothing is in the background.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn notice_for(previous: &View, next: &View) -> Notice {
    let send = |shown: &Shown| Notice::Send {
        summary: "Brindle".to_string(),
        body: format!("{}. Click to open Brindle.", capitalised(&shown.summary())),
    };
    match (previous, next) {
        (View::Hidden, View::Hidden) => Notice::Nothing,
        (View::Shown(_), View::Hidden) => Notice::Close,
        (View::Hidden, View::Shown(shown)) => send(shown),
        (View::Shown(before), View::Shown(after)) if after.waiting > before.waiting => send(after),
        (View::Shown(_), View::Shown(_)) => Notice::Nothing,
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A failed action's notification text, naming the action and its cause.
pub fn failure_text(action: &Effect, app: &str, cause: &str) -> String {
    match action {
        Effect::Launch(_) => format!("Couldn't open Brindle: {app}: {cause}"),
        Effect::Kill(ids) => match ids.as_slice() {
            [id] => format!("Couldn't end session {id}: {cause}"),
            _ => format!("Couldn't end the background sessions: {cause}"),
        },
        Effect::Stop => format!("Couldn't stop the terminal server: {cause}"),
        Effect::Refresh => format!("Couldn't list the terminal server's sessions: {cause}"),
    }
}

/// The stand-in's lines for showing `view` (`BRINDLE_TRAY_LOG`).
pub fn log_lines(view: &View) -> Vec<String> {
    let View::Shown(shown) = view else {
        return vec!["hidden".to_string()];
    };
    let mut lines = vec![format!(
        "shown terminals={} agents={} attention={} tooltip={}",
        shown.terminals(),
        shown.agents(),
        shown.waiting(),
        quoted(&shown.tooltip())
    )];
    for row in shown.rows() {
        let line = match &row {
            Row::Header(_) | Row::Separator => continue,
            Row::Open => format!("menu open {}", quoted(&row.label())),
            Row::Session(item) => format!("menu session id={} {}", item.id, quoted(&item.label)),
            Row::More(count) => format!("menu more {count}"),
            Row::End(end @ End::StopServer { sessions }) => {
                format!("menu end stop sessions={sessions} {}", quoted(&end.label()))
            }
            Row::End(end @ End::EndBackground { sessions }) => {
                format!("menu end background sessions={} {}", sessions.len(), quoted(&end.label()))
            }
        };
        lines.push(line);
    }
    lines
}

/// The stand-in's line as the tray exits.
pub fn exit_line(reason: ExitReason) -> String {
    format!("exit {}", reason.word())
}

/// `text` in double quotes, with `"` and `\` escaped.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::AgentInfo;

    use super::*;

    fn terminal(id: SessionId, title: &str) -> SessionInfo {
        SessionInfo {
            session: id,
            key: format!("k{id}"),
            title: title.to_string(),
            command: "bash".to_string(),
            started: u64::from(id),
            ..SessionInfo::default()
        }
    }

    fn agent(id: SessionId, activity: AgentActivity) -> SessionInfo {
        SessionInfo {
            agent: Some(AgentInfo { activity, name: Some("Fake".into()), title: None, updated_at: None }),
            ..terminal(id, "")
        }
    }

    fn attached(session: SessionInfo) -> SessionInfo {
        SessionInfo { attached: true, ..session }
    }

    fn owned(session: SessionInfo, secs: u64) -> SessionInfo {
        SessionInfo { owned: true, detached_secs: secs, ..session }
    }

    fn shown(view: View) -> Shown {
        match view {
            View::Shown(shown) => shown,
            View::Hidden => panic!("hidden"),
        }
    }

    #[test]
    fn what_is_in_the_background() {
        assert!(is_background(&terminal(1, "")), "detached explicitly");
        assert!(!is_background(&attached(terminal(1, ""))), "attached");
        assert!(!is_background(&owned(terminal(1, ""), 0)), "its owner may be reconnecting");
        assert!(!is_background(&owned(terminal(1, ""), 9)), "under the settle");
        assert!(is_background(&owned(terminal(1, ""), 10)), "the owner is gone");
        assert!(is_background(&owned(terminal(1, ""), 300)));
    }

    #[test]
    fn nothing_in_the_background_is_hidden() {
        assert_eq!(View::of(&[]), View::Hidden);
        assert_eq!(View::of(&[attached(terminal(1, "")), owned(terminal(2, ""), 3)]), View::Hidden);
        assert_eq!(View::Hidden.tooltip(), None);
        assert!(!View::Hidden.attention());
    }

    #[test]
    fn counts_and_order() {
        let listing = [
            terminal(3, "c"),
            agent(2, AgentActivity::Blocked),
            attached(terminal(4, "d")),
            terminal(1, "a"),
            agent(5, AgentActivity::Working),
        ];
        let view = View::of(&listing);
        assert!(view.attention());
        let shown = shown(view);
        assert_eq!((shown.terminals(), shown.agents(), shown.waiting()), (2, 2, 1));
        let ids: Vec<SessionId> = shown.items().iter().map(|item| item.id).collect();
        assert_eq!(ids, [1, 2, 3, 5], "started order");
        assert_eq!(shown.items()[0].key, "k1");
        assert_eq!(shown.more(), 0);
    }

    #[test]
    fn at_most_twenty_items_then_more() {
        let listing: Vec<SessionInfo> = (1..=23).map(|id| terminal(id, "t")).collect();
        let shown = shown(View::of(&listing));
        assert_eq!(shown.items().len(), MAX_ITEMS);
        assert_eq!(shown.more(), 3);
        assert_eq!(shown.items().last().unwrap().id, 20);
        assert_eq!(shown.end().sessions(), 23);
        assert!(shown.rows().contains(&Row::More(3)));
    }

    #[test]
    fn labels() {
        let item = |session: SessionInfo| shown(View::of(&[session])).items()[0].label.clone();
        assert_eq!(item(terminal(1, "htop")), "htop");
        assert_eq!(item(terminal(1, "")), "bash", "the command without a title");
        assert_eq!(item(SessionInfo { command: String::new(), ..terminal(1, "") }), "Terminal");
        assert_eq!(item(terminal(1, "a\x1b[1mb\n")), "a [1mb", "controls are spaces, ends trimmed");
        assert_eq!(item(agent(1, AgentActivity::Blocked)), "Fake · waiting for you");
        assert_eq!(item(agent(1, AgentActivity::Working)), "Fake · working");
        assert_eq!(item(agent(1, AgentActivity::Done)), "Fake · done");
        assert_eq!(item(agent(1, AgentActivity::Idle)), "Fake · idle");
        assert_eq!(item(agent(1, AgentActivity::Error)), "Fake · stopped");
        let titled = SessionInfo {
            agent: Some(AgentInfo {
                activity: AgentActivity::Idle,
                name: Some("Fake".into()),
                title: Some("Fix the build".into()),
                updated_at: None,
            }),
            ..terminal(1, "")
        };
        assert_eq!(item(titled), "Fix the build · idle");
        let nameless = SessionInfo {
            agent: Some(AgentInfo { activity: AgentActivity::Idle, name: None, title: None, updated_at: None }),
            ..terminal(1, "")
        };
        assert_eq!(item(nameless), "Agent · idle");
    }

    #[test]
    fn a_long_label_is_cut_to_sixty_characters_keeping_the_activity() {
        let long = "é".repeat(100);
        let label = shown(View::of(&[terminal(1, &long)])).items()[0].label.clone();
        assert_eq!(label.chars().count(), LABEL_MAX);
        assert!(label.ends_with("é…"), "{label}");
        let titled = SessionInfo {
            agent: Some(AgentInfo { activity: AgentActivity::Blocked, name: Some(long), title: None, updated_at: None }),
            ..terminal(1, "")
        };
        let label = shown(View::of(&[titled])).items()[0].label.clone();
        assert_eq!(label.chars().count(), LABEL_MAX);
        assert!(label.ends_with("é… · waiting for you"), "{label}");
        let exact = "x".repeat(LABEL_MAX);
        assert_eq!(shown(View::of(&[terminal(1, &exact)])).items()[0].label, exact, "not cut");
    }

    #[test]
    fn the_server_is_stopped_only_with_every_session_in_the_background() {
        let shown_all = shown(View::of(&[terminal(1, ""), terminal(2, "")]));
        assert_eq!(shown_all.end(), &End::StopServer { sessions: 2 });
        assert_eq!(shown_all.end().label(), "Stop Terminal Server");
        assert_eq!(shown_all.end().confirm_label(), "End 2 Sessions and Stop");

        let some = shown(View::of(&[terminal(1, ""), attached(terminal(2, "")), terminal(3, "")]));
        assert_eq!(some.end(), &End::EndBackground { sessions: vec![(1, "k1".into()), (3, "k3".into())] });
        assert_eq!(some.end().label(), "End 2 Background Sessions");
        assert_eq!(some.end().confirm_label(), "End 2 Sessions");

        // An owner that may come back isn't stopped from under it.
        let settling = shown(View::of(&[terminal(1, ""), owned(terminal(2, ""), 2)]));
        assert_eq!(settling.end(), &End::EndBackground { sessions: vec![(1, "k1".into())] });
        assert_eq!(settling.end().label(), "End 1 Background Session");
        assert_eq!(settling.end().confirm_label(), "End 1 Session");
        assert_eq!(shown(View::of(&[terminal(1, "")])).end().confirm_label(), "End 1 Session and Stop");
    }

    #[test]
    fn tooltips() {
        let tooltip = |listing: &[SessionInfo]| View::of(listing).tooltip().unwrap();
        assert_eq!(
            tooltip(&[terminal(1, ""), terminal(2, ""), agent(3, AgentActivity::Idle)]),
            "Brindle: 2 terminals and 1 agent in the background"
        );
        assert_eq!(tooltip(&[terminal(1, "")]), "Brindle: 1 terminal in the background");
        assert_eq!(
            tooltip(&[agent(1, AgentActivity::Idle), agent(2, AgentActivity::Done), agent(3, AgentActivity::Working)]),
            "Brindle: 3 agents in the background"
        );
        assert_eq!(
            tooltip(&[terminal(1, ""), agent(2, AgentActivity::Blocked)]),
            "Brindle: 1 terminal and 1 agent in the background · 1 agent needs you"
        );
        assert_eq!(
            tooltip(&[agent(1, AgentActivity::Blocked), agent(2, AgentActivity::Blocked)]),
            "Brindle: 2 agents in the background · 2 agents need you"
        );
    }

    #[test]
    fn the_menu_rows() {
        let shown = shown(View::of(&[terminal(1, "htop")]));
        let labels: Vec<String> = shown.rows().iter().map(Row::label).collect();
        assert_eq!(
            labels,
            ["Brindle: 1 terminal in the background", "Open Brindle", "", "htop", "", "Stop Terminal Server"]
        );
        assert_eq!(menu_text("R&D_x", Mnemonic::Ampersand), "R&&D_x");
        assert_eq!(menu_text("R&D_x", Mnemonic::Underscore), "R&D__x");
    }

    #[test]
    fn picks() {
        let listing = [terminal(1, "a"), terminal(2, "b")];
        assert_eq!(on_pick(&Pick::Open, &listing), Effect::Launch(Launch::Plain));
        assert_eq!(on_pick(&Pick::More, &listing), Effect::Launch(Launch::Plain));
        let session = |id, key: &str| Pick::Session { id, key: key.to_string() };
        assert_eq!(on_pick(&session(2, "k2"), &listing), Effect::Launch(Launch::Attach(2)));
        assert_eq!(on_pick(&session(7, "k7"), &listing), Effect::Refresh, "gone");
        assert_eq!(on_pick(&session(2, "other"), &listing), Effect::Refresh, "re-keyed");
        let now_attached = [terminal(1, "a"), attached(terminal(2, "b"))];
        assert_eq!(on_pick(&session(2, "k2"), &now_attached), Effect::Refresh, "attached since");
    }

    #[test]
    fn the_end_is_decided_again_from_the_newest_listing() {
        assert_eq!(on_pick(&Pick::ConfirmEnd, &[terminal(1, ""), terminal(2, "")]), Effect::Stop);
        // A session became attached after the menu offered to stop the server.
        assert_eq!(
            on_pick(&Pick::ConfirmEnd, &[terminal(1, ""), attached(terminal(2, ""))]),
            Effect::Kill(vec![1])
        );
        assert_eq!(on_pick(&Pick::ConfirmEnd, &[attached(terminal(1, ""))]), Effect::Refresh);
        assert_eq!(on_pick(&Pick::ConfirmEnd, &[]), Effect::Refresh);
    }

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_start_gives_the_server_its_grace() {
        let start = Instant::now();
        let life = Life::new(start);
        let (life, step) = step(life, &Observation::Listed(Vec::new()), at(start, 2));
        assert_eq!(step, Step::Show(View::Hidden));
        assert_eq!(life.phase, Phase::Starting { since: start });
        let (life, next) = super::step(life, &Observation::Listed(Vec::new()), at(start, 10));
        assert_eq!(next, Step::Leave);
        assert_eq!(life.phase, Phase::Leaving);

        // A session within the grace: running, and then an empty listing leaves at once.
        let (life, next) = super::step(Life::new(start), &Observation::Listed(vec![terminal(1, "")]), at(start, 1));
        assert!(matches!(next, Step::Show(View::Shown(_))));
        assert_eq!(life.phase, Phase::Running);
        let (life, next) = super::step(life, &Observation::Listed(Vec::new()), at(start, 3));
        assert_eq!((life.phase, next), (Phase::Leaving, Step::Leave));
    }

    #[test]
    fn leaving_exits_or_retakes() {
        let start = Instant::now();
        let leaving = Life { phase: Phase::Leaving, unreachable_since: None };
        let (_, next) = step(leaving, &Observation::Listed(Vec::new()), start);
        assert_eq!(next, Step::Exit(ExitReason::NoSessions));
        let (life, next) = step(leaving, &Observation::Listed(vec![terminal(1, "")]), start);
        assert!(matches!(next, Step::Retake(View::Shown(_))));
        assert_eq!(life.phase, Phase::Running);
        // Attached only: retaken, and hidden.
        let (_, next) = step(leaving, &Observation::Listed(vec![attached(terminal(1, ""))]), start);
        assert_eq!(next, Step::Retake(View::Hidden));
        let (_, next) = step(life, &Observation::LockLost, start);
        assert_eq!(next, Step::Exit(ExitReason::Replaced));
        let (_, next) = step(leaving, &Observation::Unreachable, start);
        assert_eq!(next, Step::Exit(ExitReason::NoSessions));
    }

    #[test]
    fn an_unreachable_core_is_waited_for_up_to_the_limit() {
        let start = Instant::now();
        let running = Life { phase: Phase::Running, unreachable_since: None };
        let (life, next) = step(running, &Observation::Unreachable, start);
        assert_eq!(next, Step::Keep, "what it showed stays");
        let (life, next) = step(life, &Observation::Unreachable, at(start, 14));
        assert_eq!(next, Step::Keep);
        // Reached again: the count starts over.
        let (reached, _) = step(life, &Observation::Listed(vec![terminal(1, "")]), at(start, 14));
        assert_eq!(reached.unreachable_since, None);
        let (_, next) = step(life, &Observation::Unreachable, at(start, 15));
        assert_eq!(next, Step::Exit(ExitReason::ServerGone));
        // A tray started with no server exits too.
        let (life, _) = step(Life::new(start), &Observation::Unreachable, start);
        let (_, next) = step(life, &Observation::Unreachable, at(start, 15));
        assert_eq!(next, Step::Exit(ExitReason::ServerGone));
    }

    #[test]
    fn the_config_turns_it_off() {
        let start = Instant::now();
        let running = Life { phase: Phase::Running, unreachable_since: None };
        assert_eq!(step(running, &Observation::Config { tray: false }, start).1, Step::Exit(ExitReason::TurnedOff));
        assert_eq!(step(running, &Observation::Config { tray: true }, start), (running, Step::Keep));
    }

    #[test]
    fn the_fallbacks_notifications() {
        let one = View::of(&[terminal(1, "")]);
        let waiting = View::of(&[terminal(1, ""), agent(2, AgentActivity::Blocked)]);
        let idle = View::of(&[terminal(1, ""), agent(2, AgentActivity::Idle)]);
        assert_eq!(notice_for(&View::Hidden, &View::Hidden), Notice::Nothing);
        assert_eq!(
            notice_for(&View::Hidden, &one),
            Notice::Send {
                summary: "Brindle".into(),
                body: "1 terminal in the background. Click to open Brindle.".into()
            }
        );
        assert_eq!(notice_for(&one, &one), Notice::Nothing);
        assert_eq!(
            notice_for(&idle, &waiting),
            Notice::Send {
                summary: "Brindle".into(),
                body: "1 terminal and 1 agent in the background · 1 agent needs you. Click to open Brindle.".into()
            }
        );
        assert_eq!(notice_for(&waiting, &idle), Notice::Nothing, "fewer waiting");
        assert_eq!(notice_for(&one, &View::Hidden), Notice::Close);
    }

    #[test]
    fn failures_name_the_action_and_cause() {
        let app = "/opt/brindle";
        assert_eq!(
            failure_text(&Effect::Launch(Launch::Plain), app, "No such file or directory"),
            "Couldn't open Brindle: /opt/brindle: No such file or directory"
        );
        assert_eq!(failure_text(&Effect::Kill(vec![4]), app, "refused"), "Couldn't end session 4: refused");
        assert_eq!(failure_text(&Effect::Kill(vec![4, 5]), app, "x"), "Couldn't end the background sessions: x");
        assert_eq!(failure_text(&Effect::Stop, app, "x"), "Couldn't stop the terminal server: x");
    }

    #[test]
    fn the_stand_ins_lines() {
        assert_eq!(log_lines(&View::Hidden), ["hidden"]);
        let listing: Vec<SessionInfo> = (1..=21).map(|id| terminal(id, if id == 1 { "say \"hi\"" } else { "htop" })).collect();
        let lines = log_lines(&View::of(&listing));
        assert_eq!(
            lines[0],
            "shown terminals=21 agents=0 attention=0 tooltip=\"Brindle: 21 terminals in the background\""
        );
        assert_eq!(lines[1], "menu open \"Open Brindle\"");
        assert_eq!(lines[2], "menu session id=1 \"say \\\"hi\\\"\"");
        assert_eq!(lines[3], "menu session id=2 \"htop\"");
        assert_eq!(lines[22], "menu more 1");
        assert_eq!(lines[23], "menu end stop sessions=21 \"Stop Terminal Server\"");
        assert_eq!(lines.len(), 24);

        let lines = log_lines(&View::of(&[attached(terminal(1, "")), agent(2, AgentActivity::Blocked)]));
        assert_eq!(
            lines,
            [
                "shown terminals=0 agents=1 attention=1 tooltip=\"Brindle: 1 agent in the background · 1 agent needs you\"",
                "menu open \"Open Brindle\"",
                "menu session id=2 \"Fake · waiting for you\"",
                "menu end background sessions=1 \"End 1 Background Session\"",
            ]
        );
        assert_eq!(exit_line(ExitReason::NoSessions), "exit no-sessions");
        assert_eq!(exit_line(ExitReason::ServerGone), "exit server-gone");
        assert_eq!(exit_line(ExitReason::TurnedOff), "exit turned-off");
        assert_eq!(exit_line(ExitReason::Stopped), "exit stopped");
        assert_eq!(exit_line(ExitReason::Replaced), "exit replaced");
    }
}
