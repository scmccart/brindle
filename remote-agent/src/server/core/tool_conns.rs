//! The core's connections from Brindle's MCP servers (OpenSpec change
//! `agents-mcp-server`, design decisions 4 and 5). An agent starts such a
//! server, and any program of the user's can say what it says, so what a
//! connection can do is little and its time is short:
//!
//! - **It is no client.** Its first frame is a `TOOL_HELLO`, and from then
//!   on it can hand over the files of one call and nothing else: every other
//!   frame, a client's among them, is refused and ends it. It has no session
//!   attached, isn't listed, and isn't counted when the core decides to exit
//!   (`Core::tick`).
//! - **Its token names its session** (the pure [`tools`]), and only that
//!   session's log can get its files. A token that names nothing gets one
//!   answer, and so does one whose session is being hung up, though its agent
//!   may still run. While a session is still being adopted its tokens aren't known,
//!   so the connection is closed without a word, which the server takes for
//!   a core that isn't there yet.
//! - **It has [`SAY_LIMIT`] for each thing it says.** At most
//!   [`tools::MAX_CONNECTIONS`] are open for a session.
//! - **A call outlives its connection**: its files are looked at and shown
//!   whether or not anybody waits, and its answer goes to every connection
//!   that asks for it, in the session's checkpoint after that.
//! - **An answer waits for the checkpoint** that has it to be in the
//!   holder's socket, as an attach's replay does: a core killed right after
//!   the answer has shown the files.
//!
//! [`Core::close_refused`] is every refused connection's end, a client's
//! too: the core never waits for the other side.

use std::time::{Duration, Instant};

use brindle_remote_protocol::tools::{
    CoreToTool, MSG_TOOL_SEND, ToolHello, ToolSend, ToolSent, ToolToCore, ToolToken, ToolWelcome,
};
use brindle_remote_protocol::{Frame, SessionId};

use super::tools::{self, Begin, Greeted, Refused};
use super::{Core, Source, log};
use crate::acp::reduce::{Input, ToolAnswer, Tools};
use crate::server::conn::Conn;
use crate::server::event_loop::{EventLoop, Interest, Token};

/// How long a server that said hello may take to say more.
const SAY_LIMIT: Duration = Duration::from_secs(5);

/// How long a call's connection waits for its answer: longer than a call
/// takes (`looks::CALL_TIME`), so only a holder that takes nothing ends it.
const ANSWER_LIMIT: Duration = Duration::from_secs(35);

const _: () = assert!(ANSWER_LIMIT.as_secs() > super::looks::CALL_TIME.as_secs());

/// How long a refused connection, or an answered one, gets to read what it
/// was told and close.
const CLOSE_LIMIT: Duration = Duration::from_secs(1);

/// How many connections may be closing at once. For one past it, the oldest
/// isn't waited for any longer.
const MAX_CLOSING: usize = 64;

/// Where a checkpoint ends in what a holder is sent: it, and the count of
/// bytes ([`Core::holder_has`]).
pub(super) type Stored = Option<(Token, u64)>;

/// A connection from an MCP server whose hello was taken.
pub(super) struct ToolConn {
    conn: Conn,
    interest: Interest,
    session: SessionId,
    token: ToolToken,
    stage: Stage,
    /// When it is dropped, whatever it does.
    until: Instant,
}

#[derive(Debug)]
enum Stage {
    /// It may hand over a call.
    Greeted,
    /// It waits for this call's answer.
    Asked { call: u64 },
    /// Its answer waits for the checkpoint that has it.
    Answered { answer: CoreToTool, stored: Stored },
}

/// A connection that was told its last, and is read to its end.
pub(super) struct Closing {
    conn: Conn,
    interest: Interest,
    until: Instant,
}

impl<L: EventLoop> Core<L> {
    /// Takes the first frame `frame` of a connection that opens a tool's
    /// (`tools::opens_a_tool`).
    pub(super) fn tool_opens(&mut self, token: Token, conn: Conn, frame: &Frame) {
        match ToolToCore::decode(frame) {
            Ok(ToolToCore::Hello(hello)) => self.greet_tool(token, conn, hello),
            Ok(ToolToCore::Send(_)) => self.close_told(token, conn, &CoreToTool::error("the first message must be TOOL_HELLO")),
            // It names the message alone, never what was in it.
            Err(bad) => self.close_told(token, conn, &CoreToTool::error(bad.to_string())),
        }
    }

    fn greet_tool(&mut self, token: Token, mut conn: Conn, hello: ToolHello) {
        // A session that is still being adopted has starts nobody knows yet.
        let mut adopting = false;
        let mut sessions: Vec<(SessionId, &Tools, usize)> = Vec::new();
        // One that is being hung up takes nothing, whatever its agent does
        // until it has gone.
        for (&id, session) in self.sessions.iter().filter(|(_, session)| !session.life.is_hung_up()) {
            let Some(agent) = session.agent_ref() else {
                continue;
            };
            match agent.acp() {
                Some(acp) => {
                    let open = self.tools.values().filter(|tool| tool.session == id).count();
                    sessions.push((id, acp.tools(), open));
                }
                None => adopting = true,
            }
        }
        let greeted = tools::greet(&hello, sessions);
        let Greeted { session, version } = match greeted {
            Ok(greeted) => greeted,
            Err(Refused::Over) if adopting => return self.drop_source(token),
            Err(refused) => return self.close_told(token, conn, &CoreToTool::error(refused.to_string())),
        };
        let ToolHello { token: start, build, .. } = hello;
        let acp = self.sessions.get(&session).and_then(|session| session.agent_ref()).and_then(|agent| agent.acp());
        if acp.is_some_and(|acp| !acp.tools().is_seen(&start)) {
            log!("session {session}: its agent started Brindle's MCP server (build {build})");
            self.agent_step(session, Input::ToolSeen { token: &start });
        }
        queue_or_log(&mut conn, &CoreToTool::Welcome(ToolWelcome { version }));
        let until = Instant::now() + SAY_LIMIT;
        self.sources.insert(token, Source::Tool);
        self.tools.insert(
            token,
            ToolConn { conn, interest: Interest::READABLE, session, token: start, stage: Stage::Greeted, until },
        );
        self.read_tool(token);
    }

    /// What tool connection `token` sent, or its end.
    pub(super) fn read_tool(&mut self, token: Token) {
        let Some(tool) = self.tools.get_mut(&token) else {
            return;
        };
        let ended = tool.conn.read_available().unwrap_or(true);
        let may_send = match tool.stage {
            Stage::Greeted => true,
            Stage::Asked { .. } | Stage::Answered { .. } => false,
        };
        // What came before the end still counts (`process R10`).
        match tool.conn.next_frame() {
            Ok(Some(frame)) if may_send => match ToolToCore::decode(&frame) {
                Ok(ToolToCore::Send(send)) => self.tool_sends(token, &send),
                // It names the message alone, never what was in it.
                Err(bad) if frame.msg_type == MSG_TOOL_SEND => self.refuse_tool(token, &bad.to_string()),
                Ok(ToolToCore::Hello(_)) | Err(_) => {
                    self.refuse_tool(token, "a tool's connection takes the files of one call and nothing else");
                }
            },
            // It said all it may. Its call goes on without it.
            Ok(Some(_)) => self.drop_tool(token),
            Ok(None) if !ended => {}
            Ok(None) | Err(_) => self.drop_tool(token),
        }
        if ended {
            self.drop_tool(token);
        }
    }

    /// Call `send` came on connection `token`.
    fn tool_sends(&mut self, token: Token, send: &ToolSend) {
        let now = Instant::now();
        let Some(tool) = self.tools.get_mut(&token) else {
            return;
        };
        tool.stage = Stage::Asked { call: send.call() };
        tool.until = now + ANSWER_LIMIT;
        let (id, start) = (tool.session, tool.token.clone());
        let running = self.sent_files.calls(id, &start);
        let begun = self
            .sessions
            .get_mut(&id)
            .filter(|session| !session.life.is_hung_up())
            .and_then(|session| session.agent())
            .and_then(|agent| agent.begin_call(&start, send.call(), &running, now))
            .unwrap_or(Begin::Refused(Refused::Over));
        match begun {
            Begin::Look => {
                // At most `tools::MAX_CALLS` lines in ten minutes.
                log!("session {id}: its agent sends {} file(s)", send.files().len());
                self.look_at_call(id, start, send, now);
            }
            Begin::Running => {}
            Begin::Again(answers) => self.answer_call(id, &start, send.call(), ToolAnswer::Told(answers), None),
            Begin::Refused(refused) => self.refuse_tool(token, &refused.to_string()),
        }
    }

    /// Answers call `call` of the start `start` names to every connection
    /// that waits for it, once `stored` is its holder's.
    pub(super) fn answer_call(&mut self, id: SessionId, start: &ToolToken, call: u64, answer: ToolAnswer, stored: Stored) {
        let answer = match answer {
            ToolAnswer::Told(files) => ToolSent::new(files).map_or_else(|bad| CoreToTool::error(bad.to_string()), CoreToTool::Sent),
            ToolAnswer::Over => CoreToTool::error(Refused::Over.to_string()),
        };
        for tool in self.tools.values_mut() {
            let waits = match tool.stage {
                Stage::Asked { call: own } => own == call && tool.session == id && tool.token == *start,
                Stage::Greeted | Stage::Answered { .. } => false,
            };
            if waits {
                tool.stage = Stage::Answered { answer: answer.clone(), stored };
            }
        }
    }

    /// Sends the answers whose checkpoint is their holder's: after the
    /// holders' flush, before the wait (`Core::flush_all`).
    pub(super) fn send_tool_answers(&mut self) {
        let ready: Vec<Token> = self
            .tools
            .iter()
            .filter(|(_, tool)| match &tool.stage {
                Stage::Answered { stored, .. } => stored.is_none_or(|(holder, end)| self.holder_has(holder, end)),
                Stage::Greeted | Stage::Asked { .. } => false,
            })
            .map(|(&token, _)| token)
            .collect();
        for token in ready {
            let Some(ToolConn { conn, session, stage: Stage::Answered { answer, .. }, .. }) = self.tools.remove(&token) else {
                continue;
            };
            log!("session {session}: answers a tool's call");
            self.close_told(token, conn, &answer);
        }
    }

    fn refuse_tool(&mut self, token: Token, why: &str) {
        if let Some(tool) = self.tools.remove(&token) {
            self.close_told(token, tool.conn, &CoreToTool::error(why));
        }
    }

    fn drop_tool(&mut self, token: Token) {
        if self.tools.remove(&token).is_some() {
            self.drop_source(token);
        }
    }

    fn close_told(&mut self, token: Token, mut conn: Conn, message: &CoreToTool) {
        queue_or_log(&mut conn, message);
        self.close_refused(token, conn);
    }

    /// Closes connection `token` gracefully, within [`CLOSE_LIMIT`] and
    /// without waiting for it here: the other side reads what is queued,
    /// then the end, even with bytes of its own still unread, which closing
    /// at once would turn into a reset (`process R10`).
    ///
    /// Past [`MAX_CLOSING`] an older one is dropped for it
    /// ([`tools::makes_room`]), never this one: it hasn't been told yet, and
    /// may be an ordinary client's, or have a call's answer.
    pub(super) fn close_refused(&mut self, token: Token, conn: Conn) {
        if self.closing.len() >= MAX_CLOSING {
            let leaving = |closing: &Closing| tools::Leaving {
                told: closing.conn.written() == closing.conn.queued_end(),
                until: closing.until,
            };
            if let Some(oldest) = tools::makes_room(self.closing.iter().map(|(&token, closing)| (token, leaving(closing)))) {
                // What it sent since is read first: unread, it would turn
                // the end into a reset.
                self.tend_closing(oldest);
                if self.closing.remove(&oldest).is_some() {
                    self.drop_source(oldest);
                }
            }
        }
        self.sources.insert(token, Source::Closing);
        // Its interest is what it was registered with, or modified to since;
        // `update_interests` sets it again either way.
        let closing = Closing { conn, interest: Interest::NONE, until: Instant::now() + CLOSE_LIMIT };
        self.closing.insert(token, closing);
        self.tend_closing(token);
    }

    /// One step of closing connection `token`, dropping what it sends.
    pub(super) fn tend_closing(&mut self, token: Token) {
        let Some(closing) = self.closing.get_mut(&token) else {
            return;
        };
        let closed = closing.conn.close_step();
        closing.conn.discard_input();
        match closed {
            Ok(false) => {}
            Ok(true) | Err(_) => {
                self.closing.remove(&token);
                self.drop_source(token);
            }
        }
    }

    /// Sends what the tool connections' sockets take.
    pub(super) fn flush_tools(&mut self) {
        let failed: Vec<Token> =
            self.tools.iter_mut().filter_map(|(&token, tool)| tool.conn.flush().is_err().then_some(token)).collect();
        for token in failed {
            // What it sent before it went still counts.
            self.read_tool(token);
            self.drop_tool(token);
        }
    }

    pub(super) fn update_tool_interests(&mut self) {
        let tools = self.tools.iter_mut().map(|(&token, tool)| (token, &tool.conn, &mut tool.interest));
        let closing = self.closing.iter_mut().map(|(&token, closing)| (token, &closing.conn, &mut closing.interest));
        for (token, conn, interest) in tools.chain(closing) {
            let want = Interest { readable: true, writable: conn.queued() > 0 };
            if want != *interest && self.ev.modify(token, want).is_ok() {
                *interest = want;
            }
        }
    }

    /// Drops the connections whose time is up at `now`.
    pub(super) fn expire_tools(&mut self, now: Instant) {
        let tools = self.tools.iter().filter(|(_, tool)| now >= tool.until).map(|(&token, _)| token);
        let closing = self.closing.iter().filter(|(_, closing)| now >= closing.until).map(|(&token, _)| token);
        let expired: Vec<Token> = tools.chain(closing).collect();
        for token in expired {
            if let Some(tool) = self.tools.remove(&token) {
                // The stage's name alone: an answer names files.
                let waiting = match tool.stage {
                    Stage::Greeted => "no call",
                    Stage::Asked { .. } => "its call's answer",
                    Stage::Answered { .. } => "its answer's checkpoint",
                };
                log!("session {}: a tool's connection expired, waiting for {waiting}", tool.session);
            }
            self.closing.remove(&token);
            self.drop_source(token);
        }
    }
}

fn queue_or_log(conn: &mut Conn, message: &CoreToTool) {
    match message.encode() {
        Ok(frame) => conn.queue(&frame),
        Err(failure) => log!("can't answer a tool's connection: {failure}"),
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::{self, Hello, ToClient, ToCore};
    use brindle_remote_protocol::tools::OVER;

    use super::*;
    use crate::server::core::LISTENER;
    use crate::server::core::tests::core_as;
    use crate::server::dir::tests::TempDir;
    use crate::server::event_loop::{Event, Loop};
    use crate::server::platform::listen::{self, Identity};
    use crate::test_support::limit;

    /// A core that takes connections, turned by the test.
    struct Test {
        core: Core<Loop>,
        events: Vec<Event>,
        _temp: TempDir,
    }

    impl Test {
        fn new(tag: &str) -> Self {
            let temp = TempDir::new(tag);
            let core = core_as(&temp, Identity::own());
            let mut test = Self { core, events: Vec::new(), _temp: temp };
            test.core.discover(true);
            test.turn_until("taking connections", |core| core.lifecycle.accepting().then_some(()));
            test
        }

        /// Turns the core until `done` gives something. A closing connection
        /// has no time limit here, so only its other side ends it.
        fn turn_until<T>(&mut self, what: &str, mut done: impl FnMut(&mut Core<Loop>) -> Option<T>) -> T {
            let deadline = Instant::now() + limit(Duration::from_secs(10));
            loop {
                if let Some(value) = done(&mut self.core) {
                    return value;
                }
                assert!(Instant::now() < deadline, "never happened: {what}");
                self.core.turn(&mut self.events, Duration::from_millis(5)).unwrap();
                for closing in self.core.closing.values_mut() {
                    closing.until += Duration::from_secs(3600);
                }
            }
        }

        /// A connection that opened with `frame`, and what it was told: one
        /// message, and then the end.
        fn refused(&mut self, frame: &Frame) -> (Conn, Frame) {
            let stream = listen::connect(&self.core.paths.endpoint).unwrap();
            let mut peer = Conn::new(stream).unwrap();
            peer.queue(frame);
            let mut told = None;
            self.turn_until("the refusal's end", |_| {
                peer.flush().unwrap();
                let ended = peer.read_available().unwrap();
                told = told.take().or_else(|| peer.next_frame().unwrap());
                ended.then_some(())
            });
            (peer, told.expect("closed without a word"))
        }
    }

    /// The hello of a tool process that no session knows.
    fn hello() -> Frame {
        let hello = ToolHello { min: 1, max: 1, token: ToolToken::new([7; 16]), build: String::new() };
        ToolToCore::Hello(hello).encode().unwrap()
    }

    /// However many refused connections are held open by their other side,
    /// the next one is told why it is refused, and so is an ordinary client.
    /// What was told and has gone leaves nothing behind.
    #[test]
    fn a_refused_connection_is_told_why_whatever_others_hold_open() {
        let mut test = Test::new("tools-closing");
        let mut held = Vec::new();
        for n in 0..MAX_CLOSING + 8 {
            let (peer, told) = test.refused(&hello());
            assert_eq!(CoreToTool::decode(&told).unwrap(), CoreToTool::error(OVER), "{n}");
            held.push(peer);
            assert!(test.core.closing.len() <= MAX_CLOSING, "{n}");
        }
        let ahead = Hello { min: 98, max: 99, client_version: "test".into(), client_token: "a".into(), linger_secs: 0, process_info: false };
        let (client, told) = test.refused(&ToCore::Hello(ahead).encode().unwrap());
        let ToClient::Error(told) = ToClient::decode(&told).unwrap() else {
            panic!("{told:?}");
        };
        let client::VersionRange { min, max } = client::PROTOCOLS;
        assert_eq!(told.message, format!("no common protocol version: offered 98–99, supported {min}–{max}"));

        // The client goes, as an ordinary one does at once, and its
        // connection with it; then the held ones. (A pipe is let go as soon
        // as it was told, whoever holds its other end.)
        drop(client);
        test.turn_until("the client's end", |core| (core.closing.len() < MAX_CLOSING).then_some(()));
        drop(held);
        test.turn_until("every other end", |core| core.closing.is_empty().then_some(()));
        assert_eq!(test.core.sources.keys().copied().collect::<Vec<_>>(), [LISTENER]);
    }
}
