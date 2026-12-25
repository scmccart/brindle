//! A connection's reads of kept attachments and sent files (OpenSpec change
//! `remotes-pace-transfers`, design decision 4). A zone asks for a copy from
//! a place on, once, and says what for; this asks the core for its pieces
//! (`AGENT_READ_ATTACHMENT`), each with a number of its own, and gives them
//! to the zone in order under the zone's request.
//!
//! - **Paced lane:** as many pieces of all zones together as the
//!   [`Pacer`](super::pace::Pacer) has room for, those of the first
//!   [`ReadPurpose`] first, and the reads of one purpose in turns.
//! - **Unpaced lane:** one piece of the protocol's size on its way for each
//!   zone (and store), and the next once the zone took the last.
//!
//! A zone says how much it took ([`Reads::taken`]): written to the disk, or
//! put with the picture's other pieces. On a paced lane nothing more of a
//! read is asked for while more than [`HIGH`] waits to be taken, until less
//! than [`LOW`] does (`process R9`).
//!
//! The core answers each piece it is asked for, in order. One of a read
//! that was dropped meanwhile is counted until it is answered, and then
//! thrown away.
//!
//! A small picture (OpenSpec change `agents-small-thumbnails`, decision 7) is
//! made by the core once it is asked for, which can take seconds, and other
//! reads are answered meanwhile. So its first piece goes alone, and how long
//! it takes isn't taken for a wait in the link's queues. The rest follows as
//! any read's. An image that is opened, or a download, goes past those that
//! are still made, also of pictures that nobody wants any more: the core
//! isn't told of those.
//!
//! A whole pure module (`fcis` R2, `PURE_MODULES`): the connection queues
//! what it gives and tells the zones.

use std::collections::VecDeque;
use std::num::NonZeroU64;
use std::time::Instant;

use brindle_remote_protocol::client::{AgentReadAttachment, KeptStore, MAX_PIECE, PictureEdge, ToCore};
use brindle_remote_protocol::{RequestId, SessionId};

use super::pace::{Lane, Ticket};
use crate::server::agent::ReadPurpose;

/// The bytes a zone may have waiting before its read is held, and those it
/// goes on under.
const HIGH: u64 = 4 * 1024 * 1024;
const LOW: u64 = 1024 * 1024;

/// A zone's read of copy `id` of its session's `store`, or of the small
/// picture of it `within` an edge, from byte `from` to `until`, or to its
/// end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRequest {
    pub req: RequestId,
    pub session: SessionId,
    pub store: KeptStore,
    pub id: u64,
    pub from: u64,
    pub until: Option<u64>,
    pub purpose: ReadPurpose,
    pub within: Option<PictureEdge>,
}

#[derive(Debug, PartialEq, Eq)]
struct Read {
    request: ReadRequest,
    /// Where the next piece that is asked for starts.
    next: u64,
    /// How far the zone was given it, and how far it took it.
    given: u64,
    taken: u64,
    /// The copy's length, once an answer said it.
    total: Option<u64>,
    /// Too much waits to be taken.
    held: bool,
}

impl Read {
    fn new(request: ReadRequest) -> Self {
        let from = request.from;
        Self { request, next: from, given: from, taken: from, total: None, held: false }
    }

    /// Where it ends, as far as is known. A read always asks for something,
    /// since only an answer ends it.
    fn end(&self) -> u64 {
        let until = self.request.until.unwrap_or(u64::MAX);
        match self.total {
            Some(total) => until.min(total),
            None => until.max(self.request.from.saturating_add(1)),
        }
    }

    fn left(&self) -> u64 {
        self.end().saturating_sub(self.next)
    }

    /// Whether the core still makes what it reads, as far as is known.
    fn is_made(&self) -> bool {
        self.request.within.is_some() && self.total.is_none()
    }

    /// Whether a piece of it is to be asked for now. What is made comes with
    /// its first piece, so none goes behind that one.
    fn wants_more(&self) -> bool {
        self.left() > 0 && !self.held && !(self.is_made() && self.next > self.request.from)
    }

    fn weigh(&mut self) {
        let waiting = self.given.saturating_sub(self.taken);
        self.held = if self.held { waiting >= LOW } else { waiting > HIGH };
    }

    fn ask(&self, wire: RequestId, length: Option<u64>) -> ToCore {
        let ReadRequest { session, store, id, within, .. } = self.request;
        let length = length.and_then(NonZeroU64::new);
        ToCore::AgentReadAttachment(AgentReadAttachment { req: wire, session, store, id, offset: self.next, length, within })
    }
}

/// A piece the core was asked for as request `wire` and hasn't answered.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    wire: RequestId,
    /// The zone's request; `None` once it doesn't want the piece.
    read: Option<RequestId>,
    /// What it is of, wanted or not.
    session: SessionId,
    store: KeptStore,
    from: u64,
    to: u64,
    /// On a paced lane.
    ticket: Option<Ticket>,
}

/// What the core's answer to a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The answer to no read.
    NotARead,
    /// Of a read that isn't wanted any more: thrown away.
    Unwanted,
    /// For the zone's request `req`; `last` when none follows.
    For { req: RequestId, last: bool },
}

/// The connection's reads, and the pieces on their way.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reads {
    /// `None` while there is no link.
    lane: Option<Lane>,
    /// In the order of their turns: the one that asked last is the last.
    reads: Vec<Read>,
    /// In the order asked.
    asked: VecDeque<Asked>,
}

impl Reads {
    /// A link came up, whose reads go by `lane`.
    pub fn link_up(&mut self, lane: Lane) {
        self.lane = Some(lane);
    }

    /// The link went down with every answer on its way. A sent file's read
    /// is over, as its request is; one of the user's own attachments goes on
    /// over the next link, from what the zone was given.
    pub fn link_lost(&mut self) {
        self.lane = None;
        self.asked.clear();
        self.reads.retain_mut(|read| match read.request.store {
            KeptStore::Attachments => {
                read.next = read.given;
                true
            }
            KeptStore::Sent => false,
        });
    }

    /// Every read is over, its request with it.
    pub fn drop_all(&mut self) {
        self.reads.clear();
        for asked in &mut self.asked {
            asked.read = None;
        }
    }

    /// A zone asks for `request`: its pieces are [`Reads::next`]'s.
    pub fn start(&mut self, request: ReadRequest) {
        self.reads.push(Read::new(request));
    }

    /// What is asked of the core next at `now`, `number` giving it a request
    /// of its own. The caller asks until there is nothing, after anything
    /// that may make room or want more.
    pub fn next(&mut self, now: Instant, number: impl FnOnce() -> RequestId) -> Option<ToCore> {
        let (index, length, ticket) = match self.lane.as_mut()? {
            Lane::Unpaced => {
                let asked = &self.asked;
                // A piece of a read that the zone dropped for this one too.
                let on_way = |of: &ReadRequest| asked.iter().any(|asked| (asked.session, asked.store) == (of.session, of.store));
                let waits = |read: &Read| read.taken < read.given || on_way(&read.request);
                let index = self.reads.iter().position(|read| read.left() > 0 && !waits(read))?;
                (index, None, None)
            }
            Lane::Paced(pacer) => {
                let wants = self.reads.iter().enumerate().filter(|(_, read)| read.wants_more());
                // The first of them that has the first purpose.
                let (index, read) = wants.min_by_key(|(_, read)| read.request.purpose)?;
                let bytes = match read.request.purpose {
                    ReadPurpose::Shown | ReadPurpose::Download => pacer.room_before_untimed(read.left(), now),
                    ReadPurpose::Thumbnail => pacer.room(read.left(), now),
                }?;
                let ticket = if read.is_made() { pacer.sent_untimed(bytes, now) } else { pacer.sent(bytes, now) };
                (index, Some(bytes as u64), Some(ticket))
            }
        };
        let mut read = self.reads.remove(index);
        let wire = number();
        let message = read.ask(wire, length);
        let (from, to) = (read.next, read.next.saturating_add(length.unwrap_or(MAX_PIECE as u64)));
        let ReadRequest { req, session, store, .. } = read.request;
        self.asked.push_back(Asked { wire, read: Some(req), session, store, from, to, ticket });
        read.next = to;
        self.reads.push(read);
        Some(message)
    }

    /// The answer to `wire` came at `now`: the zone's request it was for.
    fn answer(&mut self, wire: RequestId, now: Instant) -> Option<Asked> {
        let index = self.asked.iter().position(|asked| asked.wire == wire)?;
        let mut asked = self.asked.remove(index)?;
        match (&mut self.lane, asked.ticket.take()) {
            (Some(Lane::Paced(pacer)), Some(ticket)) => pacer.arrived(ticket, now),
            (Some(Lane::Paced(_) | Lane::Unpaced) | None, _) => {}
        }
        Some(asked)
    }

    /// Request `wire` was answered at `now` with `len` bytes from `offset`
    /// of a copy of `total`.
    pub fn answered(&mut self, wire: RequestId, now: Instant, offset: u64, total: u64, len: usize) -> Answer {
        let Some(asked) = self.answer(wire, now) else { return Answer::NotARead };
        let Some(req) = asked.read else { return Answer::Unwanted };
        let Some(read) = self.reads.iter_mut().find(|read| read.request.req == req) else { return Answer::Unwanted };
        let after = offset.saturating_add(len as u64);
        // What doesn't follow the pieces before it goes to the zone as it
        // is, which then fails the read; and an empty piece before the end
        // would be asked for again for ever.
        let follows = offset == asked.from && offset == read.given && read.total.is_none_or(|known| known == total);
        read.total = Some(total);
        let end = read.end();
        if !follows || after >= end || len == 0 {
            self.drop(req);
            return Answer::For { req, last: true };
        }
        read.given = after;
        read.weigh();
        if after != asked.to {
            // Not as long as it was asked for: those asked for after it
            // start in the wrong place.
            read.next = after;
            self.unwant(req);
        }
        Answer::For { req, last: false }
    }

    /// Request `wire` was refused at `now`: its read is over, and
    /// [`Answer::For`] says whose it was.
    pub fn refused(&mut self, wire: RequestId, now: Instant) -> Answer {
        match self.answer(wire, now) {
            None => Answer::NotARead,
            Some(Asked { read: None, .. }) => Answer::Unwanted,
            Some(Asked { read: Some(req), .. }) => {
                self.drop(req);
                Answer::For { req, last: true }
            }
        }
    }

    /// The zone took what it was given for `req` up to byte `upto`.
    pub fn taken(&mut self, req: RequestId, upto: u64) {
        if let Some(read) = self.reads.iter_mut().find(|read| read.request.req == req) {
            read.taken = read.taken.max(upto.min(read.given));
            read.weigh();
        }
    }

    /// The zone doesn't want `req` any more: nothing more is asked for, and
    /// what comes for it is thrown away.
    pub fn drop(&mut self, req: RequestId) {
        self.reads.retain(|read| read.request.req != req);
        self.unwant(req);
    }

    fn unwant(&mut self, req: RequestId) {
        for asked in self.asked.iter_mut().filter(|asked| asked.read == Some(req)) {
            asked.read = None;
        }
    }

    /// The reads of `session`.
    pub fn of_session(&self, session: SessionId) -> Vec<RequestId> {
        self.reads.iter().filter(|read| read.request.session == session).map(|read| read.request.req).collect()
    }

    /// Whether `req` is a read of `session`.
    pub fn is_of(&self, req: RequestId, session: SessionId) -> bool {
        self.reads.iter().any(|read| (read.request.req, read.request.session) == (req, session))
    }

    /// Whether `wire`, with the writer, is still to go out, and the zone's
    /// request it is for: one of a link that went down isn't, and one that
    /// is counted goes whoever wants it, since only its answer frees its
    /// place.
    pub fn goes(&self, wire: RequestId) -> Option<Option<RequestId>> {
        self.asked.iter().find(|asked| asked.wire == wire).map(|asked| asked.read)
    }

    /// The bytes on their way.
    #[cfg(test)]
    pub fn on_way(&self) -> usize {
        match &self.lane {
            Some(Lane::Paced(pacer)) => pacer.on_way(),
            Some(Lane::Unpaced) | None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const LINK: Duration = Duration::from_millis(40);
    const LONG: u64 = 50 * 1024 * 1024;

    fn read(req: RequestId, session: SessionId, purpose: ReadPurpose) -> ReadRequest {
        ReadRequest { req, session, store: KeptStore::Sent, id: req, from: 0, until: None, purpose, within: None }
    }

    fn small(req: RequestId, session: SessionId) -> ReadRequest {
        ReadRequest { within: PictureEdge::new(264), ..read(req, session, ReadPurpose::Thumbnail) }
    }

    /// Reads on a link that is up, their pieces numbered from 100.
    struct Asking {
        reads: Reads,
        now: Instant,
        number: RequestId,
        /// What [`Asking::turns`] left on its way.
        waiting: VecDeque<Piece>,
    }

    /// What the core was asked: the request, the copy, and the bytes.
    type Piece = (RequestId, u64, u64, Option<u64>);

    impl Asking {
        fn on(lane: Lane) -> Self {
            let mut reads = Reads::default();
            reads.link_up(lane);
            Self { reads, now: Instant::now(), number: 100, waiting: VecDeque::new() }
        }

        fn paced() -> Self {
            Self::on(Lane::new(true))
        }

        fn goes(&mut self) -> Vec<Piece> {
            let mut pieces = Vec::new();
            while let Some(message) = self.reads.next(self.now, || {
                self.number += 1;
                self.number
            }) {
                let ToCore::AgentReadAttachment(asked) = message else { panic!("{message:?}") };
                pieces.push((asked.req, asked.id, asked.offset, asked.length.map(NonZeroU64::get)));
            }
            pieces
        }

        /// The core answers `piece` whole, of a copy of `total`.
        fn answer(&mut self, piece: Piece, total: u64) -> Answer {
            let (wire, _, offset, length) = piece;
            let len = length.unwrap_or(MAX_PIECE as u64).min(total.saturating_sub(offset));
            self.reads.answered(wire, self.now, offset, total, len as usize)
        }

        /// The copies the next `count` pieces are of, each answered as it
        /// comes.
        fn turns(&mut self, count: usize) -> Vec<u64> {
            let mut order = Vec::new();
            while order.len() < count {
                let more = self.goes();
                self.waiting.extend(more);
                let piece = self.waiting.pop_front().expect("a piece on its way");
                order.push(piece.1);
                self.now += LINK;
                if let Answer::For { req, .. } = self.answer(piece, LONG) {
                    self.reads.taken(req, LONG);
                }
            }
            order
        }
    }

    /// Its pieces are asked for a few at a time, each with its length, and
    /// come under the zone's one request, the last said to be so.
    #[test]
    fn a_read_goes_in_pieces_under_the_zones_request() {
        let mut asking = Asking::paced();
        asking.reads.start(ReadRequest { from: 10, ..read(1, 5, ReadPurpose::Download) });
        let first = asking.goes();
        assert_eq!(first, [(101, 1, 10, Some(4096)), (102, 1, 4106, Some(4096)), (103, 1, 8202, Some(4096)), (104, 1, 12_298, Some(4096))]);
        asking.now += LINK;
        assert_eq!(asking.answer(first[0], 20_000), Answer::For { req: 1, last: false });
        let more = asking.goes();
        assert_eq!(more, [(105, 1, 16_394, Some(3606))], "no more than there is");
        for piece in &first[1..] {
            assert_eq!(asking.answer(*piece, 20_000), Answer::For { req: 1, last: false });
        }
        assert_eq!((asking.goes(), asking.reads.on_way()), (vec![], 3606));
        assert_eq!(asking.answer(more[0], 20_000), Answer::For { req: 1, last: true });
        assert_eq!((asking.reads.on_way(), asking.answer(more[0], 20_000)), (0, Answer::NotARead));
    }

    /// `agents-small-thumbnails`: one piece goes until the picture is made,
    /// while a download beside it goes on, answered before it; then the rest
    /// goes. A second of making changes nothing for the download.
    #[test]
    fn a_small_picture_is_asked_for_with_one_piece_until_it_is_made() {
        let mut asking = Asking::paced();
        asking.reads.start(small(1, 5));
        let first = asking.goes();
        assert_eq!(first, [(101, 1, 0, Some(4096))]);
        asking.reads.start(read(2, 6, ReadPurpose::Download));
        let others = asking.goes();
        assert_eq!(others.iter().map(|piece| piece.1).collect::<Vec<_>>(), [2; 4], "a window of its own");
        asking.now += LINK;
        for piece in others {
            assert_eq!(asking.answer(piece, 16_384), Answer::For { req: 2, last: piece.2 == 12_288 });
        }
        asking.now += Duration::from_secs(1);
        assert_eq!(asking.goes(), [], "it isn't made yet");
        assert_eq!(asking.answer(first[0], 10_000), Answer::For { req: 1, last: false });
        // The download opened the window, and the second didn't close it.
        let rest = asking.goes();
        assert_eq!(rest, [(106, 1, 4096, Some(5904))]);
        assert_eq!(asking.answer(rest[0], 10_000), Answer::For { req: 1, last: true });

        // One that comes whole, and one that was dropped and goes on.
        asking.reads.start(small(3, 5));
        let piece = asking.goes();
        assert_eq!(asking.answer(piece[0], 900), Answer::For { req: 3, last: true });
        asking.reads.start(ReadRequest { from: 5000, ..small(4, 5) });
        let piece = asking.goes();
        assert_eq!(piece.iter().map(|piece| piece.2).collect::<Vec<_>>(), [5000]);
        assert_eq!(asking.reads.refused(piece[0].0, asking.now), Answer::For { req: 4, last: true });
        assert_eq!(asking.reads.on_way(), 0);
    }

    /// A person who scrolled past pictures and opens an image doesn't wait
    /// until the core made those: their places are theirs alone, and what
    /// else is on its way keeps its own.
    #[test]
    fn an_image_that_is_opened_doesnt_wait_for_pictures_that_are_still_made() {
        let mut asking = Asking::paced();
        for (req, session) in (1..=4).zip(1..) {
            asking.reads.start(small(req, session));
        }
        assert_eq!(asking.goes().len(), 4, "a fresh link is full");
        for req in 1..=4 {
            asking.reads.drop(req);
        }
        asking.reads.start(small(5, 5));
        assert_eq!(asking.goes(), [], "another thumbnail waits");
        asking.reads.start(read(6, 5, ReadPurpose::Shown));
        let shown = asking.goes();
        assert_eq!(shown.iter().map(|piece| piece.1).collect::<Vec<_>>(), [6; 4], "as many as with nothing before it");
        asking.reads.start(read(7, 5, ReadPurpose::Download));
        assert_eq!(asking.goes(), [], "which are counted for the next");
        // Each place comes back with its answer, whoever has it.
        for wire in 101..=104 {
            assert_eq!(asking.reads.refused(wire, asking.now), Answer::Unwanted);
        }
        asking.now += LINK;
        for piece in shown {
            assert!(matches!(asking.answer(piece, 16_384), Answer::For { req: 6, .. }));
        }
        assert_eq!(asking.reads.on_way(), 0);
    }

    /// The message has its edge, and no other read's does.
    #[test]
    fn a_small_picture_is_asked_for_by_its_edge() {
        let mut reads = Reads::default();
        reads.link_up(Lane::new(true));
        reads.start(small(1, 5));
        let edge = |message: Option<ToCore>| {
            let Some(ToCore::AgentReadAttachment(asked)) = message else { panic!("{message:?}") };
            asked.within
        };
        assert_eq!(edge(reads.next(Instant::now(), || 7)), PictureEdge::new(264));
        reads.start(read(2, 5, ReadPurpose::Shown));
        assert_eq!(edge(reads.next(Instant::now(), || 8)), None);
    }

    /// The pieces asked for past the end of a short copy are thrown away,
    /// and an empty copy is whole with its first answer.
    #[test]
    fn a_copy_shorter_than_what_was_asked_for_ends_with_its_last_byte() {
        for (total, whole) in [(5000, 1), (4096, 0), (0, 0)] {
            let mut asking = Asking::paced();
            asking.reads.start(read(1, 5, ReadPurpose::Shown));
            let pieces = asking.goes();
            for (index, piece) in pieces.iter().enumerate() {
                let wants = match index.cmp(&whole) {
                    std::cmp::Ordering::Less => Answer::For { req: 1, last: false },
                    std::cmp::Ordering::Equal => Answer::For { req: 1, last: true },
                    std::cmp::Ordering::Greater => Answer::Unwanted,
                };
                assert_eq!(asking.answer(*piece, total), wants, "{total}, piece {index}");
            }
            assert_eq!((asking.reads.on_way(), asking.goes()), (0, vec![]));
        }
    }

    /// A read that wants only the start of a copy gets that, and one that
    /// wants nothing of it still gets an answer.
    #[test]
    fn a_read_ends_where_the_zone_said() {
        let mut asking = Asking::paced();
        asking.reads.start(ReadRequest { until: Some(5000), ..read(1, 5, ReadPurpose::Shown) });
        let pieces = asking.goes();
        assert_eq!(pieces, [(101, 1, 0, Some(4096)), (102, 1, 4096, Some(904))]);
        asking.answer(pieces[0], LONG);
        assert_eq!(asking.answer(pieces[1], LONG), Answer::For { req: 1, last: true });
        asking.reads.start(ReadRequest { until: Some(0), ..read(2, 5, ReadPurpose::Shown) });
        let pieces = asking.goes();
        assert_eq!(pieces, [(103, 2, 0, Some(1))]);
        assert_eq!(asking.answer(pieces[0], 0), Answer::For { req: 2, last: true });
    }

    #[test]
    fn the_open_image_goes_first_then_downloads_then_thumbnails() {
        let mut asking = Asking::paced();
        asking.reads.start(read(1, 5, ReadPurpose::Thumbnail));
        asking.reads.start(read(2, 6, ReadPurpose::Download));
        assert!(asking.turns(20).iter().all(|copy| *copy == 2));
        asking.reads.start(read(3, 7, ReadPurpose::Shown));
        // Those on their way come first.
        let turns = asking.turns(60);
        let opened = turns.iter().position(|copy| *copy == 3).expect("its turn");
        assert!(turns[opened..].iter().all(|copy| *copy == 3), "{turns:?}");
        asking.reads.drop(3);
        asking.reads.drop(2);
        assert_eq!(asking.turns(200).last(), Some(&1));
    }

    #[test]
    fn the_zones_of_one_purpose_take_turns() {
        let mut asking = Asking::paced();
        for zone in 1..=3 {
            asking.reads.start(read(zone, zone as SessionId, ReadPurpose::Thumbnail));
        }
        let turns = asking.turns(30);
        assert!(turns.chunks(3).all(|round| round == [1, 2, 3]), "{turns:?}");
    }

    /// The spec's "Three zones": together no more than one is on its way.
    #[test]
    fn all_zones_share_one_window() {
        let mut asking = Asking::paced();
        for zone in 1..=9 {
            asking.reads.start(read(zone, zone as SessionId, ReadPurpose::Thumbnail));
        }
        assert_eq!((asking.goes().len(), asking.reads.on_way()), (4, 16 * 1024));
    }

    /// Dropped with pieces on their way: nothing more is asked for, and they
    /// count until they come.
    #[test]
    fn a_dropped_reads_answers_still_count_until_they_arrive() {
        let mut asking = Asking::paced();
        asking.reads.start(read(1, 5, ReadPurpose::Thumbnail));
        let pieces = asking.goes();
        asking.reads.drop(1);
        asking.reads.start(read(2, 5, ReadPurpose::Shown));
        assert_eq!((asking.goes(), asking.reads.on_way()), (vec![], 16 * 1024));
        assert_eq!(asking.reads.goes(pieces[0].0), Some(None), "it goes out if it hadn't, or its place is lost");
        asking.now += LINK;
        assert_eq!(asking.answer(pieces[0], LONG), Answer::Unwanted);
        assert_eq!(asking.goes().iter().map(|piece| piece.1).collect::<Vec<_>>(), [2]);
        assert_eq!(asking.reads.refused(pieces[1].0, asking.now), Answer::Unwanted, "refused, it is as good");
        for piece in &pieces[2..] {
            asking.answer(*piece, LONG);
        }
        assert_eq!(asking.reads.goes(pieces[0].0), None);
        asking.reads.drop(9);
        assert_eq!(asking.reads.of_session(5), [2]);
        assert!(asking.reads.is_of(2, 5) && !asking.reads.is_of(2, 6) && !asking.reads.is_of(1, 5));
    }

    /// A refusal ends the read, once, and frees its place.
    #[test]
    fn a_refused_read_is_over() {
        let mut asking = Asking::paced();
        asking.reads.start(read(1, 5, ReadPurpose::Shown));
        let pieces = asking.goes();
        assert_eq!(asking.reads.refused(pieces[0].0, asking.now), Answer::For { req: 1, last: true });
        for piece in &pieces[1..] {
            assert_eq!(asking.reads.refused(piece.0, asking.now), Answer::Unwanted);
        }
        assert_eq!((asking.goes(), asking.reads.on_way()), (vec![], 0));
        assert_eq!(asking.reads.refused(999, asking.now), Answer::NotARead);
    }

    /// A zone that is slower than the link: nothing past the high mark is
    /// asked for until it took all but the low one.
    #[test]
    fn a_read_is_held_while_its_zone_is_behind_and_then_goes_on() {
        let mut asking = Asking::paced();
        asking.reads.start(read(1, 5, ReadPurpose::Download));
        let (mut given, mut waiting) = (0, VecDeque::from(asking.goes()));
        while let Some(piece) = waiting.pop_front() {
            asking.now += Duration::from_micros(100);
            asking.answer(piece, LONG);
            given = piece.2 + piece.3.unwrap();
            waiting.extend(asking.goes());
        }
        assert!(given > HIGH && given <= HIGH + 3 * 1024 * 1024, "{given}");
        asking.reads.taken(1, given - LOW);
        assert_eq!(asking.goes(), [], "not yet");
        // Another zone isn't held for it.
        asking.reads.start(read(2, 6, ReadPurpose::Thumbnail));
        let other = asking.goes();
        assert!(!other.is_empty() && other.iter().all(|piece| piece.1 == 2));
        for piece in other {
            asking.answer(piece, 1);
        }
        asking.reads.taken(1, given - LOW + 1);
        assert_eq!(asking.goes().first().map(|piece| (piece.1, piece.2)), Some((1, given)));
        asking.reads.taken(1, u64::MAX);
        asking.reads.taken(9, 1);
    }

    /// Without `paced`: today's pieces, one on its way for each zone's read,
    /// no length, and the next when the zone took the last.
    #[test]
    fn an_unpaced_read_goes_a_whole_piece_at_a_time_once_the_last_was_taken() {
        let mut asking = Asking::on(Lane::new(false));
        asking.reads.start(read(1, 5, ReadPurpose::Download));
        asking.reads.start(read(2, 6, ReadPurpose::Thumbnail));
        let pieces = asking.goes();
        assert_eq!(pieces, [(101, 1, 0, None), (102, 2, 0, None)], "each zone its own");
        let total = MAX_PIECE as u64 + 7;
        assert_eq!(asking.answer(pieces[0], total), Answer::For { req: 1, last: false });
        assert_eq!(asking.goes(), [], "it isn't written yet");
        asking.reads.taken(1, MAX_PIECE as u64);
        let next = asking.goes();
        assert_eq!(next, [(103, 1, MAX_PIECE as u64, None)]);
        assert_eq!(asking.answer(next[0], total), Answer::For { req: 1, last: true });
        // A core that gives less than a piece holds is asked for the rest.
        assert_eq!(asking.reads.answered(102, asking.now, 0, 9, 4), Answer::For { req: 2, last: false });
        asking.reads.taken(2, 4);
        assert_eq!(asking.goes(), [(104, 2, 4, None)]);
        assert_eq!(asking.answer((104, 2, 4, None), 9), Answer::For { req: 2, last: true });
    }

    /// A core that gives less than was asked for leaves a gap: what was
    /// asked for after it is thrown away and asked for again, so nothing is
    /// lost or doubled.
    #[test]
    fn a_short_answer_is_gone_on_from() {
        let mut asking = Asking::paced();
        asking.reads.start(read(1, 5, ReadPurpose::Shown));
        let pieces = asking.goes();
        asking.now += LINK;
        assert_eq!(asking.reads.answered(pieces[0].0, asking.now, 0, LONG, 1000), Answer::For { req: 1, last: false });
        assert_eq!(asking.goes(), [(105, 1, 1000, Some(4096))]);
        for piece in &pieces[1..] {
            assert_eq!(asking.answer(*piece, LONG), Answer::Unwanted);
        }
        assert_eq!(asking.answer((105, 1, 1000, Some(4096)), LONG), Answer::For { req: 1, last: false });
    }

    /// What can't be this copy's next piece goes to the zone, which fails
    /// it, and the read is over: another place, another length, and nothing
    /// before the end.
    #[test]
    fn an_answer_out_of_step_ends_the_read() {
        for (offset, total, len) in [(1, LONG, 10), (4096, LONG + 1, 10), (4096, LONG, 0), (u64::MAX, LONG, 10)] {
            let mut asking = Asking::paced();
            asking.reads.start(read(1, 5, ReadPurpose::Shown));
            let pieces = asking.goes();
            asking.answer(pieces[0], LONG);
            let answer = asking.reads.answered(pieces[1].0, asking.now, offset, total, len);
            assert_eq!(answer, Answer::For { req: 1, last: true }, "{offset} {total} {len}");
            assert_eq!(asking.answer(pieces[2], LONG), Answer::Unwanted);
        }
        // The answers in another order than they were asked.
        let mut asking = Asking::paced();
        asking.reads.start(read(1, 5, ReadPurpose::Shown));
        let pieces = asking.goes();
        assert_eq!(asking.answer(pieces[1], LONG), Answer::For { req: 1, last: true });
    }

    /// A lost link: a sent file's read is over with its request, and one of
    /// the user's own attachments goes on from what arrived, on a link of
    /// either kind. A new link starts from a small window.
    #[test]
    fn a_kept_attachments_read_goes_on_over_the_next_link() {
        for paced in [true, false] {
            let mut asking = Asking::paced();
            asking.reads.start(ReadRequest { store: KeptStore::Attachments, ..read(1, 5, ReadPurpose::Shown) });
            asking.reads.start(read(2, 5, ReadPurpose::Shown));
            asking.reads.start(ReadRequest { store: KeptStore::Attachments, ..read(3, 6, ReadPurpose::Shown) });
            let pieces = asking.goes();
            assert_eq!(pieces.iter().map(|piece| piece.1).collect::<Vec<_>>(), [1, 2, 3, 1]);
            asking.answer(pieces[0], LONG);
            asking.reads.taken(1, 4096);
            asking.reads.link_lost();
            assert_eq!((asking.goes(), asking.reads.on_way()), (vec![], 0));
            assert_eq!(asking.reads.goes(pieces[1].0), None, "the writer leaves it out");
            asking.reads.link_up(Lane::new(paced));
            let length = paced.then_some(4096);
            assert_eq!(asking.goes()[..2], [(105, 3, 0, length), (106, 1, 4096, length)]);
            assert_eq!(asking.answer(pieces[3], LONG), Answer::NotARead);
            asking.reads.drop_all();
            assert_eq!((asking.goes(), asking.reads.of_session(5)), (vec![], vec![]));
        }
    }
}
