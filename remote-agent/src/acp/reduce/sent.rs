//! Files the agent sent with Brindle's own tool (OpenSpec change
//! `agents-mcp-server`, design decisions 5, 9 and 10), once the core looked
//! at them: the entry they make, the conversation it goes to, and the
//! answer the tool gets.
//!
//! The files were looked at outside a step, which takes time, so what was
//! true when the call came may not be now: the conversation may be cleared,
//! the agent gone, or the call answered already. All of it is judged here,
//! in the step that would add the entry, and the answer is kept in that
//! step too, so a core that restarts after its checkpoint answers the same
//! call as this one did.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::BTreeSet;

use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
use brindle_transcript::{
    Entry, EntryId, Event, SentFile, SentFiles, SentId, StoreName, Thread, Transcript, sent_caption,
};

use super::{AgentSession, Moment, Step, attach};

/// A call of the tool whose files were looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentCall<'a> {
    pub token: &'a ToolToken,
    /// The tool process's own number for it.
    pub call: u64,
    /// As the agent gave it.
    pub caption: Option<&'a str>,
    /// Each file, and what the agent is told of it, in its order.
    pub files: Vec<(SentFile, FileAnswer)>,
}

/// What a call of the tool gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolAnswer {
    /// What became of each file.
    Told(Vec<FileAnswer>),
    /// The start it is of is over, so nothing was added.
    Over,
}

/// The files of a replayed call that the log shows as still to be looked
/// at, after a core restart too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToLookAt {
    pub thread: Thread,
    pub entry: EntryId,
    /// The paths the agent gave.
    pub paths: Vec<String>,
}

/// The files of an entry that was still to be looked at, as they were found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryLooked {
    pub thread: Thread,
    pub entry: EntryId,
    pub files: Vec<SentFile>,
}

/// The store of the files the agent sent (OpenSpec change
/// `agents-sent-files`, decision 2): a directory beside the attachment
/// store's, for the session's life. The agent is told of that one and never
/// of this, whose files its own rules may deny it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentStore {
    pub name: StoreName,
    /// The next copy's number, never used again in the session.
    pub next: u64,
}

impl SentStore {
    /// A new session's.
    pub fn new(name: StoreName) -> Self {
        Self { name, next: 1 }
    }

    /// Takes the numbers of a send of `files` files: the first of them. A
    /// later send's are higher, so the numbers say which send is older.
    pub fn take(&mut self, files: usize) -> SentId {
        let first = SentId(self.next.max(1));
        self.next = first.0.saturating_add(files as u64);
        first
    }
}

impl AgentSession {
    /// Where the copies of the files its agent sent are kept, once it has a
    /// place for them.
    pub fn sent_store(&self) -> Option<&SentStore> {
        self.sent_store.as_ref()
    }

    /// The same, for the core's shell to set when it has none, and to take
    /// numbers from.
    pub fn sent_store_mut(&mut self) -> &mut Option<SentStore> {
        &mut self.sent_store
    }

    /// The file that keeps copy `id`; none without an absolute directory.
    pub fn sent_file(&self, id: SentId) -> Option<String> {
        let store = &self.store;
        let dir = attach::join(&store.root, self.sent_store.as_ref()?.name.as_str(), store.windows);
        attach::absolute(&store.root, store.windows).then(|| attach::join(&dir, &id.to_string(), store.windows))
    }

    /// Every copy that an entry of the session's conversations names: what
    /// its store keeps, and all that a client may read of it.
    pub fn sent_named(&self) -> BTreeSet<SentId> {
        self.sent_kept().map(|(id, _)| id).collect()
    }

    /// The file that copy `id` is of, when an entry names it.
    pub fn sent_copy(&self, id: SentId) -> Option<&SentFile> {
        self.sent_kept().find(|(named, _)| *named == id).map(|(_, file)| file)
    }

    fn sent_kept(&self) -> impl Iterator<Item = (SentId, &SentFile)> {
        let own = self.sent_store.as_ref().map(|store| &store.name);
        self.logs()
            .flat_map(|(_, log)| log.entries())
            .filter_map(|(_, entry)| match entry {
                Entry::Sent { files: SentFiles::Looked { files }, .. } => Some(files),
                Entry::Sent { files: SentFiles::Looking { .. }, .. }
                | Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_)
                | Entry::Subagent { .. }
                | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => None,
            })
            .flatten()
            .filter_map(move |file| file.kept().filter(|(store, _)| Some(*store) == own).map(|(_, id)| (id, file)))
    }

    /// The main conversation's log and each subagent's.
    fn logs(&self) -> impl Iterator<Item = (Thread, &Transcript)> {
        std::iter::once((Thread::Main, &self.transcript))
            .chain(self.children.all().map(|held| (Thread::Child(held.thread), &held.log.transcript)))
    }

    /// Every entry of the session's conversations whose files are still to
    /// be looked at: what a core that adopted it starts again.
    pub fn to_look_at(&self) -> Vec<ToLookAt> {
        self.logs().flat_map(|(thread, log)| {
            log.entries().filter_map(move |(entry, held)| match held {
                Entry::Sent { files: SentFiles::Looking { files }, .. } => {
                    Some(ToLookAt { thread, entry, paths: files.iter().map(|file| file.path.clone()).collect() })
                }
                Entry::Sent { files: SentFiles::Looked { .. }, .. }
                | Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_)
                | Entry::Subagent { .. }
                | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => None,
            })
        })
        .collect()
    }

    /// Adds what a replayed call of `paths` adds to `thread`'s log, for
    /// tests: an entry whose files are still to be looked at, and what the
    /// step that adds it does.
    #[cfg(test)]
    pub fn replay_sent_for_test(&mut self, thread: Thread, paths: &[&str]) -> (EntryId, super::Output) {
        let files = paths.iter().map(|path| brindle_transcript::SentPath::new(path)).collect();
        let mut step = Step {
            asking: super::asks::waiting(&self.rpc),
            s: self,
            out: super::Output::default(),
            fault: None,
            now: std::time::Instant::now(),
            event_limit: brindle_transcript::MAX_EVENT,
            repeats: false,
            doubled: false,
        };
        let entry = step.add_in(thread, Entry::Sent { caption: None, files: SentFiles::Looking { files } });
        (entry, step.finish())
    }
}

impl Step<'_> {
    /// Call `sent`'s files were looked at: one entry in the conversation
    /// that sent them when any of them can be shown, none otherwise, and
    /// the answer, kept with the start's last calls. A call of a start that
    /// is over adds nothing, and one answered before is answered the same.
    pub(super) fn files_sent(&mut self, sent: SentCall<'_>) {
        let SentCall { token, call, caption, files } = sent;
        let Some(start) = self.s.tools.now_of(token) else {
            self.out.tool = Some(ToolAnswer::Over);
            return;
        };
        if let Some(told) = start.calls().told(call) {
            self.out.tool = Some(ToolAnswer::Told(told.to_vec()));
            return;
        }
        let server = start.server.clone();
        let (files, told): (Vec<SentFile>, Vec<FileAnswer>) = files.into_iter().unzip();
        start.calls.keep(call, told.clone());
        if files.iter().any(SentFile::is_there) {
            let thread = self.sender(&server);
            let caption = caption.and_then(sent_caption);
            self.add_in(thread, Entry::Sent { caption, files: SentFiles::Looked { files } });
        }
        self.out.tool = Some(ToolAnswer::Told(told));
        self.mark(Moment::Tools);
    }

    /// The files of an entry shown as still to be looked at were: they are
    /// completed in place, or nothing happens when the entry is gone, cut,
    /// or completed meanwhile.
    pub(super) fn files_looked_at(&mut self, looked: EntryLooked) {
        let EntryLooked { thread, entry, files } = looked;
        let waits = match self.entry_in(thread, entry) {
            Some(Entry::Sent { files: SentFiles::Looking { files: held }, .. }) => {
                held.len() == files.len()
                    && held.iter().zip(&files).all(|(held, file)| held.name == file.name && held.path == file.path)
            }
            Some(_) | None => false,
        };
        if waits {
            self.emit_in(thread, Event::SentLooked { id: entry, files });
            self.mark(Moment::Tools);
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{MAX_SENT_CAPTION, NotShown, Original, SentCopy, SentPath, SentState, ThreadId};

    use super::super::harness::*;
    use super::super::tools_server::{ToolServer, ToolSupply};
    use super::super::*;
    use super::*;

    const SERVER: &str = "brindle-3f9c2a1b";

    fn token(n: u8) -> ToolToken {
        ToolToken::new([n; 16])
    }

    fn supply(n: u8) -> ToolSupply {
        ToolSupply {
            server: ToolServer { name: SERVER.into(), command: "/opt/brindle-remote".into(), endpoint: "/run/core".into() },
            token: token(n),
        }
    }

    /// Ready in `s1` with the tools on, its start named by token 1.
    fn ready() -> Agent {
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        agent.s.tool_supply = Some(supply(1));
        agent.spawned();
        agent.feed(&initialized_as(CLAUDE, 1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    fn there(path: &str) -> (SentFile, FileAnswer) {
        let original = Original { path: Some(path.into()), bytes: 9, modified: None };
        (SentFile::new(SentPath::new(path), SentState::There { original, copy: Default::default() }), FileAnswer::Shown)
    }

    fn gone(path: &str) -> (SentFile, FileAnswer) {
        (SentFile::new(SentPath::new(path), SentState::NotShown { why: NotShown::Missing }), FileAnswer::NotFound)
    }

    fn send(agent: &mut Agent, n: u8, call: u64, files: Vec<(SentFile, FileAnswer)>) -> Output {
        agent.step(Input::ToolSent(SentCall { token: &token(n), call, caption: Some("Done"), files }))
    }

    /// The names of the files in each sent-files entry of `log`.
    fn sent_in(log: &Transcript) -> Vec<Vec<String>> {
        log.entries()
            .filter_map(|(_, entry)| match entry {
                Entry::Sent { files: SentFiles::Looked { files }, .. } => {
                    Some(files.iter().map(|file| file.name.clone()).collect())
                }
                _ => None,
            })
            .collect()
    }

    fn sent_by(agent: &Agent, thread: Thread) -> Vec<Vec<String>> {
        match thread {
            Thread::Main => sent_in(agent.s.transcript()),
            Thread::Child(child) => agent.s.thread_log(child).map(sent_in).unwrap_or_default(),
        }
    }

    /// A `tool_call` of `tool` on `server` in ACP session `session`, as
    /// AIR's record names it.
    fn mcp_call(session: &str, call: &str, server: &str, tool: &str, status: &str) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {
            "sessionUpdate": "tool_call", "toolCallId": call, "title": "send_files", "status": status,
            "_meta": {"jetbrains": {"air": {"version": 1, "mcp": {"server": server, "tool": tool}}}}}}})
        .to_string()
    }

    fn spawn_child(agent: &mut Agent, session: &str) -> ThreadId {
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": session,
            "name": session, "task": "look", "prompt": "look"})));
        agent.s.transcript().children().last().expect("a subagent").thread
    }

    #[test]
    fn a_calls_files_make_one_entry_with_its_caption_and_its_answer() {
        let mut agent = ready();
        agent.turn("chart it");
        agent.feed(&said("Here:"));
        let out = send(&mut agent, 1, 7, vec![there("/p/a.png"), gone("/p/b.png")]);
        assert_eq!(out.tool, Some(ToolAnswer::Told(vec![FileAnswer::Shown, FileAnswer::NotFound])));
        assert_eq!(out.checkpoint, Some(Moment::Tools), "kept before it is answered");
        let (_, Entry::Sent { caption, files }) = agent.last_entry() else {
            panic!("no entry");
        };
        assert_eq!((caption.as_deref(), files.len()), (Some("Done"), 2));
        // What the agent says next is a message of its own, after it.
        agent.feed(&said("Done."));
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "agent", "sent", "agent"]);
        // The same file sent again is sent twice.
        send(&mut agent, 1, 8, vec![there("/p/a.png")]);
        assert_eq!(sent_by(&agent, Thread::Main).len(), 2);
    }

    #[test]
    fn a_call_with_nothing_to_show_adds_nothing_and_is_answered() {
        let mut agent = ready();
        let before = agent.entries();
        let out = send(&mut agent, 1, 7, vec![gone("/p/a.png"), gone("/p/b.png")]);
        assert_eq!(out.tool, Some(ToolAnswer::Told(vec![FileAnswer::NotFound; 2])));
        assert!(out.events.is_empty());
        assert_eq!(agent.entries(), before);
    }

    fn store() -> SentStore {
        SentStore::new(StoreName::new("20261223-00ab34cd56ef7890").unwrap())
    }

    /// `path` there, its copy in `store` under the next number.
    fn kept(store: &mut SentStore, path: &str) -> (SentFile, FileAnswer) {
        let original = Original { path: None, bytes: 9, modified: None };
        let copy = SentCopy::Kept { store: store.name.clone(), id: store.take(1), picture: None };
        (SentFile::new(SentPath::new(path), SentState::There { original, copy }), FileAnswer::Shown)
    }

    fn named(agent: &Agent) -> Vec<u64> {
        agent.s.sent_named().into_iter().map(|id| id.0).collect()
    }

    /// `agents-sent-files`, decisions 2 and 5: what the entries of a
    /// session name is what it keeps, and all that is read of it: in either
    /// log, across an adoption, and in its own store alone. A clear drops it
    /// all and keeps the store and its numbers.
    #[test]
    fn a_sessions_entries_name_the_copies_it_keeps() {
        let mut agent = ready();
        assert_eq!((named(&agent), agent.s.sent_file(SentId(1))), (vec![], None));
        let mut store = store();
        assert_eq!((store.take(3), store.take(1), store.next), (SentId(1), SentId(4), 5));
        agent.s.store.root = "/c/attachments".into();
        agent.turn("go");
        let child = spawn_child(&mut agent, "c1");
        send(&mut agent, 1, 1, vec![kept(&mut store, "/p/a.png"), there("/p/b.png"), kept(&mut store, "/p/c.png")]);
        agent.feed(&mcp_call("c1", "t1", SERVER, TOOL, "in_progress"));
        send(&mut agent, 1, 2, vec![kept(&mut store, "/p/d.png")]);
        assert_eq!(sent_by(&agent, Thread::Child(child)), [["d.png"]]);
        // Another store's, as a log that was copied here might name.
        let mut other = SentStore::new(StoreName::new("20261222-00ab34cd56ef7890").unwrap());
        send(&mut agent, 1, 3, vec![kept(&mut other, "/p/e.png")]);
        // The state says a number that is in use: it isn't used again.
        agent.s.sent_store = Some(SentStore { next: 6, ..store.clone() });
        assert_eq!(named(&agent), [5, 6, 7]);
        agent.s = agent.round_trip();
        assert_eq!((named(&agent), agent.s.sent_store()), (vec![5, 6, 7], Some(&store)));
        assert_eq!(agent.s.sent_file(SentId(5)).as_deref(), Some("/c/attachments/20261223-00ab34cd56ef7890/5"));
        for relative in ["", "att"] {
            agent.s.store.root = relative.into();
            assert_eq!(agent.s.sent_file(SentId(5)), None, "{relative:?}");
        }

        agent.s.tool_supply = Some(supply(2));
        agent.cmd(Command::Clear);
        let id = agent.last("session/cancel")["id"].as_u64();
        assert_eq!(id, None, "its turn is cancelled first");
        let prompt = agent.last("session/prompt")["id"].as_u64().expect("an id");
        agent.feed(&result(prompt, json!({"stopReason": "cancelled"})));
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!((named(&agent), agent.s.sent_store()), (vec![], Some(&store)));
    }

    /// `agents-sent-files`, decision 2: the agent is told where its prompts'
    /// attachments are, and never of the store of what it sent.
    #[test]
    fn no_request_names_the_store_of_sent_files() {
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        agent.s.tool_supply = Some(supply(1));
        agent.s.store = super::super::Store {
            root: "/c/attachments".into(),
            name: "20261223-0000000000000001".into(),
            next: 1,
            keep_days: 14,
            home: None,
            windows: false,
        };
        let mut store = store();
        agent.s.sent_store = Some(store.clone());
        agent.spawned();
        let takes = json!({"loadSession": true, "sessionCapabilities": {"additionalDirectories": {}, "resume": {}}});
        agent.feed(&initialized_as(CLAUDE, 1, takes));
        assert_eq!(
            agent.last("session/new")["params"]["additionalDirectories"],
            json!(["/c/attachments/20261223-0000000000000001"])
        );
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        send(&mut agent, 1, 1, vec![kept(&mut store, "/p/a.png")]);
        agent.turn("and now?");
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "and now?");
        for message in &agent.sent {
            assert!(!message.to_string().contains(store.name.as_str()), "{message}");
        }
    }

    /// Decision 5: the tool process sends a call again when its answer was
    /// lost. It gets the first answer, whatever is there now.
    #[test]
    fn a_call_sent_again_is_answered_as_before_and_adds_nothing() {
        let mut agent = ready();
        send(&mut agent, 1, 7, vec![there("/p/a.png")]);
        // A new core, from the checkpoint the first answer waited for.
        agent.s = agent.round_trip();
        let out = send(&mut agent, 1, 7, vec![gone("/p/a.png")]);
        assert_eq!(out.tool, Some(ToolAnswer::Told(vec![FileAnswer::Shown])));
        assert!(out.events.is_empty());
        assert_eq!(sent_by(&agent, Thread::Main).len(), 1);
    }

    #[test]
    fn a_caption_is_made_safe_and_one_of_spaces_is_none() {
        let mut agent = ready();
        let token = token(1);
        let mut caption = |call: u64, text: &str| {
            let files = vec![there("/p/a.png")];
            agent.step(Input::ToolSent(SentCall { token: &token, call, caption: Some(text), files }));
            match agent.last_entry() {
                (_, Entry::Sent { caption, .. }) => caption,
                (_, entry) => panic!("{entry:?}"),
            }
        };
        assert_eq!(caption(1, "a\u{1b}[31m\u{202e}b").as_deref(), Some("a\u{fffd}[31m\u{fffd}b"));
        assert_eq!(caption(2, " \n "), None);
        assert_eq!(caption(3, &"x".repeat(2 * MAX_SENT_CAPTION)).map(|text| text.len()), Some(MAX_SENT_CAPTION));
    }

    /// Decision 4: a clear while the files are looked at, a restart, and
    /// tokens that name nothing here.
    #[test]
    fn a_start_that_is_over_adds_nothing_and_says_so() {
        let mut agent = ready();
        agent.s.tool_supply = Some(supply(2));
        agent.cmd(Command::Clear);
        // Its new conversation isn't open, so it takes nothing yet.
        assert_eq!(send(&mut agent, 2, 1, vec![there("/p/a.png")]).tool, Some(ToolAnswer::Over));
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        for old in [1, 3] {
            let out = send(&mut agent, old, 1, vec![there("/p/a.png")]);
            assert_eq!(out.tool, Some(ToolAnswer::Over), "token {old}");
            assert!(out.events.is_empty() && out.checkpoint.is_none());
        }
        assert_eq!(sent_by(&agent, Thread::Main), Vec::<Vec<String>>::new());
        assert!(matches!(send(&mut agent, 2, 1, vec![there("/p/a.png")]).tool, Some(ToolAnswer::Told(_))));

        let mut ended = ready();
        ended.exit();
        assert_eq!(send(&mut ended, 1, 1, vec![there("/p/a.png")]).tool, Some(ToolAnswer::Over));
        let mut off = Agent::ready();
        assert_eq!(send(&mut off, 1, 1, vec![there("/p/a.png")]).tool, Some(ToolAnswer::Over));
    }

    /// Spec "From a subagent": decided by the running calls when the look
    /// ends.
    #[test]
    fn a_subagents_call_puts_its_files_in_its_own_conversation() {
        let mut agent = ready();
        agent.turn("go");
        let one = spawn_child(&mut agent, "c1");
        let two = spawn_child(&mut agent, "c2");
        agent.feed(&mcp_call("c1", "t1", SERVER, TOOL, "in_progress"));
        send(&mut agent, 1, 1, vec![there("/p/one.png")]);
        assert_eq!(sent_by(&agent, Thread::Child(one)), [["one.png"]]);
        assert!(sent_by(&agent, Thread::Child(two)).is_empty() && sent_by(&agent, Thread::Main).is_empty());

        // Two conversations with a running call: the main one.
        agent.feed(&mcp_call("c2", "t2", SERVER, TOOL, "pending"));
        send(&mut agent, 1, 2, vec![there("/p/two.png")]);
        assert_eq!(sent_by(&agent, Thread::Main), [["two.png"]]);
        // The first one's ended, so the second's is alone.
        agent.feed(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "c1", "update": {
            "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"}}}).to_string());
        send(&mut agent, 1, 3, vec![there("/p/three.png")]);
        assert_eq!(sent_by(&agent, Thread::Child(two)), [["three.png"]]);
        // And with the main conversation calling too, it is the main one's.
        agent.feed(&mcp_call("s1", "t3", SERVER, TOOL, "in_progress"));
        send(&mut agent, 1, 4, vec![there("/p/four.png")]);
        assert_eq!(sent_by(&agent, Thread::Main), [["two.png"], ["four.png"]]);
    }

    /// Never guessed: a title that imitates the tool, another server's tool
    /// of the same name, a subagent that ended with its call open.
    #[test]
    fn only_a_running_call_named_as_the_tool_takes_the_files() {
        let sent_to_main = |lines: &[String]| {
            let mut agent = ready();
            agent.turn("go");
            let child = spawn_child(&mut agent, "c1");
            for line in lines {
                agent.feed(line);
            }
            send(&mut agent, 1, 1, vec![there("/p/a.png")]);
            assert_eq!(sent_by(&agent, Thread::Main).len() + sent_by(&agent, Thread::Child(child)).len(), 1);
            sent_by(&agent, Thread::Main).len() == 1
        };
        let titled = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "c1", "update": {
            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": format!("{SERVER}: {TOOL}"), "status": "in_progress"}}});
        assert!(sent_to_main(&[titled.to_string()]));
        assert!(sent_to_main(&[mcp_call("c1", "t1", "brindle-00000000", TOOL, "in_progress")]));
        assert!(sent_to_main(&[mcp_call("c1", "t1", SERVER, "send_file", "in_progress")]));
        assert!(sent_to_main(&[mcp_call("c1", "t1", SERVER, TOOL, "completed")]));
        let ended = update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "c1", "state": "completed"}));
        assert!(sent_to_main(&[mcp_call("c1", "t1", SERVER, TOOL, "in_progress"), ended]));
        assert!(!sent_to_main(&[mcp_call("c1", "t1", SERVER, TOOL, "in_progress")]));
    }

    /// Two sessions of one agent process: the token says whose the files
    /// are, whatever either has running.
    #[test]
    fn a_neighbours_token_puts_nothing_here() {
        let mut agent = ready();
        agent.turn("go");
        agent.feed(&mcp_call("s1", "t1", SERVER, TOOL, "in_progress"));
        assert_eq!(send(&mut agent, 9, 1, vec![there("/p/a.png")]).tool, Some(ToolAnswer::Over));
        assert_eq!(sent_by(&agent, Thread::Main), Vec::<Vec<String>>::new());
    }

    /// Decision 13: a rewind cuts what was sent after the message, and the
    /// start goes on.
    #[test]
    fn a_rewind_after_a_send_takes_its_entry_and_the_next_send_is_added() {
        // Two turns, with a point before the second, on a start of token 1.
        let mut agent = Agent::managing();
        agent.s.tools = super::super::Tools::On(super::super::tools_server::Starts {
            now: Some(super::super::tools_server::Start::new(token(1), SERVER.into())),
            ..Default::default()
        });
        send(&mut agent, 1, 1, vec![there("/p/a.png")]);
        assert_eq!(sent_by(&agent, Thread::Main), [["a.png"]]);
        let entry = agent.user_entry("two");
        agent.cmd(Command::Rewind { req: 7, entry });
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": true})));
        assert_eq!(sent_by(&agent, Thread::Main), Vec::<Vec<String>>::new());
        let again = send(&mut agent, 1, 2, vec![there("/p/b.png")]);
        assert_eq!(again.tool, Some(ToolAnswer::Told(vec![FileAnswer::Shown])));
        assert_eq!(sent_by(&agent, Thread::Main), [["b.png"]]);
        // The call the rewind cut is still answered as it was.
        assert_eq!(send(&mut agent, 1, 1, vec![]).tool, Some(ToolAnswer::Told(vec![FileAnswer::Shown])));
        assert_eq!(sent_by(&agent, Thread::Main), [["b.png"]]);
    }

    /// Task 3.6: files still to be looked at are asked for again by a core
    /// that adopts the session, and completed once, in either log.
    #[test]
    fn files_still_to_be_looked_at_are_found_again_after_an_adoption() {
        let mut agent = ready();
        agent.turn("go");
        let child = spawn_child(&mut agent, "c1");
        agent.s.replay_sent_for_test(Thread::Child(child), &["/p/child.png"]);
        let (main, _) = agent.s.replay_sent_for_test(Thread::Main, &["~/main.png"]);
        agent.client = agent.s.transcript.clone();
        agent.threads.insert(child, agent.s.thread_log(child).expect("its log").clone());
        let adopted = agent.round_trip();
        assert_eq!(adopted.to_look_at(), agent.s.to_look_at());
        agent.s = adopted;
        let work = agent.s.to_look_at();
        let paths: Vec<(Thread, &str)> = work.iter().map(|look| (look.thread, look.paths[0].as_str())).collect();
        assert_eq!(paths, [(Thread::Main, "~/main.png"), (Thread::Child(child), "/p/child.png")]);
        // One step completes them all, and one for another entry changes
        // nothing.
        let looked = |look: &ToLookAt| EntryLooked { thread: look.thread, entry: look.entry, files: vec![there(&look.paths[0]).0] };
        let mut done: Vec<EntryLooked> = work.iter().map(looked).collect();
        done.insert(1, EntryLooked { entry: EntryId(999), ..done[0].clone() });
        let out = agent.step(Input::ToolLooked(done.clone()));
        assert_eq!((out.checkpoint, out.events.len(), out.threads.len()), (Some(Moment::Tools), 1, 1));
        // A second answer changes nothing.
        let out = agent.step(Input::ToolLooked(done));
        assert!(out.events.is_empty() && out.threads.is_empty() && out.checkpoint.is_none());
        assert!(agent.s.to_look_at().is_empty());
        assert_eq!((sent_by(&agent, Thread::Main), main), (vec![vec!["main.png".to_owned()]], work[0].entry));
        assert_eq!(sent_by(&agent, Thread::Child(child)), [["child.png"]]);
    }

    /// The largest send in a subagent's short log is cut to fit it, as any
    /// entry is, and the session goes on.
    #[test]
    fn the_largest_send_fits_a_subagents_log() {
        let mut agent = ready();
        agent.turn("go");
        // Past the full logs, a subagent's is short.
        let threads: Vec<ThreadId> = (0..5).map(|n| spawn_child(&mut agent, &format!("c{n}"))).collect();
        agent.feed(&mcp_call("c4", "t1", SERVER, TOOL, "in_progress"));
        let long = |n: usize| there(&format!("/{}/{n}.png", "\"".repeat(4_000)));
        let out = send(&mut agent, 1, 1, (0..20).map(long).collect());
        assert!(matches!(out.tool, Some(ToolAnswer::Told(told)) if told.len() == 20));
        assert_eq!(sent_by(&agent, Thread::Child(threads[4]))[0].len(), 20);
    }
}
