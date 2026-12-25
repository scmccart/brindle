//! The core's shell for small pictures (OpenSpec change
//! `agents-small-thumbnails`, design decisions 1 to 4): an
//! `AGENT_READ_ATTACHMENT` with `within` goes to the pure [`Pictures`],
//! which says what is answered now and which picture is made next. A worker
//! on a child place of its own (`ChildPlaces`, `process R8`) makes it with
//! the platform's `small_picture`, a program for each image that has shut
//! itself in, and the answer comes back on a channel with the loop's waker
//! woken.
//!
//! The core never waits for a program. One that nobody waits for any more,
//! and the one that runs when the core exits, is killed through its
//! [`Trees`]. Nothing here outlives the core (`process R2`): a client asks
//! the next one again, which makes the picture anew.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};

use brindle_remote_protocol::client::{AttachmentPiece, ErrorMessage, NoPicture, PictureEdge, ToClient};
use brindle_remote_protocol::{RequestId, SessionId};
use brindle_transcript::{SentCopy, SentId, SentState};

use super::finder::ChildKind;
use super::small::{Answer, Answers, Key, Pictures, Wait};
use super::{Core, log};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::platform::small::{Small, Why};
use crate::server::platform::{self, Trees};

/// The pictures wanted and kept, and the program that runs.
pub(super) struct SmallReads {
    pictures: Pictures<Token>,
    /// The program's that makes one now.
    making: Trees,
    sender: Sender<Small>,
    made: Receiver<Small>,
}

impl Default for SmallReads {
    fn default() -> Self {
        let (sender, made) = mpsc::channel();
        Self { pictures: Pictures::default(), making: Trees::default(), sender, made }
    }
}

impl SmallReads {
    /// The core exits (`process R16`): the program that runs is killed, and
    /// one that its worker starts after this as it starts.
    pub(super) fn end(&self) {
        self.making.close();
    }

    /// Copy `copy` of session `id` is gone from its store.
    pub(super) fn copy_gone(&mut self, id: SessionId, copy: SentId) {
        self.pictures.copy_gone(id, copy);
    }
}

impl<L: EventLoop> Core<L> {
    /// A read by `client` of copy `number` of a file that session `id`'s
    /// agent sent, small: at most `most` bytes of the PNG from `offset`. As
    /// for the copy itself, only one that an entry of the session's log
    /// names is read.
    #[expect(clippy::too_many_arguments, reason = "a request's fields")]
    pub(super) fn read_small(&mut self, client: Token, req: RequestId, id: SessionId, number: u64, offset: u64, most: u64, edge: PictureEdge) {
        let key = Key { session: id, copy: SentId(number), edge };
        let wait = Wait { client, req, offset, most };
        let acp = self.sessions.get(&id).and_then(|session| session.agent_ref()).and_then(|agent| agent.acp());
        let is_picture = acp.and_then(|acp| acp.sent_copy(key.copy)).map(|file| match &file.state {
            SentState::There { copy: SentCopy::Kept { picture, .. }, .. } => picture.is_some(),
            SentState::There { copy: SentCopy::NotKept { .. }, .. } | SentState::NotShown { .. } => false,
        });
        let answers = match is_picture {
            Some(true) => self.small.pictures.ask(key, wait),
            Some(false) => vec![(key, wait, Answer::None(NoPicture::Undrawable))],
            None => vec![(key, wait, Answer::Gone)],
        };
        self.answer_small(answers);
        self.tend_small();
    }

    /// `client` left, or has `session` no more.
    pub(super) fn drop_small(&mut self, client: Token, session: Option<SessionId>) {
        match session {
            Some(session) => {
                let answers = self.small.pictures.detached(client, session);
                self.answer_small(answers);
            }
            None => self.small.pictures.forget(client),
        }
        self.tend_small();
    }

    /// Each turn: what was made is answered and kept, what goes with a
    /// session that is over goes, and the next picture is made.
    pub(super) fn take_small(&mut self) {
        while let Ok(small) = self.small.made.try_recv() {
            self.children.free(ChildKind::Picture);
            self.small_made(small);
        }
        let over = self.small.pictures.sessions().into_iter().filter(|id| !self.sessions.contains_key(id)).collect::<Vec<_>>();
        for id in over {
            let answers = self.small.pictures.over(id);
            self.answer_small(answers);
        }
        self.tend_small();
    }

    fn small_made(&mut self, small: Small) {
        match &small {
            Small::Unavailable(Why::Ever(why)) => log!("this host makes no small pictures of sent images: {why}"),
            Small::Unavailable(Why::Now(why)) => log!("can't make a small picture of a sent image: {why}"),
            Small::Picture(_) | Small::Undrawable | Small::Gone => {}
        }
        let answers = self.small.pictures.made(small);
        self.answer_small(answers);
    }

    /// Ends the program nobody waits for, and starts the next.
    fn tend_small(&mut self) {
        if self.small.pictures.unwanted() {
            self.small.making.close();
        }
        while self.children.take(ChildKind::Picture) {
            let Some(key) = self.small.pictures.next() else {
                return self.children.free(ChildKind::Picture);
            };
            let acp = self.sessions.get(&key.session).and_then(|session| session.agent_ref()).and_then(|agent| agent.acp());
            let Some(copy) = acp.and_then(|acp| acp.sent_file(key.copy)) else {
                self.children.free(ChildKind::Picture);
                self.small_made(Small::Gone);
                continue;
            };
            let trees = Trees::default();
            self.small.making = trees.clone();
            let sender = self.small.sender.clone();
            let waker = self.ev.waker();
            let worker = std::thread::Builder::new().name("small-picture".into()).spawn(move || {
                let small = catch_unwind(AssertUnwindSafe(|| platform::small_picture(Path::new(&copy), key.edge.px(), &trees)))
                    .unwrap_or_else(|_| Small::Unavailable(Why::Now("its worker failed".into())));
                // A core that went has nothing to answer.
                if sender.send(small).is_ok() {
                    let _ = waker.wake();
                }
            });
            if let Err(failure) = worker {
                self.children.free(ChildKind::Picture);
                self.small_made(Small::Unavailable(Why::Now(format!("can't start its worker: {failure}"))));
            }
        }
    }

    fn answer_small(&mut self, answers: Answers<Token>) {
        for (Key { session, copy, .. }, Wait { client, req, .. }, answer) in answers {
            let refused = |message: String, picture| ToClient::Error(ErrorMessage { req: Some(req), session: Some(session), message, picture });
            let answer = match answer {
                Answer::Piece { offset, total, data } => {
                    ToClient::Attachment(AttachmentPiece { req, session, id: copy.0, offset, total, data })
                }
                Answer::None(NoPicture::Undrawable) => {
                    refused(format!("session {session}: sent file {copy} isn't an image that can be drawn"), Some(NoPicture::Undrawable))
                }
                Answer::None(NoPicture::Unavailable) => {
                    refused(format!("session {session}: no small picture of sent file {copy} can be made"), Some(NoPicture::Unavailable))
                }
                Answer::Gone => refused(format!("session {session}: sent file {copy} is no longer kept"), None),
            };
            self.send_client(client, answer);
        }
    }
}
