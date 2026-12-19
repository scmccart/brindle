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

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::{Duration, Instant};

use brindle_remote_protocol::client::{LimitsFailure, UsageLimits};
use brindle_remote_protocol::serde_json;

use super::LimitSource;

/// The shortest time between two reads of one profile's limits.
pub const READ_FLOOR: Duration = Duration::from_secs(60);

/// The most profiles whose floor and last outcome are kept; past it, the
/// one whose read ended longest ago goes.
pub const MAX_READERS_KEPT: usize = 64;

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
    /// A request for `key`'s limits at `now`.
    pub fn ask(&mut self, key: &ReaderKey, now: Instant) -> Floor {
        match self.entries.get_mut(key) {
            Some(entry) if entry.running => Floor::Joined,
            Some(entry) if now.saturating_duration_since(entry.since) < READ_FLOOR => Floor::Kept,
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
        assert_eq!(floor.ask(&agy(), t0), Floor::Start);
        floor.ended(&agy(), "read", t0 + Duration::from_secs(2));
        // 20 s after it ended: the kept read, nothing run.
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(22)), Floor::Kept);
        assert_eq!(floor.last(&agy()), Some(&"read"));
        // A minute after it ended: run again.
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(62)), Floor::Start);
        assert!(floor.running(&agy()));
        // Another profile has its own floor.
        let other = ReaderKey::Profile("Antigravity (work)".into());
        assert_eq!(floor.ask(&other, t0 + Duration::from_secs(62)), Floor::Start);
    }

    #[test]
    fn a_request_during_a_read_joins_it() {
        let t0 = Instant::now();
        let mut floor = ReaderFloor::default();
        assert_eq!(floor.ask(&agy(), t0), Floor::Start);
        // However long it runs, a request joins it.
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(1)), Floor::Joined);
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(90)), Floor::Joined);
        floor.ended(&agy(), "read", t0 + Duration::from_secs(91));
        assert!(!floor.running(&agy()));
        assert_eq!(floor.ask(&agy(), t0 + Duration::from_secs(92)), Floor::Kept);
    }

    #[test]
    fn a_failure_is_floored_as_a_read_is() {
        let t0 = Instant::now();
        let mut floor: ReaderFloor<Result<(), String>> = ReaderFloor::default();
        assert_eq!(floor.ask(&agy(), t0), Floor::Start);
        floor.ended(&agy(), Err("offline".into()), t0);
        assert_eq!(floor.ask(&agy(), t0 + READ_FLOOR - Duration::from_millis(1)), Floor::Kept);
        assert_eq!(floor.last(&agy()), Some(&Err("offline".into())));
        assert_eq!(floor.ask(&agy(), t0 + READ_FLOOR), Floor::Start);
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
            floor.ask(&key, t0);
            floor.ended(&key, n, t0 + Duration::from_secs(n));
        }
        let newest = ReaderKey::Profile("new".into());
        assert_eq!(floor.ask(&newest, t0 + Duration::from_secs(1_000)), Floor::Start);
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
}
