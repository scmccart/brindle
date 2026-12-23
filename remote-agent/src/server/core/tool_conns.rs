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
//!   answer. While a session is still being adopted its tokens aren't known,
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

/// How long a call's connection waits for its answer: longer than the files
/// are looked at (`looks::LOOK_TIME`), so only a holder that takes nothing
/// ends it.
const ANSWER_LIMIT: Duration = Duration::from_secs(15);

/// How long a refused connection, or an answered one, gets to read what it
/// was told and close.
const CLOSE_LIMIT: Duration = Duration::from_secs(1);

/// How many connections may be closing at once. One past it is closed
/// without the wait.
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
        for (&id, session) in &self.sessions {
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
            let Some(ToolConn { conn, stage: Stage::Answered { answer, .. }, .. }) = self.tools.remove(&token) else {
                continue;
            };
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
    pub(super) fn close_refused(&mut self, token: Token, conn: Conn) {
        if self.closing.len() >= MAX_CLOSING {
            return self.drop_source(token);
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
            self.tools.remove(&token);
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
