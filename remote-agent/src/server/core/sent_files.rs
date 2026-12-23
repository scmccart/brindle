//! The core's shell for the files an agent sent (OpenSpec change
//! `agents-mcp-server`, design decisions 9 and 10): the threads that look at
//! them, and what is done with what they find.
//!
//! - **When a look runs** is the pure [`looks`](super::looks)' to say, on
//!   the places the file searches share (`finder.rs`): `process R8`'s stated
//!   exception. A thread can be held by a file server that is gone, and
//!   nothing ends it, so a call's answer never waits for one, and neither
//!   does a quit or an upgrade: the threads are never joined, hold nothing
//!   of the core's, and end with the process.
//! - **What is looked at** is the pure [`sent`]'s, one path at a time
//!   through `platform::follow_links`, under `catch_unwind` (`process R3`).
//! - **A call's files** are stepped into its session (`Input::ToolSent`),
//!   which decides what is shown, and its tool process is answered once the
//!   session's checkpoint is its holder's (`tool_conns.rs`).
//! - **An entry still `Looking`** in an adopted session is looked at again
//!   ([`Core::look_again`]): what the entry says is all the record there is.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::tools::{FileAnswer, ToolSend, ToolToken};
use brindle_transcript::{NotShown, SentFile};

use super::looks::{Asker, Looked, Looks, Work};
use super::sent::{self, Look, Place, Seen};
use super::{Core, log};
use crate::acp::reduce::{Input, SentCall, ToLookAt, ToolAnswer};
use crate::server::event_loop::EventLoop;
use crate::server::platform::follow::Stopped;
use crate::server::{fault, platform};

/// What there is to look at for some paths: a call's, or an entry's.
type Plan = fn(&[String], Place<'_>) -> Vec<Look>;

/// What a thread says of the look `id`.
enum News {
    Found { id: u64, index: usize, file: SentFile, answer: FileAnswer },
    Ended { id: u64 },
}

/// The looks, and the channel their threads speak on.
pub(super) struct SentFiles {
    looks: Looks,
    sender: Sender<News>,
    news: Receiver<News>,
}

impl Default for SentFiles {
    fn default() -> Self {
        let (sender, news) = mpsc::channel();
        Self { looks: Looks::default(), sender, news }
    }
}

impl SentFiles {
    /// The calls of the start `token` names that are being looked at.
    pub(super) fn calls(&self, session: SessionId, token: &ToolToken) -> Vec<u64> {
        self.looks.calls(session, token)
    }
}

impl<L: EventLoop> Core<L> {
    /// Has the files of call `send` of session `id` looked at, for the start
    /// `token` names.
    pub(super) fn look_at_call(&mut self, id: SessionId, token: ToolToken, send: &ToolSend, now: Instant) {
        let asker = Asker::Call { token, call: send.call(), caption: send.caption().map(str::to_owned) };
        self.look(id, asker, send.files(), sent::plan, now);
    }

    /// Has what session `id`'s log shows as still to be looked at looked at:
    /// a core before this one had it to do.
    pub(super) fn look_again(&mut self, id: SessionId, now: Instant) {
        let acp = self.sessions.get(&id).and_then(|session| session.agent_ref()).and_then(|agent| agent.acp());
        let entries = acp.map(|acp| acp.to_look_at()).unwrap_or_default();
        self.look_at_entries(id, entries, now);
    }

    /// Has the files of session `id`'s `entries` looked at, as they are now.
    pub(super) fn look_at_entries(&mut self, id: SessionId, entries: Vec<ToLookAt>, now: Instant) {
        for ToLookAt { thread, entry, paths } in entries {
            self.look(id, Asker::Entry { thread, entry }, &paths, sent::plan_again, now);
        }
    }

    fn look(&mut self, id: SessionId, asker: Asker, paths: &[String], plan: Plan, now: Instant) {
        let Some(session) = self.sessions.get(&id) else {
            return;
        };
        let Some(acp) = session.agent_ref().and_then(|agent| agent.acp()) else {
            return;
        };
        // The conversation's directory, which ACP ties it to, or while a
        // load replays it, the one it is continued in.
        let cwd = acp.transcript().conversation().map(|conversation| conversation.cwd.as_str());
        let place =
            Place { style: platform::PATH_STYLE, home: acp.store().home.as_deref(), cwd: cwd.unwrap_or(acp.cwd()) };
        let files = plan(paths, place);
        self.sent_files.looks.ask(id, asker, files, now);
    }

    /// Each turn: what the threads found is taken, the calls that are done
    /// or out of time are answered, and the looks that may start do.
    pub(super) fn tend_looks(&mut self, now: Instant) {
        let mut freed = 0;
        while let Ok(news) = self.sent_files.news.try_recv() {
            match news {
                News::Found { id, index, file, answer } => self.sent_files.looks.found(id, index, file, answer),
                News::Ended { id } => freed += usize::from(self.sent_files.looks.ended(id)),
            }
        }
        for looked in self.sent_files.looks.answered(now) {
            self.looked_at(looked);
        }
        freed += self.sent_files.looks.slow(now);
        for _ in 0..freed {
            self.finder.free_place();
        }
        loop {
            let finder = &mut self.finder;
            let Some(work) = self.sent_files.looks.start(now, || finder.take_place()) else {
                break;
            };
            self.start_look(work);
        }
        if freed > 0 {
            // The reads that wait for a place (`agent_files.rs`).
            self.start_reads();
        }
    }

    fn start_look(&mut self, work: Work) {
        let id = work.id;
        let sender = self.sent_files.sender.clone();
        let waker = self.ev.waker();
        let started = std::thread::Builder::new().name("sent-files".into()).spawn(move || {
            let look = catch_unwind(AssertUnwindSafe(|| {
                for (index, look) in work.files.into_iter().enumerate() {
                    let (file, answer) = look_at(look, work.until);
                    // A core that went has nothing to answer.
                    if sender.send(News::Found { id, index, file, answer }).is_err() {
                        return;
                    }
                }
            }));
            if look.is_err() {
                // Rust's own hook has written the panic's words to stderr,
                // the core's log: a path may be in them, never a token,
                // which no debug form holds.
                log!("looking at an agent's files failed");
            }
            if sender.send(News::Ended { id }).is_ok() {
                let _ = waker.wake();
            }
        });
        if let Err(failure) = started {
            log!("can't look at an agent's files: {failure}");
            if self.sent_files.looks.ended(id) {
                self.finder.free_place();
            }
        }
    }

    /// Steps the session that `looked` is of. Its call is over when the
    /// session is gone or being hung up, or its step failed.
    fn looked_at(&mut self, looked: Looked) {
        let Looked { session: id, asker, files } = looked;
        match asker {
            Asker::Entry { thread, entry } => {
                let files = files.into_iter().map(|(file, _)| file).collect();
                self.agent_step(id, Input::ToolLooked { thread, entry, files });
            }
            Asker::Call { token, call, caption } => {
                self.tool_told = None;
                if self.sessions.get(&id).is_some_and(|session| !session.life.is_hung_up()) {
                    let sent = SentCall { token: &token, call, caption: caption.as_deref(), files };
                    self.agent_step(id, Input::ToolSent(sent));
                }
                let (answer, stored) = self.tool_told.take().unwrap_or((ToolAnswer::Over, None));
                self.answer_call(id, &token, call, answer, stored);
            }
        }
    }
}

/// Looks at one file, on a thread of its own.
fn look_at(look: Look, until: Instant) -> (SentFile, FileAnswer) {
    sent::looked(look, |path| {
        hold_at_gate(path);
        let check = |target: &str| sent::refusal(platform::PATH_STYLE, target);
        let followed = platform::follow_links::<NotShown>(path, check, || Instant::now() >= until)?;
        // Of the handle, so it is the file that was followed to.
        let metadata = followed.file.metadata().map_err(|_| Stopped::Unreadable)?;
        Ok(Seen { path: followed.path, bytes: metadata.len(), modified: metadata.modified().ok() })
    })
}

/// How long a held look waits for its gate, so a test that never opens it
/// can't keep a thread for good.
const GATE_LIMIT: Duration = Duration::from_secs(120);

/// `BRINDLE_TEST_LOOK_GATE` (debug builds only) names a file: a look at a
/// path in the folder of the same name and `.held` waits until that file
/// exists, as a look at a file server that is gone does.
fn hold_at_gate(path: &str) {
    static GATE: OnceLock<Option<PathBuf>> = OnceLock::new();
    let Some(gate) = fault::gate(fault::LOOK_GATE, &GATE) else {
        return;
    };
    let mut held = gate.as_os_str().to_owned();
    held.push(".held");
    if !Path::new(path).starts_with(held) {
        return;
    }
    let until = Instant::now() + GATE_LIMIT;
    while !gate.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::holder::{self as h1, HeldSession, SessionMeta};
    use brindle_transcript::{Entry, SentFiles as Files, Thread};

    use super::*;
    use crate::acp::checkpoint;
    use crate::acp::reduce::AgentSession;
    use crate::server::core::agents::Agent;
    use crate::server::core::sessions::Session;
    use crate::server::core::{Claim, Paths, claim, files, usage::Usage};
    use crate::server::dir::tests::TempDir;
    use crate::server::event_loop::Loop;
    use crate::server::platform::listen::Identity;

    const SESSION: SessionId = 3;

    /// The spec's "A core restart during the look": what the log of an
    /// adopted session shows as still to be looked at is, once, and every
    /// place is free afterwards.
    #[test]
    fn an_adopted_sessions_entry_is_looked_at_again() {
        let temp = TempDir::new("sent-again");
        std::fs::write(temp.0.join("a.png"), "123").unwrap();
        let cwd = temp.0.to_str().unwrap().to_owned();
        let mut before = AgentSession::new(cwd.clone(), "test".into(), platform::DIRECTORY_STYLE);
        let (entry, _) = before.replay_sent_for_test(Thread::Main, &["a.png", "gone.png"]);
        let stored = checkpoint::encode(&before).unwrap().bytes;

        let paths = Paths::new(&temp.0).unwrap();
        let Claim::Core(lock) = claim(&paths).unwrap() else {
            panic!("another core holds the lock");
        };
        let ledger = Usage::open(&temp.0, None, 0);
        let mut core =
            Core::new(Loop::new().unwrap(), temp.0.clone(), paths, lock, "test".into(), Identity::own(), ledger).unwrap();
        let held = HeldSession {
            session: SESSION,
            pid: 42,
            cols: 0,
            rows: 0,
            exit: None,
            meta: SessionMeta { cwd: Some(cwd), ..SessionMeta::default() }.to_value(),
            truncated: false,
            mode: h1::SpawnMode::Pipes,
        };
        let (mut session, _) = Session::adopted(7, held, Instant::now()).unwrap();
        let agent = session.agent().unwrap();
        *agent = Agent::adopting();
        agent.checkpoint_read(&stored);
        core.sessions.insert(SESSION, session);
        core.agent_adopted(SESSION, false, b"");

        // Every place taken, it waits; one freed, it is looked at.
        while core.finder.take_place() {}
        core.tend_looks(Instant::now());
        assert!(core.sent_files.news.try_recv().is_err());
        core.finder.free_place();
        core.tend_looks(Instant::now());
        let acp = |core: &Core<Loop>| core.sessions[&SESSION].agent_ref().and_then(|agent| agent.acp()).unwrap().clone();
        while !acp(&core).to_look_at().is_empty() {
            let news = core.sent_files.news.recv_timeout(Duration::from_secs(10)).expect("two files, and the end");
            core.sent_files.sender.send(news).unwrap();
            core.tend_looks(Instant::now());
        }
        let acp = acp(&core);
        let Some(Entry::Sent { files: Files::Looked { files: looked }, .. }) = acp.transcript().entry(entry) else {
            panic!("not looked at: {:?}", acp.transcript().entry(entry));
        };
        assert_eq!(looked.iter().map(|file| file.is_there()).collect::<Vec<_>>(), [true, false]);
        assert!(acp.to_look_at().is_empty());
        assert!(core.finder.take_place() && !core.finder.take_place(), "the place it had, of {}", files::MAX_SEARCHES);
    }
}
