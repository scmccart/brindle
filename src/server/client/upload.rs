//! A connection's uploads (OpenSpec change `agents-prompt-images`, design
//! decision 6, and its As built flag 6): one goes at a time on a
//! connection, the others waiting their turn in order. An upload's
//! `AGENT_UPLOAD_BEGIN` goes first; once it is answered `OK`, its pieces go
//! one at a time, each when the writer is done with the last, so nothing
//! piles up in the write queue; then its `AGENT_UPLOAD_END`, whose answer
//! is the upload's. A stop ends it at once with its end, which the core
//! answers as incomplete, removing what it kept.
//!
//! A whole pure module (`fcis` R2, `PURE_MODULES`): it decides what goes
//! next; the connection queues it and tells the zone how far it got.

use std::collections::VecDeque;
use std::sync::Arc;

use brindle_remote_protocol::client::{
    AgentUploadBegin, AgentUploadChunk, AgentUploadEnd, MAX_PIECE, ToCore, UploadKind,
};
use brindle_remote_protocol::{RequestId, SessionId};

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
    fn begin(&self) -> ToCore {
        ToCore::AgentUploadBegin(AgentUploadBegin {
            req: self.req,
            session: self.session,
            upload: self.req,
            kind: self.kind,
            name: self.name.clone(),
            bytes: self.bytes.len() as u64,
        })
    }

    fn end(&self) -> ToCore {
        ToCore::AgentUploadEnd(AgentUploadEnd {
            req: self.req,
            session: self.session,
            upload: self.req,
        })
    }

    /// The piece from `from`, at most `piece` bytes, and where it ends.
    fn piece(&self, from: usize, piece: usize) -> (ToCore, usize) {
        let to = from.saturating_add(piece).min(self.bytes.len());
        let data = self.bytes[from..to].to_vec();
        (
            ToCore::AgentUploadChunk(AgentUploadChunk {
                session: self.session,
                upload: self.req,
                data,
            }),
            to,
        )
    }
}

/// Where the upload on its way stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its begin is out, unanswered.
    Begun { stopped: bool },
    /// Its pieces go: `queued` bytes are with the writer or written, the
    /// last of them in the piece the writer has.
    Pieces { queued: usize },
    /// Its end is out: its answer is the upload's.
    Ending,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploads {
    current: Option<Current>,
    waiting: VecDeque<UploadRequest>,
    /// The most a piece carries: [`MAX_PIECE`], smaller in tests.
    piece: usize,
}

impl Default for Uploads {
    fn default() -> Self {
        Self::with_piece(MAX_PIECE)
    }
}

impl Uploads {
    pub fn with_piece(piece: usize) -> Self {
        Self {
            current: None,
            waiting: VecDeque::new(),
            piece: piece.max(1),
        }
    }

    /// A zone asks for `request`: its begin goes now when no upload is on
    /// its way, else it waits its turn.
    pub fn begin(&mut self, request: UploadRequest) -> Option<ToCore> {
        if self.current.is_some() {
            self.waiting.push_back(request);
            return None;
        }
        let begin = request.begin();
        self.current = Some(Current {
            request,
            stage: Stage::Begun { stopped: false },
        });
        Some(begin)
    }

    /// `req` was answered, `ok` or not.
    pub fn answered(&mut self, req: RequestId, ok: bool) -> Answered {
        let Some(current) = self
            .current
            .as_mut()
            .filter(|current| current.request.req == req)
        else {
            return Answered::NotAnUpload;
        };
        match current.stage {
            Stage::Begun { stopped } if ok => {
                if stopped || current.request.bytes.is_empty() {
                    current.stage = Stage::Ending;
                    return Answered::Pump {
                        message: current.request.end(),
                        piece: false,
                    };
                }
                let (message, queued) = current.request.piece(0, self.piece);
                current.stage = Stage::Pieces { queued };
                Answered::Pump {
                    message,
                    piece: true,
                }
            }
            Stage::Begun { .. } | Stage::Pieces { .. } | Stage::Ending => {
                Answered::Done { next: self.next() }
            }
        }
    }

    /// The writer is done with a piece of upload `req`.
    pub fn written(&mut self, req: RequestId) -> Written {
        let Some(current) = self
            .current
            .as_mut()
            .filter(|current| current.request.req == req)
        else {
            return Written::Nothing;
        };
        let Stage::Pieces { queued } = current.stage else {
            return Written::Nothing;
        };
        if queued < current.request.bytes.len() {
            let (message, to) = current.request.piece(queued, self.piece);
            current.stage = Stage::Pieces { queued: to };
            Written::Piece {
                message,
                sent: queued as u64,
            }
        } else {
            current.stage = Stage::Ending;
            Written::End {
                message: current.request.end(),
                sent: queued as u64,
            }
        }
    }

    /// The zone stops upload `req`.
    pub fn stop(&mut self, req: RequestId) -> Stopped {
        if let Some(current) = self
            .current
            .as_mut()
            .filter(|current| current.request.req == req)
        {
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
        if self.waiting.len() < before {
            Stopped::Dropped
        } else {
            Stopped::Nothing
        }
    }

    /// The link went down: every upload goes with it (the core abandons
    /// one on its way with the connection), and their requests fail as
    /// requests that never cross a link do.
    pub fn link_lost(&mut self) {
        self.current = None;
        self.waiting.clear();
    }

    /// The next waiting upload goes on its way: its begin.
    fn next(&mut self) -> Option<ToCore> {
        self.current = None;
        let request = self.waiting.pop_front()?;
        self.begin(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(req: RequestId, bytes: &[u8]) -> UploadRequest {
        UploadRequest {
            req,
            session: 4,
            kind: UploadKind::Png,
            name: "shot.png".into(),
            bytes: bytes.into(),
        }
    }

    fn chunk(req: RequestId, data: &[u8]) -> ToCore {
        ToCore::AgentUploadChunk(AgentUploadChunk {
            session: 4,
            upload: req,
            data: data.to_vec(),
        })
    }

    fn end(req: RequestId) -> ToCore {
        ToCore::AgentUploadEnd(AgentUploadEnd {
            req,
            session: 4,
            upload: req,
        })
    }

    /// An upload's begin, its pieces one at a time as each is written,
    /// with how much went, then its end, whose answer ends it.
    #[test]
    fn an_upload_goes_begin_pieces_one_at_a_time_then_end() {
        let mut uploads = Uploads::with_piece(4);
        let begin = uploads
            .begin(request(7, b"0123456789"))
            .expect("its begin goes at once");
        assert!(
            matches!(&begin, ToCore::AgentUploadBegin(b) if b.upload == 7 && b.bytes == 10 && b.req == 7)
        );
        assert_eq!(
            uploads.written(7),
            Written::Nothing,
            "no piece before the begin's OK"
        );
        assert_eq!(
            uploads.answered(7, true),
            Answered::Pump {
                message: chunk(7, b"0123"),
                piece: true
            }
        );
        assert_eq!(
            uploads.written(7),
            Written::Piece {
                message: chunk(7, b"4567"),
                sent: 4
            }
        );
        assert_eq!(
            uploads.written(7),
            Written::Piece {
                message: chunk(7, b"89"),
                sent: 8
            }
        );
        assert_eq!(
            uploads.written(7),
            Written::End {
                message: end(7),
                sent: 10
            }
        );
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
        assert_eq!(
            uploads.answered(2, true),
            Answered::NotAnUpload,
            "not on its way yet"
        );
        uploads.answered(1, true);
        assert_eq!(
            uploads.written(1),
            Written::End {
                message: end(1),
                sent: 2
            }
        );
        let Answered::Done {
            next: Some(ToCore::AgentUploadBegin(next)),
        } = uploads.answered(1, true)
        else {
            panic!("2's begin")
        };
        assert_eq!(next.upload, 2);
        let Answered::Done {
            next: Some(ToCore::AgentUploadBegin(next)),
        } = uploads.answered(2, false)
        else {
            panic!("3's begin")
        };
        assert_eq!(next.upload, 3, "a refused begin ends it");
    }

    /// An empty upload goes straight to its end.
    #[test]
    fn an_empty_upload_ends_at_its_begins_ok() {
        let mut uploads = Uploads::with_piece(4);
        uploads.begin(request(1, b"")).unwrap();
        assert_eq!(
            uploads.answered(1, true),
            Answered::Pump {
                message: end(1),
                piece: false
            }
        );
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
        assert_eq!(
            uploads.written(1),
            Written::Nothing,
            "the piece with the writer is the last"
        );
        assert_eq!(uploads.stop(1), Stopped::Nothing, "its end is out");
        assert_eq!(uploads.answered(1, false), Answered::Done { next: None });

        uploads.begin(request(2, b"0123456789")).unwrap();
        assert_eq!(uploads.begin(request(3, b"x")), None);
        assert_eq!(uploads.stop(2), Stopped::Nothing);
        assert_eq!(
            uploads.answered(2, true),
            Answered::Pump {
                message: end(2),
                piece: false
            }
        );
        assert_eq!(uploads.stop(3), Stopped::Dropped);
        assert_eq!(
            uploads.answered(2, false),
            Answered::Done { next: None },
            "3 was dropped"
        );
        assert_eq!(uploads.stop(9), Stopped::Nothing);
    }

    /// A lost link takes every upload with it; the next begins at once.
    #[test]
    fn a_lost_link_takes_every_upload() {
        let mut uploads = Uploads::with_piece(4);
        uploads.begin(request(1, b"0123456789")).unwrap();
        uploads.begin(request(2, b"ab"));
        uploads.answered(1, true);
        uploads.link_lost();
        assert_eq!(uploads.written(1), Written::Nothing);
        assert_eq!(uploads.answered(2, true), Answered::NotAnUpload);
        assert!(uploads.begin(request(3, b"ab")).is_some());
    }

    /// The largest piece is the protocol's.
    #[test]
    fn a_piece_is_at_most_what_a_frame_holds() {
        let bytes = vec![7; MAX_PIECE + 5];
        let mut uploads = Uploads::default();
        uploads.begin(request(1, &bytes)).unwrap();
        let Answered::Pump {
            message: ToCore::AgentUploadChunk(first),
            ..
        } = uploads.answered(1, true)
        else {
            panic!("a piece")
        };
        assert_eq!(first.data.len(), MAX_PIECE);
        assert!(ToCore::AgentUploadChunk(first).encode().is_ok());
        let Written::Piece {
            message: ToCore::AgentUploadChunk(last),
            sent,
        } = uploads.written(1)
        else {
            panic!("the rest")
        };
        assert_eq!((last.data.len(), sent), (5, MAX_PIECE as u64));
    }
}
