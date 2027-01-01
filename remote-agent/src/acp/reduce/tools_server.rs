//! Brindle's own MCP server in an agent session (OpenSpec change
//! `agents-mcp-server`, design decisions 3, 4 and 12): which server a
//! `session/new`, `session/load` or `session/resume` names, the token that
//! says which conversation a call of its tool belongs to, and what is said
//! when the tool isn't there.
//!
//! - **A start is `next` until the agent answers it.** The answer that
//!   opens the conversation makes it `now`; any other drops it. A tool
//!   process may say it is there for either, since an agent starts its
//!   servers before it answers, and only `now` takes files. So while a
//!   clear's `session/new` is out the old conversation still takes its
//!   own, and once it is answered the old conversation's token names
//!   nothing: a background task of its can't put files into the new one.
//! - **The random bits are given** (`fcis R2`): the core's shell puts a
//!   fresh token in [`AgentSession::tool_supply`] before each step that may
//!   write a start ([`AgentSession::may_start`]), with the server's name
//!   and program, and the step that writes one uses it up. With none, the
//!   start names no server.
//! - **The last calls are kept with their answers**, so a call sent again
//!   because its answer was lost is answered as it was, and adds nothing.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::VecDeque;

use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
use brindle_transcript::{NoticeLevel, NoticeWeight};

use crate::acp::forms::McpServer;

use super::lifecycle::{Phase, Start as StartOf};
use super::login::{AfterLogin, Login};
use super::{AgentSession, Command, Input, Moment, Step};

/// The tool Brindle's MCP server offers.
pub const TOOL: &str = "send_files";

/// The environment variables the server is told where the core is and which
/// start it is of in: never its command line, which every program sees.
pub const ENDPOINT_VARIABLE: &str = "BRINDLE_TOOLS_ENDPOINT";
pub const TOKEN_VARIABLE: &str = "BRINDLE_TOOLS_TOKEN";

/// How many of a start's calls are kept with their answers. The tool
/// process takes calls in turn, so one is enough; more serve an agent that
/// starts it twice.
pub const MAX_LAST_CALLS: usize = 8;

/// The longest name of the server kept; the core's is `brindle-` and 8
/// digits.
pub const MAX_SERVER_NAME: usize = 64;

/// The notice when the agent's first turn ended by itself and it never
/// started the server it was given.
pub const NOT_STARTED: &str = "the agent didn't start Brindle's file tool, so it can't show files here";

/// The notice when there was no server to give the agent.
pub const NOT_HERE: &str = "Brindle's file tool isn't available here";

/// Brindle's MCP server on this host: its name there, its program, and
/// where the core listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolServer {
    pub name: String,
    pub command: String,
    pub endpoint: String,
}

/// What a step may give one start: the server, and a token made for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSupply {
    pub server: ToolServer,
    pub token: ToolToken,
}

/// Whether the session's agent is given Brindle's MCP server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Tools {
    /// Its profile gives it none.
    #[default]
    Off,
    On(Starts),
}

/// The starts a token may name, and whether one was given no server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Starts {
    /// The conversation's: its token's calls are taken.
    pub(in crate::acp) now: Option<Start>,
    /// One sent to the agent and not answered.
    pub(in crate::acp) next: Option<Start>,
    pub(in crate::acp) missing: Missing,
}

/// Whether the last start named no server, for want of one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Missing {
    #[default]
    No,
    /// It didn't, and the conversation isn't told yet.
    Unsaid,
    Said,
}

/// One start that named the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub(in crate::acp) token: ToolToken,
    /// The server's name as this start gave it, which a call's own is
    /// compared with.
    pub(in crate::acp) server: String,
    /// The server's process said it is there, with this token.
    pub(in crate::acp) seen: bool,
    /// The start's first turn that ended by itself has ended.
    pub(in crate::acp) judged: bool,
    pub(in crate::acp) calls: LastCalls,
}

/// A start's last calls, oldest first, at most [`MAX_LAST_CALLS`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastCalls(pub(in crate::acp) VecDeque<Told>);

/// A call and what it was answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub(in crate::acp) call: u64,
    pub(in crate::acp) files: Vec<FileAnswer>,
}

impl LastCalls {
    /// What call `call` was answered, when it is one of them.
    pub fn told(&self, call: u64) -> Option<&[FileAnswer]> {
        self.0.iter().find(|told| told.call == call).map(|told| told.files.as_slice())
    }

    pub(super) fn keep(&mut self, call: u64, files: Vec<FileAnswer>) {
        if self.0.len() >= MAX_LAST_CALLS {
            self.0.pop_front();
        }
        self.0.push_back(Told { call, files });
    }
}

/// Which of a session's starts a token names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// The conversation's own, whose calls are taken.
    Now,
    /// The one the agent hasn't answered.
    Next,
}

impl Start {
    pub(super) fn new(token: ToolToken, server: String) -> Self {
        Self { token, server, seen: false, judged: false, calls: LastCalls::default() }
    }

    pub fn calls(&self) -> &LastCalls {
        &self.calls
    }
}

impl Tools {
    /// Tools given or not, as the profile of a spawn or a restart says. The
    /// starts of an agent before it are over.
    pub fn wanted(wanted: bool) -> Self {
        if wanted { Self::On(Starts::default()) } else { Self::Off }
    }

    /// The conversation's start `now` with the calls answered so far, and
    /// one under way, for the core's tests.
    #[cfg(test)]
    pub fn for_test(now: Option<(ToolToken, &[(u64, FileAnswer)])>, next: Option<ToolToken>) -> Self {
        let start = |token, told: &[(u64, FileAnswer)]| {
            let mut start = Start::new(token, "brindle-3f9c2a1b".into());
            for (call, answer) in told {
                start.calls.keep(*call, vec![*answer]);
            }
            start
        };
        Self::On(Starts {
            now: now.map(|(token, told)| start(token, told)),
            next: next.map(|token| start(token, &[])),
            missing: Missing::No,
        })
    }

    pub fn is_on(&self) -> bool {
        match self {
            Self::On(_) => true,
            Self::Off => false,
        }
    }

    /// The start `token` names. Both are compared, whichever does.
    pub fn named(&self, token: &ToolToken) -> Option<Which> {
        let Self::On(Starts { now, next, .. }) = self else {
            return None;
        };
        let is = |start: &Option<Start>| start.as_ref().is_some_and(|start| start.token == *token);
        match (is(now), is(next)) {
            (true, _) => Some(Which::Now),
            (false, true) => Some(Which::Next),
            (false, false) => None,
        }
    }

    /// Whether the server's process has said it is there, for the start
    /// `token` names.
    pub fn is_seen(&self, token: &ToolToken) -> bool {
        let Self::On(Starts { now, next, .. }) = self else {
            return false;
        };
        now.iter().chain(next).any(|start| start.token == *token && start.seen)
    }

    /// The conversation's own start.
    pub fn now(&self) -> Option<&Start> {
        match self {
            Self::On(starts) => starts.now.as_ref(),
            Self::Off => None,
        }
    }

    fn starts(&mut self) -> Option<&mut Starts> {
        match self {
            Self::On(starts) => Some(starts),
            Self::Off => None,
        }
    }

    /// The conversation's own start, when `token` names it.
    pub(super) fn now_of(&mut self, token: &ToolToken) -> Option<&mut Start> {
        self.starts()?.now.as_mut().filter(|start| start.token == *token)
    }

    /// The agent answered the start under way, and its conversation is
    /// open.
    pub(super) fn opened(&mut self) {
        if let Some(starts) = self.starts() {
            starts.now = starts.next.take();
        }
    }

    /// The start under way opened nothing, so what it lacked is no
    /// conversation's to say.
    pub(super) fn not_opened(&mut self) {
        if let Some(starts) = self.starts() {
            starts.next = None;
            starts.missing = match starts.missing {
                Missing::Unsaid => Missing::No,
                said @ (Missing::No | Missing::Said) => said,
            };
        }
    }

    /// The session is done with its agent process: no start of it takes
    /// anything any more.
    pub(super) fn closed(&mut self) {
        if let Some(starts) = self.starts() {
            starts.now = None;
            starts.next = None;
        }
    }
}

impl AgentSession {
    /// Whether stepping `input` may write a start, which takes a
    /// [`ToolSupply`]: only then does the core's shell look for the
    /// server's program (`process R8`). True for each input that can, and
    /// for none of a session that is only busy; the reducer's tests check
    /// every start they see written against it.
    pub fn may_start(&self, input: &Input<'_>) -> bool {
        let after_login = |login: &Login| match &login.then {
            AfterLogin::Start(start) => start.opens(),
            AfterLogin::Ready { .. } => false,
        };
        match input {
            Input::Joined { greeted } => greeted.is_ok() && matches!(&self.phase, Phase::Spawning { start } if start.opens()),
            // The end of the turn that a clear waits for, a login's answer,
            // or the refusal of a start that carried Brindle's instructions.
            Input::Stdout(_) | Input::TooLong { .. } | Input::OutputLost => {
                self.pending_clear || self.instructions_out() || matches!(&self.phase, Phase::LoggingIn { login, .. } if after_login(login))
            }
            Input::Authenticated => matches!(&self.phase, Phase::LoginRequired(login) if after_login(login)),
            Input::Command(command) => command.may_start(),
            Input::Exited { .. }
            | Input::SharedEnd { .. }
            | Input::Lost { .. }
            | Input::Restart
            | Input::Fault { .. }
            | Input::Terminal { .. }
            | Input::TerminalsLost
            | Input::Tick
            | Input::Files { .. }
            | Input::Quota(_)
            | Input::Login(_)
            | Input::Spent(_)
            | Input::CutUnanswered(_)
            | Input::ToolSeen { .. }
            | Input::ToolSent(_)
            | Input::ToolLooked(_)
            | Input::Rules(_)
            | Input::Worktrees(_) => false,
        }
    }
}

impl StartOf {
    /// Whether it opens a conversation, by a request that names the server.
    fn opens(&self) -> bool {
        match self {
            Self::New | Self::Continue { .. } | Self::Clear(_) => true,
            Self::Choose => false,
        }
    }
}

impl Command {
    /// Whether it may write a start: a clear with no turn to wait for, and
    /// a choice.
    fn may_start(&self) -> bool {
        match self {
            Self::Clear | Self::Choose { .. } => true,
            Self::Prompt { .. }
            | Self::Unqueue
            | Self::Resend
            | Self::SendNow
            | Self::Cancel
            | Self::Answer { .. }
            | Self::AnswerSubagent { .. }
            | Self::Login { .. }
            | Self::List { .. }
            | Self::SetOption { .. }
            | Self::SetTitle { .. }
            | Self::DismissPlan { .. }
            | Self::Retry { .. }
            | Self::Reply { .. }
            | Self::Rewind { .. }
            | Self::Fork { .. }
            | Self::Archive { .. }
            | Self::Rename { .. }
            | Self::StopTask { .. }
            | Self::Goal { .. }
            | Self::RemoteControl { .. } => false,
        }
    }
}

impl Step<'_> {
    /// The server that the start being written names, with the token given
    /// to this step, or none: with the tools off, or nothing to give.
    pub(super) fn tool_server(&mut self) -> Option<McpServer> {
        let supply = self.s.tool_supply.take();
        let starts = self.s.tools.starts()?;
        let Some(ToolSupply { server, token }) = supply.filter(|supply| supply.server.name.len() <= MAX_SERVER_NAME) else {
            starts.next = None;
            starts.missing = Missing::Unsaid;
            return None;
        };
        starts.missing = Missing::No;
        let ToolServer { name, command, endpoint } = server;
        let env = vec![(ENDPOINT_VARIABLE.to_owned(), endpoint), (TOKEN_VARIABLE.to_owned(), token.reveal())];
        starts.next = Some(Start::new(token, name.clone()));
        Some(McpServer { name, command, args: vec!["mcp".to_owned()], env })
    }

    /// The process of the server that was given `token` says it is there,
    /// for the conversation's start or the one under way.
    pub(super) fn tool_seen(&mut self, token: &ToolToken) {
        let Some(starts) = self.s.tools.starts() else {
            return;
        };
        let named = starts.now.iter_mut().chain(&mut starts.next).find(|start| start.token == *token);
        if let Some(start) = named
            && !start.seen
        {
            start.seen = true;
            self.mark(Moment::Tools);
        }
    }

    /// The agent is ready: when its start named no server for want of one,
    /// the conversation says so, once a start. Weight `detail`, which the
    /// zone hides by default, since the user may have chosen it.
    pub(super) fn say_tools_missing(&mut self) {
        let Some(starts) = self.s.tools.starts() else {
            return;
        };
        if starts.missing == Missing::Unsaid {
            starts.missing = Missing::Said;
            self.notice(NoticeLevel::Info, NoticeWeight::Detail, NOT_HERE.to_owned());
        }
    }

    /// A turn ended by itself: the first of a start whose server was given
    /// and never said it is there says so (decision 12). One that was
    /// stopped or failed may have ended before the agent started its
    /// servers, so it judges nothing.
    pub(super) fn judge_tools(&mut self) {
        let Some(start) = self.s.tools.starts().and_then(|starts| starts.now.as_mut()) else {
            return;
        };
        if !start.judged {
            start.judged = true;
            if !start.seen {
                self.notice(NoticeLevel::Info, NoticeWeight::Detail, NOT_STARTED.to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::Entry;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    pub(in crate::acp) fn token(n: u8) -> ToolToken {
        ToolToken::new([n; 16])
    }

    fn supply(n: u8) -> ToolSupply {
        ToolSupply {
            server: ToolServer {
                name: "brindle-3f9c2a1b".into(),
                command: "/opt/brindle-remote".into(),
                endpoint: "/run/brindle/core.sock".into(),
            },
            token: token(n),
        }
    }

    /// What a start names when it is given token `n`.
    fn servers(n: u8) -> Value {
        json!([{"name": "brindle-3f9c2a1b", "command": "/opt/brindle-remote", "args": ["mcp"], "env": [
            {"name": "BRINDLE_TOOLS_ENDPOINT", "value": "/run/brindle/core.sock"},
            {"name": "BRINDLE_TOOLS_TOKEN", "value": token(n).reveal()}]}])
    }

    /// A session with the tools on, its next start given token 1, that has
    /// joined an agent offering `capabilities`.
    fn started(mut agent: Agent, capabilities: Value) -> Agent {
        agent.s.set_tools(true);
        agent.s.tool_supply = Some(supply(1));
        agent.spawned();
        agent.feed(&initialized(1, capabilities));
        agent
    }

    fn id_of(agent: &Agent, method: &str) -> u64 {
        agent.last(method)["id"].as_u64().expect("an id")
    }

    fn ready() -> Agent {
        let mut agent = started(Agent::new(), both());
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    /// The tokens 1 to 5 that name a start, and which.
    fn named(agent: &Agent) -> Vec<(u8, Which)> {
        (1..=5).filter_map(|n| agent.s.tools().named(&token(n)).map(|which| (n, which))).collect()
    }

    /// The notices of weight `detail` that are about the tool.
    fn said(agent: &Agent) -> Vec<String> {
        agent
            .entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Notice { weight: NoticeWeight::Detail, text, .. } if text.contains("file tool") => Some(text),
                _ => None,
            })
            .collect()
    }

    fn turn(agent: &mut Agent, text: &str) {
        let id = agent.turn(text);
        agent.end(id, "end_turn");
    }

    #[test]
    fn a_new_session_names_the_server_and_its_token_takes_calls_once_it_is_open() {
        let agent = started(Agent::new(), both());
        let new = agent.last("session/new");
        assert_eq!(new["params"], json!({"cwd": "/home/u/src", "mcpServers": servers(1)}));
        assert_eq!(named(&agent), [(1, Which::Next)], "not before the agent answers");
        assert_eq!(agent.s.tool_supply, None, "a token names one start");
        let agent = ready();
        assert_eq!(named(&agent), [(1, Which::Now)]);
    }

    #[test]
    fn with_the_tools_off_no_start_names_a_server() {
        let mut agent = Agent::new();
        agent.s.tool_supply = Some(supply(1));
        agent.spawned();
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(agent.last("session/new")["params"]["mcpServers"], json!([]));
        assert_eq!(named(&agent), []);
        turn(&mut agent, "go");
        assert_eq!(said(&agent), Vec::<String>::new());
    }

    /// A continued conversation has a token of its own, by resume and by
    /// load; the ended agent's names nothing.
    #[test]
    fn a_continue_names_the_server_with_a_new_token() {
        for (capabilities, method) in [(both(), "session/resume"), (json!({"loadSession": true}), "session/load")] {
            let mut agent = started(Agent::new(), capabilities.clone());
            agent.feed(&result(2, json!({"sessionId": "s1"})));
            agent.exit();
            assert_eq!(named(&agent), [], "its agent is gone");
            assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
            agent.s.tool_supply = Some(supply(2));
            agent.spawned();
            let greeting = agent.last("initialize")["id"].as_u64().expect("an id");
            agent.feed(&initialized(greeting, capabilities));
            assert_eq!(agent.last(method)["params"]["mcpServers"], servers(2));
            assert_eq!(named(&agent), [(2, Which::Next)]);
            let id = id_of(&agent, method);
            agent.feed(&result(id, json!({})));
            assert_eq!(named(&agent), [(2, Which::Now)]);
        }
    }

    /// Decision 4: the old conversation takes its own until the cut, and
    /// nothing after it, on an agent that keeps the old session.
    #[test]
    fn a_clear_has_both_starts_until_it_is_answered() {
        let mut agent = ready();
        agent.s.tool_supply = Some(supply(2));
        agent.cmd(Command::Clear);
        assert_eq!(agent.last("session/new")["params"]["mcpServers"], servers(2));
        assert_eq!(named(&agent), [(1, Which::Now), (2, Which::Next)]);
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(named(&agent), [(2, Which::Now)]);
    }

    #[test]
    fn a_clear_whose_answer_is_lost_leaves_the_old_start() {
        let mut agent = ready();
        agent.s.tool_supply = Some(supply(2));
        agent.cmd(Command::Clear);
        agent.step(Input::OutputLost);
        assert_eq!(named(&agent), [(1, Which::Now)]);
        assert!(matches!(agent.s.phase(), Phase::Ready { session } if session == "s1"));
    }

    /// A refused clear starts the agent again: neither start of the old
    /// process takes anything, and the new one has its own.
    #[test]
    fn a_refused_clear_starts_again_with_a_token_of_its_own() {
        let mut agent = ready();
        agent.s.tool_supply = Some(supply(2));
        agent.cmd(Command::Clear);
        let id = id_of(&agent, "session/new");
        agent.feed(&error(id, -32603, "one session only"));
        assert_eq!(named(&agent), []);
        agent.step(Input::Restart);
        agent.s.tool_supply = Some(supply(3));
        agent.spawned();
        let greeting = agent.last("initialize")["id"].as_u64().expect("an id");
        agent.feed(&initialized(greeting, both()));
        assert_eq!(agent.last("session/new")["params"]["mcpServers"], servers(3));
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(named(&agent), [(3, Which::Now)]);
    }

    /// A clear that needs a login leaves the conversation as it was, its
    /// own start too, and the login's start has a token of its own.
    #[test]
    fn a_start_that_needs_a_login_is_over_and_the_next_one_is_new() {
        let mut agent = started(Agent::new(), both());
        agent.feed(&error(2, AUTH_REQUIRED, "log in"));
        assert_eq!(named(&agent), []);
        let mut agent = ready();
        agent.s.tool_supply = Some(supply(2));
        agent.cmd(Command::Clear);
        let id = id_of(&agent, "session/new");
        agent.feed(&error(id, AUTH_REQUIRED, "log in"));
        assert_eq!(named(&agent), [(1, Which::Now)]);
    }

    #[test]
    fn a_refused_start_a_fault_and_an_exit_end_every_start() {
        let mut refused = started(Agent::new(), both());
        refused.feed(&error(2, -32603, "no"));
        assert_eq!(named(&refused), []);
        let mut broken = ready();
        broken.step(Input::Fault { reason: "a panic".into() });
        assert_eq!(named(&broken), []);
        let mut ended = ready();
        ended.exit();
        assert_eq!(named(&ended), []);
    }

    /// Decision 3: a fork is loaded again with its own server, and a session
    /// that only lists conversations opens none.
    #[test]
    fn a_fork_and_a_choosing_session_name_no_server() {
        let mut agent = Agent::managing();
        agent.s.set_tools(true);
        agent.s.tool_supply = Some(supply(1));
        agent.cmd(Command::Fork { req: 3, entry: None });
        assert_eq!(agent.last("session/fork")["params"]["mcpServers"], json!([]));
        assert_eq!(agent.s.tool_supply, Some(supply(1)), "a fork uses no token");

        let mut choosing = Agent::new();
        choosing.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix);
        choosing.s.set_tools(true);
        choosing.s.tool_supply = Some(supply(1));
        choosing.spawned();
        choosing.feed(&initialized(1, both()));
        assert_eq!(choosing.sent_methods(), ["initialize"]);
        assert_eq!(named(&choosing), []);
        choosing.cmd(Command::Choose {
            conversation: Some("c1".into()),
            suggestions: Suggestions::On,
            kept: Vec::new(),
        });
        assert_eq!(choosing.last("session/load")["params"]["mcpServers"], servers(1));
        // The agent refuses the conversation, and the session chooses again.
        let id = id_of(&choosing, "session/load");
        choosing.feed(&error(id, -32603, "no such conversation"));
        assert_eq!(named(&choosing), []);
    }

    /// Decision 12's rows, each said once a start with weight `detail`.
    #[test]
    fn a_first_turn_without_the_server_says_so_once() {
        let mut agent = ready();
        turn(&mut agent, "one");
        assert_eq!(said(&agent), [NOT_STARTED]);
        turn(&mut agent, "two");
        assert_eq!(said(&agent).len(), 1);
        // A continued conversation's agent is another one to say it of.
        agent.exit();
        agent.step(Input::Restart);
        agent.s.tool_supply = Some(supply(2));
        agent.spawned();
        let greeting = agent.last("initialize")["id"].as_u64().expect("an id");
        agent.feed(&initialized(greeting, both()));
        let id = id_of(&agent, "session/resume");
        agent.feed(&result(id, json!({})));
        turn(&mut agent, "three");
        assert_eq!(said(&agent).len(), 2);
        // So is a cleared one's, whose log starts empty.
        agent.s.tool_supply = Some(supply(3));
        agent.cmd(Command::Clear);
        let id = id_of(&agent, "session/new");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        assert_eq!(said(&agent), Vec::<String>::new());
        turn(&mut agent, "four");
        assert_eq!(said(&agent), [NOT_STARTED]);
    }

    /// A turn that was stopped, that failed, or that the agent refused says
    /// nothing of the server, which may still be starting: the first one
    /// that ends by itself does.
    #[test]
    fn a_first_turn_that_didnt_end_by_itself_isnt_judged() {
        let stopped = |agent: &mut Agent, answer: &dyn Fn(u64) -> String| {
            let id = agent.turn("one");
            agent.cmd(Command::Cancel);
            agent.feed(&answer(id));
        };
        let failed = |agent: &mut Agent, answer: &dyn Fn(u64) -> String| {
            let id = agent.turn("one");
            agent.feed(&answer(id));
        };
        let ended = |reason: &'static str| move |id: u64| result(id, json!({"stopReason": reason}));
        type EndsEarly<'a> = (&'a str, &'a dyn Fn(&mut Agent));
        let ways: [EndsEarly<'_>; 3] = [
            ("cancelled", &|agent| stopped(agent, &ended("cancelled"))),
            // Some agents end a stopped turn as any other.
            ("stopped, and ended", &|agent| stopped(agent, &ended("end_turn"))),
            ("failed", &|agent| failed(agent, &|id| error(id, -32603, "the network is down"))),
        ];
        for (way, ends_early) in ways {
            let mut agent = ready();
            ends_early(&mut agent);
            assert_eq!(said(&agent), Vec::<String>::new(), "{way}");
            // The server is there after all.
            agent.step(Input::ToolSeen { token: &token(1) });
            turn(&mut agent, "two");
            assert_eq!(said(&agent), Vec::<String>::new(), "{way}, then seen");

            let mut agent = ready();
            ends_early(&mut agent);
            turn(&mut agent, "two");
            assert_eq!(said(&agent), [NOT_STARTED], "{way}, then a turn that ended by itself");
        }
    }

    #[test]
    fn a_first_turn_with_the_server_there_says_nothing() {
        // It says so before the agent answers, as an agent starts it.
        let mut agent = started(Agent::new(), both());
        let out = agent.step(Input::ToolSeen { token: &token(1) });
        assert_eq!(out.checkpoint, Some(Moment::Tools), "a new core knows it too");
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(agent.step(Input::ToolSeen { token: &token(1) }).checkpoint, None, "said again, nothing new");
        turn(&mut agent, "go");
        assert_eq!(said(&agent), Vec::<String>::new());

        // Another start's process says nothing of this one's.
        let mut agent = ready();
        agent.step(Input::ToolSeen { token: &token(2) });
        turn(&mut agent, "go");
        assert_eq!(said(&agent), [NOT_STARTED]);
    }

    #[test]
    fn a_start_with_nothing_to_give_says_so_when_the_agent_is_ready() {
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        agent.spawned();
        agent.feed(&initialized(1, both()));
        assert_eq!(agent.last("session/new")["params"]["mcpServers"], json!([]));
        assert_eq!(said(&agent), Vec::<String>::new());
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(said(&agent), [NOT_HERE]);
        turn(&mut agent, "go");
        assert_eq!(said(&agent), [NOT_HERE], "the agent has nothing it didn't start");
        // A name past its bound isn't given either.
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        let mut long = supply(1);
        long.server.name = "b".repeat(MAX_SERVER_NAME + 1);
        agent.s.tool_supply = Some(long);
        agent.spawned();
        agent.feed(&initialized(1, both()));
        assert_eq!(agent.last("session/new")["params"]["mcpServers"], json!([]));
    }

    #[test]
    fn the_last_calls_keep_their_answers_and_the_oldest_goes_first() {
        let mut calls = LastCalls::default();
        for call in 0..=MAX_LAST_CALLS as u64 {
            calls.keep(call, vec![FileAnswer::Shown; 1 + call as usize]);
        }
        assert_eq!(calls.told(0), None);
        assert_eq!(calls.told(1).map(<[_]>::len), Some(2));
        assert_eq!(calls.told(MAX_LAST_CALLS as u64).map(<[_]>::len), Some(MAX_LAST_CALLS + 1));
        assert_eq!(calls.0.len(), MAX_LAST_CALLS);
    }

    /// Task 2.3's rule for what holds the token: no debug form of a session,
    /// a supply or a server shows it.
    #[test]
    fn no_debug_form_shows_a_token() {
        let agent = ready();
        let digits = token(1).reveal();
        let server = McpServer {
            name: "brindle-3f9c2a1b".into(),
            command: "/opt/brindle-remote".into(),
            args: Vec::new(),
            env: vec![(TOKEN_VARIABLE.into(), digits.clone())],
        };
        for text in [format!("{:?}", agent.s), format!("{:?}", supply(1)), format!("{server:?}")] {
            assert!(!text.contains(&digits), "{text}");
        }
        assert!(format!("{server:?}").contains(TOKEN_VARIABLE));
    }
}
