//! When a profile's limits may be read again (OpenSpec change
//! `agents-usage-antigravity`, design decision 4): the core's floor over
//! `agy usage`, so a host runs at most one read per profile per
//! [`READ_FLOOR`] whatever its clients ask.
//!
//! Pure (`fcis R1`, `R2`): `now` comes in. A read started or ended less
//! than [`READ_FLOOR`] ago isn't run again, and the request is answered
//! with the last outcome kept here; a request while a read runs joins it.
//! A failure is floored as a read is. Memory only: a core restart forgets
//! the floors and the failures (the reads themselves are in the ledger).
//!
//! Also what a `QUOTA_READ` reads ([`plans`]) and where a read goes once it
//! ends ([`keep`], decision 5), so the core's shell only gathers and
//! applies.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{LimitsFailure, MAX_QUOTA_READERS, QuotaReader, UsageLimits};
use brindle_remote_protocol::serde_json;

use super::LimitSource;
use super::agy::{AgyReader, reader_of};

/// The shortest time between two reads of one profile's limits.
pub const READ_FLOOR: Duration = Duration::from_secs(60);

/// The most profiles whose floor and last outcome are kept; past it, the
/// one whose read ended longest ago goes.
pub const MAX_READERS_KEPT: usize = 64;

/// The most reads that wait for a child place: past it a request starts
/// none and is answered with what is kept, so a client naming ever new
/// profiles can't queue reads without end.
pub const MAX_WAITING_READS: usize = 16;

/// The agent name a read is kept under when no conversation and no earlier
/// read named one (decision 5).
pub const UNNAMED_AGENT: &str = "agy";

/// A read of a profile's limits to run: whose ([`ReaderKey`]), the program
/// and the environment it runs with, and the session whose ask named it,
/// if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub key: ReaderKey,
    pub reader: AgyReader,
    pub env: BTreeMap<String, String>,
    pub session: Option<SessionId>,
}

/// The session a `QUOTA_READ` names, as the core knows it: its id, its
/// profile, and the program and environment its agent was last started
/// with (none known for a session adopted after a core restart).
#[derive(Debug, Clone, Copy)]
pub struct Named<'a> {
    pub id: SessionId,
    pub profile: Option<&'a str>,
    pub program: &'a str,
    pub env: &'a BTreeMap<String, String>,
}

/// The reads a `QUOTA_READ` names (decision 4), each key once: its
/// `readers` (the first [`MAX_QUOTA_READERS`], each one [`reader_of`]
/// takes), and its `session`'s when that agent runs `agy`. A reader with the
/// session's key is that session's read, run with the reader's program and
/// environment: the profile as the client has it, which a session adopted
/// after a core restart no longer carries (`process R2`).
pub fn plans(session: Option<Named>, readers: &[QuotaReader]) -> Vec<Plan> {
    let mut plans: Vec<Plan> = Vec::new();
    for named in readers.iter().take(MAX_QUOTA_READERS) {
        let Some(reader) = reader_of(&named.program) else { continue };
        let profile = Some(named.profile.as_str()).filter(|profile| !profile.is_empty());
        let key = ReaderKey::of(profile, &named.program, &named.env);
        if plans.iter().all(|plan| plan.key != key) {
            plans.push(Plan { key, reader, env: named.env.clone(), session: None });
        }
    }
    if let Some(named) = session
        && let Some(reader) = reader_of(named.program)
    {
        let key = ReaderKey::of(named.profile, named.program, named.env);
        match plans.iter_mut().find(|plan| plan.key == key) {
            Some(plan) => plan.session = Some(named.id),
            None => plans.push(Plan { key, reader, env: named.env.clone(), session: Some(named.id) }),
        }
    }
    plans
}

/// Where an ended read goes (decision 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keep {
    /// The running conversations it is set on (each stepped with it).
    pub steps: Vec<SessionId>,
    /// The agent name the ledger keeps it, and a failure, under.
    pub agent: String,
    /// It goes into the ledger directly: no conversation stepped with it
    /// reports it under its agent's name.
    pub direct: bool,
}

/// Where a read goes: on every running conversation it is for (`read_for`,
/// each with its agent's `initialize` name, none before it answered), and
/// into the ledger under the name of the session that asked (`asked`)
/// while it is one of them, else of another of them, else the name the
/// ledger last kept the profile's limits under (`ledger_agent`), else
/// [`UNNAMED_AGENT`]. Directly when no conversation named it, since then
/// no step reports it; a session that asked but no longer runs the profile
/// (restarted with another) names nothing, and the read still goes in.
pub fn keep(read_for: &[(SessionId, Option<String>)], asked: Option<SessionId>, ledger_agent: Option<String>) -> Keep {
    let named = read_for
        .iter()
        .find(|(id, name)| Some(*id) == asked && name.is_some())
        .or_else(|| read_for.iter().find(|(_, name)| name.is_some()))
        .and_then(|(_, name)| name.clone());
    let direct = named.is_none();
    Keep {
        steps: read_for.iter().map(|(id, _)| *id).collect(),
        agent: named.or(ledger_agent).unwrap_or_else(|| UNNAMED_AGENT.to_owned()),
        direct,
    }
}

/// Whose limits a read reads: a profile by its name, or a session's agent
/// started with no profile, by its program and environment.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReaderKey {
    Profile(String),
    Unnamed(u64),
}

impl ReaderKey {
    /// The key of a read of `profile`'s limits, or, with none, of the
    /// agent started with `program` and `env`.
    pub fn of(profile: Option<&str>, program: &str, env: &BTreeMap<String, String>) -> ReaderKey {
        match profile {
            Some(profile) => ReaderKey::Profile(profile.to_owned()),
            None => {
                let mut hasher = DefaultHasher::new();
                (program, env).hash(&mut hasher);
                ReaderKey::Unnamed(hasher.finish())
            }
        }
    }

    /// The profile it names, if any.
    pub fn profile(&self) -> Option<&str> {
        match self {
            ReaderKey::Profile(profile) => Some(profile),
            ReaderKey::Unnamed(_) => None,
        }
    }
}

/// What a request for a profile's limits does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Floor {
    /// Run a read: none ran or ended in the last [`READ_FLOOR`]. The read
    /// counts as running from now.
    Start,
    /// A read runs: wait for it.
    Joined,
    /// One started or ended inside the floor: answer with its outcome.
    Kept,
    /// None runs, but [`MAX_WAITING_READS`] wait for a place: none starts,
    /// and the request is answered with what is kept.
    Busy,
}

/// A profile's floor: whether a read runs, when the last started or
/// ended, and its outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry<O> {
    running: bool,
    since: Instant,
    last: Option<O>,
}

/// Every profile's floor, with the last outcome of its read (`O`, the
/// core's summary of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderFloor<O> {
    entries: BTreeMap<ReaderKey, Entry<O>>,
}

impl<O> Default for ReaderFloor<O> {
    fn default() -> Self {
        Self { entries: BTreeMap::new() }
    }
}

impl<O> ReaderFloor<O> {
    /// A request for `key`'s limits at `now`, `waiting` reads waiting for a
    /// place.
    pub fn ask(&mut self, key: &ReaderKey, now: Instant, waiting: usize) -> Floor {
        match self.entries.get_mut(key) {
            Some(entry) if entry.running => Floor::Joined,
            Some(entry) if now.saturating_duration_since(entry.since) < READ_FLOOR => Floor::Kept,
            _ if waiting >= MAX_WAITING_READS => Floor::Busy,
            Some(entry) => {
                entry.running = true;
                entry.since = now;
                Floor::Start
            }
            None => {
                self.entries.insert(key.clone(), Entry { running: true, since: now, last: None });
                self.keep_bound(key);
                Floor::Start
            }
        }
    }

    /// `key`'s read ended at `now` with `outcome`, a failure as a read.
    pub fn ended(&mut self, key: &ReaderKey, outcome: O, now: Instant) {
        let entry = self.entries.entry(key.clone()).or_insert(Entry { running: false, since: now, last: None });
        entry.running = false;
        entry.since = now;
        entry.last = Some(outcome);
        self.keep_bound(key);
    }

    /// Whether `key`'s read runs.
    pub fn running(&self, key: &ReaderKey) -> bool {
        self.entries.get(key).is_some_and(|entry| entry.running)
    }

    /// The last outcome of `key`'s read.
    #[cfg(test)]
    pub fn last(&self, key: &ReaderKey) -> Option<&O> {
        self.entries.get(key).and_then(|entry| entry.last.as_ref())
    }

    /// Every last outcome kept, by key.
    pub fn lasts(&self) -> impl Iterator<Item = (&ReaderKey, &O)> {
        self.entries.iter().filter_map(|(key, entry)| entry.last.as_ref().map(|last| (key, last)))
    }

    /// Past [`MAX_READERS_KEPT`], the entries that don't run, `key` aside,
    /// go oldest first.
    fn keep_bound(&mut self, key: &ReaderKey) {
        while self.entries.len() > MAX_READERS_KEPT {
            let oldest = self
                .entries
                .iter()
                .filter(|(other, entry)| *other != key && !entry.running)
                .min_by_key(|(_, entry)| entry.since)
                .map(|(other, _)| other.clone());
            match oldest {
                Some(oldest) => self.entries.remove(&oldest),
                None => break,
            };
        }
    }
}

/// A profile's last failed read, as `QUOTA` carries it (decision 5): whose
/// limits (the profile, and the agent name the ledger keys them by) and
/// the failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub profile: Option<String>,
    pub agent: String,
    pub failure: LimitsFailure,
}

/// The limits `QUOTA` answers with: the ledger's (`limits`) with each
/// failure set on its profile's quota entry, or, when no read of it was
/// ever kept, as an entry of its own with no value.
pub fn with_failures(mut limits: Vec<UsageLimits>, failed: impl IntoIterator<Item = Failed>) -> Vec<UsageLimits> {
    for Failed { profile, agent, failure } in failed {
        let quota = LimitSource::Quota.key();
        match limits.iter_mut().find(|limits| limits.profile == profile && limits.agent == agent && limits.source == quota) {
            Some(kept) => kept.failed = Some(failure),
            None => limits.push(UsageLimits {
                profile,
                agent,
                source: quota.to_owned(),
                reported_at: failure.at,
                value: serde_json::Value::Null,
                failed: Some(failure),
            }),
        }
    }
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agy() -> ReaderKey {
        ReaderKey::Profile("Antigravity".into())
    }

    #[test]
    fn a_second_request_inside_the_floor_is_answered_from_the_last_read() {
        let t0 = Instant::now();
        let mut floor = ReaderFloor::default();
        assert_eq!(floor.ask(&agy(), t0, 0),Floor::Start);
        floor.ended(&agy(), "read", t0 + Duration::from_secs(2));
        // 20 s after it ended: the kept read, nothing run.
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(22), 0), Floor::Kept);
        assert_eq!(floor.last(&agy()), Some(&"read"));
        // A minute after it ended: run again.
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(62), 0), Floor::Start);
        assert!(floor.running(&agy()));
        // Another profile has its own floor.
        let other = ReaderKey::Profile("Antigravity (work)".into());
        assert_eq!(floor.ask(&other, t0 + Duration::from_secs(62), 0), Floor::Start);
    }

    #[test]
    fn a_request_during_a_read_joins_it() {
        let t0 = Instant::now();
        let mut floor = ReaderFloor::default();
        assert_eq!(floor.ask(&agy(), t0, 0),Floor::Start);
        // However long it runs, a request joins it.
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(1), 0), Floor::Joined);
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(90), 0), Floor::Joined);
        floor.ended(&agy(), "read", t0 + Duration::from_secs(91));
        assert!(!floor.running(&agy()));
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(92), 0), Floor::Kept);
    }

    #[test]
    fn a_failure_is_floored_as_a_read_is() {
        let t0 = Instant::now();
        let mut floor: ReaderFloor<Result<(), String>> = ReaderFloor::default();
        assert_eq!(floor.ask(&agy(), t0, 0),Floor::Start);
        floor.ended(&agy(), Err("offline".into()), t0);
        assert_eq!(floor.ask(&agy(), t0 + READ_FLOOR - Duration::from_millis(1), 0), Floor::Kept);
        assert_eq!(floor.last(&agy()), Some(&Err("offline".into())));
        assert_eq!(floor.ask(&agy(), t0 + READ_FLOOR, 0), Floor::Start);
        // The last outcome stays while the next read runs.
        assert_eq!(floor.last(&agy()), Some(&Err("offline".into())));
        floor.ended(&agy(), Ok(()), t0 + READ_FLOOR);
        assert_eq!(floor.lasts().collect::<Vec<_>>(), vec![(&agy(), &Ok(()))]);
    }

    #[test]
    fn a_profileless_session_is_keyed_by_its_program_and_environment() {
        let env = BTreeMap::from([("HOME".to_string(), "/home/a".to_string())]);
        let one = ReaderKey::of(None, "agy", &env);
        assert_eq!(one, ReaderKey::of(None, "agy", &env));
        assert_ne!(one, ReaderKey::of(None, "agy", &BTreeMap::new()));
        assert_eq!(one.profile(), None);
        assert_eq!(ReaderKey::of(Some("Antigravity"), "agy", &env), agy());
        assert_eq!(agy().profile(), Some("Antigravity"));
    }

    #[test]
    fn the_floors_kept_are_bounded_oldest_ended_first() {
        let t0 = Instant::now();
        let mut floor = ReaderFloor::default();
        for n in 0..MAX_READERS_KEPT as u64 {
            let key = ReaderKey::Profile(format!("p{n}"));
            floor.ask(&key, t0, 0);
            floor.ended(&key, n, t0 + Duration::from_secs(n));
        }
        let newest = ReaderKey::Profile("new".into());
        assert_eq!(floor.ask(&newest, t0 + Duration::from_secs(1_000), 0), Floor::Start);
        assert_eq!(floor.last(&ReaderKey::Profile("p0".into())), None, "the oldest went");
        assert_eq!(floor.last(&ReaderKey::Profile("p1".into())), Some(&1));
        assert!(floor.running(&newest));
    }

    #[test]
    fn a_failure_goes_beside_its_kept_read_or_alone() {
        let kept = UsageLimits {
            profile: Some("Antigravity".into()),
            agent: "Antigravity ACP Server".into(),
            source: "quota".into(),
            reported_at: 5,
            value: serde_json::json!({"pools": []}),
            failed: None,
        };
        let failure = LimitsFailure { at: 9, reason: "offline".into() };
        let failed = |profile: &str, agent: &str| Failed {
            profile: Some(profile.into()),
            agent: agent.into(),
            failure: failure.clone(),
        };
        let merged = with_failures(
            vec![kept.clone()],
            [failed("Antigravity", "Antigravity ACP Server"), failed("Antigravity work", "agy")],
        );
        assert_eq!(merged[0], UsageLimits { failed: Some(failure.clone()), ..kept });
        assert_eq!(
            merged[1],
            UsageLimits {
                profile: Some("Antigravity work".into()),
                agent: "agy".into(),
                source: "quota".into(),
                reported_at: 9,
                value: serde_json::Value::Null,
                failed: Some(failure),
            }
        );
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn past_the_waiting_bound_a_new_read_starts_none_but_joins_and_kept_reads_answer() {
        let t0 = Instant::now();
        let mut floor = ReaderFloor::default();
        assert_eq!(floor.ask(&agy(), t0, 0), Floor::Start);
        let other = ReaderKey::Profile("other".into());
        assert_eq!(floor.ask(&other, t0, MAX_WAITING_READS), Floor::Busy);
        assert!(!floor.running(&other), "nothing started for it");
        assert_eq!(floor.ask(&other, t0, MAX_WAITING_READS - 1), Floor::Start, "room again");
        // A running read is joined, and one inside the floor answered,
        // whatever waits.
        assert_eq!(floor.ask(&agy(), t0, MAX_WAITING_READS), Floor::Joined);
        floor.ended(&agy(), "read", t0);
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(1), MAX_WAITING_READS), Floor::Kept);
        assert_eq!(floor.ask(&agy(), t0 + READ_FLOOR, MAX_WAITING_READS), Floor::Busy);
    }

    fn env(path: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("PATH".to_string(), path.to_string())])
    }

    fn reader(profile: &str, program: &str, path: &str) -> QuotaReader {
        QuotaReader { profile: profile.into(), program: program.into(), env: env(path) }
    }

    #[test]
    fn a_read_names_its_agy_readers_once_and_its_sessions_agy() {
        let readers = [
            reader("Antigravity", "agy", "/a"),
            reader("Antigravity", "agy", "/again"),
            reader("Codex", "codex-acp", "/c"),
            reader("", "/opt/agy", "/b"),
        ];
        let plans = plans(None, &readers);
        let keys: Vec<&ReaderKey> = plans.iter().map(|plan| &plan.key).collect();
        assert_eq!(keys, [&agy(), &ReaderKey::of(None, "/opt/agy", &env("/b"))], "each agy once, the first's");
        assert_eq!(plans[0].env, env("/a"));
        assert_eq!(plans[1].reader.program, "/opt/agy");
        assert!(plans.iter().all(|plan| plan.session.is_none()));
        // Past the bound, the rest are left out.
        let many: Vec<QuotaReader> = (0..MAX_QUOTA_READERS + 3).map(|n| reader(&format!("p{n}"), "agy", "/a")).collect();
        assert_eq!(super::plans(None, &many).len(), MAX_QUOTA_READERS);
        // A session's agent that isn't agy reads nothing.
        let codex = Named { id: 7, profile: Some("Codex"), program: "codex-acp", env: &env("/c") };
        assert_eq!(super::plans(Some(codex), &[]), []);
    }

    #[test]
    fn a_sessions_read_takes_its_profiles_reader_when_the_ask_names_it() {
        let started = env("/spawned");
        let session = Named { id: 7, profile: Some("Antigravity"), program: "agy", env: &started };
        // Alone: the session's own program and environment.
        let alone = plans(Some(session), &[]);
        assert_eq!(alone, [Plan { key: agy(), reader: reader_of("agy").unwrap(), env: started.clone(), session: Some(7) }]);
        // With its profile's reader (a session adopted after a core
        // restart, whose environment the core lost): the reader's, for it.
        let adopted = Named { id: 7, profile: Some("Antigravity"), program: "agy", env: &BTreeMap::new() };
        let read = plans(Some(adopted), &[reader("Antigravity", "agy", "/profile")]);
        assert_eq!(read, [Plan { key: agy(), reader: reader_of("agy").unwrap(), env: env("/profile"), session: Some(7) }]);
    }

    #[test]
    fn a_read_goes_on_its_conversations_under_the_asking_sessions_name() {
        let named = |name: &str| Some(name.to_string());
        // Asked and running the profile: its name, through the steps.
        let both = [(3, named("Other ACP")), (7, named("Antigravity ACP Server"))];
        assert_eq!(
            keep(&both, Some(7), Some("ledger".into())),
            Keep { steps: vec![3, 7], agent: "Antigravity ACP Server".into(), direct: false }
        );
        // The session that asked was restarted with another profile, so
        // it isn't among them: another's name, still through the steps.
        assert_eq!(keep(&both[..1], Some(7), None), Keep { steps: vec![3], agent: "Other ACP".into(), direct: false });
        // It asked, and no conversation runs the profile any more: the
        // ledger's name, directly, so the read isn't lost.
        assert_eq!(keep(&[], Some(7), Some("ledger".into())), Keep { steps: vec![], agent: "ledger".into(), direct: true });
        // None asked and none runs: `agy`, directly.
        assert_eq!(keep(&[], None, None), Keep { steps: vec![], agent: UNNAMED_AGENT.into(), direct: true });
        // Conversations whose agents haven't named themselves yet: set on
        // them, and kept directly under the ledger's name.
        assert_eq!(
            keep(&[(3, None)], Some(3), Some("ledger".into())),
            Keep { steps: vec![3], agent: "ledger".into(), direct: true }
        );
    }
}
