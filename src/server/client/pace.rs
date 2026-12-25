//! How many bytes of files may be on their way over a remote's connection
//! (OpenSpec change `remotes-pace-transfers`, design decisions 2, 3, and
//! 6), so that a key press doesn't wait behind a file.
//!
//! A link has a [`Lane`] for uploads and one for reads. A paced lane's
//! [`Pacer`] keeps a window, the most bytes on their way at once. What a
//! piece's trip (from when it was sent or asked for until the answer) takes
//! beyond the shortest one was spent waiting in queues, and the window grows
//! or shrinks until that is about [`TARGET`].
//!
//! Each piece on its way is a [`Ticket`] that its owner gives back once, so
//! no byte is counted for ever or taken off twice. Nothing here needs a
//! timer: the window changes only as answers come, and one piece may always
//! go when none is on its way.
//!
//! A whole pure module (`fcis` R2, `PURE_MODULES`): every method that needs
//! the time is given it.

use std::time::{Duration, Instant};

/// How long pieces wait in queues, about. A key waits for the piece in
/// front of it too, and the window overshoots as a transfer starts.
const TARGET: Duration = Duration::from_millis(40);
/// The least the window shrinks to.
const FLOOR: usize = 8 * 1024;
/// The window a link starts with.
const START: usize = 16 * 1024;
/// The most the window grows to: `ssh` has no more than this on its way.
const CEILING: usize = 2 * 1024 * 1024;
/// A piece is a quarter of the window, within these.
const LEAST_PIECE: usize = 4 * 1024;
const MOST_PIECE: usize = 64 * 1024;
/// How long the shortest trip is believed, and how long an unused lane
/// keeps what it learned.
const KEEP: Duration = Duration::from_secs(10);

/// How a link's files go in one direction.
#[derive(Debug, PartialEq, Eq)]
pub enum Lane {
    /// This machine's core, or one that takes no paced transfers: a piece
    /// of the protocol's size after another, and nothing measured.
    Unpaced,
    Paced(Pacer),
}

impl Lane {
    /// A lane of a link that just came up.
    pub fn new(paced: bool) -> Self {
        if paced { Self::Paced(Pacer::default()) } else { Self::Unpaced }
    }

    pub fn is_paced(&self) -> bool {
        match self {
            Self::Unpaced => false,
            Self::Paced(_) => true,
        }
    }
}

/// A piece on its way, counted in its [`Pacer`]'s window until it is given
/// back ([`Pacer::arrived`], [`Pacer::given_up`]).
#[derive(Debug, PartialEq, Eq)]
#[must_use = "its bytes are counted until it is given back"]
pub struct Ticket {
    bytes: usize,
    sent: Instant,
    trip: Trip,
}

/// What a piece's trip says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trip {
    /// How long the pieces wait in queues.
    Waits,
    /// The same, sent while the link's own delay was measured again.
    Measures,
    /// Nothing: the core works on the answer first.
    Untimed,
}

impl Trip {
    /// How many of a piece's `bytes` the core works on first.
    fn untimed(self, bytes: usize) -> usize {
        match self {
            Self::Untimed => bytes,
            Self::Waits | Self::Measures => 0,
        }
    }
}

/// The shortest trip lately, which is the link's own delay, and when it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shortest {
    trip: Duration,
    at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The window is `window`.
    Open,
    /// The window is the floor until `left` more bytes sent since came:
    /// their shortest trip is the link's delay. Without this a link that
    /// became slower would look like a queue for ever.
    Measuring { left: usize, shortest: Option<Duration> },
}

/// The window of one direction of a link.
#[derive(Debug, PartialEq, Eq)]
pub struct Pacer {
    window: usize,
    on_way: usize,
    /// Those of them that the core works on first.
    untimed: usize,
    phase: Phase,
    shortest: Option<Shortest>,
    /// The bytes that came since the window last changed.
    round: usize,
    /// A piece had to wait for room since then.
    limited: bool,
    /// When a piece last went or came.
    used: Option<Instant>,
}

impl Default for Pacer {
    fn default() -> Self {
        Self { window: START, on_way: 0, untimed: 0, phase: Phase::Open, shortest: None, round: 0, limited: false, used: None }
    }
}

impl Pacer {
    /// The most bytes that may be on their way now.
    fn window(&self) -> usize {
        match self.phase {
            Phase::Open => self.window,
            Phase::Measuring { .. } => FLOOR,
        }
    }

    /// How long the next piece is at `now`, of `left` bytes that are still
    /// to go; `None` when it has to wait for one that is on its way.
    pub fn room(&mut self, left: u64, now: Instant) -> Option<usize> {
        self.room_beside(self.on_way, left, now)
    }

    /// The same for one that goes before what the core still works on
    /// ([`Pacer::sent_untimed`]), however long that takes: only the others
    /// are in its way. Those had room, so at most a second window is on its
    /// way.
    pub fn room_before_untimed(&mut self, left: u64, now: Instant) -> Option<usize> {
        self.room_beside(self.on_way.saturating_sub(self.untimed), left, now)
    }

    /// The same beside `on_way` bytes.
    fn room_beside(&mut self, on_way: usize, left: u64, now: Instant) -> Option<usize> {
        // After a while the link may be another one, and a window that was
        // right for it would put seconds in front of a key.
        if self.on_way == 0 && self.used.is_some_and(|used| now.saturating_duration_since(used) > KEEP) {
            *self = Self::default();
        }
        let window = self.window();
        let piece = (window / 4).clamp(LEAST_PIECE, MOST_PIECE);
        let piece = usize::try_from(left).map_or(piece, |left| left.min(piece));
        if piece == 0 {
            return None;
        }
        if on_way > 0 && on_way + piece > window {
            self.limited = true;
            return None;
        }
        Some(piece)
    }

    /// A piece of `bytes` goes at `now`.
    pub fn sent(&mut self, bytes: usize, now: Instant) -> Ticket {
        let trip = match self.phase {
            Phase::Open => Trip::Waits,
            Phase::Measuring { .. } => Trip::Measures,
        };
        self.ticket(bytes, now, trip)
    }

    /// The same of one that the core works on before it answers, as a small
    /// picture that it makes first (OpenSpec change
    /// `agents-small-thumbnails`, decision 7): it is on its way like any
    /// other, and how long it takes says nothing of the link.
    pub fn sent_untimed(&mut self, bytes: usize, now: Instant) -> Ticket {
        self.ticket(bytes, now, Trip::Untimed)
    }

    fn ticket(&mut self, bytes: usize, now: Instant, trip: Trip) -> Ticket {
        self.on_way += bytes;
        self.untimed += trip.untimed(bytes);
        self.used = Some(now);
        Ticket { bytes, sent: now, trip }
    }

    /// The answer to `ticket`'s piece came at `now`.
    pub fn arrived(&mut self, ticket: Ticket, now: Instant) {
        let Ticket { bytes, sent, trip: says } = ticket;
        self.off_way(&ticket);
        self.used = Some(now);
        let measures = match says {
            Trip::Waits => false,
            Trip::Measures => true,
            Trip::Untimed => return,
        };
        let trip = now.saturating_duration_since(sent);
        match &mut self.phase {
            Phase::Measuring { left, shortest } => {
                // One sent before waited behind the window there was.
                if !measures {
                    return;
                }
                let least = shortest.map_or(trip, |shortest| shortest.min(trip));
                *left = left.saturating_sub(bytes);
                *shortest = Some(least);
                if *left == 0 {
                    self.shortest = Some(Shortest { trip: least, at: now });
                    self.phase = Phase::Open;
                    (self.round, self.limited) = (0, false);
                }
            }
            Phase::Open => {
                let shortest = match self.shortest {
                    Some(shortest) if shortest.trip < trip => shortest,
                    Some(_) | None => *self.shortest.insert(Shortest { trip, at: now }),
                };
                self.round += bytes;
                if self.round >= self.window.min(self.on_way + bytes) {
                    self.resize(shortest.trip, trip);
                }
                if now.saturating_duration_since(shortest.at) > KEEP {
                    self.phase = Phase::Measuring { left: 2 * FLOOR, shortest: None };
                }
            }
        }
    }

    /// A window's worth came, the last of it after `trip`: the window
    /// follows, by at most twofold. It grows only when it held a piece back,
    /// or a transfer slower than the link would open it for nothing.
    fn resize(&mut self, shortest: Duration, trip: Duration) {
        let factor = ((shortest + TARGET).as_secs_f64() / trip.as_secs_f64().max(1e-6)).clamp(0.5, 2.0);
        if factor < 1.0 || self.limited {
            self.window = ((self.window as f64 * factor) as usize).clamp(FLOOR, CEILING);
        }
        (self.round, self.limited) = (0, false);
    }

    /// `ticket`'s piece will never be answered: its bytes are no longer on
    /// their way, and say nothing of the link.
    pub fn given_up(&mut self, ticket: Ticket) {
        self.off_way(&ticket);
    }

    fn off_way(&mut self, Ticket { bytes, trip, .. }: &Ticket) {
        self.on_way = self.on_way.saturating_sub(*bytes);
        self.untimed = self.untimed.saturating_sub(trip.untimed(*bytes));
    }

    /// The bytes on their way.
    #[cfg(test)]
    pub fn on_way(&self) -> usize {
        self.on_way
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use brindle_remote_protocol::RequestId;
    use brindle_remote_protocol::client::{AgentUploadGot, AttachmentPiece, KeptStore, Request, ToClient, ToCore, UploadKind};

    use super::super::reads::{Answer, ReadRequest, Reads};
    use super::super::upload::{Answered, UploadRequest, Uploads, Written};
    use super::*;
    use crate::server::agent::ReadPurpose;

    const LINK: Duration = Duration::from_millis(40);
    const KIB: usize = 1024;

    /// Sends pieces while there is room, and gives them.
    fn fill(pacer: &mut Pacer, now: Instant) -> Vec<Ticket> {
        let mut tickets = Vec::new();
        while let Some(bytes) = pacer.room(u64::MAX, now) {
            tickets.push(pacer.sent(bytes, now));
        }
        tickets
    }

    /// Rounds of a full window, each back after `trip`.
    fn rounds(pacer: &mut Pacer, now: &mut Instant, count: usize, trip: Duration) {
        for _ in 0..count {
            let tickets = fill(pacer, *now);
            *now += trip;
            for ticket in tickets {
                pacer.arrived(ticket, *now);
            }
        }
    }

    #[test]
    fn a_link_starts_with_four_small_pieces() {
        let mut pacer = Pacer::default();
        let tickets = fill(&mut pacer, Instant::now());
        assert_eq!(tickets.iter().map(|ticket| ticket.bytes).collect::<Vec<_>>(), [4 * KIB; 4]);
        assert_eq!(pacer.on_way(), START);
    }

    #[test]
    fn the_window_grows_while_nothing_waits_and_stops_at_its_ceiling() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 1, LINK);
        assert_eq!(pacer.window, 2 * START);
        rounds(&mut pacer, &mut now, 20, LINK);
        assert_eq!(pacer.window, 2 * 1024 * KIB, "what `ssh` has on its way");
        assert_eq!(pacer.room(u64::MAX, now), Some(MOST_PIECE));
    }

    /// A transfer that never fills the window says nothing of a larger one.
    #[test]
    fn the_window_grows_only_when_it_held_a_piece_back() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        for _ in 0..50 {
            let ticket = pacer.sent(4 * KIB, now);
            now += LINK;
            pacer.arrived(ticket, now);
        }
        assert_eq!(pacer.window, START);
    }

    #[test]
    fn the_window_shrinks_when_pieces_wait_and_stays_over_its_floor() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 6, LINK);
        let open = pacer.window;
        rounds(&mut pacer, &mut now, 1, LINK + 4 * TARGET);
        assert!(pacer.window < open, "{} and {open}", pacer.window);
        rounds(&mut pacer, &mut now, 20, 10 * LINK);
        assert_eq!(pacer.window, FLOOR);
        assert_eq!(pacer.room(u64::MAX, now), Some(LEAST_PIECE));
    }

    /// Waiting about the target leaves the window as it is.
    #[test]
    fn the_window_settles_where_pieces_wait_for_the_target() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 4, LINK);
        let settled = pacer.window;
        rounds(&mut pacer, &mut now, 20, LINK + TARGET);
        assert_eq!(pacer.window, settled);
    }

    /// Whatever the window is, a piece goes when none is on its way, and a
    /// last piece shorter than any; and nothing goes when nothing is left.
    #[test]
    fn one_piece_may_always_go_when_none_is_on_its_way() {
        let now = Instant::now();
        for window in [0, 1, FLOOR, START, CEILING] {
            for phase in [Phase::Open, Phase::Measuring { left: 2 * FLOOR, shortest: None }] {
                for left in [1, 100, u64::MAX] {
                    let mut pacer = Pacer { window, phase, ..Pacer::default() };
                    let bytes = pacer.room(left, now).expect("a piece");
                    assert!(bytes > 0 && bytes as u64 <= left, "{window} {phase:?} {left}");
                    let ticket = pacer.sent(bytes, now);
                    assert_eq!(pacer.room(0, now), None);
                    pacer.arrived(ticket, now);
                    assert_eq!(pacer.on_way(), 0);
                }
            }
        }
    }

    /// The link's own delay became longer: the pieces look as if they waited
    /// until it is measured again, and then the window is as open as before.
    #[test]
    fn the_links_delay_is_measured_again_after_a_while() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 5, LINK);
        let slower = 5 * LINK;
        let began = now;
        while matches!(pacer.phase, Phase::Open) {
            rounds(&mut pacer, &mut now, 1, slower);
        }
        assert!(now - began > KEEP && now - began < KEEP + 2 * slower, "{:?}", now - began);
        assert_eq!(fill(&mut pacer, now).len(), 2, "no more than the floor");
        pacer.on_way = 0;
        rounds(&mut pacer, &mut now, 2, slower);
        assert_eq!((pacer.phase, pacer.shortest.map(|shortest| shortest.trip)), (Phase::Open, Some(slower)));
        let window = pacer.window;
        rounds(&mut pacer, &mut now, 1, slower);
        assert!(pacer.window > window, "it grows again: {} and {window}", pacer.window);
    }

    /// What was on its way when the measuring began waited behind the old
    /// window: it is counted, and says nothing of the delay.
    #[test]
    fn pieces_sent_before_the_measuring_dont_count_for_it() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 5, LINK);
        let before = fill(&mut pacer, now);
        pacer.phase = Phase::Measuring { left: 2 * FLOOR, shortest: None };
        now += Duration::from_millis(1);
        for ticket in before {
            assert!(pacer.on_way() > 0);
            pacer.arrived(ticket, now);
        }
        assert_eq!((pacer.on_way(), pacer.phase), (0, Phase::Measuring { left: 2 * FLOOR, shortest: None }));
    }

    /// `agents-small-thumbnails`, task 5.2: a slow host's second for each of
    /// several pictures, with a download beside them, and while the link's
    /// delay is measured again.
    #[test]
    fn a_second_spent_making_a_picture_doesnt_shrink_the_window() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 4, LINK);
        let (window, shortest) = (pacer.window, pacer.shortest);
        for phase in [Phase::Open, Phase::Measuring { left: 2 * FLOOR, shortest: None }] {
            pacer.phase = phase;
            for _ in 0..5 {
                let ticket = pacer.sent_untimed(LEAST_PIECE, now);
                assert_eq!(pacer.on_way(), LEAST_PIECE, "it is on its way like any other");
                now += Duration::from_secs(1);
                pacer.arrived(ticket, now);
            }
            assert_eq!((pacer.window, pacer.shortest, pacer.phase, pacer.on_way(), pacer.round), (window, shortest, phase, 0, 0));
        }
    }

    /// The network may be another one by the next transfer.
    #[test]
    fn a_lane_that_wasnt_used_for_a_while_starts_over() {
        let (mut pacer, mut now) = (Pacer::default(), Instant::now());
        rounds(&mut pacer, &mut now, 20, LINK);
        assert_eq!(pacer.room(u64::MAX, now + KEEP), Some(MOST_PIECE), "not yet");
        assert_eq!(pacer.room(u64::MAX, now + 2 * KEEP), Some(LEAST_PIECE));
        assert_eq!(pacer, Pacer::default());
        // One still on its way is a link that stalls, not one unused.
        let ticket = pacer.sent(LEAST_PIECE, now);
        assert_eq!(pacer.room(u64::MAX, now + 9 * KEEP), Some(LEAST_PIECE));
        assert_eq!(pacer.on_way(), LEAST_PIECE);
        pacer.arrived(ticket, now + 9 * KEEP);
    }

    #[test]
    fn a_piece_given_up_is_no_longer_counted_and_changes_nothing_else() {
        let now = Instant::now();
        let mut pacer = Pacer::default();
        let (kept, lost) = (pacer.sent(100, now), pacer.sent(200, now));
        pacer.given_up(lost);
        assert_eq!((pacer.on_way(), pacer.shortest, pacer.window), (100, None, START));
        pacer.arrived(kept, now + LINK);
        assert_eq!(pacer.on_way(), 0);
    }

    /// What a simulated link carries beside the keys.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Load {
        Upload,
        /// This many zones reading at once.
        Reads(u64),
    }

    /// One way of a simulated link: what is sent goes out behind everything
    /// that was sent before it, and arrives `delay` later.
    struct Way {
        /// Bits a second.
        rate: u64,
        delay: Duration,
        /// When the last byte sent so far has gone out.
        free: Instant,
    }

    impl Way {
        fn takes(&self, bytes: usize) -> Duration {
            Duration::from_nanos((bytes as u64 * 8).saturating_mul(1_000_000_000) / self.rate)
        }

        /// When `bytes` sent at `now` have arrived.
        fn send(&mut self, bytes: usize, now: Instant) -> Instant {
            self.free = self.free.max(now) + self.takes(bytes);
            self.free + self.delay
        }
    }

    enum Event {
        /// A key press, and it with the core, and its echo here, with when
        /// it was pressed.
        Key,
        KeyCame(Instant),
        Echo(Instant),
        /// The core got it.
        ToCore(ToCore),
        /// It came back: the length of its bytes, for a read's.
        ToClient(ToClient, usize),
        /// `ssh` took an upload's piece.
        Written(RequestId),
    }

    /// What a run came to: how long the keys waited behind files, sorted,
    /// and how much of the files' way was used.
    #[derive(Debug, PartialEq)]
    struct Run {
        waits: Vec<Duration>,
        used: f64,
    }

    impl Run {
        fn median(&self) -> Duration {
            self.waits[self.waits.len() / 2]
        }

        fn longest(&self) -> Duration {
            self.waits.last().copied().unwrap_or_default()
        }
    }

    /// What `ssh` takes in before the far end has read any of it.
    const SSH_WINDOW: usize = 2 * 1024 * 1024;
    /// A key's frame, and an echo's.
    const KEY: usize = 30;

    /// The real [`Uploads`] and [`Reads`] over a link of `rate` bits a
    /// second and `trip` there and back, with a key pressed every 50 ms.
    /// The clock is made up, and steps from event to event, so a run is the
    /// same on every machine.
    struct Simulation {
        now: Instant,
        up: Way,
        down: Way,
        events: BTreeMap<(Instant, u64), Event>,
        uploads: Uploads,
        reads: Reads,
        requests: RequestId,
        load: Load,
        /// The bytes the core has of an upload that it acknowledges.
        acknowledges: Option<u64>,
        /// The files' bytes that arrived.
        moved: u64,
    }

    impl Simulation {
        fn new(rate: u64, trip: Duration, load: Load, lane: fn() -> Lane) -> Self {
            let now = Instant::now();
            let way = || Way { rate, delay: trip / 2, free: now };
            let (mut uploads, mut reads) = (Uploads::default(), Reads::default());
            uploads.link_up(lane());
            reads.link_up(lane());
            Self { now, up: way(), down: way(), events: BTreeMap::new(), uploads, reads, requests: 0, load, acknowledges: None, moved: 0 }
        }

        fn number(&mut self) -> RequestId {
            self.requests += 1;
            self.requests
        }

        /// The length of each file: about five seconds of the link, so that
        /// what goes between two doesn't count for much.
        fn file(&self) -> u64 {
            5 * self.up.rate / 8
        }

        fn at(&mut self, when: Instant, event: Event) {
            let number = self.number();
            self.events.insert((when, number), event);
        }

        /// The client's writer sends `message`.
        fn send(&mut self, message: ToCore) {
            // About what each frame is, header and all.
            let bytes = if let ToCore::AgentUploadChunk(chunk) = &message { chunk.data.len() + 17 } else { 100 };
            let came = self.up.send(bytes, self.now);
            if let ToCore::AgentUploadChunk(chunk) = &message {
                let unsent = self.up.takes(SSH_WINDOW);
                let written = self.up.free.checked_sub(unsent).map_or(self.now, |at| at.max(self.now));
                self.at(written, Event::Written(chunk.upload));
            }
            self.at(came, Event::ToCore(message));
        }

        fn answer(&mut self, message: ToClient, data: usize) {
            let came = self.down.send(data + 50, self.now);
            self.at(came, Event::ToClient(message, data));
        }

        /// Starts what the load wants more of, and sends what may go.
        fn pump(&mut self) {
            match self.load {
                Load::Upload => {
                    if self.uploads.of_session(1).is_empty() {
                        let req = self.number();
                        let bytes = vec![7; self.file() as usize].into();
                        let begin = self.uploads.begin(UploadRequest { req, session: 1, kind: UploadKind::Png, name: "a.png".into(), bytes });
                        self.send(begin.expect("nothing is on its way"));
                    }
                }
                Load::Reads(zones) => {
                    for zone in 1..=zones {
                        if self.reads.of_session(zone as u32).is_empty() {
                            let request = ReadRequest {
                                req: self.number(),
                                session: zone as u32,
                                store: KeptStore::Sent,
                                id: 1,
                                from: 0,
                                until: None,
                                purpose: ReadPurpose::Download,
                                within: None,
                            };
                            self.reads.start(request);
                        }
                    }
                }
            }
            while let Some(message) = self.uploads.next(self.now) {
                self.send(message);
            }
            loop {
                let number = self.number();
                let Some(message) = self.reads.next(self.now, || number) else { break };
                self.send(message);
            }
        }

        /// The core handles `message`, in no time.
        fn core(&mut self, message: ToCore) {
            match message {
                ToCore::AgentUploadBegin(begin) => {
                    self.acknowledges = begin.acks.then_some(0);
                    self.answer(ToClient::Ok(Request { req: begin.req }), 0);
                }
                ToCore::AgentUploadEnd(end) => self.answer(ToClient::Ok(Request { req: end.req }), 0),
                ToCore::AgentUploadChunk(chunk) => {
                    self.moved += chunk.data.len() as u64;
                    if let Some(arrived) = &mut self.acknowledges {
                        *arrived += chunk.data.len() as u64;
                        let got = AgentUploadGot { session: 1, upload: chunk.upload, got: *arrived };
                        self.answer(ToClient::AgentUploadGot(got), 0);
                    }
                }
                ToCore::AgentReadAttachment(read) => {
                    let total = self.file();
                    let data = read.most().min(u64::saturating_sub(total, read.offset)) as usize;
                    let (req, session, id, offset) = (read.req, read.session, read.id, read.offset);
                    self.answer(ToClient::Attachment(AttachmentPiece { req, session, id, offset, total, data: Vec::new() }), data);
                }
                other => panic!("{other:?}"),
            }
        }

        fn client(&mut self, message: ToClient, data: usize) {
            match message {
                ToClient::Ok(ok) => match self.uploads.answered(ok.req, true) {
                    Answered::Pump { message, .. } => self.send(message),
                    Answered::Paced | Answered::Done { .. } | Answered::NotAnUpload => {}
                },
                ToClient::AgentUploadGot(ack) => {
                    self.uploads.got(ack.upload, ack.got, self.now).expect("a piece on its way");
                }
                ToClient::Attachment(piece) => {
                    self.moved += data as u64;
                    match self.reads.answered(piece.req, self.now, piece.offset, piece.total, data) {
                        // Taken at once: the disk is no part of this.
                        Answer::For { req, .. } => self.reads.taken(req, u64::MAX),
                        Answer::Unwanted | Answer::NotARead => {}
                    }
                }
                other => panic!("{other:?}"),
            }
        }

        /// Runs for `lasts`: only the keys from `from` on count, and `change`
        /// sets another rate at its time.
        fn run(mut self, lasts: Duration, from: Duration, mut change: Option<(Duration, u64)>) -> Run {
            let (began, trip) = (self.now, 2 * self.up.delay);
            let mut waits = Vec::new();
            self.at(began, Event::Key);
            self.pump();
            while let Some(((when, _), event)) = self.events.pop_first() {
                self.now = when;
                let past = when - began;
                if past > lasts {
                    break;
                }
                if let Some((_, rate)) = change.take_if(|(at, _)| past >= *at) {
                    (self.up.rate, self.down.rate) = (rate, rate);
                }
                match event {
                    Event::Key => {
                        let came = self.up.send(KEY, when);
                        self.at(came, Event::KeyCame(when));
                        self.at(when + Duration::from_millis(50), Event::Key);
                    }
                    Event::KeyCame(pressed) => {
                        let came = self.down.send(KEY, when);
                        self.at(came, Event::Echo(pressed));
                    }
                    Event::Echo(pressed) => {
                        if pressed - began >= from {
                            waits.push(when - pressed - trip);
                        }
                    }
                    Event::ToCore(message) => self.core(message),
                    Event::ToClient(message, data) => self.client(message, data),
                    Event::Written(req) => match self.uploads.written(req) {
                        Written::Piece { message, .. } | Written::End { message, .. } => self.send(message),
                        Written::Nothing => {}
                    },
                }
                self.pump();
            }
            waits.sort();
            let could = self.up.rate as f64 / 8.0 * lasts.as_secs_f64();
            Run { waits, used: self.moved as f64 / could }
        }
    }

    fn paced() -> Lane {
        Lane::new(true)
    }

    fn unpaced() -> Lane {
        Lane::new(false)
    }

    const MBIT: u64 = 1_000_000;
    const RUN: Duration = Duration::from_secs(30);

    /// Design decision 10: the wait that a file adds to a key press, on
    /// every link that the change is for, and that files still use it.
    #[test]
    fn a_key_waits_a_tenth_of_a_second_behind_files_on_every_simulated_link() {
        for load in [Load::Upload, Load::Reads(1), Load::Reads(3)] {
            for rate in [1, 2, 5, 10, 50, 100] {
                for trip in [10, 40, 100] {
                    let run = Simulation::new(rate * MBIT, Duration::from_millis(trip), load, paced).run(RUN, Duration::ZERO, None);
                    let (median, longest, used) = (run.median(), run.longest(), run.used);
                    let what = format!("{load:?}, {rate} Mbit/s, {trip} ms: median {median:?}, longest {longest:?}, used {used:.2}");
                    println!("{what}");
                    assert!(median < Duration::from_millis(80), "{what}");
                    assert!(longest < Duration::from_millis(200), "{what}");
                    assert!(used > 0.75, "{what}");
                }
            }
        }
    }

    /// The same without pacing, as it was: the test above would see it.
    #[test]
    fn a_key_waits_over_a_second_behind_unpaced_files() {
        for load in [Load::Upload, Load::Reads(3)] {
            let run = Simulation::new(10 * MBIT, LINK, load, unpaced).run(RUN, Duration::ZERO, None);
            println!("{load:?}: median {:?}, longest {:?}, used {:.2}", run.median(), run.longest(), run.used);
            assert!(run.median() > Duration::from_secs(1), "{load:?}: {:?}", run.median());
        }
    }

    /// The spec's "A very slow connection": it is used, a small piece or two
    /// at a time.
    #[test]
    fn a_very_slow_link_still_carries_its_file() {
        for load in [Load::Upload, Load::Reads(1)] {
            let run = Simulation::new(MBIT / 4, LINK, load, paced).run(RUN, Duration::ZERO, None);
            println!("{load:?}: median {:?}, longest {:?}, used {:.2}", run.median(), run.longest(), run.used);
            assert!(run.used > 0.75 && run.longest() < Duration::from_secs(1), "{load:?}: {:?}, {:.2}", run.longest(), run.used);
        }
    }

    /// The spec's "The connection slows down", from 50 to 5 Mbit/s in the
    /// middle of a transfer: a few seconds later a key waits as it does on a
    /// link that was always so slow.
    #[test]
    fn a_link_that_slows_down_is_quick_to_type_over_again() {
        for load in [Load::Upload, Load::Reads(1)] {
            let slows = Duration::from_secs(5);
            let run = Simulation::new(50 * MBIT, LINK, load, paced).run(RUN, slows + Duration::from_secs(3), Some((slows, 5 * MBIT)));
            println!("{load:?}: median {:?}, longest {:?}", run.median(), run.longest());
            assert!(run.longest() < Duration::from_millis(200), "{load:?}: {:?}", run.longest());
        }
    }

    /// Answers at once, and a clock that seems to go back, are no fault.
    #[test]
    fn a_trip_of_no_time_opens_the_window() {
        let now = Instant::now();
        let mut pacer = Pacer::default();
        let mut later = now + LINK;
        rounds(&mut pacer, &mut later, 3, Duration::ZERO);
        assert_eq!(pacer.window, 8 * START);
        let ticket = pacer.sent(LEAST_PIECE, later);
        pacer.arrived(ticket, now);
        assert_eq!(pacer.on_way(), 0);
    }
}
