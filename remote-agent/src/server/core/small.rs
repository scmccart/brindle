//! Which small picture is made next, who waits for it, and which ones are
//! kept (OpenSpec change `agents-small-thumbnails`, design decisions 3 and
//! 4).
//!
//! - **One is made at a time.** The sessions take turns, and a session's
//!   newest wish goes first: a zone wants one picture at a time, so what it
//!   asked for before was scrolled past.
//! - **At most [`MOST_WAITING`] reads wait for each session.** One more, and
//!   the session's oldest is refused, not the new one.
//! - **Every read is answered** while its client is there, since the client
//!   counts it as on its way until then: the reads of one picture in the
//!   order they came, once it is made.
//! - **One that nobody waits for any more is ended** ([`Pictures::unwanted`]).
//! - **At most [`ROOM`] bytes are kept,** in memory, those read the longest
//!   ago going first. They go with their copy and their session.
//!
//! A whole pure module (`fcis` R1 to R3; `PURE_MODULES`): `small_reads.rs`
//! runs the program and sends what this gives it.

use std::collections::{BTreeMap, BTreeSet};

use brindle_remote_protocol::client::{NoPicture, PictureEdge};
use brindle_remote_protocol::{RequestId, SessionId};
use brindle_transcript::SentId;

use crate::server::platform::small::{Small, Why};

/// The most reads that wait for each session.
pub const MOST_WAITING: usize = 20;

/// What the kept pictures of all sessions take together.
pub const ROOM: usize = 8 * 1024 * 1024;

/// A small picture: of which copy of which session, and its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub session: SessionId,
    pub copy: SentId,
    pub edge: PictureEdge,
}

/// A client's read of a small picture: at most `most` bytes from `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait<C> {
    pub client: C,
    pub req: RequestId,
    pub offset: u64,
    pub most: u64,
}

/// What a read gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Piece { offset: u64, total: u64, data: Vec<u8> },
    /// There is no small picture.
    None(NoPicture),
    /// The copy isn't kept any more.
    Gone,
}

/// The answers to give now.
pub type Answers<C> = Vec<(Key, Wait<C>, Answer)>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted<C> {
    key: Key,
    waits: Vec<Wait<C>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Making<C> {
    wanted: Wanted<C>,
    /// Its program was told to end: what comes of it is of nobody.
    ended: bool,
    /// Its copy went meanwhile: what comes of it isn't kept.
    copy_gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    png: Vec<u8>,
    /// When it was last read, by [`Pictures::clock`].
    read: u64,
}

impl Kept {
    fn piece(&self, offset: u64, most: u64) -> Answer {
        let rest = usize::try_from(offset).ok().and_then(|offset| self.png.get(offset..)).unwrap_or_default();
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        Answer::Piece { offset, total: self.png.len() as u64, data: rest[..rest.len().min(most)].to_vec() }
    }
}

/// The small pictures of a core's sessions, for clients known as `C`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pictures<C> {
    /// Those to make, the newest wish last.
    waiting: Vec<Wanted<C>>,
    making: Option<Making<C>>,
    /// The session whose picture was made last.
    turn: Option<SessionId>,
    kept: BTreeMap<Key, Kept>,
    /// Counts the reads of kept ones.
    clock: u64,
    /// This host can't make any.
    never: bool,
}

impl<C> Default for Pictures<C> {
    fn default() -> Self {
        Self { waiting: Vec::new(), making: None, turn: None, kept: BTreeMap::new(), clock: 0, never: false }
    }
}

impl<C: Copy + PartialEq> Pictures<C> {
    /// `wait` is a read of `key`: what is answered now, to it or to one that
    /// waited too long behind others.
    pub fn ask(&mut self, key: Key, wait: Wait<C>) -> Answers<C> {
        self.clock += 1;
        if let Some(kept) = self.kept.get_mut(&key) {
            kept.read = self.clock;
            return vec![(key, wait, kept.piece(wait.offset, wait.most))];
        }
        if self.never {
            return vec![(key, wait, Answer::None(NoPicture::Unavailable))];
        }
        match &mut self.making {
            Some(making) if making.wanted.key == key && !making.ended => making.wanted.waits.push(wait),
            Some(_) | None => {
                let before = self.waiting.iter().position(|wanted| wanted.key == key);
                let mut wanted = before.map_or(Wanted { key, waits: Vec::new() }, |at| self.waiting.remove(at));
                wanted.waits.push(wait);
                self.waiting.push(wanted);
            }
        }
        self.shed(key.session)
    }

    /// Refuses `session`'s oldest reads past [`MOST_WAITING`].
    fn shed(&mut self, session: SessionId) -> Answers<C> {
        let mut shed = Vec::new();
        let making = self.making.iter_mut().map(|making| &mut making.wanted);
        // What is being made is the last to lose a read.
        let mut of_session: Vec<&mut Wanted<C>> =
            self.waiting.iter_mut().chain(making).filter(|wanted| wanted.key.session == session).collect();
        let mut over = of_session.iter().map(|wanted| wanted.waits.len()).sum::<usize>().saturating_sub(MOST_WAITING);
        for wanted in &mut of_session {
            let gone = over.min(wanted.waits.len());
            over -= gone;
            shed.extend(wanted.waits.drain(..gone).map(|wait| (wanted.key, wait, Answer::None(NoPicture::Unavailable))));
        }
        self.waiting.retain(|wanted| !wanted.waits.is_empty());
        shed
    }

    /// The picture to make now, if none is being made.
    pub fn next(&mut self) -> Option<Key> {
        if self.making.is_some() {
            return None;
        }
        let sessions: BTreeSet<SessionId> = self.waiting.iter().map(|wanted| wanted.key.session).collect();
        let after = sessions.iter().find(|session| self.turn.is_none_or(|turn| **session > turn));
        let session = *after.or(sessions.first())?;
        let newest = self.waiting.iter().rposition(|wanted| wanted.key.session == session)?;
        let wanted = self.waiting.remove(newest);
        let key = wanted.key;
        self.turn = Some(session);
        self.making = Some(Making { wanted, ended: false, copy_gone: false });
        Some(key)
    }

    /// Whether what is being made is nobody's wish any more, and its program
    /// is to be ended: said once.
    pub fn unwanted(&mut self) -> bool {
        match &mut self.making {
            Some(making) if making.wanted.waits.is_empty() && !making.ended => {
                making.ended = true;
                true
            }
            Some(_) | None => false,
        }
    }

    /// What was being made came to `small`: the reads that waited for it are
    /// answered, and when this host can't make any, all of them.
    pub fn made(&mut self, small: Small) -> Answers<C> {
        let Some(Making { wanted, ended, copy_gone }) = self.making.take() else {
            return Vec::new();
        };
        if ended {
            return Vec::new();
        }
        let Wanted { key, waits } = wanted;
        let refused = |answer: Answer| waits.iter().map(|wait| (key, *wait, answer.clone())).collect();
        match small {
            Small::Picture(png) => {
                self.clock += 1;
                let kept = Kept { png, read: self.clock };
                let answers = waits.iter().map(|wait| (key, *wait, kept.piece(wait.offset, wait.most))).collect();
                if !copy_gone {
                    self.keep(key, kept);
                }
                answers
            }
            Small::Undrawable => refused(Answer::None(NoPicture::Undrawable)),
            Small::Gone => refused(Answer::Gone),
            Small::Unavailable(Why::Now(_)) => refused(Answer::None(NoPicture::Unavailable)),
            Small::Unavailable(Why::Ever(_)) => {
                self.never = true;
                let mut answers: Answers<C> = refused(Answer::None(NoPicture::Unavailable));
                for Wanted { key, waits } in self.waiting.drain(..) {
                    answers.extend(waits.into_iter().map(|wait| (key, wait, Answer::None(NoPicture::Unavailable))));
                }
                answers
            }
        }
    }

    /// Keeps `kept`, and lets go of those read the longest ago for it.
    fn keep(&mut self, key: Key, kept: Kept) {
        self.kept.insert(key, kept);
        let mut used: usize = self.kept.values().map(|kept| kept.png.len()).sum();
        while used > ROOM {
            let oldest = self.kept.iter().min_by_key(|(_, kept)| kept.read).map(|(key, _)| *key);
            let Some(gone) = oldest.and_then(|key| self.kept.remove(&key)) else { break };
            used -= gone.png.len();
        }
    }

    /// `client` is gone, and its reads with it.
    pub fn forget(&mut self, client: C) {
        self.drop_waits(|_, wait| wait.client == client);
    }

    /// `client` doesn't have `session` any more, but is still there: its
    /// reads of it are refused.
    pub fn detached(&mut self, client: C, session: SessionId) -> Answers<C> {
        let gone = self.drop_waits(|key, wait| wait.client == client && key.session == session);
        gone.into_iter().map(|(key, wait)| (key, wait, Answer::Gone)).collect()
    }

    /// `session` is over: its pictures go, and its reads are refused.
    pub fn over(&mut self, session: SessionId) -> Answers<C> {
        self.kept.retain(|key, _| key.session != session);
        let gone = self.drop_waits(|key, _| key.session == session);
        gone.into_iter().map(|(key, wait)| (key, wait, Answer::Gone)).collect()
    }

    /// Copy `copy` of `session` is gone, and what was made of it.
    pub fn copy_gone(&mut self, session: SessionId, copy: SentId) {
        let is_of = |key: &Key| (key.session, key.copy) == (session, copy);
        self.kept.retain(|key, _| !is_of(key));
        if let Some(making) = &mut self.making {
            making.copy_gone |= is_of(&making.wanted.key);
        }
    }

    /// The sessions that have pictures here, or wait for one.
    pub fn sessions(&self) -> BTreeSet<SessionId> {
        let wanted = self.waiting.iter().chain(self.making.as_ref().map(|making| &making.wanted));
        self.kept.keys().chain(wanted.filter(|wanted| !wanted.waits.is_empty()).map(|wanted| &wanted.key)).map(|key| key.session).collect()
    }

    fn drop_waits(&mut self, goes: impl Fn(Key, &Wait<C>) -> bool) -> Vec<(Key, Wait<C>)> {
        let mut gone = Vec::new();
        for Wanted { key, waits } in self.waiting.iter_mut().chain(self.making.as_mut().map(|making| &mut making.wanted)) {
            gone.extend(waits.extract_if(.., |wait| goes(*key, wait)).map(|wait| (*key, wait)));
        }
        self.waiting.retain(|wanted| !wanted.waits.is_empty());
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(session: SessionId, copy: u64) -> Key {
        Key { session, copy: SentId(copy), edge: PictureEdge::new(264).unwrap() }
    }

    /// Read `req` of client `client`, whole.
    fn read(client: u8, req: RequestId) -> Wait<u8> {
        Wait { client, req, offset: 0, most: 1 << 20 }
    }

    fn png(bytes: usize) -> Small {
        Small::Picture((0..bytes).map(|at| at as u8).collect())
    }

    /// Who was answered, and with what.
    fn said(answers: Answers<u8>) -> Vec<(RequestId, Answer)> {
        answers.into_iter().map(|(_, wait, answer)| (wait.req, answer)).collect()
    }

    fn whole(bytes: usize) -> Answer {
        Answer::Piece { offset: 0, total: bytes as u64, data: (0..bytes).map(|at| at as u8).collect() }
    }

    const UNAVAILABLE: Answer = Answer::None(NoPicture::Unavailable);

    #[test]
    fn one_is_made_at_a_time_and_then_read_from_memory() {
        let mut pictures = Pictures::default();
        assert_eq!(pictures.next(), None);
        assert_eq!(pictures.ask(key(1, 1), read(7, 1)), []);
        assert_eq!(pictures.ask(key(1, 2), read(7, 2)), []);
        let first = pictures.next().unwrap();
        assert_eq!(pictures.next(), None, "one is being made");
        assert_eq!(said(pictures.made(png(9))).len(), 1);
        let second = pictures.next().unwrap();
        assert_ne!(first, second);
        assert_eq!(said(pictures.made(png(9))).len(), 1);
        assert_eq!((pictures.next(), said(pictures.ask(key(1, 1), read(7, 3)))), (None, vec![(3, whole(9))]));
        let other_edge = Key { edge: PictureEdge::new(16).unwrap(), ..key(1, 1) };
        assert_eq!((pictures.ask(other_edge, read(7, 4)), pictures.next()), (vec![], Some(other_edge)));
    }

    /// The reads of one picture are answered in the order they came, each
    /// with its own piece.
    #[test]
    fn every_read_of_a_picture_is_answered_once_it_is_made() {
        let mut pictures = Pictures::default();
        let piece = |req, offset, most| Wait { client: 7, req, offset, most };
        assert_eq!(pictures.ask(key(1, 1), piece(1, 0, 4)), []);
        assert_eq!(pictures.next(), Some(key(1, 1)));
        for wait in [piece(2, 4, 4), piece(3, 8, 4), piece(4, 10, 4), piece(5, u64::MAX, u64::MAX)] {
            assert_eq!(pictures.ask(key(1, 1), wait), []);
        }
        let answer = |offset, data: &[u8]| Answer::Piece { offset, total: 10, data: data.to_vec() };
        assert_eq!(
            said(pictures.made(png(10))),
            [(1, answer(0, &[0, 1, 2, 3])), (2, answer(4, &[4, 5, 6, 7])), (3, answer(8, &[8, 9])), (4, answer(10, &[])), (5, answer(u64::MAX, &[]))]
        );
    }

    /// A zone that scrolls on wants what it asked for last, and another zone
    /// has its turn between.
    #[test]
    fn the_newest_wish_goes_first_and_the_sessions_take_turns() {
        let mut pictures = Pictures::default();
        for (session, copy) in [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2)] {
            pictures.ask(key(session, copy), read(session as u8, copy));
        }
        // Asked for again, it is the newest.
        pictures.ask(key(1, 1), read(1, 9));
        let mut order = Vec::new();
        while let Some(next) = pictures.next() {
            order.push((next.session, next.copy.0));
            pictures.made(Small::Undrawable);
        }
        assert_eq!(order, [(1, 1), (2, 2), (1, 3), (2, 1), (1, 2)]);
    }

    /// The bound: the oldest is refused for a new one, a session's own.
    #[test]
    fn at_most_twenty_reads_wait_for_each_session() {
        let mut pictures = Pictures::default();
        pictures.ask(key(2, 1), read(8, 500));
        let most = MOST_WAITING as u64;
        for copy in 1..=most {
            assert_eq!(pictures.ask(key(1, copy), read(7, copy)), []);
        }
        assert_eq!(said(pictures.ask(key(1, most + 1), read(7, most + 1))), [(1, UNAVAILABLE)]);
        // The one that is made counts, and is the last to lose its reads.
        assert_eq!(pictures.next(), Some(key(1, most + 1)));
        assert_eq!(said(pictures.ask(key(1, most + 1), read(7, 100))), [(2, UNAVAILABLE)]);
        for req in 101..101 + most {
            assert_eq!(pictures.ask(key(1, most + 1), read(7, req)).len(), 1);
        }
        assert_eq!(said(pictures.made(png(1))).len(), MOST_WAITING);
        assert_eq!(pictures.next(), Some(key(2, 1)), "another session's waits as it did");
        assert_eq!((said(pictures.made(png(1))).len(), pictures.next()), (1, None));
    }

    #[test]
    fn each_failure_is_said_as_what_it_is() {
        for (small, answer) in [
            (Small::Undrawable, Answer::None(NoPicture::Undrawable)),
            (Small::Gone, Answer::Gone),
            (Small::Unavailable(Why::Now("no process".into())), UNAVAILABLE),
        ] {
            let mut pictures = Pictures::default();
            pictures.ask(key(1, 1), read(7, 1));
            pictures.next();
            assert_eq!(said(pictures.made(small)), [(1, answer)]);
            // Nothing of it is kept: it may be another the next time.
            assert_eq!((pictures.ask(key(1, 1), read(7, 2)), pictures.next()), (vec![], Some(key(1, 1))));
        }
    }

    /// A host that can't is asked once.
    #[test]
    fn a_host_that_cant_make_them_refuses_every_read_from_then_on() {
        let mut pictures = Pictures::default();
        for copy in 1..=3 {
            pictures.ask(key(1, copy), read(7, copy));
        }
        pictures.next();
        let answers = said(pictures.made(Small::Unavailable(Why::Ever("no filter".into()))));
        assert_eq!(answers, [(3, UNAVAILABLE), (1, UNAVAILABLE), (2, UNAVAILABLE)]);
        assert_eq!((pictures.next(), said(pictures.ask(key(1, 4), read(7, 4)))), (None, vec![(4, UNAVAILABLE)]));
    }

    /// Its client left, or let go of the session: the program is ended, once,
    /// and what it still says is of nobody. One asked for again meanwhile is
    /// made anew.
    #[test]
    fn what_nobody_waits_for_is_ended() {
        let mut pictures = Pictures::default();
        pictures.ask(key(1, 1), read(7, 1));
        pictures.ask(key(1, 1), read(8, 2));
        pictures.ask(key(1, 2), read(7, 3));
        pictures.next();
        pictures.made(png(1));
        pictures.next();
        assert!(!pictures.unwanted());
        pictures.forget(7);
        assert!(!pictures.unwanted(), "another waits for it");
        assert_eq!(said(pictures.detached(8, 2)), [], "another session");
        assert_eq!(said(pictures.detached(8, 1)), [(2, Answer::Gone)]);
        assert!(pictures.unwanted());
        assert!(!pictures.unwanted(), "said once");
        assert_eq!(pictures.ask(key(1, 1), read(9, 4)), []);
        assert_eq!((pictures.next(), pictures.made(Small::Undrawable)), (None, vec![]));
        assert_eq!(pictures.next(), Some(key(1, 1)));
        assert_eq!(said(pictures.made(png(1))), [(4, whole(1))]);
    }

    #[test]
    fn a_sessions_pictures_and_reads_go_with_it_and_a_copys_with_the_copy() {
        let mut pictures = Pictures::default();
        for (session, copy) in [(1, 1), (1, 2), (2, 1)] {
            pictures.ask(key(session, copy), read(7, 1));
            pictures.next();
            pictures.made(png(1));
        }
        pictures.copy_gone(1, SentId(1));
        assert_eq!(pictures.ask(key(1, 1), read(7, 2)), [], "made again");
        assert_eq!(pictures.ask(key(1, 2), read(7, 3)).len(), 1, "another copy stays");
        assert_eq!(pictures.sessions(), BTreeSet::from([1, 2]));
        assert_eq!(said(pictures.over(1)), [(2, Answer::Gone)]);
        assert_eq!((pictures.sessions(), pictures.next()), (BTreeSet::from([2]), None));
    }

    /// One whose copy goes while it is made is given to who waits for it, and
    /// not kept: nothing would ever read it again.
    #[test]
    fn a_picture_whose_copy_went_meanwhile_isnt_kept() {
        for (gone, kept) in [(1, false), (2, true)] {
            let mut pictures = Pictures::default();
            pictures.ask(key(1, 1), read(7, 1));
            pictures.next();
            pictures.copy_gone(1, SentId(gone));
            assert_eq!(said(pictures.made(png(9))), [(1, whole(9))]);
            assert_eq!(pictures.sessions().contains(&1), kept, "copy {gone} went");
        }
    }

    #[test]
    fn what_is_kept_stays_in_its_room_and_the_longest_unread_goes_first() {
        let mut pictures = Pictures::default();
        let make = |pictures: &mut Pictures<u8>, copy, bytes| {
            pictures.ask(key(1, copy), read(7, copy));
            assert_eq!(pictures.next(), Some(key(1, copy)));
            assert_eq!(pictures.made(png(bytes)).len(), 1);
        };
        for copy in 1..=4 {
            make(&mut pictures, copy, ROOM / 4);
        }
        // Read again, the first is no longer the oldest.
        assert_eq!(pictures.ask(key(1, 1), read(7, 9)).len(), 1);
        make(&mut pictures, 5, 1);
        let kept = |pictures: &Pictures<u8>| pictures.kept.keys().map(|key| key.copy.0).collect::<Vec<_>>();
        assert_eq!(kept(&pictures), [1, 3, 4, 5]);
        make(&mut pictures, 6, ROOM);
        assert_eq!(kept(&pictures), [6]);
        make(&mut pictures, 7, ROOM + 1);
        assert_eq!(kept(&pictures), [0; 0], "one that is too large is sent, and not kept");
    }
}
