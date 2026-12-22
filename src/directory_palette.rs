//! The directory palette's model (OpenSpec change `agents-directory-picker`,
//! design decisions 3, 4, 11 and 14, and `profiles-ask-directory`, which
//! opens it for terminal profiles too): the rows a new zone's directory is
//! chosen from, what its lookups have found, and what a choice means.
//!
//! Pure (`fcis R1`–`R3`): the window gathers (its active zone's directory,
//! the recent list, the host), calls these functions, and applies what they
//! say (a lookup to send, rows to show, a directory chosen). Directories are
//! the host's own text, so a Windows path is tested on Linux with
//! `PathStyle::Windows`, never `Path`.
//!
//! One lookup is in flight per palette, the latest text waiting behind it
//! ([`DirectoryModel::next_lookup`]); an answer echoes the path it was for,
//! so one for older text never marks newer text.

use std::path::{Path, PathBuf};

use brindle_remote_protocol::client::{DirCompletion, Dirs, MAX_DIR_CHECKS};
use brindle_term_core::directory::{dir_within, normal_dir, same_dir};
use brindle_term_core::shell_integration::{PathStyle, is_absolute_path};
use brindle_ui::filter::fuzzy_match;

use crate::config::expand_tilde;
use crate::palette_rows::{PaletteGroup, PaletteRow};
use crate::start_dir::Requested;

/// What a chosen directory means for the new zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirChoice {
    /// Start there, and refuse rather than start anywhere else.
    In(PathBuf),
    /// The home directory, named ([`home_start`]): no directory would be
    /// the profile's `cwd` or the remote's (`remotes-default-directory`,
    /// decision 5; `profiles-ask-directory`, decision 4). Not required:
    /// home can't be gone.
    Home,
}

/// The directory a start asks for when [`DirChoice::Home`] was chosen, named
/// so neither a profile's `cwd` nor a remote's takes its place: `local_home`
/// on this machine (none only when no home is known), `~` on a remote,
/// which its core expands.
pub fn home_start(on_this_machine: bool, local_home: Option<PathBuf>) -> Option<PathBuf> {
    if on_this_machine { local_home } else { Some(PathBuf::from("~")) }
}

/// The directory a terminal started by `choice` asks for
/// (`profiles-ask-directory`, decision 4): a directory chosen is required,
/// refused rather than started anywhere else; home is named
/// ([`home_start`]) and not required, as it can't be gone.
pub fn terminal_start(choice: DirChoice, on_this_machine: bool, local_home: Option<PathBuf>) -> Option<Requested> {
    match choice {
        DirChoice::In(dir) => Some(Requested::chosen(dir)),
        DirChoice::Home => home_start(on_this_machine, local_home).map(Requested::path),
    }
}

/// The palette's `profile directory` row for a profile whose `cwd` is
/// `cwd` (`profiles-ask-directory`, decision 3): a non-empty `cwd`, with
/// `~` expanded to `local_home` on this machine, and left as written on a
/// remote, whose core expands it.
pub fn profile_dir(cwd: Option<&str>, on_this_machine: bool, local_home: Option<&Path>) -> Option<String> {
    let dir = cwd.filter(|dir| !dir.is_empty())?;
    Some(if on_this_machine { expand_tilde(dir, local_home).to_string_lossy().into_owned() } else { dir.to_owned() })
}

/// What a lookup has found of one recent directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// Not asked yet, or not askable (the host can't say).
    Unchecked,
    Checking,
    /// A directory there, as the host spells it.
    There(String),
    Missing,
    /// The lookup failed, saying why.
    Failed(String),
}

/// What a lookup has found of the typed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedState {
    Checking,
    /// A directory, as the host spells it.
    Dir(String),
    Missing,
    /// Not asked, with the reason.
    Unchecked(String),
    /// The host refused the lookup, with its reason.
    Refused(String),
}

/// Whether the palette's host takes lookups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookups {
    Offered,
    /// A core from before them.
    NotOffered,
    /// The host couldn't be asked, with the reason.
    Unreachable(String),
}

/// One row, by what it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// The profile's own `cwd`, for a profile that sets one and asks
    /// (`profiles-ask-directory`, decision 3): first, so highlighted. Not
    /// checked, as the active zone's isn't: one that is gone is refused
    /// when the zone starts.
    Profile(String),
    /// The active zone's directory.
    Active(String),
    /// The profile's remote's own `cwd` (`remotes-default-directory`).
    Remote { dir: String, check: Check },
    Recent { dir: String, check: Check },
    /// The home directory.
    Home,
    /// The typed path itself.
    Typed,
    /// A folder the host listed under the typed path.
    Folder(String),
}

impl Row {
    /// The directory of a row the palette opened with, not one the typed
    /// text made.
    fn known_dir(&self) -> Option<&str> {
        match self {
            Self::Profile(dir) | Self::Active(dir) | Self::Remote { dir, .. } | Self::Recent { dir, .. } => Some(dir),
            Self::Home | Self::Typed | Self::Folder(_) => None,
        }
    }

    /// What a lookup found of the row's directory, for one that is checked.
    fn check(&self) -> Option<&Check> {
        match self {
            Self::Remote { check, .. } | Self::Recent { check, .. } => Some(check),
            Self::Profile(_) | Self::Active(_) | Self::Home | Self::Typed | Self::Folder(_) => None,
        }
    }

    /// This row, of the directory `other` is too, written as `other` writes
    /// it and with what was found of it so.
    fn written_as(self, other: &Row) -> Self {
        let Some(dir) = other.known_dir().map(str::to_string) else { return self };
        let found = |own: Check| other.check().cloned().unwrap_or(own);
        match self {
            Self::Profile(_) => Self::Profile(dir),
            Self::Active(_) => Self::Active(dir),
            Self::Remote { check, .. } => Self::Remote { dir, check: found(check) },
            Self::Recent { check, .. } => Self::Recent { dir, check: found(check) },
            Self::Home | Self::Typed | Self::Folder(_) => self,
        }
    }
}

/// What a request to the host asks, and what an answer says it was for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub check: Vec<String>,
    pub complete: Option<String>,
}

/// Why a lookup gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unanswered {
    NotOffered,
    Failed(String),
}

/// The palette's model.
#[derive(Debug, Clone)]
pub struct DirectoryModel {
    profile: String,
    /// The host's name for a remote one.
    host: Option<String>,
    style: PathStyle,
    /// The host's home directory, which the palette shows as `~`; none
    /// while it isn't known ([`DirectoryModel::set_home`]).
    home: Option<String>,
    /// The directory of the row that was highlighted as the home was
    /// learned, as it was written: the row it became starts in that one,
    /// whichever row it was folded into.
    picked: Option<String>,
    /// A home said while following it would have dropped the highlighted
    /// row from the list ([`DirectoryModel::set_home`]): followed once the
    /// text changes.
    later_home: Option<String>,
    /// What the palette opened with, each directory as it was written:
    /// [`DirectoryModel::known_rows`] lists each directory once, by the
    /// home known now.
    profile_dir: Option<String>,
    active: Option<String>,
    /// The profile's remote's `cwd`, and what a lookup found of it; checked
    /// like a recent row.
    remote: Option<(String, Check)>,
    recent: Vec<(String, Check)>,
    lookups: Lookups,
    /// The text in the filter.
    query: String,
    typed: Option<(String, TypedState)>,
    /// What the host listed for the typed text: its path as asked, the
    /// directory it names, and the folders' names.
    listed: Option<Listed>,
    checks_pending: bool,
    in_flight: Option<Lookup>,
    /// The path last asked, so the same text isn't asked twice.
    asked: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    path: String,
    names: Vec<String>,
    partial: bool,
}

/// What the window knows when the palette opens.
#[derive(Debug, Clone)]
pub struct Opening {
    pub profile: String,
    pub host: Option<String>,
    pub style: PathStyle,
    pub home: Option<String>,
    /// The profile's `cwd`, as its host reads it (`~` expanded on this
    /// machine), when the profile sets one (`profiles-ask-directory`).
    pub profile_dir: Option<String>,
    /// The active zone's directory, when it runs on the palette's endpoint:
    /// for a split, the split zone's.
    pub active: Option<String>,
    /// The profile's remote's `cwd`, when the host is a remote that sets
    /// one (`~` or none: no row).
    pub remote_dir: Option<String>,
    /// The host's recent directories, most recent first.
    pub recent: Vec<String>,
}

/// The separator a host writes between names.
fn sep(style: PathStyle) -> char {
    match style {
        PathStyle::Posix => '/',
        PathStyle::Windows => '\\',
    }
}

fn is_sep(style: PathStyle, c: char) -> bool {
    match style {
        PathStyle::Posix => c == '/',
        PathStyle::Windows => c == '/' || c == '\\',
    }
}


/// `text` as a path the host can look up: `~` or `~/…` on any host, else an
/// absolute path in the host's style. Other text only filters.
pub fn typed(text: &str, style: PathStyle) -> Option<String> {
    let text = text.trim();
    if below_tilde(text, style).is_some() || is_absolute_path(text, style) {
        return Some(text.to_string());
    }
    // A drive's verbatim form, which `canonicalize` writes and a person may
    // paste, is the drive's plain path: kept so, as every record and
    // comparison keeps it (`directory::normal_dir`).
    let plain = text.starts_with(r"\\?\").then(|| normal_dir(text, style))?;
    is_absolute_path(&plain, style).then_some(plain)
}

/// What follows the `~` of a path written with it (`""` for `~`, `/src`
/// for `~/src`), or `None` for any other path (`~user/src` too).
pub fn below_tilde(path: &str, style: PathStyle) -> Option<&str> {
    path.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(|c| is_sep(style, c)))
}

/// `dir` in full and in the host's normal form, as it is compared (OpenSpec
/// change `agents-remote-home-paths`, decision 4): one written with `~` is
/// under `home`, the host's home directory, and stays as written while that
/// isn't known. Never what an agent on a remote starts in, whose own `HOME`
/// may be another.
pub fn expand(dir: &str, home: Option<&str>, style: PathStyle) -> String {
    let Some((rest, home)) = below_tilde(dir, style).zip(home) else { return normal_dir(dir, style) };
    // One separator between names, the host's: [`normal_dir`] leaves those
    // of a home on a Windows share as they are.
    let names: Vec<&str> = rest.split(|c| is_sep(style, c)).filter(|name| !name.is_empty()).collect();
    if names.is_empty() {
        return normal_dir(home, style);
    }
    let (home, sep) = (home.trim_end_matches(|c| is_sep(style, c)), sep(style).to_string());
    normal_dir(&format!("{home}{sep}{}", names.join(&sep)), style)
}

/// `dir` as it is shown, [`expand`]'s inverse: in the host's normal form,
/// and under `home`, the host's home directory, with `~` ([`dir_within`],
/// so without case on Windows), its names apart by `/` on either style.
pub fn shown(dir: &str, home: Option<&str>, style: PathStyle) -> String {
    match home.and_then(|home| dir_within(dir, home, style)) {
        Some(rest) if rest.is_empty() => "~".to_string(),
        Some(rest) => match style {
            PathStyle::Posix => format!("~/{rest}"),
            PathStyle::Windows => format!("~/{}", rest.replace('\\', "/")),
        },
        None => normal_dir(dir, style),
    }
}

/// The longest start every one of `names` shares, case-insensitive on the
/// Windows style (the text typed so far is kept as written).
pub fn shared_start(names: &[&str], style: PathStyle) -> String {
    let Some((first, rest)) = names.split_first() else { return String::new() };
    let mut end = first.len();
    for name in rest {
        let mut shared = 0;
        for ((at, a), b) in first.char_indices().zip(name.chars()) {
            let equal = match style {
                PathStyle::Posix => a == b,
                PathStyle::Windows => a.to_lowercase().eq(b.to_lowercase()),
            };
            if !equal {
                break;
            }
            shared = at + a.len_utf8();
        }
        end = end.min(shared);
    }
    first[..end].to_string()
}

impl DirectoryModel {
    pub fn new(opening: Opening) -> Self {
        let Opening { profile, host, style, home, profile_dir, active, remote_dir, recent } = opening;
        Self {
            profile,
            host,
            style,
            home,
            picked: None,
            later_home: None,
            profile_dir: profile_dir.filter(|dir| !dir.is_empty()),
            active,
            checks_pending: true,
            remote: remote_dir.map(|dir| (dir, Check::Unchecked)),
            recent: recent.into_iter().map(|dir| (dir, Check::Unchecked)).collect(),
            lookups: Lookups::Offered,
            query: String::new(),
            typed: None,
            listed: None,
            in_flight: None,
            asked: None,
        }
    }

    /// The host said its home directory is `home` (OpenSpec change
    /// `agents-remote-home-paths`, decision 5), row `highlighted` being the
    /// highlighted one: the rows show and compare by it from now on. The
    /// typed text isn't touched, and the highlighted row is found again by
    /// its directory ([`DirectoryModel::position_of`]), still starting where
    /// it did. When the text matches that row only as it reads now (`home`
    /// is in `/home/u/src`, not in `~/src`), the list would drop it and
    /// enter start another: the rows then stay as they are until the text
    /// changes.
    pub fn set_home(&mut self, home: String, highlighted: Option<usize>) {
        self.later_home = None;
        if self.home.as_ref() == Some(&home) {
            return;
        }
        let row = highlighted.and_then(|ix| self.row_at(ix));
        let picked = row.as_ref().and_then(Row::known_dir).map(str::to_string);
        let followed = Self { home: Some(home.clone()), picked, ..self.clone() };
        if row.is_some_and(|row| !followed.lists(&row)) {
            self.later_home = Some(home);
        } else {
            *self = followed;
        }
    }

    /// Whether `row` is among the rows the palette lists for the text.
    fn lists(&self, row: &Row) -> bool {
        let now = self.position_of(row).and_then(|ix| self.row_at(ix));
        now.is_some_and(|row| fuzzy_match(&self.query, &self.row_of(&row).label))
    }

    /// `dir` in full, as far as the home is known ([`expand`]).
    fn full(&self, dir: &str) -> String {
        expand(dir, self.home.as_deref(), self.style)
    }

    /// Whether `a` and `b` are one directory, as far as the home is known.
    fn same(&self, a: &str, b: &str) -> bool {
        same_dir(&self.full(a), &self.full(b), self.style)
    }

    /// Whether `dir` is the home directory, which the home row is.
    fn is_home(&self, dir: &str) -> bool {
        self.same(dir, "~")
    }

    /// Whether `path`, typed, is the home row's choice in other words, which
    /// isn't recorded as recent. A remote's home in full isn't: it stays as
    /// it was typed, and the agent's own home may be another.
    fn names_home(&self, path: &str) -> bool {
        self.is_home(path) && (self.host.is_none() || below_tilde(path, self.style).is_some())
    }

    /// The rows for the directories the palette opened with, each as it was
    /// written and listed once, in their order: the profile's (not home,
    /// which the home row is, `profiles-ask-directory`), the active zone's,
    /// the remote's, then the recent ones (neither home either).
    fn known_rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        let given = self.profile_dir.iter().filter(|dir| !self.is_home(dir)).cloned().map(Row::Profile);
        let given = given.chain(self.active.iter().cloned().map(Row::Active));
        let remote = self.remote.iter().filter(|(dir, _)| !self.is_home(dir));
        let given = given.chain(remote.cloned().map(|(dir, check)| Row::Remote { dir, check }));
        let recent = self.recent.iter().filter(|(dir, _)| !self.is_home(dir));
        let recent = recent.cloned().map(|(dir, check)| Row::Recent { dir, check });
        for row in given.chain(recent) {
            let Some(dir) = row.known_dir() else { continue };
            match rows.iter().position(|known| known.known_dir().is_some_and(|known| self.same(known, dir))) {
                None => rows.push(row),
                Some(at) if self.picked.as_deref() == Some(dir) => rows[at] = rows[at].clone().written_as(&row),
                Some(_) => {}
            }
        }
        rows
    }

    /// The palette's title: `Directory for <profile>`, with ` on <host>`.
    pub fn title(&self) -> String {
        match &self.host {
            Some(host) => format!("Directory for {} on {host}", self.profile),
            None => format!("Directory for {}", self.profile),
        }
    }

    /// The filter's text changed to `text`.
    pub fn set_query(&mut self, text: &str) {
        if text != self.query
            && let Some(home) = self.later_home.take()
        {
            self.home = Some(home);
        }
        self.query = text.to_string();
        let path = typed(text, self.style);
        match (&path, &self.typed) {
            (Some(path), Some((known, _))) if same_text(path, known) => {}
            (Some(path), _) => {
                let state = self.state_for_new_text();
                self.typed = Some((path.clone(), state));
            }
            (None, _) => {
                self.typed = None;
                self.listed = None;
                self.asked = None;
            }
        }
    }

    /// What a typed path that was just written shows until its lookup
    /// answers.
    fn state_for_new_text(&self) -> TypedState {
        match &self.lookups {
            Lookups::Offered => TypedState::Checking,
            Lookups::NotOffered => TypedState::Unchecked("this terminal server can't check directories".into()),
            Lookups::Unreachable(why) => TypedState::Unchecked(why.clone()),
        }
    }

    /// The directories a lookup checks, in the order it asks: the remote's
    /// own, then the recent ones.
    fn to_check(&self) -> Vec<String> {
        let checked = self.known_rows().into_iter().filter_map(|row| match row {
            Row::Remote { dir, .. } | Row::Recent { dir, .. } => Some(dir),
            Row::Profile(_) | Row::Active(_) | Row::Home | Row::Typed | Row::Folder(_) => None,
        });
        checked.take(MAX_DIR_CHECKS).collect()
    }

    /// Every directory a lookup may check, and what it found of it.
    fn checked_mut(&mut self) -> impl Iterator<Item = &mut (String, Check)> {
        self.remote.iter_mut().chain(self.recent.iter_mut())
    }

    /// What a lookup found of `dir`, for that directory as it is written
    /// alone: the host answered by its own home, which the one known here
    /// may not be.
    fn mark(&mut self, dir: &str, check: &Check) {
        for (_, state) in self.checked_mut().filter(|(known, _)| known == dir) {
            *state = check.clone();
        }
    }

    /// The lookup to send now, if one is wanted and none is in flight: the
    /// remote's directory and the recent directories checked once, and the
    /// typed path's folders. Marks what it asks as being checked.
    pub fn next_lookup(&mut self) -> Option<Lookup> {
        if self.in_flight.is_some() || !matches!(self.lookups, Lookups::Offered) {
            return None;
        }
        let check = if self.checks_pending { self.to_check() } else { Vec::new() };
        let complete = self
            .typed
            .as_ref()
            .map(|(path, _)| path.clone())
            .filter(|path| self.asked.as_deref() != Some(path.as_str()));
        if check.is_empty() && complete.is_none() {
            return None;
        }
        for dir in &check {
            self.mark(dir, &Check::Checking);
        }
        self.checks_pending = false;
        self.asked = complete.clone();
        let lookup = Lookup { check, complete };
        self.in_flight = Some(lookup.clone());
        Some(lookup)
    }

    /// The answer to the lookup in flight, or why there is none.
    pub fn answered(&mut self, result: Result<Dirs, Unanswered>) {
        let Some(lookup) = self.in_flight.take() else { return };
        match result {
            Ok(dirs) => {
                for (asked, found) in lookup.check.iter().zip(dirs.checked) {
                    self.mark(asked, &found.map_or(Check::Missing, Check::There));
                }
                if let Some(completion) = dirs.complete {
                    self.completed(completion);
                }
            }
            Err(Unanswered::NotOffered) => {
                self.lookups = Lookups::NotOffered;
                self.unchecked(&lookup, "this terminal server can't check directories");
            }
            Err(Unanswered::Failed(why)) => {
                if lookup.complete.is_some() {
                    // The host refused this text; later ones may do.
                    if let Some((path, state)) = &mut self.typed
                        && lookup.complete.as_deref() == Some(path.as_str())
                    {
                        *state = TypedState::Refused(why.clone());
                    }
                    for (_, state) in self.checked_mut().filter(|(_, state)| *state == Check::Checking) {
                        *state = Check::Failed(why.clone());
                    }
                } else {
                    self.lookups = Lookups::Unreachable(why.clone());
                    self.unchecked(&lookup, &why);
                }
            }
        }
    }

    /// `lookup` couldn't be asked: its rows are unchecked.
    fn unchecked(&mut self, lookup: &Lookup, why: &str) {
        for (_, state) in self.checked_mut().filter(|(_, state)| *state == Check::Checking) {
            *state = Check::Unchecked;
        }
        if let Some((path, state)) = &mut self.typed
            && lookup.complete.as_deref() == Some(path.as_str())
        {
            *state = TypedState::Unchecked(why.to_string());
        }
    }

    /// The folders of the text `completion` is for, taken only while that is
    /// still the typed text.
    fn completed(&mut self, completion: DirCompletion) {
        let Some((path, state)) = &mut self.typed else { return };
        if !same_text(path, &completion.path) {
            return;
        }
        *state = match completion.dir {
            Some(dir) => TypedState::Dir(dir),
            None => TypedState::Missing,
        };
        self.listed = Some(Listed { path: completion.path, names: completion.names, partial: completion.partial });
    }

    /// The typed text up to its last separator, which a folder's label
    /// continues.
    fn folder_base(&self, path: &str) -> String {
        match path.rfind(|c| is_sep(self.style, c)) {
            Some(at) => path[..=at].to_string(),
            None => format!("{path}{}", sep(self.style)),
        }
    }

    /// Every row, by what it stands for, in the order shown.
    pub fn layout(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some((_, state)) = &self.typed {
            rows.push(Row::Typed);
            if let Some(listed) = &self.listed {
                let base = self.folder_base(&listed.path);
                let named = match state {
                    TypedState::Dir(dir) => Some(dir.as_str()),
                    TypedState::Checking | TypedState::Missing | TypedState::Unchecked(_) | TypedState::Refused(_) => None,
                };
                for name in &listed.names {
                    let dir = format!("{base}{name}");
                    // A folder that is the typed path itself is its row.
                    if self.typed.as_ref().is_some_and(|(path, _)| same_dir(path, &dir, self.style))
                        && named.is_some()
                    {
                        continue;
                    }
                    rows.push(Row::Folder(dir));
                }
            }
        }
        rows.extend(self.known_rows());
        rows.push(Row::Home);
        rows
    }

    /// `dir` as a row shows it: as the text is written, which the palette
    /// filters its rows by. In full while the text is a full path, else
    /// from home (OpenSpec change `agents-remote-home-paths`, decision 5).
    fn show(&self, dir: &str) -> String {
        if is_absolute_path(self.query.trim(), self.style) {
            self.full(dir)
        } else {
            shown(dir, self.home.as_deref(), self.style)
        }
    }

    fn row_of(&self, row: &Row) -> PaletteRow {
        let show = |dir: &str| self.show(dir);
        // No row is disabled: a disabled row can't be highlighted, and a gone
        // or refused one has to be (to be forgotten, or completed from); the
        // model refuses to choose it ([`DirectoryModel::confirm`]).
        let plain = |label: String, detail: Option<&str>| PaletteRow {
            label: label.into(),
            detail: detail.map(|d| d.to_string().into()),
            shortcut: None,
            disabled: false,
        };
        match row {
            Row::Profile(dir) => plain(show(dir), Some("profile directory")),
            Row::Active(dir) => plain(show(dir), Some("active zone")),
            Row::Remote { dir, check } => match check {
                Check::Missing => plain(show(dir), Some("not found")),
                Check::Failed(why) => plain(show(dir), Some(&format!("not checked: {why}"))),
                Check::Unchecked | Check::Checking | Check::There(_) => plain(show(dir), Some("remote directory")),
            },
            Row::Recent { dir, check } => match check {
                Check::Missing => plain(show(dir), Some("not found")),
                Check::Failed(why) => plain(show(dir), Some(&format!("not checked: {why}"))),
                Check::Unchecked | Check::Checking | Check::There(_) => plain(show(dir), Some("recent")),
            },
            Row::Home => plain(show("~"), Some("home directory")),
            Row::Typed => {
                let text = self.typed.as_ref().map(|(path, _)| path.clone()).unwrap_or_default();
                match self.typed.as_ref().map(|(_, state)| state) {
                    Some(TypedState::Checking) | None => plain(text, Some("checking…")),
                    Some(TypedState::Dir(_)) => plain(text, Some("directory")),
                    Some(TypedState::Missing) => plain(text, Some("not found")),
                    Some(TypedState::Unchecked(why)) => plain(text, Some(&format!("not checked: {why}"))),
                    Some(TypedState::Refused(why)) => plain(text, Some(why)),
                }
            }
            // As the typed text goes on, so in full or from home as it is.
            Row::Folder(dir) => plain(dir.clone(), None),
        }
    }

    /// The palette's groups.
    pub fn groups(&self) -> Vec<PaletteGroup> {
        vec![PaletteGroup::unnamed(self.layout().iter().map(|row| self.row_of(row)).collect())]
    }

    /// The row at `ix` across the groups.
    pub fn row_at(&self, ix: usize) -> Option<Row> {
        self.layout().into_iter().nth(ix)
    }

    /// Where `row` is now: how a highlighted row is kept by value across a
    /// refresh.
    pub fn position_of(&self, row: &Row) -> Option<usize> {
        let layout = self.layout();
        layout
            .iter()
            .position(|candidate| candidate == row)
            // A row whose check changed, or whose directory is written in
            // full or listed with another now that the home is known, is
            // still that directory.
            .or_else(|| {
                let dir = row.known_dir()?;
                let same = layout.iter().position(|c| c.known_dir().is_some_and(|known| self.same(known, dir)));
                same.or_else(|| layout.iter().position(|c| *c == Row::Home).filter(|_| self.is_home(dir)))
            })
    }

    /// The text in the filter, as the model was last told it.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The row to highlight after a change of the model, `row` having been
    /// highlighted and `text` the filter's text before it (OpenSpec change
    /// `agents-remote-home-paths`, decision 8). Text that changed to one
    /// that names a directory highlights that directory's own row, the typed
    /// one, whatever its lookup says or has yet to say: a recent directory
    /// in it matches the text too, and enter would start there. After any
    /// other change `row` stays highlighted, so one the person moved to
    /// isn't left for a row that arrives; `None` for the first match.
    pub fn highlight_after(&self, row: Option<&Row>, text: &str) -> Option<usize> {
        let names_another = self.typed.is_some() && self.query != text;
        self.position_of(if names_another { &Row::Typed } else { row? })
    }

    /// `dir` as a choice of it starts: in the host's normal form (OpenSpec
    /// change `directory-normalization`), and as the host spells it once it
    /// has `found` it. On a remote one written with `~` keeps it whatever
    /// the host says its home is (`agents-remote-home-paths`, decision 4):
    /// the agent's own `HOME` says where it is. On this machine `~` is
    /// Brindle's home, as everywhere else here.
    fn start_in(&self, dir: &str, found: Option<&str>) -> DirChoice {
        let kept = self.host.is_some() && below_tilde(dir, self.style).is_some();
        let dir = match found {
            _ if kept => normal_dir(dir, self.style),
            Some(found) => normal_dir(found, self.style),
            None => self.full(dir),
        };
        DirChoice::In(PathBuf::from(dir))
    }

    /// What choosing row `ix` starts ([`DirectoryModel::start_in`]), or
    /// `None` for a row that can't be chosen.
    pub fn confirm(&self, ix: usize) -> Option<DirChoice> {
        let chosen = |dir: &str| Some(self.start_in(dir, None));
        let found_as = |dir: &str, found: &str| Some(self.start_in(dir, Some(found)));
        match self.row_at(ix)? {
            Row::Profile(dir) | Row::Active(dir) => chosen(&dir),
            Row::Recent { check: Check::Missing, .. } | Row::Remote { check: Check::Missing, .. } => None,
            Row::Recent { dir, check } | Row::Remote { dir, check } => match check {
                Check::There(found) => found_as(&dir, &found),
                Check::Unchecked | Check::Checking | Check::Failed(_) | Check::Missing => chosen(&dir),
            },
            // A highlighted directory that turned out to be home still starts
            // in itself.
            Row::Home => match self.picked.as_deref().filter(|dir| self.is_home(dir)) {
                Some(dir) if below_tilde(dir, self.style).is_none() => chosen(dir),
                Some(_) | None => Some(DirChoice::Home),
            },
            Row::Typed => match self.typed.as_ref().map(|(path, state)| (path, state)) {
                Some((_, TypedState::Missing | TypedState::Refused(_))) | None => None,
                Some((path, _)) if self.names_home(path) => Some(DirChoice::Home),
                Some((path, TypedState::Dir(found))) => found_as(path, found),
                Some((path, TypedState::Checking | TypedState::Unchecked(_))) => chosen(path),
            },
            Row::Folder(dir) => chosen(&dir),
        }
    }

    /// Tab on row `ix`: the text the filter takes, `None` for no change. A
    /// folder, recent or active row completes to that directory, from home
    /// with `~`, and a separator; the typed row to what the listed folders
    /// share.
    pub fn complete(&self, ix: usize) -> Option<String> {
        let home = self.later_home.as_deref().or(self.home.as_deref());
        let with_sep = |dir: &str| {
            let (dir, sep) = (expand(dir, home, self.style), sep(self.style));
            let dir = match home.and_then(|home| dir_within(&dir, home, self.style)) {
                Some(rest) if rest.is_empty() => "~".to_string(),
                Some(rest) => format!("~{sep}{rest}"),
                None => dir,
            };
            // A root already ends with its separator.
            if dir.ends_with(sep) { dir } else { format!("{dir}{sep}") }
        };
        match self.row_at(ix)? {
            Row::Profile(dir) | Row::Active(dir) | Row::Folder(dir) => Some(with_sep(&dir)),
            Row::Recent { check: Check::Missing, .. } | Row::Remote { check: Check::Missing, .. } | Row::Home => None,
            Row::Recent { dir, .. } | Row::Remote { dir, .. } => Some(with_sep(&dir)),
            Row::Typed => {
                let (path, _) = self.typed.as_ref()?;
                let listed = self.listed.as_ref().filter(|listed| same_text(&listed.path, path))?;
                let start = shared_start(&listed.names.iter().map(String::as_str).collect::<Vec<_>>(), self.style);
                let completed = format!("{}{start}", self.folder_base(path));
                (completed.len() > path.len()).then_some(completed)
            }
        }
    }

    /// `picker_kill` on row `ix`: the recent directory it stands for, which
    /// the window forgets.
    pub fn forget(&mut self, ix: usize) -> Option<String> {
        let Row::Recent { dir, .. } = self.row_at(ix)? else { return None };
        // Each way it was recorded: the list has it once.
        let recent = std::mem::take(&mut self.recent);
        self.recent = recent.into_iter().filter(|(known, _)| !self.same(known, &dir)).collect();
        Some(dir)
    }

    #[cfg(test)]
    pub fn lookups(&self) -> &Lookups {
        &self.lookups
    }

    /// The dump's line: `--- palette directory profile="…"[ host="…"]
    /// lookups=… typed=…[ partial]`.
    pub fn describe(&self) -> String {
        let host = self.host.as_ref().map(|host| format!(" host={host:?}")).unwrap_or_default();
        let lookups = match &self.lookups {
            Lookups::Offered => "offered",
            Lookups::NotOffered => "not-offered",
            Lookups::Unreachable(_) => "unreachable",
        };
        let typed = match self.typed.as_ref().map(|(_, state)| state) {
            None => "none",
            Some(TypedState::Checking) => "checking",
            Some(TypedState::Dir(_)) => "dir",
            Some(TypedState::Missing) => "missing",
            Some(TypedState::Unchecked(_)) => "unchecked",
            Some(TypedState::Refused(_)) => "refused",
        };
        let partial = if self.listed.as_ref().is_some_and(|listed| listed.partial) { " partial" } else { "" };
        format!(
            "--- palette directory profile={:?}{host} lookups={lookups} typed={typed}{partial}\n",
            self.profile
        )
    }
}

/// How many characters of a directory a zone's label shows before it keeps
/// only the last two components.
const LABEL_WIDTH: usize = 40;

/// A zone's directory as its label shows it (decision 16): the home
/// directory as `~`, a path longer than [`LABEL_WIDTH`] characters cut to
/// `…/` and its last two components, and a remote host named first
/// (`A8:~/src/api`). `home` is the home directory in `dir`'s own spelling
/// (known on this machine only).
pub fn directory_label(dir: &str, home: Option<&str>, host: Option<&str>, style: PathStyle) -> String {
    let shown = shown(dir, home, style);
    let shown = if shown.chars().count() <= LABEL_WIDTH {
        shown
    } else {
        let parts: Vec<&str> = shown.split(|c| is_sep(style, c)).filter(|part| !part.is_empty()).collect();
        match parts.as_slice() {
            [.., a, b] => format!("…/{a}/{b}"),
            [..] => shown,
        }
    };
    match host {
        Some(host) => format!("{host}:{shown}"),
        None => shown,
    }
}

/// Whether two typed texts are the same: compared as written, so a lookup's
/// answer is for exactly the text it echoes.
fn same_text(a: &str, b: &str) -> bool {
    a == b
}

#[cfg(test)]
mod tests {
    use super::*;

    const POSIX: PathStyle = PathStyle::Posix;
    const WINDOWS: PathStyle = PathStyle::Windows;

    fn opening(recent: &[&str], active: Option<&str>) -> Opening {
        Opening {
            profile: "Claude".into(),
            host: None,
            style: POSIX,
            home: Some("/home/u".into()),
            profile_dir: None,
            active: active.map(String::from),
            remote_dir: None,
            recent: recent.iter().map(|dir| dir.to_string()).collect(),
        }
    }

    /// An opening on the remote host `A8` whose own `cwd` is `remote_dir`.
    fn on_remote(recent: &[&str], active: Option<&str>, remote_dir: Option<&str>) -> Opening {
        Opening {
            host: Some("A8".into()),
            home: None,
            remote_dir: remote_dir.map(String::from),
            ..opening(recent, active)
        }
    }

    fn labels(model: &DirectoryModel) -> Vec<String> {
        model.groups()[0].rows.iter().map(|row| row.label.to_string()).collect()
    }

    fn details(model: &DirectoryModel) -> Vec<String> {
        model.groups()[0].rows.iter().map(|row| row.detail.as_ref().map(|d| d.to_string()).unwrap_or_default()).collect()
    }

    fn dirs(checked: &[Option<&str>], complete: Option<(&str, Option<&str>, &[&str], bool)>) -> Dirs {
        Dirs {
            req: 1,
            checked: checked.iter().map(|dir| dir.map(String::from)).collect(),
            complete: complete.map(|(path, dir, names, partial)| DirCompletion {
                path: path.into(),
                dir: dir.map(String::from),
                names: names.iter().map(|n| n.to_string()).collect(),
                partial,
            }),
        }
    }

    /// `agents-remote-home-paths` decision 4: [`expand`] and [`shown`] are
    /// each other's inverse, in either style, for the home itself, what is
    /// under it, what only starts like it, and what is elsewhere.
    #[test]
    fn a_directory_is_kept_in_full_and_shown_from_home() {
        // As written, in full, and as shown.
        let posix = [
            ("~", "/home/u", "~"),
            ("~/", "/home/u", "~"),
            ("~/a", "/home/u/a", "~/a"),
            ("~/a//b/", "/home/u/a/b", "~/a/b"),
            ("/home/u", "/home/u", "~"),
            ("/home/u/", "/home/u", "~"),
            ("/home/u/a", "/home/u/a", "~/a"),
            (r"/home/u/a\b", r"/home/u/a\b", r"~/a\b"),
            ("/home/user2", "/home/user2", "/home/user2"),
            ("/srv/app/", "/srv/app", "/srv/app"),
            ("~user/a", "~user/a", "~user/a"),
        ];
        let windows = [
            ("~", r"C:\Users\u", "~"),
            (r"~\a\b", r"C:\Users\u\a\b", "~/a/b"),
            ("~/a/b", r"C:\Users\u\a\b", "~/a/b"),
            (r"C:\Users\u\", r"C:\Users\u", "~"),
            (r"C:\Users\user2", r"C:\Users\user2", r"C:\Users\user2"),
            ("d:/work/", r"D:\work", r"D:\work"),
        ];
        for (style, home, cases) in [(POSIX, "/home/u", &posix[..]), (WINDOWS, r"C:\Users\u", &windows[..])] {
            for &(dir, full, short) in cases {
                assert_eq!(expand(dir, Some(home), style), full, "{dir} in full");
                assert_eq!(shown(full, Some(home), style), short, "{full} shown");
                assert_eq!(expand(short, Some(home), style), full, "{short} back in full");
            }
        }
        // Case doesn't matter on Windows, in the home either.
        assert_eq!(shown(r"c:\users\U\Src", Some(r"C:\Users\u"), WINDOWS), "~/Src");
        // While the home isn't known, `~` stays and a full path is shown whole.
        assert_eq!(expand("~/src/", None, POSIX), "~/src");
        assert_eq!(shown("/home/u/src", None, POSIX), "/home/u/src");
        // A home on a Windows share, whose separators stay as they are.
        let share = Some(r"\\srv\s\u");
        for (dir, full) in [("~", r"\\srv\s\u"), ("~/a", r"\\srv\s\u\a"), ("~/a/b", r"\\srv\s\u\a\b")] {
            assert_eq!(expand(dir, share, WINDOWS), full);
            assert_eq!(expand(&dir.replace('/', r"\"), share, WINDOWS), full);
            assert_eq!(shown(full, share, WINDOWS), dir);
        }
        // A home that is the root.
        assert_eq!((expand("~", Some("/"), POSIX), expand("~/", Some("/"), POSIX)), ("/".into(), "/".into()));
        assert_eq!((expand("~/etc", Some("/"), POSIX), shown("/etc", Some("/"), POSIX)), ("/etc".into(), "~/etc".into()));
    }

    /// `profiles-ask-directory` 2.4: a profile that sets a `cwd` and asks
    /// lists it first, marked `profile directory`, so highlighted, and not
    /// again among the other rows; without one the order is as before; a
    /// `cwd` that is home is the home row's.
    #[test]
    fn the_profiles_directory_comes_first_and_once() {
        let with = |profile_dir: &str, recent: &[&str], active: Option<&str>| {
            DirectoryModel::new(Opening { profile_dir: Some(profile_dir.into()), ..opening(recent, active) })
        };
        let model = with("/home/u/src", &["/srv/app"], Some("/home/u/src/api"));
        assert_eq!(labels(&model), ["~/src", "~/src/api", "/srv/app", "~"]);
        assert_eq!(details(&model), ["profile directory", "active zone", "recent", "home directory"]);
        assert_eq!(model.confirm(0), Some(DirChoice::In("/home/u/src".into())), "the first, so highlighted");
        assert_eq!(model.complete(0).as_deref(), Some("~/src/"));
        // Without one, today's order.
        let model = DirectoryModel::new(opening(&["/srv/app"], Some("/home/u/src/api")));
        assert_eq!(details(&model), ["active zone", "recent", "home directory"]);
        // Equal to a recent directory, or the active zone's: listed once, as the profile's.
        let model = with("/srv/app", &["/srv/app/", "/srv/web"], Some("/srv/app"));
        assert_eq!(labels(&model), ["/srv/app", "/srv/web", "~"]);
        assert_eq!(details(&model), ["profile directory", "recent", "home directory"]);
        // On a remote, before its own directory, which isn't repeated either.
        let model = DirectoryModel::new(Opening { profile_dir: Some("/srv/app".into()), ..on_remote(&[], None, Some("/srv/app")) });
        assert_eq!(details(&model), ["profile directory", "home directory"]);
        // Home is the home row's.
        for home in ["~", "/home/u", "/home/u/"] {
            assert_eq!(details(&with(home, &[], None)), ["home directory"], "{home}");
        }
        // Not checked: a lookup checks the recent directories only.
        let mut model = with("/srv/old", &["/srv/app"], None);
        assert_eq!(model.next_lookup().map(|lookup| lookup.check), Some(vec!["/srv/app".to_string()]));
    }

    #[test]
    fn the_rows_are_the_active_zone_then_the_recent_directories_then_home() {
        let model = DirectoryModel::new(opening(&["/home/u/src/api", "/srv/app", "/home/u/notes"], Some("/home/u/src/web")));
        assert_eq!(labels(&model), ["~/src/web", "~/src/api", "/srv/app", "~/notes", "~"]);
        assert_eq!(details(&model), ["active zone", "recent", "recent", "recent", "home directory"]);
        assert_eq!(model.title(), "Directory for Claude");
        // The active zone's directory isn't listed twice.
        let again = DirectoryModel::new(opening(&["/home/u/src/web/", "/srv/app"], Some("/home/u/src/web")));
        assert_eq!(labels(&again), ["~/src/web", "/srv/app", "~"]);
        // With nothing else there is still home.
        assert_eq!(labels(&DirectoryModel::new(opening(&[], None))), ["~"]);
    }

    /// `remotes-default-directory` 2.4: the remote's `cwd` is a row marked
    /// `remote directory`, after the active zone's and before the recent
    /// ones, listed once, never for `~` or no `cwd`.
    #[test]
    fn a_remotes_default_directory_is_a_row_after_the_active_zone_and_before_the_recent_ones() {
        // No active zone on the host.
        let model = DirectoryModel::new(on_remote(&["/srv/web", "/srv/app"], None, Some("/srv/app")));
        assert_eq!(labels(&model), ["/srv/app", "/srv/web", "~"]);
        assert_eq!(details(&model), ["remote directory", "recent", "home directory"]);
        assert_eq!(model.confirm(0), Some(DirChoice::In("/srv/app".into())), "the first, so highlighted");
        // Below the active zone's row.
        let model = DirectoryModel::new(on_remote(&["/srv/web", "/srv/api"], Some("/srv/web"), Some("/srv/app")));
        assert_eq!(labels(&model), ["/srv/web", "/srv/app", "/srv/api", "~"]);
        assert_eq!(details(&model), ["active zone", "remote directory", "recent", "home directory"]);
        // The active zone already is the directory: one row, the active one.
        let model = DirectoryModel::new(on_remote(&[], Some("/srv/app/"), Some("/srv/app")));
        assert_eq!(labels(&model), ["/srv/app", "~"]);
        assert_eq!(details(&model), ["active zone", "home directory"]);
        // Not for `~`, nor for no `cwd`.
        for none in [Some("~"), None] {
            let model = DirectoryModel::new(on_remote(&["/srv/web"], None, none));
            assert_eq!(labels(&model), ["/srv/web", "~"], "{none:?}");
            assert_eq!(details(&model), ["recent", "home directory"], "{none:?}");
        }
    }

    /// The home row names home and not no directory, which would start the
    /// zone in the remote's own default directory, or in the profile's
    /// `cwd` for a profile that sets one and asks (`profiles-ask-directory`).
    #[test]
    fn the_home_row_asks_for_the_home_directory_by_name() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(home_start(false, home.clone()), Some(PathBuf::from("~")));
        assert_eq!(home_start(true, home.clone()), home, "this machine's home, named");
        assert_eq!(home_start(true, None), None, "no home known: none");
        let model = DirectoryModel::new(on_remote(&[], None, Some("/srv/app")));
        assert_eq!(model.confirm(1), Some(DirChoice::Home));
    }

    /// `profiles-ask-directory` decision 4: a terminal started from the
    /// palette requires a directory chosen, and names home, unrequired, for
    /// the home row, on either kind of host.
    #[test]
    fn a_chosen_terminal_directory_is_required_and_home_is_named() {
        let home = Some(PathBuf::from("/home/u"));
        let chosen = || DirChoice::In(PathBuf::from("/srv/app"));
        for on_this_machine in [true, false] {
            assert_eq!(terminal_start(chosen(), on_this_machine, home.clone()), Some(Requested::Chosen("/srv/app".into())));
        }
        assert_eq!(terminal_start(DirChoice::Home, true, home.clone()), Some(Requested::Path("/home/u".into())));
        assert_eq!(terminal_start(DirChoice::Home, false, home), Some(Requested::Path("~".into())), "its core expands it");
        assert_eq!(terminal_start(DirChoice::Home, true, None), None, "no home known: none");
    }

    /// The `profile directory` row: `~` is this machine's home only on this
    /// machine; a remote's core expands it; a blank or absent `cwd` has no
    /// row.
    #[test]
    fn the_profile_directory_row_expands_home_only_on_this_machine() {
        let home = Some(Path::new("/home/u"));
        // A local path is native: `expand_tilde` joins with this platform's separator.
        let local_src = Path::new("/home/u").join("src").to_string_lossy().into_owned();
        assert_eq!(profile_dir(Some("~/src"), true, home), Some(local_src));
        assert_eq!(profile_dir(Some("~"), true, home), Some("/home/u".into()));
        assert_eq!(profile_dir(Some("~/src"), false, home), Some("~/src".into()), "the remote's core expands it");
        assert_eq!(profile_dir(Some("/srv/app"), true, home), Some("/srv/app".into()));
        assert_eq!(profile_dir(Some("/srv/app"), false, home), Some("/srv/app".into()));
        assert_eq!(profile_dir(Some("~/src"), true, None), Some("~/src".into()), "no home known: as written");
        for none in [Some(""), None] {
            assert_eq!(profile_dir(none, true, home), None, "{none:?}");
            assert_eq!(profile_dir(none, false, home), None, "{none:?}");
        }
    }

    #[test]
    fn the_remote_directory_is_checked_like_a_recent_row() {
        let mut model = DirectoryModel::new(on_remote(&["/srv/web"], None, Some("/srv/app")));
        // Asked first, with the recent ones, in the one lookup.
        let lookup = model.next_lookup().expect("something to check");
        assert_eq!(lookup, Lookup { check: vec!["/srv/app".into(), "/srv/web".into()], complete: None });
        model.answered(Ok(dirs(&[None, Some("/srv/web")], None)));
        assert_eq!(details(&model), ["not found", "recent", "home directory"]);
        assert_eq!(model.confirm(0), None, "a directory the host says isn't there can't be chosen");
        assert_eq!(model.complete(0), None);
        assert_eq!(model.confirm(1), Some(DirChoice::In("/srv/web".into())));
        // The one that is there is chosen as the host spells it, but keeps
        // its `~`, whether or not the host has said its home directory
        // (`agents-remote-home-paths`).
        let mut there = DirectoryModel::new(on_remote(&["/srv/link/../web"], None, Some("~/app")));
        there.next_lookup().expect("something to check");
        there.answered(Ok(dirs(&[Some("/home/u/app"), Some("/srv/web")], None)));
        assert_eq!(there.confirm(1), Some(DirChoice::In("/srv/web".into())));
        assert_eq!(there.confirm(0), Some(DirChoice::In("~/app".into())));
        there.set_home("/home/u".into(), None);
        assert_eq!(there.confirm(0), Some(DirChoice::In("~/app".into())));
        // Forgetting is for the recent rows only.
        assert_eq!(there.forget(0), None);
        // A failed lookup marks it as one does a recent row.
        let mut failed = DirectoryModel::new(on_remote(&[], None, Some("/srv/app")));
        failed.next_lookup().unwrap();
        failed.answered(Err(Unanswered::Failed("link lost".into())));
        assert_eq!(details(&failed)[0], "remote directory", "the lookup itself failed: unchecked, not marked");
    }

    #[test]
    fn a_remote_host_shows_its_paths_as_they_are() {
        let model = DirectoryModel::new(Opening {
            host: Some("dev@A8".into()),
            home: None,
            ..opening(&["/home/u/src"], None)
        });
        assert_eq!(labels(&model), ["/home/u/src", "~"]);
        assert_eq!(model.title(), "Directory for Claude on dev@A8");
    }

    #[test]
    fn windows_paths_are_shown_with_a_tilde_and_forward_slashes() {
        let model = DirectoryModel::new(Opening {
            style: WINDOWS,
            home: Some("C:\\Users\\u".into()),
            ..opening(&["C:\\Users\\u\\src", "c:\\users\\U", "D:\\work"], None)
        });
        assert_eq!(labels(&model), ["~/src", "D:\\work", "~"], "home is the home row's");
    }

    #[test]
    fn the_first_lookup_checks_the_recent_directories_once() {
        let mut model = DirectoryModel::new(opening(&["/a", "/b"], Some("/home/u")));
        let lookup = model.next_lookup().expect("something to check");
        assert_eq!(lookup, Lookup { check: vec!["/a".into(), "/b".into()], complete: None });
        assert_eq!(model.next_lookup(), None, "one in flight at a time");
        model.answered(Ok(dirs(&[Some("/a"), None], None)));
        assert_eq!(details(&model), ["active zone", "recent", "not found", "home directory"]);
        assert_eq!(model.next_lookup(), None, "nothing more to ask");
        // The missing one can't be chosen; the one there is.
        let missing = model.position_of(&Row::Recent { dir: "/b".into(), check: Check::Missing }).unwrap();
        assert_eq!(model.confirm(missing), None);
        assert_eq!(model.confirm(0), Some(DirChoice::In("/home/u".into())));
        assert_eq!(model.confirm(1), Some(DirChoice::In("/a".into())));
        assert_eq!(model.confirm(3), Some(DirChoice::Home));
        assert!(!model.groups()[0].rows[missing].disabled, "so it can be highlighted and forgotten");
    }

    #[test]
    fn text_that_is_a_path_gets_a_typed_row_and_its_folders() {
        assert_eq!(typed("~", POSIX).as_deref(), Some("~"));
        assert_eq!(typed(" ~/src ", POSIX).as_deref(), Some("~/src"));
        assert_eq!(typed("/srv/app", POSIX).as_deref(), Some("/srv/app"));
        assert_eq!(typed("src", POSIX), None);
        assert_eq!(typed("~user/x", POSIX), None);
        assert_eq!(typed("C:\\Users", WINDOWS).as_deref(), Some("C:\\Users"));
        assert_eq!(typed("~\\src", WINDOWS).as_deref(), Some("~\\src"));
        assert_eq!(typed("/srv", WINDOWS), None);
        assert_eq!(typed("C:\\Users", POSIX), None);
        // A drive's verbatim form (`canonicalize`'s) is the plain path.
        assert_eq!(typed(r"\\?\C:\Users\u\", WINDOWS).as_deref(), Some(r"C:\Users\u"));
        assert_eq!(typed(r"\\?\c:\x", WINDOWS).as_deref(), Some(r"C:\x"));
        assert_eq!(typed(r"\\?\C:\Users", POSIX), None);
        // A share, or a device, stays refused: not a place a drive names.
        assert_eq!(typed(r"\\?\UNC\server\share", WINDOWS), None);
        assert_eq!(typed(r"\\?\GLOBALROOT\x", WINDOWS), None);
        assert_eq!(typed(r"\\?\C:", WINDOWS), None);

        let mut model = DirectoryModel::new(opening(&[], None));
        model.set_query("/home/u/s");
        assert_eq!(labels(&model), ["/home/u/s", "/home/u"], "in full, as the text is");
        assert_eq!(details(&model), ["checking…", "home directory"]);
        let lookup = model.next_lookup().unwrap();
        assert_eq!(lookup.complete.as_deref(), Some("/home/u/s"));
        model.answered(Ok(dirs(&[], Some(("/home/u/s", None, &["Sites", "src"], false)))));
        assert_eq!(labels(&model), ["/home/u/s", "/home/u/Sites", "/home/u/src", "/home/u"]);
        assert_eq!(details(&model)[0], "not found");
        assert_eq!(model.confirm(0), None, "a path that isn't there can't be chosen");
        assert_eq!(model.confirm(2), Some(DirChoice::In("/home/u/src".into())));
        // Typed on, the typed row names a directory and folds its own folder away.
        model.set_query("/home/u/src");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[], Some(("/home/u/src", Some("/home/u/src"), &["src", "src2"], false)))));
        assert_eq!(labels(&model), ["/home/u/src", "/home/u/src2", "/home/u"]);
        assert_eq!(details(&model)[0], "directory");
        assert_eq!(model.confirm(0), Some(DirChoice::In("/home/u/src".into())));
        // Text that isn't a path only filters.
        model.set_query("notes");
        assert_eq!(labels(&model), ["~"]);
        assert!(model.describe().contains("typed=none"));
    }

    #[test]
    fn the_latest_text_waits_behind_the_lookup_in_flight_and_an_older_answer_is_ignored() {
        let mut model = DirectoryModel::new(opening(&[], None));
        model.set_query("/a");
        assert_eq!(model.next_lookup().unwrap().complete.as_deref(), Some("/a"));
        model.set_query("/ab");
        model.set_query("/abc");
        assert_eq!(model.next_lookup(), None, "behind the one in flight");
        // The answer for `/a` is no answer for `/abc`.
        model.answered(Ok(dirs(&[], Some(("/a", Some("/a"), &["x"], false)))));
        assert_eq!(labels(&model), ["/abc", "/home/u"]);
        assert_eq!(details(&model)[0], "checking…");
        // Then only the latest is asked, not `/ab`.
        assert_eq!(model.next_lookup().unwrap().complete.as_deref(), Some("/abc"));
        model.answered(Ok(dirs(&[], Some(("/abc", None, &[], false)))));
        assert_eq!(details(&model)[0], "not found");
        assert_eq!(model.next_lookup(), None, "the same text isn't asked twice");
    }

    #[test]
    fn a_host_that_cant_be_asked_leaves_its_rows_unchecked_and_choosable() {
        let mut offered = DirectoryModel::new(opening(&["/a"], None));
        offered.next_lookup().unwrap();
        offered.answered(Err(Unanswered::NotOffered));
        assert_eq!(offered.lookups(), &Lookups::NotOffered);
        assert_eq!(details(&offered), ["recent", "home directory"]);
        assert_eq!(offered.confirm(0), Some(DirChoice::In("/a".into())));
        offered.set_query("/srv");
        assert_eq!(offered.next_lookup(), None, "no more lookups");
        assert_eq!(details(&offered)[0], "not checked: this terminal server can't check directories");
        assert_eq!(offered.confirm(0), Some(DirChoice::In("/srv".into())));
        assert!(offered.describe().contains("lookups=not-offered typed=unchecked"));

        let mut down = DirectoryModel::new(opening(&["/a"], None));
        down.next_lookup().unwrap();
        down.answered(Err(Unanswered::Failed("the terminal server didn't look up directories within 10 s".into())));
        assert!(matches!(down.lookups(), Lookups::Unreachable(_)));
        down.set_query("~/x");
        assert!(details(&down)[0].starts_with("not checked: the terminal server didn't"));
        assert!(down.describe().contains("lookups=unreachable"));
    }

    #[test]
    fn a_refused_lookup_marks_the_typed_row_only() {
        let mut model = DirectoryModel::new(opening(&["/a"], None));
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[Some("/a")], None)));
        model.set_query("/nope/x");
        model.next_lookup().unwrap();
        model.answered(Err(Unanswered::Failed("can't read /nope/: No such file or directory (os error 2)".into())));
        assert_eq!(details(&model)[0], "can't read /nope/: No such file or directory (os error 2)");
        assert_eq!(model.confirm(0), None);
        assert_eq!(*model.lookups(), Lookups::Offered, "the next text is asked as usual");
        assert!(model.describe().contains("typed=refused"));
        model.set_query("/a");
        assert!(model.next_lookup().is_some());
    }

    #[test]
    fn tab_completes_a_directory_or_what_the_folders_share() {
        let mut model = DirectoryModel::new(opening(&["/home/u/src/api"], Some("/home/u/notes")));
        model.set_query("/home/u/s");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[None], Some(("/home/u/s", None, &["src", "src2", "srv"], false)))));
        // Typed row: the start the folders share.
        assert_eq!(model.complete(0).as_deref(), Some("/home/u/sr"));
        // A folder, the active zone and a recent row: the directory, from
        // home, and a separator.
        assert_eq!(model.complete(1).as_deref(), Some("~/src/"));
        assert_eq!(model.complete(4).as_deref(), Some("~/notes/"));
        // Nothing to add, or a row with nothing to complete.
        model.set_query("/home/u/sr");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[], Some(("/home/u/sr", None, &["src", "src2", "srv"], false)))));
        assert_eq!(model.complete(0), None);
        let home = model.layout().iter().position(|row| *row == Row::Home).unwrap();
        assert_eq!(model.complete(home), None);
    }

    #[test]
    fn the_shared_start_is_per_character_and_per_style() {
        assert_eq!(shared_start(&["src", "src2", "srv"], POSIX), "sr");
        assert_eq!(shared_start(&["src"], POSIX), "src");
        assert_eq!(shared_start(&[], POSIX), "");
        assert_eq!(shared_start(&["Src", "src2"], POSIX), "");
        assert_eq!(shared_start(&["Src", "src2"], WINDOWS), "Src");
        assert_eq!(shared_start(&["é1", "é2"], POSIX), "é");
    }

    #[test]
    fn windows_paths_complete_with_a_backslash() {
        let mut model = DirectoryModel::new(Opening { style: WINDOWS, home: Some("C:\\Users\\u".into()), ..opening(&[], None) });
        model.set_query("C:\\Users\\u\\Do");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[], Some(("C:\\Users\\u\\Do", None, &["Docs", "Downloads"], false)))));
        assert_eq!(labels(&model), ["C:\\Users\\u\\Do", "C:\\Users\\u\\Docs", "C:\\Users\\u\\Downloads", "C:\\Users\\u"]);
        assert_eq!(model.complete(0), None, "nothing shared beyond what is typed");
        assert_eq!(model.complete(1).as_deref(), Some("~\\Docs\\"));
        assert_eq!(model.confirm(1), Some(DirChoice::In("C:\\Users\\u\\Docs".into())));
        // The recent row `~/src` completes in the host's own separator.
        let recent = Opening { style: WINDOWS, home: Some("C:\\Users\\u".into()), ..opening(&["c:/users/u/src"], None) };
        assert_eq!(DirectoryModel::new(recent).complete(0).as_deref(), Some("~\\src\\"));
    }

    /// `agents-remote-home-paths` 2.4: a remote whose home directory is
    /// known shows its directories from it, lists one recorded two ways
    /// once, completes to `~`, and starts in each as it was written: the
    /// agent's own `HOME` may be another.
    #[test]
    fn a_remotes_directories_are_shown_from_its_home_and_chosen_as_written() {
        let recent = ["~/src/api", "/home/u/src/api", "/home/u/web", "/home/user2/src", "/srv/app"];
        let mut model = DirectoryModel::new(Opening { home: Some("/home/u".into()), ..on_remote(&recent, None, None) });
        assert_eq!(labels(&model), ["~/src/api", "~/web", "/home/user2/src", "/srv/app", "~"]);
        assert_eq!(model.confirm(0), Some(DirChoice::In("~/src/api".into())));
        assert_eq!(model.confirm(1), Some(DirChoice::In("/home/u/web".into())));
        assert_eq!(model.forget(1).as_deref(), Some("/home/u/web"));
        assert_eq!(model.next_lookup().unwrap().check, ["~/src/api", "/home/user2/src", "/srv/app"], "asked as written");
        assert_eq!(model.complete(0).as_deref(), Some("~/src/api/"));
        assert_eq!(model.complete(1).as_deref(), Some("/home/user2/src/"));
        model.answered(Ok(dirs(&[Some("/home/u/src/api"), None, Some("/srv/app")], None)));
        assert_eq!(details(&model), ["recent", "not found", "recent", "home directory"]);

        // Typed with `~`: the folders go on from it, and each is chosen so.
        model.set_query("~/src/Pl");
        assert_eq!(model.next_lookup().unwrap().complete.as_deref(), Some("~/src/Pl"));
        model.answered(Ok(dirs(&[], Some(("~/src/Pl", None, &["garden"], false)))));
        assert_eq!(labels(&model)[..2], ["~/src/Pl", "~/src/garden"]);
        assert_eq!(model.confirm(1), Some(DirChoice::In("~/src/garden".into())));
        assert_eq!(model.complete(1).as_deref(), Some("~/src/garden/"));
        model.set_query("~/src/api");
        assert_eq!(model.confirm(0), Some(DirChoice::In("~/src/api".into())), "not checked yet");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[], Some(("~/src/api", Some("/home/u/src/api"), &[], false)))));
        assert_eq!(model.confirm(0), Some(DirChoice::In("~/src/api".into())), "found");

        // Forgetting forgets both ways it was recorded.
        model.set_query("");
        assert_eq!(model.forget(0).as_deref(), Some("~/src/api"));
        assert_eq!(labels(&model), ["/home/user2/src", "/srv/app", "~"]);
        // The home itself is the home row's, however the remote's `cwd` says it
        // or a recent start there.
        for cwd in ["~", "/home/u/"] {
            let model = DirectoryModel::new(Opening { home: Some("/home/u".into()), ..on_remote(&[cwd], None, Some(cwd)) });
            assert_eq!(details(&model), ["home directory"], "{cwd}");
        }
    }

    /// `agents-remote-home-paths` decision 5: a host that doesn't say its
    /// home directory has a typed `~` path chosen as typed, though it
    /// answered in full, and shows full paths whole.
    #[test]
    fn a_typed_tilde_stays_while_the_home_isnt_known() {
        let mut model = DirectoryModel::new(on_remote(&["/home/u/src"], None, None));
        assert_eq!(labels(&model), ["/home/u/src", "~"]);
        model.set_query("~/src/api");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[Some("/home/u/src")], Some(("~/src/api", Some("/home/u/src/api"), &["docs"], false)))));
        assert_eq!(details(&model)[0], "directory");
        assert_eq!(model.confirm(0), Some(DirChoice::In("~/src/api".into())));
        assert_eq!(model.confirm(1), Some(DirChoice::In("~/src/docs".into())), "a folder of its parent");
        assert_eq!(model.complete(1).as_deref(), Some("~/src/docs/"));
    }

    /// `agents-remote-home-paths` decision 5: the home learned while the
    /// palette is open changes how the rows show, not the typed text; a
    /// highlighted row is found again by its directory, into another row
    /// that is the same one too, and a lookup in flight is still its rows'.
    #[test]
    fn the_home_learned_while_open_keeps_the_text_and_the_highlight() {
        let recent = ["/home/u/src/api", "~/notes", "/home/u/notes", "/srv/app"];
        let mut model = DirectoryModel::new(on_remote(&recent, Some("/home/u/src/api"), Some("/home/u")));
        assert_eq!(labels(&model), ["/home/u/src/api", "/home/u", "~/notes", "/home/u/notes", "/srv/app", "~"]);
        assert_eq!(model.next_lookup().unwrap().check, ["/home/u", "~/notes", "/home/u/notes", "/srv/app"]);
        let before = model.layout();
        let starts: Vec<Option<DirChoice>> = (0..before.len()).map(|ix| model.confirm(ix)).collect();
        for (ix, row) in before.iter().enumerate() {
            let mut highlighted = model.clone();
            highlighted.set_home("/home/u".into(), Some(ix));
            let now = highlighted.position_of(row).expect("still listed");
            assert_eq!(highlighted.confirm(now), starts[ix], "enter on {row:?} starts where it did");
        }
        model.set_home("/home/u".into(), None);
        assert_eq!(labels(&model), ["~/src/api", "~/notes", "/srv/app", "~"]);
        let now: Vec<Option<usize>> = before.iter().map(|row| model.position_of(row)).collect();
        assert_eq!(now, [Some(0), Some(3), Some(1), Some(1), Some(2), Some(3)], "each row's directory, folded ones too");
        // The answer to what was asked before is still for those directories.
        model.answered(Ok(dirs(&[Some("/home/u"), Some("/home/u/notes"), Some("/home/u/notes"), None], None)));
        assert_eq!(details(&model), ["active zone", "recent", "not found", "home directory"]);

        let mut typed = DirectoryModel::new(on_remote(&[], None, None));
        typed.set_query("/home/u/s");
        typed.next_lookup().unwrap();
        typed.answered(Ok(dirs(&[], Some(("/home/u/s", None, &["src"], false)))));
        let folder = typed.row_at(1).unwrap();
        typed.set_home("/home/u".into(), Some(1));
        // A folder goes on from the text as typed, which the palette filters by.
        assert_eq!(labels(&typed), ["/home/u/s", "/home/u/src", "/home/u"]);
        assert_eq!(typed.position_of(&folder), Some(1));
        assert_eq!(typed.complete(1).as_deref(), Some("~/src/"));
    }

    /// `agents-remote-home-paths` decision 5: while the text is a full path
    /// every row lists its full path, which the text is matched against, and
    /// for any other text each lists from home, folders too.
    #[test]
    fn the_rows_are_written_as_the_typed_text_is() {
        let known = Opening { home: Some("/home/u".into()), ..on_remote(&["~/notes"], Some("/home/u/src/api"), Some("/srv/app")) };
        let mut model = DirectoryModel::new(known);
        for text in ["", "api", "~", "~/s", "~u"] {
            model.set_query(text);
            let known = labels(&model).split_off(usize::from(typed(text, POSIX).is_some()));
            assert_eq!(known, ["~/src/api", "/srv/app", "~/notes", "~"], "{text:?}");
        }
        model.set_query("/home/u/s");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[], Some(("/home/u/s", None, &["src"], false)))));
        let full = ["/home/u/s", "/home/u/src", "/home/u/src/api", "/srv/app", "/home/u/notes", "/home/u"];
        assert_eq!(labels(&model), full);
        assert_eq!(model.confirm(4), Some(DirChoice::In("~/notes".into())), "still as it was written");
        assert_eq!(model.confirm(5), Some(DirChoice::Home));
        model.set_query("~/s");
        assert_eq!(labels(&model)[0], "~/s");
        // With no home known a `~` stays, whatever the text.
        let mut unknown = DirectoryModel::new(on_remote(&["~/notes"], None, None));
        unknown.set_query("/home/u");
        assert_eq!(labels(&unknown), ["/home/u", "~/notes", "~"]);
    }

    /// `agents-remote-home-paths` decision 5: the highlighted row is still
    /// listed when the home is learned, whatever the text, and starts where
    /// it did. One the text matches only as it read before keeps reading so
    /// until the text changes.
    #[test]
    fn the_home_learned_never_drops_the_highlighted_row() {
        // The home before, the text, the recent directory highlighted, and
        // its label before and after the host says `/home/u`.
        let cases = [
            (None, "", "/home/u/src/api", "/home/u/src/api", "~/src/api"),
            (None, "api", "/home/u/src/api", "/home/u/src/api", "~/src/api"),
            (None, "home", "/home/u/src/api", "/home/u/src/api", "/home/u/src/api"),
            (None, "/home/u", "/home/u/src/api", "/home/u/src/api", "/home/u/src/api"),
            (None, "~/src", "~/src/api", "~/src/api", "~/src/api"),
            // A home remembered from an earlier connection, gone stale.
            (Some("/home/old"), "", "/home/old/src", "~/src", "/home/old/src"),
            (Some("/home/old"), "~/src", "/home/old/src", "~/src", "~/src"),
            (Some("/home/old"), "/home/old", "~/src", "/home/old/src", "/home/old/src"),
        ];
        for (before, text, dir, was, now) in cases {
            let case = format!("{text:?} over {dir}, home {before:?}");
            let mut model = DirectoryModel::new(Opening { home: before.map(String::from), ..on_remote(&[dir], None, None) });
            model.set_query(text);
            let row = model.layout().into_iter().find(|row| row.known_dir().is_some()).expect("the recent row");
            let at = model.position_of(&row).unwrap();
            let start = model.confirm(at);
            assert_eq!(labels(&model)[at], was, "{case}");
            assert!(fuzzy_match(text, was), "{case}: listed before");
            model.set_home("/home/u".into(), Some(at));
            let at = model.position_of(&row).expect("still there");
            assert_eq!(labels(&model)[at], now, "{case}");
            assert!(fuzzy_match(text, now), "{case}: still listed");
            assert_eq!(model.confirm(at), start, "{case}");
        }

        // The home is followed once the text changes, and by tab at once.
        let mut held = DirectoryModel::new(on_remote(&["/home/u/src/api"], None, None));
        held.set_query("home");
        held.set_home("/home/u".into(), Some(0));
        assert_eq!(held.complete(0).as_deref(), Some("~/src/api/"));
        held.set_query("ho");
        assert_eq!(labels(&held), ["~/src/api", "~"]);
        // A home said again meanwhile, by another host's news, changes nothing.
        held.set_query("home");
        held.set_home("/home/u".into(), Some(0));
        assert_eq!(labels(&held), ["~/src/api", "~"]);
    }

    /// OpenSpec change `directory-normalization`: a directory chosen is the
    /// host's one spelling, and a recent one that is the active zone's in
    /// another spelling isn't listed again.
    #[test]
    fn a_windows_directory_is_chosen_and_compared_in_its_normal_form() {
        let mut typed = DirectoryModel::new(Opening { style: WINDOWS, ..opening(&[], None) });
        typed.set_query("c:/src/api/");
        assert_eq!(typed.confirm(0), Some(DirChoice::In("C:\\src\\api".into())), "unchecked yet");
        let model = DirectoryModel::new(Opening { style: WINDOWS, ..opening(&["c:/src/", "D:\\x"], Some("C:\\src")) });
        assert_eq!(labels(&model), ["C:\\src", "D:\\x", "~"]);
        assert_eq!(model.complete(0).as_deref(), Some("C:\\src\\"));
        let root = DirectoryModel::new(Opening { style: WINDOWS, ..opening(&[], Some("c:/")) });
        assert_eq!(root.complete(0).as_deref(), Some("C:\\"), "a root keeps its one separator");
        let home = DirectoryModel::new(Opening { style: WINDOWS, home: Some("C:\\Users\\u".into()), ..opening(&["c:/users/U/src/"], None) });
        assert_eq!(labels(&home), ["~/src", "~"]);
    }

    #[test]
    fn a_highlighted_row_is_kept_by_value_across_a_refresh() {
        let mut model = DirectoryModel::new(opening(&["/a", "/b"], None));
        model.next_lookup().unwrap();
        let before = model.row_at(1).unwrap();
        assert_eq!(before, Row::Recent { dir: "/b".into(), check: Check::Checking });
        model.set_query("/x");
        // New rows came in above it, and its check came back.
        model.answered(Ok(dirs(&[Some("/a"), Some("/b")], None)));
        assert_eq!(model.position_of(&before), Some(2));
    }

    /// `agents-remote-home-paths` decision 8: each change to a text that
    /// names a directory, in the host's style, highlights the typed row,
    /// whatever its lookup says; any other text, and any other change, keeps
    /// the highlighted row.
    #[test]
    fn a_directory_typed_is_highlighted_after_each_change_of_the_text() {
        let windows = Opening { style: WINDOWS, home: Some("C:\\Users\\u".into()), ..opening(&["C:\\Users\\u\\src\\api"], None) };
        let cases = [
            (opening(&["/home/u/src/api"], None), &["~", "~/src", "~/src/", " ~/src", "/home/u/src", "/"][..], "~user/src"),
            (on_remote(&["~/src/api"], None, None), &["~", "~/src", "~/src/", "/home/u/src"], "src"),
            (windows, &["~", "~\\src", "~/src/", "C:\\Users\\u\\src", "c:/users/u/src\\"], "/home"),
        ];
        for (opening, paths, word) in cases {
            for path in paths {
                let mut model = DirectoryModel::new(opening.clone());
                let recent = model.row_at(0).expect("the recent row");
                model.set_query(path);
                assert_eq!(model.highlight_after(Some(&recent), ""), Some(0), "{path:?}");
                assert_eq!(model.highlight_after(None, ""), Some(0), "{path:?}, nothing highlighted before");
                assert_eq!(model.row_at(0), Some(Row::Typed));
                // Not changed: tab with nothing to add, or an answer.
                assert_eq!(model.highlight_after(Some(&recent), path), Some(1), "{path:?}, moved from");
                model.next_lookup().expect("the typed path's");
                for state in [TypedState::Missing, TypedState::Refused("no".into()), TypedState::Unchecked("no".into())] {
                    model.typed.as_mut().expect("the typed path").1 = state;
                    assert_eq!(model.highlight_after(Some(&Row::Typed), path), Some(0), "{path:?}, answered");
                }
            }
            let mut model = DirectoryModel::new(opening);
            let recent = model.row_at(0).expect("the recent row");
            model.set_query(word);
            assert_eq!(model.highlight_after(Some(&recent), ""), Some(0), "{word:?} only filters");
            assert_eq!(model.highlight_after(None, ""), None, "{word:?}");
            assert_ne!(model.row_at(0), Some(Row::Typed));
        }
    }

    /// The home directory typed is the home row's choice, which isn't
    /// recorded; a remote's in full starts as typed.
    #[test]
    fn home_typed_is_the_home_rows_choice() {
        let (here, far) = (opening(&[], None), Opening { home: Some("/home/u".into()), ..on_remote(&[], None, None) });
        let cases = [
            (&here, "~", DirChoice::Home),
            (&here, "~/", DirChoice::Home),
            (&here, "/home/u/", DirChoice::Home),
            (&here, "~/src", DirChoice::In("/home/u/src".into())),
            (&far, "~/", DirChoice::Home),
            (&far, "/home/u", DirChoice::In("/home/u".into())),
        ];
        for (opening, text, choice) in cases {
            let mut model = DirectoryModel::new(opening.clone());
            model.set_query(text);
            assert_eq!(model.confirm(0), Some(choice), "{text:?} on {:?}", opening.host);
        }
    }

    #[test]
    fn forgetting_takes_a_recent_row_away_and_nothing_else() {
        let mut model = DirectoryModel::new(opening(&["/a", "/b"], Some("/c")));
        assert_eq!(model.forget(0), None, "the active zone isn't recent");
        assert_eq!(model.forget(2).as_deref(), Some("/b"));
        assert_eq!(labels(&model), ["/c", "/a", "~"]);
        assert_eq!(model.forget(2), None, "home");
    }

    #[test]
    fn a_zones_label_shortens_the_home_and_long_paths_and_names_a_remote_host() {
        let home = Some("/home/u");
        assert_eq!(directory_label("/home/u", home, None, POSIX), "~");
        assert_eq!(directory_label("/home/u/src/api", home, None, POSIX), "~/src/api");
        assert_eq!(directory_label("/srv/app", home, None, POSIX), "/srv/app");
        let long = "/home/u/projects/clients/acme/services/billing/api";
        assert_eq!(directory_label(long, home, None, POSIX), "…/billing/api");
        assert_eq!(directory_label("/home/u/src/api", None, Some("A8"), POSIX), "A8:/home/u/src/api");
        assert_eq!(directory_label("~/src/api", None, Some("A8"), POSIX), "A8:~/src/api");
        assert_eq!(directory_label("C:\\Users\\u\\src", Some("C:\\Users\\u"), None, WINDOWS), "~/src");
        assert_eq!(
            directory_label("D:\\work\\clients\\acme\\services\\billing\\api", None, None, WINDOWS),
            "…/billing/api"
        );
    }

    #[test]
    fn the_dump_line_names_the_profile_host_lookups_and_typed_state() {
        let mut model = DirectoryModel::new(Opening { host: Some("A8".into()), ..opening(&[], None) });
        assert_eq!(model.describe(), "--- palette directory profile=\"Claude\" host=\"A8\" lookups=offered typed=none\n");
        model.set_query("/srv/a");
        model.next_lookup().unwrap();
        model.answered(Ok(dirs(&[], Some(("/srv/a", None, &["app"], true)))));
        assert_eq!(
            model.describe(),
            "--- palette directory profile=\"Claude\" host=\"A8\" lookups=offered typed=missing partial\n"
        );
    }
}
