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

use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
use brindle_transcript::{
    ChildState, Entry, EntryId, Event, SentFile, SentFiles, Thread, ToolHint, ToolStatus, sent_caption,
};

use super::tools_server::TOOL;
use super::{AgentSession, Moment, Step};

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

impl AgentSession {
    /// Every entry of the session's conversations whose files are still to
    /// be looked at: what a core that adopted it starts again.
    pub fn to_look_at(&self) -> Vec<ToLookAt> {
        let logs = std::iter::once((Thread::Main, &self.transcript))
            .chain(self.children.all().map(|held| (Thread::Child(held.thread), &held.log.transcript)));
        logs.flat_map(|(thread, log)| {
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
                | Entry::Compaction { .. } => None,
            })
        })
        .collect()
    }

    /// Adds what a replayed call of `paths` adds to `thread`'s log, for
    /// tests: an entry whose files are still to be looked at.
    #[cfg(test)]
    pub fn replay_sent_for_test(&mut self, thread: Thread, paths: &[&str]) -> EntryId {
        let files = paths.iter().map(|path| brindle_transcript::SentPath::new(path)).collect();
        let mut step = Step {
            asking: Vec::new(),
            s: self,
            out: super::Output::default(),
            fault: None,
            now: std::time::Instant::now(),
            event_limit: brindle_transcript::MAX_EVENT,
        };
        step.add_in(thread, Entry::Sent { caption: None, files: SentFiles::Looking { files } })
    }
}

/// Whether `entry` is a call of the tool on the server named `server` that
/// still runs, by the structured name the agent gave it: never its title,
/// which the agent wrote.
fn runs_tool(entry: &Entry, server: &str) -> bool {
    match entry {
        Entry::Tool { status, hint: Some(ToolHint::Mcp { server: own, tool }), .. } => match status {
            ToolStatus::Pending | ToolStatus::InProgress => own == server && tool == TOOL,
            ToolStatus::Completed | ToolStatus::Failed => false,
        },
        Entry::Tool { .. }
        | Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. }
        | Entry::Sent { .. } => false,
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

    /// The conversation a call of the tool is of (decision 9): the subagent
    /// whose log holds a running one, when no other conversation does, else
    /// the main one. Only the agent's own process counts: not a subagent
    /// that ended, nor a call an earlier process left open.
    fn sender(&self, server: &str) -> Thread {
        let calls = |thread: Thread| {
            self.log(thread).is_some_and(|log| {
                log.book.tools.values().any(|entry| log.transcript.entry(*entry).is_some_and(|entry| runs_tool(entry, server)))
            })
        };
        if calls(Thread::Main) {
            return Thread::Main;
        }
        let mut senders = self
            .s
            .children
            .sessions
            .values()
            .map(|held| held.thread)
            .filter(|thread| {
                self.s.transcript.child(*thread).is_some_and(|child| match child.state {
                    ChildState::Running | ChildState::Blocked => true,
                    ChildState::Ended { .. } => false,
                })
            })
            .map(Thread::Child)
            .filter(|thread| calls(*thread));
        match (senders.next(), senders.next()) {
            (Some(sender), None) => sender,
            (Some(_), Some(_)) | (None, _) => Thread::Main,
        }
    }

    /// The files of entry `entry` of `thread`'s log, shown as still to be
    /// looked at, were: they are completed in place, or nothing happens when
    /// the entry is gone, cut, or completed meanwhile.
    pub(super) fn files_looked_at(&mut self, thread: Thread, entry: EntryId, files: Vec<SentFile>) {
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
    use brindle_transcript::{MAX_SENT_CAPTION, NotShown, Original, SentPath, SentState, ThreadId};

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
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    fn there(path: &str) -> (SentFile, FileAnswer) {
        let original = Original { path: Some(path.into()), bytes: 9, modified: None };
        (SentFile::new(SentPath::new(path), SentState::There { original }), FileAnswer::Shown)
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
        let main = agent.s.replay_sent_for_test(Thread::Main, &["~/main.png"]);
        agent.client = agent.s.transcript.clone();
        agent.threads.insert(child, agent.s.thread_log(child).expect("its log").clone());
        let adopted = agent.round_trip();
        assert_eq!(adopted.to_look_at(), agent.s.to_look_at());
        agent.s = adopted;
        let work = agent.s.to_look_at();
        let paths: Vec<(Thread, &str)> = work.iter().map(|look| (look.thread, look.paths[0].as_str())).collect();
        assert_eq!(paths, [(Thread::Main, "~/main.png"), (Thread::Child(child), "/p/child.png")]);
        for look in &work {
            let files = vec![there(&look.paths[0]).0];
            let done = Input::ToolLooked { thread: look.thread, entry: look.entry, files: files.clone() };
            assert_eq!(agent.step(done.clone()).checkpoint, Some(Moment::Tools));
            // A second answer, and one for another entry, change nothing.
            let out = agent.step(done);
            assert!(out.events.is_empty() && out.threads.is_empty());
            let other = Input::ToolLooked { thread: look.thread, entry: EntryId(999), files };
            assert!(agent.step(other).events.is_empty());
        }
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
