//! The core's shell for the usage ledger (OpenSpec change
//! `agents-usage-ledger`, design decisions 2, 9, 11 and 12): it reads the
//! ledger file at the core's start, folds each report the reducer makes
//! ([`Output::usage`]) with the wall clock's UTC day and the session's
//! profile, mints the run of each agent process, saves the ledger, and
//! answers `USAGE`. What a report does to the ledger is decided by the
//! pure `crate::usage`; this module reads the clock and the file and
//! applies.
//!
//! - **Where:** `usage::file::ledger_path` from the server directory,
//!   whether `BRINDLE_SERVER_DIR` named it, and the platform's state
//!   directory; none is a host with no ledger, which answers `USAGE` with
//!   `ERROR` and offers none in `WELCOME`.
//! - **Reading:** once, before the core serves, at most `MAX_LEDGER` and
//!   only a regular file. An unreadable one is renamed aside, never
//!   overwritten or deleted, and named in each reply (`kept_aside`) until
//!   the core restarts; one that can't be read or set aside isn't saved
//!   over, and each reply says why (`unsaved`).
//! - **Saving:** a changed ledger is encoded on the loop and written at
//!   most once a [`SAVE_EVERY`] on a worker, on `finder`'s places (waiting
//!   for one when all are taken), through a temporary file in the same
//!   folder and a rename. The folder is private to the user (0700, or the
//!   private DACL on Windows) and the temporary file is made new and
//!   private (0600) after a stale one is removed, so a planted link is
//!   never followed: `process R8`'s stated exception, bounded by
//!   `MAX_LEDGER` bytes and one save at a time, under `catch_unwind`. A
//!   failed save leaves the ledger in memory, saved again at the next
//!   change, and each reply says why until a save succeeds. The core saves
//!   once more, on the loop, as it exits (after a step-down's checkpoints,
//!   before its lock goes), so a graceful stop or an upgrade loses nothing;
//!   a SIGKILL loses at most the last [`SAVE_EVERY`].
//!
//! [`Output::usage`]: crate::acp::reduce::Output::usage

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{self, LimitsFailure, Quota, ToClient, UsageLedger, names_agy};
use brindle_remote_protocol::{RequestId, serde_json};
use brindle_transcript::SpentCost;

use super::clients::error;
use super::finder::ChildKind;
use super::sessions::Session;
use super::{Core, log};
use crate::acp::reduce::Input;
use crate::server::event_loop::EventLoop;
use crate::server::platform::{self, Trees, store};
use crate::usage::agy::{self, AgyRead};
use crate::usage::fold::{Applied, Ledger};
use crate::usage::query::Listing;
use crate::usage::readers::{self, Failed, Floor, Keep, Named, Plan, ReaderFloor, ReaderKey, with_failures};
use crate::usage::{Day, LimitSource, LimitsReport, MAX_SPENT, RunId, Span, UsageReport, file};

/// The most often a save starts.
pub(super) const SAVE_EVERY: Duration = Duration::from_secs(1);

/// How long the exit's save waits for a save still running on its worker.
const SAVE_WAIT: Duration = Duration::from_secs(5);

/// When the ledger is saved: changed since the last save started, one
/// running, when the last one started, and whether the file lags the
/// ledger. Pure: it takes `now`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Schedule {
    changed: bool,
    saving: bool,
    last_start: Option<Instant>,
    /// What the file holds isn't what the ledger holds.
    behind: bool,
}

impl Schedule {
    /// The ledger changed.
    pub(super) fn change(&mut self) {
        self.changed = true;
        self.behind = true;
    }

    /// Whether a save is due at `now`: changed since the last one started,
    /// none running, and the last one started at least [`SAVE_EVERY`] ago.
    pub(super) fn due(&self, now: Instant) -> bool {
        self.changed
            && !self.saving
            && self.last_start.is_none_or(|last| now.saturating_duration_since(last) >= SAVE_EVERY)
    }

    /// A save started at `now`, with what the ledger holds now.
    pub(super) fn started(&mut self, now: Instant) {
        self.changed = false;
        self.saving = true;
        self.last_start = Some(now);
    }

    /// The running save ended; `saved` when its file was written. A failed
    /// save is tried again at the next change, not at once.
    pub(super) fn ended(&mut self, saved: bool) {
        self.saving = false;
        if saved && !self.changed {
            self.behind = false;
        }
    }

    /// Whether the exit's save has anything to write.
    pub(super) fn behind(&self) -> bool {
        self.behind
    }
}

/// Where the ledger is kept.
#[derive(Debug, Clone)]
struct Place {
    /// The ledger file.
    path: PathBuf,
    /// The temporary file a save writes first, beside it.
    temporary: PathBuf,
    /// The folder a save makes private first: the state folder, or `None`
    /// when the ledger is in the server directory, which the core already
    /// keeps private.
    folder: Option<PathBuf>,
}

/// What reading the ledger at the core's start found.
#[derive(Debug)]
enum Opened {
    Read(Ledger),
    /// No file yet.
    Fresh,
    /// Unreadable, and renamed aside under this name.
    KeptAside { name: String, why: String },
    /// Unreadable or unread, and left in place: saving over it would lose
    /// it.
    Held(String),
}

/// The core's ledger and its file.
pub(super) struct Usage {
    /// `None`: a host with no ledger, for this reason.
    place: Result<Place, String>,
    ledger: Ledger,
    kept_aside: Option<String>,
    /// Why the last save failed, or why none is made.
    unsaved: Option<String>,
    /// Saving is held off for good (the file there couldn't be read or set
    /// aside).
    held: bool,
    schedule: Schedule,
    over_bound_said: bool,
    cut_spent_said: bool,
    sender: Sender<Result<(), String>>,
    done: Receiver<Result<(), String>>,
}

/// Seconds since the epoch by the wall clock.
pub(super) fn epoch_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

impl Usage {
    /// The ledger of server directory `server_dir` at `path`
    /// (`usage::file::ledger_path`), read now, an unreadable one kept aside
    /// under a name with `epoch` in it; `None` is a host with no ledger.
    pub(super) fn open(server_dir: &Path, path: Option<PathBuf>, epoch: u64) -> Usage {
        let (sender, done) = mpsc::channel();
        let mut usage = Usage {
            place: Err("this host keeps no usage ledger: it has no home directory".into()),
            ledger: Ledger::default(),
            kept_aside: None,
            unsaved: None,
            held: false,
            schedule: Schedule::default(),
            over_bound_said: false,
            cut_spent_said: false,
            sender,
            done,
        };
        let Some(path) = path else {
            log!("no usage ledger: there is no folder for it");
            return usage;
        };
        let aside = path.with_file_name(file::kept_aside_name(server_dir, epoch));
        match read(&path, &aside) {
            Opened::Read(ledger) => {
                log!("usage ledger read from {}", path.display());
                usage.ledger = ledger;
            }
            Opened::Fresh => log!("usage ledger starts at {}", path.display()),
            Opened::KeptAside { name, why } => {
                log!("usage ledger at {}: {why}; kept aside as {name}, and a new one starts", path.display());
                usage.kept_aside = Some(name);
            }
            Opened::Held(why) => {
                log!("usage ledger at {}: {why}; it isn't saved over", path.display());
                usage.unsaved = Some(why);
                usage.held = true;
            }
        }
        let temporary = path.with_file_name(file::temporary_name(server_dir));
        let folder = path.parent().filter(|folder| *folder != server_dir).map(Path::to_path_buf);
        usage.place = Ok(Place { path, temporary, folder });
        usage
    }

    /// Whether this host keeps a ledger (`WELCOME.usage`).
    pub(super) fn keeps(&self) -> bool {
        self.place.is_ok()
    }

    /// The run of an agent process starting now, from the ledger's counter.
    /// Minting alone starts no save: the counter is saved with the first
    /// report that changes the ledger, and a run no saved report names can
    /// be minted again after a crash without harm, since the ledger keeps
    /// nothing of it (and an adopted session's run is noted, so the counter
    /// moves past it). So a spawn doesn't take one of `finder`'s places.
    pub(super) fn mint_run(&mut self) -> RunId {
        self.ledger.new_run()
    }

    /// A run an adopted session already has: never minted again.
    pub(super) fn note_run(&mut self, run: RunId) {
        self.ledger.note_run(run);
    }

    /// Folds agent session `id`'s `reports` into the ledger, each named
    /// with the session's `profile` and the wall clock's time and day. A
    /// fold that panics fails that report only (`process R3`).
    pub(super) fn fold(&mut self, id: SessionId, reports: Vec<UsageReport>, profile: Option<String>, epoch: u64) {
        self.fold_as(&format_args!("session {id}"), reports, profile, epoch);
    }

    /// Keeps a read of `profile`'s limits by its own CLI (OpenSpec change
    /// `agents-usage-antigravity`, decision 5) as the ledger's quota entry
    /// of `agent`.
    pub(super) fn fold_read(&mut self, profile: Option<String>, agent: String, value: serde_json::Value, epoch: u64) {
        let report = UsageReport::Limits(LimitsReport { profile: None, agent, source: LimitSource::Quota, value, reported_at: 0 });
        self.fold_as(&"a read of a profile's limits", vec![report], profile, epoch);
    }

    /// The agent whose limits the ledger last kept for `profile`.
    pub(super) fn limits_agent(&self, profile: &str) -> Option<String> {
        self.ledger.limits_agent(profile)
    }

    fn fold_as(&mut self, whose: &dyn std::fmt::Display, reports: Vec<UsageReport>, profile: Option<String>, epoch: u64) {
        let day = Day::of(epoch);
        for mut report in reports {
            match &mut report {
                UsageReport::Figures(figures) => figures.profile.clone_from(&profile),
                UsageReport::Limits(limits) => {
                    limits.profile.clone_from(&profile);
                    limits.reported_at = epoch;
                }
                UsageReport::Plan(plan) => {
                    plan.profile.clone_from(&profile);
                    plan.reported_at = epoch;
                }
            }
            let ledger = &mut self.ledger;
            match catch_unwind(AssertUnwindSafe(|| ledger.apply(report, day))) {
                Ok(Applied::Changed) => self.schedule.change(),
                Ok(Applied::Unchanged) => {}
                Ok(Applied::Refused(refusal)) => log!("{whose}: a usage report wasn't kept: {refusal}"),
                Err(_) => log!("{whose}: folding a usage report into the ledger failed"),
            }
        }
        if self.ledger.over_bound() && !self.over_bound_said {
            self.over_bound_said = true;
            log!("the usage ledger holds more rows than its bound with only recent days; it is saved over the bound");
        }
    }

    /// `agent`'s conversation `session` as the ledger counts it (OpenSpec
    /// change `agents-billing-plan`, decisions 5 and 6), now that its
    /// session holds `title`: its total cost, or `None` on a host with no
    /// ledger, which says nothing of it. Past [`MAX_SPENT`] costs the rest
    /// are left out, which the log says once: only made-up currency codes
    /// come to so many.
    fn conversation(&mut self, agent: &str, session: &str, title: Option<&str>) -> Option<Vec<SpentCost>> {
        if !self.keeps() {
            return None;
        }
        match self.ledger.name_conversation(agent, session, title) {
            Applied::Changed => self.schedule.change(),
            Applied::Unchanged | Applied::Refused(_) => {}
        }
        let mut spent = self.ledger.conversation_cost(agent, session);
        if spent.len() > MAX_SPENT {
            if !self.cut_spent_said {
                self.cut_spent_said = true;
                log!("a conversation costs in {} currencies and ways of paying; its total is sent with the first {MAX_SPENT}", spent.len());
            }
            spent.truncate(MAX_SPENT);
        }
        Some(spent)
    }

    /// The answer to `USAGE` `asked`: the totals of the days it names, or
    /// of all time, with their conversations when it asks for them.
    pub(super) fn answer(&self, asked: &client::Usage) -> ToClient {
        let req = asked.req;
        if let Err(why) = &self.place {
            return error(Some(req), None, why.clone());
        }
        let span = Span { since: asked.since.map(Day::new), until: asked.until.map(Day::new) };
        let listing = match asked.conversations {
            true => Listing::WithConversations,
            false => Listing::Totals,
        };
        let totals = self.ledger.query(span, listing);
        ToClient::UsageLedger(UsageLedger {
            req,
            rows: totals.rows,
            limits: totals.limits,
            conversations: totals.conversations,
            more: totals.more.map(Box::new),
            kept_aside: self.kept_aside.clone(),
            unsaved: self.unsaved.clone(),
            listed: totals.listed,
            more_conversations: totals.more_conversations,
            plans: totals.plans,
        })
    }

    /// The answer to `QUOTA_READ` `req` (OpenSpec change
    /// `agents-quota-status`, decision 7): the limits the ledger keeps now,
    /// none on a host with no ledger, with the profiles' failed reads
    /// (`agents-usage-antigravity`, decision 5).
    fn quota_answer(&self, req: RequestId, failed: impl IntoIterator<Item = Failed>) -> ToClient {
        ToClient::Quota(Quota { req, limits: with_failures(self.ledger.limits_within_budget(), failed) })
    }

    /// Whether a save would start at `now`: one is due, and the ledger is
    /// saved here.
    fn wants_save(&self, now: Instant) -> bool {
        self.place.is_ok() && !self.held && self.schedule.due(now)
    }

    /// The bytes to save and where, when a save is due at `now`; the save
    /// counts as started. `None` when none is due, the ledger isn't saved
    /// here, or it encodes past `MAX_LEDGER` (said in each reply).
    fn take_save(&mut self, now: Instant) -> Option<(Place, Vec<u8>)> {
        if !self.wants_save(now) {
            return None;
        }
        let place = self.place.as_ref().ok()?;
        self.schedule.started(now);
        match file::encode(&self.ledger) {
            Ok(bytes) => Some((place.clone(), bytes)),
            Err(why) => {
                self.schedule.ended(false);
                log!("the usage ledger isn't saved: {why}");
                self.unsaved = Some(why);
                None
            }
        }
    }

    /// A save on a worker ended with `result`.
    fn saved(&mut self, result: Result<(), String>) {
        let saved = result.is_ok();
        self.schedule.ended(saved);
        match result {
            Ok(()) => self.unsaved = None,
            Err(why) => {
                if self.unsaved.as_ref() != Some(&why) {
                    log!("the usage ledger couldn't be saved: {why}; it is kept in memory and saved at the next change");
                }
                self.unsaved = Some(why);
            }
        }
    }

    /// The exit's save, on the loop: after the save running on a worker,
    /// if any, ends (at most [`SAVE_WAIT`]), the ledger written when the
    /// file lags it.
    pub(super) fn save_now(&mut self) {
        if self.schedule.saving {
            match self.done.recv_timeout(SAVE_WAIT) {
                Ok(result) => self.saved(result),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return log!("the usage ledger's last save is still running; the exit's save is skipped");
                }
            }
        }
        let Ok(place) = &self.place else {
            return;
        };
        if self.held || !self.schedule.behind() {
            return;
        }
        let result = file::encode(&self.ledger).and_then(|bytes| write(place, &bytes));
        match result {
            Ok(()) => log!("usage ledger saved to {}", place.path.display()),
            Err(why) => log!("the usage ledger couldn't be saved as the core exits: {why}"),
        }
    }
}

/// Reads the ledger at `path`, renaming an unreadable one to `aside`.
fn read(path: &Path, aside: &Path) -> Opened {
    let unreadable = |why: String| match fs::rename(path, aside) {
        Ok(()) => Opened::KeptAside {
            name: aside.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            why,
        },
        Err(error) => Opened::Held(format!("{why}, and it couldn't be kept aside: {error}")),
    };
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Opened::Fresh,
        Err(error) => return Opened::Held(format!("the ledger couldn't be read: {error}")),
    };
    // A FIFO would block the open; a folder holds no ledger.
    if !metadata.is_file() {
        return unreadable("the ledger isn't a regular file".into());
    }
    let mut bytes = Vec::new();
    let limit = u64::try_from(file::MAX_LEDGER).unwrap_or(u64::MAX).saturating_add(1);
    if let Err(error) = File::open(path).and_then(|opened| opened.take(limit).read_to_end(&mut bytes)) {
        return Opened::Held(format!("the ledger couldn't be read: {error}"));
    }
    match file::decode(&bytes) {
        Ok(ledger) => Opened::Read(ledger),
        Err(why) => unreadable(why.to_string()),
    }
}

/// Writes `bytes` to the ledger's temporary file, then renames it over the
/// ledger. The ledger holds conversation titles, session ids, and profile
/// names, so its folder is made (or checked) private to the user first,
/// and the temporary file is made new and private after any stale one is
/// removed, so a link planted at its name is never followed.
fn write(place: &Place, bytes: &[u8]) -> Result<(), String> {
    let written = (|| {
        if let Some(folder) = &place.folder {
            store::make_private(folder)?;
        }
        store::remove(&place.temporary)?;
        store::write_new(&place.temporary, bytes)?;
        fs::rename(&place.temporary, &place.path)
    })();
    written.map_err(|error| format!("can't write {}: {error}", place.path.display()))
}

impl<L: EventLoop> Core<L> {
    /// Each turn: a save that ended is taken, and a due one starts on a
    /// worker when a place is free (else it waits for the next turn).
    pub(super) fn tend_ledger(&mut self, now: Instant) {
        let mut freed = false;
        while let Ok(result) = self.usage.done.try_recv() {
            self.finder.free_place();
            freed = true;
            self.usage.saved(result);
        }
        if freed {
            self.start_reads();
        }
        if !self.usage.wants_save(now) || !self.finder.take_place() {
            return;
        }
        let Some((place, bytes)) = self.usage.take_save(now) else {
            self.finder.free_place();
            return;
        };
        let sender = self.usage.sender.clone();
        let waker = self.ev.waker();
        let worker = std::thread::Builder::new().name("usage-save".into()).spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| write(&place, &bytes)))
                .unwrap_or_else(|_| Err("the save failed".into()));
            // A core that went has nothing to note.
            if sender.send(result).is_ok() {
                let _ = waker.wake();
            }
        });
        if let Err(failure) = worker {
            self.finder.free_place();
            self.usage.saved(Err(format!("can't start a save: {failure}")));
        }
    }

    /// The run of agent session `id`'s agent process, starting now: minted
    /// at each `SPAWNED` (`Core::agent_spawned`), so a spawn, a restart and
    /// a clear's new agent each get one.
    pub(super) fn mint_usage_run(&mut self, id: SessionId) {
        let usage = &mut self.usage;
        if let Some(acp) = self.sessions.get_mut(&id).and_then(|session| session.agent()).and_then(|agent| agent.running()) {
            acp.set_usage_run(usage.mint_run());
        }
    }

    /// Agent session `id` was adopted: its saved run moves the counter past
    /// it, and one whose saved state has none (written before the ledger,
    /// or before its first checkpoint) gets one.
    pub(super) fn adopt_usage_run(&mut self, id: SessionId) {
        let usage = &mut self.usage;
        if let Some(acp) = self.sessions.get_mut(&id).and_then(|session| session.agent()).and_then(|agent| agent.running()) {
            match acp.usage_run() {
                Some(run) => usage.note_run(run),
                None => acp.set_usage_run(usage.mint_run()),
            }
        }
    }

    /// Folds what agent session `id`'s step reported into the ledger.
    pub(super) fn fold_usage(&mut self, id: SessionId, reports: Vec<UsageReport>) {
        if reports.is_empty() {
            return;
        }
        let profile = self.sessions.get(&id).and_then(|session| session.meta.profile.clone());
        self.hold_conversations();
        self.usage.fold(id, reports, profile, epoch_seconds());
    }

    /// Tells the ledger which conversations the sessions run, before a fold
    /// that may retire the idle ones (`Ledger::hold`).
    fn hold_conversations(&mut self) {
        let held = conversations_run(self.sessions.values());
        self.usage.ledger.hold(held);
    }

    /// Agent session `id`'s conversation opened, changed or reported
    /// something (OpenSpec change `agents-billing-plan`, decision 6): the
    /// ledger takes its title, and the session is stepped with its total
    /// cost when that isn't what it holds. After the step's own events are
    /// sent, so the conversation with its total is the last one a client
    /// has. When it changed, so is each other session running the same
    /// conversation. A step this makes counts nothing and changes no title,
    /// and finds every total already sent; it is never recounted
    /// (`agent_step_answering`), so it leads to no other and puts no older
    /// title in the ledger.
    pub(super) fn recount_spent(&mut self, id: SessionId) {
        let Some((agent, conversation)) = self.sessions.get(&id).and_then(conversation_run) else {
            return;
        };
        let Some(spent) = self.usage.conversation(agent, &conversation.id, conversation.title.as_deref()) else {
            return;
        };
        if spent == conversation.details.spent {
            return;
        }
        let same = |session: &Session| {
            conversation_run(session)
                .is_some_and(|(other, run)| (other, &run.id) == (agent, &conversation.id) && run.details.spent != spent)
        };
        let stale: Vec<SessionId> = self.sessions.iter().filter(|(_, session)| same(session)).map(|(&id, _)| id).collect();
        for id in stale {
            self.agent_step(id, Input::Spent(spent.clone()));
        }
    }

    /// The answer to `QUOTA_READ` `req`: the ledger's limits with the
    /// profiles' failed reads.
    pub(super) fn quota_answer(&self, req: RequestId) -> ToClient {
        self.usage.quota_answer(req, self.readers.failed())
    }

    /// The reads of Antigravity's limits `read` names (OpenSpec change
    /// `agents-usage-antigravity`, decision 4; `readers::plans`). Each
    /// starts when the floor lets it, waiting for a child place, or joins
    /// the one running; the keys of those started or joined, which the
    /// `QUOTA_READ` waits for.
    pub(super) fn start_cli_reads(&mut self, read: &client::QuotaRead) -> BTreeSet<ReaderKey> {
        let started = read.session.and_then(|id| Some((id, started_with(self.sessions.get(&id)?)?)));
        let named = started.as_ref().map(|(id, (profile, program, env))| Named {
            id: *id,
            profile: profile.as_deref(),
            program,
            env,
        });
        let plans = readers::plans(named, &read.readers);
        let now = Instant::now();
        let mut reading = BTreeSet::new();
        for plan in plans {
            match self.readers.floor.ask(&plan.key, now, self.readers.waiting.len()) {
                Floor::Start => {
                    reading.insert(plan.key.clone());
                    self.readers.waiting.push_back(plan);
                }
                Floor::Joined => {
                    reading.insert(plan.key);
                }
                Floor::Kept => {}
                Floor::Busy => log!("a read of {}'s limits waits: too many reads wait", plan.key.profile().unwrap_or("an agent")),
            }
        }
        self.start_waiting_reads();
        reading
    }

    /// Starts the reads waiting while a child place is free for a usage
    /// reader (`process R8`; `agents-git-status` decision 2).
    pub(super) fn start_waiting_reads(&mut self) {
        while !self.readers.waiting.is_empty() && self.children.take(ChildKind::Usage) {
            let Some(plan) = self.readers.waiting.pop_front() else {
                self.children.free(ChildKind::Usage);
                return;
            };
            let env = agy::run_env(&plan.env, std::env::vars());
            let dir = platform::agent_home(&env);
            let program = plan.reader.program.clone();
            let trees = self.readers.trees.clone();
            let sender = self.readers.sender.clone();
            let waker = self.ev.waker();
            let ran = plan.clone();
            let worker = std::thread::Builder::new().name("usage-reader".into()).spawn(move || {
                let read = catch_unwind(AssertUnwindSafe(|| read_limits(&program, dir.as_deref(), &env, &trees)))
                    .unwrap_or_else(|_| AgyRead::Failed { code: None, message: Some("the read failed".into()) });
                // A core that went has nothing to note.
                if sender.send((ran, read)).is_ok() {
                    let _ = waker.wake();
                }
            });
            if let Err(failure) = worker {
                self.children.free(ChildKind::Usage);
                let read = AgyRead::Failed { code: None, message: Some(format!("can't start a read: {failure}")) };
                self.finish_cli_read(plan, read);
            }
        }
    }

    /// Each turn: the reads that ended are applied, and their places go to
    /// those waiting.
    pub(super) fn take_cli_reads(&mut self) {
        let mut ended = false;
        while let Ok((plan, read)) = self.readers.done.try_recv() {
            self.children.free(ChildKind::Usage);
            ended = true;
            self.finish_cli_read(plan, read);
        }
        if ended {
            self.start_waiting_reads();
            // A place a usage reader freed may go to a git read
            // (`agents-git-status`, decision 2).
            self.start_waiting_git_reads();
            self.settle_quota_reads(Instant::now());
        }
    }

    /// `plan`'s read ended with `read` (decision 5): where it goes is
    /// `readers::keep`'s, over the running conversations of its profile
    /// with their agents' names; a failure is kept in memory beside the
    /// last read; either is the floor's last outcome.
    fn finish_cli_read(&mut self, plan: Plan, read: AgyRead) {
        let read_for: Vec<(SessionId, Option<String>)> = self
            .sessions
            .iter()
            .filter_map(|(&id, session)| {
                let acp = session.agent_ref()?.acp()?;
                let (profile, program, env) = started_with(session)?;
                let its = names_agy(&program) && ReaderKey::of(profile.as_deref(), &program, &env) == plan.key;
                its.then(|| (id, Some(acp.usage_agent().to_owned()).filter(|agent| !agent.is_empty())))
            })
            .collect();
        let ledger_agent = plan.key.profile().and_then(|profile| self.usage.limits_agent(profile));
        let Keep { steps, agent, direct } = readers::keep(&read_for, plan.session, ledger_agent);
        let epoch = epoch_seconds();
        let reason = read.reason(&plan.reader.program);
        match read {
            AgyRead::Read(snapshot) => {
                for &id in &steps {
                    self.agent_step(id, Input::Quota(&snapshot));
                }
                if direct {
                    self.hold_conversations();
                    self.usage.fold_read(plan.key.profile().map(str::to_owned), agent.clone(), snapshot.to_value(), epoch);
                }
            }
            AgyRead::NotFound | AgyRead::Failed { .. } | AgyRead::TimedOut | AgyRead::Unreadable(_) => {}
        }
        if let Some(reason) = &reason {
            log!("a read of {}'s limits failed: {reason}", plan.key.profile().unwrap_or("an agent"));
        }
        let failure = reason.map(|reason| LimitsFailure { at: epoch, reason });
        let kept = Kept { profile: plan.key.profile().map(str::to_owned), agent, failure };
        self.readers.floor.ended(&plan.key, kept, Instant::now());
    }
}

/// The conversation each of `sessions` runs, or ran last, by its agent's
/// name and its id: `None` while one is still being adopted, whose isn't
/// known yet.
fn conversations_run<'a>(sessions: impl Iterator<Item = &'a Session>) -> Option<Vec<(&'a str, &'a str)>> {
    let mut run = Vec::new();
    for session in sessions {
        let Some(agent) = session.agent_ref() else { continue };
        agent.acp()?;
        run.extend(conversation_run(session).map(|(agent, conversation)| (agent, conversation.id.as_str())));
    }
    Some(run)
}

/// The conversation `session` runs with its agent's name, if it has one and
/// isn't still being adopted.
fn conversation_run(session: &Session) -> Option<(&str, &brindle_transcript::Conversation)> {
    let acp = session.agent_ref()?.acp()?;
    Some((acp.usage_agent(), acp.transcript().conversation()?))
}

/// The profile, program and environment `session`'s agent was last
/// started with: its spawn's or restart's, else, for a session adopted
/// from a holder, the first word of its command line and no environment.
/// None for a terminal session.
fn started_with(session: &Session) -> Option<(Option<String>, String, BTreeMap<String, String>)> {
    let agent = session.agent_ref()?;
    let profile = session.meta.profile.clone();
    match &agent.start {
        Some(start) => Some((profile, start.restart.command.clone(), start.restart.env.clone())),
        None => {
            let program = session.meta.command.split_whitespace().next()?.to_owned();
            Some((profile, program, BTreeMap::new()))
        }
    }
}

/// One read of Antigravity's limits, on a worker: `agy usage --json`, and
/// on an exit 2 `agy usage`, each through `run_bounded` (at most
/// `AGY_TIME`, `MAX_AGY_OUTPUT` of stdout and `MAX_AGY_ERRORS` of stderr),
/// in the user's home directory (`dir`), with `env` alone, each in `trees`
/// while it runs.
fn read_limits(program: &str, dir: Option<&Path>, env: &BTreeMap<String, String>, trees: &Trees) -> AgyRead {
    let run = |args: &[&str]| platform::run_bounded(program, args, dir, env, agy::AGY_TIME, agy::MAX_AGY_OUTPUT, trees);
    let json = run(&agy::JSON_ARGS);
    let text = agy::wants_text(&json).then(|| run(&agy::TEXT_ARGS));
    agy::outcome(json, text, epoch_seconds())
}

// `run_bounded` reads at most this much of stderr.
const _: () = assert!(platform::RUN_ERRORS == agy::MAX_AGY_ERRORS);

/// What the floor keeps of a profile's last read: whose limits, under
/// which agent name, and its failure, none for a read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Kept {
    profile: Option<String>,
    agent: String,
    failure: Option<LimitsFailure>,
}

/// The reads of agents' limits by their own CLIs (OpenSpec change
/// `agents-usage-antigravity`): the floor and last outcomes, the reads
/// waiting for a child place (at most `MAX_WAITING_READS`), the trees of
/// the programs running, and the channel the workers answer on. Memory
/// only.
pub(super) struct Readers {
    floor: ReaderFloor<Kept>,
    waiting: VecDeque<Plan>,
    trees: Trees,
    sender: Sender<(Plan, AgyRead)>,
    done: Receiver<(Plan, AgyRead)>,
}

impl Default for Readers {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self { floor: ReaderFloor::default(), waiting: VecDeque::new(), trees: Trees::default(), sender, done }
    }
}

impl Readers {
    /// Whether `key`'s read runs or waits for a place.
    pub(super) fn running(&self, key: &ReaderKey) -> bool {
        self.floor.running(key)
    }

    /// The core exits (decision 8, `process R16`): every program a read
    /// runs now is killed with its tree, and one started after this as it
    /// starts. The reads are dropped with the core, unanswered.
    pub(super) fn end(&self) {
        self.trees.close();
    }

    /// The profiles whose last read failed.
    fn failed(&self) -> Vec<Failed> {
        self.floor
            .lasts()
            .filter_map(|(_, kept)| {
                kept.failure.clone().map(|failure| Failed { profile: kept.profile.clone(), agent: kept.agent.clone(), failure })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;

    use super::*;
    use crate::test_support::TempDir;
    use crate::usage::{
        ConversationRef, Counted, Currency, Figures, FiguresReport, Kind, LimitSource, LimitsReport, Nano, Origin, PlanReport,
        Scope,
    };

    #[test]
    fn a_save_starts_at_most_once_a_second_and_only_after_a_change() {
        let t0 = Instant::now();
        let mut schedule = Schedule::default();
        assert!(!schedule.due(t0), "nothing changed");
        schedule.change();
        assert!(schedule.due(t0), "the first save goes at once");
        schedule.started(t0);
        assert!(!schedule.due(t0), "one at a time");
        schedule.change();
        assert!(!schedule.due(t0 + SAVE_EVERY), "the first is still running");
        schedule.ended(true);
        assert!(schedule.behind(), "a change came after the save began");
        assert!(!schedule.due(t0 + SAVE_EVERY / 2), "within the second");
        assert!(schedule.due(t0 + SAVE_EVERY), "a second after the last began");
        schedule.started(t0 + SAVE_EVERY);
        schedule.ended(true);
        assert!(!schedule.behind() && !schedule.due(t0 + 5 * SAVE_EVERY), "saved, nothing new");
        // A failed save waits for the next change, and the file still lags.
        schedule.change();
        schedule.started(t0 + 5 * SAVE_EVERY);
        schedule.ended(false);
        assert!(schedule.behind());
        assert!(!schedule.due(t0 + 9 * SAVE_EVERY));
        schedule.change();
        assert!(schedule.due(t0 + 9 * SAVE_EVERY));
    }

    fn turn(session: &str) -> UsageReport {
        UsageReport::Figures(FiguresReport {
            conversation: ConversationRef { agent: "Fake Agent".into(), title: None, session: session.into() },
            profile: None,
            origin: Origin::New,
            model: Some("m".into()),
            scope: Scope::Whole,
            kind: Kind::Turn,
            reported: Counted::Counts(Box::new(Figures { input: Some(5), turns: Some(1), ..Figures::default() })),
        })
    }

    /// `USAGE` `req` since a day, or for all time.
    fn asked(req: RequestId, since: Option<u32>) -> client::Usage {
        client::Usage { req, since, ..client::Usage::default() }
    }

    fn ledger_in(temp: &TempDir) -> Option<PathBuf> {
        file::ledger_path(temp.path(), true, None)
    }

    /// The run counter goes on in the file, and a noted run is never
    /// minted again.
    #[test]
    fn runs_go_on_from_the_saved_counter() {
        let temp = TempDir::new("usage-runs");
        let mut usage = Usage::open(temp.path(), ledger_in(&temp), 1);
        assert_eq!(usage.mint_run(), RunId(0));
        usage.note_run(RunId(4));
        assert_eq!(usage.mint_run(), RunId(5));
        // Minting alone saves nothing; the counter goes with a report.
        assert!(!usage.schedule.behind());
        usage.save_now();
        assert!(!ledger_in(&temp).is_some_and(|path| path.exists()));
        usage.fold(1, vec![turn("s1")], None, 1);
        usage.save_now();
        let mut again = Usage::open(temp.path(), ledger_in(&temp), 2);
        assert_eq!(again.mint_run(), RunId(6));
    }

    /// Reports are named with the session's profile and the time; the
    /// ledger answers `USAGE` with them, and a saved one is read back.
    #[test]
    fn a_folded_report_is_answered_and_saved() {
        let temp = TempDir::new("usage-fold");
        let mut usage = Usage::open(temp.path(), ledger_in(&temp), 1);
        assert!(usage.keeps());
        let limits = UsageReport::Limits(LimitsReport {
            profile: None,
            agent: "Fake Agent".into(),
            source: LimitSource::Claude,
            value: json!({"status": "allowed"}),
            reported_at: 0,
        });
        // 2026-12-13, mid-day.
        let epoch = 1_797_120_000 + 43_200;
        usage.fold(3, vec![turn("s1"), limits], Some("work".into()), epoch);
        let ToClient::UsageLedger(answer) = usage.answer(&asked(9, Some(20_800))) else {
            panic!("a ledger");
        };
        assert_eq!((answer.req, answer.conversations, answer.rows.len()), (9, 1, 1));
        assert_eq!((answer.rows[0].profile.as_deref(), answer.rows[0].figures.input), (Some("work"), Some(5)));
        assert_eq!((answer.limits[0].profile.as_deref(), answer.limits[0].reported_at), (Some("work"), epoch));
        let ToClient::UsageLedger(later) = usage.answer(&asked(9, Some(20_801))) else {
            panic!("a ledger");
        };
        assert!(later.rows.is_empty(), "the day after: nothing");
        usage.save_now();
        let again = Usage::open(temp.path(), ledger_in(&temp), 2);
        let ToClient::UsageLedger(read) = again.answer(&asked(1, None)) else {
            panic!("a ledger");
        };
        assert_eq!(read.rows, answer.rows);
        assert_eq!((read.kept_aside, read.unsaved), (None, None));
    }

    /// OpenSpec change `agents-billing-plan`, decisions 5 to 7: a plan is
    /// named and timed as limits are; a `USAGE` with `until` and
    /// `conversations` is answered with both; and a conversation's title
    /// and total are the session's to ask, saved with the ledger, and none
    /// on a host with no ledger.
    #[test]
    fn plans_conversations_and_totals_are_answered_and_saved() {
        let temp = TempDir::new("usage-billing");
        let mut usage = Usage::open(temp.path(), ledger_in(&temp), 1);
        let epoch = 1_797_120_000 + 43_200;
        let plan = UsageReport::Plan(PlanReport {
            profile: None,
            agent: "Fake Agent".into(),
            billing: brindle_transcript::Billing::Billed,
            label: Some("API key".into()),
            plan: None,
            reported_at: 0,
        });
        let UsageReport::Figures(turned) = turn("s1") else { unreachable!() };
        let cost = UsageReport::Figures(FiguresReport {
            kind: Kind::RunTotal(RunId(0)),
            reported: Counted::Cost {
                currency: Currency::new("USD").expect("a currency"),
                nano: Nano::new(250_000_000),
                billing: brindle_transcript::Billing::Billed,
            },
            ..turned
        });
        usage.fold(3, vec![turn("s1"), cost, plan], Some("work".into()), epoch);
        let spent = usage.conversation("Fake Agent", "s1", Some("Fix the parser")).expect("a ledger");
        assert_eq!(spent.iter().map(|cost| (cost.currency.as_str(), cost.nano.get())).collect::<Vec<_>>(), [("USD", 250_000_000)]);
        usage.save_now();
        let again = Usage::open(temp.path(), ledger_in(&temp), 2);
        let ask = |since, until| {
            let asked = client::Usage { req: 5, since: Some(since), until: Some(until), conversations: true };
            let ToClient::UsageLedger(answer) = again.answer(&asked) else { panic!("a ledger") };
            answer
        };
        let answer = ask(20_788, 20_800);
        let listed = answer.listed.expect("asked for");
        assert_eq!((listed.len(), listed[0].title.as_deref(), listed[0].last_day), (1, Some("Fix the parser"), 20_800));
        assert_eq!(answer.rows[0].figures.billed["USD"], 250_000_000);
        assert_eq!((answer.plans[0].profile.as_deref(), answer.plans[0].reported_at), (Some("work"), epoch));
        assert_eq!(answer.plans[0].billing, client::UsageBilling::Billed);
        let before = ask(20_758, 20_787);
        assert_eq!((before.listed, before.rows.len()), (Some(Vec::new()), 0));
        // Not asked for: not there.
        let ToClient::UsageLedger(plain) = again.answer(&asked(6, None)) else { panic!("a ledger") };
        assert_eq!(plain.listed, None);
        let mut none = Usage::open(temp.path(), None, 1);
        assert_eq!(none.conversation("Fake Agent", "s1", None), None);
    }

    /// Currency codes made up without end stay within what a conversation
    /// may hold, the first ones kept.
    #[test]
    fn a_total_in_more_currencies_than_its_bound_is_cut() {
        let temp = TempDir::new("usage-spent");
        let mut usage = Usage::open(temp.path(), ledger_in(&temp), 1);
        let costs = (0..2 * MAX_SPENT).map(|n| {
            let UsageReport::Figures(turned) = turn("s1") else { unreachable!() };
            let currency = Currency::new(&format!("X{n:02}")).expect("a currency");
            UsageReport::Figures(FiguresReport {
                kind: Kind::RunTotal(RunId(0)),
                reported: Counted::Cost { currency, nano: Nano::new(1), billing: brindle_transcript::Billing::Unknown },
                ..turned
            })
        });
        usage.fold(3, costs.collect(), None, 1);
        let spent = usage.conversation("Fake Agent", "s1", None).expect("a ledger");
        assert_eq!((spent.len(), spent[0].currency.as_str()), (MAX_SPENT, "X00"));
        assert!(usage.cut_spent_said);
    }

    /// The ledger is told every session's conversation, and none of them
    /// while one is still being adopted.
    #[test]
    fn the_conversations_run_are_known_once_each_session_is_adopted() {
        use brindle_remote_protocol::holder::{HeldSession, SessionMeta, SpawnMode};

        use crate::acp::reduce::AgentSession;
        use crate::server::core::agents::Agent;

        let session =|id, agent: Agent| {
            let held = HeldSession {
                session: id,
                pid: 42,
                cols: 0,
                rows: 0,
                exit: None,
                meta: SessionMeta::default().to_value(),
                truncated: false,
                mode: SpawnMode::Pipes,
            };
            let (mut session, _) = Session::adopted(7, held, Instant::now()).expect("adopted");
            *session.agent().expect("an agent session") = agent;
            session
        };
        // One with no conversation yet has nothing the ledger counts.
        let new = session(1, Agent::new("/w".into(), Vec::new()));
        let mut ready = Agent::new("/w".into(), Vec::new());
        *ready.running().expect("not adopted") = AgentSession::ready_for_test();
        let ready = session(2, ready);
        assert_eq!(conversations_run([&new, &ready].into_iter()), Some(vec![("fake", "s1")]));
        let adopting = session(3, Agent::adopting());
        assert_eq!(conversations_run([&new, &ready, &adopting].into_iter()), None);
    }

    /// Spec "Idle for months", at the core: a conversation a session runs
    /// isn't retired by the fold of a report for it, so its total, folded
    /// again after 100 idle days, counts only the gain. It fails when the
    /// core stops telling the ledger which conversations its sessions run
    /// (`Core::hold_conversations`), which the ledger's own tests and
    /// `conversations_run`'s can't see.
    #[test]
    fn a_core_holds_the_conversations_its_sessions_run_through_a_fold() {
        use brindle_remote_protocol::holder::{HeldSession, SessionMeta, SpawnMode};

        use crate::acp::reduce::AgentSession;
        use crate::server::core::agents::Agent;
        use crate::server::core::{Claim, Paths, claim};
        use crate::server::event_loop::Loop;
        use crate::server::platform::listen::Identity;

        let temp = TempDir::new("usage-held");
        let paths = Paths::new(temp.path()).expect("the paths");
        let Claim::Core(lock) = claim(&paths).expect("the lock") else {
            panic!("another core holds the lock");
        };
        let ev = Loop::new().expect("the loop");
        let usage = Usage::open(temp.path(), ledger_in(&temp), 0);
        let mut core = Core::new(ev, temp.path().to_owned(), paths, lock, "test".into(), Identity::own(), usage).expect("the core");
        let held = HeldSession {
            session: 1,
            pid: 42,
            cols: 0,
            rows: 0,
            exit: None,
            meta: SessionMeta::default().to_value(),
            truncated: false,
            mode: SpawnMode::Pipes,
        };
        let (mut session, _) = Session::adopted(7, held, Instant::now()).expect("adopted");
        let mut agent = Agent::new("/w".into(), Vec::new());
        *agent.running().expect("not adopted") = AgentSession::ready_for_test();
        *session.agent().expect("an agent session") = agent;
        core.sessions.insert(1, session);
        assert_eq!(conversations_run(core.sessions.values()), Some(vec![("fake", "s1")]));

        let total = |nano| {
            let UsageReport::Figures(turned) = turn("s1") else { unreachable!() };
            UsageReport::Figures(FiguresReport {
                conversation: ConversationRef { agent: "fake".into(), ..turned.conversation.clone() },
                kind: Kind::RunTotal(RunId(0)),
                reported: Counted::Cost {
                    currency: Currency::new("USD").expect("a currency"),
                    nano: Nano::new(nano),
                    billing: brindle_transcript::Billing::Billed,
                },
                ..turned
            })
        };
        let today = epoch_seconds();
        core.usage.fold(1, vec![total(1_000_000_000)], None, today - 100 * 86_400);
        // Another conversation's report is the first fold of the day, which
        // retires the idle ones; the next of `s1`'s is the one a retired
        // conversation would count whole.
        core.fold_usage(1, vec![turn("other")]);
        core.fold_usage(1, vec![total(1_500_000_000)]);
        let ask = |since| {
            let ToClient::UsageLedger(answer) = core.usage.answer(&asked(1, since)) else { panic!("a ledger") };
            answer.rows.iter().filter_map(|row| row.figures.billed.get("USD")).sum::<u64>()
        };
        assert_eq!(ask(None), 1_500_000_000, "the first dollar isn't counted again");
        assert_eq!(ask(Some(Day::of(today).number() - 1)), 500_000_000, "only the gain is today's");
    }

    /// Spec "An unreadable ledger": kept aside under another name, a new
    /// ledger starts, and each reply names it.
    #[test]
    fn an_unreadable_ledger_is_kept_aside() {
        let temp = TempDir::new("usage-unreadable");
        let path = ledger_in(&temp).expect("a path");
        fs::write(&path, b"not a ledger").expect("written");
        let mut usage = Usage::open(temp.path(), Some(path.clone()), 42);
        let aside = file::kept_aside_name(temp.path(), 42);
        assert_eq!(fs::read(path.with_file_name(&aside)).expect("kept"), b"not a ledger");
        assert!(!path.exists(), "a new ledger starts");
        let ToClient::UsageLedger(answer) = usage.answer(&asked(1, None)) else {
            panic!("a ledger");
        };
        assert_eq!(answer.kept_aside.as_deref(), Some(aside.as_str()));
        // Saving writes the new ledger; the one kept aside stays.
        usage.fold(1, vec![turn("s1")], None, 1);
        usage.save_now();
        assert!(path.exists());
        assert_eq!(fs::read(path.with_file_name(&aside)).expect("kept"), b"not a ledger");
        // Of a format this build doesn't know: kept aside too.
        fs::write(&path, br#"{"format": 99}"#).expect("written");
        let usage = Usage::open(temp.path(), Some(path.clone()), 43);
        assert!(usage.kept_aside.is_some());
    }

    /// A folder in the ledger's place can't be read: kept aside as well.
    #[test]
    fn a_folder_in_the_ledgers_place_is_kept_aside() {
        let temp = TempDir::new("usage-folder");
        let path = ledger_in(&temp).expect("a path");
        fs::create_dir(&path).expect("a folder");
        let usage = Usage::open(temp.path(), Some(path.clone()), 7);
        assert!(usage.kept_aside.is_some());
        assert!(path.with_file_name(file::kept_aside_name(temp.path(), 7)).is_dir());
    }

    /// No folder: no ledger, `USAGE` refused with why, nothing saved.
    #[test]
    fn a_host_with_no_folder_keeps_no_ledger() {
        let temp = TempDir::new("usage-none");
        let mut usage = Usage::open(temp.path(), None, 1);
        assert!(!usage.keeps());
        let ToClient::Error(refusal) = usage.answer(&asked(4, None)) else {
            panic!("an error");
        };
        assert_eq!(refusal.req, Some(4));
        assert!(refusal.message.contains("keeps no usage ledger"), "{}", refusal.message);
        usage.fold(1, vec![turn("s1")], None, 1);
        usage.save_now();
        assert!(fs::read_dir(temp.path()).expect("listed").next().is_none(), "nothing written");
    }

    /// A save that fails says why in each reply until one succeeds.
    #[test]
    fn a_failed_save_is_said_until_one_succeeds() {
        let temp = TempDir::new("usage-save");
        let state = temp.path().join("state").join("brindle");
        let path = file::ledger_path(temp.path(), false, Some(&state));
        let mut usage = Usage::open(temp.path(), path.clone(), 1);
        usage.fold(1, vec![turn("s1")], None, 1);
        let Some((place, bytes)) = usage.take_save(Instant::now()) else {
            panic!("a save is due");
        };
        // The temporary file's name taken by a folder: the write fails.
        store::make_private(&state).expect("made");
        fs::create_dir(&place.temporary).expect("in the way");
        usage.saved(write(&place, &bytes));
        let ToClient::UsageLedger(answer) = usage.answer(&asked(1, None)) else {
            panic!("a ledger");
        };
        assert!(answer.unsaved.is_some());
        fs::remove_dir(&place.temporary).expect("cleared");
        usage.save_now();
        assert!(path.is_some_and(|path| path.is_file()), "saved at the exit");
    }

    /// The ledger holds conversation titles, session ids, and profile
    /// names: its state folder is made 0700 and the file is 0600, and a
    /// link planted at the temporary file's name is removed, not followed.
    #[cfg(unix)]
    #[test]
    fn the_saved_ledger_and_its_folder_are_private_and_a_planted_link_is_not_followed() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = TempDir::new("usage-private");
        let state = temp.path().join("state").join("brindle");
        let path = file::ledger_path(temp.path(), false, Some(&state)).expect("a place");
        let mut usage = Usage::open(temp.path(), Some(path.clone()), 1);
        usage.fold(1, vec![turn("s1")], None, 1);
        let Some((place, bytes)) = usage.take_save(Instant::now()) else {
            panic!("a save is due");
        };
        fs::create_dir_all(&state).expect("made");
        fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).expect("private");
        let target = temp.path().join("target");
        fs::write(&target, b"theirs").expect("written");
        symlink(&target, &place.temporary).expect("planted");
        usage.saved(write(&place, &bytes));
        let ToClient::UsageLedger(answer) = usage.answer(&asked(1, None)) else {
            panic!("a ledger");
        };
        assert_eq!(answer.unsaved, None);
        assert_eq!(fs::read(&target).expect("read"), b"theirs", "the link isn't followed");
        assert!(fs::symlink_metadata(&path).expect("saved").is_file());
        assert_eq!(fs::metadata(&path).expect("saved").permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&state).expect("made").permissions().mode() & 0o777, 0o700);

        // A missing folder is made 0700, the file 0600.
        fs::remove_dir_all(temp.path().join("state")).expect("cleared");
        usage.fold(1, vec![turn("s2")], None, 2);
        usage.save_now();
        assert_eq!(fs::metadata(&path).expect("saved").permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&state).expect("made").permissions().mode() & 0o777, 0o700);

        // A state folder others can enter isn't written into.
        fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).expect("opened");
        let refused = write(&place, &bytes).expect_err("refused");
        assert!(refused.contains("0700"), "{refused}");
    }
}
