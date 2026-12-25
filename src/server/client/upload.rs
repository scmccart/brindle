//! A connection's uploads (OpenSpec change `agents-prompt-images`, design
//! decision 6, and its As built flag 6): one goes at a time on a
//! connection, the others waiting their turn in order. An upload's
//! `AGENT_UPLOAD_BEGIN` goes first; once it is answered `OK`, its pieces go
//! one at a time, each when the writer is done with the last, so nothing
//! piles up in the write queue; then its `AGENT_UPLOAD_END`, whose answer
//! is the upload's. A stop ends it at once with its end, which the core
//! answers as incomplete, removing what it kept.
//!
//! On a paced lane (OpenSpec change `remotes-pace-transfers`, decisions 1
//! and 7) the begin asks the core to acknowledge each piece, as many go as
//! the [`Pacer`](super::pace::Pacer) has room for ([`Uploads::next`]), and
//! the end follows the last at once. A piece is counted until it is
//! acknowledged ([`Uploads::got`]), or its upload's end is answered, also
//! when the upload was stopped meanwhile.
//!
//! A whole pure module (`fcis` R2, `PURE_MODULES`): it decides what goes
//! next; the connection queues it and tells the zone how far it got.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use brindle_remote_protocol::client::{AgentUploadBegin, AgentUploadChunk, AgentUploadEnd, MAX_PIECE, ToCore, UploadKind};
use brindle_remote_protocol::{RequestId, SessionId};

use super::pace::{Lane, Pacer, Ticket};

/// An upload a zone asked for: its number is its request's id.
#[derive(Clone, PartialEq, Eq)]
pub struct UploadRequest {
    pub req: RequestId,
    pub session: SessionId,
    pub kind: UploadKind,
    pub name: String,
    pub bytes: Arc<[u8]>,
}

impl std::fmt::Debug for UploadRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "upload {} of {} bytes", self.req, self.bytes.len())
    }
}

impl UploadRequest {
    fn begin(&self, acks: bool) -> ToCore {
        ToCore::AgentUploadBegin(AgentUploadBegin {
            req: self.req,
            session: self.session,
            upload: self.req,
            kind: self.kind,
            name: self.name.clone(),
            bytes: self.bytes.len() as u64,
            acks,
        })
    }

    fn end(&self) -> ToCore {
        ToCore::AgentUploadEnd(AgentUploadEnd { req: self.req, session: self.session, upload: self.req })
    }

    /// The piece from `from`, at most `piece` bytes, and where it ends.
    fn piece(&self, from: usize, piece: usize) -> (ToCore, usize) {
        let to = from.saturating_add(piece).min(self.bytes.len());
        let data = self.bytes[from..to].to_vec();
        (ToCore::AgentUploadChunk(AgentUploadChunk { session: self.session, upload: self.req, data }), to)
    }
}

/// Where the upload on its way stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its begin is out, unanswered.
    Begun { stopped: bool },
    /// Its pieces go: `queued` bytes are with the writer or written, on an
    /// unpaced lane the last of them in the piece the writer has.
    Pieces { queued: usize },
    /// Its end is out: its answer is the upload's.
    Ending,
}

/// A piece on a paced lane that isn't acknowledged yet, up to byte `to` of
/// its upload, which may have been stopped meanwhile.
#[derive(Debug, PartialEq, Eq)]
struct OnWay {
    upload: RequestId,
    to: u64,
    ticket: Ticket,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Current {
    request: UploadRequest,
    stage: Stage,
}

/// What an `OK` or `ERROR` for a request does to the uploads
/// ([`Uploads::answered`]).
#[derive(Debug, Clone, PartialEq, Eq)]
// A value handed straight back to the connection, never kept.
#[allow(clippy::large_enum_variant)]
pub enum Answered {
    /// It answered the upload's begin with `OK`: this goes next (its first
    /// piece, or its end), and the zone isn't told yet.
    Pump { message: ToCore, piece: bool },
    /// It answered the upload's begin with `OK` on a paced lane: what goes
    /// next is [`Uploads::next`]'s, and the zone isn't told yet.
    Paced,
    /// It ended the upload: the zone is told as for any request, and the
    /// next upload's begin, if one waits, goes.
    Done { next: Option<ToCore> },
    /// It isn't the upload on its way.
    NotAnUpload,
}

/// What the writer being done with one of the upload's pieces does
/// ([`Uploads::written`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Written {
    /// The next piece goes; `sent` bytes went so far.
    Piece { message: ToCore, sent: u64 },
    /// The last piece went: the end goes; `sent` is every byte.
    End { message: ToCore, sent: u64 },
    /// Nothing: the upload was stopped or ended meanwhile.
    Nothing,
}

/// What stopping an upload does ([`Uploads::stop`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Stopped {
    /// Its end goes now.
    End(ToCore),
    /// It was waiting its turn: it is gone, and its request with it.
    Dropped,
    /// Nothing more: its end goes when its begin is answered, or is out.
    Nothing,
}

/// The connection's uploads: the one on its way and the ones waiting.
#[derive(Debug, PartialEq, Eq)]
pub struct Uploads {
    current: Option<Current>,
    waiting: VecDeque<UploadRequest>,
    /// The most a piece carries on an unpaced lane: [`MAX_PIECE`], smaller
    /// in tests.
    piece: usize,
    /// The link's; `None` once it went down, until the next. (Nothing asks
    /// for an upload before the first.)
    lane: Option<Lane>,
    /// A paced lane's pieces that aren't acknowledged, in the order they
    /// went.
    on_way: VecDeque<OnWay>,
}

/// The window of a paced lane.
fn pacer(lane: &mut Option<Lane>) -> Option<&mut Pacer> {
    match lane {
        Some(Lane::Paced(pacer)) => Some(pacer),
        Some(Lane::Unpaced) | None => None,
    }
}

impl Default for Uploads {
    fn default() -> Self {
        Self::with_piece(MAX_PIECE)
    }
}

impl Uploads {
    pub fn with_piece(piece: usize) -> Self {
        Self { current: None, waiting: VecDeque::new(), piece: piece.max(1), lane: Some(Lane::Unpaced), on_way: VecDeque::new() }
    }

    /// A link came up, whose uploads go by `lane`: the first that waited for
    /// it begins.
    pub fn link_up(&mut self, lane: Lane) -> Option<ToCore> {
        self.lane = Some(lane);
        self.next_upload()
    }

    /// A zone asks for `request`: its begin goes now when no upload is on
    /// its way, else it waits its turn; and with no link, for the next one,
    /// whose lane its begin has to say.
    pub fn begin(&mut self, request: UploadRequest) -> Option<ToCore> {
        let Some(lane) = self.lane.as_ref().filter(|_| self.current.is_none()) else {
            self.waiting.push_back(request);
            return None;
        };
        let begin = request.begin(lane.is_paced());
        self.current = Some(Current { request, stage: Stage::Begun { stopped: false } });
        Some(begin)
    }

    /// What goes next on a paced lane at `now`: a piece while there is room
    /// for one, and the end after the last. The caller asks until there is
    /// nothing, after an answer to the begin and after each
    /// acknowledgement. None on an unpaced lane.
    pub fn next(&mut self, now: Instant) -> Option<ToCore> {
        let pacer = pacer(&mut self.lane)?;
        let current = self.current.as_mut()?;
        let Stage::Pieces { queued } = current.stage else { return None };
        let left = current.request.bytes.len().saturating_sub(queued);
        if left == 0 {
            current.stage = Stage::Ending;
            return Some(current.request.end());
        }
        let bytes = pacer.room(left as u64, now)?;
        let (message, to) = current.request.piece(queued, bytes);
        current.stage = Stage::Pieces { queued: to };
        self.on_way.push_back(OnWay { upload: current.request.req, to: to as u64, ticket: pacer.sent(bytes, now) });
        Some(message)
    }

    /// The core has `got` bytes of upload `upload`, as it said at `now`: how
    /// many of them the zone is told of, or `None` when no piece waited for
    /// it. A stopped upload's pieces still make room.
    pub fn got(&mut self, upload: RequestId, got: u64, now: Instant) -> Option<u64> {
        let mut acknowledged = None;
        while let Some(piece) = self.on_way.pop_front_if(|piece| piece.upload == upload && piece.to <= got) {
            acknowledged = Some(piece.to);
            if let Some(pacer) = pacer(&mut self.lane) {
                pacer.arrived(piece.ticket, now);
            }
        }
        acknowledged
    }

    /// Upload `req` is over, its end answered: a core answers its pieces
    /// first, so none is on its way, and one that it left out isn't waited
    /// for.
    fn over(&mut self, req: RequestId) {
        while let Some(piece) = self.on_way.pop_front_if(|piece| piece.upload == req) {
            if let Some(pacer) = pacer(&mut self.lane) {
                pacer.given_up(piece.ticket);
            }
        }
    }

    /// `req` was answered, `ok` or not.
    pub fn answered(&mut self, req: RequestId, ok: bool) -> Answered {
        let Some(current) = self.current.as_mut().filter(|current| current.request.req == req) else {
            return Answered::NotAnUpload;
        };
        match current.stage {
            Stage::Begun { stopped } if ok => {
                if stopped || current.request.bytes.is_empty() {
                    current.stage = Stage::Ending;
                    return Answered::Pump { message: current.request.end(), piece: false };
                }
                if self.lane.as_ref().is_some_and(Lane::is_paced) {
                    current.stage = Stage::Pieces { queued: 0 };
                    return Answered::Paced;
                }
                let (message, queued) = current.request.piece(0, self.piece);
                current.stage = Stage::Pieces { queued };
                Answered::Pump { message, piece: true }
            }
            Stage::Begun { .. } | Stage::Pieces { .. } | Stage::Ending => {
                self.over(req);
                Answered::Done { next: self.next_upload() }
            }
        }
    }

    /// The writer is done with a piece of upload `req`: on an unpaced lane
    /// the next one goes. On a paced lane that says nothing, since the
    /// pieces wait beyond the writer.
    pub fn written(&mut self, req: RequestId) -> Written {
        if self.lane.as_ref().is_some_and(Lane::is_paced) {
            return Written::Nothing;
        }
        let Some(current) = self.current.as_mut().filter(|current| current.request.req == req) else {
            return Written::Nothing;
        };
        let Stage::Pieces { queued } = current.stage else {
            return Written::Nothing;
        };
        if queued < current.request.bytes.len() {
            let (message, to) = current.request.piece(queued, self.piece);
            current.stage = Stage::Pieces { queued: to };
            Written::Piece { message, sent: queued as u64 }
        } else {
            current.stage = Stage::Ending;
            Written::End { message: current.request.end(), sent: queued as u64 }
        }
    }

    /// The zone stops upload `req`.
    pub fn stop(&mut self, req: RequestId) -> Stopped {
        if let Some(current) = self.current.as_mut().filter(|current| current.request.req == req) {
            return match current.stage {
                Stage::Begun { .. } => {
                    current.stage = Stage::Begun { stopped: true };
                    Stopped::Nothing
                }
                Stage::Pieces { .. } => {
                    current.stage = Stage::Ending;
                    Stopped::End(current.request.end())
                }
                Stage::Ending => Stopped::Nothing,
            };
        }
        let before = self.waiting.len();
        self.waiting.retain(|waiting| waiting.req != req);
        if self.waiting.len() < before { Stopped::Dropped } else { Stopped::Nothing }
    }

    /// The link went down: every upload goes with it (the core abandons
    /// one on its way with the connection), and their requests fail as
    /// requests that never cross a link do. So does its lane, with the
    /// pieces that were counted.
    pub fn link_lost(&mut self) {
        self.current = None;
        self.waiting.clear();
        self.lane = None;
        self.on_way.clear();
    }

    /// The uploads of `session`, the one on its way first.
    pub fn of_session(&self, session: SessionId) -> Vec<RequestId> {
        let current = self.current.as_ref().map(|current| &current.request);
        current.into_iter().chain(&self.waiting).filter(|request| request.session == session).map(|request| request.req).collect()
    }

    /// The bytes on their way.
    #[cfg(test)]
    pub fn on_way(&self) -> usize {
        match &self.lane {
            Some(Lane::Paced(pacer)) => pacer.on_way(),
            Some(Lane::Unpaced) | None => 0,
        }
    }

    /// The next waiting upload goes on its way: its begin.
    fn next_upload(&mut self) -> Option<ToCore> {
        self.current = None;
        let request = self.waiting.pop_front()?;
        self.begin(request)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn request(req: RequestId, bytes: &[u8]) -> UploadRequest {
        UploadRequest { req, session: 4, kind: UploadKind::Png, name: "shot.png".into(), bytes: bytes.into() }
    }

    fn chunk(req: RequestId, data: &[u8]) -> ToCore {
        ToCore::AgentUploadChunk(AgentUploadChunk { session: 4, upload: req, data: data.to_vec() })
    }

    fn end(req: RequestId) -> ToCore {
        ToCore::AgentUploadEnd(AgentUploadEnd { req, session: 4, upload: req })
    }

    /// An upload's begin, its pieces one at a time as each is written,
    /// with how much went, then its end, whose answer ends it.
    #[test]
    fn an_upload_goes_begin_pieces_one_at_a_time_then_end() {
        let mut uploads = Uploads::with_piece(4);
        let begin = uploads.begin(request(7, b"0123456789")).expect("its begin goes at once");
        assert!(matches!(&begin, ToCore::AgentUploadBegin(b) if b.upload == 7 && b.bytes == 10 && b.req == 7));
        assert_eq!(uploads.written(7), Written::Nothing, "no piece before the begin's OK");
        assert_eq!(uploads.answered(7, true), Answered::Pump { message: chunk(7, b"0123"), piece: true });
        assert_eq!(uploads.written(7), Written::Piece { message: chunk(7, b"4567"), sent: 4 });
        assert_eq!(uploads.written(7), Written::Piece { message: chunk(7, b"89"), sent: 8 });
        assert_eq!(uploads.written(7), Written::End { message: end(7), sent: 10 });
        assert_eq!(uploads.written(7), Written::Nothing);
        assert_eq!(uploads.answered(7, true), Answered::Done { next: None });
        assert_eq!(uploads.answered(7, true), Answered::NotAnUpload);
    }

    /// One at a time: a second waits until the first's end is answered,
    /// and a refused begin lets the next go too.
    #[test]
    fn one_upload_goes_at_a_time_on_a_connection() {
        let mut uploads = Uploads::with_piece(4);
        uploads.begin(request(1, b"ab")).unwrap();
        assert_eq!(uploads.begin(request(2, b"cd")), None, "it waits");
        assert_eq!(uploads.begin(request(3, b"ef")), None);
        assert_eq!(uploads.answered(2, true), Answered::NotAnUpload, "not on its way yet");
        uploads.answered(1, true);
        assert_eq!(uploads.written(1), Written::End { message: end(1), sent: 2 });
        let Answered::Done { next: Some(ToCore::AgentUploadBegin(next)) } = uploads.answered(1, true) else { panic!("2's begin") };
        assert_eq!(next.upload, 2);
        let Answered::Done { next: Some(ToCore::AgentUploadBegin(next)) } = uploads.answered(2, false) else { panic!("3's begin") };
        assert_eq!(next.upload, 3, "a refused begin ends it");
    }

    /// An empty upload goes straight to its end.
    #[test]
    fn an_empty_upload_ends_at_its_begins_ok() {
        let mut uploads = Uploads::with_piece(4);
        uploads.begin(request(1, b"")).unwrap();
        assert_eq!(uploads.answered(1, true), Answered::Pump { message: end(1), piece: false });
    }

    /// A stop mid-pieces sends the end at once and no more pieces; one
    /// before the begin's answer sends the end at that answer; one waiting
    /// is dropped; a stop for no upload does nothing.
    #[test]
    fn a_stop_ends_an_upload_at_any_point() {
        let mut uploads = Uploads::with_piece(4);
        uploads.begin(request(1, b"0123456789")).unwrap();
        uploads.answered(1, true);
        assert_eq!(uploads.stop(1), Stopped::End(end(1)));
        assert_eq!(uploads.written(1), Written::Nothing, "the piece with the writer is the last");
        assert_eq!(uploads.stop(1), Stopped::Nothing, "its end is out");
        assert_eq!(uploads.answered(1, false), Answered::Done { next: None });

        uploads.begin(request(2, b"0123456789")).unwrap();
        assert_eq!(uploads.begin(request(3, b"x")), None);
        assert_eq!(uploads.stop(2), Stopped::Nothing);
        assert_eq!(uploads.answered(2, true), Answered::Pump { message: end(2), piece: false });
        assert_eq!(uploads.stop(3), Stopped::Dropped);
        assert_eq!(uploads.answered(2, false), Answered::Done { next: None }, "3 was dropped");
        assert_eq!(uploads.stop(9), Stopped::Nothing);
    }

    const LINK: Duration = Duration::from_millis(40);

    /// Uploads on a paced lane that just came up.
    fn paced() -> Uploads {
        let mut uploads = Uploads::default();
        assert_eq!(uploads.link_up(Lane::new(true)), None);
        uploads
    }

    /// What goes now: the length of each piece, and whether the end did.
    fn goes(uploads: &mut Uploads, now: Instant) -> (Vec<usize>, bool) {
        let (mut pieces, mut ended) = (Vec::new(), false);
        while let Some(message) = uploads.next(now) {
            match message {
                ToCore::AgentUploadChunk(chunk) => pieces.push(chunk.data.len()),
                ToCore::AgentUploadEnd(_) => ended = true,
                other => panic!("{other:?}"),
            }
        }
        (pieces, ended)
    }

    /// The begin asks for acknowledgements, several pieces go at once, the
    /// next when one is acknowledged, and the end right after the last. The
    /// zone is told what arrived, and the bytes are the upload's.
    #[test]
    fn a_paced_upload_goes_as_its_pieces_are_acknowledged() {
        let (mut uploads, now) = (paced(), Instant::now());
        let bytes: Vec<u8> = (0..30_000u32).map(|at| at as u8).collect();
        let begin = uploads.begin(request(7, &bytes)).expect("its begin");
        assert!(matches!(&begin, ToCore::AgentUploadBegin(begin) if begin.acks));
        assert_eq!(uploads.next(now), None, "no piece before the begin's OK");
        assert_eq!(uploads.answered(7, true), Answered::Paced);
        let mut sent = Vec::new();
        for _ in 0..4 {
            let Some(ToCore::AgentUploadChunk(chunk)) = uploads.next(now) else { panic!("a piece") };
            sent.extend(chunk.data);
        }
        assert_eq!((sent.len(), uploads.next(now)), (16_384, None), "the window is full");
        assert_eq!(uploads.written(7), Written::Nothing, "written isn't arrived");
        assert_eq!(uploads.got(7, 4096, now + LINK), Some(4096));
        let Some(ToCore::AgentUploadChunk(chunk)) = uploads.next(now + LINK) else { panic!("the next piece") };
        sent.extend(chunk.data);
        assert_eq!(uploads.next(now + LINK), None);
        assert_eq!(uploads.got(7, 20_480, now + LINK), Some(20_480), "several at once");
        while let Some(message) = uploads.next(now + LINK) {
            match message {
                ToCore::AgentUploadChunk(chunk) => sent.extend(chunk.data),
                other => assert_eq!(other, end(7)),
            }
        }
        assert!(sent == bytes);
        assert_eq!(uploads.got(7, 30_000, now + 2 * LINK), Some(30_000));
        assert_eq!((uploads.on_way(), uploads.answered(7, true)), (0, Answered::Done { next: None }));
    }

    /// Stopped in the middle: the end goes at once and no more pieces, and
    /// those on their way are counted until they are acknowledged. The next
    /// upload begins once the end is answered.
    #[test]
    fn a_stopped_paced_uploads_pieces_count_until_they_arrive() {
        let (mut uploads, now) = (paced(), Instant::now());
        uploads.begin(request(1, &[7; 100_000])).unwrap();
        assert_eq!(uploads.begin(request(2, &[8; 100])), None);
        uploads.answered(1, true);
        assert_eq!(goes(&mut uploads, now), (vec![4096; 4], false));
        assert_eq!(uploads.stop(1), Stopped::End(end(1)));
        assert_eq!((goes(&mut uploads, now), uploads.on_way()), ((Vec::new(), false), 16_384));
        assert_eq!(uploads.got(1, 8192, now + LINK), Some(8192));
        assert_eq!((goes(&mut uploads, now), uploads.on_way()), ((Vec::new(), false), 8192));
        assert_eq!(uploads.got(1, 16_384, now + LINK), Some(16_384));
        assert!(matches!(uploads.answered(1, false), Answered::Done { next: Some(_) }));
        uploads.answered(2, true);
        assert_eq!(goes(&mut uploads, now + LINK), (vec![100], true));
    }

    /// A begin that is stopped or refused, and an empty upload, send no
    /// piece; an end answered with pieces unacknowledged leaves none
    /// counted, and an acknowledgement for nothing is nothing.
    #[test]
    fn nothing_is_counted_after_a_paced_upload_is_over() {
        let (mut uploads, now) = (paced(), Instant::now());
        uploads.begin(request(1, &[7; 100])).unwrap();
        assert_eq!(uploads.stop(1), Stopped::Nothing);
        assert_eq!(uploads.answered(1, true), Answered::Pump { message: end(1), piece: false });
        assert_eq!((uploads.next(now), uploads.answered(1, false)), (None, Answered::Done { next: None }));
        uploads.begin(request(2, &[7; 100])).unwrap();
        assert_eq!((uploads.answered(2, false), uploads.next(now)), (Answered::Done { next: None }, None));
        uploads.begin(request(3, &[])).unwrap();
        assert_eq!(uploads.answered(3, true), Answered::Pump { message: end(3), piece: false });
        uploads.answered(3, true);

        uploads.begin(request(4, &[7; 100])).unwrap();
        uploads.answered(4, true);
        assert_eq!(goes(&mut uploads, now), (vec![100], true));
        for (upload, got) in [(3, 100), (5, 100), (4, 99)] {
            assert_eq!((uploads.got(upload, got, now), uploads.on_way()), (None, 100), "{upload} {got}");
        }
        uploads.answered(4, false);
        assert_eq!((uploads.on_way(), uploads.got(4, 100, now)), (0, None));
    }

    /// While nothing is acknowledged nothing more goes, however long that
    /// takes; a new link starts over, with the uploads that waited for it.
    #[test]
    fn a_stalled_paced_upload_goes_on_and_a_new_link_starts_over() {
        let (mut uploads, now) = (paced(), Instant::now());
        uploads.begin(request(1, &[7; 1 << 20])).unwrap();
        uploads.answered(1, true);
        goes(&mut uploads, now);
        let later = now + Duration::from_secs(3600);
        assert_eq!((goes(&mut uploads, later), uploads.on_way()), ((Vec::new(), false), 16_384));
        assert_eq!(uploads.got(1, 16_384, later), Some(16_384));
        assert!(!goes(&mut uploads, later).0.is_empty(), "it goes on");
        uploads.link_lost();
        assert_eq!((uploads.on_way(), uploads.next(later), uploads.got(1, 1 << 20, later)), (0, None, None));

        assert_eq!(uploads.begin(request(2, &[7; 100])), None, "it waits for the next link");
        assert_eq!(uploads.begin(request(3, &[7; 100])), None);
        assert!(matches!(uploads.link_up(Lane::new(true)), Some(ToCore::AgentUploadBegin(begin)) if begin.upload == 2 && begin.acks));
        assert_eq!((uploads.of_session(4), uploads.of_session(5)), (vec![2, 3], vec![]));
        uploads.link_lost();
        uploads.begin(request(4, &[7; 100]));
        assert!(matches!(uploads.link_up(Lane::Unpaced), Some(ToCore::AgentUploadBegin(begin)) if begin.upload == 4 && !begin.acks));
    }

    /// What a link's window grew to says nothing of the next link.
    #[test]
    fn a_new_link_starts_from_a_small_window() {
        let (mut uploads, mut now) = (paced(), Instant::now());
        uploads.begin(request(1, &[7; 1 << 20])).unwrap();
        uploads.answered(1, true);
        let mut had = 0;
        for _ in 0..4 {
            had += goes(&mut uploads, now).0.iter().sum::<usize>() as u64;
            now += LINK;
            uploads.got(1, had, now);
        }
        assert!(goes(&mut uploads, now).0.iter().sum::<usize>() > 100_000, "the window grew");
        uploads.link_lost();
        uploads.begin(request(2, &[7; 1 << 20]));
        assert!(uploads.link_up(Lane::new(true)).is_some());
        uploads.answered(2, true);
        assert_eq!(goes(&mut uploads, now), (vec![4096; 4], false));
    }

    /// A lost link takes every upload with it; the next begins at once on
    /// the next one.
    #[test]
    fn a_lost_link_takes_every_upload() {
        let mut uploads = Uploads::with_piece(4);
        uploads.begin(request(1, b"0123456789")).unwrap();
        uploads.begin(request(2, b"ab"));
        uploads.answered(1, true);
        uploads.link_lost();
        assert_eq!(uploads.written(1), Written::Nothing);
        assert_eq!(uploads.answered(2, true), Answered::NotAnUpload);
        assert_eq!(uploads.link_up(Lane::Unpaced), None);
        assert!(uploads.begin(request(3, b"ab")).is_some());
    }

    /// The largest piece is the protocol's.
    #[test]
    fn a_piece_is_at_most_what_a_frame_holds() {
        let bytes = vec![7; MAX_PIECE + 5];
        let mut uploads = Uploads::default();
        uploads.begin(request(1, &bytes)).unwrap();
        let Answered::Pump { message: ToCore::AgentUploadChunk(first), .. } = uploads.answered(1, true) else { panic!("a piece") };
        assert_eq!(first.data.len(), MAX_PIECE);
        assert!(ToCore::AgentUploadChunk(first).encode().is_ok());
        let Written::Piece { message: ToCore::AgentUploadChunk(last), sent } = uploads.written(1) else { panic!("the rest") };
        assert_eq!((last.data.len(), sent), (5, MAX_PIECE as u64));
    }
}
