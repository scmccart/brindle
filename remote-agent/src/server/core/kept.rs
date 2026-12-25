//! The core's attachment store (OpenSpec change `agents-prompt-context`,
//! design decisions 1–4 and 6): the shell around
//! [`attachments::plan`](super::attachments::plan). It gathers a session's
//! store, what its log and queue slot reference and what its directory
//! lists, calls the plan, and runs the steps through the platform's store
//! items (`fcis R1`, `R9`).
//!
//! - **`AGENT_UPLOAD_BEGIN`, `_CHUNK` and `_END`** (OpenSpec change
//!   `agents-prompt-images`, decision 3) clean the name, check the bounds
//!   and that the store's directories are private (making them), make the
//!   upload's file, append each piece as it arrives, seal the complete
//!   file read-only (kept exactly as sent) and keep the upload on its
//!   connection until a prompt takes it. A failed upload's file goes at
//!   once. Each piece of an upload that asked is answered by
//!   `AGENT_UPLOAD_GOT` (`remotes-pace-transfers`).
//! - **`AGENT_PROMPT`** with attachments takes its uploads (all or none),
//!   reads the kept texts and images it names into the session's
//!   [`AgentSession::texts`] and [`AgentSession::images`] (base64) and
//!   steps the prompt; whatever the step says,
//!   the store then drops what nothing references, so a refused prompt
//!   leaves no file.
//! - **A change** of what a session references (a step with a `Queue` or
//!   `Trimmed` event, a connection closing or detaching with untaken
//!   uploads) removes the unreferenced texts.
//! - **`AGENT_READ_ATTACHMENT`** reads a text the log or slot names, or a
//!   copy of a file the agent sent that the log names
//!   (`agents-sent-files`). Those are in a store of their own, which
//!   `sent_files.rs` fills: the agent is told of this one.
//! - **Adoption** lists the store again and reads the queued prompt's texts
//!   before the holder's tail can send it.
//! - **Ends** ([`Core::reconcile_stores`], each turn): a session's record
//!   gone writes its marker (or removes the store with 0 days); a new one
//!   is known. Each sweeps its attachments directory, and the default one
//!   is swept once clients are first accepted, after the startup adoption.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::{RequestId, SessionId};
use brindle_remote_protocol::client::{self, AttachmentPiece, PromptAttachment, ToClient};
use brindle_transcript::{
    Attachment, AttachmentId, IMAGE_LIMIT, MAX_ATTACHMENTS, MAX_SENT_BYTES, SentId, StoreName, UPLOAD_LIMIT,
};

use super::agents::AgentCommand;
use super::attachments::{
    self, Found, Kind, Piece, Refusal, Step, StoreEvent, StoreState, SweepAt, Upload,
};
use super::clients::error;
use super::sent_copies::Chore;
use super::{Core, log};
use crate::acp::base64;
use crate::acp::reduce::attach::{absolute, join, name_of};
use crate::acp::reduce::{AgentSession, Command, Refused, SentStore, Store};
use crate::server::event_loop::{EventLoop, Token};
use crate::server::platform::{store, sys};

/// What the core keeps of one agent session's store beside its
/// [`AgentSession`]: the store as the session had it (for its end, after
/// the session is gone) and the texts in it, with their sizes.
pub(super) struct Kept {
    store: Store,
    files: BTreeMap<AttachmentId, u64>,
    /// Its store of the files its agent sent, whose copies are
    /// `sent_files.rs`'s.
    sent: Option<StoreName>,
}

impl Kept {
    /// Whether `store` is the session's for the files its agent sent.
    pub(super) fn has_sent(&self, store: &StoreName) -> bool {
        self.sent.as_ref() == Some(store)
    }
}

/// The longest marker read back.
const MARKER_LIMIT: u64 = 64;

/// Seconds since the epoch, now.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A new agent session's store, from its `SPAWN_AGENT`: its attachments
/// directory (the spawn's, `~` the agent's home, else the core's cache
/// directory's), a fresh name, ids from 1 and its keep time.
pub(super) fn spawn_store(spawn: &client::SpawnAgent) -> Store {
    let home = store::agent_home(&spawn.env);
    let own_home = store::agent_home(&BTreeMap::new());
    let cache = attachments::cache_dir(|name| std::env::var(name).ok(), own_home.as_deref(), store::WINDOWS);
    let root = attachments::attachments_root(
        spawn.attachments_dir.as_deref(),
        cache.as_deref(),
        home.as_deref(),
        store::WINDOWS,
    )
    .unwrap_or_else(|why| {
        log!("an agent session keeps no attached text: {why}");
        String::new()
    });
    Store {
        root,
        name: new_name(),
        next: 1,
        keep_days: attachments::keep_days(spawn.attachments_keep_days),
        home,
        windows: store::WINDOWS,
    }
}

/// A session's store for the files its agent sends (OpenSpec change
/// `agents-sent-files`, decision 2): a fresh name beside its attachments'.
/// None when the clock says a year of five digits, which no store's name
/// has.
pub(super) fn new_sent_store() -> Option<SentStore> {
    StoreName::new(&new_name()).map(SentStore::new)
}

/// A fresh name for a store.
fn new_name() -> String {
    let random = sys::random_u64().unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos() as u64)
    });
    attachments::store_name(now_secs(), random)
}

/// Whether `store`'s directories are private to the user, made so when
/// they can be: `Ok` too when there is nothing to check (no absolute
/// directory), which the plan refuses on its own.
fn private(store: &Store) -> Result<(), String> {
    let Some(dir) = store.dir().filter(|_| absolute(&store.root, store.windows)) else {
        return Ok(());
    };
    store::make_private(Path::new(&store.root))
        .and_then(|()| store::make_private(Path::new(&dir)))
        .map_err(|error| error.to_string())
}

impl<L: EventLoop> Core<L> {
    /// The running agent session `id`, if it is one.
    fn acp(&mut self, id: SessionId) -> Option<&mut AgentSession> {
        self.sessions.get_mut(&id)?.agent()?.running()
    }

    /// What session `id` references: its log's and slot's kept texts and
    /// its untaken uploads.
    fn referenced(&mut self, id: SessionId) -> BTreeSet<AttachmentId> {
        let mut referenced = self.acp(id).map(|acp| acp.referenced()).unwrap_or_default();
        referenced.extend(self.uploads.of_session(id));
        referenced
    }

    /// `AGENT_UPLOAD_BEGIN` from `client` (`agents-prompt-images`, decision
    /// 3): checked before any byte arrives, the upload's file made empty
    /// and its declared length counted against the store, answered `OK`;
    /// or the `ERROR` saying why not.
    pub(super) fn client_agent_upload_begin(&mut self, client: Token, begin: client::AgentUploadBegin) {
        let client::AgentUploadBegin {
            req,
            session: id,
            upload,
            kind,
            name,
            bytes,
            acks,
        } = begin;
        if self.attached_session(client, id, Some(req)).is_none() {
            return;
        }
        let refuse = |core: &mut Self, why: String| {
            core.send_client(client, error(Some(req), Some(id), format!("session {id}: {why}")));
        };
        let Some(store) = self.acp(id).map(|acp| acp.store().clone()) else {
            return refuse(self, Refused::NotReady.to_string());
        };
        if let Some(refusal) = self.uploads.refusal(client, upload) {
            return refuse(self, refusal.to_string());
        }
        let (kind, name) = (Kind::of(kind), name_of(&name));
        let attached = AttachmentId(store.next.max(1));
        let private = private(&store);
        let none = BTreeMap::new();
        let files = self.kept.get(&id).map_or(&none, |kept| &kept.files);
        let state = StoreState {
            store: &store,
            private: private.as_ref().map(|_| ()).map_err(String::as_str),
            kept: files,
            referenced: &BTreeSet::new(),
        };
        let event = StoreEvent::Begin {
            id: attached,
            kind,
            bytes,
        };
        let steps = match attachments::plan(state, event, now_secs()) {
            Ok(steps) => steps,
            Err(refusal) => return refuse(self, refusal.to_string()),
        };
        for step in steps {
            let done = match step {
                Step::MakeDirs { root, dir } => store::make_private(Path::new(&root))
                    .and_then(|()| store::make_private(Path::new(&dir)))
                    .map_err(|error| Refusal::DirectoryNotPrivate { path: root, why: error.to_string() }.to_string()),
                Step::Create { file, .. } => store::create(Path::new(&file))
                    .map_err(|error| format!("can't keep the attachment: {error}")),
                Step::Know { .. } | Step::Remove { .. } | Step::Mark { .. } | Step::RemoveDir { .. } => Ok(()),
            };
            if let Err(why) = done {
                return refuse(self, why);
            }
        }
        if let Some(acp) = self.acp(id) {
            acp.store_mut().take_id();
        }
        self.known(id, &store).files.insert(attached, bytes);
        self.uploads.begin(
            client,
            upload,
            Upload {
                session: id,
                id: attached,
                name,
                kind,
                bytes,
            },
        );
        if acks {
            self.uploads.acknowledge(client, upload);
        }
        self.send_client(client, ToClient::Ok(client::Request { req }));
    }

    /// `AGENT_UPLOAD_CHUNK` from `client`: taken into its upload
    /// ([`Core::take_piece`]), then, when the upload's begin asked,
    /// answered with how much of it has arrived (OpenSpec change
    /// `remotes-pace-transfers`, decision 1), whatever became of it.
    pub(super) fn client_agent_upload_chunk(&mut self, client: Token, chunk: client::AgentUploadChunk) {
        let client::AgentUploadChunk { session, upload, data } = chunk;
        let arrived = self.uploads.arrived(client, upload, data.len());
        self.take_piece(client, session, upload, &data);
        if let Some(got) = arrived {
            self.send_client(client, ToClient::AgentUploadGot(client::AgentUploadGot { session, upload, got }));
        }
    }

    /// A piece of `client`'s upload: appended to its upload's file as
    /// it arrives; one that fails the upload (past its length, not its
    /// type, not text, or unwritable) removes the file at once, and its end
    /// says why. A piece for no upload is dropped, with a line in the log.
    fn take_piece(&mut self, client: Token, id: SessionId, upload: u64, data: &[u8]) {
        let failed = match self.uploads.piece(client, id, upload, data) {
            Piece::Append { id: attached } => {
                let written = self
                    .kept_file(id, attached)
                    .ok_or_else(|| "the session keeps no store".to_owned())
                    .and_then(|file| store::append(Path::new(&file), data).map_err(|error| error.to_string()));
                match written {
                    Ok(()) => return,
                    Err(why) => self.uploads.fail(client, why),
                }
            }
            Piece::Failed { id: attached } => Some(attached),
            Piece::Dropped { known: true } => return,
            Piece::Dropped { known: false } => {
                return log!("session {id}: dropped a piece of upload {upload}, which isn't being sent");
            }
        };
        if let Some(attached) = failed {
            self.remove_kept(id, attached);
        }
    }

    /// `AGENT_UPLOAD_END` from `client`: the complete upload sealed
    /// read-only and held until a prompt takes it, answered `OK`; or the
    /// `ERROR` saying why not (incomplete, the wrong type, not text, or
    /// already ended), with its file removed.
    pub(super) fn client_agent_upload_end(&mut self, client: Token, end: client::AgentUploadEnd) {
        let client::AgentUploadEnd { req, session: id, upload } = end;
        if self.attached_session(client, id, Some(req)).is_none() {
            return;
        }
        let refuse = |core: &mut Self, why: String| {
            core.send_client(client, error(Some(req), Some(id), format!("session {id}: {why}")));
        };
        match self.uploads.end(client, id, upload) {
            Ok(attached) => {
                let sealed = self
                    .kept_file(id, attached)
                    .ok_or_else(|| "the session keeps no store".to_owned())
                    .and_then(|file| store::seal(Path::new(&file)).map_err(|error| error.to_string()));
                if let Err(why) = sealed {
                    let _ = self.uploads.take(client, id, &[upload]);
                    self.remove_kept(id, attached);
                    return refuse(self, format!("upload {upload} can't be kept: {why}"));
                }
                self.send_client(client, ToClient::Ok(client::Request { req }));
            }
            Err((attached, refusal)) => {
                if let Some(attached) = attached {
                    self.remove_kept(id, attached);
                }
                refuse(self, refusal.to_string());
            }
        }
    }

    /// What is known of session `id`'s stores, `store` being its
    /// attachments': a new session's from here on.
    fn known(&mut self, id: SessionId, store: &Store) -> &mut Kept {
        let sent = if self.kept.contains_key(&id) { None } else { self.sent_store_known(id, false) };
        self.kept.entry(id).or_insert_with(|| Kept { store: store.clone(), files: BTreeMap::new(), sent })
    }

    /// The file session `id`'s store keeps `attached` in.
    fn kept_file(&self, id: SessionId, attached: AttachmentId) -> Option<String> {
        self.kept.get(&id)?.store.file(attached)
    }

    /// Removes `attached` from session `id`'s store at once: an upload
    /// that failed, which nothing will reference.
    fn remove_kept(&mut self, id: SessionId, attached: AttachmentId) {
        let Some(kept) = self.kept.get_mut(&id) else {
            return;
        };
        if let Some(file) = kept.store.file(attached)
            && let Err(error) = store::remove(Path::new(&file))
        {
            log!("session {id}: can't remove its attachment {}: {error}", attached.0);
        }
        kept.files.remove(&attached);
    }

    /// `AGENT_PROMPT` from `client`: its uploads taken (all or none) and
    /// their texts read, then stepped as any command; the store then drops
    /// what nothing references, a refused prompt's uploads included.
    pub(super) fn client_agent_prompt(&mut self, client: Token, prompt: client::AgentPrompt) {
        let client::AgentPrompt {
            req,
            session: id,
            text,
            attachments,
        } = prompt;
        let command = |attachments| AgentCommand {
            req: Some(req),
            session: id,
            command: Command::Prompt { text, attachments },
        };
        if attachments.is_empty() {
            return self.client_agent_command(client, command(Vec::new()));
        }
        if self.attached_session(client, id, Some(req)).is_none() {
            return;
        }
        if attachments.len() > MAX_ATTACHMENTS {
            let refused = Refused::TooManyAttachments {
                count: attachments.len(),
            };
            return self.send_client(client, error(Some(req), Some(id), format!("session {id}: {refused}")));
        }
        let uploads: Vec<u64> = attachments
            .iter()
            .filter_map(|attachment| match attachment {
                PromptAttachment::Upload { upload, .. } => Some(*upload),
                PromptAttachment::Link { .. } => None,
            })
            .collect();
        let mut taken = match self.uploads.take(client, id, &uploads) {
            Ok(taken) => taken.into_iter(),
            Err(refusal) => {
                self.send_client(client, error(Some(req), Some(id), format!("session {id}: {refusal}")));
                return self.store_changed(id);
            }
        };
        let attachments: Vec<Attachment> = attachments
            .into_iter()
            .filter_map(|attachment| match attachment {
                PromptAttachment::Link { path, name, at } => Some(Attachment::Link { path, name, at }),
                PromptAttachment::Upload { at, .. } => taken
                    .next()
                    .map(|upload| upload.kind.attachment(upload.id, upload.name, upload.bytes).placed(at)),
            })
            .collect();
        self.read_kept(id, &attachments);
        self.client_agent_command(client, command(attachments));
        self.store_changed(id);
    }

    /// Reads the kept texts and images `attachments` name into session
    /// `id`'s [`AgentSession::texts`] and [`AgentSession::images`] (the
    /// images as base64, `agents-prompt-images` decision 5), just before
    /// the reducer builds a prompt's parts; one that can't be read stays
    /// out, and the prompt goes without it, with a notice.
    fn read_kept(&mut self, id: SessionId, attachments: &[Attachment]) {
        let Some(acp) = self.acp(id) else {
            return;
        };
        for attachment in attachments {
            let (attached, limit, image) = match attachment {
                Attachment::Link { .. } => continue,
                Attachment::Text { id, .. } => (*id, UPLOAD_LIMIT, false),
                Attachment::Image { id, .. } => (*id, IMAGE_LIMIT, true),
            };
            if acp.texts.contains_key(&attached) || acp.images.contains_key(&attached) {
                continue;
            }
            let Some(file) = acp.store().file(attached) else {
                continue;
            };
            match store::read(Path::new(&file), limit as u64) {
                Ok(bytes) if image => {
                    acp.images.insert(attached, base64::encode(&bytes));
                }
                Ok(bytes) => {
                    acp.texts.insert(attached, String::from_utf8_lossy(&bytes).into_owned());
                }
                Err(error) => log!("session {id}: can't read its attachment {}: {error}", attached.0),
            }
        }
    }

    /// What session `id` references changed: the attachments nothing
    /// references are removed, and the read texts and images kept are its
    /// slot's.
    pub(super) fn store_changed(&mut self, id: SessionId) {
        let referenced = self.referenced(id);
        let Some(acp) = self.acp(id) else {
            return;
        };
        let store = acp.store().clone();
        let slot: BTreeSet<AttachmentId> = acp.slot_texts().into_iter().collect();
        acp.texts.retain(|attached, _| slot.contains(attached));
        acp.images.retain(|attached, _| slot.contains(attached));
        let Some(kept) = self.kept.get(&id) else {
            return;
        };
        let state = StoreState {
            store: &store,
            private: Ok(()),
            kept: &kept.files,
            referenced: &referenced,
        };
        if let Ok(steps) = attachments::plan(state, StoreEvent::Changed, now_secs()) {
            self.run_steps(id, steps);
        }
    }

    /// Runs the removals, markers and knowledge `steps` say for session
    /// `id`'s store (an attach writes its own).
    fn run_steps(&mut self, id: SessionId, steps: Vec<Step>) {
        for step in steps {
            match step {
                Step::Know { id: attached, bytes } => {
                    if let Some(kept) = self.kept.get_mut(&id) {
                        kept.files.insert(attached, bytes);
                    }
                }
                Step::Remove { id: attached, file } => {
                    if let Err(error) = store::remove(Path::new(&file)) {
                        log!("session {id}: can't remove its attached text {}: {error}", attached.0);
                    }
                    if let Some(kept) = self.kept.get_mut(&id) {
                        kept.files.remove(&attached);
                    }
                }
                Step::Mark { file, text } => {
                    if let Err(error) = store::write_marker(Path::new(&file), &text) {
                        log!("session {id}: can't mark its attachments' keep time in {file}: {error}");
                    }
                }
                Step::RemoveDir { dir } => {
                    if let Err(error) = store::remove_dir(Path::new(&dir)) {
                        log!("session {id}: can't remove its attachments {dir}: {error}");
                    }
                }
                Step::MakeDirs { .. } | Step::Create { .. } => {}
            }
        }
    }

    /// `client`'s untaken uploads (of `session` alone, when given) go: it
    /// closed, was replaced or detached the session.
    pub(super) fn drop_uploads(&mut self, client: Token, session: Option<SessionId>) {
        let gone = self.uploads.drop_client(client, session);
        let sessions: BTreeSet<SessionId> = gone.iter().map(|upload| upload.session).collect();
        for id in sessions {
            self.store_changed(id);
        }
    }

    /// `AGENT_READ_ATTACHMENT` from `client`: one piece, from `offset`, of
    /// an attachment the session's log or slot names, as `ATTACHMENT`
    /// (`agents-prompt-images`, decision 3); or the `ERROR` saying why not.
    /// It is at most as long as the client asked for (OpenSpec change
    /// `remotes-pace-transfers`). A client may ask for several before one
    /// arrives, within its own window; each is answered as it is read, so
    /// they come in the order asked, and the client's queue marks stop the
    /// reading of a client that doesn't take its answers (`process R9`).
    pub(super) fn client_agent_read_attachment(&mut self, client: Token, read: client::AgentReadAttachment) {
        let most = read.most();
        let client::AgentReadAttachment {
            req,
            session: id,
            store,
            id: number,
            offset,
            length: _,
            within,
        } = read;
        if self.attached_session(client, id, Some(req)).is_none() {
            return;
        }
        match (store, within) {
            // The decoder refuses the two together.
            (client::KeptStore::Attachments, _) => {}
            (client::KeptStore::Sent, None) => return self.read_sent(client, req, id, number, offset, most),
            // A small picture is answered once it is made (OpenSpec change
            // `agents-small-thumbnails`).
            (client::KeptStore::Sent, Some(edge)) => return self.read_small(client, req, id, number, offset, most, edge),
        }
        let attached = AttachmentId(number);
        let file = self
            .acp(id)
            .filter(|acp| acp.referenced().contains(&attached))
            .and_then(|acp| acp.store().file(attached));
        let Some(file) = file else {
            let message = format!("session {id}: the session keeps no attachment {number}");
            return self.send_client(client, error(Some(req), Some(id), message));
        };
        match store::read_range(Path::new(&file), offset, most) {
            Ok((data, total)) => {
                let answer = AttachmentPiece {
                    req,
                    session: id,
                    id: number,
                    offset,
                    total,
                    data,
                };
                self.send_client(client, ToClient::Attachment(answer));
            }
            Err(failure) => {
                log!("session {id}: can't read its attachment {number}: {failure}");
                let message = format!("session {id}: attachment {number} is no longer kept");
                self.send_client(client, error(Some(req), Some(id), message));
            }
        }
    }

    /// The same of the copy `number` of a file that session `id`'s agent
    /// sent (`agents-sent-files`, decision 5). The number is all that the
    /// client gives, and only one that an entry of this session's log names
    /// is read, in this session's own store. What is there now may be
    /// anything, since the agent runs as the same user.
    fn read_sent(&mut self, client: Token, req: RequestId, id: SessionId, number: u64, offset: u64, most: u64) {
        let copy = SentId(number);
        let file = self.acp(id).filter(|acp| acp.sent_named().contains(&copy)).and_then(|acp| acp.sent_file(copy));
        let read = file.map(|file| store::read_range(Path::new(&file), offset, most));
        match read {
            Some(Ok((data, total))) if total <= MAX_SENT_BYTES => {
                let answer = AttachmentPiece { req, session: id, id: number, offset, total, data };
                self.send_client(client, ToClient::Attachment(answer));
            }
            Some(Ok(_) | Err(_)) | None => {
                let message = format!("session {id}: sent file {number} is no longer kept");
                self.send_client(client, error(Some(req), Some(id), message));
            }
        }
    }

    /// Agent session `id` was adopted: its store is known again from what
    /// its directory lists (removing what nothing references), and its
    /// queued prompt's texts are read.
    pub(super) fn store_adopted(&mut self, id: SessionId) {
        let referenced = self.referenced(id);
        let Some(acp) = self.acp(id) else {
            return;
        };
        let store = acp.store().clone();
        let slot = acp.slot_attachments().to_vec();
        let listing = match store.dir() {
            Some(dir) => store::list(Path::new(&dir)).unwrap_or_else(|error| {
                log!("session {id}: can't list its attachments {dir}: {error}");
                Vec::new()
            }),
            None => Vec::new(),
        };
        let sent = self.sent_store_known(id, true);
        self.kept.insert(id, Kept { store: store.clone(), files: BTreeMap::new(), sent });
        let state = StoreState {
            store: &store,
            private: Ok(()),
            kept: &BTreeMap::new(),
            referenced: &referenced,
        };
        if let Ok(steps) = attachments::plan(state, StoreEvent::Adopted { listing: &listing }, now_secs()) {
            self.run_steps(id, steps);
        }
        self.read_kept(id, &slot);
    }

    /// Each turn: an agent session the store doesn't know yet (a new
    /// spawn) is known, and its attachments directory swept; one whose
    /// record is gone ends (its marker, or its store removed with 0 days),
    /// and its directory is swept. The default directory is swept once,
    /// when clients are first accepted.
    pub(super) fn reconcile_stores(&mut self) {
        let fresh: Vec<(SessionId, Store)> = self
            .sessions
            .iter_mut()
            .filter(|(id, _)| !self.kept.contains_key(id))
            .filter_map(|(id, session)| Some((*id, session.agent()?.running()?.store().clone())))
            .collect();
        for (id, store) in fresh {
            self.known(id, &store);
            self.sweep(SweepAt::Session { root: &store.root });
        }
        let gone: Vec<SessionId> = self
            .kept
            .keys()
            .filter(|id| !self.sessions.contains_key(id))
            .copied()
            .collect();
        for id in gone {
            let Some(kept) = self.kept.remove(&id) else {
                continue;
            };
            self.uploads.drop_session(id);
            if let Some(sent) = &kept.sent {
                self.sent_files.over(sent);
            }
            let state = StoreState {
                store: &kept.store,
                private: Ok(()),
                kept: &kept.files,
                referenced: &BTreeSet::new(),
            };
            if let Ok(steps) = attachments::plan(state, StoreEvent::Ended, now_secs()) {
                self.run_steps(id, steps);
            }
            self.sweep(SweepAt::Session { root: &kept.store.root });
        }
        self.remove_over_stores();
        if !self.swept && self.lifecycle.accepting() {
            self.swept = true;
            let home = store::agent_home(&BTreeMap::new());
            let cache = attachments::cache_dir(|name| std::env::var(name).ok(), home.as_deref(), store::WINDOWS);
            let default = cache.map(|cache| join(&cache, attachments::ATTACHMENTS, store::WINDOWS));
            self.sweep(SweepAt::CoreStart { default: default.as_deref() });
        }
    }

    /// Removes the store directories in the attachments directory a sweep
    /// `at` lists whose time has passed, never a live session's
    /// ([`attachments::sweep`]). A store of sent files is removed off the
    /// loop.
    fn sweep(&mut self, at: SweepAt<'_>) {
        let Some(root) = attachments::sweep_root(at).filter(|root| absolute(root, store::WINDOWS)) else {
            return;
        };
        let Ok(listing) = store::list(Path::new(root)) else {
            return;
        };
        let live: BTreeSet<String> = self.kept.values().filter_map(|kept| kept.store.dir()).collect();
        let found: Vec<Found> = listing
            .iter()
            .filter(|listed| listed.dir && attachments::is_store_name(&listed.name))
            // What is in a live session's isn't looked at.
            .filter(|listed| !self.sent_files.has_store(&listed.name))
            .map(|listed| (listed, join(root, &listed.name, store::WINDOWS)))
            .filter(|(_, dir)| !live.contains(dir))
            .map(|(listed, dir)| {
                let marker = store::read(Path::new(&join(&dir, attachments::MARKER, store::WINDOWS)), MARKER_LIMIT)
                    .ok()
                    .and_then(|bytes| attachments::parse_marker(&String::from_utf8_lossy(&bytes)));
                let found = Found { dir, marker, newest: listed.modified };
                // Each sent file that comes or goes changes its directory's
                // own time, and there may be many.
                if found.is_sent() {
                    return found;
                }
                let inside = store::list(Path::new(&found.dir)).unwrap_or_default();
                let newest = inside.iter().filter_map(|file| file.modified).chain(listed.modified).max();
                Found { newest, ..found }
            })
            .collect();
        let own = self.knows_its_sessions().then(|| self.sent_files.owner().to_owned());
        for step in attachments::sweep(&found, &live, own.as_deref(), now_secs()) {
            if let Step::RemoveDir { dir } = step {
                if found.iter().any(|found| found.dir == dir && found.is_sent()) {
                    log!("removing the sent files {dir}: no session has them");
                    self.give_chore(Chore::End { store: None, dir: dir.into() });
                    continue;
                }
                match store::remove_dir(Path::new(&dir)) {
                    Ok(()) => log!("removed the attachments {dir}: their keep time passed"),
                    Err(error) => log!("can't remove the attachments {dir}: {error}"),
                }
            }
        }
    }
}
