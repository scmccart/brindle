//! When the files an agent sent are looked at, and for how long (OpenSpec
//! change `agents-mcp-server`, design decision 10): which call a worker
//! takes next, which places it holds, and when a call is answered whatever
//! its worker does.
//!
//! A lookup can hold a thread for as long as the system likes: a name on a
//! file server that is gone answers after minutes or never, and nothing
//! ends the thread meanwhile. An agent chooses the paths, so it can have
//! that at will. So a thread and an answer are two things here:
//!
//! - **A call is answered in [`LOOK_TIME`]**, counted from when it was
//!   taken, with what was found by then. The file that is still being
//!   looked at, and those after it, were too slow.
//! - **A look holds a place for [`PLACE_TIME`]**, and then gives it to the
//!   next one, though it may still go on. At most [`MAX_LOOKS`] hold one.
//! - **A stuck thread is counted until it ends.** A session has at most
//!   [`MAX_SESSION_LOOKS`] threads, so an agent can only stop its own calls
//!   from being looked at: they then end as too slow. At most [`MAX_SLOW`]
//!   have given their places up, in all sessions; past that a look keeps
//!   its place until it ends, so there are never more than `MAX_SLOW +
//!   MAX_LOOKS` threads.
//! - **Eight sessions can stop every look.** From [`CROWDED`] stuck looks on
//!   a session gets one thread, so seven sessions whose every path is stuck
//!   leave one for the others. With eight, every session's calls end as too
//!   slow until a thread ends or the core restarts, and two of the places
//!   that searches share are gone for as long. Any bound has such a point.
//! - **A reload can't hold up a call.** An agent may replay any number of
//!   sends. A call's look goes before every entry's, at most
//!   [`MAX_WAITING_ENTRIES`] of a session's entries wait and the rest are
//!   too slow at once, and a turn of the core's loop goes through the looks
//!   a fixed number of times.
//!
//! A whole pure module (`fcis` R1–R3; `PURE_MODULES`): the time is given,
//! and `sent_files.rs` runs the threads.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
use brindle_transcript::{EntryId, NotShown, SentFile, SentPath, SentState, Thread};

use super::sent::Look;
use crate::acp::reduce::EntryLooked;

/// How many looks hold a place at once. The searches share the places
/// (`finder.rs`), and always have the others.
pub const MAX_LOOKS: usize = 2;

/// How many threads look at one session's files at once.
pub const MAX_SESSION_LOOKS: usize = 2;

/// How many looks go on without a place, for all sessions.
pub const MAX_SLOW: usize = 8;

/// From how many looks without a place on a session gets one thread, not
/// [`MAX_SESSION_LOOKS`], so that a few sessions can't take them all.
pub const CROWDED: usize = MAX_SLOW / 2;

/// How long a look holds its place.
pub const PLACE_TIME: Duration = Duration::from_secs(2);

/// How long a call's files are looked at, the wait for a place included.
pub const LOOK_TIME: Duration = Duration::from_secs(10);

/// How long an entry's files wait for a place: nobody waits for them, and
/// a conversation loaded again may have many.
pub const ENTRY_WAIT: Duration = Duration::from_secs(60);

/// How many of a session's entries wait at once. An agent may say of an old
/// conversation that it sent any number of files, and each look that waits
/// keeps its paths. The ones past it aren't looked at, and end as too slow.
pub const MAX_WAITING_ENTRIES: usize = 256;

/// What files are looked at for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asker {
    /// A call of the tool, which its agent waits for.
    Call { token: ToolToken, call: u64, caption: Option<String> },
    /// An entry of a conversation that was loaded again, still `Looking`.
    Entry { thread: Thread, entry: EntryId },
}

/// Files a thread is to look at now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub id: u64,
    pub files: Vec<Look>,
    /// When it is no longer waited for.
    pub until: Instant,
}

/// Files that were looked at, or not in time, in the order they were sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    pub session: SessionId,
    pub asker: Asker,
    pub files: Vec<(SentFile, FileAnswer)>,
}

/// A call whose files were looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookedCall {
    pub session: SessionId,
    pub token: ToolToken,
    pub call: u64,
    pub caption: Option<String>,
    pub files: Vec<(SentFile, FileAnswer)>,
}

/// What was answered in a turn, as the sessions are stepped with it: the
/// calls one by one, since each has its answer, and a session's entries
/// together. A step makes a checkpoint of the whole session, so a step for
/// each of a reload's many entries would hold the loop.
pub fn by_step(answered: Vec<Looked>) -> (Vec<LookedCall>, BTreeMap<SessionId, Vec<EntryLooked>>) {
    let mut calls = Vec::new();
    let mut entries: BTreeMap<SessionId, Vec<EntryLooked>> = BTreeMap::new();
    for Looked { session, asker, files } in answered {
        match asker {
            Asker::Call { token, call, caption } => calls.push(LookedCall { session, token, call, caption, files }),
            Asker::Entry { thread, entry } => {
                let files = files.into_iter().map(|(file, _)| file).collect();
                entries.entry(session).or_default().push(EntryLooked { thread, entry, files });
            }
        }
    }
    (calls, entries)
}

/// Every look that waits for a place, or whose thread hasn't ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Looks {
    looks: BTreeMap<u64, One>,
    next: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct One {
    session: SessionId,
    /// Who still waits for it; none once it was answered.
    asker: Option<Asker>,
    files: Vec<SentPath>,
    found: Vec<Option<(SentFile, FileAnswer)>>,
    answer_by: Instant,
    stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Waiting(Vec<Look>),
    Running {
        since: Instant,
        /// It holds one of the places.
        placed: bool,
    },
    /// Its thread ended.
    Ended,
}

#[cfg(test)]
thread_local! {
    /// How often a look's stage was asked for, for the bound on one turn.
    static SEEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl One {
    fn runs(&self) -> bool {
        #[cfg(test)]
        SEEN.set(SEEN.get() + 1);
        match self.stage {
            Stage::Running { .. } => true,
            Stage::Waiting(_) | Stage::Ended => false,
        }
    }

    fn waits(&self) -> bool {
        match self.stage {
            Stage::Waiting(_) => true,
            Stage::Running { .. } | Stage::Ended => false,
        }
    }

    /// It is a call's, whose agent waits for its answer.
    fn is_calls(&self) -> bool {
        match self.asker {
            Some(Asker::Call { .. }) => true,
            Some(Asker::Entry { .. }) | None => false,
        }
    }

    fn is_placed(&self) -> bool {
        match self.stage {
            Stage::Running { placed, .. } => placed,
            Stage::Waiting(_) | Stage::Ended => false,
        }
    }
}

impl Looks {
    /// `asker` of session `session` wants `files` looked at.
    pub fn ask(&mut self, session: SessionId, asker: Asker, files: Vec<Look>, now: Instant) {
        let limit = match asker {
            Asker::Call { .. } => LOOK_TIME,
            // Out of time at once: the next turn answers it.
            Asker::Entry { .. } if self.waits_enough(session) => Duration::ZERO,
            Asker::Entry { .. } => ENTRY_WAIT,
        };
        let one = One {
            session,
            asker: Some(asker),
            found: vec![None; files.len()],
            files: files.iter().map(|look| look.file.clone()).collect(),
            answer_by: now + limit,
            stage: Stage::Waiting(files),
        };
        self.looks.insert(self.next, one);
        self.next += 1;
    }

    /// Whether [`MAX_WAITING_ENTRIES`] of session `session` wait. It stops
    /// at that many, so asking for a reload's sends one after another looks
    /// at each a bounded number of times.
    fn waits_enough(&self, session: SessionId) -> bool {
        let waiting = self.looks.values().filter(|one| one.session == session && one.waits() && !one.is_calls());
        waiting.take(MAX_WAITING_ENTRIES).count() == MAX_WAITING_ENTRIES
    }

    /// The calls of the start `token` names whose files are being looked at,
    /// or wait for it.
    pub fn calls(&self, session: SessionId, token: &ToolToken) -> Vec<u64> {
        let of = self.looks.values().filter(|one| one.session == session);
        of.filter_map(|one| match &one.asker {
            Some(Asker::Call { token: own, call, .. }) if own == token => Some(*call),
            Some(Asker::Call { .. } | Asker::Entry { .. }) | None => None,
        })
        .collect()
    }

    /// The next look to start, if one may: the first of those waiting whose
    /// session has a thread left, a call's before any entry's, since its
    /// agent waits and nobody does for an entry. `place` takes one of the
    /// places that the searches share, or finds none free.
    pub fn start(&mut self, now: Instant, place: impl FnOnce() -> bool) -> Option<Work> {
        if self.looks.values().filter(|one| one.is_placed()).count() >= MAX_LOOKS {
            return None;
        }
        // Once, not for each look that waits: a reload may have many.
        let mut threads: BTreeMap<SessionId, usize> = BTreeMap::new();
        for one in self.looks.values().filter(|one| one.runs()) {
            *threads.entry(one.session).or_default() += 1;
        }
        let most = if self.slow_looks() < CROWDED { MAX_SESSION_LOOKS } else { 1 };
        let may = |one: &One| one.waits() && now < one.answer_by && threads.get(&one.session).copied().unwrap_or(0) < most;
        let first = |calls: bool| self.looks.iter().find(|(_, one)| one.is_calls() == calls && may(one)).map(|(id, _)| *id);
        let id = first(true).or_else(|| first(false))?;
        if !place() {
            return None;
        }
        let one = self.looks.get_mut(&id)?;
        one.answer_by = one.answer_by.min(now + LOOK_TIME);
        match std::mem::replace(&mut one.stage, Stage::Running { since: now, placed: true }) {
            Stage::Waiting(files) => Some(Work { id, files, until: one.answer_by }),
            Stage::Running { .. } | Stage::Ended => None,
        }
    }

    /// How many looks give their places up now, having held them for
    /// [`PLACE_TIME`]: the shell frees that many.
    pub fn slow(&mut self, now: Instant) -> usize {
        let slow = self.slow_looks();
        let mut freed = 0;
        for one in self.looks.values_mut() {
            if let Stage::Running { since, placed } = &mut one.stage
                && *placed
                && now.saturating_duration_since(*since) >= PLACE_TIME
                && slow + freed < MAX_SLOW
            {
                *placed = false;
                freed += 1;
            }
        }
        freed
    }

    /// How many looks go on without a place.
    fn slow_looks(&self) -> usize {
        self.looks.values().filter(|one| one.runs() && !one.is_placed()).count()
    }

    /// Look `id`'s file `index` was looked at. One that comes after the
    /// answer changes nothing.
    pub fn found(&mut self, id: u64, index: usize, file: SentFile, answer: FileAnswer) {
        if let Some(found) = self.looks.get_mut(&id).and_then(|one| one.found.get_mut(index)) {
            *found = Some((file, answer));
        }
    }

    /// Look `id`'s thread ended, or couldn't start: whether it held a place,
    /// which the shell frees.
    pub fn ended(&mut self, id: u64) -> bool {
        let Some(one) = self.looks.get_mut(&id) else {
            return false;
        };
        let placed = one.is_placed();
        one.stage = Stage::Ended;
        if one.asker.is_none() {
            self.looks.remove(&id);
        }
        placed
    }

    /// The looks to answer at `now`: those whose thread ended, and those
    /// whose time is up. A thread that goes on is counted until it ends.
    pub fn answered(&mut self, now: Instant) -> Vec<Looked> {
        let mut answered = Vec::new();
        self.looks.retain(|_, one| {
            let ended = match one.stage {
                Stage::Ended => true,
                Stage::Waiting(_) | Stage::Running { .. } => false,
            };
            if (ended || now >= one.answer_by)
                && let Some(asker) = one.asker.take()
            {
                // A thread that ended early failed; nothing says that its
                // files are there.
                let (why, told) = if ended {
                    (NotShown::Unreadable, FileAnswer::NotFound)
                } else {
                    (NotShown::TooSlow, FileAnswer::TooSlow)
                };
                let files = one.files.drain(..).zip(one.found.drain(..)).map(|(file, found)| {
                    found.unwrap_or_else(|| (SentFile::new(file, SentState::NotShown { why }), told))
                });
                answered.push(Looked { session: one.session, asker, files: files.collect() });
            }
            one.asker.is_some() || one.runs()
        });
        answered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(n: u8) -> ToolToken {
        ToolToken::new([n; 16])
    }

    fn call(n: u8, call: u64) -> Asker {
        Asker::Call { token: token(n), call, caption: None }
    }

    fn files(names: &[&str]) -> Vec<Look> {
        names.iter().map(|name| Look { file: SentPath::new(name), at: Ok((*name).to_owned()) }).collect()
    }

    fn there(name: &str) -> SentFile {
        let original = brindle_transcript::Original { path: None, bytes: 1, modified: None };
        SentFile::new(SentPath::new(name), SentState::There { original, copy: Default::default() })
    }

    /// The answers of one look, by the call that got them.
    fn told(looked: &Looked) -> (u64, Vec<FileAnswer>) {
        let Asker::Call { call, .. } = looked.asker else {
            panic!("a call's");
        };
        (call, looked.files.iter().map(|(_, answer)| *answer).collect())
    }

    const HALF: Duration = Duration::from_millis(500);

    #[test]
    fn a_look_is_answered_once_its_thread_ended() {
        let now = Instant::now();
        let mut looks = Looks::default();
        looks.ask(1, call(1, 7), files(&["a", "b"]), now);
        assert_eq!(looks.calls(1, &token(1)), [7]);
        assert_eq!((looks.calls(1, &token(2)), looks.calls(2, &token(1))), (vec![], vec![]));
        let work = looks.start(now, || true).unwrap();
        assert_eq!((work.files, work.until), (files(&["a", "b"]), now + LOOK_TIME));
        assert_eq!(looks.start(now, || true), None);
        looks.found(work.id, 1, there("b"), FileAnswer::Shown);
        looks.found(work.id, 0, there("a"), FileAnswer::Shown);
        assert_eq!(looks.answered(now + HALF), [], "not before its thread ends");
        assert!(looks.ended(work.id), "its place is free again");
        let answered = looks.answered(now + HALF);
        assert_eq!(answered.len(), 1);
        assert_eq!(answered[0].files, [(there("a"), FileAnswer::Shown), (there("b"), FileAnswer::Shown)]);
        assert_eq!(looks, Looks { next: 1, ..Looks::default() });
    }

    /// A thread that ended early (it panicked, or never started) shows
    /// nothing it didn't find.
    #[test]
    fn a_thread_that_failed_answers_for_what_it_found() {
        let now = Instant::now();
        let mut looks = Looks::default();
        looks.ask(1, call(1, 7), files(&["a", "b"]), now);
        let work = looks.start(now, || true).unwrap();
        looks.found(work.id, 0, there("a"), FileAnswer::Shown);
        looks.found(work.id, 9, there("a"), FileAnswer::Shown);
        looks.ended(work.id);
        let answered = looks.answered(now);
        assert_eq!(told(&answered[0]), (7, vec![FileAnswer::Shown, FileAnswer::NotFound]));
        assert_eq!(answered[0].files[1].0.state, SentState::NotShown { why: NotShown::Unreadable });
    }

    /// A stuck look: the call is answered at 10 s with what was found, its
    /// thread is counted until it ends, and what it finds then is nobody's.
    #[test]
    fn a_stuck_look_is_answered_in_time_and_counted_until_it_ends() {
        let now = Instant::now();
        let mut looks = Looks::default();
        looks.ask(1, call(1, 7), files(&["a", "stuck", "c"]), now);
        let work = looks.start(now, || true).unwrap();
        looks.found(work.id, 0, there("a"), FileAnswer::Shown);
        assert_eq!(looks.answered(now + LOOK_TIME - HALF), []);
        let answered = looks.answered(now + LOOK_TIME);
        assert_eq!(told(&answered[0]), (7, vec![FileAnswer::Shown, FileAnswer::TooSlow, FileAnswer::TooSlow]));
        assert_eq!(answered[0].files[1].0.state, SentState::NotShown { why: NotShown::TooSlow });
        assert_eq!(looks.answered(now + 2 * LOOK_TIME), [], "once");
        assert_eq!(looks.calls(1, &token(1)), [0; 0]);
        assert_eq!(looks.looks.len(), 1, "its thread goes on");
        looks.found(work.id, 1, there("stuck"), FileAnswer::Shown);
        assert!(looks.ended(work.id));
        assert!(looks.looks.is_empty());
        assert!(!looks.ended(work.id));
    }

    /// Two hold a place, for 2 s each, and the next in line gets it.
    #[test]
    fn a_slow_look_gives_its_place_to_the_next() {
        let now = Instant::now();
        let mut looks = Looks::default();
        for session in 1..=3 {
            looks.ask(session, call(1, session.into()), files(&["a"]), now);
        }
        let first = looks.start(now, || true).unwrap();
        assert!(looks.start(now + HALF, || true).is_some());
        assert_eq!(looks.start(now + HALF, || panic!("both are taken")), None);
        assert_eq!(looks.slow(now + PLACE_TIME - HALF), 0);
        assert_eq!(looks.slow(now + PLACE_TIME), 1);
        assert_eq!(looks.start(now + PLACE_TIME, || false), None, "no place is free");
        let third = looks.start(now + PLACE_TIME, || true).unwrap();
        assert_eq!(third.until, now + LOOK_TIME, "its wait counts");
        assert_eq!(looks.slow(now + PLACE_TIME), 0, "once");
        assert!(!looks.ended(first.id), "it held none any more");
        assert!(looks.ended(third.id));
    }

    /// One agent's stuck looks take up its own threads, and nobody else's.
    #[test]
    fn a_sessions_stuck_looks_hold_up_only_its_own_calls() {
        let now = Instant::now();
        let mut looks = Looks::default();
        for n in 0..3 {
            looks.ask(1, call(1, n), files(&["stuck"]), now);
        }
        looks.ask(2, call(2, 9), files(&["a"]), now);
        let stuck = [looks.start(now, || true).unwrap(), looks.start(now, || true).unwrap()];
        assert_eq!(looks.slow(now + PLACE_TIME), 2);
        let other = looks.start(now + PLACE_TIME, || true).unwrap();
        assert_eq!(other.files, files(&["a"]), "the third call of the first session waits");
        looks.ended(other.id);
        assert_eq!(looks.start(now + PLACE_TIME, || panic!("no thread is left for it")), None);
        // Its time is up without a look, as the other two's.
        let answered: Vec<_> = looks.answered(now + LOOK_TIME).iter().map(told).collect();
        let slow = |call| (call, vec![FileAnswer::TooSlow]);
        assert_eq!(answered, [slow(0), slow(1), slow(2), (9, vec![FileAnswer::NotFound])]);
        // Once one of them ends, its next call is looked at.
        looks.ask(1, call(1, 4), files(&["b"]), now + LOOK_TIME);
        assert_eq!(looks.start(now + LOOK_TIME, || true), None);
        looks.ended(stuck[0].id);
        assert!(looks.start(now + LOOK_TIME, || true).is_some());
    }

    /// However many sessions have stuck looks, the threads are bounded, and
    /// each call is answered.
    #[test]
    fn stuck_threads_are_bounded_over_all_sessions() {
        let mut now = Instant::now();
        let mut looks = Looks::default();
        let mut threads = 0;
        for session in 0..40 {
            looks.ask(session, call(1, session.into()), files(&["stuck"]), now);
            while looks.start(now, || true).is_some() {
                threads += 1;
            }
            now += PLACE_TIME;
            looks.slow(now);
        }
        assert_eq!(threads, MAX_SLOW + MAX_LOOKS);
        let mut answered = looks.answered(now + LOOK_TIME);
        assert_eq!(answered.len(), 40);
        assert!(answered.drain(..).all(|looked| told(&looked).1 == [FileAnswer::TooSlow]));
        assert_eq!(looks.looks.len(), threads, "nothing else is kept");
        // One thread ends, and a look starts again.
        let id = *looks.looks.keys().next().unwrap();
        looks.ended(id);
        assert_eq!(looks.slow(now), 1);
        looks.ask(50, call(1, 50), files(&["a"]), now);
        assert!(looks.start(now, || true).is_some());
    }

    /// What sessions whose every path is stuck cost the others: with seven
    /// of them, however they ask, another's file is still looked at, and it
    /// takes eight to stop every look.
    #[test]
    fn a_few_sessions_stuck_looks_leave_a_thread_for_the_others() {
        for (hostile, looked_at) in [(5, true), (7, true), (8, false)] {
            let mut now = Instant::now();
            let mut looks = Looks::default();
            // Each has as many calls waiting as its two connections allow,
            // for a minute.
            for round in 0..30 {
                for session in 0..hostile {
                    looks.ask(session, call(1, round), files(&["stuck"]), now);
                    looks.ask(session, call(2, round), files(&["stuck"]), now);
                }
                while looks.start(now, || true).is_some() {}
                now += PLACE_TIME;
                looks.slow(now);
                looks.answered(now);
            }
            looks.ask(99, call(9, 9), files(&["a"]), now);
            let started = std::iter::from_fn(|| looks.start(now, || true)).any(|work| work.files == files(&["a"]));
            assert_eq!(started, looked_at, "{hostile} sessions");
        }
    }

    /// A conversation loaded again, whose agent says that it sent any number
    /// of files, against another session's live call: the call is next, one
    /// turn of the loop looks at each look a few times at most, and only so
    /// many entries wait. The rest are answered at once, as too slow.
    #[test]
    fn a_reload_of_many_sends_holds_up_no_call_and_is_bounded() {
        let now = Instant::now();
        let mut looks = Looks::default();
        let entry = |n| Asker::Entry { thread: Thread::Main, entry: EntryId(n) };
        for n in 0..5_000 {
            looks.ask(1, entry(n), files(&["stuck"]), now);
        }
        // Its two threads are stuck, and hold no place any more.
        assert!(looks.start(now, || true).is_some() && looks.start(now, || true).is_some());
        let now = now + PLACE_TIME;
        assert_eq!(looks.slow(now), 2);

        let told = looks.answered(now);
        assert_eq!(told.len(), 5_000 - MAX_WAITING_ENTRIES, "past the bound they aren't kept waiting");
        let too_slow = SentState::NotShown { why: NotShown::TooSlow };
        assert!(told.iter().all(|looked| looked.files.iter().all(|(file, _)| file.state == too_slow)));
        let (calls, entries) = by_step(told);
        assert_eq!((calls.len(), entries.len(), entries[&1].len()), (0, 1, 5_000 - MAX_WAITING_ENTRIES), "in one step");

        SEEN.set(0);
        assert_eq!(looks.start(now, || true), None, "it has no thread left");
        let held = looks.looks.len();
        assert_eq!(held, MAX_WAITING_ENTRIES);
        assert!(SEEN.get() <= 6 * held, "{} looks at {held}", SEEN.get());

        looks.ask(2, entry(1), files(&["old"]), now);
        looks.ask(3, call(3, 7), files(&["live"]), now);
        assert_eq!(looks.start(now, || true).unwrap().files, files(&["live"]), "somebody waits for it");
        assert_eq!(looks.start(now, || true).unwrap().files, files(&["old"]));
    }

    /// An entry's files aren't waited for, so they wait longer for a place,
    /// and have the same time once they have it.
    #[test]
    fn an_entrys_files_wait_longer() {
        let now = Instant::now();
        let mut looks = Looks::default();
        let entry = || Asker::Entry { thread: Thread::Main, entry: EntryId(4) };
        looks.ask(1, entry(), files(&["a"]), now);
        looks.ask(1, entry(), files(&["b"]), now);
        assert_eq!(looks.answered(now + LOOK_TIME), []);
        let later = now + ENTRY_WAIT / 2;
        assert_eq!(looks.start(later, || true).unwrap().until, later + LOOK_TIME);
        assert_eq!(looks.answered(later + LOOK_TIME).len(), 1);
        assert_eq!(looks.start(now + ENTRY_WAIT, || panic!("too late")), None);
        assert_eq!(looks.answered(now + ENTRY_WAIT).len(), 1);
    }
}
