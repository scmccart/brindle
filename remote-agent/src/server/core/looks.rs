//! When the files an agent sent are looked at and copied, and for how long
//! (OpenSpec changes `agents-mcp-server`, design decision 10, and
//! `agents-sent-files`, decision 3): which call a worker takes next, which
//! places it holds, and when a call is answered whatever its worker does.
//!
//! A lookup can hold a thread for as long as the system likes: a name on a
//! file server that is gone answers after minutes or never, and nothing
//! ends the thread meanwhile. An agent chooses the paths, so it can have
//! that at will. So a thread and an answer are two things here:
//!
//! - **A call is answered in [`CALL_TIME`]**, counted from when it was
//!   taken, with what was found and copied by then. Its files are looked for
//!   within [`LOOK_TIME`] of that, copying apart, so a stuck path is told
//!   soon. The file that is still being looked for, and those after it, were
//!   too slow; one that is still being copied is there, without a copy.
//! - **A look holds a place for [`PLACE_TIME`]**, and then gives it to the
//!   next one, though it may still go on. At most [`MAX_LOOKS`] hold one.
//! - **A session has one thread**, so its copies are written one send after
//!   the other, and an agent whose path is stuck stops only its own calls,
//!   which end as too slow after [`WAIT_TIME`].
//! - **A stuck thread is counted until it ends.** At most [`MAX_SLOW`] have
//!   given their places up; past that a look keeps its place until it ends,
//!   so there are never more than `MAX_SLOW + MAX_LOOKS` threads.
//! - **Ten sessions can stop every look**, each with a path that is stuck.
//!   Then every session's calls end as too slow until a thread ends or the
//!   core restarts, and two of the places that searches share are gone for
//!   as long. Any bound has such a point.
//! - **A reload can't hold up a call.** An agent may replay any number of
//!   sends. A call's look goes before every entry's, at most
//!   [`MAX_WAITING_ENTRIES`] of a session's entries wait and the rest are
//!   too slow at once, and a turn of the core's loop goes through the looks
//!   a fixed number of times.
//!
//! A whole pure module (`fcis` R1–R3; `PURE_MODULES`): the time is given,
//! and `sent_files.rs` runs the threads.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
use brindle_transcript::{EntryId, NotShown, SentFile, SentId, SentPath, SentState, Thread};

use super::copies::Sent;
use super::sent::Look;
use crate::acp::reduce::EntryLooked;

/// How many looks hold a place at once. The searches share the places
/// (`finder.rs`), and always have the others.
pub const MAX_LOOKS: usize = 2;

/// How many looks go on without a place, for all sessions.
pub const MAX_SLOW: usize = 8;

/// How long a look holds its place.
pub const PLACE_TIME: Duration = Duration::from_secs(2);

/// How long a call's files are looked for, the time that others of them are
/// copied apart.
pub const LOOK_TIME: Duration = Duration::from_secs(10);

/// How long a call waits for a place, or for another look of its session.
pub const WAIT_TIME: Duration = Duration::from_secs(20);

/// How long a call takes at most, waiting, looking, and copying together.
/// An entry's look takes as long, from when it has a place.
pub const CALL_TIME: Duration = Duration::from_secs(30);

const _: () = assert!(WAIT_TIME.as_secs() + LOOK_TIME.as_secs() <= CALL_TIME.as_secs());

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

impl Asker {
    /// Whose files they are, for the room their copies get.
    fn sent(&self) -> Sent {
        match self {
            Self::Call { .. } => Sent::Now,
            Self::Entry { .. } => Sent::Before,
        }
    }
}

/// Files a thread is to look at and copy now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub id: u64,
    pub session: SessionId,
    pub files: Vec<Look>,
    pub sent: Sent,
    /// The number of the first one's copy; the others' follow it.
    pub first: SentId,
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
    /// The number of the first file's copy.
    first: SentId,
    found: Vec<Option<(SentFile, FileAnswer)>>,
    asked: Instant,
    stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Waiting {
        files: Vec<Look>,
        until: Instant,
    },
    Running {
        since: Instant,
        /// It holds one of the places.
        placed: bool,
        until: Instant,
        doing: Doing,
    },
    /// Its thread ended.
    Ended,
}

/// What a thread does, and how long it may still look for files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Looking { since: Instant, left: Duration },
    Copying { left: Duration },
}

impl Stage {
    /// When it is answered at the latest; at once when its thread ended.
    fn answer_by(&self) -> Option<Instant> {
        match self {
            Self::Waiting { until, .. } => Some(*until),
            Self::Running { until, doing: Doing::Looking { since, left }, .. } => Some((*until).min(*since + *left)),
            Self::Running { until, doing: Doing::Copying { .. }, .. } => Some(*until),
            Self::Ended => None,
        }
    }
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
            Stage::Waiting { .. } | Stage::Ended => false,
        }
    }

    fn waits(&self) -> bool {
        #[cfg(test)]
        SEEN.set(SEEN.get() + 1);
        match self.stage {
            Stage::Waiting { .. } => true,
            Stage::Running { .. } | Stage::Ended => false,
        }
    }

    /// Whether it is to be answered at `now`.
    fn is_due(&self, now: Instant) -> bool {
        self.stage.answer_by().is_none_or(|by| now >= by)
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
            Stage::Waiting { .. } | Stage::Ended => false,
        }
    }

    fn found(&mut self, index: usize, file: SentFile, answer: FileAnswer) {
        if let Some(found) = self.found.get_mut(index) {
            *found = Some((file, answer));
        }
    }

    fn doing(&mut self) -> Option<&mut Doing> {
        match &mut self.stage {
            Stage::Running { doing, .. } => Some(doing),
            Stage::Waiting { .. } | Stage::Ended => None,
        }
    }
}

impl Looks {
    /// `asker` of session `session` wants `files` looked at, and copied
    /// under the numbers from `first` on.
    pub fn ask(&mut self, session: SessionId, asker: Asker, files: Vec<Look>, first: SentId, now: Instant) {
        let limit = match asker {
            Asker::Call { .. } => WAIT_TIME,
            // Out of time at once: the next turn answers it.
            Asker::Entry { .. } if self.waits_enough(session) => Duration::ZERO,
            Asker::Entry { .. } => ENTRY_WAIT,
        };
        let one = One {
            session,
            asker: Some(asker),
            found: vec![None; files.len()],
            files: files.iter().map(|look| look.file.clone()).collect(),
            first,
            asked: now,
            stage: Stage::Waiting { files, until: now + limit },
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
    /// session has no thread and is `ready` for one, a call's before any
    /// entry's, since its agent waits and nobody does for an entry. `place`
    /// takes one of the places that the searches share, or finds none free.
    pub fn start(
        &mut self,
        now: Instant,
        ready: impl Fn(SessionId) -> bool,
        place: impl FnOnce() -> bool,
    ) -> Option<Work> {
        if self.looks.values().filter(|one| one.is_placed()).count() >= MAX_LOOKS {
            return None;
        }
        // Once, not for each look that waits: a reload may have many.
        let busy: BTreeSet<SessionId> = self.looks.values().filter(|one| one.runs()).map(|one| one.session).collect();
        let mut free: BTreeSet<SessionId> = self.looks.values().filter(|one| one.waits()).map(|one| one.session).collect();
        free.retain(|session| !busy.contains(session) && ready(*session));
        let may = |one: &One| one.waits() && free.contains(&one.session) && !one.is_due(now);
        let first = |calls: bool| self.looks.iter().find(|(_, one)| one.is_calls() == calls && may(one)).map(|(id, _)| *id);
        let id = first(true).or_else(|| first(false))?;
        if !place() {
            return None;
        }
        let one = self.looks.get_mut(&id)?;
        let sent = one.asker.as_ref()?.sent();
        let until = match sent {
            Sent::Now => one.asked + CALL_TIME,
            Sent::Before => now + CALL_TIME,
        };
        let doing = Doing::Looking { since: now, left: LOOK_TIME };
        match std::mem::replace(&mut one.stage, Stage::Running { since: now, placed: true, until, doing }) {
            Stage::Waiting { files, .. } => Some(Work { id, session: one.session, files, sent, first: one.first, until }),
            Stage::Running { .. } | Stage::Ended => None,
        }
    }

    /// How many looks give their places up now, having held them for
    /// [`PLACE_TIME`]: the shell frees that many.
    pub fn slow(&mut self, now: Instant) -> usize {
        let slow = self.looks.values().filter(|one| one.runs() && !one.is_placed()).count();
        let mut freed = 0;
        for one in self.looks.values_mut() {
            if let Stage::Running { since, placed, .. } = &mut one.stage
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

    /// Look `id`'s file `index` is there, and is copied from now on. Until
    /// that is done it is `file`.
    pub fn copying(&mut self, id: u64, index: usize, file: SentFile, answer: FileAnswer, now: Instant) {
        let Some(one) = self.looks.get_mut(&id) else {
            return;
        };
        one.found(index, file, answer);
        if let Some(doing) = one.doing()
            && let Doing::Looking { since, left } = *doing
        {
            *doing = Doing::Copying { left: left.saturating_sub(now.saturating_duration_since(since)) };
        }
    }

    /// Look `id` is done with its file `index`. One that comes after the
    /// answer changes nothing.
    pub fn found(&mut self, id: u64, index: usize, file: SentFile, answer: FileAnswer, now: Instant) {
        let Some(one) = self.looks.get_mut(&id) else {
            return;
        };
        one.found(index, file, answer);
        if let Some(doing) = one.doing()
            && let Doing::Copying { left } = *doing
        {
            *doing = Doing::Looking { since: now, left };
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

    /// Session `session` is over: its looks are due now, and none starts any
    /// more.
    pub fn close(&mut self, session: SessionId, now: Instant) {
        for one in self.looks.values_mut().filter(|one| one.session == session) {
            match &mut one.stage {
                Stage::Waiting { until, .. } | Stage::Running { until, .. } => *until = now.min(*until),
                Stage::Ended => {}
            }
        }
    }

    /// The sessions that have a look, whether it waits or goes on.
    pub fn sessions(&self) -> BTreeSet<SessionId> {
        self.looks.values().map(|one| one.session).collect()
    }

    /// The looks that go on though nobody waits for them any more.
    pub fn unwanted(&self) -> impl Iterator<Item = u64> + '_ {
        self.looks.iter().filter(|(_, one)| one.asker.is_none()).map(|(id, _)| *id)
    }

    /// The looks to answer at `now`: those whose thread ended, and those
    /// whose time is up. A thread that goes on is counted until it ends.
    pub fn answered(&mut self, now: Instant) -> Vec<Looked> {
        let mut answered = Vec::new();
        self.looks.retain(|_, one| {
            let ended = match one.stage {
                Stage::Ended => true,
                Stage::Waiting { .. } | Stage::Running { .. } => false,
            };
            if one.is_due(now)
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
    use brindle_transcript::{NotKept, SentCopy};

    use super::*;

    fn token(n: u8) -> ToolToken {
        ToolToken::new([n; 16])
    }

    fn call(n: u8, call: u64) -> Asker {
        Asker::Call { token: token(n), call, caption: None }
    }

    fn entry(n: u64) -> Asker {
        Asker::Entry { thread: Thread::Main, entry: EntryId(n) }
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

    /// The looks, as the shell drives them.
    #[derive(Default)]
    struct Test {
        looks: Looks,
        /// The next copy's number.
        next: u64,
    }

    impl Test {
        fn ask(&mut self, session: SessionId, asker: Asker, names: &[&str], now: Instant) {
            self.looks.ask(session, asker, files(names), SentId(self.next), now);
            self.next += names.len() as u64;
        }

        /// The next one, a place being free for it.
        fn start(&mut self, now: Instant) -> Option<Work> {
            self.looks.start(now, |_| true, || true)
        }

        /// None may start, and so no place is asked for.
        fn none_starts(&mut self, now: Instant, why: &str) {
            assert_eq!(self.looks.start(now, |_| true, || panic!("{why}")), None);
        }

        fn found(&mut self, work: &Work, index: usize, name: &str, now: Instant) {
            self.looks.found(work.id, index, there(name), FileAnswer::Shown, now);
        }
    }

    const HALF: Duration = Duration::from_millis(500);

    #[test]
    fn a_look_is_answered_once_its_thread_ended() {
        let now = Instant::now();
        let mut test = Test { next: 5, ..Test::default() };
        test.ask(1, call(1, 7), &["a", "b"], now);
        assert_eq!(test.looks.calls(1, &token(1)), [7]);
        assert_eq!((test.looks.calls(1, &token(2)), test.looks.calls(2, &token(1))), (vec![], vec![]));
        let work = test.start(now).unwrap();
        assert_eq!((&work.files, work.until), (&files(&["a", "b"]), now + CALL_TIME));
        assert_eq!((work.session, work.sent, work.first), (1, Sent::Now, SentId(5)));
        assert_eq!(test.start(now), None);
        test.found(&work, 1, "b", now);
        test.found(&work, 0, "a", now);
        assert_eq!(test.looks.answered(now + HALF), [], "not before its thread ends");
        assert!(test.looks.ended(work.id), "its place is free again");
        let answered = test.looks.answered(now + HALF);
        assert_eq!(answered.len(), 1);
        assert_eq!(answered[0].files, [(there("a"), FileAnswer::Shown), (there("b"), FileAnswer::Shown)]);
        assert_eq!(test.looks, Looks { next: 1, ..Looks::default() });
    }

    /// A thread that ended early (it panicked, or never started) shows
    /// nothing it didn't find.
    #[test]
    fn a_thread_that_failed_answers_for_what_it_found() {
        let now = Instant::now();
        let mut test = Test::default();
        test.ask(1, call(1, 7), &["a", "b"], now);
        let work = test.start(now).unwrap();
        test.found(&work, 0, "a", now);
        test.found(&work, 9, "a", now);
        test.looks.ended(work.id);
        let answered = test.looks.answered(now);
        assert_eq!(told(&answered[0]), (7, vec![FileAnswer::Shown, FileAnswer::NotFound]));
        assert_eq!(answered[0].files[1].0.state, SentState::NotShown { why: NotShown::Unreadable });
    }

    /// A stuck look: the call is answered at 10 s with what was found, its
    /// thread is counted until it ends, and what it finds then is nobody's.
    #[test]
    fn a_stuck_look_is_answered_in_time_and_counted_until_it_ends() {
        let now = Instant::now();
        let mut test = Test::default();
        test.ask(1, call(1, 7), &["a", "stuck", "c"], now);
        let work = test.start(now).unwrap();
        test.found(&work, 0, "a", now);
        assert_eq!(test.looks.answered(now + LOOK_TIME - HALF), []);
        assert_eq!(test.looks.unwanted().count(), 0);
        let answered = test.looks.answered(now + LOOK_TIME);
        assert_eq!(told(&answered[0]), (7, vec![FileAnswer::Shown, FileAnswer::TooSlow, FileAnswer::TooSlow]));
        assert_eq!(answered[0].files[1].0.state, SentState::NotShown { why: NotShown::TooSlow });
        assert_eq!(test.looks.answered(now + 2 * LOOK_TIME), [], "once");
        assert_eq!(test.looks.calls(1, &token(1)), [0; 0]);
        assert_eq!(test.looks.looks.len(), 1, "its thread goes on");
        assert_eq!(test.looks.unwanted().collect::<Vec<_>>(), [work.id], "for nobody");
        test.found(&work, 1, "stuck", now + 2 * LOOK_TIME);
        assert!(test.looks.ended(work.id));
        assert!(test.looks.looks.is_empty());
        assert!(!test.looks.ended(work.id));
    }

    /// `agents-sent-files`, decision 3: copying is apart from the 10 s that
    /// files are looked for, and everything ends at 30 s. A file that isn't
    /// copied by then is there without a copy.
    #[test]
    fn copying_has_time_of_its_own_within_the_calls() {
        let now = Instant::now();
        let at = |seconds: u64| now + Duration::from_secs(seconds);
        let mut slow = there("a");
        slow.state = SentState::There {
            original: brindle_transcript::Original { path: None, bytes: 1, modified: None },
            copy: SentCopy::NotKept { why: NotKept::TooSlow },
        };
        let mut test = Test::default();
        test.ask(1, call(1, 7), &["a", "b", "c"], now);
        let work = test.start(now).unwrap();
        // 4 s to find the first, and 15 to copy it.
        test.looks.copying(work.id, 0, slow.clone(), FileAnswer::Shown, at(4));
        // Its contents are known a moment later, which changes no time.
        test.looks.copying(work.id, 0, slow.clone(), FileAnswer::Shown, at(5));
        assert_eq!(test.looks.answered(at(18)), []);
        test.found(&work, 0, "a", at(19));
        // 6 s are left to find the others.
        let mut stuck = test.looks.clone();
        assert_eq!(stuck.answered(at(25) - HALF), []);
        assert_eq!(told(&stuck.answered(at(25))[0]).1, [FileAnswer::Shown, FileAnswer::TooSlow, FileAnswer::TooSlow]);
        // Found, the second is copied until the call's own time is up.
        test.looks.copying(work.id, 1, slow.clone(), FileAnswer::Shown, at(24));
        assert_eq!(test.looks.answered(at(30) - HALF), []);
        let answered = test.looks.answered(at(30));
        assert_eq!(answered[0].files[..2], [(there("a"), FileAnswer::Shown), (slow, FileAnswer::Shown)]);
        assert_eq!(answered[0].files[2].1, FileAnswer::TooSlow, "never looked at");
    }

    /// Two hold a place, for 2 s each, and the next in line gets it.
    #[test]
    fn a_slow_look_gives_its_place_to_the_next() {
        let now = Instant::now();
        let mut test = Test::default();
        for session in 1..=3 {
            test.ask(session, call(1, session.into()), &["a"], now);
        }
        let first = test.start(now).unwrap();
        assert!(test.start(now + HALF).is_some());
        test.none_starts(now + HALF, "both are taken");
        assert_eq!(test.looks.slow(now + PLACE_TIME - HALF), 0);
        assert_eq!(test.looks.slow(now + PLACE_TIME), 1);
        assert_eq!(test.looks.start(now + PLACE_TIME, |_| true, || false), None, "no place is free");
        let third = test.start(now + PLACE_TIME).unwrap();
        assert_eq!(third.until, now + CALL_TIME, "its wait counts");
        assert_eq!(test.looks.slow(now + PLACE_TIME), 0, "once");
        assert!(!test.looks.ended(first.id), "it held none any more");
        assert!(test.looks.ended(third.id));
    }

    /// One agent's stuck look takes up its own session's thread, and nobody
    /// else's. Its other calls wait for it, and are too slow after 20 s.
    #[test]
    fn a_sessions_stuck_look_holds_up_only_its_own_calls() {
        let now = Instant::now();
        let mut test = Test::default();
        for n in 0..3 {
            test.ask(1, call(1, n), &["stuck"], now);
        }
        test.ask(2, call(2, 9), &["a"], now);
        let stuck = test.start(now).unwrap();
        let other = test.start(now).unwrap();
        assert_eq!(other.files, files(&["a"]), "the first session's others wait");
        test.looks.ended(other.id);
        assert_eq!(test.looks.slow(now + PLACE_TIME), 1);
        test.none_starts(now + PLACE_TIME, "its thread is held");
        let slow = |call| (call, vec![FileAnswer::TooSlow]);
        let answered: Vec<_> = test.looks.answered(now + LOOK_TIME).iter().map(told).collect();
        assert_eq!(answered, [slow(0), (9, vec![FileAnswer::NotFound])]);
        assert_eq!(test.looks.answered(now + WAIT_TIME - HALF), []);
        let answered: Vec<_> = test.looks.answered(now + WAIT_TIME).iter().map(told).collect();
        assert_eq!(answered, [slow(1), slow(2)]);
        // Once it ends, the session's next call is looked at.
        test.ask(1, call(1, 4), &["b"], now + WAIT_TIME);
        assert_eq!(test.start(now + WAIT_TIME), None);
        test.looks.ended(stuck.id);
        assert!(test.start(now + WAIT_TIME).is_some());
    }

    /// `agents-sent-files`, decision 3: one send of a session is copied at a
    /// time, the call's before an old entry's, and none before the session's
    /// store is ready for it.
    #[test]
    fn a_session_copies_one_send_at_a_time() {
        let now = Instant::now();
        let mut test = Test::default();
        test.ask(1, entry(9), &["new"], now);
        test.ask(1, entry(4), &["old"], now);
        assert_eq!(test.looks.start(now, |_| false, || panic!("not ready")), None);
        let work = test.start(now).unwrap();
        assert_eq!((work.files, work.sent, work.until), (files(&["new"]), Sent::Before, now + CALL_TIME));
        test.ask(1, call(1, 1), &["live"], now);
        test.none_starts(now, "one at a time");
        test.looks.ended(work.id);
        let next = test.start(now).unwrap();
        assert_eq!((next.files, next.sent), (files(&["live"]), Sent::Now));
        test.looks.ended(next.id);
        assert_eq!(test.start(now).unwrap().files, files(&["old"]));
    }

    /// The spec's "The session ends": nobody waits for its looks, those that
    /// wait never start, and the one that goes on is told so.
    #[test]
    fn a_closed_sessions_looks_are_due_at_once() {
        let now = Instant::now();
        let mut test = Test::default();
        test.ask(1, call(1, 1), &["a"], now);
        test.ask(1, entry(3), &["b"], now);
        test.ask(2, call(2, 2), &["c"], now);
        let work = test.start(now).unwrap();
        assert_eq!(test.looks.sessions(), BTreeSet::from([1, 2]));
        test.looks.close(1, now);
        let answered = test.looks.answered(now);
        assert!(answered.len() == 2 && answered.iter().all(|looked| looked.session == 1));
        assert_eq!(test.looks.unwanted().collect::<Vec<_>>(), [work.id]);
        assert_eq!(test.start(now).unwrap().session, 2);
        test.looks.ended(work.id);
        assert_eq!(test.looks.sessions(), BTreeSet::from([2]));
    }

    /// However many sessions have stuck looks, the threads are bounded, and
    /// each call is answered.
    #[test]
    fn stuck_threads_are_bounded_over_all_sessions() {
        let mut now = Instant::now();
        let mut test = Test::default();
        let mut threads = 0;
        for session in 0..40 {
            test.ask(session, call(1, session.into()), &["stuck"], now);
            while test.start(now).is_some() {
                threads += 1;
            }
            now += PLACE_TIME;
            test.looks.slow(now);
        }
        assert_eq!(threads, MAX_SLOW + MAX_LOOKS);
        let mut answered = test.looks.answered(now + WAIT_TIME);
        assert_eq!(answered.len(), 40);
        assert!(answered.drain(..).all(|looked| told(&looked).1 == [FileAnswer::TooSlow]));
        assert_eq!(test.looks.looks.len(), threads, "nothing else is kept");
        // One thread ends, and a look starts again.
        let id = *test.looks.looks.keys().next().unwrap();
        test.looks.ended(id);
        assert_eq!(test.looks.slow(now), 1);
        test.ask(50, call(1, 50), &["a"], now);
        assert!(test.start(now).is_some());
    }

    /// What sessions whose every path is stuck cost the others: with nine
    /// of them, however they ask, another's file is still looked at, and it
    /// takes ten to stop every look.
    #[test]
    fn a_few_sessions_stuck_looks_leave_a_thread_for_the_others() {
        for (hostile, looked_at) in [(5, true), (9, true), (10, false)] {
            let mut now = Instant::now();
            let mut test = Test::default();
            // Each has as many calls waiting as its two connections allow,
            // for a minute.
            for round in 0..30 {
                for session in 0..hostile {
                    test.ask(session, call(1, round), &["stuck"], now);
                    test.ask(session, call(2, round), &["stuck"], now);
                }
                while test.start(now).is_some() {}
                now += PLACE_TIME;
                test.looks.slow(now);
                test.looks.answered(now);
            }
            test.ask(99, call(9, 9), &["a"], now);
            let started = std::iter::from_fn(|| test.start(now)).any(|work| work.files == files(&["a"]));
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
        let mut test = Test::default();
        for n in 0..5_000 {
            test.ask(1, entry(n), &["stuck"], now);
        }
        // Its thread is stuck, and holds no place any more.
        assert!(test.start(now).is_some());
        let now = now + PLACE_TIME;
        assert_eq!(test.looks.slow(now), 1);

        let told = test.looks.answered(now);
        assert_eq!(told.len(), 5_000 - MAX_WAITING_ENTRIES, "past the bound they aren't kept waiting");
        let too_slow = SentState::NotShown { why: NotShown::TooSlow };
        assert!(told.iter().all(|looked| looked.files.iter().all(|(file, _)| file.state == too_slow)));
        let (calls, entries) = by_step(told);
        assert_eq!((calls.len(), entries.len(), entries[&1].len()), (0, 1, 5_000 - MAX_WAITING_ENTRIES), "in one step");

        SEEN.set(0);
        assert_eq!(test.start(now), None, "it has no thread left");
        let held = test.looks.looks.len();
        assert_eq!(held, MAX_WAITING_ENTRIES);
        assert!(SEEN.get() <= 6 * held, "{} looks at {held}", SEEN.get());

        test.ask(2, entry(1), &["old"], now);
        test.ask(3, call(3, 7), &["live"], now);
        assert_eq!(test.start(now).unwrap().files, files(&["live"]), "somebody waits for it");
        assert_eq!(test.start(now).unwrap().files, files(&["old"]));
    }

    /// An entry's files aren't waited for, so they wait longer for a place,
    /// and have the same time once they have it.
    #[test]
    fn an_entrys_files_wait_longer() {
        let now = Instant::now();
        let mut test = Test::default();
        test.ask(1, entry(4), &["a"], now);
        test.ask(2, entry(4), &["b"], now);
        assert_eq!(test.looks.answered(now + CALL_TIME - HALF), []);
        let later = now + ENTRY_WAIT / 2;
        assert_eq!(test.start(later).unwrap().until, later + CALL_TIME);
        assert_eq!(test.looks.answered(later + LOOK_TIME).len(), 1);
        test.none_starts(now + ENTRY_WAIT, "too late");
        assert_eq!(test.looks.answered(now + ENTRY_WAIT).len(), 1);
    }
}
