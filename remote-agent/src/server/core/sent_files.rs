//! The core's shell for the files an agent sent (OpenSpec changes
//! `agents-mcp-server`, design decisions 9 and 10, and `agents-sent-files`,
//! decisions 2 to 4): the threads that look at them and copy them, and what
//! is done with what they find.
//!
//! - **When a look runs** is the pure [`looks`](super::looks)' to say, on
//!   the places the file searches share (`finder.rs`): `process R8`'s stated
//!   exception. A thread can be held by a file server that is gone, and
//!   nothing ends it, so a call's answer never waits for one, and neither
//!   does a quit or an upgrade: the threads are never joined, hold nothing
//!   of the core's but the flag that tells them to stop, and end with the
//!   process.
//! - **What is looked at** is the pure [`sent`]'s, one path at a time
//!   through `platform::follow_links`, under `catch_unwind` (`process R3`).
//! - **A file that is there is copied** from that same handle
//!   (`sent_copies.rs`), into the room the pure [`copies`] gives its
//!   session. It is said to be there before that, so a copy that takes too
//!   long doesn't hide it.
//! - **A call's files** are stepped into its session (`Input::ToolSent`),
//!   which decides what is shown, and its tool process is answered once the
//!   session's checkpoint is its holder's (`tool_conns.rs`).
//! - **An entry still `Looking`** in an adopted session is looked at again
//!   ([`Core::look_again`]): what the entry says is all the record there is.
//! - **A copy that no entry names goes** ([`Core::sent_changed`]): its entry
//!   was trimmed, cleared or cut by a rewind, or never added since its look
//!   came too late. A session's store goes with it
//!   ([`Core::remove_over_stores`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::tools::{FileAnswer, ToolSend, ToolToken};
use brindle_transcript::{NotKept, NotShown, SentFile, SentId, StoreName};

use super::copies::{self, Copies, Room};
use super::looks::{self, Asker, LookedCall, Looks, Work};
use super::sent::{self, Contents, Look, Place, Seen};
use super::sent_copies::{self, Chore, Chores, Copier, Tidied};
use super::{Core, attachments, log};
use crate::acp::reduce::attach::{absolute, join};
use crate::acp::reduce::{AgentSession, Input, SentCall, SentStore, ToLookAt, ToolAnswer};
use crate::server::event_loop::EventLoop;
use crate::server::platform::follow::Stopped;
use crate::server::{fault, platform};

/// How long an exit waits for the stores of ended sessions to go. What is
/// left then goes at the next core's first sweep.
const CHORES_WAIT: Duration = Duration::from_secs(2);

/// What there is to look at for some paths: a call's, or an entry's.
type Plan = fn(&[String], Place<'_>) -> Vec<Look>;

/// What a thread says of the look `id`, or of the copies.
enum News {
    /// The file is there, and is copied now.
    Copying { id: u64, index: usize, file: SentFile, answer: FileAnswer },
    /// All there is to know of the file, and its copy with its length.
    Found { id: u64, index: usize, file: SentFile, answer: FileAnswer, copy: Option<(StoreName, SentId, u64)> },
    Ended { id: u64, session: SessionId, store: Option<StoreName> },
    Tidied(Tidied),
}

/// The looks and the copies, and the channel their threads speak on.
pub(super) struct SentFiles {
    looks: Looks,
    copies: Copies,
    /// Where each store in `copies` is, for its end.
    dirs: BTreeMap<StoreName, PathBuf>,
    chores: Chores,
    /// What tells each look's thread that nobody waits for it any more.
    stops: BTreeMap<u64, Arc<AtomicBool>>,
    /// Which core this is, for its stores' markers.
    owner: String,
    sender: Sender<News>,
    news: Receiver<News>,
}

impl SentFiles {
    /// Those of the core that serves `dir`.
    pub(super) fn new(dir: &Path) -> Self {
        let (sender, news) = mpsc::channel();
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        let host = platform::sys::host_name().unwrap_or_default();
        Self {
            looks: Looks::default(),
            copies: Copies::default(),
            dirs: BTreeMap::new(),
            chores: Chores::default(),
            stops: BTreeMap::new(),
            owner: attachments::owner(&host, &dir.to_string_lossy()),
            sender,
            news,
        }
    }

    pub(super) fn owner(&self) -> &str {
        &self.owner
    }

    /// Whether the directory `name` is a live session's store of sent files,
    /// or is being removed.
    pub(super) fn has_store(&self, name: &str) -> bool {
        StoreName::new(name).is_some_and(|name| self.copies.has(&name))
    }

    /// The session that had `store` is over.
    pub(super) fn over(&mut self, store: &StoreName) {
        self.copies.over(store);
    }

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
        let first = self.take_numbers(id, send.files().len());
        self.look(id, asker, send.files(), first, sent::plan, now);
    }

    /// Has what session `id`'s log shows as still to be looked at looked at:
    /// a core before this one had it to do. While its conversation is still
    /// loaded there may be more, and the load's end has them all looked at.
    pub(super) fn look_again(&mut self, id: SessionId, now: Instant) {
        let acp = self.sent_session(id).filter(|acp| !acp.replaying());
        let entries = acp.map(|acp| acp.to_look_at()).unwrap_or_default();
        self.look_at_entries(id, entries, now);
    }

    /// Has the files of session `id`'s `entries` looked at, as they are now:
    /// numbered from the oldest, and the newest first.
    pub(super) fn look_at_entries(&mut self, id: SessionId, entries: Vec<ToLookAt>, now: Instant) {
        let mut numbered: Vec<(ToLookAt, SentId)> = Vec::with_capacity(entries.len());
        for look in copies::by_age(entries) {
            let first = self.take_numbers(id, look.paths.len());
            numbered.push((look, first));
        }
        for (ToLookAt { thread, entry, paths }, first) in numbered.into_iter().rev() {
            self.look(id, Asker::Entry { thread, entry }, &paths, first, sent::plan_again, now);
        }
    }

    fn sent_session(&self, id: SessionId) -> Option<&AgentSession> {
        self.sessions.get(&id)?.agent_ref()?.acp()
    }

    /// The first number for the copies of `files` files of session `id`;
    /// without a store there are none, and none is used.
    fn take_numbers(&mut self, id: SessionId, files: usize) -> SentId {
        let acp = self.sessions.get_mut(&id).and_then(|session| session.agent()).and_then(|agent| agent.running());
        acp.and_then(|acp| acp.sent_store_mut().as_mut()).map_or(SentId(0), |store| store.take(files))
    }

    /// Where session `id` keeps the files its agent sent; none when it has
    /// no attachments directory, or one that isn't absolute.
    fn sent_place(&self, id: SessionId) -> Option<sent_copies::Place> {
        let acp = self.sent_session(id)?;
        let store = acp.store();
        let SentStore { name, .. } = acp.sent_store()?;
        absolute(&store.root, store.windows).then(|| sent_copies::Place {
            store: name.clone(),
            root: PathBuf::from(&store.root),
            dir: PathBuf::from(join(&store.root, name.as_str(), store.windows)),
            marker: attachments::owned_marker(&self.sent_files.owner),
        })
    }

    /// Session `id`'s copies are known from now on: a new session has none,
    /// and an adopted one's are listed. One from before copies gets a store.
    pub(super) fn sent_store_known(&mut self, id: SessionId, adopted: bool) -> Option<StoreName> {
        let acp = self.sessions.get_mut(&id)?.agent()?.running()?;
        let made = acp.sent_store().is_none();
        if made {
            *acp.sent_store_mut() = super::kept::new_sent_store();
        }
        let name = acp.sent_store()?.name.clone();
        if !adopted || made {
            self.sent_files.copies.fresh(name.clone());
            return Some(name);
        }
        let named = acp.sent_named();
        match self.sent_place(id) {
            Some(place) => {
                self.sent_files.copies.adopted(name.clone());
                self.sent_files.dirs.insert(name.clone(), place.dir.clone());
                self.give_chore(Chore::List { place, named });
            }
            None => self.sent_files.copies.fresh(name.clone()),
        }
        Some(name)
    }

    /// What session `id`'s entries name may have changed: the copies that
    /// none does any more go.
    pub(super) fn sent_changed(&mut self, id: SessionId) {
        let Some(place) = self.sent_place(id) else {
            return;
        };
        let Some(named) = self.sent_session(id).map(|acp| acp.sent_named()) else {
            return;
        };
        let ids = self.sent_files.copies.unnamed(&place.store, &named);
        if !ids.is_empty() {
            self.give_chore(Chore::Remove { place, ids });
        }
    }

    /// Has the stores of the sessions that are over removed, once nothing
    /// writes to them.
    pub(super) fn remove_over_stores(&mut self) {
        for store in self.sent_files.copies.removals() {
            match self.sent_files.dirs.remove(&store) {
                Some(dir) => self.give_chore(Chore::End { store: Some(store), dir }),
                None => self.sent_files.copies.removed(&store),
            }
        }
    }

    pub(super) fn give_chore(&mut self, chore: Chore) {
        let sender = self.sent_files.sender.clone();
        let waker = self.ev.waker();
        self.sent_files.chores.give(chore, move |tidied| {
            // A core that went has nothing to hear.
            if sender.send(News::Tidied(tidied)).is_ok() {
                let _ = waker.wake();
            }
        });
    }

    /// The core exits: its looks are told to stop, so that none writes when
    /// the next core has their sessions, and when it `waits` the stores of
    /// the sessions that ended have a moment to go.
    pub(super) fn end_copies(&mut self, waits: bool) {
        self.sent_files.stops.values().for_each(|stop| stop.store(true, Ordering::Relaxed));
        let until = Instant::now() + CHORES_WAIT;
        while waits && !self.sent_files.chores.is_done() {
            match self.sent_files.news.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(News::Tidied(Tidied::Done)) => self.sent_files.chores.done(),
                Ok(_) => {}
                Err(_) => return log!("what agents sent in sessions that ended is left for the next sweep"),
            }
        }
    }

    fn look(&mut self, id: SessionId, asker: Asker, paths: &[String], first: SentId, plan: Plan, now: Instant) {
        let Some(acp) = self.sent_session(id) else {
            return;
        };
        // The conversation's directory, which ACP ties it to, or while a
        // load replays it, the one it is continued in.
        let cwd = acp.transcript().conversation().map(|conversation| conversation.cwd.as_str());
        let place =
            Place { style: platform::PATH_STYLE, home: acp.store().home.as_deref(), cwd: cwd.unwrap_or(acp.cwd()) };
        let files = plan(paths, place);
        self.sent_files.looks.ask(id, asker, files, first, now);
    }

    /// Each turn: what the threads found is taken, the calls that are done
    /// or out of time are answered, and the looks that may start do.
    pub(super) fn tend_looks(&mut self, now: Instant) {
        let news = self.sent_files.news.try_iter().collect();
        self.tend_looks_with(news, now);
    }

    fn tend_looks_with(&mut self, news: Vec<News>, now: Instant) {
        for id in self.sent_files.looks.sessions() {
            if self.sessions.get(&id).is_none_or(|session| session.life.is_hung_up()) {
                self.sent_files.looks.close(id, now);
            }
        }
        let mut freed = 0;
        // The sessions whose copies are known better now than before.
        let mut changed = Vec::new();
        for news in news {
            let SentFiles { looks, copies, chores, stops, .. } = &mut self.sent_files;
            match news {
                News::Copying { id, index, file, answer } => looks.copying(id, index, file, answer, now),
                News::Found { id, index, file, answer, copy } => {
                    if let Some((store, copy, bytes)) = copy {
                        copies.kept(&store, copy, bytes);
                    }
                    looks.found(id, index, file, answer, now);
                }
                News::Ended { id, session, store } => {
                    freed += usize::from(looks.ended(id));
                    stops.remove(&id);
                    if let Some(store) = store {
                        copies.done(&store);
                    }
                    changed.push(session);
                }
                News::Tidied(Tidied::Listed { store, files }) => {
                    copies.listed(&store, files);
                    changed.extend(self.kept.iter().find(|(_, kept)| kept.has_sent(&store)).map(|(id, _)| *id));
                }
                News::Tidied(Tidied::Gone { store, id }) => {
                    copies.gone(&store, id);
                    if let Some((session, _)) = self.kept.iter().find(|(_, kept)| kept.has_sent(&store)) {
                        self.small.copy_gone(*session, id);
                    }
                }
                News::Tidied(Tidied::Ended { store }) => copies.removed(&store),
                News::Tidied(Tidied::Done) => chores.done(),
            }
        }
        let (calls, entries) = looks::by_step(self.sent_files.looks.answered(now));
        for call in calls {
            self.call_looked_at(call);
        }
        for (id, looked) in entries {
            self.agent_step(id, Input::ToolLooked(looked));
        }
        for id in self.sent_files.looks.unwanted() {
            if let Some(stop) = self.sent_files.stops.get(&id) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        // Once their entries are added: what they don't name goes.
        for id in changed {
            self.sent_changed(id);
        }
        self.remove_over_stores();
        freed += self.sent_files.looks.slow(now);
        for _ in 0..freed {
            self.finder.free_place();
        }
        loop {
            let ready: BTreeSet<SessionId> =
                self.sent_files.looks.sessions().into_iter().filter(|id| self.may_copy(*id)).collect();
            let finder = &mut self.finder;
            let started = self.sent_files.looks.start(now, |id| ready.contains(&id), || finder.take_place());
            let Some(work) = started else {
                break;
            };
            self.start_look(work);
        }
        if freed > 0 {
            // The reads that wait for a place (`agent_files.rs`).
            self.start_reads();
        }
    }

    /// Whether session `id`'s next files can be looked at now: what is in
    /// its store is known. Without a store they are looked at all the same.
    fn may_copy(&self, id: SessionId) -> bool {
        self.sent_place(id).is_none_or(|place| self.sent_files.copies.is_ready(&place.store))
    }

    fn start_look(&mut self, work: Work) {
        let (id, session) = (work.id, work.session);
        let place = self.sent_place(session);
        if let Some(place) = &place {
            self.sent_files.dirs.insert(place.store.clone(), place.dir.clone());
        }
        let store = place.as_ref().map(|place| place.store.clone());
        let room = store.as_ref().map(|store| self.sent_files.copies.begin(store, work.first, work.files.len(), work.sent));
        let sender = self.sent_files.sender.clone();
        let waker = self.ev.waker();
        let stop = Arc::new(AtomicBool::new(false));
        self.sent_files.stops.insert(id, stop.clone());
        let written = store.clone();
        let started = std::thread::Builder::new().name("sent-files".into()).spawn(move || {
            let look = catch_unwind(AssertUnwindSafe(|| look_and_copy(work, place, room.unwrap_or_default(), &stop, &sender)));
            if look.is_err() {
                // Rust's own hook has written the panic's words to stderr,
                // the core's log: a path may be in them, never a token,
                // which no debug form holds.
                log!("looking at an agent's files failed");
            }
            if sender.send(News::Ended { id, session, store: written }).is_ok() {
                let _ = waker.wake();
            }
        });
        if let Err(failure) = started {
            log!("can't look at an agent's files: {failure}");
            self.sent_files.stops.remove(&id);
            if let Some(store) = &store {
                self.sent_files.copies.done(store);
            }
            if self.sent_files.looks.ended(id) {
                self.finder.free_place();
            }
        }
    }

    /// Steps the session that `looked` is a call of, and answers it. The
    /// call is over when the session is gone or being hung up, or its step
    /// failed.
    fn call_looked_at(&mut self, looked: LookedCall) {
        let LookedCall { session: id, token, call, caption, files } = looked;
        log!("session {id}: the look at its call is over");
        self.tool_told = None;
        if self.sessions.get(&id).is_some_and(|session| !session.life.is_hung_up()) {
            let sent = SentCall { token: &token, call, caption: caption.as_deref(), files };
            self.agent_step(id, Input::ToolSent(sent));
        }
        let (answer, stored) = self.tool_told.take().unwrap_or((ToolAnswer::Over, None));
        self.answer_call(id, &token, call, answer, stored);
    }
}

/// Looks at the files of `work` in turn, on a thread of its own, and copies
/// each one that is there to `place`, saying what it finds as it goes. It
/// stops when `stop` says so, or once the core has gone.
fn look_and_copy(work: Work, place: Option<sent_copies::Place>, room: Room, stop: &AtomicBool, say: &Sender<News>) {
    let Work { id, files, first, until, .. } = work;
    let store = place.as_ref().map(|place| place.store.clone());
    let over = || stop.load(Ordering::Relaxed) || Instant::now() >= until;
    let gone = |older: SentId| {
        if let Some(store) = &store {
            let _ = say.send(News::Tidied(Tidied::Gone { store: store.clone(), id: older }));
        }
    };
    let held = std::cell::Cell::new(false);
    let begun = || {
        if held.get() {
            wait_for_gate();
        }
    };
    let mut copier = Copier { place, room, over: &over, gone: &gone, begun: &begun };
    for (index, look) in files.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        held.set(look.at.as_ref().is_ok_and(|path| is_held(path, ".copying")));
        let (mut file, mut answer, from) = look_at(look, until);
        let mut kept = None;
        if let Some((mut from, bytes)) = from {
            // It is there, whatever becomes of its copy.
            let _ = say.send(News::Copying { id, index, file: file.clone(), answer });
            let number = SentId(first.0.saturating_add(index as u64));
            let (contents, copy) = match sent_copies::head(&mut from, bytes) {
                Err(_) => (Contents::File, Err(NotKept::Failed)),
                Ok(head) => {
                    let contents = sent::contents(&head);
                    let (file, answer) = sent::copied(file.clone(), contents, Err(NotKept::TooSlow));
                    let _ = say.send(News::Copying { id, index, file, answer });
                    (contents, copier.copy(&mut from, &head, bytes, number))
                }
            };
            let copy = copy.and_then(|bytes| Ok((store.clone().ok_or(NotKept::Failed)?, bytes)));
            kept = copy.as_ref().ok().map(|(store, bytes)| (store.clone(), number, *bytes));
            (file, answer) = sent::copied(file, contents, copy.map(|(store, _)| (store, number)));
        }
        // A core that went has nothing to answer.
        if say.send(News::Found { id, index, file, answer, copy: kept }).is_err() {
            return;
        }
    }
}

/// Looks for one file: what it is in the entry, what the agent is told, and
/// the file itself, open for reading, with its length, when it is there.
fn look_at(look: Look, until: Instant) -> (SentFile, FileAnswer, Option<(fs::File, u64)>) {
    let until = until.min(Instant::now() + looks::LOOK_TIME);
    let mut found = None;
    let (file, answer) = sent::looked(look, |path| {
        if is_held(path, ".held") {
            wait_for_gate();
        }
        let check = |target: &str| sent::refusal(platform::PATH_STYLE, target);
        let followed = platform::follow_links::<NotShown>(path, check, || Instant::now() >= until)?;
        // Of the handle, so it is the file that was followed to.
        let metadata = followed.file.metadata().map_err(|_| Stopped::Unreadable)?;
        found = Some((followed.file, metadata.len()));
        Ok(Seen { path: followed.path, bytes: metadata.len(), modified: metadata.modified().ok() })
    });
    (file, answer, found)
}

/// How long a held look waits for its gate, so a test that never opens it
/// can't keep a thread for good.
const GATE_LIMIT: Duration = Duration::from_secs(120);

/// `BRINDLE_TEST_LOOK_GATE` (debug builds only) names a file. A look at a
/// path in the folder of the same name and `.held` waits until that file
/// exists, as a look at a file server that is gone does; and a copy of one in
/// the folder that ends in `.copying` waits after its first piece.
fn look_gate() -> Option<&'static Path> {
    static GATE: OnceLock<Option<PathBuf>> = OnceLock::new();
    fault::gate(fault::LOOK_GATE, &GATE)
}

/// Whether `path` is in the gate's folder that ends in `folder`.
fn is_held(path: &str, folder: &str) -> bool {
    look_gate().is_some_and(|gate| {
        let mut held = gate.as_os_str().to_owned();
        held.push(folder);
        Path::new(path).starts_with(held)
    })
}

fn wait_for_gate() {
    let until = Instant::now() + GATE_LIMIT;
    while look_gate().is_some_and(|gate| !gate.exists()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::holder::{self as h1, HeldSession, SessionMeta};
    use brindle_transcript::{Entry, SentCopy, SentFiles as Files, SentState, Thread};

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
            core.tend_looks_with(vec![news], Instant::now());
        }
        let acp = acp(&core);
        let Some(Entry::Sent { files: Files::Looked { files: looked }, .. }) = acp.transcript().entry(entry) else {
            panic!("not looked at: {:?}", acp.transcript().entry(entry));
        };
        assert_eq!(looked.iter().map(|file| file.is_there()).collect::<Vec<_>>(), [true, false]);
        // A session from before copies has a store now. Its attachments
        // directory isn't absolute here, so there is no place for a copy.
        assert!(acp.sent_store().is_some());
        let SentState::There { copy, .. } = &looked[0].state else {
            panic!("it is there");
        };
        assert_eq!(*copy, SentCopy::NotKept { why: NotKept::Failed });
        assert!(acp.to_look_at().is_empty());
        assert!(core.finder.take_place() && !core.finder.take_place(), "the place it had, of {}", files::MAX_SEARCHES);
    }
}
