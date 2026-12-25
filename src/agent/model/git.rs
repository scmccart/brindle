//! An agent zone's git row (OpenSpec change `agents-git-status`, decisions
//! 5, 6 and 7), GPUI-free and pure (`fcis R1`, `R5`): [`GitWatch`] says
//! when the zone asks its host for its directory's git state (on opening,
//! a directory change and focus; the core reads again by itself after the
//! agent's tool calls and turns) and keeps what came back; [`GitView::of`]
//! says what the row and its hover card show, and [`fit_line`] what of the
//! dock's line a width keeps, the badges among it (OpenSpec change
//! `agents-breadcrumb-menus`). `now` is always passed in (`fcis R2`).

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::{GitRepo, GitState, Head};
use brindle_term_core::directory::{normal_dir, same_dir};
use brindle_term_core::shell_integration::{PathStyle, is_absolute_path};

use super::background::line_segments;
use super::limits::EpochSeconds;
use super::{NotSent, ReplyError};
use crate::directory_palette::{below_tilde, expand};

/// What makes a zone ask for its directory's git state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The zone opened, or its session started: its first ask.
    Opened,
    /// The zone's directory changed: what was known is of another one.
    DirectoryChanged,
    /// The zone gained focus, which catches changes made elsewhere (a
    /// commit in a terminal).
    Focused,
}

/// What the zone knows of its directory's git state: the wire's
/// [`GitState`], and what only Brindle can say (decision 6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GitShown {
    /// Nothing asked yet.
    #[default]
    NotAsked,
    /// Asked, nothing answered yet.
    Reading,
    /// The last answer, read at `at`.
    Known { state: GitState, at: EpochSeconds },
    /// The zone's core doesn't read git state (its `WELCOME` said so).
    Unsupported,
}

/// When a zone asks for its directory's git state, and what came back
/// (decision 5): at most one ask outstanding, a trigger meanwhile asking
/// once more on its answer; no ask while the host is disconnected or its
/// core can't read git state, which keeps the last state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitWatch {
    /// The directory asked about, in its host's path style.
    dir: Option<(String, PathStyle)>,
    shown: GitShown,
    /// The last repository read for `dir`, and when: shown, marked stale,
    /// under a later `TimedOut`.
    last_repo: Option<(GitRepo, EpochSeconds)>,
    /// The ask waiting for its answer, if any.
    asking: Option<Asking>,
}

/// The ask a zone waits on (`types R1`: whether to ask again means
/// something only while one waits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Asking {
    req: RequestId,
    /// A trigger came meanwhile: one more ask on its answer.
    again: bool,
}

impl GitWatch {
    /// `trigger` for the zone in `dir` (its host's `style`), `connected`
    /// or not: the directory to ask about, or `None` (no directory yet, a
    /// disconnected host, a core that can't read git state, or an ask
    /// already waiting, which then asks once more on its answer). The
    /// caller sends it and tells [`GitWatch::sent`] how that went.
    pub fn trigger(&mut self, trigger: Trigger, dir: Option<&str>, style: PathStyle, connected: bool) -> Option<String> {
        let dir = dir?;
        if self.moved(dir) {
            self.dir = Some((dir.to_owned(), style));
            if self.shown != GitShown::Unsupported {
                self.shown = GitShown::NotAsked;
            }
            self.last_repo = None;
            self.asking = None;
        }
        // Every trigger asks alike; a directory change was handled above
        // whichever trigger saw it first.
        let (Trigger::Opened | Trigger::DirectoryChanged | Trigger::Focused) = trigger;
        if self.shown == GitShown::Unsupported || !connected {
            return None;
        }
        if let Some(asking) = &mut self.asking {
            asking.again = true;
            return None;
        }
        Some(dir.to_owned())
    }

    /// How the ask [`GitWatch::trigger`] gave went: sent as request `req`,
    /// refused because the core doesn't read git state (the row is then
    /// unsupported), or not sent for another reason (the next trigger asks
    /// again).
    pub fn sent(&mut self, outcome: Result<RequestId, NotSent>) {
        match outcome {
            Ok(req) => {
                self.asking = Some(Asking { req, again: false });
                if self.shown == GitShown::NotAsked {
                    self.shown = GitShown::Reading;
                }
            }
            Err(NotSent::NotOffered) => {
                self.shown = GitShown::Unsupported;
                self.last_repo = None;
                self.asking = None;
            }
            Err(NotSent::Starting | NotSent::Gone | NotSent::LinkDown) => self.asking = None,
        }
    }

    /// `GIT` for `dir`, answering ask `request` or pushed, read at `now`:
    /// it replaces what was known when `dir` is the zone's. Gives the
    /// directory to ask about again when a trigger came while this ask
    /// waited.
    pub fn answered(&mut self, request: Option<RequestId>, dir: &str, state: GitState, now: EpochSeconds) -> Option<String> {
        let (known, _) = self.dir.as_ref()?;
        if known != dir {
            return None;
        }
        if let GitState::Repo(repo) = &state {
            self.last_repo = Some((GitRepo::clone(repo), now));
        }
        self.shown = GitShown::Known { state, at: now };
        let asking = self.asking.filter(|asking| request == Some(asking.req))?;
        self.asking = None;
        asking.again.then(|| dir.to_owned())
    }

    /// The reply to ask `request`, which a `GIT` didn't answer: the core
    /// refused it (shown as git's refusal), or it was lost with the link.
    /// Gives the directory to ask about again when a trigger came
    /// meanwhile; `None` for another request.
    pub fn replied(&mut self, request: RequestId, outcome: &Result<(), ReplyError>, now: EpochSeconds) -> Option<String> {
        let asking = self.asking.filter(|asking| asking.req == request)?;
        self.asking = None;
        match outcome {
            Err(ReplyError::Failed(message)) => {
                self.shown = GitShown::Known { state: GitState::Refused { message: message.clone() }, at: now };
            }
            Err(ReplyError::Unanswered(_) | ReplyError::NoPicture(..)) | Ok(()) => {}
        }
        let dir = self.dir.as_ref().map(|(dir, _)| dir.clone());
        asking.again.then_some(dir).flatten()
    }

    /// Whether `dir` isn't the directory the watch knows (none yet, or
    /// another).
    pub fn moved(&self, dir: &str) -> bool {
        self.dir.as_ref().is_none_or(|(known, _)| known != dir)
    }

    /// Whether `request` is the ask waiting for its answer.
    pub fn asks(&self, request: RequestId) -> bool {
        self.asking.is_some_and(|asking| asking.req == request)
    }

    pub fn shown(&self) -> &GitShown {
        &self.shown
    }

    /// What the row shows, `None` for no row.
    pub fn view(&self) -> Option<GitView> {
        let (dir, style) = self.dir.as_ref()?;
        GitView::of(&self.shown, self.last_repo.as_ref(), dir, *style)
    }
}

/// The directory a zone asks its host's git state of, in full (OpenSpec
/// change `agents-remote-home-paths`, decision 1): the core takes only an
/// absolute path, answers under it, and pushes under the conversation's.
/// The `zone`'s own directory when it is a full path, else its
/// `conversation`'s, which says where the agent's own `HOME` put a `~`;
/// while it has none, the zone's `~` as the `home` its host states, which
/// may be another. A conversation's directory that is no full path either is
/// asked about as it is, for the core to say why not, but never a `~`, which
/// the core can't name. `None`, nothing asked, while none of these is known.
pub fn git_dir(zone: Option<&str>, conversation: Option<&str>, home: Option<&str>, style: PathStyle) -> Option<String> {
    let own = own_dir(zone, conversation, style).or_else(|| full_dir(&expand(zone?, home, style), style));
    let said = conversation.filter(|dir| !dir.is_empty() && below_tilde(dir, style).is_none());
    own.or_else(|| said.map(|dir| normal_dir(dir, style)))
}

/// Whether `dir`, in `style`'s normal form, names its place in full. On
/// Windows one on a share or another device does (`\\server\share\…`,
/// `\\wsl.localhost\…`, `\\?\…`), though [`is_absolute_path`] takes only a
/// drive's: an agent works in one, and its core refuses the ask, which the
/// row then says, but pushes the state after the agent's work.
fn in_full(dir: &str, style: PathStyle) -> bool {
    let on_a_device = match style {
        PathStyle::Posix => false,
        PathStyle::Windows => matches!(dir.as_bytes(), [b'\\' | b'/', b'\\' | b'/', ..]),
    };
    on_a_device || is_absolute_path(dir, style)
}

/// `dir` in `style`'s normal form, when it names its place in full.
fn full_dir(dir: &str, style: PathStyle) -> Option<String> {
    Some(normal_dir(dir, style)).filter(|dir| in_full(dir, style))
}

/// The full directory a zone's agent really runs in, as far as the zone
/// and its conversation say (OpenSpec change `agents-resume-asks-directory`,
/// decision 5): the `zone`'s own directory when it is a full path, else
/// the `conversation`'s, which says where the agent's own `HOME` put a
/// `~`. `None` while neither is a full path: no host's home stands in.
pub fn own_dir(zone: Option<&str>, conversation: Option<&str>, style: PathStyle) -> Option<String> {
    let full = |dir: &str| full_dir(dir, style);
    zone.and_then(full).or_else(|| conversation.and_then(full))
}

/// What a badge of the row says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeKind {
    /// The repository's top-level directory name.
    Repo,
    /// The branch, `detached` and the short commit, or a branch with no
    /// commits.
    Branch,
    /// The linked worktree's name.
    Worktree,
    /// Commits ahead and behind the upstream.
    AheadBehind,
    /// Lines added and removed against `HEAD`.
    Lines,
    /// The changed-files mark and its count.
    Changed,
    /// A muted state's word: `no git`, `git error`, `git slow`.
    Muted,
}

/// One badge: what it says and its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitBadge {
    pub kind: BadgeKind,
    pub label: String,
}

/// How the git row's badges read (`types R1`: one of three, never two at
/// once).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowTone {
    /// A repository as last read.
    Normal,
    /// An earlier repository kept under a read that was too slow.
    Stale,
    /// A state the user can act on, no repository shown: `no git`, `git
    /// error`, `git slow`.
    Muted,
}

/// The git row and its hover card (decision 6): the badges in order, how
/// they read, the trigger's accessible name, and what the card says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitView {
    pub badges: Vec<GitBadge>,
    pub tone: RowTone,
    /// The trigger's name: "Repository brindle: main, 2 ahead, 5 changed
    /// files", "Repository: …" when the row doesn't name it.
    pub name: String,
    facts: Card,
}

/// What the hover card says, before the read's age.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Card {
    Repo { repo: Box<GitRepo>, at: EpochSeconds, slow: bool },
    NoGit,
    Refused(String),
    Slow,
}

/// What a too-slow status says.
const SLOW: &str = "git status took over 2 s in this directory";

impl GitView {
    /// The row for `shown`, `last_repo` the last repository read, the
    /// zone in `dir` (its host's `style`): `None` (no row, no height) for
    /// no repository, a core that can't read git state, and before the
    /// first answer; a muted badge for no git, a refusal and a first read
    /// too slow; the last repository marked stale under a later slow one.
    pub fn of(shown: &GitShown, last_repo: Option<&(GitRepo, EpochSeconds)>, dir: &str, style: PathStyle) -> Option<GitView> {
        let muted = |label: &str, facts: Card| GitView {
            badges: vec![GitBadge { kind: BadgeKind::Muted, label: label.into() }],
            tone: RowTone::Muted,
            name: format!("Repository: {label}"),
            facts,
        };
        match shown {
            GitShown::NotAsked | GitShown::Unsupported => None,
            GitShown::Reading => last_repo.map(|(repo, at)| Self::repo(repo, *at, dir, style, false)),
            GitShown::Known { state, at } => match state {
                GitState::Repo(repo) => Some(Self::repo(repo, *at, dir, style, false)),
                GitState::NotARepo => None,
                GitState::NoGit => Some(muted("no git", Card::NoGit)),
                GitState::Refused { message } => Some(muted("git error", Card::Refused(message.clone()))),
                GitState::TimedOut => match last_repo {
                    Some((repo, at)) => Some(Self::repo(repo, *at, dir, style, true)),
                    None => Some(muted("git slow", Card::Slow)),
                },
            },
        }
    }

    fn repo(repo: &GitRepo, at: EpochSeconds, dir: &str, style: PathStyle, stale: bool) -> GitView {
        let mut badges = Vec::new();
        let name = repo_name(dir, repo, style);
        if let Some(name) = &name {
            badges.push(GitBadge { kind: BadgeKind::Repo, label: name.clone() });
        }
        let branch = match &repo.head {
            Head::Branch { name } => name.clone(),
            Head::Detached { oid } => format!("detached {}", short(oid)),
            Head::Unborn { name } => format!("{name} (no commits)"),
        };
        badges.push(GitBadge { kind: BadgeKind::Branch, label: branch.clone() });
        if let Some(worktree) = &repo.worktree {
            badges.push(GitBadge { kind: BadgeKind::Worktree, label: format!("wt {}", worktree.name) });
        }
        let (ahead, behind) = repo.upstream.as_ref().map_or((0, 0), |upstream| (upstream.ahead, upstream.behind));
        let counts: Vec<String> =
            [(ahead, "↑"), (behind, "↓")].into_iter().filter(|(n, _)| *n > 0).map(|(n, mark)| format!("{mark}{n}")).collect();
        if !counts.is_empty() {
            badges.push(GitBadge { kind: BadgeKind::AheadBehind, label: counts.join(" ") });
        }
        if let Some(lines) = repo.lines.filter(|lines| lines.added > 0 || lines.removed > 0) {
            let parts: Vec<String> = [(lines.added, "+"), (lines.removed, "−")]
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, mark)| format!("{mark}{n}"))
                .collect();
            badges.push(GitBadge { kind: BadgeKind::Lines, label: parts.join(" ") });
        }
        let changed = repo.changed;
        if changed > 0 {
            badges.push(GitBadge { kind: BadgeKind::Changed, label: format!("● {changed}") });
        }
        let mut said = vec![branch];
        if ahead > 0 {
            said.push(format!("{ahead} ahead"));
        }
        if behind > 0 {
            said.push(format!("{behind} behind"));
        }
        if changed > 0 {
            said.push(format!("{changed} changed file{}", if changed == 1 { "" } else { "s" }));
        }
        let named = name.map_or(String::new(), |name| format!(" {name}"));
        GitView {
            badges,
            tone: if stale { RowTone::Stale } else { RowTone::Normal },
            name: format!("Repository{named}: {}", said.join(", ")),
            facts: Card::Repo { repo: Box::new(repo.clone()), at, slow: stale },
        }
    }

    /// The hover card's lines at `now`, the zone's host named `host`
    /// ("this machine" for a local one).
    pub fn card(&self, host: &str, now: EpochSeconds) -> Vec<String> {
        match &self.facts {
            Card::NoGit => vec![format!("git isn't installed on {host}, or isn't on its terminal server's PATH")],
            Card::Refused(message) => vec![message.clone()],
            Card::Slow => vec![SLOW.to_string()],
            Card::Repo { repo, at, slow } => {
                let mut lines = Vec::new();
                if let Some(top) = &repo.top {
                    lines.push(top.clone());
                }
                lines.push(match &repo.head {
                    Head::Branch { name } => format!("branch {name}"),
                    Head::Detached { oid } => format!("detached at {}", short(oid)),
                    Head::Unborn { name } => format!("branch {name}, no commits yet"),
                });
                if let Some(oid) = &repo.oid {
                    lines.push(format!("commit {}", short(oid)));
                }
                match &repo.upstream {
                    Some(upstream) if upstream.gone => lines.push(format!("upstream {} is gone", upstream.name)),
                    Some(upstream) => {
                        lines.push(format!("upstream {}, {} ahead, {} behind", upstream.name, upstream.ahead, upstream.behind));
                    }
                    None => lines.push("no upstream".to_string()),
                }
                if let Some(worktree) = &repo.worktree {
                    lines.push(format!("worktree {} at {}", worktree.name, worktree.path));
                    lines.push(format!("main worktree {}", worktree.main));
                }
                let untracked = match repo.untracked {
                    Some(untracked) => format!("untracked {untracked}"),
                    None => "untracked not counted (git took over 2 s)".to_string(),
                };
                lines.push(format!(
                    "staged {}, unstaged {}, {untracked}, conflicted {}",
                    repo.staged, repo.unstaged, repo.conflicted
                ));
                if let Some(changes) = repo.lines {
                    lines.push(format!("lines +{} −{}", changes.added, changes.removed));
                }
                if repo.partial {
                    lines.push("partial: git printed more than was read".to_string());
                }
                lines.push(format!("read {} ago", age(*at, now)));
                if *slow {
                    lines.push(SLOW.to_string());
                }
                lines
            }
        }
    }
}

/// How much of the directory the line shows (decision 3, steps 6 and 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirFit {
    Full,
    /// `…/last`.
    Short,
    Gone,
}

/// The widths of the dock line's parts, in pixels, measured in prepaint
/// (`agents-breadcrumb-menus`, decision 3; `agents-git-in-breadcrumb`,
/// decision 3). A segment's separator to the one before it is counted in
/// `join`; the git badges' gap to the directory before them, inside the
/// first segment, in `git_gap`; each git badge's width has its own gap in
/// it.
#[derive(Clone, Debug, PartialEq)]
pub struct LineWidths {
    /// The directory's full and short widths, `None` without a directory.
    pub dir: Option<(f32, f32)>,
    /// The conversation button at its full label, and with the label cut to
    /// its least.
    pub conversation: f32,
    pub conversation_least: f32,
    /// The tasks button at its full words and its short ones, `None`
    /// without one.
    pub tasks: Option<(f32, f32)>,
    /// The space between two segments of the breadcrumb.
    pub join: f32,
    /// The space between the directory and the git badges after it.
    pub git_gap: f32,
    /// The git badges' widths, in order, and the branch's with its label cut
    /// to its least.
    pub git: Vec<f32>,
    pub branch_least: f32,
}

/// What the dock line keeps at a width (decision 3).
#[derive(Clone, Debug, PartialEq)]
pub struct LineFit {
    /// Each git badge kept or not.
    pub git: Vec<bool>,
    pub dir: DirFit,
    /// The tasks button reads `2` for `2 tasks`.
    pub tasks_short: bool,
    /// The branch's label ends in an ellipsis.
    pub branch_cut: bool,
    /// The conversation's label ends in an ellipsis at most this wide.
    pub conversation_max: Option<f32>,
    /// What the git row may take of the line, when it has badges.
    pub git_room: f32,
}

/// Which parts of the dock line a row `room` wide keeps (decision 3), the
/// steps in order, each taken only while the line is too wide: the git
/// row's changed-files mark, lines, ahead and behind, worktree and
/// repository name, then the directory is shortened, `2 tasks` becomes `2`,
/// the branch ends in an ellipsis, the conversation's label ends in an
/// ellipsis, and the directory goes. The conversation button and the tasks
/// button never go. The line's segments are [`line_segments`]': the first
/// holds the directory and the badges kept, a join comes between two
/// segments, and the gap only between a directory and the badges after it.
pub fn fit_line(view: Option<&GitView>, widths: &LineWidths, room: f32) -> LineFit {
    let git_widths: &[f32] = if view.is_some() { &widths.git } else { &[] };
    let branch = view.and_then(|view| view.badges.iter().position(|badge| matches!(badge.kind, BadgeKind::Branch | BadgeKind::Muted)));
    let mut fit = LineFit {
        git: vec![true; git_widths.len()],
        dir: if widths.dir.is_some() { DirFit::Full } else { DirFit::Gone },
        tasks_short: false,
        branch_cut: false,
        conversation_max: None,
        git_room: 0.,
    };
    // The directory's width as the fit shows it, `None` while it is gone.
    let dir_width = |fit: &LineFit| match (widths.dir, fit.dir) {
        (Some((full, _)), DirFit::Full) => Some(full),
        (Some((_, short)), DirFit::Short) => Some(short),
        (Some(_), DirFit::Gone) | (None, _) => None,
    };
    let total = |fit: &LineFit| -> f32 {
        let dir = dir_width(fit);
        let git_kept = fit.git.iter().any(|kept| *kept);
        let git: f32 = git_widths
            .iter()
            .enumerate()
            .filter(|(ix, _)| fit.git[*ix])
            .map(|(ix, width)| if fit.branch_cut && Some(ix) == branch { widths.branch_least } else { *width })
            .sum();
        let mut sum = dir.unwrap_or(0.) + if git_kept { git } else { 0. };
        if dir.is_some() && git_kept {
            sum += widths.git_gap;
        }
        sum += fit.conversation_max.unwrap_or(widths.conversation);
        if let Some((full, short)) = widths.tasks {
            sum += if fit.tasks_short { short } else { full };
        }
        let segments = line_segments(dir.is_some(), git_kept, widths.tasks.is_some()).len();
        sum + widths.join * (segments - 1) as f32
    };
    let done = |fit: &mut LineFit| {
        let others = {
            let mut without = fit.clone();
            without.git = vec![false; without.git.len()];
            total(&without)
        };
        // Adding the badges costs the gap after a directory, else a segment.
        let adds = if dir_width(fit).is_some() { widths.git_gap } else { widths.join };
        fit.git_room = (room - others - adds).max(0.);
        total(fit) <= room
    };
    if done(&mut fit) {
        return fit;
    }
    if let Some(view) = view {
        for kind in [BadgeKind::Changed, BadgeKind::Lines, BadgeKind::AheadBehind, BadgeKind::Worktree, BadgeKind::Repo] {
            if let Some(ix) = view.badges.iter().position(|badge| badge.kind == kind) {
                fit.git[ix] = false;
                if done(&mut fit) {
                    return fit;
                }
            }
        }
    }
    if widths.dir.is_some() {
        fit.dir = DirFit::Short;
        if done(&mut fit) {
            return fit;
        }
    }
    if widths.tasks.is_some() {
        fit.tasks_short = true;
        if done(&mut fit) {
            return fit;
        }
    }
    if branch.is_some() {
        fit.branch_cut = true;
        if done(&mut fit) {
            return fit;
        }
    }
    // The conversation's label takes what the others leave, at least its
    // least.
    let mut others = fit.clone();
    others.conversation_max = Some(0.);
    fit.conversation_max = Some((room - total(&others)).max(widths.conversation_least).min(widths.conversation));
    if done(&mut fit) {
        return fit;
    }
    if widths.dir.is_some() {
        fit.dir = DirFit::Gone;
        let mut others = fit.clone();
        others.conversation_max = Some(0.);
        fit.conversation_max = Some((room - total(&others)).max(widths.conversation_least).min(widths.conversation));
        done(&mut fit);
    }
    fit
}

/// A commit's first 7 hex digits.
fn short(oid: &str) -> &str {
    oid.get(..7).unwrap_or(oid)
}

/// How long ago `at` was at `now`: seconds, minutes, then hours.
fn age(at: EpochSeconds, now: EpochSeconds) -> String {
    let seconds = now.0.saturating_sub(at.0);
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min", seconds / 60),
        _ => format!("{} h", seconds / 3_600),
    }
}

/// The repository's name the row starts with (decision 6, the user's
/// addition): the top level's last component, `None` when the zone's
/// directory is the top level (git's empty prefix, which holds through a
/// symlink, or the same directory in `style`), and without a top level.
pub fn repo_name(dir: &str, repo: &GitRepo, style: PathStyle) -> Option<String> {
    let top = repo.top.as_deref()?;
    if repo.prefix.as_deref() == Some("") || same_dir(dir, top, style) {
        return None;
    }
    let separators: &[char] = match style {
        PathStyle::Posix => &['/'],
        PathStyle::Windows => &['/', '\\'],
    };
    top.trim_end_matches(separators).rsplit(separators).next().filter(|name| !name.is_empty()).map(str::to_owned)
}

/// The `--- git` line's fields after `state=` (decision 6): `repo` only
/// when the row names it, absent fields left out; `None` before any ask.
pub fn dump_fields(watch: &GitWatch) -> Option<String> {
    let (dir, style) = watch.dir.as_ref()?;
    let repo_fields = |repo: &GitRepo| {
        let mut out = String::new();
        if let Some(name) = repo_name(dir, repo, *style) {
            out.push_str(&format!(" repo={name:?}"));
        }
        match &repo.head {
            Head::Branch { name } => out.push_str(&format!(" branch={name:?}")),
            Head::Unborn { name } => out.push_str(&format!(" branch={name:?} unborn")),
            Head::Detached { oid } => out.push_str(&format!(" detached={:?}", short(oid))),
        }
        if let Some(upstream) = &repo.upstream {
            out.push_str(&format!(" ahead={} behind={}", upstream.ahead, upstream.behind));
            if upstream.gone {
                out.push_str(" gone");
            }
        }
        out.push_str(&format!(" staged={} unstaged={}", repo.staged, repo.unstaged));
        if let Some(untracked) = repo.untracked {
            out.push_str(&format!(" untracked={untracked}"));
        }
        out.push_str(&format!(" conflicted={}", repo.conflicted));
        if let Some(lines) = repo.lines {
            out.push_str(&format!(" added={} removed={}", lines.added, lines.removed));
        }
        if let Some(worktree) = &repo.worktree {
            out.push_str(&format!(" worktree={:?}", worktree.name));
        }
        out
    };
    Some(match &watch.shown {
        GitShown::NotAsked => return None,
        GitShown::Unsupported => "unsupported".to_string(),
        GitShown::Reading => "reading".to_string(),
        GitShown::Known { state, .. } => match state {
            GitState::Repo(repo) => format!("repo{}", repo_fields(repo)),
            GitState::NotARepo => "not-a-repo".to_string(),
            GitState::NoGit => "no-git".to_string(),
            GitState::Refused { message } => format!("refused message={message:?}"),
            GitState::TimedOut => match &watch.last_repo {
                Some((repo, _)) => format!("timed-out stale{}", repo_fields(repo)),
                None => "timed-out".to_string(),
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_remote_protocol::client::{GitLines, Upstream, Worktree};

    const POSIX: PathStyle = PathStyle::Posix;
    const WINDOWS: PathStyle = PathStyle::Windows;
    const NOW: EpochSeconds = EpochSeconds(1_000_000);

    fn repo_state(repo: GitRepo) -> GitState {
        GitState::Repo(Box::new(repo))
    }

    fn repo(top: &str, prefix: &str) -> GitRepo {
        GitRepo {
            head: Head::Branch { name: "main".into() },
            oid: Some("e8d58a52e671d21db4e9a04cab2ca6fbbbd7814f".into()),
            upstream: Some(Upstream { name: "origin/main".into(), ahead: 2, behind: 0, gone: false }),
            worktree: None,
            top: Some(top.into()),
            prefix: Some(prefix.into()),
            staged: 1,
            unstaged: 3,
            conflicted: 0,
            untracked: Some(1),
            // The staged file was changed again: five files.
            changed: 5,
            lines: Some(GitLines { added: 120, removed: 34 }),
            partial: false,
        }
    }

    fn labels(view: &GitView) -> Vec<&str> {
        view.badges.iter().map(|badge| badge.label.as_str()).collect()
    }

    fn watching(dir: &str) -> GitWatch {
        let mut watch = GitWatch::default();
        assert_eq!(watch.trigger(Trigger::Opened, Some(dir), POSIX, true).as_deref(), Some(dir));
        watch.sent(Ok(1));
        watch
    }

    /// `agents-remote-home-paths` decision 1's table, in both styles: git is
    /// asked only of a full path.
    #[test]
    fn git_is_asked_of_the_zones_directory_in_full_else_its_conversations() {
        // The zone's directory, its conversation's, the home, and what is asked.
        type Case = (Option<&'static str>, Option<&'static str>, Option<&'static str>, Option<&'static str>);
        let posix: [Case; 9] = [
            // Absolute: it, in its normal form, whatever else is known.
            (Some("/srv/app/"), Some("/srv/link"), Some("/home/u"), Some("/srv/app")),
            // `~`: the conversation's, whatever home the host states.
            (Some("~/src/garden"), Some("/data/u/src/garden"), Some("/home/u"), Some("/data/u/src/garden")),
            (Some("~/src/garden"), Some("/home/u/src/garden"), None, Some("/home/u/src/garden")),
            // `~` with no conversation yet: by the stated home, when known.
            (Some("~/src"), None, Some("/home/u"), Some("/home/u/src")),
            (Some("~"), None, None, None),
            // None: the conversation's.
            (None, Some("/home/u/src"), None, Some("/home/u/src")),
            // Neither in full: nothing is asked.
            (Some("~/src"), Some("~/src"), None, None),
            (Some("src"), None, Some("/home/u"), None),
            (None, None, Some("/home/u"), None),
        ];
        let windows: [Case; 20] = [
            // On a drive, however it is written: its normal form, which is
            // what the core answers and pushes under.
            (Some(r"C:\src\api"), None, None, Some(r"C:\src\api")),
            (Some("c:/src/api/"), None, None, Some(r"C:\src\api")),
            (Some(r"c:\src\api"), Some(r"C:\src\api"), None, Some(r"C:\src\api")),
            (Some(r"\\?\C:\src\api"), None, None, Some(r"C:\src\api")),
            (Some("/C:/src/api"), None, None, Some(r"C:\src\api")),
            // On a share or another device: in full too. The core refuses
            // the ask, and pushes the state as the agent works there.
            (Some(r"\\server\share\proj\"), None, None, Some(r"\\server\share\proj")),
            (Some("//server/share/proj"), None, None, Some("//server/share/proj")),
            (Some(r"\\wsl.localhost\Ubuntu\home\u\src"), None, None, Some(r"\\wsl.localhost\Ubuntu\home\u\src")),
            // The verbatim form of a share is the share's plain one.
            (Some(r"\\?\UNC\server\share\proj"), None, None, Some(r"\\server\share\proj")),
            (None, Some(r"\\server\share\proj"), None, Some(r"\\server\share\proj")),
            (Some(r"~\src"), None, Some(r"\\server\users\u"), Some(r"\\server\users\u\src")),
            (Some(r"~\src"), None, Some(r"C:\Users\u"), Some(r"C:\Users\u\src")),
            (Some("~/src"), Some(r"C:\Users\u\src"), None, Some(r"C:\Users\u\src")),
            // Not in full there (Git Bash's and WSL's, on no drive, from a
            // drive's own directory): the core starts the agent at home,
            // which its conversation says.
            (Some("/c/Users/u/src"), None, None, None),
            (Some("/c/Users/u/src"), Some(r"C:\Users\u"), None, Some(r"C:\Users\u")),
            (Some("/mnt/c/src"), Some(r"C:\Users\u"), None, Some(r"C:\Users\u")),
            (Some(r"\src"), Some(r"C:\Users\u"), None, Some(r"C:\Users\u")),
            (Some("C:src"), Some(r"C:\Users\u"), None, Some(r"C:\Users\u")),
            // A conversation that says no more: as it says, for the core to
            // say what is wrong with it, but never a `~`.
            (Some("/c/src"), Some("/c/src"), None, Some("/c/src")),
            (Some(r"~\src"), Some(r"~\src"), None, None),
        ];
        for (style, cases) in [(POSIX, &posix[..]), (WINDOWS, &windows[..])] {
            for &(zone, conversation, home, asked) in cases {
                let got = git_dir(zone, conversation, home, style);
                assert_eq!(got.as_deref(), asked, "{zone:?} with {conversation:?}, home {home:?}, {style:?}");
            }
        }
    }

    /// `agents-resume-asks-directory` decision 5: where an agent really
    /// runs is what the zone or its conversation says in full, with no home
    /// standing in for a `~`.
    #[test]
    fn an_agents_own_directory_is_in_full_or_unknown() {
        assert_eq!(own_dir(Some("/srv/app/"), Some("/srv/link"), POSIX).as_deref(), Some("/srv/app"));
        assert_eq!(own_dir(Some("~/src"), Some("/data/u/src"), POSIX).as_deref(), Some("/data/u/src"));
        assert_eq!(own_dir(None, Some("/home/u/src"), POSIX).as_deref(), Some("/home/u/src"));
        assert_eq!(own_dir(Some("~/src"), None, POSIX), None, "the host's home is no answer");
        // On Windows a share names its place in full, as a drive does.
        let share = r"\\server\code\api";
        assert_eq!(own_dir(Some(share), Some(r"C:\w"), PathStyle::Windows).as_deref(), Some(share));
        assert_eq!(own_dir(Some(r"~\src"), Some(share), PathStyle::Windows).as_deref(), Some(share));
        assert_eq!(own_dir(Some("~/src"), Some("~/src"), POSIX), None);
        assert_eq!(own_dir(Some("~/src"), Some(r"C:\Users\u\src"), WINDOWS).as_deref(), Some(r"C:\Users\u\src"));
    }

    #[test]
    fn each_trigger_asks_and_one_ask_waits_at_a_time() {
        let mut watch = GitWatch::default();
        assert_eq!(watch.trigger(Trigger::Opened, None, POSIX, true), None, "no directory yet");
        assert_eq!(watch.trigger(Trigger::Opened, Some("/srv/app"), POSIX, true).as_deref(), Some("/srv/app"));
        watch.sent(Ok(1));
        assert_eq!(watch.shown(), &GitShown::Reading);
        // A trigger while the ask waits asks once more on its answer.
        assert_eq!(watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true), None);
        assert_eq!(watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true), None);
        let again = watch.answered(Some(1), "/srv/app", GitState::NotARepo, NOW);
        assert_eq!(again.as_deref(), Some("/srv/app"));
        watch.sent(Ok(2));
        assert_eq!(watch.answered(Some(2), "/srv/app", GitState::NotARepo, NOW), None, "asked once more, not twice");
        // Focus after the answer asks again.
        assert_eq!(watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true).as_deref(), Some("/srv/app"));
    }

    #[test]
    fn nothing_is_asked_while_disconnected_or_unsupported() {
        let mut watch = GitWatch::default();
        assert_eq!(watch.trigger(Trigger::Opened, Some("/srv/app"), POSIX, false), None, "disconnected");
        assert_eq!(watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true).as_deref(), Some("/srv/app"));
        watch.sent(Err(NotSent::NotOffered));
        assert_eq!(watch.shown(), &GitShown::Unsupported);
        assert_eq!(watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true), None);
        assert_eq!(watch.trigger(Trigger::DirectoryChanged, Some("/srv/web"), POSIX, true), None, "the host's core still can't");
        assert_eq!(watch.view(), None);
        // An ask that couldn't go for another reason asks on the next trigger.
        let mut watch = GitWatch::default();
        watch.trigger(Trigger::Opened, Some("/srv/app"), POSIX, true);
        watch.sent(Err(NotSent::LinkDown));
        assert_eq!(watch.shown(), &GitShown::NotAsked);
        assert_eq!(watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true).as_deref(), Some("/srv/app"));
    }

    #[test]
    fn a_pushed_state_replaces_the_row_and_another_directorys_is_ignored() {
        let mut watch = watching("/srv/app");
        watch.answered(Some(1), "/srv/app", repo_state(repo("/srv/app", "")), NOW);
        let mut later = repo("/srv/app", "");
        later.unstaged = 4;
        assert_eq!(watch.answered(None, "/srv/app", repo_state(later.clone()), EpochSeconds(NOW.0 + 9)), None);
        assert_eq!(watch.shown(), &GitShown::Known { state: repo_state(later), at: EpochSeconds(NOW.0 + 9) });
        assert_eq!(watch.answered(None, "/srv/web", GitState::NotARepo, NOW), None);
        assert!(matches!(watch.shown(), GitShown::Known { state: GitState::Repo(_), .. }));
        // A pushed state doesn't end the ask waiting.
        watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true);
        watch.sent(Ok(5));
        watch.answered(None, "/srv/app", GitState::NotARepo, NOW);
        assert!(watch.asks(5));
    }

    #[test]
    fn a_directory_change_forgets_the_other_directorys_state() {
        let mut watch = watching("/srv/app");
        watch.answered(Some(1), "/srv/app", repo_state(repo("/srv/app", "")), NOW);
        assert_eq!(watch.trigger(Trigger::DirectoryChanged, Some("/tmp"), POSIX, true).as_deref(), Some("/tmp"));
        assert_eq!(watch.shown(), &GitShown::NotAsked);
        watch.sent(Ok(2));
        assert_eq!(watch.view(), None, "nothing known of /tmp yet");
        // The old directory's late answer is ignored.
        watch.answered(Some(1), "/srv/app", repo_state(repo("/srv/app", "")), NOW);
        assert_eq!(watch.shown(), &GitShown::Reading);
    }

    #[test]
    fn a_refused_ask_shows_the_refusal_and_a_lost_one_asks_again() {
        let mut watch = watching("/srv/app");
        watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true);
        assert_eq!(watch.replied(9, &Err(ReplyError::Failed("x".into())), NOW), None, "another request");
        let again = watch.replied(1, &Err(ReplyError::Unanswered("link".into())), NOW);
        assert_eq!(again.as_deref(), Some("/srv/app"));
        watch.sent(Ok(2));
        watch.replied(2, &Err(ReplyError::Failed("a git state read takes a path of at most 4096 bytes, not 5000".into())), NOW);
        assert!(matches!(watch.shown(), GitShown::Known { state: GitState::Refused { .. }, .. }));
    }

    #[test]
    fn the_rows_parts_for_each_state() {
        let view = |shown: &GitShown, last: Option<&(GitRepo, EpochSeconds)>| GitView::of(shown, last, "/srv/app", POSIX);
        let known = |state: GitState| GitShown::Known { state, at: NOW };
        // No row before an answer, outside a repository, and on an older host.
        assert_eq!(view(&GitShown::NotAsked, None), None);
        assert_eq!(view(&GitShown::Reading, None), None);
        assert_eq!(view(&GitShown::Unsupported, None), None);
        assert_eq!(view(&known(GitState::NotARepo), None), None);
        // A repository at its top level: no name.
        let top = view(&known(repo_state(repo("/srv/app", ""))), None).unwrap();
        assert_eq!(labels(&top), ["main", "↑2", "+120 −34", "● 5"]);
        assert_eq!(top.name, "Repository: main, 2 ahead, 5 changed files");
        assert_eq!(top.tone, RowTone::Normal);
        // A file staged and changed again is one changed file, not two.
        let mut again = repo("/srv/app", "");
        (again.staged, again.unstaged, again.untracked, again.changed) = (1, 1, Some(0), 1);
        let again = view(&known(repo_state(again)), None).unwrap();
        assert_eq!(labels(&again).last(), Some(&"● 1"));
        assert!(again.name.ends_with("1 changed file"), "{}", again.name);
        // In a subdirectory, the name first.
        let sub = GitView::of(&known(repo_state(repo("/home/u/src/brindle", "remote-agent"))), None, "/home/u/src/brindle/remote-agent", POSIX)
            .unwrap();
        assert_eq!(labels(&sub)[..2], ["brindle", "main"]);
        assert_eq!(sub.name, "Repository brindle: main, 2 ahead, 5 changed files");
        // A clean checkout level with its upstream: the branch alone.
        let mut clean = repo("/srv/app", "");
        clean.upstream = Some(Upstream { name: "origin/main".into(), ahead: 0, behind: 0, gone: false });
        (clean.staged, clean.unstaged, clean.untracked, clean.changed, clean.lines) = (0, 0, Some(0), 0, Some(GitLines::default()));
        assert_eq!(labels(&view(&known(repo_state(clean)), None).unwrap()), ["main"]);
        // Detached in a linked worktree's top level.
        let mut detached = repo("/home/u/wt/feature-x", "");
        detached.head = Head::Detached { oid: "a1b2c3d4e5".into() };
        detached.worktree = Some(Worktree { name: "feature-x".into(), path: "/home/u/wt/feature-x".into(), main: "/srv/app".into() });
        (detached.upstream, detached.staged, detached.unstaged, detached.untracked, detached.changed, detached.lines) =
            (None, 0, 0, Some(0), 0, None);
        let row = GitView::of(&known(repo_state(detached)), None, "/home/u/wt/feature-x", POSIX).unwrap();
        assert_eq!(labels(&row), ["detached a1b2c3d", "wt feature-x"]);
        // An unborn branch.
        let mut unborn = repo("/srv/app", "");
        unborn.head = Head::Unborn { name: "main".into() };
        assert_eq!(labels(&view(&known(repo_state(unborn)), None).unwrap())[0], "main (no commits)");
        // The muted states.
        let no_git = view(&known(GitState::NoGit), None).unwrap();
        assert_eq!((labels(&no_git), no_git.tone), (vec!["no git"], RowTone::Muted));
        assert_eq!(no_git.card("A8", NOW), ["git isn't installed on A8, or isn't on its terminal server's PATH"]);
        let refused = view(&known(GitState::Refused { message: "detected dubious ownership".into() }), None).unwrap();
        assert_eq!((labels(&refused), refused.card("A8", NOW)), (vec!["git error"], vec!["detected dubious ownership".to_string()]));
        let slow = view(&known(GitState::TimedOut), None).unwrap();
        assert_eq!(labels(&slow), ["git slow"]);
        assert_eq!(slow.card("A8", NOW), [SLOW]);
    }

    #[test]
    fn a_slow_read_after_a_repository_keeps_it_marked_stale() {
        let mut watch = watching("/srv/app");
        watch.answered(Some(1), "/srv/app", repo_state(repo("/srv/app", "")), NOW);
        watch.answered(None, "/srv/app", GitState::TimedOut, EpochSeconds(NOW.0 + 30));
        let view = watch.view().unwrap();
        assert_eq!(view.tone, RowTone::Stale);
        assert_eq!(labels(&view)[0], "main");
        let card = view.card("this machine", EpochSeconds(NOW.0 + 40));
        assert_eq!(card.last().map(String::as_str), Some(SLOW));
        assert!(card.contains(&"read 40 s ago".to_string()), "{card:?}");
        // A read under way after a known state keeps the known row.
        watch.trigger(Trigger::Focused, Some("/srv/app"), POSIX, true);
        watch.sent(Ok(2));
        assert!(watch.view().is_some());
    }

    #[test]
    fn the_hover_cards_lines() {
        let mut found = repo("/srv/app", "src");
        found.untracked = None;
        let view = GitView::of(&GitShown::Known { state: repo_state(found), at: NOW }, None, "/srv/app/src", POSIX).unwrap();
        assert_eq!(
            view.card("A8", EpochSeconds(NOW.0 + 12)),
            [
                "/srv/app",
                "branch main",
                "commit e8d58a5",
                "upstream origin/main, 2 ahead, 0 behind",
                "staged 1, unstaged 3, untracked not counted (git took over 2 s), conflicted 0",
                "lines +120 −34",
                "read 12 s ago",
            ]
        );
        let mut gone = repo("/srv/app", "");
        gone.upstream = Some(Upstream { name: "origin/old".into(), ahead: 0, behind: 0, gone: true });
        gone.worktree = Some(Worktree { name: "fx".into(), path: "/srv/fx".into(), main: "/srv/app".into() });
        let card = GitView::of(&GitShown::Known { state: repo_state(gone), at: NOW }, None, "/srv/fx", POSIX)
            .unwrap()
            .card("A8", EpochSeconds(NOW.0 + 3_700));
        assert!(card.contains(&"upstream origin/old is gone".to_string()));
        assert!(card.contains(&"worktree fx at /srv/fx".to_string()) && card.contains(&"main worktree /srv/app".to_string()));
        assert_eq!(card.last().map(String::as_str), Some("read 1 h ago"));
    }

    #[test]
    fn the_repositorys_name_is_left_out_at_the_top_level() {
        let at = |top: &str, prefix: Option<&str>| GitRepo { top: Some(top.into()), prefix: prefix.map(str::to_owned), ..repo(top, "") };
        assert_eq!(repo_name("/home/u/src/brindle", &at("/home/u/src/brindle", Some("")), POSIX), None);
        assert_eq!(repo_name("/home/u/src/brindle/ui", &at("/home/u/src/brindle", Some("ui")), POSIX).as_deref(), Some("brindle"));
        // A linked worktree: none at its top level, its directory's name below.
        assert_eq!(repo_name("/home/u/wt/feature-x", &at("/home/u/wt/feature-x", Some("")), POSIX), None);
        assert_eq!(repo_name("/home/u/wt/feature-x/src", &at("/home/u/wt/feature-x", Some("src")), POSIX).as_deref(), Some("feature-x"));
        // A Windows path in another case and separators, and a trailing one.
        assert_eq!(repo_name("C:\\src\\brindle", &at("c:/src/brindle/", None), WINDOWS), None);
        assert_eq!(repo_name("C:\\src\\brindle\\ui", &at("C:/src/brindle", Some("ui")), WINDOWS).as_deref(), Some("brindle"));
        assert_eq!(repo_name("/home/u/src/brindle/", &at("/home/u/src/brindle", None), POSIX), None);
        // A symlinked directory git resolved: its empty prefix says top level.
        assert_eq!(repo_name("/home/u/link", &at("/srv/real/brindle", Some("")), POSIX), None);
        // No top level, no name.
        let topless = GitRepo { top: None, ..repo("/x", "") };
        assert_eq!(repo_name("/srv/app/src", &topless, POSIX), None);
    }

    /// A row of six badges and the line's other parts, each 10 wide, a join
    /// of 2 between segments and a gap of 4 between the directory and the
    /// badges.
    fn line_view() -> GitView {
        let mut found = repo("/home/u/src/brindle", "ui");
        found.worktree = Some(Worktree { name: "fx".into(), path: "/home/u/src/brindle".into(), main: "/srv".into() });
        GitView::of(&GitShown::Known { state: repo_state(found), at: NOW }, None, "/home/u/src/brindle/ui", POSIX).unwrap()
    }

    fn line_widths() -> LineWidths {
        LineWidths {
            dir: Some((40., 20.)),
            conversation: 60.,
            conversation_least: 20.,
            tasks: Some((30., 10.)),
            join: 2.,
            git_gap: 4.,
            git: vec![10.; 6],
            branch_least: 5.,
        }
    }

    /// Decision 3: each step is taken only while the line is too wide, in
    /// the design's order: the changed-files mark, the lines, ahead and
    /// behind, the worktree, the repository's name, the directory shortened,
    /// `2 tasks` as `2`, the branch ending in an ellipsis, the conversation
    /// ending in an ellipsis, and last the directory.
    #[test]
    fn the_line_gives_up_its_parts_in_the_designs_order() {
        let (view, widths) = (line_view(), line_widths());
        assert_eq!(
            view.badges.iter().map(|badge| badge.kind).collect::<Vec<_>>(),
            [BadgeKind::Repo, BadgeKind::Branch, BadgeKind::Worktree, BadgeKind::AheadBehind, BadgeKind::Lines, BadgeKind::Changed]
        );
        // 40 + 60 + 30 + two joins (4) + gap 4 + 60 of badges.
        let fit = |room: f32| fit_line(Some(&view), &widths, room);
        let kept = |fit: &LineFit| fit.git.iter().filter(|kept| **kept).count();
        let wide = fit(198.);
        assert_eq!((kept(&wide), wide.dir, wide.tasks_short, wide.branch_cut, wide.conversation_max), (6, DirFit::Full, false, false, None));
        assert_eq!(fit(197.).git, [true, true, true, true, true, false], "the changed-files mark first");
        assert_eq!(fit(187.).git, [true, true, true, true, false, false], "then the lines");
        assert_eq!(fit(177.).git, [true, true, true, false, false, false], "then ahead and behind");
        assert_eq!(fit(167.).git, [true, true, false, false, false, false], "then the worktree");
        let name = fit(157.);
        assert_eq!((name.git.clone(), name.dir), (vec![false, true, false, false, false, false], DirFit::Full), "then the name");
        let short = fit(137.);
        assert_eq!((short.dir, short.tasks_short, short.branch_cut), (DirFit::Short, false, false), "then the directory");
        let tasks = fit(117.);
        assert_eq!((tasks.dir, tasks.tasks_short, tasks.branch_cut), (DirFit::Short, true, false), "then the tasks' words");
        let branch = fit(105.);
        assert_eq!((tasks.git.clone(), branch.branch_cut, branch.conversation_max), (vec![false, true, false, false, false, false], true, None), "then the branch");
        let label = fit(80.);
        assert!(label.branch_cut && label.conversation_max.is_some_and(|max| (20. ..60.).contains(&max)), "{label:?}");
        let last = fit(30.);
        assert_eq!((last.dir, last.conversation_max), (DirFit::Gone, Some(20.)), "the directory last, the label at its least");
    }

    /// `agents-git-in-breadcrumb`, decision 3: the badges are the line's
    /// first segment once the directory is gone, so a join comes after them,
    /// where it was a gap before; the room the row may take follows.
    #[test]
    fn the_badges_are_the_first_segment_when_the_directory_is_gone() {
        let view = line_view();
        let widths = LineWidths { tasks: None, ..line_widths() };
        // The branch cut to 5, the label's 43, and a join of 2 between.
        let fit = fit_line(Some(&view), &widths, 50.);
        assert_eq!((fit.dir, fit.branch_cut, fit.git.clone()), (DirFit::Gone, true, vec![false, true, false, false, false, false]));
        assert_eq!(fit.conversation_max, Some(43.));
        assert_eq!(fit.git_room, 5., "the room less the label and a join");
        // With the directory shown, a gap of 4 is between it and the badges.
        let shown = fit_line(Some(&view), &widths, 200.);
        assert_eq!((shown.dir, shown.git_room), (DirFit::Full, 200. - 40. - 2. - 60. - 4.));
    }

    /// With no badges and no directory the line is the conversation alone,
    /// with no join before it; each of the others adds one segment.
    #[test]
    fn a_line_without_badges_or_directory_has_no_join_before_the_conversation() {
        let widths = LineWidths { dir: None, tasks: None, git: Vec::new(), ..line_widths() };
        assert_eq!(fit_line(None, &widths, 60.).conversation_max, None, "the conversation alone fits its own width");
        assert_eq!(fit_line(None, &widths, 59.).conversation_max, Some(59.));
        let with_tasks = LineWidths { tasks: Some((30., 10.)), ..widths.clone() };
        assert!(!fit_line(None, &with_tasks, 92.).tasks_short, "60 + a join of 2 + 30");
        assert!(fit_line(None, &with_tasks, 91.).tasks_short);
        let with_dir = LineWidths { dir: Some((40., 20.)), ..widths };
        assert_eq!(fit_line(None, &with_dir, 102.).dir, DirFit::Full, "40 + a join of 2 + 60");
        assert_eq!(fit_line(None, &with_dir, 101.).dir, DirFit::Short);
    }

    /// No width takes the conversation button or the tasks button away: the
    /// fit has nothing that removes them, and the label never goes below its
    /// least. Without a git row or a directory the same holds.
    #[test]
    fn no_width_takes_the_two_buttons_away() {
        let view = line_view();
        let mut widths = line_widths();
        for room in 0..260 {
            let room = room as f32;
            for (view, widths) in [(Some(&view), widths.clone()), (None, LineWidths { dir: None, tasks: None, ..widths.clone() })] {
                let fit = fit_line(view, &widths, room);
                if let Some(max) = fit.conversation_max {
                    assert!(max >= widths.conversation_least, "{room}: {fit:?}");
                }
                assert_eq!(fit.git.len(), if view.is_some() { 6 } else { 0 });
                if view.is_some() {
                    assert!(fit.git[1], "{room}: the branch stays");
                }
            }
        }
        widths.git = Vec::new();
        assert!(fit_line(None, &widths, 0.).git.is_empty());
    }

    #[test]
    fn the_dump_fields_for_each_state() {
        let mut watch = GitWatch::default();
        assert_eq!(dump_fields(&watch), None);
        watch.trigger(Trigger::Opened, Some("/home/u/src/brindle/ui"), POSIX, true);
        watch.sent(Ok(1));
        assert_eq!(dump_fields(&watch).as_deref(), Some("reading"));
        watch.answered(Some(1), "/home/u/src/brindle/ui", repo_state(repo("/home/u/src/brindle", "ui")), NOW);
        assert_eq!(
            dump_fields(&watch).as_deref(),
            Some(
                "repo repo=\"brindle\" branch=\"main\" ahead=2 behind=0 staged=1 unstaged=3 untracked=1 conflicted=0 \
                 added=120 removed=34"
            )
        );
        watch.answered(None, "/home/u/src/brindle/ui", GitState::TimedOut, NOW);
        assert!(dump_fields(&watch).unwrap().starts_with("timed-out stale repo=\"brindle\""));
        for (state, word) in [
            (GitState::NotARepo, "not-a-repo"),
            (GitState::NoGit, "no-git"),
            (GitState::Refused { message: "no".into() }, "refused message=\"no\""),
        ] {
            watch.answered(None, "/home/u/src/brindle/ui", state, NOW);
            assert_eq!(dump_fields(&watch).as_deref(), Some(word));
        }
        let mut top = GitWatch::default();
        top.trigger(Trigger::Opened, Some("/srv/app"), POSIX, true);
        top.sent(Ok(1));
        top.answered(Some(1), "/srv/app", repo_state(repo("/srv/app", "")), NOW);
        assert!(dump_fields(&top).unwrap().starts_with("repo branch=\"main\""), "no repo= at the top level");
        top.sent(Err(NotSent::NotOffered));
        assert_eq!(dump_fields(&top).as_deref(), Some("unsupported"));
    }
}
